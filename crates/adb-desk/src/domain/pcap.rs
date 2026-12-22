// pcap 流解析（第十一阶段 M4：Root tcpdump 被动抓包）。
//
// 设备端 `tcpdump -i <iface> -U -w - -s 0 <BPF>` 经 `adb exec-out` 输出
// **经典 pcap 字节流**（真机实测：magic d4c3b2a1、DLT=1 Ethernet），
// 由 spawn_streaming 的 Stdout 块喂入本解析器。
//
// 设计要点：
// - 流式增量（feed 任意边界切分的字节块，内部缓存未完成部分）；
// - 字节序由 magic 判定（同构支持大小端两种 pcap）；
// - 链路层支持 Ethernet(1) / Raw IP(101,12) / Linux SLL(113) / Null(0)
//   ——Android eth0/wlan0 实测为 Ethernet，`-i any` 为 SLL；
// - 只解析 IPv4 + TCP（M4 目标：明文 HTTP 与 MQTT 都是 TCP；UDP 上的
//   ITC 设备发现协议非 HTTP/MQTT，超出总指令 5.5/5.6 范围，如实跳过）。
// - 纯函数无 gpui 依赖，可独立单测。

/// pcap 全局头长度。
const GLOBAL_HEADER_LEN: usize = 24;

/// pcap 记录头长度。
const RECORD_HEADER_LEN: usize = 16;

/// 单包捕获长度上限（防异常 incl_len 撑爆内存；64KB 足够 IP 报文）。
const MAX_PACKET_LEN: usize = 64 * 1024;

/// 链路层类型（DLT，pcap 全局头 network 字段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkType {
    /// Ethernet（Android eth0/wlan0 实测值 1）
    Ethernet,
    /// 裸 IP（DLT_RAW 101/12）
    RawIp,
    /// Linux cooked capture（`tcpdump -i any`，DLT 113）
    LinuxSll,
    /// BSD loopback（DLT 0，4 字节族头）
    Null,
    /// 其它（不支持，包体跳过但流不中断）
    Other(u32),
}

impl LinkType {
    pub fn from_dlt(dlt: u32) -> Self {
        match dlt {
            0 => Self::Null,
            1 => Self::Ethernet,
            12 | 101 => Self::RawIp,
            113 => Self::LinuxSll,
            other => Self::Other(other),
        }
    }

    /// 链路头长度（固定长度的类型；Ethernet/SLL/Null 定长，RawIp 为 0）。
    fn header_len(&self) -> usize {
        match self {
            Self::Ethernet => 14,
            Self::RawIp => 0,
            Self::LinuxSll => 16,
            Self::Null => 4,
            Self::Other(_) => 0,
        }
    }
}

/// 解析出的 IPv4 报文（TCP 载荷 + 五元组要素）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpPacket {
    /// UNIX 微秒时间戳（pcap 记录头）
    pub ts_unix_micros: u64,
    pub src_ip: [u8; 4],
    pub dst_ip: [u8; 4],
    /// IP 协议号（6=TCP，17=UDP）
    pub protocol: u8,
    /// IP 载荷（TCP 时为 TCP 段）
    pub payload: Vec<u8>,
}

/// pcap 流解析器（增量喂入字节块）。
#[derive(Debug)]
pub struct PcapStreamParser {
    /// 未消费的字节缓冲
    buf: Vec<u8>,
    /// 全局头是否已解析
    header_parsed: bool,
    /// 大端 magic（true = 按大端读多字节字段）
    big_endian: bool,
    link: LinkType,
    /// 解析失败的包计数（诊断用；流不中断）
    pub malformed_packets: u64,
    /// 因不支持链路层跳过的包计数
    pub skipped_unsupported: u64,
}

impl Default for PcapStreamParser {
    fn default() -> Self {
        Self::new()
    }
}

