// TCP 流重组（第十一阶段 M4）：把乱序/分段/重传的 TCP 载荷按流重组为
// 有序字节流，供明文 HTTP 与 MQTT 报文解析（总指令 5.5「正确处理分片
// 粘包拆包」的数据基础）。
//
// 关键场景（真机取证确认）：tcpdump 启动时连接**早已建立**——抓到的
// 第一段数据 seq 是任意值（如 4045721900），没有 SYN 握手可参照。
// 因此支持「中途接入」：首见 seq 即基准，之前的数据视为不可得（如实
// 标注 partial），之后的按 seq 排序拼接。
//
// 实现策略（有界、防失控）：
// - 每流一个方向（client→server / server→client）独立重组；
// - 乱序段缓存于 BTreeMap<相对偏移, 载荷>，按序消费后移除；
// - 重传/重叠段自动去重（偏移+长度与已消费区间比较）；
// - 每方向缓存段数与总字节双上限（超限丢最旧段并计数，约束 3.4-7）；
// - seq 回绕用 wrapping 算术 + 相对偏移（u32 距离）处理。
//
// 纯函数无 gpui 依赖，可独立单测。

use std::collections::BTreeMap;

/// 每方向乱序缓存段数上限（超限丢最旧，背压）。
const MAX_PENDING_SEGMENTS: usize = 512;

/// 每方向乱序缓存字节上限（2MB；被动抓包可能同时有大量流，比代理
/// MAX_BODY 收紧一档防内存失控，超限丢最旧段并计数）。
const MAX_PENDING_BYTES: usize = 2 * 1024 * 1024;

/// 单方向重组器。
#[derive(Debug, Default)]
struct Direction {
    /// 基准 seq（首见数据段的 seq；中途接入语义）
    base_seq: Option<u32>,
    /// 已交付的字节数（= 下一个期望的相对偏移）
    delivered: u64,
    /// 乱序缓存（相对偏移 → 载荷）
    pending: BTreeMap<u64, Vec<u8>>,
    /// 缓存字节数（快速判上限）
    pending_bytes: usize,
    /// 因超限丢弃的段数（诊断）
    pub dropped_segments: u64,
}

impl Direction {
    /// 喂入一段载荷（seq 为 TCP 段序列号），返回新就绪的有序字节。
    /// 返回 None 表示该段是重传/纯重叠（无新数据）。
    fn push(&mut self, seq: u32, payload: &[u8]) -> Option<Vec<u8>> {
        if payload.is_empty() {
            return None;
        }
        let base = match self.base_seq {
            Some(b) => b,
            None => {
                self.base_seq = Some(seq);
                seq
            }
        };
        // 相对偏移（seq 回绕安全：wrapping_sub 后按 u32 距离取正）
        let rel = seq.wrapping_sub(base) as u64;

        // 完全落在已交付区间 → 重传，丢弃
        if rel + payload.len() as u64 <= self.delivered {
            return None;
        }
        // 与已交付部分重叠 → 截掉重叠前缀
        let (rel, payload) = if rel < self.delivered {
            let skip = (self.delivered - rel) as usize;
            if skip >= payload.len() {
                return None;
            }
            (self.delivered, &payload[skip..])
        } else {
            (rel, payload)
        };

        // 恰好接上 → 直接交付并连锁冲刷后续缓存
        if rel == self.delivered {
            let mut out = payload.to_vec();
            self.delivered += out.len() as u64;
            // 连锁：pending 中接续的段依次就绪
            while let Some(next) = self.pending.remove(&self.delivered) {
                self.pending_bytes -= next.len();
                self.delivered += next.len() as u64;
                out.extend_from_slice(&next);
            }
            return Some(out);
        }

        // 乱序：缓存等待（同偏移重传覆盖旧的）
        if let Some(old) = self.pending.insert(rel, payload.to_vec()) {
            self.pending_bytes -= old.len();
        }
        self.pending_bytes += payload.len();
        self.enforce_limits();
        None
    }

    /// 上限执行：段数/字节超限时丢最旧段（约束 3.4-7 有界缓存）。
    fn enforce_limits(&mut self) {
        while self.pending.len() > MAX_PENDING_SEGMENTS || self.pending_bytes > MAX_PENDING_BYTES {
            let Some((&k, v)) = self.pending.first_key_value() else {
                break;
            };
            let len = v.len();
            self.pending.remove(&k);
            self.pending_bytes -= len;
            self.dropped_segments += 1;
        }
    }
}

