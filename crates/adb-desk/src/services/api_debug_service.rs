// ApiDebugService：API 调试服务（第十阶段，Root 长驻实体）。
//
// 职责（10.3 请求执行 / 10.5 辅助能力）：
// - 发送：阻塞式 ureq 调用跑在 gpui 后台执行器（D-031：不引入 tokio，
//   与 Logcat 导出的后台阻塞 IO 模式同构；UI 主线程零阻塞）；
// - 超时（timeout_global，可配置 5~120 秒）、重定向（max_redirects，
//   0=禁用）、取消（软取消：代际号丢弃旧结果，UI 立即恢复——D-031
//   已如实记录取舍：阻塞调用无法硬中断，受超时上限约束自然结束）；
// - Cookie 管理（domain 层 CookieJar：Set-Cookie 存储/按域回送/持久化）；
// - 历史（有界 100 条，Body 截断 100KB 存储）/收藏/环境变量（持久化到
//   独立 JSON 文件 api_debug.json——历史含 Body 会撑爆 config.toml）；
// - 敏感头默认脱敏存储与展示（10.5/隐私），「显示敏感信息」开关仅内存态；
// - 响应体大小上限 10MB（超限截断+提示，防内存失控，约束 3.4-7）。
//
// 事件驱动：发送完成/状态变化 emit ApiDebugEvent，页面订阅刷新。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{Context, EventEmitter, SharedString};

use crate::domain::api_debug::{
    auth_headers, auth_query_param, build_url, classify_content, encode_body, export_har,
    format_json, generate_boundary, mask_headers, substitute_vars, validate_json, ApiEnv,
    ApiRecord, ApiRequest, AuthKind, BodyKind, ContentKind, CookieJar, HttpMethod, KvItem,
};

/// 历史记录上限（10.5：有界，超出丢弃最旧）。
const HISTORY_LIMIT: usize = 100;

/// 历史存储的单条 Body 截断上限（100KB；完整响应只在内存展示）。
const STORED_BODY_LIMIT: usize = 100 * 1024;

/// 响应体读取上限（10MB；超限截断并提示）。
const RESPONSE_BODY_LIMIT: usize = 10 * 1024 * 1024;

/// 记录 ID 计数器。
static NEXT_RECORD_ID: AtomicU64 = AtomicU64::new(1);

/// 发送设置（UI 可配置，持久化）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiDebugSettings {
    /// 全局超时（秒）
    pub timeout_secs: u64,
    /// 最大重定向次数（0 = 禁用重定向跟随）
    pub max_redirects: u32,
}

impl Default for ApiDebugSettings {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            max_redirects: 5,
        }
    }
}

/// 内存中的最近响应（完整展示用；历史里是截断脱敏版）。
#[derive(Debug, Clone)]
pub struct LiveResponse {
    pub status: u16,
    /// 响应头（原始值；展示层按「显示敏感信息」开关决定是否脱敏）
    pub headers: Vec<(String, String)>,
    /// 响应体文本（二进制时为 None）
    pub body_text: Option<String>,
    pub content_kind: ContentKind,
    /// 格式化后的 JSON（content_kind=Json 且格式化成功时）
    pub formatted_json: Option<String>,
    /// Body 是否因超限截断
    pub truncated: bool,
    /// 实际响应字节数（截断前）
    pub body_size: u64,
    pub duration_ms: u64,
}

/// 服务事件（页面订阅刷新）。
#[derive(Debug, Clone)]
pub enum ApiDebugEvent {
    /// 请求完成（成功或失败），页面读取 latest 渲染响应区
    ResponseReady,
    /// 状态变化（发送开始/取消/设置变更/历史收藏环境变化），页面刷新
    Changed,
}

impl EventEmitter<ApiDebugEvent> for ApiDebugService {}