impl PcapStreamParser {
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            header_parsed: false,
            big_endian: false,
            link: LinkType::Ethernet,
            malformed_packets: 0,
            skipped_unsupported: 0,
        }
    }

    /// 喂入字节块，返回本次新解析出的完整 IP 报文。
    /// 字节块可任意切分（跨全局头/记录头/包体均可）。
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<IpPacket> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();

        // 1. 全局头
        if !self.header_parsed {
            if self.buf.len() < GLOBAL_HEADER_LEN {
                return out;
            }
            let magic = u32::from_le_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]);
            // 原始字节 d4c3b2a1（LE 读出 0xA1B2C3D4）= 小端文件（真机
            // tcpdump 实测形态）；a1b2c3d4（LE 读出 0xD4C3B2A1）= 大端文件
            self.big_endian = match magic {
                0xA1B2C3D4 => false, // 微秒，小端
                0xD4C3B2A1 => true,  // 微秒，大端
                0xA1B23C4D => false, // 纳秒变体，小端（时间戳语义差异不影响排序）
                0x4D3CB2A1 => true,  // 纳秒变体，大端
                _ => {
                    // 非 pcap（如 tcpdump 报错文本混入）：丢弃全部缓冲，
                    // 由服务层结合 stderr 判定失败，不在域层猜测
                    self.malformed_packets += 1;
                    self.buf.clear();
                    return out;
                }
            };
            let network = self.read_u32(20);
            self.link = LinkType::from_dlt(network);
            self.buf.drain(..GLOBAL_HEADER_LEN);
            self.header_parsed = true;
        }

        // 2. 记录循环
        loop {
            if self.buf.len() < RECORD_HEADER_LEN {
                break;
            }
            let ts_sec = self.read_u32(0) as u64;
            let ts_usec = self.read_u32(4) as u64;
            let incl_len = self.read_u32(8) as usize;
            if incl_len > MAX_PACKET_LEN || incl_len == 0 {
                // 异常长度：流已不可信，清空并计数（服务层据此提示重启抓包）
                self.malformed_packets += 1;
                self.buf.clear();
                break;
            }
            if self.buf.len() < RECORD_HEADER_LEN + incl_len {
                break; // 包体未完整，等更多数据
            }
            let packet = self.buf[RECORD_HEADER_LEN..RECORD_HEADER_LEN + incl_len].to_vec();
            self.buf.drain(..RECORD_HEADER_LEN + incl_len);

            let ts = ts_sec * 1_000_000 + ts_usec;
            if let Some(pkt) = self.parse_packet(&packet, ts) {
                out.push(pkt);
            }
        }
        out
    }

    /// 按字节序读 buf 中 offset 处的 u32（全局头解析后 buf 已 drain，
    /// 故记录头读取时 offset 相对当前 buf 起点）。
    fn read_u32(&self, offset: usize) -> u32 {
        let b = [
            self.buf[offset],
            self.buf[offset + 1],
            self.buf[offset + 2],
            self.buf[offset + 3],
        ];
        if self.big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        }
    }

    /// 解析单包：剥链路层 → IPv4 → 返回（TCP/UDP 均返回，上层按 protocol 分派）。
    fn parse_packet(&mut self, packet: &[u8], ts: u64) -> Option<IpPacket> {
        let link_len = self.link.header_len();
        if link_len == 0 && matches!(self.link, LinkType::Other(_)) {
            self.skipped_unsupported += 1;
            return None;
        }
        if packet.len() < link_len {
            self.malformed_packets += 1;
            return None;
        }

        // 链路层 → 网络层起点与 ethertype 校验
        let ip_start = match self.link {
            LinkType::Ethernet => {
                let ethertype = u16::from_be_bytes([packet[12], packet[13]]);
                if ethertype != 0x0800 {
                    return None; // 非 IPv4（ARP 0x0806 / IPv6 0x86DD 等）：跳过
                }
                14
            }
            LinkType::LinuxSll => {
                let ethertype = u16::from_be_bytes([packet[14], packet[15]]);
                if ethertype != 0x0800 {
                    return None;
                }
                16
            }
            LinkType::Null => {
                // 4 字节族头（主机字节序）：2=AF_INET
                let family = u32::from_ne_bytes([packet[0], packet[1], packet[2], packet[3]]);
                if family != 2 {
                    return None;
                }
                4
            }
            LinkType::RawIp => 0,
            LinkType::Other(_) => {
                self.skipped_unsupported += 1;
                return None;
            }
        };

        parse_ipv4(&packet[ip_start..], ts)
    }
}

