// RootCapturePipeline：tcpdump 被动抓包的字节→记录管线（第十一阶段 M4）。
// Domain 层：纯字节变换，零 gpui 依赖，可独立单测（服务层只管进程生命周期）。
//
// 数据流（总指令 5.7 统一模型，被动捕获与代理记录同构）：
//   adb exec-out su 0 sh -c 'tcpdump -i <iface> -U -w - -s 0 <BPF> 2>/dev/null'
//   → PcapStreamParser（增量解帧，Ethernet/IPv4/TCP）
//   → TcpFlowTable（五元组流重组：中途接入/乱序/重传安全）
//   → 每流协议判定与解析：
//      · MQTT 端口（用户配置 + 标准 1883）→ MqttStreamParser（14 类报文）
//      · TLS ClientHello → 只记握手元数据（SNI/ALPN/目标，
//        decrypt=NotViaProxy：直连 HTTPS 不经系统代理，代理模式不可见；
//        红线——不解密、不把加密数据伪装成明文）
//      · 其余 → HttpStreamParser（上行请求/下行响应，keep-alive 顺序配对，
//        中途接入重同步）
//   → CaptureRecord（mode=Tcpdump/实时抓包或 FileReplay/本地 pcap 回放，
//     与代理记录同一模型/UI）
//
// 设备端命令必须 `2>/dev/null`（真机实测：tcpdump 的 stderr 提示文本会
// 混入 stdout 二进制流污染 pcap，解析器 malformed 检测会拒收整条流）。
//
// 无 gpui 依赖（纯字节变换），可独立单测；服务层只管进程生命周期与入库。
// 内存有界：流表/解析器数量上限 + 每流缓冲上限（超限丢最旧并计数）。

use std::collections::{HashMap, VecDeque};

use crate::domain::http_stream::{HttpStreamMessage, HttpStreamParser, HttpStreamRole};
use crate::domain::mqtt::MqttStreamParser;
use crate::domain::net_capture::{
    decode_http_payload, extract_sensitive_headers, mask_capture_headers, rebuild_url, CaptureMode,
    CaptureRecord, DecryptStatus, HeaderList, HttpCapture, MqttCapture, TlsMeta,
};
use crate::domain::pcap::{format_ipv4, parse_tcp, PcapStreamParser};
use crate::domain::tcp_stream::{FlowKey, TcpFlowTable};
use crate::domain::tls_hello::{looks_like_tls, probe_client_hello};

/// 每条流的协议解析状态（首见时按端口判定，TLS 由首段字节改写）。
enum FlowProtocol {
    Mqtt {
        up: MqttStreamParser,
        down: MqttStreamParser,
        /// CONNECT 报文的 Client ID（同流后续报文复用标注）
        client_id: Option<String>,
    },
    Http {
        up: HttpStreamParser,
        down: HttpStreamParser,
        /// 已解析待配对的请求（keep-alive 顺序配对；有界）
        pending_requests: VecDeque<PendingRequest>,
    },
    /// TLS 流：ClientHello 元数据已记录，后续字节忽略（不解密，红线）
    TlsRecorded,
}

/// 待配对请求（被动捕获无事务 ID，按到达顺序配对）。
struct PendingRequest {
    ts_unix_micros: u64,
    method: String,
    target: String,
    headers: HeaderList,
    body: Vec<u8>,
    server_addr: String,
    client_addr: String,
}

/// 每流待配对请求上限（只请求不响应的流防积压；超限丢最旧并入库）。
const MAX_PENDING_REQUESTS: usize = 64;

/// 流解析器上限（与 TcpFlowTable 流上限一致）。
const MAX_FLOW_PARSERS: usize = 1024;

/// tcpdump 字节流 → CaptureRecord 管线。
pub struct RootCapturePipeline {
    pcap: PcapStreamParser,
    flows: TcpFlowTable,
    parsers: HashMap<FlowKey, FlowProtocol>,
    /// MQTT 判定端口集（用户配置 + 标准 1883）
    mqtt_ports: Vec<u16>,
    /// 记录来源标注（实时抓包 Tcpdump / 本地文件回放 FileReplay，M5）
    mode: CaptureMode,
    /// 统计（UI 状态条/诊断，如实可观测）
    pub stats: PipelineStats,
}

/// 管线统计。
#[derive(Debug, Default, Clone, Copy)]
pub struct PipelineStats {
    pub ip_packets: u64,
    pub tcp_segments: u64,
    pub mqtt_records: u64,
    pub http_records: u64,
    pub tls_records: u64,
    /// pcap 层损坏计数（>0 说明流被污染，服务层据此提示重启抓包）
    pub pcap_malformed: u64,
    /// HTTP 重同步跳过字节（中途接入的可观测量）
    pub http_resync_bytes: u64,
    /// MQTT 重同步跳过字节
    pub mqtt_resync_bytes: u64,
    /// 当前活跃 TCP 流数（UI 状态条：抓包覆盖面观测）
    pub active_flows: usize,
    /// 因乱序缓存超限丢弃的 TCP 段数（背压可观测；>0 说明流量过猛）
    pub dropped_segments: u64,
}

