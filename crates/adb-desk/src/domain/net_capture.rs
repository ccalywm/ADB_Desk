// 网络监控域模型（第十一阶段）：统一采集记录、HTTP 解析、TCP 流重组、
// 解密状态分类、过滤与导出。
// 纯函数，无 gpui 依赖，可独立单元测试。
//
// 纪律（总指令 5.2/5.7/5.8/5.9）：
// - 统一数据模型：代理采集与 tcpdump 捕获输出同构记录，UI 不因采集方式
//   分裂（CaptureMode 区分来源，CaptureStatus 区分解密结果）；
// - 不能把加密数据伪装成明文：未解密 HTTPS 只有元数据（SNI/IP/端口/
//   时长），request/response 字段为 None；
// - 敏感信息默认脱敏（复用 domain::api_debug 的白名单与 mask）；
// - 十六进制/原始字节不作主要展示（内部用于协议重组解析）。

use serde::{Deserialize, Serialize};

use crate::domain::api_debug::mask_headers;

/// 采集模式（记录来源，总指令 5.7 CaptureMode）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    /// Standard：桌面端代理（ADB 全局代理设置，仅捕获遵循代理的流量）
    Proxy,
    /// Root：tcpdump 被动抓包（不走代理的明文流量；M4 实现）
    Tcpdump,
    /// 本地 pcap 文件回放（M5 实现；解析管线与抓包同构，来源诚实标注）
    FileReplay,
}

impl CaptureMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Proxy => "代理",
            Self::Tcpdump => "抓包",
            Self::FileReplay => "文件回放",
        }
    }
}

/// HTTPS/TLS 解密状态七分类（总指令 5.4，不冒充明文）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecryptStatus {
    /// 成功解密（完整请求/响应可读）
    Decrypted,
    /// 已捕获隧道但未解密（只有元数据；如用户未安装 CA 时的 CONNECT）
    CapturedNotDecrypted,
    /// 客户端不信任代理证书（TLS 握手被拒，alert 证书类）
    CertUntrusted,
    /// Certificate Pinning 导致失败（握手成功但应用层校验拒绝后断开）
    PinningFailed,
    /// 未经过代理（Root 抓包看到的直连流量；或 CONNECT 目标非 HTTP）
    NotViaProxy,
    /// TLS 握手失败（其它原因：协议版本/密码套件等）
    HandshakeFailed,
}

impl DecryptStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Decrypted => "已解密",
            Self::CapturedNotDecrypted => "未解密",
            Self::CertUntrusted => "证书不受信任",
            Self::PinningFailed => "Pinning 失败",
            Self::NotViaProxy => "未经过代理",
            Self::HandshakeFailed => "握手失败",
        }
    }
}

/// HTTP 头（有序键值；代理路径保序便于诊断）。
pub type HeaderList = Vec<(String, String)>;

/// HTTP 捕获记录（HTTP 明文与解密后的 HTTPS 共用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpCapture {
    /// 开始时间（UNIX 秒）
    pub timestamp_unix: u64,
    /// 请求方法（大写；解析失败为原始串）
    pub method: String,
    /// 完整 URL（明文代理为绝对 URL；解密 HTTPS 由 Host+path 重建；
    /// 未解密时仅有 host:port）
    pub url: String,
    pub host: String,
    pub path: String,
    /// 请求头（**存储即脱敏**，总指令 5.9）
    pub request_headers: HeaderList,
    /// 敏感请求头的**原值明文**（仅内存，R6 阶段 1 反馈）：
    /// `#[serde(skip)]` 不进导出 JSON/HAR、不持久化；展示路径仍用脱敏后的
    /// request_headers，此字段仅供「填入 API 调试」还原可直接发送的请求
    /// （与 API 调试页模型一致：展示脱敏、发送用原始值）。
    #[serde(skip)]
    pub raw_sensitive_headers: HeaderList,
    /// 请求体（None = 无 Body 或二进制不可文本展示；已解 chunked/gzip/charset）
    pub request_body: Option<String>,
    /// 请求体解码说明（二进制标注/解压/字符集回退等如实说明；None = 常规文本）
    #[serde(default)]
    pub request_body_note: Option<String>,
    /// 响应状态码（未收到响应为 None）
    pub status: Option<u16>,
    /// 响应头（脱敏存储）
    pub response_headers: HeaderList,
    /// 响应体（None = 无 Body 或二进制不可文本展示；已解 chunked/gzip/charset）
    pub response_body: Option<String>,
    /// 响应体解码说明（同 request_body_note）
    #[serde(default)]
    pub response_body_note: Option<String>,
    /// 耗时（毫秒；从收到请求首字节到响应完成）
    pub duration_ms: u64,
    /// 请求/响应字节数
    pub request_size: u64,
    pub response_size: u64,
    /// 采集模式
    pub mode: CaptureMode,
    /// HTTPS 解密状态（明文 HTTP 恒为 Decrypted）
    pub decrypt: DecryptStatus,
    /// 是否 HTTPS
    pub is_https: bool,
    /// 客户端地址（ip:port，可获取时）
    pub client_addr: Option<String>,
    /// 服务端地址（ip:port，可获取时）
    pub server_addr: Option<String>,
}

/// HTTPS 未解密时的 TLS 连接元数据（总指令 5.4：只展示合法可获取信息）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TlsMeta {
    pub timestamp_unix: u64,
    /// SNI（ClientHello 中可获取时）
    pub sni: Option<String>,
    /// 目标地址（CONNECT 的 host:port 或抓包五元组）
    pub target: String,
    /// 连接持续时间（毫秒）
    pub duration_ms: u64,
    /// TLS 版本（握手完成时可获取，如 "TLSv1.3"）
    pub tls_version: Option<String>,
    /// 服务端证书主题（可获取时）
    pub cert_subject: Option<String>,
    pub mode: CaptureMode,
    pub decrypt: DecryptStatus,
    /// 附加说明（失败原因中文，含保留的原始错误）
    pub note: Option<String>,
}

/// MQTT 捕获记录（总指令 5.5/5.7；M3 实现解析，模型先行统一）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MqttCapture {
    pub timestamp_unix: u64,
    /// Broker 地址（host:port）
    pub broker: String,
    /// Client ID（CONNECT 报文可获取时）
    pub client_id: Option<String>,
    /// 方向：true = 客户端→Broker（发送），false = Broker→客户端（接收）
    pub outgoing: bool,
    /// 报文类型（CONNECT/PUBLISH/…中文标签见 packet_type_label）
    pub packet_type: MqttPacketType,
    pub topic: Option<String>,
    /// QoS（PUBLISH/SUBSCRIBE 有值）
    pub qos: Option<u8>,
    pub retain: bool,
    pub dup: bool,
    /// Payload（文本可显示时；二进制转 hex 摘要由 UI 层决定展示形态）
    pub payload: Option<String>,
    /// Payload 是否为合法 UTF-8 文本
    pub payload_is_text: bool,
    pub mode: CaptureMode,
    /// 采集状态说明（如「明文 TCP 捕获」/「TLS 未解密仅元数据」）
    pub status_note: String,
}

/// MQTT 报文类型（总指令 5.5 全部 14 种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MqttPacketType {
    Connect,
    Connack,
    Publish,
    Puback,
    Pubrec,
    Pubrel,
    Pubcomp,
    Subscribe,
    Suback,
    Unsubscribe,
    Unsuback,
    Pingreq,
    Pingresp,
    Disconnect,
    /// 保留/未知类型（协议解析宽容处理）
    Unknown(u8),
}

impl MqttPacketType {
    pub fn label(&self) -> String {
        match self {
            Self::Connect => "CONNECT".to_string(),
            Self::Connack => "CONNACK".to_string(),
            Self::Publish => "PUBLISH".to_string(),
            Self::Puback => "PUBACK".to_string(),
            Self::Pubrec => "PUBREC".to_string(),
            Self::Pubrel => "PUBREL".to_string(),
            Self::Pubcomp => "PUBCOMP".to_string(),
            Self::Subscribe => "SUBSCRIBE".to_string(),
            Self::Suback => "SUBACK".to_string(),
            Self::Unsubscribe => "UNSUBSCRIBE".to_string(),
            Self::Unsuback => "UNSUBACK".to_string(),
            Self::Pingreq => "PINGREQ".to_string(),
            Self::Pingresp => "PINGRESP".to_string(),
            Self::Disconnect => "DISCONNECT".to_string(),
            Self::Unknown(n) => format!("UNKNOWN({n})"),
        }
    }
}

/// 统一捕获记录（三种协议同一容器，UI 按类型分派；总指令 5.7）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CaptureRecord {
    Http(Box<HttpCapture>),
    /// 未解密的 TLS 连接（仅元数据）
    Tls(Box<TlsMeta>),
    Mqtt(Box<MqttCapture>),
}

impl CaptureRecord {
    /// 采集模式（过滤与 UI 展示）。
    pub fn mode(&self) -> CaptureMode {
        match self {
            Self::Http(h) => h.mode,
            Self::Tls(t) => t.mode,
            Self::Mqtt(m) => m.mode,
        }
    }

    /// 记录时间（UNIX 秒；时间范围过滤与 UI 排序展示）。
    pub fn timestamp_unix(&self) -> u64 {
        match self {
            Self::Http(h) => h.timestamp_unix,
            Self::Tls(t) => t.timestamp_unix,
            Self::Mqtt(m) => m.timestamp_unix,
        }
    }
}

// ---- HTTP 解析（httparse 封装，代理热路径） ----

