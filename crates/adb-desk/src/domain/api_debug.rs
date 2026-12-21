// API 调试域模型（第十阶段）：请求/响应模型、认证与 Body 组装、Cookie、
// 变量替换、JSON 美化、敏感信息脱敏、HAR 导出。
// 纯函数，无 gpui 依赖，可独立单元测试。
//
// 纪律（总指令 2.1/七）：
// - 不阻塞主线程由服务层保证（本层只做纯计算）；
// - 敏感信息默认脱敏（10.5）：Authorization/Cookie/Set-Cookie 等白名单，
//   展示与日志走 mask_* 系列，原始值只在发送时使用；
// - JSON 格式化保留键顺序与数字原文（自实现，不依赖 serde_json 的
//   preserve_order feature——默认 BTreeMap 会重排键，调试场景不可接受）。

use std::fmt;

use serde::{Deserialize, Serialize};

/// HTTP 方法（10.1 全部七种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    /// 全部方法（UI 下拉数据源）。
    pub fn all() -> [HttpMethod; 7] {
        [
            Self::Get,
            Self::Post,
            Self::Put,
            Self::Patch,
            Self::Delete,
            Self::Head,
            Self::Options,
        ]
    }
}

impl fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 认证方式（10.2 四种）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthKind {
    /// 无认证
    #[default]
    None,
    /// Basic：base64(user:password) 放 Authorization 头
    Basic { user: String, password: String },
    /// Bearer Token
    Bearer { token: String },
    /// API Key：可放 Header 或 Query
    ApiKey {
        name: String,
        value: String,
        /// true = 放请求头（默认）；false = 放 Query 参数
        in_header: bool,
    },
}

/// Body 形态（10.2 四种）。
///
/// 用相邻标签（tag + content）而非内部标签：serde 的内部标签无法序列化
/// 含 String/Vec 的新类型变体（Json(String)/Raw(String) 会报
/// "cannot serialize tagged newtype variant"）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum BodyKind {
    /// 无 Body
    #[default]
    None,
    /// JSON（原文；发送前做语法校验）
    Json(String),
    /// Raw Text（原文；Content-Type 由用户 Headers 决定，缺省 text/plain）
    Raw(String),
    /// application/x-www-form-urlencoded
    FormUrlencoded(Vec<KvItem>),
    /// multipart/form-data（boundary 由 encode 时生成/传入）
    Multipart(Vec<MultipartField>),
}

/// 键值条目（Headers/Query/表单字段共用，带启用开关——UI 可临时禁用某行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KvItem {
    pub key: String,
    pub value: String,
    /// 是否启用（false = UI 显示但不参与请求）
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl KvItem {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
        }
    }

    /// 过滤出启用且键非空的条目（发送时用）。
    pub fn active(items: &[KvItem]) -> Vec<&KvItem> {
        items
            .iter()
            .filter(|item| item.enabled && !item.key.trim().is_empty())
            .collect()
    }
}

/// multipart 字段（支持文件形态：filename + content_type 可选）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultipartField {
    pub name: String,
    /// 文本内容（文件形态时为文件内容文本；二进制文件不在本阶段范围）
    pub value: String,
    /// 文件名（Some = 文件字段）
    #[serde(default)]
    pub filename: Option<String>,
    /// 字段 Content-Type（可选）
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 完整请求定义（UI 编辑态 + 历史回放共用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiRequest {
    pub method: HttpMethod,
    /// 基础 URL（可含既有 query；params 追加在其后）
    pub url: String,
    /// Query 参数（追加到 URL）
    #[serde(default)]
    pub params: Vec<KvItem>,
    /// 请求头（Content-Type 由 Body 形态自动补，用户显式设置优先）
    #[serde(default)]
    pub headers: Vec<KvItem>,
    /// 认证
    #[serde(default)]
    pub auth: AuthKind,
    /// Body
    #[serde(default)]
    pub body: BodyKind,
}

impl Default for ApiRequest {
    fn default() -> Self {
        Self {
            method: HttpMethod::Get,
            url: String::new(),
            params: Vec::new(),
            headers: Vec::new(),
            auth: AuthKind::None,
            body: BodyKind::None,
        }
    }
}

/// 响应体内容分类（决定 UI 用哪种视图渲染，10.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    /// 空响应（204/HEAD 等）
    Empty,
    /// JSON（可格式化展示）
    Json,
    /// HTML（源码展示，不做浏览器级渲染）
    Html,
    /// 其它文本
    Text,
    /// 二进制（不展示内容，只给大小与类型）
    Binary,
}

// ---- URL 与 Query 组装 ----

/// 组装最终 URL：基础 URL + 启用的 Query 参数（百分号编码）。
///
/// 规则：基础 URL 已含 `?` 时用 `&` 续接；键值都做百分号编码
/// （RFC 3986 query 子集，空格编为 %20 而非 +）。
/// 返回 Err(中文原因) 供 UI 直接展示。
pub fn build_url(base: &str, params: &[KvItem]) -> Result<String, String> {
    let base = base.trim();
    if base.is_empty() {
        return Err("URL 不能为空".to_string());
    }
    // 无 scheme 时补 https://（用户常省略；明确告知按 https 处理）
    let normalized = if base.starts_with("http://") || base.starts_with("https://") {
        base.to_string()
    } else {
        format!("https://{base}")
    };
    let parsed = url::Url::parse(&normalized)
        .map_err(|err| format!("URL 不合法：{err}（原始输入：{base}）"))?;

    let active = KvItem::active(params);
    if active.is_empty() {
        return Ok(parsed.to_string());
    }
    let mut out = parsed.to_string();
    let sep = if parsed.query().is_some() { '&' } else { '?' };
    // 已有 query 时 parsed.to_string() 末尾不含 '?'，直接拼分隔符
    let mut first = true;
    for item in active {
        out.push(if first { sep } else { '&' });
        first = false;
        out.push_str(&encode_query_component(item.key.trim()));
        out.push('=');
        out.push_str(&encode_query_component(&item.value));
    }
    Ok(out)
}