/// TCP 流（五元组双向）重组器。
#[derive(Debug)]
pub struct TcpFlow {
    /// client→server 方向
    up: Direction,
    /// server→client 方向
    down: Direction,
    /// 已确认的 client 侧（首见 SYN 源或首见载荷段源；方向判定状态）
    client: Option<([u8; 4], u16)>,
    /// 连接是否已见 FIN/RST（结束后保留流用于收尾解析，服务层定期清理）
    pub closed: bool,
}

impl Default for TcpFlow {
    fn default() -> Self {
        Self::new()
    }
}

impl TcpFlow {
    pub fn new() -> Self {
        Self {
            up: Direction::default(),
            down: Direction::default(),
            client: None,
            closed: false,
        }
    }

    /// 喂入一个 TCP 段。outgoing=true 表示 client→server 方向
    /// （由调用方按「哪端是客户端」判定——中途接入时按首见 SYN 方向
    /// 或端口启发式，见 TcpFlowTable）。
    /// 返回 (上行就绪字节, 下行就绪字节)——各自 Option，None 表示无新数据。
    pub fn push(&mut self, outgoing: bool, seq: u32, fin: bool, payload: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        if fin {
            self.closed = true;
        }
        if outgoing {
            (self.up.push(seq, payload), None)
        } else {
            (None, self.down.push(seq, payload))
        }
    }

    /// 方向上是否有未交付的乱序缓存（连接关闭后冲刷判断用）。
    pub fn has_pending(&self) -> bool {
        !self.up.pending.is_empty() || !self.down.pending.is_empty()
    }

    /// 累计丢弃段数（诊断/统计条）。
    pub fn dropped_segments(&self) -> u64 {
        self.up.dropped_segments + self.down.dropped_segments
    }
}

/// 流表：五元组 → TcpFlow，负责方向判定与生命周期。方向判定状态存于
/// TcpFlow 内部（调用方无需管理额外的 metas 映射）。
///
/// 方向判定（中途接入无 SYN 时的启发式，真机取证场景）：
/// - 见过 SYN（无 ACK）的发起方 = client（权威）；
/// - 否则以**首见段**的源端为 client（被动抓包从任意时刻开始，
///   首个带载荷的段方向即视为上行——对 HTTP/MQTT 请求-响应模型足够：
///   请求先行的概率极高；MQTT 长连接心跳 PINGREQ 也是客户端先发）。
#[derive(Debug, Default)]
pub struct TcpFlowTable {
    flows: std::collections::HashMap<FlowKey, TcpFlow>,
    /// 活跃流上限（超限丢最旧关闭流；防长跑失控）
    max_flows: usize,
}

/// 五元组键（规范化：ip_lo/port_lo 在前，保证双向同键）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlowKey {
    pub ip_a: [u8; 4],
    pub port_a: u16,
    pub ip_b: [u8; 4],
    pub port_b: u16,
}

impl FlowKey {
    /// 由源/目的构造规范化键（小端在前，双向查同一 key）。
    pub fn new(src: [u8; 4], sport: u16, dst: [u8; 4], dport: u16) -> Self {
        if (src, sport) <= (dst, dport) {
            Self { ip_a: src, port_a: sport, ip_b: dst, port_b: dport }
        } else {
            Self { ip_a: dst, port_a: dport, ip_b: src, port_b: sport }
        }
    }

    /// 该源端是否是键的 A 端（方向判定的辅助）。
    pub fn is_a_side(&self, src: [u8; 4], sport: u16) -> bool {
        self.ip_a == src && self.port_a == sport
    }
}

impl TcpFlowTable {
    pub fn new() -> Self {
        Self {
            flows: std::collections::HashMap::new(),
            max_flows: 1024,
        }
    }