impl RootCapturePipeline {
    pub fn new(mqtt_ports: Vec<u16>) -> Self {
        Self::with_mode(mqtt_ports, CaptureMode::Tcpdump)
    }

    /// 指定记录来源的构造（M5 文件回放传 CaptureMode::FileReplay）。
    pub fn with_mode(mqtt_ports: Vec<u16>, mode: CaptureMode) -> Self {
        let mut ports = mqtt_ports;
        // 标准明文 MQTT 端口恒在判定集（用户端口是追加，不替换默认）
        if !ports.contains(&1883) {
            ports.push(1883);
        }
        Self {
            pcap: PcapStreamParser::new(),
            flows: TcpFlowTable::new(),
            parsers: HashMap::new(),
            mqtt_ports: ports,
            mode,
            stats: PipelineStats::default(),
        }
    }

    /// 喂入 tcpdump stdout 字节块，返回新产出的记录（数据驱动，零轮询）。
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<CaptureRecord> {
        let mut out = Vec::new();
        for pkt in self.pcap.feed(chunk) {
            self.stats.ip_packets += 1;
            if pkt.protocol != 6 {
                // M4 只处理 TCP：UDP（如设备发现的 ITC 广播）非 HTTP/MQTT，
                // 超出总指令 5.5/5.6 范围（PROGRESS R2 诊断已记录）
                continue;
            }
            let Some(seg) = parse_tcp(&pkt.payload) else {
                continue;
            };
            self.stats.tcp_segments += 1;

            let (key, outgoing, up_ready, down_ready) =
                self.flows.push_segment(pkt.src_ip, pkt.dst_ip, &seg);

            // 首见流：按端口判定协议（TLS 在首段上行字节时改写状态）
            if !self.parsers.contains_key(&key) {
                let protocol = if self.is_mqtt_port(&key) {
                    FlowProtocol::Mqtt {
                        up: MqttStreamParser::new(),
                        down: MqttStreamParser::new(),
                        client_id: None,
                    }
                } else {
                    FlowProtocol::Http {
                        up: HttpStreamParser::new(HttpStreamRole::Request),
                        down: HttpStreamParser::new(HttpStreamRole::Response),
                        pending_requests: VecDeque::new(),
                    }
                };
                self.parsers.insert(key, protocol);
                self.enforce_parser_limit();
            }

            // 方向已判定：outgoing 段的源端 = 客户端
            let (client_ip, server_ip) = if outgoing {
                (pkt.src_ip, pkt.dst_ip)
            } else {
                (pkt.dst_ip, pkt.src_ip)
            };
            let (client_port, server_port) = if outgoing {
                (seg.sport, seg.dport)
            } else {
                (seg.dport, seg.sport)
            };
            let addrs = Addrs {
                client: format!("{}:{}", format_ipv4(&client_ip), client_port),
                server: format!("{}:{}", format_ipv4(&server_ip), server_port),
            };

            let ts_micros = pkt.ts_unix_micros;
            if let Some(bytes) = up_ready {
                out.extend(self.on_bytes(key, true, bytes, ts_micros, &addrs));
            }
            if let Some(bytes) = down_ready {
                out.extend(self.on_bytes(key, false, bytes, ts_micros, &addrs));
            }

            // 流关闭：冲刷 EOF 界定响应 + 未配对请求，并清理该流解析器
            let closed = self
                .flows
                .get(&key)
                .map(|f| f.closed && !f.has_pending())
                .unwrap_or(false);
            if closed {
                out.extend(self.finish_flow(key));
            }
        }
        self.stats.pcap_malformed = self.pcap.malformed_packets;
        // 兜底清理（FIN 未成对/RST 缺失的流）
        self.flows.prune_closed();
        self.flows.enforce_limit();
        self.stats.active_flows = self.flows.flow_count();
        self.stats.dropped_segments = self.flows.total_dropped_segments();
        out
    }

    /// 抓包停止：冲刷全部流的 EOF 暂存与未配对请求（最后一批记录不丢）。
    pub fn finish_all(&mut self) -> Vec<CaptureRecord> {
        let mut out = Vec::new();
        let keys: Vec<FlowKey> = self.parsers.keys().copied().collect();
        for key in keys {
            out.extend(self.finish_flow(key));
        }
        out
    }

    fn is_mqtt_port(&self, key: &FlowKey) -> bool {
        self.mqtt_ports.contains(&key.port_a) || self.mqtt_ports.contains(&key.port_b)
    }