/// 解析出的 HTTP 请求头段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRequestHead {
    pub method: String,
    /// 请求目标（代理请求为绝对 URL，普通请求为 path?query）
    pub target: String,
    /// HTTP 版本（1.0/1.1，字符串保留原文）
    pub version: String,
    pub headers: HeaderList,
    /// 头部结束后的字节偏移（Body 起点）
    pub head_len: usize,
}

/// 解析 HTTP 请求头（不完整返回 None——流式场景等待更多数据）。
/// 头部大小上限 64KB（防恶意/异常数据撑爆内存）。
pub fn parse_request_head(buf: &[u8]) -> Option<ParsedRequestHead> {
    const MAX_HEADERS: usize = 64;
    const HEAD_LIMIT: usize = 64 * 1024;
    if buf.len() > HEAD_LIMIT {
        // 超限仍未见完整头：按解析失败处理（返回 None 会一直等，
        // 这里用一个哨兵：头超限返回特殊 None——调用方以 buf 长度自行判断）
        return None;
    }
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut req = httparse::Request::new(&mut headers);
    match req.parse(buf) {
        Ok(httparse::Status::Complete(len)) => Some(ParsedRequestHead {
            method: req.method.unwrap_or("").to_string(),
            target: req.path.unwrap_or("").to_string(),
            version: format!("1.{}", req.version.unwrap_or(1)),
            headers: convert_headers(req.headers),
            head_len: len,
        }),
        _ => None, // Incomplete 或解析错误：等待更多数据/由调用方处理
    }
}

/// 头部大小上限（parse_request_head 的调用方用于判断"超限放弃"）。
pub const REQUEST_HEAD_LIMIT: usize = 64 * 1024;

/// 解析 HTTP 响应头（转发回程用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedResponseHead {
    pub status: u16,
    pub headers: HeaderList,
    pub head_len: usize,
}

/// 解析 HTTP 响应头（不完整返回 None）。
pub fn parse_response_head(buf: &[u8]) -> Option<ParsedResponseHead> {
    const MAX_HEADERS: usize = 64;
    if buf.len() > REQUEST_HEAD_LIMIT {
        return None;
    }
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut resp = httparse::Response::new(&mut headers);
    match resp.parse(buf) {
        Ok(httparse::Status::Complete(len)) => Some(ParsedResponseHead {
            status: resp.code.unwrap_or(0),
            headers: convert_headers(resp.headers),
            head_len: len,
        }),
        _ => None,
    }
}

/// httparse 头 → 有序键值（值按 Latin-1 宽松转 String，非法 UTF-8 不丢头）。
fn convert_headers(headers: &[httparse::Header<'_>]) -> HeaderList {
    headers
        .iter()
        .map(|h| {
            (
                h.name.to_string(),
                String::from_utf8_lossy(h.value).into_owned(),
            )
        })
        .collect()
}

/// 取头值（大小写不敏感，首个命中）。参数用切片形态（&Vec 与数组字面量均可传）。
pub fn header_get<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Content-Length 头解析（无/非法为 None → 读到连接关闭）。
pub fn content_length(headers: &[(String, String)]) -> Option<u64> {
    header_get(headers, "content-length")?.trim().parse().ok()
}

/// 是否 chunked 传输编码。
pub fn is_chunked(headers: &[(String, String)]) -> bool {
    header_get(headers, "transfer-encoding")
        .map(|v| v.to_lowercase().contains("chunked"))
        .unwrap_or(false)
}

// ---- Body 解码（返工 R1：乱码根因修复）----
//
// 真实 App 响应普遍是 chunked 分帧 + Content-Encoding: gzip，旧实现把
// 分帧字节（十六进制块长行）与压缩二进制直接 from_utf8_lossy 存进记录，
// 用户看到的就是乱码。解码链：解 chunked 帧 → 解压（gzip/deflate；
// Brotli 依赖树没有，如实标注不支持）→ 按声明 charset / UTF-8 / GBK
// 回退解码 → 二进制内容诚实标注（不伪装成文本，总指令 5.4 同原则）。
// 纯函数无 gpui 依赖，可独立单测。

/// 解码后 Body 载荷上限（与代理 MAX_BODY 同量级；防解压炸弹）。
pub const MAX_BODY_DECODE: usize = 32 * 1024 * 1024;

/// chunked 传输分帧增量解码器（RFC 7230：chunked-body = *chunk
/// last-chunk trailer-part CRLF）。随读到的字节推进（advance 传**累计**
/// wire 字节，内部记住解析位置，全程 O(n)），代理读循环用它判断
/// 「帧是否完整、还要不要继续读」。
#[derive(Debug, Default)]
pub struct ChunkedDecoder {
    /// 已解析到的位置
    pos: usize,
    /// 已读到终止块（0 长块），后续字节是 trailer-part + 最终 CRLF
    in_trailer: bool,
    /// 拼接出的分块载荷
    out: Vec<u8>,
    complete: bool,
    malformed: bool,
    truncated: bool,
}

impl ChunkedDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// 推进解析（wire = 迄今读到的全部 body 字节；可重复调用，
    /// 从上次位置继续，数据不足时原地等待）。
    pub fn advance(&mut self, wire: &[u8]) {
        if self.complete || self.malformed {
            return;
        }
        let mut pos = self.pos;
        loop {
            if self.in_trailer {
                // last-chunk 之后是 trailer-part（*( field-line CRLF )）
                // 再跟最终 CRLF；无 trailer 时即 "0\r\n\r\n"
                if wire.len() >= pos + 2 && &wire[pos..pos + 2] == b"\r\n" {
                    self.complete = true;
                    pos += 2;
                    break;
                }
                match find_crlf(&wire[pos..]) {
                    Some(le) => pos += le + 2, // 跳过一条 trailer 行
                    None => break,             // 数据未齐，等更多
                }
                continue;
            }
            // 块起点：数据不足时必须回退到这里（pos 不能停在块长行之后，
            // 否则下次 advance 会把块数据误当十六进制块长解析）
            let chunk_start = pos;
            // chunk-size 行（允许 chunk-ext：分号后扩展，忽略）
            let Some(line_end) = find_crlf(&wire[pos..]) else {
                break; // 行未完整，等更多数据
            };
            let line = &wire[pos..pos + line_end];
            let size_field = match line.iter().position(|b| *b == b';') {
                Some(i) => &line[..i],
                None => line,
            };
            let Some(size) = parse_hex_usize(size_field) else {
                self.malformed = true;
                break;
            };
            pos += line_end + 2;
            if size == 0 {
                self.in_trailer = true;
                continue;
            }
            if wire.len() < pos + size + 2 {
                pos = chunk_start; // 块数据未完整：回退等更多
                break;
            }
            if &wire[pos + size..pos + size + 2] != b"\r\n" {
                self.malformed = true;
                break;
            }
            if self.out.len() + size > MAX_BODY_DECODE {
                // 载荷超上限：只取到上限（截断如实标注），帧继续解析
                let take = MAX_BODY_DECODE.saturating_sub(self.out.len());
                self.out.extend_from_slice(&wire[pos..pos + take]);
                self.truncated = true;
            } else {
                self.out.extend_from_slice(&wire[pos..pos + size]);
            }
            pos += size + 2;
        }
        self.pos = pos;
    }

    /// complete 或 malformed 都意味着「不用再等更多数据」。
    pub fn is_finished(&self) -> bool {
        self.complete || self.malformed
    }

    /// 载荷超上限被截断。
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// 拼接后的分块载荷（仅 complete 且非 malformed 时有效）。
    pub fn payload(&self) -> Option<&[u8]> {
        if self.complete && !self.malformed {
            Some(&self.out)
        } else {
            None
        }
    }

    /// 已消费的 wire 字节数（帧完整时 = 终止块后的位置；流解析器用它
    /// 精确定位 pipelined 后续报文的起点，不能拿整个缓冲当消费长度）。
    pub fn consumed_len(&self) -> usize {
        self.pos
    }
}

/// 一次性解 chunked 帧（完整且合法返回载荷；不完整/非法返回 None）。
pub fn dechunk(wire: &[u8]) -> Option<Vec<u8>> {
    let mut d = ChunkedDecoder::new();
    d.advance(wire);
    d.payload().map(|p| p.to_vec())
}

fn find_crlf(data: &[u8]) -> Option<usize> {
    data.windows(2).position(|w| w == b"\r\n")
}

fn parse_hex_usize(field: &[u8]) -> Option<usize> {
    let s = std::str::from_utf8(field).ok()?.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    usize::from_str_radix(s, 16).ok()
}

/// Body 解码结果（text=None 表示二进制或不可文本展示；note 为如实
/// 解码说明，UI 原样展示，绝不把不可读内容伪装成明文）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecodedBody {
    pub text: Option<String>,
    pub note: Option<String>,
    /// 原始 wire 字节数（传输量统计用）
    pub raw_len: usize,
    /// 解码后字节数（解压/解帧后的实际内容大小）
    pub decoded_len: usize,
}