/// Query 组件百分号编码（保留 unreserved 字符，空格 → %20）。
pub fn encode_query_component(text: &str) -> String {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    // query 中允许出现的子集（RFC 3986 pchar 去掉 ':' '@' 以避免歧义）
    const KEEP: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    utf8_percent_encode(text, KEEP).to_string()
}

// ---- 认证组装 ----

/// 认证产生的请求头（ApiKey 的 Query 形态不在此处，见 auth_query_param）。
pub fn auth_headers(auth: &AuthKind) -> Vec<(String, String)> {
    match auth {
        AuthKind::None => Vec::new(),
        AuthKind::Basic { user, password } => vec![(
            "Authorization".to_string(),
            format!("Basic {}", base64_encode(format!("{user}:{password}").as_bytes())),
        )],
        AuthKind::Bearer { token } => {
            vec![("Authorization".to_string(), format!("Bearer {token}"))]
        }
        AuthKind::ApiKey {
            name,
            value,
            in_header: true,
        } if !name.trim().is_empty() => {
            vec![(name.trim().to_string(), value.clone())]
        }
        AuthKind::ApiKey { .. } => Vec::new(),
    }
}

/// 认证产生的 Query 参数（ApiKey 的 in_header=false 形态）。
pub fn auth_query_param(auth: &AuthKind) -> Option<(String, String)> {
    match auth {
        AuthKind::ApiKey {
            name,
            value,
            in_header: false,
        } if !name.trim().is_empty() => Some((name.trim().to_string(), value.clone())),
        _ => None,
    }
}