/// 解析 IPv4 头 + 载荷（版本/IHL/总长校验，选项头跳过）。
fn parse_ipv4(data: &[u8], ts: u64) -> Option<IpPacket> {
    if data.len() < 20 {
        return None;
    }
    let version_ihl = data[0];
    if version_ihl >> 4 != 4 {
        return None; // 非 IPv4
    }
    let ihl = (version_ihl & 0x0F) as usize * 4;
    if ihl < 20 || data.len() < ihl {
        return None;
    }
    let total_len = u16::from_be_bytes([data[2], data[3]]) as usize;
    // total_len 可能小于实际捕获长度（截断）或大于（异常）——取小者
    let end = total_len.min(data.len());
    if end < ihl {
        return None;
    }
    let protocol = data[9];
    let mut src = [0u8; 4];
    let mut dst = [0u8; 4];
    src.copy_from_slice(&data[12..16]);
    dst.copy_from_slice(&data[16..20]);
    Some(IpPacket {
        ts_unix_micros: ts,
        src_ip: src,
        dst_ip: dst,
        protocol,
        payload: data[ihl..end].to_vec(),
    })
}

/// TCP 段（解析自 IP 载荷）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcpSegment {
    pub sport: u16,
    pub dport: u16,
    /// 序列号（u32 回绕由重组层用 wrapping 算术处理）
    pub seq: u32,
    pub ack: u32,
    /// 标志位（FIN=0x01 SYN=0x02 RST=0x04 PSH=0x08 ACK=0x10）
    pub flags: u8,
    /// TCP 载荷（已剥头与选项）
    pub payload: Vec<u8>,
}

impl TcpSegment {
    pub fn is_syn(&self) -> bool {
        self.flags & 0x02 != 0
    }
    pub fn is_fin(&self) -> bool {
        self.flags & 0x01 != 0
    }
    pub fn is_rst(&self) -> bool {
        self.flags & 0x04 != 0
    }
}

/// 解析 TCP 头（数据偏移含选项；载荷为剩余字节）。
pub fn parse_tcp(data: &[u8]) -> Option<TcpSegment> {
    if data.len() < 20 {
        return None;
    }
    let sport = u16::from_be_bytes([data[0], data[1]]);
    let dport = u16::from_be_bytes([data[2], data[3]]);
    let seq = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let ack = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    let data_offset = (data[12] >> 4) as usize * 4;
    if data_offset < 20 || data.len() < data_offset {
        return None;
    }
    let flags = data[13];
    Some(TcpSegment {
        sport,
        dport,
        seq,
        ack,
        flags,
        payload: data[data_offset..].to_vec(),
    })
}