/// 持久化文件结构（api_debug.json）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct PersistedState {
    #[serde(default)]
    history: Vec<ApiRecord>,
    #[serde(default)]
    favorites: Vec<ApiRecord>,
    #[serde(default)]
    envs: Vec<ApiEnv>,
    /// 当前激活环境（envs 下标；None = 无环境/不替换变量）
    #[serde(default)]
    active_env: Option<usize>,
    #[serde(default)]
    settings: ApiDebugSettings,
    #[serde(default)]
    cookie_jar: CookieJar,
}

/// API 调试服务实体（Root 长驻；编辑态请求也在服务里，跨页面保留）。
pub struct ApiDebugService {
    /// 持久化文件路径（config_dir/api_debug.json）
    persist_path: Option<PathBuf>,
    state: PersistedState,
    /// 当前编辑中的请求（页面 InputState 变更后同步；跨页面保留）
    draft: ApiRequest,
    /// 发送代际号（取消/新发送时递增，旧后台任务回来即丢弃）
    generation: u64,
    /// 是否发送中
    sending: bool,
    /// 最近响应（完整展示）
    latest: Option<LiveResponse>,
    /// 最近一次失败消息（中文）
    error_message: Option<SharedString>,
    /// 显示敏感信息开关（仅内存态，不持久化——隐私默认脱敏）
    reveal_sensitive: bool,
}