/// Base64 编码（标准字母表 + '=' 填充；自实现避免为 12 行逻辑新增依赖）。
pub fn base64_encode(input: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(CHARS[((n >> 18) & 63) as usize] as char);
        out.push(CHARS[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            CHARS[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            CHARS[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

// ---- Body 组装 ----

/// Body 编码结果：(Content-Type, 字节)。BodyKind::None 返回 (None, 空)。
/// multipart 的 boundary 由调用方传入（便于复现/测试）。
pub fn encode_body(body: &BodyKind, boundary: &str) -> (Option<String>, Vec<u8>) {
    match body {
        BodyKind::None => (None, Vec::new()),
        BodyKind::Json(text) => (Some("application/json".to_string()), text.as_bytes().to_vec()),
        BodyKind::Raw(text) => (Some("text/plain".to_string()), text.as_bytes().to_vec()),
        BodyKind::FormUrlencoded(items) => (
            Some("application/x-www-form-urlencoded".to_string()),
            encode_form_urlencoded(items).into_bytes(),
        ),
        BodyKind::Multipart(fields) => (
            Some(format!("multipart/form-data; boundary={boundary}")),
            encode_multipart(fields, boundary),
        ),
    }
}

/// x-www-form-urlencoded 编码（键值均百分号编码，空格 → +，HTML 表单惯例）。
pub fn encode_form_urlencoded(items: &[KvItem]) -> String {
    KvItem::active(items)
        .iter()
        .map(|item| {
            format!(
                "{}={}",
                encode_form_component(item.key.trim()),
                encode_form_component(&item.value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// 表单组件编码：同 query 编码但空格编为 '+'（application/x-www-form-urlencoded 规范）。
fn encode_form_component(text: &str) -> String {
    encode_query_component(text).replace("%20", "+")
}

/// multipart/form-data 编码（RFC 7578；CRLF 行尾）。
pub fn encode_multipart(fields: &[MultipartField], boundary: &str) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for field in fields.iter().filter(|f| f.enabled && !f.name.trim().is_empty()) {
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        let disposition = match &field.filename {
            Some(name) => format!(
                "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"",
                escape_quote(field.name.trim()),
                escape_quote(name)
            ),
            None => format!(
                "Content-Disposition: form-data; name=\"{}\"",
                escape_quote(field.name.trim())
            ),
        };
        out.extend_from_slice(disposition.as_bytes());
        out.extend_from_slice(b"\r\n");
        if let Some(ct) = &field.content_type {
            if !ct.trim().is_empty() {
                out.extend_from_slice(format!("Content-Type: {}\r\n", ct.trim()).as_bytes());
            }
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(field.value.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

/// 转义双引号（multipart 的 name/filename 参数值）。
fn escape_quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 生成 multipart boundary（时间戳+进程内计数，足够唯一且不含特殊字符）。
pub fn generate_boundary() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("----ADBDeskBoundary{nanos:09}{seq:06}")
}

/// 校验 JSON 文本语法（发送前提示，避免把明显错误发出去）。
/// 返回 Err(中文原因 + serde 原文)。
pub fn validate_json(text: &str) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|_| ())
        .map_err(|err| format!("JSON 语法错误：{err}"))
}

// ---- 响应分类与 JSON 美化 ----

/// 按 Content-Type 与字节内容分类响应体。
pub fn classify_content(content_type: Option<&str>, body: &[u8]) -> ContentKind {
    if body.is_empty() {
        return ContentKind::Empty;
    }
    let ct = content_type.unwrap_or("").to_lowercase();
    // Content-Type 优先（服务端权威）
    if ct.contains("json") {
        return ContentKind::Json;
    }
    if ct.contains("html") || ct.contains("xml") {
        return ContentKind::Html;
    }
    if ct.starts_with("text/") || ct.contains("javascript") || ct.contains("urlencoded") {
        return ContentKind::Text;
    }
    if !ct.is_empty() && !ct.contains("octet-stream") {
        // 其它已声明类型（image/*、application/pdf 等）视为二进制
        return ContentKind::Binary;
    }
    // 无 Content-Type：按内容嗅探
    if looks_like_text(body) {
        let head: String = body.iter().take(512).map(|&b| b as char).collect();
        let trimmed = head.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            ContentKind::Json
        } else if trimmed.starts_with("<!") || trimmed.starts_with("<html") {
            ContentKind::Html
        } else {
            ContentKind::Text
        }
    } else {
        ContentKind::Binary
    }
}

/// 文本嗅探：无 NUL 字节且可 UTF-8 解码即视为文本（前 8KB 采样）。
fn looks_like_text(body: &[u8]) -> bool {
    let sample = &body[..body.len().min(8192)];
    !sample.contains(&0) && std::str::from_utf8(sample).is_ok()
}

/// JSON 美化：2 空格缩进，**保留键顺序与数字/字符串原文**。
/// 非法 JSON 返回 None（UI 回退 Raw 视图）。
///
/// 不用 serde_json::to_string_pretty——其默认 Map 是 BTreeMap，会按字典序
/// 重排键，调试场景（对照服务端字段顺序）不可接受。
pub fn format_json(text: &str) -> Option<String> {
    let mut fmt = JsonFormatter::new(text.as_bytes());
    fmt.skip_ws();
    fmt.value(0)?;
    fmt.skip_ws();
    if fmt.pos != fmt.src.len() {
        return None; // 尾部有多余内容，非法
    }
    Some(fmt.out)
}

/// 保序 JSON 格式化器：递归下降，直接拷贝原文 token（不解析值语义）。
struct JsonFormatter<'a> {
    src: &'a [u8],
    pos: usize,
    out: String,
}

impl<'a> JsonFormatter<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self {
            src,
            pos: 0,
            out: String::with_capacity(src.len() + src.len() / 4),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn push_indent(&mut self, depth: usize) {
        self.out.push('\n');
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }

    /// 解析一个值并写入 out；失败返回 None。
    fn value(&mut self, depth: usize) -> Option<()> {
        match self.peek()? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string_raw(),
            _ => self.scalar(),
        }
    }

    /// 对象：保留键顺序；空对象输出 {}。
    fn object(&mut self, depth: usize) -> Option<()> {
        self.pos += 1; // '{'
        self.skip_ws();
        if self.peek()? == b'}' {
            self.pos += 1;
            self.out.push_str("{}");
            return Some(());
        }
        self.out.push('{');
        let mut first = true;
        loop {
            self.skip_ws();
            if !first {
                self.out.push(',');
            }
            first = false;
            self.push_indent(depth + 1);
            // 键必须是字符串
            if self.peek()? != b'"' {
                return None;
            }
            self.string_raw()?;
            self.skip_ws();
            if self.peek()? != b':' {
                return None;
            }
            self.pos += 1;
            self.out.push_str(": ");
            self.skip_ws();
            self.value(depth + 1)?;
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    self.push_indent(depth);
                    self.out.push('}');
                    return Some(());
                }
                _ => return None,
            }
        }
    }

    /// 数组：空数组输出 []。
    fn array(&mut self, depth: usize) -> Option<()> {
        self.pos += 1; // '['
        self.skip_ws();
        if self.peek()? == b']' {
            self.pos += 1;
            self.out.push_str("[]");
            return Some(());
        }
        self.out.push('[');
        let mut first = true;
        loop {
            self.skip_ws();
            if !first {
                self.out.push(',');
            }
            first = false;
            self.push_indent(depth + 1);
            self.value(depth + 1)?;
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b']' => {
                    self.pos += 1;
                    self.push_indent(depth);
                    self.out.push(']');
                    return Some(());
                }
                _ => return None,
            }
        }
    }

    /// 原样拷贝一个 JSON 字符串（含转义序列），不解析其内容。
    fn string_raw(&mut self) -> Option<()> {
        if self.peek()? != b'"' {
            return None;
        }
        let start = self.pos;
        self.pos += 1;
        loop {
            match self.peek()? {
                b'\\' => {
                    self.pos += 2; // 跳过转义字符本身
                    if self.pos > self.src.len() {
                        return None;
                    }
                }
                b'"' => {
                    self.pos += 1;
                    let raw = std::str::from_utf8(self.src.get(start..self.pos)?).ok()?;
                    self.out.push_str(raw);
                    return Some(());
                }
                _ => self.pos += 1,
            }
        }
    }

    /// 原样拷贝标量（数字/true/false/null）到分隔符为止。
    fn scalar(&mut self) -> Option<()> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            match b {
                b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r' => break,
                _ => self.pos += 1,
            }
        }
        if self.pos == start {
            return None;
        }
        let raw = std::str::from_utf8(self.src.get(start..self.pos)?).ok()?;
        // 只接受合法标量字面量
        let ok = raw == "true"
            || raw == "false"
            || raw == "null"
            || raw.parse::<f64>().is_ok()
            || raw.parse::<i128>().is_ok();
        if !ok {
            return None;
        }
        self.out.push_str(raw);
        Some(())
    }
}

// ---- 敏感信息脱敏（10.5 / 隐私） ----

/// 敏感请求/响应头名（小写比对）。
pub const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "x-csrf-token",
    "x-xsrf-token",
];

/// 头名是否敏感（大小写不敏感）。
pub fn is_sensitive_header(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    SENSITIVE_HEADERS.iter().any(|s| *s == lower)
}

/// 脱敏单个头值：保留首尾各 3 字符，中间以 *** 代替（长度不足以保留时全掩）。
pub fn mask_value(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return "***".to_string();
    }
    let head: String = chars[..3].iter().collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{head}***{tail}")
}

/// 脱敏头列表（展示/日志/导出用；发送时用原始值）。
pub fn mask_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            if is_sensitive_header(name) {
                (name.clone(), mask_value(value))
            } else {
                (name.clone(), value.clone())
            }
        })
        .collect()
}

// ---- 变量替换与环境（10.5） ----

/// 环境变量条目。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 环境（命名 + 变量集）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApiEnv {
    pub name: String,
    #[serde(default)]
    pub vars: Vec<EnvVar>,
}