/// IPv4 地址转点分字符串。
pub fn format_ipv4(ip: &[u8; 4]) -> String {
    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造最小 IPv4+TCP 报文（无选项）。
    fn build_tcp_packet(
        src: [u8; 4],
        dst: [u8; 4],
        sport: u16,
        dport: u16,
        seq: u32,
        flags: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let tcp_len = 20 + payload.len();
        let mut tcp = Vec::new();
        tcp.extend_from_slice(&sport.to_be_bytes());
        tcp.extend_from_slice(&dport.to_be_bytes());
        tcp.extend_from_slice(&seq.to_be_bytes());
        tcp.extend_from_slice(&0u32.to_be_bytes()); // ack
        tcp.push(0x50); // data offset = 5 words = 20 bytes
        tcp.push(flags);
        tcp.extend_from_slice(&8192u16.to_be_bytes()); // window
        tcp.extend_from_slice(&0u16.to_be_bytes()); // checksum（解析层不校验）
        tcp.extend_from_slice(&0u16.to_be_bytes()); // urgent
        tcp.extend_from_slice(payload);

        let total = 20 + tcp_len;
        let mut ip = Vec::new();
        ip.push(0x45); // version 4, IHL 5
        ip.push(0);
        ip.extend_from_slice(&(total as u16).to_be_bytes());
        ip.extend_from_slice(&0u16.to_be_bytes()); // id
        ip.extend_from_slice(&0u16.to_be_bytes()); // flags/frag
        ip.push(64); // ttl
        ip.push(6); // protocol TCP
        ip.extend_from_slice(&0u16.to_be_bytes()); // checksum
        ip.extend_from_slice(&src);
        ip.extend_from_slice(&dst);
        ip.extend_from_slice(&tcp);

        // Ethernet 封装
        let mut frame = Vec::new();
        frame.extend_from_slice(&[0xff; 6]); // dst mac
        frame.extend_from_slice(&[0x11; 6]); // src mac
        frame.extend_from_slice(&0x0800u16.to_be_bytes()); // IPv4
        frame.extend_from_slice(&ip);
        frame
    }

    /// 构造 pcap 流（全局头 + 若干记录）。
    fn build_pcap(packets: &[(&[u8], u32, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0xA1B2C3D4u32.to_le_bytes()); // magic（小端写入）
        out.extend_from_slice(&2u16.to_le_bytes()); // major
        out.extend_from_slice(&4u16.to_le_bytes()); // minor
        out.extend_from_slice(&0i32.to_le_bytes()); // thiszone
        out.extend_from_slice(&0u32.to_le_bytes()); // sigfigs
        out.extend_from_slice(&65535u32.to_le_bytes()); // snaplen
        out.extend_from_slice(&1u32.to_le_bytes()); // DLT Ethernet
        for (pkt, ts_sec, ts_usec) in packets {
            out.extend_from_slice(&ts_sec.to_le_bytes());
            out.extend_from_slice(&ts_usec.to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(pkt);
        }
        out
    }

    #[test]
    fn pcap全局头解析_以太网链路() {
        let pkt = build_tcp_packet([10, 0, 0, 1], [10, 0, 0, 2], 1234, 80, 1000, 0x18, b"GET / HTTP/1.1\r\n\r\n");
        let stream = build_pcap(&[(&pkt, 1700000000, 500)]);
        let mut p = PcapStreamParser::new();
        let out = p.feed(&stream);
        // 链路层识别正确性由 IP 解析结果间接验证：若 DLT 未按 Ethernet
        // 的 14 字节偏移剥帧，protocol/src_ip 不可能正确
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].protocol, 6);
        assert_eq!(out[0].src_ip, [10, 0, 0, 1]);
        assert_eq!(out[0].ts_unix_micros, 1700000000 * 1_000_000 + 500);
    }

    #[test]
    fn tcp段解析与载荷() {
        let pkt = build_tcp_packet([10, 0, 0, 1], [10, 0, 0, 2], 40000, 1883, 0xDEADBEEF, 0x18, b"\x10\x00");
        let stream = build_pcap(&[(&pkt, 1, 0)]);
        let mut p = PcapStreamParser::new();
        let out = p.feed(&stream);
        let seg = parse_tcp(&out[0].payload).unwrap();
        assert_eq!(seg.sport, 40000);
        assert_eq!(seg.dport, 1883);
        assert_eq!(seg.seq, 0xDEADBEEF);
        assert_eq!(seg.payload, b"\x10\x00");
        assert!(!seg.is_syn());
    }

    #[test]
    fn 跨块喂入_任意边界切分() {
        // 真实场景：spawn_streaming 按 4KB 任意边界推送字节块
        let pkt1 = build_tcp_packet([10, 0, 0, 1], [10, 0, 0, 2], 1, 1883, 100, 0x18, b"AAA");
        let pkt2 = build_tcp_packet([10, 0, 0, 2], [10, 0, 0, 1], 1883, 1, 200, 0x18, b"BBB");
        let stream = build_pcap(&[(&pkt1, 1, 0), (&pkt2, 2, 0)]);

        let mut p = PcapStreamParser::new();
        let mut total = 0;
        // 每次只喂 7 字节（刻意跨全局头/记录头/包体边界）
        for chunk in stream.chunks(7) {
            total += p.feed(chunk).len();
        }
        assert_eq!(total, 2, "任意切分应解析出全部 2 包");
    }

    #[test]
    fn 大端magic与截断包容错() {
        // 大端写入的 pcap（0xA1B2C3D4 按大端存 = 字节序 A1 B2 C3 D4）
        let pkt = build_tcp_packet([1, 2, 3, 4], [5, 6, 7, 8], 1, 80, 0, 0x10, b"");
        let mut stream = Vec::new();
        stream.extend_from_slice(&0xA1B2C3D4u32.to_be_bytes());
        stream.extend_from_slice(&2u16.to_be_bytes());
        stream.extend_from_slice(&4u16.to_be_bytes());
        stream.extend_from_slice(&0i32.to_be_bytes());
        stream.extend_from_slice(&0u32.to_be_bytes());
        stream.extend_from_slice(&65535u32.to_be_bytes());
        stream.extend_from_slice(&1u32.to_be_bytes());
        stream.extend_from_slice(&1u32.to_be_bytes()); // ts_sec
        stream.extend_from_slice(&0u32.to_be_bytes()); // ts_usec
        stream.extend_from_slice(&(pkt.len() as u32).to_be_bytes());
        stream.extend_from_slice(&(pkt.len() as u32).to_be_bytes());
        stream.extend_from_slice(&pkt);

        let mut p = PcapStreamParser::new();
        let out = p.feed(&stream);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].src_ip, [1, 2, 3, 4]);
    }

    #[test]
    fn 非ipv4跳过与udp按协议号分流() {
        // ARP（ethertype 0x0806）应被跳过
        let mut arp = vec![0xff; 12];
        arp.extend_from_slice(&0x0806u16.to_be_bytes());
        arp.extend_from_slice(&[0u8; 28]);
        let stream = build_pcap(&[(&arp, 1, 0)]);
        let mut p = PcapStreamParser::new();
        assert!(p.feed(&stream).is_empty());

        // UDP 报文（protocol 17，如真机发现的 ITC SIP 广播）应原样返回，
        // 由上层（root_capture 管线）按 protocol!=6 过滤——pcap 层不做应用层解析
        let mut udp = Vec::new();
        udp.extend_from_slice(&22343u16.to_be_bytes());
        udp.extend_from_slice(&22343u16.to_be_bytes());
        udp.extend_from_slice(&11u16.to_be_bytes()); // length
        udp.extend_from_slice(&0u16.to_be_bytes());
        udp.extend_from_slice(b"ITC");
        let mut ip = Vec::new();
        ip.push(0x45);
        ip.push(0);
        ip.extend_from_slice(&((20 + udp.len()) as u16).to_be_bytes());
        ip.extend_from_slice(&[0, 0, 0, 0, 64, 17, 0, 0]);
        ip.extend_from_slice(&[172, 16, 13, 123]);
        ip.extend_from_slice(&[255, 255, 255, 255]);
        ip.extend_from_slice(&udp);
        let mut frame = vec![0xff; 12];
        frame.extend_from_slice(&0x0800u16.to_be_bytes());
        frame.extend_from_slice(&ip);

        let stream2 = build_pcap(&[(&frame, 1, 0)]);
        let mut p2 = PcapStreamParser::new();
        let out = p2.feed(&stream2);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].protocol, 17, "UDP 应按协议号如实返回供上层过滤");
    }

    #[test]
    fn ip选项头跳过() {
        // IHL=6（24 字节头，含 4 字节选项）
        let mut pkt = build_tcp_packet([1, 1, 1, 1], [2, 2, 2, 2], 5, 6, 0, 0x10, b"X");
        // Ethernet(14) 后是 IP 头；把 IHL 改成 6 并插入 4 字节选项
        let ip_start = 14;
        pkt[ip_start] = 0x46; // version 4, IHL 6
        let total = u16::from_be_bytes([pkt[ip_start + 2], pkt[ip_start + 3]]) + 4;
        pkt[ip_start + 2..ip_start + 4].copy_from_slice(&total.to_be_bytes());
        for _ in 0..4 {
            pkt.insert(ip_start + 20, 0x01); // NOP 选项
        }
        let stream = build_pcap(&[(&pkt, 1, 0)]);
        let mut p = PcapStreamParser::new();
        let out = p.feed(&stream);
        assert_eq!(out.len(), 1);
        let seg = parse_tcp(&out[0].payload).unwrap();
        assert_eq!(seg.payload, b"X");
    }

    #[test]
    fn 异常incl_len清空缓冲不panic() {
        let mut stream = build_pcap(&[]);
        // 追加一个 incl_len 超上限的记录头
        stream.extend_from_slice(&1u32.to_le_bytes());
        stream.extend_from_slice(&0u32.to_le_bytes());
        stream.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        stream.extend_from_slice(&0u32.to_le_bytes());
        let mut p = PcapStreamParser::new();
        let out = p.feed(&stream);
        assert!(out.is_empty());
        assert_eq!(p.malformed_packets, 1);
        // 后续正常数据不再解析（缓冲已清空且流不可信）——服务层重启抓包
        assert!(p.buf.is_empty());
    }
}