/// 解码 HTTP Body 用于记录展示：解 chunked 帧 → 解压 Content-Encoding →
/// charset/UTF-8/GBK 解码 → 二进制诚实标注。
/// **只影响捕获记录，不影响转发**——代理回写客户端/上游的仍是原始字节。
/// 入参 wire 为原始 body 字节（可能含 chunked 帧）。
pub fn decode_http_body(headers: &HeaderList, wire: &[u8]) -> DecodedBody {
    if wire.is_empty() {
        return DecodedBody::default();
    }
    let mut notes: Vec<String> = Vec::new();

    // 1) chunked 分帧
    let mut payload: std::borrow::Cow<'_, [u8]> = std::borrow::Cow::Borrowed(wire);
    if is_chunked(headers) {
        let mut d = ChunkedDecoder::new();
        d.advance(wire);
        match d.payload() {
            Some(p) => {
                if d.is_truncated() {
                    notes.push(format!(
                        "Body 超过 {} 上限，已截断",
                        crate::domain::file::human_size(MAX_BODY_DECODE as u64)
                    ));
                }
                payload = std::borrow::Cow::Owned(p.to_vec());
            }
            None => notes.push("chunked 分帧不完整，按原始字节解码".to_string()),
        }
    }
    let raw_len = wire.len();
    decode_http_payload_inner(headers, &payload, raw_len, notes)
}

/// 解码**已解帧**的 HTTP body 载荷（被动抓包路径用：http_stream 已完成
/// chunked 解帧，此处只做解压+charset+二进制判定）。raw_len 为原始 wire
/// 字节数（统计展示用；被动路径传解帧前的重组字节数）。
pub fn decode_http_payload(headers: &HeaderList, payload: &[u8], raw_len: usize) -> DecodedBody {
    if payload.is_empty() {
        return DecodedBody::default();
    }
    decode_http_payload_inner(headers, payload, raw_len, Vec::new())
}

/// 解码主体（解压 → 二进制判定 → 文本解码），decode_http_body 与
/// decode_http_payload 共用（单一实现）。
fn decode_http_payload_inner(
    headers: &HeaderList,
    payload_in: &[u8],
    raw_len: usize,
    mut notes: Vec<String>,
) -> DecodedBody {
    // 2) Content-Encoding 解压
    let mut payload: std::borrow::Cow<'_, [u8]> = std::borrow::Cow::Borrowed(payload_in);
    let ce = header_get(headers, "content-encoding")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !ce.is_empty() && ce != "identity" {
        if ce.contains("br") {
            return DecodedBody {
                text: None,
                note: Some(format!(
                    "响应为 Brotli 压缩，本版本暂不支持解码（压缩体 {} 字节）",
                    payload.len()
                )),
                raw_len,
                decoded_len: payload.len(),
            };
        }
        if ce.contains("gzip") || ce.contains("x-gzip") {
            match gunzip(&payload) {
                Some(v) => payload = std::borrow::Cow::Owned(v),
                None => notes.push("gzip 解压失败，按原始内容展示".to_string()),
            }
        } else if ce.contains("deflate") {
            // deflate 历史歧义：zlib 包装或裸 raw，两种都试
            match inflate_zlib(&payload).or_else(|| inflate_raw(&payload)) {
                Some(v) => payload = std::borrow::Cow::Owned(v),
                None => notes.push("deflate 解压失败，按原始内容展示".to_string()),
            }
        }
    }

    // 3) 内容类型判定：Content-Type 明确声明二进制（image/* 等）时不再
    //    尝试文本解码；声明文本或未声明/嗅探的走解码链
    let ct = header_get(headers, "content-type");
    let declared_binary = matches!(
        crate::domain::api_debug::classify_content(ct, &payload),
        crate::domain::api_debug::ContentKind::Binary
    ) && ct
        .map(|c| {
            let c = c.to_ascii_lowercase();
            !c.is_empty() && !c.contains("octet-stream")
        })
        .unwrap_or(false);
    let sizes = (raw_len, payload.len());
    if declared_binary {
        notes.push(format!(
            "二进制内容（{}），{} 字节，不以文本展示",
            ct.unwrap_or("未知类型"),
            payload.len()
        ));
        return DecodedBody {
            text: None,
            note: Some(notes.join("；")),
            raw_len: sizes.0,
            decoded_len: sizes.1,
        };
    }

    // 4) 文本解码链：声明 charset → UTF-8 → GBK 回退（中文页面常见）
    match decode_text(&payload, ct.and_then(extract_charset), &mut notes) {
        Some(text) => DecodedBody {
            text: Some(text),
            note: if notes.is_empty() {
                None
            } else {
                Some(notes.join("；"))
            },
            raw_len: sizes.0,
            decoded_len: sizes.1,
        },
        None => {
            notes.push(format!(
                "二进制内容（{}），{} 字节，不以文本展示",
                ct.unwrap_or("未知类型"),
                payload.len()
            ));
            DecodedBody {
                text: None,
                note: Some(notes.join("；")),
                raw_len: sizes.0,
                decoded_len: sizes.1,
            }
        }
    }
}

/// Content-Type 中提取 charset 参数值。
fn extract_charset(ct: &str) -> Option<String> {
    ct.split(';')
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            if k.trim().eq_ignore_ascii_case("charset") {
                Some(v.trim().trim_matches('"').to_string())
            } else {
                None
            }
        })
}

/// 文本解码链：声明 charset（WHATWG 标签表）→ UTF-8 严格 → GBK 回退。
/// 全部失败返回 None（按二进制处理）。非 UTF-8 解码成功时追加如实说明。
fn decode_text(bytes: &[u8], charset: Option<String>, notes: &mut Vec<String>) -> Option<String> {
    if let Some(cs) = &charset {
        if let Some(enc) = encoding_rs::Encoding::for_label(cs.as_bytes()) {
            let (text, _, had_errors) = enc.decode(bytes);
            if !had_errors {
                if !enc.name().eq_ignore_ascii_case("utf-8") {
                    notes.push(format!("按声明字符集 {} 解码", enc.name()));
                }
                return Some(text.into_owned());
            }
            notes.push(format!("声明字符集 {cs} 解码失败，回退 UTF-8/GBK"));
        } else {
            notes.push(format!("未知字符集声明 {cs}，回退 UTF-8/GBK"));
        }
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Some(s.to_string());
    }
    // GBK 回退：无 charset 声明的中文页面（GB2312/GBK 常被漏标）
    let (text, _, had_errors) = encoding_rs::GBK.decode(bytes);
    if !had_errors {
        notes.push("按 GBK 解码（未声明字符集）".to_string());
        return Some(text.into_owned());
    }
    None
}

fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    // MultiGzDecoder 兼容多成员拼接；take 上限防解压炸弹
    let mut d = flate2::read::MultiGzDecoder::new(data).take(MAX_BODY_DECODE as u64 + 1);
    let r = d.read_to_end(&mut out);
    if out.is_empty() && r.is_err() {
        return None;
    }
    if out.len() > MAX_BODY_DECODE {
        out.truncate(MAX_BODY_DECODE);
    }
    Some(out)
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    let mut d = flate2::read::ZlibDecoder::new(data).take(MAX_BODY_DECODE as u64 + 1);
    if d.read_to_end(&mut out).is_err() && out.is_empty() {
        return None;
    }
    Some(out)
}

fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    let mut d = flate2::read::DeflateDecoder::new(data).take(MAX_BODY_DECODE as u64 + 1);
    if d.read_to_end(&mut out).is_err() && out.is_empty() {
        return None;
    }
    Some(out)
}

/// 重建完整 URL：明文代理的绝对 target 原样；否则 scheme://host + target。
pub fn rebuild_url(target: &str, headers: &[(String, String)], is_https: bool) -> (String, String, String) {
    // 返回 (url, host_authority, path)
    // host_authority 含端口（显式端口或 scheme 默认端口）——代理据此连上游，
    // 丢端口会把非标端口请求错发到 80/443（集成测试实测踩坑）
    if target.starts_with("http://") || target.starts_with("https://") {
        let parsed = url::Url::parse(target).ok();
        if let Some(u) = parsed {
            let host = u.host_str().unwrap_or("").to_string();
            // 默认端口按 target 自身的 scheme 判断（不是 is_https 参数——
            // 该参数只对相对 path 重建有意义）
            let scheme_https = target.starts_with("https://");
            let port = u.port().unwrap_or(if scheme_https { 443 } else { 80 });
            let authority = if u.port().is_some() {
                format!("{host}:{port}")
            } else {
                // 无显式端口时保留裸 host（split_host_port 会按 scheme 补默认）
                host.clone()
            };
            let path = match u.query() {
                Some(q) => format!("{}?{q}", u.path()),
                None => u.path().to_string(),
            };
            return (target.to_string(), authority, path);
        }
        return (target.to_string(), String::new(), target.to_string());
    }
    let host = header_get(headers, "host")
        .unwrap_or("")
        .trim()
        .to_string();
    let scheme = if is_https { "https" } else { "http" };
    // Host 头含端口时 URL 保留端口（与浏览器地址栏一致）
    let url = format!("{scheme}://{host}{target}");
    (url, host, target.to_string())
}

/// 脱敏请求/响应头（存储前调用；复用 api_debug 白名单与 mask）。
pub fn mask_capture_headers(headers: HeaderList) -> HeaderList {
    mask_headers(&headers)
}

/// 抽取敏感头的**原值明文**（存储前调用；供「填入 API 调试」还原可发送
/// 的请求）。只进 HttpCapture.raw_sensitive_headers（serde skip 仅内存），
/// 不进展示/导出/持久化路径——展示仍脱敏（总指令 5.9），发送用原值
/// （与 api_debug 的「展示脱敏、发送原始」模型一致）。
pub fn extract_sensitive_headers(headers: &[(String, String)]) -> HeaderList {
    headers
        .iter()
        .filter(|(name, _)| crate::domain::api_debug::is_sensitive_header(name))
        .cloned()
        .collect()
}

// ---- TCP 流重组 ----
// M3（MQTT 代理）/M4（tcpdump 被动捕获）需要流重组与 MQTT 报文解析；
// M1+M2 的代理路径是请求/响应模型，无需重组。按「不堆砌代码」原则
// （总指令 1.8）本阶段不预置未使用实现，M3/M4 时随实际协议解析一并加入。