    /// 处理一个方向的重组字节（协议分派）。时间戳取自 pcap 记录
    /// （抓包时刻，权威来源），不需要外部传当前时间。
    fn on_bytes(
        &mut self,
        key: FlowKey,
        outgoing: bool,
        bytes: Vec<u8>,
        ts_micros: u64,
        addrs: &Addrs,
    ) -> Vec<CaptureRecord> {
        // TLS 探测先行（需改写流状态，与下面的解构借用互斥，故独立处理）
        if outgoing && !self.is_mqtt_port(&key) && looks_like_tls(&bytes) {
            if let Some(proto) = self.parsers.get_mut(&key) {
                if matches!(proto, FlowProtocol::TlsRecorded) {
                    return Vec::new();
                }
                if let Some(hello) = probe_client_hello(&bytes) {
                    *proto = FlowProtocol::TlsRecorded;
                    self.stats.tls_records += 1;
                    return vec![build_tls_record(
                        &hello,
                        ts_micros,
                        &addrs.server,
                        self.mode,
                    )];
                }
            }
        }

        let Some(proto) = self.parsers.get_mut(&key) else {
            return Vec::new();
        };
        match proto {
            FlowProtocol::TlsRecorded => Vec::new(),
            FlowProtocol::Mqtt { up, down, client_id } => {
                let parser = if outgoing { up } else { down };
                let mut out = Vec::new();
                for m in parser.feed(&bytes) {
                    if m.client_id.is_some() {
                        *client_id = m.client_id.clone();
                    }
                    out.push(build_mqtt_record(
                        &m,
                        ts_micros,
                        &addrs.server,
                        client_id.as_deref(),
                        outgoing,
                        self.mode,
                    ));
                    self.stats.mqtt_records += 1;
                }
                out
            }
            FlowProtocol::Http { up, down, pending_requests } => {
                let parser = if outgoing { up } else { down };
                let mut out = Vec::new();
                for msg in parser.feed(&bytes) {
                    match msg {
                        HttpStreamMessage::Request { method, target, headers, body } => {
                            if !outgoing {
                                // 下行方向解析出"请求"是重同步歧义，忽略
                                continue;
                            }
                            pending_requests.push_back(PendingRequest {
                                ts_unix_micros: ts_micros,
                                method,
                                target,
                                headers,
                                body,
                                server_addr: addrs.server.clone(),
                                client_addr: addrs.client.clone(),
                            });
                            while pending_requests.len() > MAX_PENDING_REQUESTS {
                                if let Some(dropped) = pending_requests.pop_front() {
                                    // 无响应的最旧请求也如实入库（status=None，
                                    // 与代理模式「上游无响应」同语义）
                                    out.push(build_http_record(dropped, None, None, self.mode));
                                    self.stats.http_records += 1;
                                }
                            }
                        }
                        HttpStreamMessage::Response { status, headers, body, .. } => {
                            if outgoing {
                                continue; // 上行方向不应有响应（歧义忽略）
                            }
                            let record = match pending_requests.pop_front() {
                                Some(req) => build_http_record(
                                    req,
                                    Some((status, headers, body)),
                                    Some(ts_micros),
                                    self.mode,
                                ),
                                // 中途接入只抓到响应半边：如实标注单独入库
                                None => build_orphan_response_record(
                                    status,
                                    headers,
                                    body,
                                    ts_micros,
                                    addrs,
                                    self.mode,
                                ),
                            };
                            out.push(record);
                            self.stats.http_records += 1;
                        }
                    }
                }
                out
            }
        }
    }

    /// 流关闭冲刷：EOF 界定响应配对 + 未配对请求入库 + 汇总重同步计数。
    fn finish_flow(&mut self, key: FlowKey) -> Vec<CaptureRecord> {
        let mut out = Vec::new();
        let Some(proto) = self.parsers.remove(&key) else {
            return out;
        };
        match proto {
            FlowProtocol::Http { mut up, mut down, mut pending_requests } => {
                self.stats.http_resync_bytes += up.resync_skips + down.resync_skips;
                for msg in down.finish() {
                    if let HttpStreamMessage::Response { status, headers, body, .. } = msg {
                        if let Some(req) = pending_requests.pop_front() {
                            out.push(build_http_record(
                                req,
                                Some((status, headers, body)),
                                None,
                                self.mode,
                            ));
                            self.stats.http_records += 1;
                        }
                    }
                }
                // 剩余未配对请求（服务端未响应/抓包中途停止）：如实入库
                while let Some(req) = pending_requests.pop_front() {
                    out.push(build_http_record(req, None, None, self.mode));
                    self.stats.http_records += 1;
                }
                let _ = &mut up;
            }
            FlowProtocol::Mqtt { up, down, .. } => {
                self.stats.mqtt_resync_bytes +=
                    up.malformed_skips + down.malformed_skips;
            }
            FlowProtocol::TlsRecorded => {}
        }
        out
    }

    fn enforce_parser_limit(&mut self) {
        if self.parsers.len() <= MAX_FLOW_PARSERS {
            return;
        }
        // 与流表同策略：按 key 排序移除（HashMap 无插入序，排序保证确定性）
        let mut keys: Vec<FlowKey> = self.parsers.keys().copied().collect();
        keys.sort_by_key(|k| (k.ip_a, k.port_a, k.ip_b, k.port_b));
        let excess = self.parsers.len() - MAX_FLOW_PARSERS;
        for k in keys.into_iter().take(excess) {
            self.parsers.remove(&k);
        }
    }
}

/// 五元组的可读地址对（方向判定后：客户端/服务端明确）。
struct Addrs {
    client: String,
    server: String,
}