/// `{{name}}` 变量替换（未定义变量原样保留，便于用户发现拼写错误）。
pub fn substitute_vars(text: &str, vars: &[EnvVar]) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        if pos + 1 < bytes.len() && bytes[pos] == b'{' && bytes[pos + 1] == b'{' {
            // 找配对的 }}
            if let Some(rel_end) = text[pos + 2..].find("}}") {
                let name = &text[pos + 2..pos + 2 + rel_end];
                let found = vars.iter().find(|v| v.enabled && v.name == name.trim());
                match found {
                    Some(var) => out.push_str(&var.value),
                    None => {
                        // 未定义：原样保留 {{name}}
                        out.push_str(&text[pos..pos + 2 + rel_end + 2]);
                    }
                }
                pos += 2 + rel_end + 2;
                continue;
            }
        }
        // 逐字符拷贝（UTF-8 安全：按 char 边界）
        let ch_len = utf8_char_len(bytes[pos]);
        out.push_str(&text[pos..pos + ch_len]);
        pos += ch_len;
    }
    out
}

/// UTF-8 首字节长度。
fn utf8_char_len(byte: u8) -> usize {
    match byte {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

// ---- Cookie 管理（10.3） ----

/// 单条 Cookie（Set-Cookie 解析结果）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// 作用域（Set-Cookie 的 Domain，缺省为请求 host）
    pub domain: String,
    pub path: String,
    /// 过期时间（UNIX 秒；None = 会话 Cookie）
    pub expires: Option<u64>,
    pub secure: bool,
    pub http_only: bool,
}

/// Cookie 罐（按域/路径匹配回送；可持久化）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieJar {
    #[serde(default)]
    pub cookies: Vec<Cookie>,
}

impl CookieJar {
    /// 存储响应 Set-Cookie（同名同域同路径覆盖）。
    pub fn store(&mut self, request_url: &str, header_value: &str) {
        let host = url::Url::parse(request_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_string()))
            .unwrap_or_default();
        let Some(cookie) = parse_set_cookie(header_value, &host) else {
            return;
        };
        if let Some(existing) = self.cookies.iter_mut().find(|c| {
            c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path
        }) {
            *existing = cookie;
        } else {
            self.cookies.push(cookie);
        }
    }

    /// 为请求 URL 组装 Cookie 头值（域后缀 + 路径前缀匹配，过期剔除）。
    pub fn cookie_header(&mut self, request_url: &str, now_unix: u64) -> Option<String> {
        let parsed = url::Url::parse(request_url).ok()?;
        let host = parsed.host_str()?.to_lowercase();
        let path = parsed.path();
        let secure = parsed.scheme() == "https";

        // 先剔除过期 Cookie
        self.cookies
            .retain(|c| c.expires.map(|exp| exp > now_unix).unwrap_or(true));

        let matched: Vec<String> = self
            .cookies
            .iter()
            .filter(|c| {
                if c.secure && !secure {
                    return false;
                }
                if !domain_matches(&host, &c.domain) {
                    return false;
                }
                path.starts_with(&c.path)
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        if matched.is_empty() {
            None
        } else {
            Some(matched.join("; "))
        }
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }
}

/// 解析 Set-Cookie 头值（首段为 name=value，其余为属性）。
pub fn parse_set_cookie(header_value: &str, request_host: &str) -> Option<Cookie> {
    let mut parts = header_value.split(';');
    let name_value = parts.next()?.trim();
    let (name, value) = name_value.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut cookie = Cookie {
        name: name.to_string(),
        value: value.trim().to_string(),
        domain: request_host.to_lowercase(),
        path: "/".to_string(),
        expires: None,
        secure: false,
        http_only: false,
    };
    for attr in parts {
        let attr = attr.trim();
        let (key, val) = match attr.split_once('=') {
            Some((k, v)) => (k.trim().to_lowercase(), v.trim()),
            None => (attr.to_lowercase(), ""),
        };
        match key.as_str() {
            "domain" => {
                // 去掉前导点（RFC 6265：Domain 属性隐含包含子域）
                cookie.domain = val.trim_start_matches('.').to_lowercase();
            }
            "path" => cookie.path = val.to_string(),
            "max-age" => {
                if let Ok(secs) = val.parse::<i64>() {
                    cookie.expires = Some((now_unix_secs() as i64 + secs).max(0) as u64);
                }
            }
            "expires" => cookie.expires = parse_http_date(val),
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            _ => {}
        }
    }
    Some(cookie)
}

/// 域匹配：完全相等或 host 以 .domain 结尾（子域）。
fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    if cookie_domain.is_empty() {
        return false;
    }
    host == cookie_domain || host.ends_with(&format!(".{cookie_domain}"))
}

/// 解析 HTTP 日期（RFC 7231 IMF-fixdate：Sun, 06 Nov 1994 08:49:37 GMT）。
/// 只支持这一种主流形态 + RFC 850/asctime 的宽松回退；失败返回 None（当会话 Cookie）。
pub fn parse_http_date(text: &str) -> Option<u64> {
    let text = text.trim();
    // IMF-fixdate: "Sun, 06 Nov 1994 08:49:37 GMT"
    let body = text.strip_suffix(" GMT").unwrap_or(text);
    let after_comma = body.split_once(", ")?.1;
    let mut it = after_comma.split_whitespace();
    let day: u64 = it.next()?.parse().ok()?;
    let mon = it.next()?;
    let year: i64 = it.next()?.parse().ok()?;
    let time = it.next()?;
    let month = match mon {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let mut hms = time.split(':');
    let h: u64 = hms.next()?.parse().ok()?;
    let m: u64 = hms.next()?.parse().ok()?;
    let s: u64 = hms.next()?.parse().ok()?;
    // civil_to_days（Howard Hinnant 算法，同 domain::file::format_unix_time 反向）
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = doe as i64 + era * 146097 - 719468;
    Some((days * 86400 + (h * 3600 + m * 60 + s) as i64).max(0) as u64)
}

/// 当前 UNIX 秒。
fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---- 历史记录模型（10.5） ----

/// 一条请求历史/收藏记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiRecord {
    /// 进程内唯一 ID
    pub id: u64,
    /// 发起时刻（UNIX 秒）
    pub timestamp_unix: u64,
    pub method: HttpMethod,
    /// 实际请求的完整 URL（含 query）
    pub url: String,
    /// HTTP 状态码（网络层失败为 None）
    pub status: Option<u16>,
    /// 耗时（毫秒）
    pub duration_ms: u64,
    /// 请求体字节数
    pub request_size: u64,
    /// 响应体字节数
    pub response_size: u64,
    /// 请求头（**已脱敏**存储，10.5）
    #[serde(default)]
    pub request_headers: Vec<(String, String)>,
    /// 响应头（已脱敏存储）
    #[serde(default)]
    pub response_headers: Vec<(String, String)>,
    /// 请求体（截断到上限）
    #[serde(default)]
    pub request_body: Option<String>,
    /// 响应体（截断到上限；二进制时为 None）
    #[serde(default)]
    pub response_body: Option<String>,
    /// 响应内容分类
    #[serde(default)]
    pub content_kind: Option<String>,
    /// 失败原因（中文 + 原始信息；成功为 None）
    #[serde(default)]
    pub error: Option<String>,
    /// 完整请求定义（收藏后可原样重发）
    #[serde(default)]
    pub request: Option<ApiRequest>,
}