// ---- 过滤（总指令 5.8 过滤维度） ----

/// 网络监控过滤条件（各维度 AND；keyword 在记录内多字段 OR 匹配）。
/// 页面单一关键词框 + 协议类型/解密状态下拉 + 方法/状态码（详情层扩展）。
#[derive(Debug, Clone, Default)]
pub struct CaptureFilter {
    /// 关键词（大小写不敏感；HTTP 匹配 URL/Host/请求体/响应体，
    /// TLS 匹配 target/SNI，MQTT 匹配 broker/Topic/Payload）
    pub keyword: String,
    /// HTTP 方法精确匹配（大写）
    pub method: Option<String>,
    /// 状态码精确匹配
    pub status: Option<u16>,
    /// 采集模式过滤（None = 全部）
    pub mode: Option<CaptureMode>,
    /// 解密状态过滤（None = 全部）
    pub decrypt: Option<DecryptStatus>,
    /// 协议类型过滤（None = 全部）
    pub kind: Option<CaptureKind>,
    /// 隐藏 MQTT 心跳包（PINGREQ / PINGRESP；用户 2026-12-25 新增开关，
    /// 默认值由 UI 初始化为 true；domain 默认 false 保持既有单测语义）
    pub hide_mqtt_heartbeat: bool,
    /// 时间范围起点（UNIX 秒，闭区间；None = 不限。M5：记录时间戳为
    /// 秒级，pcap 回放记录的时间是文件内抓包时刻）
    pub time_start: Option<u64>,
    /// 时间范围终点（UNIX 秒，闭区间；None = 不限）
    pub time_end: Option<u64>,
}

/// 协议类型过滤枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureKind {
    Http,
    Tls,
    Mqtt,
}

impl CaptureFilter {
    /// 记录是否通过过滤。
    pub fn matches(&self, record: &CaptureRecord) -> bool {
        if let Some(start) = self.time_start {
            if record.timestamp_unix() < start {
                return false;
            }
        }
        if let Some(end) = self.time_end {
            if record.timestamp_unix() > end {
                return false;
            }
        }
        if let Some(mode) = self.mode {
            if record.mode() != mode {
                return false;
            }
        }
        if let Some(kind) = self.kind {
            let matches_kind = matches!(
                (kind, record),
                (CaptureKind::Http, CaptureRecord::Http(_))
                    | (CaptureKind::Tls, CaptureRecord::Tls(_))
                    | (CaptureKind::Mqtt, CaptureRecord::Mqtt(_))
            );
            if !matches_kind {
                return false;
            }
        }
        let keyword = self.keyword.trim();
        let q = keyword.to_lowercase();
        match record {
            CaptureRecord::Http(h) => {
                if let Some(d) = self.decrypt {
                    if h.decrypt != d {
                        return false;
                    }
                }
                if let Some(m) = &self.method {
                    if !h.method.eq_ignore_ascii_case(m) {
                        return false;
                    }
                }
                if let Some(s) = self.status {
                    if h.status != Some(s) {
                        return false;
                    }
                }
                if keyword.is_empty() {
                    return true;
                }
                h.url.to_lowercase().contains(&q)
                    || h.host.to_lowercase().contains(&q)
                    || h.request_body
                        .as_ref()
                        .map(|b| b.to_lowercase().contains(&q))
                        .unwrap_or(false)
                    || h.response_body
                        .as_ref()
                        .map(|b| b.to_lowercase().contains(&q))
                        .unwrap_or(false)
            }
            CaptureRecord::Tls(t) => {
                if let Some(d) = self.decrypt {
                    if t.decrypt != d {
                        return false;
                    }
                }
                // method/status 是 HTTP 专属维度：设置后即排除 TLS 元数据记录
                // （用户意图是找具体 HTTP 请求）
                if self.method.is_some() || self.status.is_some() {
                    return false;
                }
                if keyword.is_empty() {
                    return true;
                }
                t.target.to_lowercase().contains(&q)
                    || t.sni
                        .as_ref()
                        .map(|s| s.to_lowercase().contains(&q))
                        .unwrap_or(false)
            }
            CaptureRecord::Mqtt(m) => {
                // 隐藏 MQTT 心跳（PINGREQ/PINGRESP）：MQTT 专属过滤开关
                if self.hide_mqtt_heartbeat
                    && matches!(
                        m.packet_type,
                        MqttPacketType::Pingreq | MqttPacketType::Pingresp
                    )
                {
                    return false;
                }
                if self.decrypt.is_some() {
                    return false; // 解密状态是 HTTP/TLS 专属维度
                }
                if self.method.is_some() || self.status.is_some() {
                    return false;
                }
                if keyword.is_empty() {
                    return true;
                }
                m.broker.to_lowercase().contains(&q)
                    || m.topic
                        .as_ref()
                        .map(|t| t.to_lowercase().contains(&q))
                        .unwrap_or(false)
                    || m.payload
                        .as_ref()
                        .map(|p| p.to_lowercase().contains(&q))
                        .unwrap_or(false)
            }
        }
    }
}

// ---- 导出（总指令 5.9：JSON 诊断文件 + HAR；敏感信息已脱敏） ----

/// 导出 JSON 诊断文件（全部选中记录；头已脱敏存储故直接序列化）。
pub fn export_json_diagnostic(records: &[&CaptureRecord]) -> String {
    let wrapper = serde_json::json!({
        "generator": "ADB Desk 网络监控",
        "version": env!("CARGO_PKG_VERSION"),
        "exported_at": crate::domain::api_debug::format_unix_secs_iso(now_unix_secs()),
        "records": records,
    });
    serde_json::to_string_pretty(&wrapper).unwrap_or_else(|_| "{}".to_string())
}

/// 导出 HAR 1.2（仅 HTTP 记录；TLS 元数据与 MQTT 不进 HAR——HAR 是 HTTP 语义）。
pub fn export_capture_har(records: &[&CaptureRecord]) -> String {
    let entries: Vec<serde_json::Value> = records
        .iter()
        .filter_map(|r| match r {
            CaptureRecord::Http(h) if h.status.is_some() => {
                let req_headers: Vec<serde_json::Value> = h
                    .request_headers
                    .iter()
                    .map(|(n, v)| serde_json::json!({"name": n, "value": v}))
                    .collect();
                let res_headers: Vec<serde_json::Value> = h
                    .response_headers
                    .iter()
                    .map(|(n, v)| serde_json::json!({"name": n, "value": v}))
                    .collect();
                Some(serde_json::json!({
                    "startedDateTime": crate::domain::api_debug::format_unix_secs_iso(h.timestamp_unix),
                    "time": h.duration_ms,
                    "request": {
                        "method": h.method,
                        "url": h.url,
                        "httpVersion": "HTTP/1.1",
                        "headers": req_headers,
                        "queryString": [],
                        "headersSize": -1,
                        "bodySize": h.request_size as i64,
                    },
                    "response": {
                        "status": h.status.unwrap_or(0),
                        "statusText": "",
                        "httpVersion": "HTTP/1.1",
                        "headers": res_headers,
                        "content": {
                            "size": h.response_size as i64,
                            "mimeType": header_get(&h.response_headers, "content-type")
                                .unwrap_or("application/octet-stream"),
                            "text": h.response_body.clone().unwrap_or_default(),
                        },
                        "redirectURL": "",
                        "headersSize": -1,
                        "bodySize": h.response_size as i64,
                    },
                    "cache": {},
                    "timings": { "send": 0, "wait": h.duration_ms as i64, "receive": 0 },
                    "_captureMode": h.mode.label(),
                    "_decryptStatus": h.decrypt.label(),
                    // 解码说明（二进制/gzip 失败/截断等；text 为空时消费方
                    // 可据此知道原因，返工 R1）
                    "_requestBodyNote": h.request_body_note.clone().unwrap_or_default(),
                    "_responseBodyNote": h.response_body_note.clone().unwrap_or_default(),
                }))
            }
            _ => None,
        })
        .collect();
    let har = serde_json::json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "ADB Desk 网络监控", "version": env!("CARGO_PKG_VERSION") },
            "entries": entries,
        }
    });
    serde_json::to_string_pretty(&har).unwrap_or_else(|_| "{}".to_string())
}

/// 当前 UNIX 秒。
pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 敏感头判定再导出（UI 详情标注「已脱敏」用）。
pub fn is_sensitive(name: &str) -> bool {
    crate::domain::api_debug::is_sensitive_header(name)
}

/// URL 显示解码（返工 R2）：query 部分的百分号编码解码为可读文本
/// （`data=%7B%22partition_id%22%3A4%7D` → `data={"partition_id":4}`）。
/// 仅影响展示；记录的 url 字段与复制/导出保留原始编码（可精确重放）。
/// 刻意不做 `+`→空格转换（表单编码语义会破坏 base64 签名等含 `+` 的值）；
/// path 部分不解码（%2F 是路径分隔语义，解码会误导）；非法 % 序列原样
/// 保留（decode_utf8_lossy + percent_decode 的宽容语义）。
pub fn decode_url_for_display(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_string();
    };
    let decoded: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => format!("{}={}", percent_decode(k), percent_decode(v)),
            None => percent_decode(pair),
        })
        .collect();
    if decoded.is_empty() {
        url.to_string()
    } else {
        format!("{base}?{}", decoded.join("&"))
    }
}

fn percent_decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