/// TLS 握手元数据记录（被动抓包发现的直连 HTTPS——代理模式看不见的部分；
/// 只记元数据，不解密）。
fn build_tls_record(
    hello: &crate::domain::tls_hello::ClientHelloInfo,
    ts_micros: u64,
    server_addr: &str,
    mode: CaptureMode,
) -> CaptureRecord {
    let alpn = if hello.alpn.is_empty() {
        String::new()
    } else {
        format!("；ALPN: {}", hello.alpn.join(","))
    };
    // 疑似 MQTT over TLS 识别（M5 评估结论 D-037：不解密，只做元数据标注）——
    // 8883 是 MQTT over TLS 标准端口；ALPN "mqtt" 是显式声明。两者任一命中
    // 即在 note 追加提示，让用户在列表能识别这类加密 MQTT 连接。
    let mqtt_tls_hint = if server_addr.ends_with(":8883")
        || hello.alpn.iter().any(|a| a.eq_ignore_ascii_case("mqtt"))
    {
        "；疑似 MQTT over TLS（加密，未解密——见 D-037 评估）"
    } else {
        ""
    };
    CaptureRecord::Tls(Box::new(TlsMeta {
        timestamp_unix: ts_micros / 1_000_000,
        sni: hello.sni.clone(),
        target: server_addr.to_string(),
        duration_ms: 0,
        tls_version: None,
        cert_subject: None,
        mode,
        decrypt: DecryptStatus::NotViaProxy,
        note: Some(format!(
            "被动抓包发现的直连 TLS（未经系统代理，代理模式不可见）；仅记录握手元数据，不解密{alpn}{mqtt_tls_hint}"
        )),
    }))
}

/// 组装 HTTP 记录（被动捕获的明文 HTTP：内容完整可读 = Decrypted 语义；
/// mode 区分来源（抓包/文件回放），UI 不分裂——总指令 5.7）。
fn build_http_record(
    req: PendingRequest,
    resp: Option<(u16, HeaderList, Vec<u8>)>,
    resp_ts_micros: Option<u64>,
    mode: CaptureMode,
) -> CaptureRecord {
    let (url, host, path) = rebuild_url(&req.target, &req.headers, false);
    let req_decoded = decode_http_payload(&req.headers, &req.body, req.body.len());
    let duration_ms = resp_ts_micros
        .map(|t| t.saturating_sub(req.ts_unix_micros) / 1000)
        .unwrap_or(0);

    let empty_headers: HeaderList = Vec::new();
    let (status, resp_headers, resp_decoded) = match &resp {
        Some((status, headers, body)) => (
            Some(*status),
            headers.clone(),
            decode_http_payload(headers, body, body.len()),
        ),
        None => (
            None,
            Vec::new(),
            decode_http_payload(&empty_headers, &[], 0),
        ),
    };

    CaptureRecord::Http(Box::new(HttpCapture {
        timestamp_unix: req.ts_unix_micros / 1_000_000,
        method: req.method,
        url,
        host,
        path,
        request_headers: mask_capture_headers(req.headers.clone()),
        // 敏感头原值明文仅内存保留（serde skip）：供「填入 API 调试」还原
        raw_sensitive_headers: extract_sensitive_headers(&req.headers),
        request_body: req_decoded.text,
        request_body_note: req_decoded.note,
        status,
        response_headers: mask_capture_headers(resp_headers),
        response_body: resp_decoded.text,
        response_body_note: resp_decoded.note.or_else(|| {
            if resp.is_none() {
                Some("未捕获到响应（抓包期间服务端未回复或连接已中断）".to_string())
            } else {
                None
            }
        }),
        duration_ms,
        request_size: req_decoded.decoded_len as u64,
        response_size: resp_decoded.decoded_len as u64,
        mode,
        decrypt: DecryptStatus::Decrypted,
        is_https: false,
        client_addr: Some(req.client_addr),
        server_addr: Some(req.server_addr),
    }))
}

/// 无请求的孤立响应（中途接入只抓到响应半边）：如实标注不冒充完整事务。
fn build_orphan_response_record(
    status: u16,
    headers: HeaderList,
    body: Vec<u8>,
    ts_micros: u64,
    addrs: &Addrs,
    mode: CaptureMode,
) -> CaptureRecord {
    let decoded = decode_http_payload(&headers, &body, body.len());
    CaptureRecord::Http(Box::new(HttpCapture {
        timestamp_unix: ts_micros / 1_000_000,
        method: "（未捕获）".to_string(),
        url: format!("http://{}（请求在抓包开始前已发出）", addrs.server),
        host: addrs.server.clone(),
        path: String::new(),
        request_headers: Vec::new(),
        raw_sensitive_headers: Vec::new(),
        request_body: None,
        request_body_note: Some("中途接入：仅捕获到响应半边".to_string()),
        status: Some(status),
        response_headers: mask_capture_headers(headers),
        response_body: decoded.text,
        response_body_note: decoded.note,
        duration_ms: 0,
        request_size: 0,
        response_size: decoded.decoded_len as u64,
        mode,
        decrypt: DecryptStatus::Decrypted,
        is_https: false,
        client_addr: Some(addrs.client.clone()),
        server_addr: Some(addrs.server.clone()),
    }))
}

