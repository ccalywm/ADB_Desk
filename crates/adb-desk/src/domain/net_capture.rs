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
}

impl CaptureMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Proxy => "代理",
            Self::Tcpdump => "抓包",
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
    /// 请求体（None = 无 Body；截断上限由服务层控制）
    pub request_body: Option<String>,
    /// 响应状态码（未收到响应为 None）
    pub status: Option<u16>,
    /// 响应头（脱敏存储）
    pub response_headers: HeaderList,
    /// 响应体
    pub response_body: Option<String>,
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
            request_body: None,
            status: Some(200),
            response_headers: vec![],
            response_body: None,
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
                request_body: None,
                status: Some(status),
                response_headers: vec![],
                response_body: body.map(|b| b.to_string()),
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
            request_body: Some("{}".into()),
            status: Some(201),
            response_headers: vec![("Content-Type".into(), "application/json".into())],
            response_body: Some(r#"{"ok":1}"#.into()),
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
        assert_eq!(DecryptStatus::Decrypted.label(), "已解密");
        assert_eq!(DecryptStatus::CertUntrusted.label(), "证书不受信任");
        assert_eq!(DecryptStatus::PinningFailed.label(), "Pinning 失败");
        // serde 往返（持久化模型）
        let s = serde_json::to_string(&DecryptStatus::CapturedNotDecrypted).unwrap();
        assert_eq!(s, "\"captured_not_decrypted\"");
        let back: DecryptStatus = serde_json::from_str(&s).unwrap();
        assert_eq!(back, DecryptStatus::CapturedNotDecrypted);
    }
}