/// 拆 URL query 为解码后的键值对（详情面板逐行展示参数用，返工 R2）。
/// 无 query 返回空；同名参数保留多条（按原顺序）。
pub fn split_query_params(url: &str) -> Vec<(String, String)> {
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

// ---- 捕获记录 → API 调试请求（返工 R6：一键填入） ----

/// 把捕获的 HTTP 记录转换为 API 调试请求。
/// 返回 (请求, 以原值填入的敏感头数, 拿不到原值被跳过的敏感头数)。
///
/// 纪律：
/// - **敏感头（Authorization/Cookie 等）用捕获时保留的原值明文填入**
///   （raw_sensitive_headers，仅内存不导出不持久化）——填掩码值必坏，
///   跳过则请求不可直接重放（R6 阶段 1 用户反馈）；仅当原值不可得
///   （如旧版导出文件回读）才跳过并计数，由调用方如实提示；
/// - **url 用原始编码**（非 decode_url_for_display 的展示解码），保证可精确重放；
/// - **query 保留在 url 内**（ApiRequest.url 允许含既有 query），不拆进 params，
///   避免百分号编码被二次解码破坏 base64 签名类参数；
/// - Body 按 Content-Type 判定 Json/Raw；form-urlencoded 已被解码链还原为
///   `k=v&k=v` 文本，无法可靠还原字段边界，按 Raw 填入由用户自行调整；
/// - 二进制 Body（图片等）捕获时 text=None，转为 BodyKind::None 不伪装文本；
/// - 响应侧字段（status/response_*）不属于请求，一律不带入。
pub fn http_capture_to_api_request(
    h: &HttpCapture,
) -> (crate::domain::api_debug::ApiRequest, usize, usize) {
    use crate::domain::api_debug::{ApiRequest, AuthKind, BodyKind, HttpMethod, KvItem};

    let method = match h.method.to_ascii_uppercase().as_str() {
        "POST" => HttpMethod::Post,
        "PUT" => HttpMethod::Put,
        "PATCH" => HttpMethod::Patch,
        "DELETE" => HttpMethod::Delete,
        "HEAD" => HttpMethod::Head,
        "OPTIONS" => HttpMethod::Options,
        // 未知/解析失败的方法（如被动抓包的「（未捕获）」）兜底 GET，
        // 由用户在 API 调试页自行改正——不臆造原方法
        _ => HttpMethod::Get,
    };

    let mut filled_sensitive = 0usize;
    let mut missing_sensitive = 0usize;
    let headers: Vec<KvItem> = h
        .request_headers
        .iter()
        .filter_map(|(name, value)| {
            if crate::domain::api_debug::is_sensitive_header(name) {
                // 敏感头：查捕获时保留的原值明文（按头名大小写不敏感）
                match h
                    .raw_sensitive_headers
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))
                {
                    Some((_, raw)) => {
                        filled_sensitive += 1;
                        Some(KvItem::new(name.clone(), raw.clone()))
                    }
                    None => {
                        missing_sensitive += 1;
                        None
                    }
                }
            } else {
                Some(KvItem::new(name.clone(), value.clone()))
            }
        })
        .collect();

    let content_type = h
        .request_headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let body = match &h.request_body {
        Some(text) if !text.is_empty() => {
            if content_type.contains("json") || looks_like_json_text(text) {
                BodyKind::Json(text.clone())
            } else {
                BodyKind::Raw(text.clone())
            }
        }
        // 无 Body / 二进制（text=None 时 body_note 已如实说明）
        _ => BodyKind::None,
    };

    (
        ApiRequest {
            method,
            url: h.url.clone(),
            params: Vec::new(),
            headers,
            auth: AuthKind::None,
            body,
        },
        filled_sensitive,
        missing_sensitive,
    )
}