/// 组装 MQTT 记录（payload 文本性判定：合法 UTF-8 且无异常控制字符）。
fn build_mqtt_record(
    m: &crate::domain::mqtt::MqttMessage,
    ts_micros: u64,
    broker: &str,
    client_id: Option<&str>,
    outgoing: bool,
    mode: CaptureMode,
) -> CaptureRecord {
    let (payload_text, is_text) = match &m.payload {
        Some(bytes) => match std::str::from_utf8(bytes) {
            Ok(s)
                if !s
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') =>
            {
                (Some(s.to_string()), true)
            }
            _ => (Some(format!("（二进制 {} 字节）", bytes.len())), false),
        },
        None => (None, true),
    };
    CaptureRecord::Mqtt(Box::new(MqttCapture {
        timestamp_unix: ts_micros / 1_000_000,
        broker: broker.to_string(),
        client_id: m.client_id.clone().or_else(|| client_id.map(|s| s.to_string())),
        outgoing,
        packet_type: m.packet_type,
        topic: m.topic.clone(),
        qos: m.qos,
        retain: m.retain,
        dup: m.dup,
        payload: payload_text,
        payload_is_text: is_text,
        mode,
        status_note: m
            .detail
            .clone()
            .unwrap_or_else(|| "明文 TCP 被动捕获".to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::net_capture::MqttPacketType;

    /// 构造 pcap 流（全局头 + 记录），小端 Ethernet（真机 tcpdump 形态）。
    fn pcap_of(packets: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0xA1B2C3D4u32.to_le_bytes());
        out.extend_from_slice(&[2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&65535u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        for (i, pkt) in packets.iter().enumerate() {
            out.extend_from_slice(&(1_700_000_000u32 + i as u32).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(pkt);
        }
        out
    }

    fn tcp_frame(
        src: [u8; 4],
        dst: [u8; 4],
        sport: u16,
        dport: u16,
        seq: u32,
        flags: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut tcp = Vec::new();
        tcp.extend_from_slice(&sport.to_be_bytes());
        tcp.extend_from_slice(&dport.to_be_bytes());
        tcp.extend_from_slice(&seq.to_be_bytes());
        tcp.extend_from_slice(&0u32.to_be_bytes());
        tcp.push(0x50); // data offset 20
        tcp.push(flags);
        tcp.extend_from_slice(&8192u16.to_be_bytes());
        tcp.extend_from_slice(&0u16.to_be_bytes());
        tcp.extend_from_slice(&0u16.to_be_bytes());
        tcp.extend_from_slice(payload);

        let total = 20 + tcp.len();
        let mut ip = Vec::new();
        ip.push(0x45);
        ip.push(0);
        ip.extend_from_slice(&(total as u16).to_be_bytes());
        ip.extend_from_slice(&[0, 0, 0, 0, 64, 6, 0, 0]);
        ip.extend_from_slice(&src);
        ip.extend_from_slice(&dst);
        ip.extend_from_slice(&tcp);

        let mut frame = Vec::new();
        frame.extend_from_slice(&[0xff; 6]);
        frame.extend_from_slice(&[0x11; 6]);
        frame.extend_from_slice(&0x0800u16.to_be_bytes());
        frame.extend_from_slice(&ip);
        frame
    }

    const DEVICE: [u8; 4] = [172, 16, 14, 9];
    const SERVER: [u8; 4] = [172, 16, 14, 170];

    fn mqtt_string(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u16).to_be_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        v
    }

    #[test]
    fn mqtt管线_连接订阅与确认心跳() {
        // 上行：CONNECT + SUBSCRIBE + PINGREQ
        let mut body = vec![0, 4, b'M', b'Q', b'T', b'T', 4, 0x02, 0, 60];
        body.extend_from_slice(&mqtt_string("client-id"));
        let mut connect = vec![0x10, body.len() as u8];
        connect.extend_from_slice(&body);

        let mut sub_body = vec![0, 1]; // packet id 1
        sub_body.extend_from_slice(&mqtt_string("device/x/#"));
        sub_body.push(1); // QoS1
        let mut sub = vec![0x82, sub_body.len() as u8];
        sub.extend_from_slice(&sub_body);

        let mut up = connect;
        up.extend_from_slice(&sub);
        up.extend_from_slice(&[0xC0, 0x00]); // PINGREQ

        // 下行：CONNACK + SUBACK + PINGRESP
        let mut down = vec![0x20, 0x02, 0x00, 0x00];
        down.extend_from_slice(&[0x90, 0x03, 0x00, 0x01, 0x01]);
        down.extend_from_slice(&[0xD0, 0x00]);

        let packets = vec![
            tcp_frame(DEVICE, SERVER, 40000, 1883, 1000, 0x18, &up),
            tcp_frame(SERVER, DEVICE, 1883, 40000, 5000, 0x18, &down),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));

        let mqtt: Vec<&MqttCapture> = records
            .iter()
            .filter_map(|r| match r {
                CaptureRecord::Mqtt(m) => Some(m.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(mqtt.len(), 6, "上行 3 + 下行 3");
        assert_eq!(mqtt[0].packet_type, MqttPacketType::Connect);
        assert_eq!(mqtt[0].client_id.as_deref(), Some("client-id"));
        assert!(mqtt[0].outgoing);
        assert_eq!(mqtt[0].broker, "172.16.14.170:1883");
        assert_eq!(mqtt[0].mode, CaptureMode::Tcpdump);
        let sub = mqtt
            .iter()
            .find(|m| m.packet_type == MqttPacketType::Subscribe)
            .expect("应有 SUBSCRIBE");
        assert_eq!(sub.topic.as_deref(), Some("device/x/#"));
        let connack = mqtt
            .iter()
            .find(|m| m.packet_type == MqttPacketType::Connack)
            .expect("应有 CONNACK");
        assert!(!connack.outgoing);
        assert!(connack.status_note.contains("连接已接受"));
        assert_eq!(pipe.stats.mqtt_records, 6);
    }

    #[test]
    fn mqtt管线_publish载荷与qos() {
        let mut body = mqtt_string("/device/icu_sickbed/set/config");
        body.extend_from_slice(&7u16.to_be_bytes()); // packet id（QoS1）
        body.extend_from_slice(br#"{"bed":3,"level":2}"#);
        let mut pkt = vec![0x32, body.len() as u8]; // PUBLISH QoS1
        pkt.extend_from_slice(&body);

        let packets = vec![tcp_frame(DEVICE, SERVER, 40001, 1883, 100, 0x18, &pkt)];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        let m = match &records[0] {
            CaptureRecord::Mqtt(m) => m,
            other => panic!("应为 MQTT 记录：{other:?}"),
        };
        assert_eq!(m.packet_type, MqttPacketType::Publish);
        assert_eq!(m.topic.as_deref(), Some("/device/icu_sickbed/set/config"));
        assert_eq!(m.qos, Some(1));
        assert_eq!(m.payload.as_deref(), Some(r#"{"bed":3,"level":2}"#));
        assert!(m.payload_is_text);
    }

    #[test]
    fn mqtt管线_自定义端口() {
        // 用户配置的自定义 MQTT 端口（总指令 5.5「支持自定义端口」）
        let mut body = vec![0, 4, b'M', b'Q', b'T', b'T', 4, 0x02, 0, 60];
        body.extend_from_slice(&mqtt_string("c1"));
        let mut pkt = vec![0x10, body.len() as u8];
        pkt.extend_from_slice(&body);

        let packets = vec![tcp_frame(DEVICE, SERVER, 40002, 18830, 10, 0x18, &pkt)];
        let mut pipe = RootCapturePipeline::new(vec![18830]);
        let records = pipe.feed(&pcap_of(&packets));
        assert_eq!(records.len(), 1);
        assert!(matches!(records[0], CaptureRecord::Mqtt(_)));
        assert_eq!(pipe.stats.mqtt_records, 1);
    }

    #[test]
    fn http管线_请求响应配对() {
        let req = b"GET /api/v24/device/getBedNums?data=%7B%7D HTTP/1.1\r\nHost: 172.16.14.170\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 17\r\n\r\n{\"code\":0,\"ok\":1}";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 56418, 80, 4045721900, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 56418, 900000, 0x18, resp),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        let h = match &records[0] {
            CaptureRecord::Http(h) => h,
            other => panic!("应为 HTTP 记录：{other:?}"),
        };
        assert_eq!(records.len(), 1);
        assert_eq!(h.method, "GET");
        assert_eq!(h.status, Some(200));
        // 真机取证的实际 seq（中途接入：无 SYN 也能配对）
        assert_eq!(
            h.url,
            "http://172.16.14.170/api/v24/device/getBedNums?data=%7B%7D"
        );
        assert_eq!(h.mode, CaptureMode::Tcpdump);
        assert_eq!(h.decrypt, DecryptStatus::Decrypted);
        assert_eq!(h.response_body.as_deref(), Some("{\"code\":0,\"ok\":1}"));
        assert_eq!(h.client_addr.as_deref(), Some("172.16.14.9:56418"));
        assert_eq!(h.server_addr.as_deref(), Some("172.16.14.170:80"));
        assert_eq!(h.request_headers.iter().find(|(n, _)| n == "Host").map(|(_, v)| v.as_str()), Some("172.16.14.170"));
    }

    #[test]
    fn http管线_中途接入重同步() {
        // 真机取证场景：流首是上个报文 body 尾巴（无请求头），随后是完整请求
        let mut up = Vec::from(&b"tail-of-previous-response\r\n"[..]);
        up.extend_from_slice(b"GET /real HTTP/1.1\r\nHost: a.b\r\nContent-Length: 0\r\n\r\n");
        let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 56418, 80, 4045721900, 0x18, &up),
            tcp_frame(SERVER, DEVICE, 80, 56418, 900000, 0x18, resp),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        let http: Vec<&HttpCapture> = records
            .iter()
            .filter_map(|r| match r {
                CaptureRecord::Http(h) => Some(h.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(http.len(), 1, "重同步后应配对出 1 条");
        assert_eq!(http[0].path, "/real");
        assert_eq!(http[0].status, Some(200));
        assert_eq!(http[0].response_body.as_deref(), Some("ok"));
    }

    #[test]
    fn http管线_gzip响应体解码() {
        // 被动捕获路径同样要解 gzip（返工 R1 的解码链复用）
        use std::io::Write as _;
        let text = r#"{"mode":"passive","ok":true}"#;
        let mut enc =
            flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(text.as_bytes()).unwrap();
        let gz = enc.finish().unwrap();

        let mut resp = Vec::from(
            &b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Encoding: gzip\r\nContent-Length: "[..],
        );
        resp.extend_from_slice(gz.len().to_string().as_bytes());
        resp.extend_from_slice(b"\r\n\r\n");
        resp.extend_from_slice(&gz);

        let req = b"GET /gzip HTTP/1.1\r\nHost: a.b\r\n\r\n";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33001, 80, 10, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 33001, 20, 0x18, &resp),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        let h = match &records[0] {
            CaptureRecord::Http(h) => h,
            other => panic!("{other:?}"),
        };
        assert_eq!(h.response_body.as_deref(), Some(text), "gzip 体应解压");
    }

    #[test]
    fn http管线_eof响应_fin冲刷配对() {
        let req = b"GET /old HTTP/1.0\r\nHost: a.b\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\neof-body";
        // 只有响应（EOF 界定），FIN 到达时冲刷配对
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33000, 80, 10, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 33000, 20, 0x18, resp),
            tcp_frame(SERVER, DEVICE, 80, 33000, 28, 0x11, b""), // FIN
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        let http: Vec<&HttpCapture> = records
            .iter()
            .filter_map(|r| match r {
                CaptureRecord::Http(h) => Some(h.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(http.len(), 1, "FIN 到达即冲刷配对");
        assert_eq!(http[0].response_body.as_deref(), Some("eof-body"));
    }

    #[test]
    fn http管线_eof响应_无fin时finish_all冲刷() {
        // 抓包中途停止（无 FIN）：EOF 界定响应靠 finish_all 冲刷，不丢
        let req = b"GET /old HTTP/1.0\r\nHost: a.b\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\neof-body";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33010, 80, 10, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 33010, 20, 0x18, resp),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        assert!(records.is_empty(), "无 FIN 时 feed 不产出 EOF 响应");
        let flushed = pipe.finish_all();
        let http: Vec<&HttpCapture> = flushed
            .iter()
            .filter_map(|r| match r {
                CaptureRecord::Http(h) => Some(h.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(http.len(), 1, "finish_all 应冲刷出配对记录");
        assert_eq!(http[0].response_body.as_deref(), Some("eof-body"));
    }

    #[test]
    fn http管线_无响应请求如实入库() {
        let req = b"GET /pending HTTP/1.1\r\nHost: a.b\r\nConnection: close\r\n\r\n";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33002, 80, 10, 0x18, req),
            tcp_frame(DEVICE, SERVER, 33002, 80, 10 + req.len() as u32, 0x11, b""), // FIN
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let mut records = pipe.feed(&pcap_of(&packets));
        records.extend(pipe.finish_all());
        assert_eq!(records.len(), 1);
        let h = match &records[0] {
            CaptureRecord::Http(h) => h,
            other => panic!("{other:?}"),
        };
        assert_eq!(h.status, None);
        assert!(h
            .response_body_note
            .as_deref()
            .unwrap()
            .contains("未捕获到响应"));
    }

    #[test]
    fn tls流_只记元数据不产生http误报() {
        // 完整 ClientHello（带 SNI）→ TlsMeta(NotViaProxy)
        let name = b"log.doubao.com";
        let mut sni_data = Vec::new();
        sni_data.extend_from_slice(&((name.len() + 3) as u16).to_be_bytes());
        sni_data.push(0);
        sni_data.extend_from_slice(&(name.len() as u16).to_be_bytes());
        sni_data.extend_from_slice(name);
        let mut exts = Vec::new();
        exts.extend_from_slice(&0u16.to_be_bytes());
        exts.extend_from_slice(&(sni_data.len() as u16).to_be_bytes());
        exts.extend_from_slice(&sni_data);

        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]);
        body.extend_from_slice(&[0u8; 32]);
        body.push(0);
        body.extend_from_slice(&2u16.to_be_bytes());
        body.extend_from_slice(&[0x13, 0x01]);
        body.push(1);
        body.push(0);
        body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        body.extend_from_slice(&exts);

        let mut hs = vec![0x01];
        hs.push((body.len() >> 16) as u8);
        hs.push((body.len() >> 8) as u8);
        hs.push(body.len() as u8);
        hs.extend_from_slice(&body);

        let mut hello = vec![0x16, 0x03, 0x01];
        hello.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        hello.extend_from_slice(&hs);

        let packets = vec![tcp_frame(DEVICE, SERVER, 51000, 443, 100, 0x18, &hello)];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        assert_eq!(records.len(), 1);
        match &records[0] {
            CaptureRecord::Tls(t) => {
                assert_eq!(t.sni.as_deref(), Some("log.doubao.com"));
                assert_eq!(t.target, "172.16.14.170:443");
                assert_eq!(t.decrypt, DecryptStatus::NotViaProxy);
                assert_eq!(t.mode, CaptureMode::Tcpdump);
                assert!(t.note.as_deref().unwrap().contains("不解密"));
            }
            other => panic!("应为 TLS 元数据记录：{other:?}"),
        }
        // 后续 TLS 应用数据不再产生记录（不解密）
        let more = vec![tcp_frame(DEVICE, SERVER, 51000, 443, 200, 0x18, &[0x17, 3, 3, 0, 4, 1, 2, 3, 4])];
        assert!(pipe.feed(&pcap_of(&more)).is_empty());
        assert_eq!(pipe.stats.tls_records, 1);
    }

    /// 构造带 SNI 的最小 ClientHello 字节（TLS 元数据/疑似 MQTT 标注测试共用）。
    fn client_hello_bytes(sni: &str) -> Vec<u8> {
        let name = sni.as_bytes();
        let mut sni_data = Vec::new();
        sni_data.extend_from_slice(&((name.len() + 3) as u16).to_be_bytes());
        sni_data.push(0);
        sni_data.extend_from_slice(&(name.len() as u16).to_be_bytes());
        sni_data.extend_from_slice(name);
        let mut exts = Vec::new();
        exts.extend_from_slice(&0u16.to_be_bytes());
        exts.extend_from_slice(&(sni_data.len() as u16).to_be_bytes());
        exts.extend_from_slice(&sni_data);

        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]);
        body.extend_from_slice(&[0u8; 32]);
        body.push(0);
        body.extend_from_slice(&2u16.to_be_bytes());
        body.extend_from_slice(&[0x13, 0x01]);
        body.push(1);
        body.push(0);
        body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        body.extend_from_slice(&exts);

        let mut hs = vec![0x01];
        hs.push((body.len() >> 16) as u8);
        hs.push((body.len() >> 8) as u8);
        hs.push(body.len() as u8);
        hs.extend_from_slice(&body);

        let mut hello = vec![0x16, 0x03, 0x01];
        hello.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        hello.extend_from_slice(&hs);
        hello
    }

    #[test]
    fn tls流_8883端口标注疑似mqtt_over_tls() {
        let hello = client_hello_bytes("mqtt.example.com");
        let packets = vec![tcp_frame(DEVICE, SERVER, 51001, 8883, 100, 0x18, &hello)];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        assert_eq!(records.len(), 1);
        match &records[0] {
            CaptureRecord::Tls(t) => {
                assert!(t.note.as_deref().unwrap().contains("疑似 MQTT over TLS"));
                // 红线不变：仍只记元数据不解密
                assert_eq!(t.decrypt, DecryptStatus::NotViaProxy);
            }
            other => panic!("应为 TLS 元数据记录：{other:?}"),
        }
        // 443 端口无该标注（不误报）
        let hello2 = client_hello_bytes("www.example.com");
        let packets2 = vec![tcp_frame(DEVICE, SERVER, 51002, 443, 100, 0x18, &hello2)];
        let mut pipe2 = RootCapturePipeline::new(vec![1883]);
        let records2 = pipe2.feed(&pcap_of(&packets2));
        match &records2[0] {
            CaptureRecord::Tls(t) => {
                assert!(!t.note.as_deref().unwrap().contains("疑似 MQTT over TLS"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn 文件回放模式_记录标注filereplay() {
        let req = b"GET /replay HTTP/1.1\r\nHost: a.b\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33010, 80, 10, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 33010, 20, 0x18, resp),
            tcp_frame(SERVER, DEVICE, 80, 33010, 20, 0x11, b""),
            tcp_frame(DEVICE, SERVER, 33010, 80, 10 + req.len() as u32, 0x10, b""),
        ];
        let mut pipe =
            RootCapturePipeline::with_mode(vec![1883], CaptureMode::FileReplay);
        let mut records = pipe.feed(&pcap_of(&packets));
        records.extend(pipe.finish_all());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].mode(), CaptureMode::FileReplay);
        assert_eq!(records[0].mode().label(), "文件回放");
    }

    #[test]
    fn 统计与流表清理() {
        let req = b"GET /a HTTP/1.1\r\nHost: a.b\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        let packets = vec![
            tcp_frame(DEVICE, SERVER, 33003, 80, 10, 0x18, req),
            tcp_frame(SERVER, DEVICE, 80, 33003, 20, 0x18, resp),
            tcp_frame(SERVER, DEVICE, 80, 33003, 20, 0x11, b""), // FIN
            tcp_frame(DEVICE, SERVER, 33003, 80, 10 + req.len() as u32, 0x10, b""),
        ];
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(&pcap_of(&packets));
        assert_eq!(pipe.stats.ip_packets, 4);
        assert_eq!(pipe.stats.tcp_segments, 4);
        assert_eq!(pipe.stats.http_records, records.len() as u64);
        assert_eq!(pipe.stats.pcap_malformed, 0);
    }

    #[test]
    fn 污染流_非pcap字节不误报() {
        // tcpdump stderr 文本混入（忘加 2>/dev/null 的真机踩坑形态）
        let mut pipe = RootCapturePipeline::new(vec![1883]);
        let records = pipe.feed(b"tcpdump: listening on eth0, link-type EN10MB\n");
        assert!(records.is_empty());
        assert!(pipe.stats.pcap_malformed > 0, "应如实计数而非静默");
    }
}