    /// 喂入 IP 报文中的 TCP 段，返回 (key, outgoing, 上行就绪, 下行就绪)。
    /// 调用方据 outgoing 与就绪字节做协议解析。
    pub fn push_segment(
        &mut self,
        src: [u8; 4],
        dst: [u8; 4],
        seg: &super::pcap::TcpSegment,
    ) -> (FlowKey, bool, Option<Vec<u8>>, Option<Vec<u8>>) {
        let key = FlowKey::new(src, seg.sport, dst, seg.dport);
        let flow = self.flows.entry(key).or_default();

        // 方向判定（状态存于流内）
        if seg.is_syn() && seg.ack == 0 {
            // SYN（无 ACK）= 连接发起方，权威判定
            flow.client = Some((src, seg.sport));
        } else if flow.client.is_none() && !seg.payload.is_empty() {
            // 中途接入：首见载荷段的源视为 client
            flow.client = Some((src, seg.sport));
        }
        let outgoing = match flow.client {
            Some((cip, cport)) => (cip, cport) == (src, seg.sport),
            None => key.is_a_side(src, seg.sport), // 无任何载荷信息：A 端约定
        };

        if seg.is_rst() {
            flow.closed = true;
        }
        let (up, down) = flow.push(outgoing, seg.seq, seg.is_fin(), &seg.payload);
        (key, outgoing, up, down)
    }

    /// 关闭的流清理（服务层在连接结束后调用：MQTT DISCONNECT / HTTP
    /// Connection: close / FIN+缓存已空）。保留活跃流。
    pub fn prune_closed(&mut self) -> usize {
        let before = self.flows.len();
        self.flows.retain(|_k, f| !(f.closed && !f.has_pending()));
        before - self.flows.len()
    }

    /// 流数上限执行（超限先清关闭流，仍超则按 key 排序清最旧——HashMap
    /// 无插入序，排序保证确定性）。
    pub fn enforce_limit(&mut self) {
        if self.flows.len() <= self.max_flows {
            return;
        }
        self.prune_closed();
        if self.flows.len() <= self.max_flows {
            return;
        }
        let mut keys: Vec<FlowKey> = self.flows.keys().copied().collect();
        keys.sort_by_key(|k| (k.ip_a, k.port_a, k.ip_b, k.port_b));
        let excess = self.flows.len() - self.max_flows;
        for k in keys.into_iter().take(excess) {
            self.flows.remove(&k);
        }
    }

    pub fn flow_count(&self) -> usize {
        self.flows.len()
    }

    /// 全部流的乱序缓存丢弃段数之和（背压可观测；UI 统计条展示）。
    pub fn total_dropped_segments(&self) -> u64 {
        self.flows.values().map(|f| f.dropped_segments()).sum()
    }