/// JSON 形态判定（与 network_monitor UI 的 looks_like_json 同规则）。
fn looks_like_json_text(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('{') || t.starts_with('[')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request(raw: &str) -> Vec<u8> {
        raw.as_bytes().to_vec()
    }

    #[test]
    fn http请求头解析_绝对url代理形态() {
        // 代理收到的请求行是绝对 URL
        let buf = sample_request(
            "GET http://example.com/api?x=1 HTTP/1.1\r\nHost: example.com\r\nAccept: */*\r\n\r\n",
        );
        let head = parse_request_head(&buf).unwrap();
        assert_eq!(head.method, "GET");
        assert_eq!(head.target, "http://example.com/api?x=1");
        assert_eq!(head.version, "1.1");
        assert_eq!(head.headers.len(), 2);
        assert_eq!(header_get(&head.headers, "host"), Some("example.com"));
        assert_eq!(header_get(&head.headers, "HOST"), Some("example.com"));
        assert_eq!(head.head_len, buf.len());
    }

    #[test]
    fn http请求头解析_post带body() {
        let raw = "POST /submit HTTP/1.1\r\nHost: a.b\r\nContent-Length: 11\r\n\r\nhello=world";
        let buf = sample_request(raw);
        let head = parse_request_head(&buf).unwrap();
        assert_eq!(head.method, "POST");
        assert_eq!(head.target, "/submit");
        assert_eq!(content_length(&head.headers), Some(11));
        // Body 从 head_len 开始
        assert_eq!(&buf[head.head_len..], b"hello=world");
    }

    #[test]
    fn http请求头解析_不完整返回none() {
        // 缺结尾 CRLFCRLF：流式场景等待更多数据
        let partial = sample_request("GET /a HTTP/1.1\r\nHost: x\r\n");
        assert!(parse_request_head(&partial).is_none());
        // 补齐后解析成功
        let mut full = partial.clone();
        full.extend_from_slice(b"\r\n");
        assert!(parse_request_head(&full).is_some());
    }

    #[test]
    fn http请求头解析_超限防御() {
        // 头部超过 64KB 上限：拒绝解析（防撑爆内存）
        let mut huge = Vec::from(&b"GET /a HTTP/1.1\r\n"[..]);
        for i in 0..2000 {
            huge.extend_from_slice(format!("X-Pad-{i}: {}\r\n", "x".repeat(40)).as_bytes());
        }
        huge.extend_from_slice(b"\r\n");
        assert!(huge.len() > REQUEST_HEAD_LIMIT);
        assert!(parse_request_head(&huge).is_none());
    }

    #[test]
    fn http响应头解析() {
        let buf = sample_request(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        );
        let head = parse_response_head(&buf).unwrap();
        assert_eq!(head.status, 200);
        assert_eq!(content_length(&head.headers), Some(2));
        assert!(!is_chunked(&head.headers));
        assert_eq!(&buf[head.head_len..], b"{}");
        // chunked 判定
        let chunked = sample_request(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        );
        assert!(is_chunked(&parse_response_head(&chunked).unwrap().headers));
        // 不完整
        assert!(parse_response_head(b"HTTP/1.1 200 OK\r\n").is_none());
    }

    #[test]
    fn url重建_两种形态() {
        // 绝对 URL（明文代理）
        let (url, host, path) = rebuild_url("http://a.com/x?y=1", &[], false);
        assert_eq!(url, "http://a.com/x?y=1");
        assert_eq!(host, "a.com");
        assert_eq!(path, "/x?y=1");
        // 相对 path + Host 头（解密 HTTPS 重建）
        let headers = vec![("Host".to_string(), "api.example.com:8443".to_string())];
        let (url2, host2, path2) = rebuild_url("/v1/items", &headers, true);
        assert_eq!(url2, "https://api.example.com:8443/v1/items");
        assert_eq!(host2, "api.example.com:8443");
        assert_eq!(path2, "/v1/items");
    }

    #[test]
    fn url重建_非标端口不丢失() {
        // 回归测试：绝对 URL 带非标端口时，host 必须保留端口——
        // 代理据此连上游，丢端口会把请求错发到 80/443（集成测试实测踩坑）
        let (url, authority, path) =
            rebuild_url("http://127.0.0.1:18080/api/items?x=1", &[], false);
        assert_eq!(url, "http://127.0.0.1:18080/api/items?x=1");
        assert_eq!(authority, "127.0.0.1:18080");
        assert_eq!(path, "/api/items?x=1");

        // https 非标端口
        let (_, authority2, _) = rebuild_url("https://host.test:8443/p", &[], false);
        assert_eq!(authority2, "host.test:8443");

        // 默认端口（80/443）不显式保留（split_host_port 会补默认）
        let (_, authority3, _) = rebuild_url("http://a.com/x", &[], false);
        assert_eq!(authority3, "a.com");
        let (_, authority4, _) = rebuild_url("https://a.com/x", &[], false);
        assert_eq!(authority4, "a.com");
    }

    #[test]
    fn 头脱敏与敏感判定() {
        let headers = vec![
            ("Authorization".to_string(), "Bearer secret-token-value".to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let masked = mask_capture_headers(headers);
        assert_eq!(masked[0].1, "Bea***lue");
        assert_eq!(masked[1].1, "application/json");
        assert!(is_sensitive("set-cookie"));
        assert!(!is_sensitive("accept"));
        assert!(!crate::domain::api_debug::SENSITIVE_HEADERS.is_empty());
    }

    #[test]
    fn mqtt报文类型标签() {
        // MQTT 报文类型属统一数据模型（5.7），M1+M2 的 UI 需展示；
        // 线上字节解析（from_first_byte）随 M3 MQTT 代理实现加入
        assert_eq!(MqttPacketType::Subscribe.label(), "SUBSCRIBE");
        assert_eq!(MqttPacketType::Publish.label(), "PUBLISH");
        assert_eq!(MqttPacketType::Unknown(9).label(), "UNKNOWN(9)");
        // serde 往返（持久化/导出模型）
        let s = serde_json::to_string(&MqttPacketType::Connect).unwrap();
        assert_eq!(s, "\"CONNECT\"");
        let back: MqttPacketType = serde_json::from_str(&s).unwrap();
        assert_eq!(back, MqttPacketType::Connect);
    }

    #[test]
    fn 统一记录访问器() {
        let http = CaptureRecord::Http(Box::new(HttpCapture {
            timestamp_unix: 100,
            method: "GET".into(),
            url: "http://a/x".into(),
            host: "a".into(),
            path: "/x".into(),
            request_headers: vec![],
            raw_sensitive_headers: vec![],
            request_body: None,
            request_body_note: None,
            status: Some(200),
            response_headers: vec![],
            response_body: None,
            response_body_note: None,
            duration_ms: 5,
            request_size: 10,
            response_size: 20,
            mode: CaptureMode::Proxy,
            decrypt: DecryptStatus::Decrypted,
            is_https: false,
            client_addr: None,
            server_addr: None,
        }));
        // mode() 访问器跨三种记录统一（过滤依赖）
        assert_eq!(http.mode(), CaptureMode::Proxy);
        // 字段直接可读（serde 持久化往返）
        if let CaptureRecord::Http(h) = &http {
            assert_eq!(h.timestamp_unix, 100);
            assert_eq!(h.method, "GET");
            assert_eq!(h.decrypt, DecryptStatus::Decrypted);
        } else {
            panic!("应为 Http 记录");
        }

        let tls = CaptureRecord::Tls(Box::new(TlsMeta {
            timestamp_unix: 200,
            sni: Some("s.example.com".into()),
            target: "1.2.3.4:443".into(),
            duration_ms: 3000,
            tls_version: Some("TLSv1.3".into()),
            cert_subject: None,
            mode: CaptureMode::Proxy,
            decrypt: DecryptStatus::CapturedNotDecrypted,
            note: None,
        }));
        assert_eq!(tls.mode(), CaptureMode::Proxy);

        let mqtt = CaptureRecord::Mqtt(Box::new(MqttCapture {
            timestamp_unix: 300,
            broker: "b:1883".into(),
            client_id: Some("c1".into()),
            outgoing: true,
            packet_type: MqttPacketType::Publish,
            topic: Some("dev/data".into()),
            qos: Some(1),
            retain: false,
            dup: false,
            payload: Some("{}".into()),
            payload_is_text: true,
            mode: CaptureMode::Tcpdump,
            status_note: "明文 TCP 捕获".into(),
        }));
        assert_eq!(mqtt.mode(), CaptureMode::Tcpdump);

        // serde 往返（持久化/导出模型）
        for record in [&http, &tls, &mqtt] {
            let json = serde_json::to_string(record).unwrap();
            let _back: CaptureRecord = serde_json::from_str(&json).unwrap();
        }
    }

    #[test]
    fn 过滤_各维度() {
        let make_http = |method: &str, url: &str, status: u16, body: Option<&str>| {
            CaptureRecord::Http(Box::new(HttpCapture {
                timestamp_unix: 1,
                method: method.into(),
                url: url.into(),
                host: url::Url::parse(url).ok().and_then(|u| u.host_str().map(|s| s.to_string())).unwrap_or_default(),
                path: "/".into(),
                request_headers: vec![],
                raw_sensitive_headers: vec![],
                request_body: None,
                request_body_note: None,
                status: Some(status),
                response_headers: vec![],
                response_body: body.map(|b| b.to_string()),
                response_body_note: None,
                duration_ms: 1,
                request_size: 0,
                response_size: 0,
                mode: CaptureMode::Proxy,
                decrypt: DecryptStatus::Decrypted,
                is_https: false,
                client_addr: None,
                server_addr: None,
            }))
        };
        let rec = make_http("GET", "http://api.test.com/users", 200, Some("token=abc"));

        // 空过滤全通过
        assert!(CaptureFilter::default().matches(&rec));

        // 关键词：URL/Host 子串（大小写不敏感）
        let mut f = CaptureFilter { keyword: "API.TEST".into(), ..Default::default() };
        assert!(f.matches(&rec));
        f.keyword = "other.com".into();
        assert!(!f.matches(&rec));

        // 关键词：响应体命中（OR 语义）
        let f4 = CaptureFilter { keyword: "TOKEN=abc".into(), ..Default::default() };
        assert!(f4.matches(&rec));

        // 方法/状态码
        let f2 = CaptureFilter { method: Some("GET".into()), status: Some(200), ..Default::default() };
        assert!(f2.matches(&rec));
        let f3 = CaptureFilter { status: Some(404), ..Default::default() };
        assert!(!f3.matches(&rec));

        // 协议类型互斥
        let f5 = CaptureFilter { kind: Some(CaptureKind::Mqtt), ..Default::default() };
        assert!(!f5.matches(&rec));
        let f6 = CaptureFilter { kind: Some(CaptureKind::Http), ..Default::default() };
        assert!(f6.matches(&rec));

        // 采集模式/解密状态
        let f7 = CaptureFilter { mode: Some(CaptureMode::Tcpdump), ..Default::default() };
        assert!(!f7.matches(&rec));
        let f8 = CaptureFilter { decrypt: Some(DecryptStatus::Decrypted), ..Default::default() };
        assert!(f8.matches(&rec));

        // TLS 元数据记录：method/status 维度即排除；关键词匹配 target/SNI
        let tls = CaptureRecord::Tls(Box::new(TlsMeta {
            timestamp_unix: 2,
            sni: Some("secure.example.com".into()),
            target: "1.2.3.4:443".into(),
            duration_ms: 100,
            tls_version: None,
            cert_subject: None,
            mode: CaptureMode::Proxy,
            decrypt: DecryptStatus::CapturedNotDecrypted,
            note: None,
        }));
        assert!(CaptureFilter { keyword: "secure.example".into(), ..Default::default() }.matches(&tls));
        assert!(CaptureFilter { keyword: "1.2.3.4".into(), ..Default::default() }.matches(&tls));
        assert!(!CaptureFilter { method: Some("GET".into()), ..Default::default() }.matches(&tls));
        assert!(CaptureFilter { kind: Some(CaptureKind::Tls), ..Default::default() }.matches(&tls));
        assert!(CaptureFilter { decrypt: Some(DecryptStatus::CapturedNotDecrypted), ..Default::default() }.matches(&tls));

        // MQTT 记录：关键词匹配 broker/topic/payload；decrypt 维度即排除
        let mqtt_rec = CaptureRecord::Mqtt(Box::new(MqttCapture {
            timestamp_unix: 3,
            broker: "mqtt.example.com:1883".into(),
            client_id: Some("dev1".into()),
            outgoing: true,
            packet_type: MqttPacketType::Publish,
            topic: Some("dev/telemetry".into()),
            qos: Some(1),
            retain: false,
            dup: false,
            payload: Some("{\"temp\":25}".into()),
            payload_is_text: true,
            mode: CaptureMode::Tcpdump,
            status_note: "明文 TCP 捕获".into(),
        }));
        assert!(CaptureFilter { keyword: "telemetry".into(), ..Default::default() }.matches(&mqtt_rec));
        assert!(CaptureFilter { keyword: "temp".into(), ..Default::default() }.matches(&mqtt_rec));
        assert!(CaptureFilter { keyword: "mqtt.example".into(), ..Default::default() }.matches(&mqtt_rec));
        assert!(!CaptureFilter { keyword: "nothing".into(), ..Default::default() }.matches(&mqtt_rec));
        assert!(CaptureFilter { kind: Some(CaptureKind::Mqtt), ..Default::default() }.matches(&mqtt_rec));
        assert!(!CaptureFilter { decrypt: Some(DecryptStatus::Decrypted), ..Default::default() }.matches(&mqtt_rec));

        // 隐藏 MQTT 心跳开关（用户 2026-12-25）：PINGREQ/PINGRESP 被过滤，
        // 普通 PUBLISH 不受影响；关闭开关后心跳恢复可见
        let pingreq = CaptureRecord::Mqtt(Box::new(MqttCapture {
            packet_type: MqttPacketType::Pingreq,
            topic: None,
            qos: None,
            payload: None,
            ..match &mqtt_rec {
                CaptureRecord::Mqtt(m) => (**m).clone(),
                _ => unreachable!(),
            }
        }));
        let pingresp = CaptureRecord::Mqtt(Box::new(MqttCapture {
            packet_type: MqttPacketType::Pingresp,
            ..match &mqtt_rec {
                CaptureRecord::Mqtt(m) => (**m).clone(),
                _ => unreachable!(),
            }
        }));
        let hide = CaptureFilter { hide_mqtt_heartbeat: true, ..Default::default() };
        assert!(!hide.matches(&pingreq));
        assert!(!hide.matches(&pingresp));
        assert!(hide.matches(&mqtt_rec), "PUBLISH 不应被心跳开关过滤");
        assert!(!CaptureFilter { hide_mqtt_heartbeat: true, kind: Some(CaptureKind::Http), ..Default::default() }.matches(&mqtt_rec));
        let show = CaptureFilter { hide_mqtt_heartbeat: false, ..Default::default() };
        assert!(show.matches(&pingreq));
        assert!(show.matches(&pingresp));
    }

    #[test]
    fn 过滤_时间范围() {
        let make_at = |ts: u64| {
            CaptureRecord::Mqtt(Box::new(MqttCapture {
                timestamp_unix: ts,
                broker: "b:1883".into(),
                client_id: None,
                outgoing: true,
                packet_type: MqttPacketType::Pingreq,
                topic: None,
                qos: None,
                retain: false,
                dup: false,
                payload: None,
                payload_is_text: true,
                mode: CaptureMode::Tcpdump,
                status_note: String::new(),
            }))
        };
        let rec = make_at(1000);
        assert_eq!(rec.timestamp_unix(), 1000);

        // 闭区间边界：等于起止秒均通过
        assert!(CaptureFilter { time_start: Some(1000), time_end: Some(1000), ..Default::default() }.matches(&rec));
        // 越界拒绝
        assert!(!CaptureFilter { time_start: Some(1001), ..Default::default() }.matches(&rec));
        assert!(!CaptureFilter { time_end: Some(999), ..Default::default() }.matches(&rec));
        // 单侧限定
        assert!(CaptureFilter { time_start: Some(500), ..Default::default() }.matches(&rec));
        assert!(CaptureFilter { time_end: Some(1500), ..Default::default() }.matches(&rec));

        // 与关键词/协议维度叠加（AND 语义）
        let f = CaptureFilter {
            keyword: "nothing".into(),
            time_start: Some(500),
            time_end: Some(1500),
            ..Default::default()
        };
        assert!(!f.matches(&rec));
        let f2 = CaptureFilter {
            kind: Some(CaptureKind::Http),
            time_start: Some(500),
            ..Default::default()
        };
        assert!(!f2.matches(&rec));
    }

    #[test]
    fn 导出_json诊断与har() {
        let http = CaptureRecord::Http(Box::new(HttpCapture {
            timestamp_unix: 784111777,
            method: "POST".into(),
            url: "http://api.test/x".into(),
            host: "api.test".into(),
            path: "/x".into(),
            request_headers: vec![("Authorization".into(), "Bea***lue".into())],
            raw_sensitive_headers: vec![],
            request_body: Some("{}".into()),
            request_body_note: None,
            status: Some(201),
            response_headers: vec![("Content-Type".into(), "application/json".into())],
            response_body: Some(r#"{"ok":1}"#.into()),
            response_body_note: None,
            duration_ms: 42,
            request_size: 2,
            response_size: 8,
            mode: CaptureMode::Proxy,
            decrypt: DecryptStatus::Decrypted,
            is_https: false,
            client_addr: Some("127.0.0.1:5000".into()),
            server_addr: None,
        }));
        let mqtt = CaptureRecord::Mqtt(Box::new(MqttCapture {
            timestamp_unix: 784111778,
            broker: "b:1883".into(),
            client_id: None,
            outgoing: false,
            packet_type: MqttPacketType::Pingresp,
            topic: None,
            qos: None,
            retain: false,
            dup: false,
            payload: None,
            payload_is_text: false,
            mode: CaptureMode::Tcpdump,
            status_note: "明文".into(),
        }));

        // JSON 诊断：全部记录
        let json = export_json_diagnostic(&[&http, &mqtt]);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["generator"], "ADB Desk 网络监控");
        assert_eq!(v["records"].as_array().unwrap().len(), 2);

        // HAR：只含 HTTP 记录（MQTT/TLS 不进 HAR）
        let har = export_capture_har(&[&http, &mqtt]);
        let hv: serde_json::Value = serde_json::from_str(&har).unwrap();
        let entries = hv["log"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["request"]["method"], "POST");
        assert_eq!(entries[0]["response"]["status"], 201);
        assert_eq!(entries[0]["_captureMode"], "代理");
        assert_eq!(entries[0]["startedDateTime"], "1994-11-06T08:49:37Z");
    }

    #[test]
    fn 模式与状态中文标签() {
        assert_eq!(CaptureMode::Proxy.label(), "代理");
        assert_eq!(CaptureMode::Tcpdump.label(), "抓包");
        assert_eq!(CaptureMode::FileReplay.label(), "文件回放");
        // FileReplay serde snake_case（导出/诊断文件字段）
        let s = serde_json::to_string(&CaptureMode::FileReplay).unwrap();
        assert_eq!(s, "\"file_replay\"");
        let back: CaptureMode = serde_json::from_str(&s).unwrap();
        assert_eq!(back, CaptureMode::FileReplay);
        assert_eq!(DecryptStatus::Decrypted.label(), "已解密");
        assert_eq!(DecryptStatus::CertUntrusted.label(), "证书不受信任");
        assert_eq!(DecryptStatus::PinningFailed.label(), "Pinning 失败");
        // serde 往返（持久化模型）
        let s = serde_json::to_string(&DecryptStatus::CapturedNotDecrypted).unwrap();
        assert_eq!(s, "\"captured_not_decrypted\"");
        let back: DecryptStatus = serde_json::from_str(&s).unwrap();
        assert_eq!(back, DecryptStatus::CapturedNotDecrypted);
    }

    // ---- Body 解码（返工 R1：乱码根因回归）----

    fn hl(pairs: &[(&str, &str)]) -> HeaderList {
        pairs
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn chunked解码_基本与增量() {
        // 基本：两块 + 终止块
        let wire = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(dechunk(wire).unwrap(), b"hello world");

        // 增量推进（模拟代理逐次读到部分字节）
        let mut d = ChunkedDecoder::new();
        d.advance(b"5\r\nhel");
        assert!(!d.is_finished());
        assert!(d.payload().is_none());
        d.advance(b"5\r\nhello\r\n6\r\n world\r\n0\r\n");
        assert!(!d.is_finished()); // 缺最终 CRLF
        d.advance(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n");
        assert!(d.is_finished());
        assert_eq!(d.payload().unwrap(), b"hello world");

        // chunk-ext 忽略 + trailer 行
        let wire2 = b"3;ext=1\r\nabc\r\n0\r\nX-Trailer: v\r\n\r\n";
        assert_eq!(dechunk(wire2).unwrap(), b"abc");

        // 十六进制大写块长
        assert_eq!(dechunk(b"A\r\n0123456789\r\n0\r\n\r\n").unwrap(), b"0123456789");

        // 非法块长 → malformed（不产出载荷）
        let mut bad = ChunkedDecoder::new();
        bad.advance(b"zz\r\nabc\r\n0\r\n\r\n");
        assert!(bad.is_finished());
        assert!(bad.payload().is_none());
    }

    #[test]
    fn chunked解码_体内含伪终止序列不误判() {
        // 回归：旧字节模式扫描会被 body 中的 "\r\n0\r\n\r\n" 误判提前截断；
        // 帧解析按块长驱动，内容不影响判定
        let payload = b"line1\r\n0\r\n\r\nline2";
        let mut wire = format!("{:X}\r\n", payload.len()).into_bytes();
        wire.extend_from_slice(payload);
        wire.extend_from_slice(b"\r\n0\r\n\r\n");
        assert_eq!(dechunk(&wire).unwrap(), payload);
    }

    #[test]
    fn body解码_gzip解压() {
        use std::io::Write as _;
        let text = r#"{"code":0,"msg":"成功","data":[1,2,3]}"#;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(text.as_bytes()).unwrap();
        let gz = enc.finish().unwrap();

        let headers = hl(&[
            ("Content-Type", "application/json"),
            ("Content-Encoding", "gzip"),
        ]);
        let d = decode_http_body(&headers, &gz);
        assert_eq!(d.text.as_deref(), Some(text));
        assert_eq!(d.raw_len, gz.len());
        assert_eq!(d.decoded_len, text.len());

        // chunked + gzip 组合（真实 App 常见形态）
        let mut wire = format!("{:X}\r\n", gz.len()).into_bytes();
        wire.extend_from_slice(&gz);
        wire.extend_from_slice(b"\r\n0\r\n\r\n");
        let headers2 = hl(&[
            ("Content-Type", "application/json"),
            ("Content-Encoding", "gzip"),
            ("Transfer-Encoding", "chunked"),
        ]);
        let d2 = decode_http_body(&headers2, &wire);
        assert_eq!(d2.text.as_deref(), Some(text));
    }

    #[test]
    fn body解码_charset_gbk回退() {
        // GBK 编码中文（「你好，世界」）
        let (gbk, _, _) = encoding_rs::GBK.encode("你好，世界");
        // 显式声明 charset=GBK
        let headers = hl(&[("Content-Type", "text/html; charset=GBK")]);
        let d = decode_http_body(&headers, &gbk);
        assert_eq!(d.text.as_deref(), Some("你好，世界"));
        // 未声明 charset 的 GBK 字节 → UTF-8 失败后 GBK 回退
        let headers2 = hl(&[("Content-Type", "text/html")]);
        let d2 = decode_http_body(&headers2, &gbk);
        assert_eq!(d2.text.as_deref(), Some("你好，世界"));
        assert!(d2.note.as_deref().unwrap().contains("GBK"));
    }

    #[test]
    fn body解码_二进制诚实标注() {
        // PNG 魔数 + 随机二进制：text=None，note 说明字节数（不伪装明文）
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&[0u8, 255u8, 1u8, 254u8][..]);
        let headers = hl(&[("Content-Type", "image/png")]);
        let d = decode_http_body(&headers, &png);
        assert!(d.text.is_none());
        let note = d.note.unwrap();
        assert!(note.contains("二进制"), "note={note}");
        assert!(note.contains("image/png"), "note={note}");

        // Brotli 不支持：如实标注（不显示压缩乱码）
        let headers_br = hl(&[
            ("Content-Type", "text/html"),
            ("Content-Encoding", "br"),
        ]);
        let d_br = decode_http_body(&headers_br, b"compressed-bytes");
        assert!(d_br.text.is_none());
        assert!(d_br.note.unwrap().contains("Brotli"));
    }

    #[test]
    fn body解码_普通utf8透传() {
        let headers = hl(&[("Content-Type", "application/json; charset=utf-8")]);
        let d = decode_http_body(&headers, r#"{"中文":"值"}"#.as_bytes());
        assert_eq!(d.text.as_deref(), Some(r#"{"中文":"值"}"#));
        assert!(d.note.is_none()); // 常规路径无说明
    }

    #[test]
    fn url显示解码_query百分号还原() {
        // 真机用户反馈的实际 URL 形态（返工 R2）
        let url = "http://172.16.14.170/api/v24/partition/getBedNums?data=%7B%22partition_id%22%3A4%7D&company=BL&device_name=TH-3100R&sign=SIG&actioncode=ACTIONCODE";
        let d = decode_url_for_display(url);
        assert!(d.contains(r#"data={"partition_id":4}"#), "got: {d}");
        assert!(d.contains("device_name=TH-3100R"));
        // base 部分不变
        assert!(d.starts_with("http://172.16.14.170/api/v24/partition/getBedNums?"));

        // 无 query 原样返回
        assert_eq!(decode_url_for_display("http://a.com/p"), "http://a.com/p");
        // 空 query 原样返回
        assert_eq!(decode_url_for_display("http://a.com/p?"), "http://a.com/p?");
        // + 号不动（base64 签名常含 +，表单语义转换会破坏值）
        assert_eq!(
            decode_url_for_display("http://a.com/p?sign=ab+cd%3D"),
            "http://a.com/p?sign=ab+cd="
        );
        // path 中的 %2F 不解码（路径分隔语义）
        assert_eq!(
            decode_url_for_display("http://a.com/a%2Fb?x=%2F"),
            "http://a.com/a%2Fb?x=/"
        );
        // 非法 % 序列宽容保留
        assert_eq!(
            decode_url_for_display("http://a.com/p?x=100%zz"),
            "http://a.com/p?x=100%zz"
        );
        // 中文参数值
        assert_eq!(
            decode_url_for_display("http://a.com/p?name=%E5%BC%A0%E4%B8%89"),
            "http://a.com/p?name=张三"
        );
    }

    #[test]
    fn query参数拆分_解码键值对() {
        // 真机形态：JSON 参数 + 普通参数 + 无值参数
        let url = "http://172.16.14.170/api/v24/partition/getBedNums?data=%7B%22partition_id%22%3A4%7D&company=BL&device_name=TH-3100R&flag";
        let params = split_query_params(url);
        assert_eq!(params.len(), 4);
        assert_eq!(params[0], ("data".to_string(), r#"{"partition_id":4}"#.to_string()));
        assert_eq!(params[1], ("company".to_string(), "BL".to_string()));
        assert_eq!(params[2], ("device_name".to_string(), "TH-3100R".to_string()));
        assert_eq!(params[3], ("flag".to_string(), String::new()));
        // 无 query → 空
        assert!(split_query_params("http://a.com/p").is_empty());
        assert!(split_query_params("http://a.com/p?").is_empty());
    }

    /// 构造 HttpCapture 样例（转换测试用）。入参 headers 视为**捕获原值**，
    /// 与生产链路同构：request_headers 走脱敏、raw_sensitive_headers 走原值抽取。
    fn sample_capture(
        method: &str,
        url: &str,
        headers: Vec<(&str, &str)>,
        body: Option<&str>,
    ) -> HttpCapture {
        let raw: HeaderList = headers
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let raw_sensitive_headers = extract_sensitive_headers(&raw);
        HttpCapture {
            timestamp_unix: 1,
            method: method.into(),
            url: url.into(),
            host: "api.test".into(),
            path: "/x".into(),
            request_headers: mask_capture_headers(raw),
            raw_sensitive_headers,
            request_body: body.map(|s| s.to_string()),
            request_body_note: None,
            status: Some(200),
            response_headers: vec![],
            response_body: None,
            response_body_note: None,
            duration_ms: 1,
            request_size: 0,
            response_size: 0,
            mode: CaptureMode::Proxy,
            decrypt: DecryptStatus::Decrypted,
            is_https: false,
            client_addr: None,
            server_addr: None,
        }
    }

    #[test]
    fn 捕获转api请求_方法与url与body() {
        use crate::domain::api_debug::{BodyKind, HttpMethod};
        // POST + JSON body（Content-Type 判定）
        let cap = sample_capture(
            "POST",
            "http://api.test/x?a=1",
            vec![("Content-Type", "application/json")],
            Some(r#"{"k":1}"#),
        );
        let (req, filled, missing) = http_capture_to_api_request(&cap);
        assert_eq!(req.method, HttpMethod::Post);
        // url 原始保留（query 不拆进 params）
        assert_eq!(req.url, "http://api.test/x?a=1");
        assert!(req.params.is_empty());
        assert_eq!(req.body, BodyKind::Json(r#"{"k":1}"#.to_string()));
        assert_eq!((filled, missing), (0, 0));
        // Content-Type 头保留（非敏感）
        assert!(req.headers.iter().any(|h| h.key == "Content-Type"));

        // 无 Content-Type 但内容像 JSON → 仍判 Json
        let cap2 = sample_capture("GET", "http://a.test/y", vec![], Some("[1,2]"));
        let (req2, _, _) = http_capture_to_api_request(&cap2);
        assert_eq!(req2.body, BodyKind::Json("[1,2]".to_string()));

        // 非 JSON → Raw
        let cap3 = sample_capture(
            "PUT",
            "http://a.test/z",
            vec![("Content-Type", "text/plain")],
            Some("hello"),
        );
        let (req3, _, _) = http_capture_to_api_request(&cap3);
        assert_eq!(req3.method, HttpMethod::Put);
        assert_eq!(req3.body, BodyKind::Raw("hello".to_string()));

        // 无 Body → None；二进制（text=None）也 → None
        let cap4 = sample_capture("DELETE", "http://a.test/w", vec![], None);
        let (req4, _, _) = http_capture_to_api_request(&cap4);
        assert_eq!(req4.method, HttpMethod::Delete);
        assert_eq!(req4.body, BodyKind::None);
    }

    #[test]
    fn 捕获转api请求_敏感头以原值明文填入() {
        // R6 阶段 1 反馈：Authorization/Cookie 等必须填入可直接使用的原值，
        // 展示侧仍是掩码（存储即脱敏不变），填入侧走 raw_sensitive_headers
        let cap = sample_capture(
            "GET",
            "http://api.test/x",
            vec![
                ("Authorization", "Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig"),
                ("Cookie", "sid=abc123; theme=dark"),
                ("X-Api-Key", "ak-9f8e7d6c5b4a"),
                ("Accept", "application/json"),
                ("User-Agent", "app/1.0"),
            ],
            None,
        );
        // 展示侧确实已脱敏（存储即脱敏纪律未被破坏）
        assert_eq!(
            cap.request_headers
                .iter()
                .find(|(n, _)| n == "Authorization")
                .map(|(_, v)| v.as_str()),
            Some("Bea***sig")
        );
        let (req, filled, missing) = http_capture_to_api_request(&cap);
        assert_eq!((filled, missing), (3, 0), "三个敏感头应全部以原值填入");
        assert_eq!(req.headers.len(), 5, "敏感头与普通头都保留");
        let get = |k: &str| {
            req.headers
                .iter()
                .find(|h| h.key.eq_ignore_ascii_case(k))
                .map(|h| h.value.as_str())
                .unwrap_or("")
        };
        // 原值明文完整回填（可直接发送，非掩码）
        assert_eq!(get("Authorization"), "Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig");
        assert_eq!(get("Cookie"), "sid=abc123; theme=dark");
        assert_eq!(get("X-Api-Key"), "ak-9f8e7d6c5b4a");
        // 非敏感头不受影响
        assert_eq!(get("Accept"), "application/json");
        assert_eq!(get("User-Agent"), "app/1.0");
        // 认证不臆造（凭据以 Header 原值形态带入，auth 保持 None）
        assert!(matches!(
            req.auth,
            crate::domain::api_debug::AuthKind::None
        ));
    }

    #[test]
    fn 捕获转api请求_原值不可得的敏感头跳过并计数() {
        // 边界：raw_sensitive_headers 缺失（如旧版导出文件回读的反序列化记录）
        // → 掩码值不可用，跳过并计数，由 UI 如实提示手动补全
        let mut cap = sample_capture(
            "GET",
            "http://api.test/x",
            vec![("Authorization", "Bearer secret"), ("Accept", "*/*")],
            None,
        );
        cap.raw_sensitive_headers.clear();
        let (req, filled, missing) = http_capture_to_api_request(&cap);
        assert_eq!((filled, missing), (0, 1));
        assert_eq!(req.headers.len(), 1, "只剩非敏感头");
        assert!(req.headers.iter().all(|h| !h.key.eq_ignore_ascii_case("authorization")));
    }

    #[test]
    fn 捕获转api请求_未知方法兜底get() {
        // 被动抓包「（未捕获）」等异常方法串 → 兜底 GET，不 panic 不臆造
        let cap = sample_capture("（未捕获）", "http://api.test/x", vec![], None);
        let (req, _, _) = http_capture_to_api_request(&cap);
        assert_eq!(req.method, crate::domain::api_debug::HttpMethod::Get);
        // 大小写不敏感
        let cap2 = sample_capture("post", "http://a.test/x", vec![], None);
        let (req2, _, _) = http_capture_to_api_request(&cap2);
        assert_eq!(req2.method, crate::domain::api_debug::HttpMethod::Post);
    }
}