impl ApiRecord {
    /// 状态展示文本（中文）。
    pub fn status_text(&self) -> String {
        match self.status {
            Some(code) => code.to_string(),
            None => "失败".to_string(),
        }
    }
}

/// 状态码分组（UI 着色）。
pub fn status_group(code: u16) -> &'static str {
    match code {
        100..=199 => "信息",
        200..=299 => "成功",
        300..=399 => "重定向",
        400..=499 => "客户端错误",
        500..=599 => "服务端错误",
        _ => "未知",
    }
}

// ---- HAR 导出（10.9 导出与隐私） ----

/// 导出 HAR 1.2（成功记录；请求/响应头已是脱敏值——隐私要求）。
/// 返回可直接写盘的 JSON 字符串（已美化）。
pub fn export_har(records: &[&ApiRecord]) -> String {
    let entries: Vec<serde_json::Value> = records
        .iter()
        .filter(|r| r.status.is_some())
        .map(|r| {
            let req_headers: Vec<serde_json::Value> = r
                .request_headers
                .iter()
                .map(|(n, v)| serde_json::json!({"name": n, "value": v}))
                .collect();
            let res_headers: Vec<serde_json::Value> = r
                .response_headers
                .iter()
                .map(|(n, v)| serde_json::json!({"name": n, "value": v}))
                .collect();
            let mime = r
                .response_headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "application/octet-stream".to_string());
            serde_json::json!({
                "startedDateTime": format_unix_secs_iso(r.timestamp_unix),
                "time": r.duration_ms,
                "request": {
                    "method": r.method.as_str(),
                    "url": r.url,
                    "httpVersion": "HTTP/1.1",
                    "headers": req_headers,
                    "queryString": [],
                    "headersSize": -1,
                    "bodySize": r.request_size as i64,
                },
                "response": {
                    "status": r.status.unwrap_or(0),
                    "statusText": "",
                    "httpVersion": "HTTP/1.1",
                    "headers": res_headers,
                    "content": {
                        "size": r.response_size as i64,
                        "mimeType": mime,
                        "text": r.response_body.clone().unwrap_or_default(),
                    },
                    "redirectURL": "",
                    "headersSize": -1,
                    "bodySize": r.response_size as i64,
                },
                "cache": {},
                "timings": { "send": 0, "wait": r.duration_ms as i64, "receive": 0 },
            })
        })
        .collect();
    let har = serde_json::json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "ADB Desk API 调试", "version": env!("CARGO_PKG_VERSION") },
            "entries": entries,
        }
    });
    // serde_json 的 pretty 足够（HAR 是导出产物，键顺序不敏感）
    serde_json::to_string_pretty(&har).unwrap_or_else(|_| "{}".to_string())
}