    pub fn get(&self, key: &FlowKey) -> Option<&TcpFlow> {
        self.flows.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(sport: u16, dport: u16, seq: u32, flags: u8, payload: &[u8]) -> crate::domain::pcap::TcpSegment {
        crate::domain::pcap::TcpSegment {
            sport,
            dport,
            seq,
            ack: 0,
            flags,
            payload: payload.to_vec(),
        }
    }

    #[test]
    fn 顺序段直接交付() {
        let mut f = TcpFlow::new();
        let (up, _) = f.push(true, 1000, false, b"hello ");
        assert_eq!(up.unwrap(), b"hello ");
        let (up, _) = f.push(true, 1006, false, b"world");
        assert_eq!(up.unwrap(), b"world");
    }

    #[test]
    fn 乱序段缓存后连锁冲刷() {
        let mut f = TcpFlow::new();
        // 中途接入：首见段即基准，立即交付
        let (up, _) = f.push(true, 1000, false, b"base0123");
        assert_eq!(up.unwrap(), b"base0123"); // delivered=8
        // 先到 seq 1014（乱序，1008..1014 有缺口）→ 缓存不交付
        let (up, _) = f.push(true, 1014, false, b"world");
        assert!(up.is_none(), "乱序段不应立即交付");
        // 补上 1008..1014 → 与缓存的 1014 段连锁就绪
        let (up, _) = f.push(true, 1008, false, b"hello ");
        assert_eq!(up.unwrap(), b"hello world");
        assert!(!f.has_pending());
    }

    #[test]
    fn 重传与重叠去重() {
        let mut f = TcpFlow::new();
        let (up, _) = f.push(true, 1000, false, b"abcdef");
        assert_eq!(up.unwrap(), b"abcdef");
        // 完全重传
        assert!(f.push(true, 1000, false, b"abcdef").0.is_none());
        // 部分重叠：只交付新尾部
        let (up, _) = f.push(true, 1003, false, b"defgh");
        assert_eq!(up.unwrap(), b"gh");
    }

    #[test]
    fn 中途接入_任意基准seq() {
        // 真机取证场景：首见 seq=4045721900（连接早已建立）
        let mut f = TcpFlow::new();
        let (up, _) = f.push(true, 4045721900, false, b"GET /api HTTP/1.1\r\n");
        assert_eq!(up.unwrap(), b"GET /api HTTP/1.1\r\n");
        // 续段按回绕算术拼接
        let next_seq = 4045721900u32.wrapping_add(19);
        let (up, _) = f.push(true, next_seq, false, b"\r\n");
        assert_eq!(up.unwrap(), b"\r\n");
    }

    #[test]
    fn seq回绕安全() {
        let mut f = TcpFlow::new();
        let start = u32::MAX - 3; // 跨过 2^32 边界
        let (up, _) = f.push(true, start, false, b"AAAA");
        assert_eq!(up.unwrap(), b"AAAA");
        let (up, _) = f.push(true, start.wrapping_add(4), false, b"BBBB");
        assert_eq!(up.unwrap(), b"BBBB");
    }

    #[test]
    fn 双向独立重组() {
        let mut f = TcpFlow::new();
        let (up, down) = f.push(true, 100, false, b"REQ");
        assert_eq!(up.unwrap(), b"REQ");
        assert!(down.is_none());
        let (up, down) = f.push(false, 500, false, b"RESP");
        assert!(up.is_none());
        assert_eq!(down.unwrap(), b"RESP");
    }

    #[test]
    fn 流表方向判定_syn权威与中途启发() {
        let mut table = TcpFlowTable::new();
        
        let c = [172, 16, 14, 9];
        let s = [172, 16, 14, 170];

        // 场景1：见到 SYN → 发起方为 client
        table.push_segment(c, s, &seg(56418, 80, 1000, 0x02, b"")); // SYN
        let (_, outgoing, _, _) =
            table.push_segment(c, s, &seg(56418, 80, 1001, 0x18, b"GET / HTTP/1.1"));
        assert!(outgoing, "SYN 源的方向应判定为上行");
        let (_, outgoing2, _, _) =
            table.push_segment(s, c, &seg(80, 56418, 9000, 0x18, b"HTTP/1.1 200"));
        assert!(!outgoing2, "服务端响应应为下行");

        // 场景2：中途接入（无 SYN，首见载荷段定方向）
        let mut table2 = TcpFlowTable::new();
        
        let (_, out, up, _) = table2.push_segment(
            c,
            s,
            &seg(40000, 1883, 777, 0x18, b"\x10\x0e\x00\x04mqtt"),
        );
        assert!(out && up.is_some(), "首见载荷段源 = client 上行");
    }

    #[test]
    fn 流key规范化_双向同键() {
        let k1 = FlowKey::new([1, 1, 1, 1], 100, [2, 2, 2, 2], 200);
        let k2 = FlowKey::new([2, 2, 2, 2], 200, [1, 1, 1, 1], 100);
        assert_eq!(k1, k2);
    }

    #[test]
    fn 关闭流清理与上限() {
        let mut table = TcpFlowTable::new();
        
        let c = [10, 0, 0, 1];
        let s = [10, 0, 0, 2];
        table.push_segment(c, s, &seg(1, 80, 10, 0x18, b"data"));
        assert_eq!(table.flow_count(), 1);
        // FIN 后且缓存空 → 可清理
        table.push_segment(c, s, &seg(1, 80, 14, 0x11, b"")); // FIN+ACK
        assert_eq!(table.prune_closed(), 1);
        assert_eq!(table.flow_count(), 0);
    }

    #[test]
    fn 乱序缓存超限丢弃最旧() {
        let mut f = TcpFlow::new();
        // 先建立基准（seq 0 交付），再制造带缺口的乱序段填缓存
        let _ = f.push(true, 0, false, b"base"); // delivered=4
        // 从 rel=1000 起，每段间隔 100（远大于 10 字节载荷 → 全部留缓存等缺口）
        for i in 0..600u32 {
            f.push(true, 1000 + i * 100, false, b"0123456789");
        }
        assert!(f.dropped_segments() > 0, "超限应丢段");
        assert!(f.up.pending.len() <= MAX_PENDING_SEGMENTS);
        assert!(f.up.pending_bytes <= MAX_PENDING_BYTES);
    }
}