impl ApiDebugService {
    pub fn new() -> Self {
        // rustls ring 加密后端全局安装一次（D-031：no-provider 模式必须）
        static PROVIDER_INIT: std::sync::Once = std::sync::Once::new();
        PROVIDER_INIT.call_once(|| {
            if let Err(err) = rustls::crypto::CryptoProvider::install_default(
                #[allow(deprecated)]
                rustls::crypto::ring::default_provider(),
            ) {
                // 已安装过（如测试环境重复构造）属正常，debug 日志即可
                tracing::debug!("rustls ring 后端已安装：{err:?}");
            }
        });

        let persist_path = Self::default_persist_path();
        let state = persist_path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| match serde_json::from_str::<PersistedState>(&text) {
                Ok(state) => Some(state),
                Err(err) => {
                    tracing::warn!("API 调试数据解析失败，已重置：{err}");
                    None
                }
            })
            .unwrap_or_default();
        tracing::info!(
            "API 调试服务创建：历史 {} 条，收藏 {} 条，环境 {} 个（持久化 {:?}）",
            state.history.len(),
            state.favorites.len(),
            state.envs.len(),
            persist_path.as_ref().map(|p| p.display().to_string())
        );
        Self {
            persist_path,
            state,
            draft: ApiRequest::default(),
            generation: 0,
            sending: false,
            latest: None,
            error_message: None,
            reveal_sensitive: false,
        }
    }

    /// 持久化文件路径（与 config.toml 同目录）。
    fn default_persist_path() -> Option<PathBuf> {
        crate::config::AppConfig::config_path().map(|p| {
            p.parent()
                .map(|dir| dir.join("api_debug.json"))
                .unwrap_or_else(|| PathBuf::from("api_debug.json"))
        })
    }

    fn save(&self) {
        let Some(path) = &self.persist_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::error!("创建 API 调试数据目录失败：{err}");
                return;
            }
        }
        match serde_json::to_string(&self.state) {
            Ok(text) => {
                if let Err(err) = std::fs::write(path, text) {
                    tracing::error!("写入 API 调试数据失败：{err}");
                }
            }
            Err(err) => tracing::error!("序列化 API 调试数据失败：{err}"),
        }
    }

    // ---- 只读访问（页面渲染用） ----

    pub fn draft(&self) -> &ApiRequest {
        &self.draft
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn latest(&self) -> Option<&LiveResponse> {
        self.latest.as_ref()
    }

    pub fn error_message(&self) -> Option<&SharedString> {
        self.error_message.as_ref()
    }

    pub fn history(&self) -> &[ApiRecord] {
        &self.state.history
    }

    pub fn favorites(&self) -> &[ApiRecord] {
        &self.state.favorites
    }

    pub fn envs(&self) -> &[ApiEnv] {
        &self.state.envs
    }

    pub fn active_env(&self) -> Option<usize> {
        self.state.active_env
    }

    /// 当前激活环境的启用变量（发送时替换 {{name}}）。
    pub fn active_vars(&self) -> Vec<crate::domain::api_debug::EnvVar> {
        self.state
            .active_env
            .and_then(|ix| self.state.envs.get(ix))
            .map(|env| env.vars.clone())
            .unwrap_or_default()
    }

    pub fn settings(&self) -> &ApiDebugSettings {
        &self.state.settings
    }

    pub fn reveal_sensitive(&self) -> bool {
        self.reveal_sensitive
    }

    pub fn cookie_jar(&self) -> &CookieJar {
        &self.state.cookie_jar
    }

    /// 展示用响应头（按脱敏开关处理）。
    pub fn display_response_headers(&self) -> Vec<(String, String)> {
        let Some(latest) = &self.latest else {
            return Vec::new();
        };
        if self.reveal_sensitive {
            latest.headers.clone()
        } else {
            mask_headers(&latest.headers)
        }
    }

    // ---- 编辑态同步（页面 InputState 变更回调） ----

    /// 更新编辑中的请求（页面输入变更时调用；不发 Changed 事件避免回环）。
    pub fn update_draft(&mut self, mutate: impl FnOnce(&mut ApiRequest)) {
        mutate(&mut self.draft);
    }

    /// 用完整请求替换编辑态（历史/收藏回填）。
    pub fn load_request(&mut self, request: ApiRequest, cx: &mut Context<Self>) {
        self.draft = request;
        cx.emit(ApiDebugEvent::Changed);
    }

    // ---- 设置 / 环境 / 收藏 / 历史管理 ----

    pub fn set_timeout_secs(&mut self, secs: u64, cx: &mut Context<Self>) {
        self.state.settings.timeout_secs = secs.clamp(1, 300);
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn set_max_redirects(&mut self, n: u32, cx: &mut Context<Self>) {
        self.state.settings.max_redirects = n.min(50);
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn toggle_reveal_sensitive(&mut self, cx: &mut Context<Self>) {
        self.reveal_sensitive = !self.reveal_sensitive;
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn set_active_env(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.state.active_env = index;
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn add_env(&mut self, name: String, cx: &mut Context<Self>) {
        self.state.envs.push(ApiEnv {
            name,
            vars: Vec::new(),
        });
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn remove_env(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.state.envs.len() {
            return;
        }
        self.state.envs.remove(index);
        // 激活下标跟随调整
        self.state.active_env = match self.state.active_env {
            Some(active) if active == index => None,
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn set_env_var(
        &mut self,
        env_index: usize,
        var_index: usize,
        name: String,
        value: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(env) = self.state.envs.get_mut(env_index) {
            if let Some(var) = env.vars.get_mut(var_index) {
                var.name = name;
                var.value = value;
                self.save();
                cx.emit(ApiDebugEvent::Changed);
            }
        }
    }

    pub fn add_env_var(&mut self, env_index: usize, cx: &mut Context<Self>) {
        if let Some(env) = self.state.envs.get_mut(env_index) {
            env.vars.push(crate::domain::api_debug::EnvVar {
                name: String::new(),
                value: String::new(),
                enabled: true,
            });
            self.save();
            cx.emit(ApiDebugEvent::Changed);
        }
    }

    pub fn remove_env_var(&mut self, env_index: usize, var_index: usize, cx: &mut Context<Self>) {
        if let Some(env) = self.state.envs.get_mut(env_index) {
            if var_index < env.vars.len() {
                env.vars.remove(var_index);
                self.save();
                cx.emit(ApiDebugEvent::Changed);
            }
        }
    }

    /// 收藏最近一次请求（存完整请求定义 + 元信息，可回填重发）。
    pub fn favorite_latest(&mut self, cx: &mut Context<Self>) {
        let Some(record) = self.state.history.first().cloned() else {
            return;
        };
        // 同 URL+方法的收藏去重（更新为最新一条）
        self.state
            .favorites
            .retain(|f| !(f.method == record.method && f.url == record.url));
        self.state.favorites.insert(0, record);
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    /// 收藏指定历史记录。
    pub fn favorite_record(&mut self, record_id: u64, cx: &mut Context<Self>) {
        let Some(record) = self
            .state
            .history
            .iter()
            .find(|r| r.id == record_id)
            .cloned()
        else {
            return;
        };
        self.state
            .favorites
            .retain(|f| !(f.method == record.method && f.url == record.url));
        self.state.favorites.insert(0, record);
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    pub fn remove_favorite(&mut self, record_id: u64, cx: &mut Context<Self>) {
        self.state.favorites.retain(|f| f.id != record_id);
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    /// 清空历史（10.5：支持清理历史数据）。
    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.state.history.clear();
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    /// 清空 Cookie 罐。
    pub fn clear_cookies(&mut self, cx: &mut Context<Self>) {
        self.state.cookie_jar.clear();
        self.save();
        cx.emit(ApiDebugEvent::Changed);
    }

    /// 导出选中记录为 HAR（10.9）。
    pub fn export_har_of(&self, record_ids: &[u64]) -> Option<String> {
        let selected: Vec<&ApiRecord> = self
            .state
            .history
            .iter()
            .filter(|r| record_ids.contains(&r.id))
            .collect();
        if selected.is_empty() {
            return None;
        }
        Some(export_har(&selected))
    }

    // ---- 发送 / 取消 ----

    /// 取消当前发送（软取消，D-031：代际号丢弃旧结果；飞行中的阻塞
    /// 调用受 timeout_global 约束自然结束，结果被丢弃不入库）。
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.sending {
            return;
        }
        self.generation += 1;
        self.sending = false;
        self.error_message = Some("请求已取消（后台连接将在超时内自然结束，结果已丢弃）".into());
        tracing::info!("API 请求已取消（代际 {}）", self.generation);
        cx.emit(ApiDebugEvent::Changed);
    }

    /// 发送编辑中的请求。变量替换 → URL/Body 组装校验（同步快速失败）→
    /// 后台阻塞执行（ureq，D-031）→ 完成后入库并发事件。
    pub fn send(&mut self, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        // 变量替换（10.5：{{name}} → 当前环境值）
        let vars = self.active_vars();
        let mut request = self.draft.clone();
        request.url = substitute_vars(&request.url, &vars);
        for item in request.params.iter_mut() {
            item.key = substitute_vars(&item.key, &vars);
            item.value = substitute_vars(&item.value, &vars);
        }
        for item in request.headers.iter_mut() {
            item.key = substitute_vars(&item.key, &vars);
            item.value = substitute_vars(&item.value, &vars);
        }
        match &mut request.auth {
            AuthKind::Basic { user, password } => {
                *user = substitute_vars(user, &vars);
                *password = substitute_vars(password, &vars);
            }
            AuthKind::Bearer { token } => *token = substitute_vars(token, &vars),
            AuthKind::ApiKey { name, value, .. } => {
                *name = substitute_vars(name, &vars);
                *value = substitute_vars(value, &vars);
            }
            AuthKind::None => {}
        }
        match &mut request.body {
            BodyKind::Json(text) | BodyKind::Raw(text) => *text = substitute_vars(text, &vars),
            BodyKind::FormUrlencoded(items) => {
                for item in items.iter_mut() {
                    item.key = substitute_vars(&item.key, &vars);
                    item.value = substitute_vars(&item.value, &vars);
                }
            }
            BodyKind::Multipart(fields) => {
                for field in fields.iter_mut() {
                    field.value = substitute_vars(&field.value, &vars);
                }
            }
            BodyKind::None => {}
        }

        // JSON Body 发送前语法校验（明显错误不发出去）
        if let BodyKind::Json(text) = &request.body {
            if !text.trim().is_empty() {
                if let Err(err) = validate_json(text) {
                    self.error_message = Some(err.into());
                    cx.emit(ApiDebugEvent::Changed);
                    return;
                }
            }
        }

        // Query 认证参数并入 params（ApiKey in_query 形态）
        if let Some((name, value)) = auth_query_param(&request.auth) {
            request.params.push(KvItem::new(name, value));
        }

        // URL 组装（含百分号编码）——同步快速失败
        let url = match build_url(&request.url, &request.params) {
            Ok(url) => url,
            Err(err) => {
                self.error_message = Some(err.into());
                cx.emit(ApiDebugEvent::Changed);
                return;
            }
        };

        // 组装最终请求头：用户 Headers + 认证头 + Body Content-Type（用户显式优先）
        let boundary = generate_boundary();
        let (body_content_type, body_bytes) = encode_body(&request.body, &boundary);
        let mut headers: Vec<(String, String)> = Vec::new();
        // Cookie 回送（10.3 Cookie 管理）
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(cookie_header) = self.state.cookie_jar.cookie_header(&url, now_unix) {
            headers.push(("Cookie".to_string(), cookie_header));
        }
        for item in KvItem::active(&request.headers) {
            headers.push((item.key.trim().to_string(), item.value.clone()));
        }
        for (name, value) in auth_headers(&request.auth) {
            // 认证头不被用户同名头覆盖：先移除用户同名项
            headers.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
            headers.push((name, value));
        }
        if let Some(ct) = body_content_type {
            let has_ct = headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case("content-type"));
            if !has_ct {
                headers.push(("Content-Type".to_string(), ct));
            }
        }
        // HEAD/OPTIONS/GET 带 Body 也照发（用户显式配置，调试工具不拦截）

        let method = request.method;
        let timeout = Duration::from_secs(self.state.settings.timeout_secs.clamp(1, 300));
        let max_redirects = self.state.settings.max_redirects;
        let request_size = body_bytes.len() as u64;

        self.generation += 1;
        let gen = self.generation;
        self.sending = true;
        self.error_message = None;
        self.latest = None;
        tracing::info!("API 请求发送：{method} {url}（代际 {gen}）");
        cx.emit(ApiDebugEvent::Changed);

        let headers_for_task = headers.clone();
        let url_for_task = url.clone();
        let url_for_record = url.clone();
        let headers_for_record = headers.clone();
        let request_for_record = request.clone();

        cx.spawn(async move |this, cx| {
            // 阻塞调用放后台执行器（D-031：与既有后台阻塞 IO 模式同构）
            let result = cx
                .background_executor()
                .spawn(async move {
                    execute_request(method, &url_for_task, &headers_for_task, body_bytes, timeout, max_redirects)
                })
                .await;
            let _ = this.update(cx, |svc, cx| {
                if svc.generation != gen {
                    // 已取消或被新请求取代：丢弃结果（软取消语义）
                    tracing::info!("API 请求结果已丢弃（代际不符：{gen}）");
                    return;
                }
                svc.sending = false;
                svc.on_response(
                    request_for_record,
                    url_for_record,
                    headers_for_record,
                    request_size,
                    result,
                    cx,
                );
            });
        })
        .detach();
    }

    /// 响应入库 + 事件（后台任务完成后在主线程实体上下文调用）。
    fn on_response(
        &mut self,
        request: ApiRequest,
        url: String,
        request_headers: Vec<(String, String)>,
        request_size: u64,
        result: Result<RawResponse, String>,
        cx: &mut Context<Self>,
    ) {
        let record_id = NEXT_RECORD_ID.fetch_add(1, Ordering::Relaxed);
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let record = match result {
            Ok(raw) => {
                // Cookie 存储（Set-Cookie 可能多条）
                for (name, value) in &raw.headers {
                    if name.eq_ignore_ascii_case("set-cookie") {
                        self.state.cookie_jar.store(&url, value);
                    }
                }
                let content_kind =
                    classify_content(header_value(&raw.headers, "content-type"), &raw.body);
                let truncated = raw.body.len() > RESPONSE_BODY_LIMIT;
                let body_bytes = if truncated {
                    raw.body[..RESPONSE_BODY_LIMIT].to_vec()
                } else {
                    raw.body.clone()
                };
                let body_size = raw.body.len() as u64;

                // 内存完整响应（展示用）
                let (body_text, formatted_json) = match content_kind {
                    ContentKind::Binary => (None, None),
                    ContentKind::Json => {
                        let text = String::from_utf8_lossy(&body_bytes).into_owned();
                        let formatted = format_json(&text);
                        (Some(text), formatted)
                    }
                    _ => {
                        let text = String::from_utf8_lossy(&body_bytes).into_owned();
                        (Some(text), None)
                    }
                };
                self.latest = Some(LiveResponse {
                    status: raw.status,
                    headers: raw.headers.clone(),
                    body_text,
                    content_kind,
                    formatted_json,
                    truncated,
                    body_size,
                    duration_ms: raw.duration_ms,
                });
                self.error_message = None;

                ApiRecord {
                    id: record_id,
                    timestamp_unix: now_unix,
                    method: request.method,
                    url: url.clone(),
                    status: Some(raw.status),
                    duration_ms: raw.duration_ms,
                    request_size,
                    response_size: body_size,
                    // 脱敏存储（10.5：历史/导出默认不含敏感原文）
                    request_headers: mask_headers(&request_headers),
                    response_headers: mask_headers(&raw.headers),
                    request_body: truncate_body(&request_body_preview(&request)),
                    response_body: truncate_body(
                        &String::from_utf8_lossy(&body_bytes).into_owned(),
                    ),
                    content_kind: Some(format!("{content_kind:?}")),
                    error: None,
                    request: Some(request),
                }
            }
            Err(err) => {
                self.latest = None;
                self.error_message = Some(err.clone().into());
                ApiRecord {
                    id: record_id,
                    timestamp_unix: now_unix,
                    method: request.method,
                    url: url.clone(),
                    status: None,
                    duration_ms: 0,
                    request_size,
                    response_size: 0,
                    request_headers: mask_headers(&request_headers),
                    response_headers: Vec::new(),
                    request_body: truncate_body(&request_body_preview(&request)),
                    response_body: None,
                    content_kind: None,
                    error: Some(err),
                    request: Some(request),
                }
            }
        };

        // 历史入列（有界：新在前，超 100 丢最旧）
        let method_text = record.method.to_string();
        self.state.history.insert(0, record);
        while self.state.history.len() > HISTORY_LIMIT {
            self.state.history.pop();
        }
        self.save();
        tracing::info!("API 请求完成：{method_text} {url}（记录 #{record_id}）");
        cx.emit(ApiDebugEvent::ResponseReady);
        cx.emit(ApiDebugEvent::Changed);
    }
}

/// 原始响应（后台任务 → 主线程传递）。
struct RawResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    duration_ms: u64,
}

/// 执行 HTTP 请求（后台执行器上的阻塞调用，D-031）。
/// Err(中文消息 + 原始错误保留) 供 UI 直接展示。
///
/// http_status_as_error(false)：4xx/5xx 是调试工具的正常结果，
/// 按响应展示而非错误（Postman 同语义）。
fn execute_request(
    method: HttpMethod,
    url: &str,
    headers: &[(String, String)],
    body: Vec<u8>,
    timeout: Duration,
    max_redirects: u32,
) -> Result<RawResponse, String> {
    use ureq::http::{HeaderValue, Request};

    let mut builder = Request::builder().method(method.as_str()).uri(url);
    for (name, value) in headers {
        // 非法头名/值跳过（用户输入宽容处理，不让整个请求失败）
        if let (Ok(name), Ok(value)) = (
            name.parse::<ureq::http::header::HeaderName>(),
            HeaderValue::from_str(value),
        ) {
            builder = builder.header(name, value);
        } else {
            tracing::warn!("跳过非法请求头：{name}");
        }
    }
    let http_request = builder
        .body(body)
        .map_err(|err| format!("构造请求失败：{err}"))?;

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(max_redirects)
        .http_status_as_error(false)
        .build()
        .new_agent();

    // 请求级配置（ureq 3 的 http::Request 路径：configure_request 注入配置后 run）
    let configured = agent
        .configure_request(http_request)
        .timeout_global(Some(timeout))
        .max_redirects(max_redirects)
        .http_status_as_error(false)
        .build();

    let started = Instant::now();
    let mut response = agent
        .run(configured)
        .map_err(|err| explain_ureq_error(&err))?;
    let duration_ms = started.elapsed().as_millis() as u64;

    let status = response.status().as_u16();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or("<非 ASCII 头值>").to_string(),
            )
        })
        .collect();
    // 读取 Body（超上限截断在 on_response 处理，防内存失控）
    let body = match response.body_mut().read_to_vec() {
        Ok(bytes) => bytes,
        Err(err) => {
            // Body 读取失败不丢弃状态与头（部分响应仍有诊断价值）
            tracing::warn!("读取响应 Body 失败：{err}");
            Vec::new()
        }
    };
    Ok(RawResponse {
        status,
        headers,
        body,
        duration_ms,
    })
}

/// ureq 错误 → 中文消息（原始英文错误保留，约束 3.3-5）。
fn explain_ureq_error(err: &ureq::Error) -> String {
    use ureq::Error;
    let explain = match err {
        Error::Timeout(_) => "请求超时（可在设置中调整超时时间）".to_string(),
        Error::Io(io) => {
            let kind_text = match io.kind() {
                std::io::ErrorKind::ConnectionRefused => "连接被拒绝：目标端口未监听或被防火墙拦截",
                std::io::ErrorKind::ConnectionReset => "连接被对端重置",
                std::io::ErrorKind::ConnectionAborted => "连接被中止",
                std::io::ErrorKind::NotFound => "无法解析主机或网络不可达",
                _ => "网络 IO 错误",
            };
            format!("{kind_text}：{io}")
        }
        Error::Http(http_err) => format!("HTTP 协议层错误：{http_err}"),
        Error::BadUri(uri) => format!("URL 不合法：{uri}"),
        Error::StatusCode(code) => format!("HTTP 状态码 {code}"),
        other => format!("请求失败：{other}"),
    };
    explain
}

/// 取响应头值（大小写不敏感，首个命中）。
fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// 请求体预览文本（历史存储用）。
fn request_body_preview(request: &ApiRequest) -> String {
    match &request.body {
        BodyKind::None => String::new(),
        BodyKind::Json(text) | BodyKind::Raw(text) => text.clone(),
        BodyKind::FormUrlencoded(items) => {
            crate::domain::api_debug::encode_form_urlencoded(items)
        }
        BodyKind::Multipart(fields) => format!("[multipart/form-data，{} 个字段]", fields.len()),
    }
}

/// Body 截断到存储上限。
fn truncate_body(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    if text.len() <= STORED_BODY_LIMIT {
        Some(text.to_string())
    } else {
        // 按 char 边界截断（UTF-8 安全）
        let mut end = STORED_BODY_LIMIT;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        Some(format!(
            "{}…（已截断，共 {} 字节）",
            &text[..end],
            text.len()
        ))
    }
}