/// UNIX 秒 → ISO8601（HAR 要求，UTC；复用 civil 算法）。
pub fn format_unix_secs_iso(secs: u64) -> String {
    let full = crate::domain::file::format_unix_time(secs); // "YYYY-MM-DD HH:MM"（UTC）
    let (date, time) = full.split_once(' ').unwrap_or((full.as_str(), "00:00"));
    let sec_of_min = secs % 60;
    format!("{date}T{time}:{sec_of_min:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http方法全七种() {
        assert_eq!(HttpMethod::all().len(), 7);
        assert_eq!(HttpMethod::Get.as_str(), "GET");
        assert_eq!(HttpMethod::Patch.to_string(), "PATCH");
        // serde 序列化为大写（持久化可读）
        let json = serde_json::to_string(&HttpMethod::Delete).unwrap();
        assert_eq!(json, "\"DELETE\"");
    }

    #[test]
    fn url组装_追加参数与编码() {
        let params = vec![
            KvItem::new("q", "hello world"),
            KvItem::new("中文键", "值&=?"),
            KvItem {
                key: "disabled".into(),
                value: "x".into(),
                enabled: false,
            },
        ];
        let url = build_url("https://api.example.com/v1/items", &params).unwrap();
        assert!(url.contains("q=hello%20world"), "{url}");
        assert!(url.contains("%E4%B8%AD%E6%96%87%E9%94%AE="), "{url}");
        assert!(!url.contains("disabled"), "{url}");
    }

    #[test]
    fn url组装_已有query续接() {
        let url = build_url(
            "https://api.example.com/search?page=2",
            &[KvItem::new("q", "x")],
        )
        .unwrap();
        assert_eq!(url, "https://api.example.com/search?page=2&q=x");
    }

    #[test]
    fn url组装_补全scheme与错误() {
        // 无 scheme 自动补 https
        let url = build_url("example.com/api", &[]).unwrap();
        assert!(url.starts_with("https://example.com/"), "{url}");
        // 空 URL 中文报错
        assert!(build_url("", &[]).is_err());
        // 非法 URL 中文报错并保留原文
        let err = build_url("http://[invalid", &[]).unwrap_err();
        assert!(err.contains("URL 不合法"), "{err}");
    }

    #[test]
    fn base64编码() {
        // RFC 4648 标准测试向量
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        // Basic 认证实际形态（含 UTF-8："user:密码"）
        assert_eq!(
            base64_encode("user:密码".as_bytes()),
            "dXNlcjrlr4bnoIE="
        );
    }

    #[test]
    fn 认证头组装() {
        assert!(auth_headers(&AuthKind::None).is_empty());

        let basic = AuthKind::Basic {
            user: "user".into(),
            password: "pass".into(),
        };
        let headers = auth_headers(&basic);
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0].0, "Authorization");
        assert_eq!(headers[0].1, "Basic dXNlcjpwYXNz");

        let bearer = AuthKind::Bearer {
            token: "abc123".into(),
        };
        assert_eq!(auth_headers(&bearer)[0].1, "Bearer abc123");

        // ApiKey 放 Header
        let key_header = AuthKind::ApiKey {
            name: "X-Key".into(),
            value: "v1".into(),
            in_header: true,
        };
        assert_eq!(auth_headers(&key_header), vec![("X-Key".into(), "v1".into())]);
        assert!(auth_query_param(&key_header).is_none());

        // ApiKey 放 Query
        let key_query = AuthKind::ApiKey {
            name: "api_key".into(),
            value: "v2".into(),
            in_header: false,
        };
        assert!(auth_headers(&key_query).is_empty());
        assert_eq!(
            auth_query_param(&key_query),
            Some(("api_key".into(), "v2".into()))
        );

        // 空名 ApiKey 不产生任何内容
        let empty = AuthKind::ApiKey {
            name: "".into(),
            value: "v".into(),
            in_header: true,
        };
        assert!(auth_headers(&empty).is_empty());
    }

    #[test]
    fn body编码_四种形态() {
        // None
        let (ct, bytes) = encode_body(&BodyKind::None, "B");
        assert!(ct.is_none() && bytes.is_empty());

        // JSON
        let (ct, bytes) = encode_body(&BodyKind::Json(r#"{"a":1}"#.into()), "B");
        assert_eq!(ct.as_deref(), Some("application/json"));
        assert_eq!(bytes, br#"{"a":1}"#);

        // Raw
        let (ct, bytes) = encode_body(&BodyKind::Raw("纯文本".into()), "B");
        assert_eq!(ct.as_deref(), Some("text/plain"));
        assert_eq!(String::from_utf8(bytes).unwrap(), "纯文本");

        // urlencoded（空格 → +，禁用项跳过）
        let items = vec![
            KvItem::new("a", "hello world"),
            KvItem::new("b", "x&y"),
            KvItem {
                key: "off".into(),
                value: "z".into(),
                enabled: false,
            },
        ];
        let (ct, bytes) = encode_body(&BodyKind::FormUrlencoded(items), "B");
        assert_eq!(ct.as_deref(), Some("application/x-www-form-urlencoded"));
        let encoded = String::from_utf8(bytes).unwrap();
        assert_eq!(encoded, "a=hello+world&b=x%26y");
    }

    #[test]
    fn multipart编码() {
        let fields = vec![
            MultipartField {
                name: "field1".into(),
                value: "值1".into(),
                filename: None,
                content_type: None,
                enabled: true,
            },
            MultipartField {
                name: "file".into(),
                value: "content".into(),
                filename: Some("a.txt".into()),
                content_type: Some("text/plain".into()),
                enabled: true,
            },
            MultipartField {
                name: "off".into(),
                value: "x".into(),
                filename: None,
                content_type: None,
                enabled: false,
            },
        ];
        let (ct, bytes) = encode_body(&BodyKind::Multipart(fields), "BOUND");
        assert_eq!(
            ct.as_deref(),
            Some("multipart/form-data; boundary=BOUND")
        );
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("--BOUND\r\n"), "{text}");
        assert!(text.contains("name=\"field1\"\r\n\r\n值1\r\n"), "{text}");
        assert!(
            text.contains("name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n"),
            "{text}"
        );
        assert!(text.ends_with("--BOUND--\r\n"), "{text}");
        assert!(!text.contains("off"), "禁用字段不应出现");
        // boundary 生成：唯一且无特殊字符
        let b1 = generate_boundary();
        let b2 = generate_boundary();
        assert_ne!(b1, b2);
        assert!(b1.starts_with("----ADBDeskBoundary"));
    }

    #[test]
    fn json校验() {
        assert!(validate_json(r#"{"a":[1,2,{"b":null}]}"#).is_ok());
        let err = validate_json(r#"{"a":}"#).unwrap_err();
        assert!(err.contains("JSON 语法错误"), "{err}");
        assert!(validate_json("").is_err());
    }

    #[test]
    fn json格式化_保留键顺序与数字原文() {
        // 键顺序必须保留（serde_json 默认 BTreeMap 会重排，故自实现）
        let src = r#"{"zebra":1,"apple":2,"mango":3}"#;
        let out = format_json(src).unwrap();
        assert_eq!(
            out,
            "{\n  \"zebra\": 1,\n  \"apple\": 2,\n  \"mango\": 3\n}"
        );
        assert!(out.find("zebra").unwrap() < out.find("apple").unwrap());

        // 数字原文保留（不丢精度、不改形态）
        let nums = format_json(r#"{"big":12345678901234567890,"f":1.50,"neg":-0.0,"e":1e10}"#).unwrap();
        assert!(nums.contains("12345678901234567890"), "{nums}");
        assert!(nums.contains("1.50"), "{nums}");
        assert!(nums.contains("-0.0"), "{nums}");
        assert!(nums.contains("1e10"), "{nums}");
    }

    #[test]
    fn json格式化_嵌套数组与转义() {
        let src = r#"{"a":[{"b":"含\"引号\"与\\反斜杠"},{"c":[1,[2,3]]}],"d":{},"e":[]}"#;
        let out = format_json(src).unwrap();
        // 字符串原文（含转义）逐字保留
        assert!(out.contains(r#""含\"引号\"与\\反斜杠""#), "{out}");
        assert!(out.contains("\"d\": {}"), "{out}");
        assert!(out.contains("\"e\": []"), "{out}");
        // 缩进层级正确（4 空格 = 第 2 层）
        assert!(out.contains("\n    {\n      \"b\""), "{out}");
    }

    #[test]
    fn json格式化_中文与非法输入() {
        let out = format_json(r#"{"消息":"你好，世界","n":42}"#).unwrap();
        assert!(out.contains("\"消息\": \"你好，世界\""), "{out}");
        // 空对象/数组
        assert_eq!(format_json("{}").unwrap(), "{}");
        assert_eq!(format_json("[]").unwrap(), "[]");
        // 顶层标量
        assert_eq!(format_json("42").unwrap(), "42");
        assert_eq!(format_json("true").unwrap(), "true");
        assert_eq!(format_json(r#""str""#).unwrap(), r#""str""#);
        // 非法输入返回 None（UI 回退 Raw）
        assert!(format_json("{").is_none());
        assert!(format_json(r#"{"a":}"#).is_none());
        assert!(format_json("not json").is_none());
        assert!(format_json("").is_none());
        assert!(format_json("{} trailing").is_none());
        assert!(format_json(r#"{"a":1,}"#).is_none()); // 尾逗号非法
    }

    #[test]
    fn 内容分类() {
        assert_eq!(classify_content(Some("application/json"), b"{}"), ContentKind::Json);
        assert_eq!(
            classify_content(Some("application/json; charset=utf-8"), b"{}"),
            ContentKind::Json
        );
        assert_eq!(classify_content(Some("text/html"), b"<p>x</p>"), ContentKind::Html);
        assert_eq!(classify_content(Some("text/plain"), b"hi"), ContentKind::Text);
        assert_eq!(classify_content(Some("image/png"), b"\x89PNG"), ContentKind::Binary);
        assert_eq!(classify_content(Some("application/octet-stream"), b"\x00\x01"), ContentKind::Binary);
        assert_eq!(classify_content(Some("application/json"), b""), ContentKind::Empty);
        assert_eq!(classify_content(None, b""), ContentKind::Empty);
        // 无 Content-Type 时嗅探
        assert_eq!(classify_content(None, br#"{"a":1}"#), ContentKind::Json);
        assert_eq!(classify_content(None, b"<!DOCTYPE html><html>"), ContentKind::Html);
        assert_eq!(classify_content(None, b"plain text"), ContentKind::Text);
        assert_eq!(classify_content(None, b"\x00\x01\x02"), ContentKind::Binary);
    }

    #[test]
    fn 敏感头脱敏() {
        assert!(is_sensitive_header("Authorization"));
        assert!(is_sensitive_header("authorization"));
        assert!(is_sensitive_header(" Set-Cookie "));
        assert!(is_sensitive_header("X-Api-Key"));
        assert!(!is_sensitive_header("Content-Type"));
        assert!(!is_sensitive_header("Accept"));

        // 长值保留首尾 3 字符
        assert_eq!(mask_value("Bearer abcdefghijklmnop"), "Bea***nop");
        // 短值全掩（不泄露任何片段）
        assert_eq!(mask_value("secret"), "***");
        assert_eq!(mask_value("12345678"), "***");
        assert_eq!(mask_value("123456789"), "123***789");

        let headers = vec![
            ("Authorization".to_string(), "Bearer token-value-123456".to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Cookie".to_string(), "sid=abcdef123456".to_string()),
        ];
        let masked = mask_headers(&headers);
        assert_eq!(masked[0].1, "Bea***456");
        assert_eq!(masked[1].1, "application/json"); // 非敏感原样
        assert_eq!(masked[2].1, "sid***456");
    }

    #[test]
    fn 变量替换() {
        let vars = vec![
            EnvVar {
                name: "host".into(),
                value: "api.example.com".into(),
                enabled: true,
            },
            EnvVar {
                name: "token".into(),
                value: "T123".into(),
                enabled: true,
            },
            EnvVar {
                name: "off".into(),
                value: "hidden".into(),
                enabled: false,
            },
        ];
        assert_eq!(
            substitute_vars("https://{{host}}/v1?a={{token}}", &vars),
            "https://api.example.com/v1?a=T123"
        );
        // 未定义变量原样保留（便于发现拼写错误）
        assert_eq!(
            substitute_vars("{{unknown}}/{{host}}", &vars),
            "{{unknown}}/api.example.com"
        );
        // 禁用的变量视为未定义
        assert_eq!(substitute_vars("{{off}}", &vars), "{{off}}");
        // 无占位符快速路径 + UTF-8 安全
        assert_eq!(substitute_vars("无变量中文文本", &vars), "无变量中文文本");
        assert_eq!(substitute_vars("中文{{host}}中文", &vars), "中文api.example.com中文");
        // 未闭合的花括号原样保留
        assert_eq!(substitute_vars("{{host", &vars), "{{host");
        assert_eq!(substitute_vars("", &vars), "");
    }

    #[test]
    fn set_cookie解析() {
        let c = parse_set_cookie(
            "sid=abc123; Path=/api; Domain=.example.com; Secure; HttpOnly",
            "api.example.com",
        )
        .unwrap();
        assert_eq!(c.name, "sid");
        assert_eq!(c.value, "abc123");
        assert_eq!(c.domain, "example.com"); // 前导点已去除
        assert_eq!(c.path, "/api");
        assert!(c.secure && c.http_only);
        assert!(c.expires.is_none()); // 会话 Cookie

        // 缺省属性
        let simple = parse_set_cookie("a=1", "example.com").unwrap();
        assert_eq!(simple.domain, "example.com");
        assert_eq!(simple.path, "/");
        assert!(!simple.secure && !simple.http_only);

        // Max-Age 相对过期
        let with_age = parse_set_cookie("b=2; Max-Age=60", "example.com").unwrap();
        assert!(with_age.expires.unwrap() >= now_unix_secs());
        // 已过期的 Max-Age=0 → 立即过期
        let expired = parse_set_cookie("c=3; Max-Age=0", "example.com").unwrap();
        assert!(expired.expires.unwrap() <= now_unix_secs());

        // 非法输入
        assert!(parse_set_cookie("novalue", "h").is_none());
        assert!(parse_set_cookie("=v", "h").is_none());
        assert!(parse_set_cookie("", "h").is_none());
    }

    #[test]
    fn http日期解析() {
        // RFC 7231 示例：Sun, 06 Nov 1994 08:49:37 GMT = 784111777
        assert_eq!(parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777));
        // UNIX 纪元
        assert_eq!(parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        // 非法
        assert!(parse_http_date("not a date").is_none());
        assert!(parse_http_date("Sun, 06 Xyz 1994 08:49:37 GMT").is_none());
    }

    #[test]
    fn cookie罐_存储匹配与过期() {
        let mut jar = CookieJar::default();
        jar.store(
            "https://api.example.com/v1/login",
            "sid=abc; Domain=.example.com; Path=/",
        );
        jar.store("https://api.example.com/v1/login", "local=1; Path=/v1");
        assert_eq!(jar.cookies.len(), 2);

        let now = now_unix_secs();
        // Domain=.example.com 的 sid 回送给任意子域；
        // 无 Domain 的 local 是 host-only cookie，只回送给 api.example.com
        let header = jar.cookie_header("https://www.example.com/v1/data", now).unwrap();
        assert!(header.contains("sid=abc"), "{header}");
        assert!(!header.contains("local=1"), "host-only 不应回送子域：{header}");
        // 原 host + 路径匹配 → 两条都回送
        let header_host = jar.cookie_header("https://api.example.com/v1/data", now).unwrap();
        assert!(header_host.contains("sid=abc"), "{header_host}");
        assert!(header_host.contains("local=1"), "{header_host}");
        // 路径不匹配 → 只回送 sid
        let header2 = jar.cookie_header("https://www.example.com/other", now).unwrap();
        assert_eq!(header2, "sid=abc");
        // 跨域不回送
        assert!(jar.cookie_header("https://other.org/", now).is_none());

        // 同名同域同路径覆盖
        jar.store("https://api.example.com/", "sid=new; Domain=.example.com; Path=/");
        assert_eq!(jar.cookies.len(), 2);
        let header3 = jar.cookie_header("https://api.example.com/", now).unwrap();
        assert!(header3.contains("sid=new"), "{header3}");
        assert!(!header3.contains("sid=abc"));

        // Secure Cookie 不在 http 上回送
        jar.store("https://api.example.com/", "sec=1; Secure; Domain=example.com");
        let http_header = jar.cookie_header("http://api.example.com/", now);
        assert!(!http_header.unwrap_or_default().contains("sec=1"));

        // 过期自动剔除
        jar.store("https://api.example.com/", "old=1; Max-Age=0; Domain=example.com");
        let after = jar.cookie_header("https://api.example.com/", now + 10).unwrap();
        assert!(!after.contains("old=1"), "{after}");

        jar.clear();
        assert!(jar.cookies.is_empty());
    }

    #[test]
    fn 状态码分组与记录判定() {
        assert_eq!(status_group(200), "成功");
        assert_eq!(status_group(301), "重定向");
        assert_eq!(status_group(404), "客户端错误");
        assert_eq!(status_group(503), "服务端错误");
        assert_eq!(status_group(100), "信息");
        assert_eq!(status_group(999), "未知");

        let ok_record = ApiRecord {
            id: 1,
            timestamp_unix: 0,
            method: HttpMethod::Get,
            url: "https://x".into(),
            status: Some(200),
            duration_ms: 10,
            request_size: 0,
            response_size: 0,
            request_headers: vec![],
            response_headers: vec![],
            request_body: None,
            response_body: None,
            content_kind: None,
            error: None,
            request: None,
        };
        assert!(ok_record.status.is_some_and(|s| (200..400).contains(&s)));
        assert_eq!(ok_record.status_text(), "200");
        let failed = ApiRecord {
            status: None,
            ..ok_record.clone()
        };
        assert!(failed.status.is_none());
        assert_eq!(failed.status_text(), "失败");
    }

    #[test]
    fn har导出结构() {
        let record = ApiRecord {
            id: 1,
            timestamp_unix: 784111777,
            method: HttpMethod::Post,
            url: "https://api.example.com/v1".into(),
            status: Some(201),
            duration_ms: 123,
            request_size: 12,
            response_size: 8,
            request_headers: vec![("Authorization".into(), "Bea***456".into())],
            response_headers: vec![("Content-Type".into(), "application/json".into())],
            request_body: Some("{}".into()),
            response_body: Some(r#"{"ok":1}"#.into()),
            content_kind: Some("Json".into()),
            error: None,
            request: None,
        };
        let failed = ApiRecord {
            status: None,
            ..record.clone()
        };
        let har = export_har(&[&record, &failed]);
        // 失败记录（无状态码）不进 HAR
        let value: serde_json::Value = serde_json::from_str(&har).unwrap();
        let log = &value["log"];
        assert_eq!(log["version"], "1.2");
        assert_eq!(log["creator"]["name"], "ADB Desk API 调试");
        let entries = log["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["request"]["method"], "POST");
        assert_eq!(entries[0]["response"]["status"], 201);
        assert_eq!(entries[0]["response"]["content"]["mimeType"], "application/json");
        assert_eq!(entries[0]["time"], 123);
        // ISO 时间戳格式正确
        assert_eq!(
            entries[0]["startedDateTime"],
            "1994-11-06T08:49:37Z"
        );
    }

    #[test]
    fn 请求模型序列化往返() {
        let req = ApiRequest {
            method: HttpMethod::Put,
            url: "https://api.example.com/items/1".into(),
            params: vec![KvItem::new("v", "2")],
            headers: vec![KvItem::new("Accept", "application/json")],
            auth: AuthKind::Bearer {
                token: "t".into(),
            },
            body: BodyKind::Json(r#"{"n":1}"#.into()),
        };
        let json = serde_json::to_string(&req).unwrap();
        let back: ApiRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, req);
        // 旧数据兼容（缺字段用默认值）
        let minimal: ApiRequest =
            serde_json::from_str(r#"{"method":"GET","url":"https://x"}"#).unwrap();
        assert_eq!(minimal.method, HttpMethod::Get);
        assert!(minimal.params.is_empty());
        assert_eq!(minimal.auth, AuthKind::None);
        assert_eq!(minimal.body, BodyKind::None);
    }
}
