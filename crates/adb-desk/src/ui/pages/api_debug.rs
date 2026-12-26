// 模块 J：API 调试（第十阶段）。
//
// 形态与 scrcpy 投屏页一致（D-014）：实体页面，Root 在 set_module 事件
// 上下文懒创建（KI-012）。自有设计语言（总指令 2.3：不复制 Postman 等
// 工具的布局/配色/文案），与本项目既有页面同风格：顶部操作行 + 中部
// 请求/响应 Tab 区 + 右侧历史/收藏/环境栏。
//
// 数据流：页面输入（InputState/TextareaState）变更 → collect_draft 同步到
// 服务 draft；发送由服务执行（后台阻塞 ureq，D-031），ResponseReady/Changed
// 事件驱动刷新；历史/收藏回填 → load_request → 事件上下文重建编辑器（KI-012）。
//
// 渲染纪律（KI-011/013/014/017/019/025）：渲染期只读服务实体；对话框在
// 同步事件回调打开；v_flex/h_flex + items_stretch；滚动容器 flex_1+min_h_0；
// 固定宽度文本列 truncate；1280×800 布局保底（左栏 min_w 380、右栏 320）。

use std::path::PathBuf;

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{
    Input, InputEvent, InputState, Textarea, TextareaState,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::api_debug::{
    status_group, ApiRequest, AuthKind, BodyKind, ContentKind, HttpMethod, KvItem, MultipartField,
};
use crate::domain::file::human_size;
use crate::services::api_debug_service::{ApiDebugEvent, ApiDebugService};
use crate::ui::root::Root;

/// Body 形态选项（下拉展示顺序，与 BodyKind 映射）。
const BODY_OPTIONS: [&str; 5] = ["无", "JSON", "Raw Text", "x-www-form-urlencoded", "multipart/form-data"];
/// 认证方式选项。
const AUTH_OPTIONS: [&str; 4] = ["无认证", "Basic Auth", "Bearer Token", "API Key"];

/// KV 行编辑器（Params/Headers/表单字段共用）。
struct KvRow {
    key: Entity<InputState>,
    value: Entity<InputState>,
    enabled: bool,
}

/// multipart 行编辑器（多一个 filename 输入）。
struct MultipartRow {
    name: Entity<InputState>,
    value: Entity<TextareaState>,
    filename: Entity<InputState>,
    enabled: bool,
}

/// 页面实体：API 调试。
pub struct ApiDebugView {
    /// API 调试服务（Root 长驻：历史/收藏/环境/Cookie 持久化在服务里）
    service: Entity<ApiDebugService>,
    /// Root 弱引用（返工 R5：导出 HAR 经自绘 DirPicker 时需 Root 打开浮层；
    /// 仅事件回调/异步任务中 update，KI-011）
    root: WeakEntity<Root>,
    /// 默认导出目录（None = 导出时弹自绘 DirPicker，返工 R5）
    export_dir: Option<String>,

    // ---- 输入编辑器 ----
    url_input: Entity<InputState>,
    body_json: Entity<TextareaState>,
    body_raw: Entity<TextareaState>,
    param_rows: Vec<KvRow>,
    header_rows: Vec<KvRow>,
    form_rows: Vec<KvRow>,
    multipart_rows: Vec<MultipartRow>,
    basic_user: Entity<InputState>,
    basic_pass: Entity<InputState>,
    bearer_token: Entity<InputState>,
    apikey_name: Entity<InputState>,
    apikey_value: Entity<InputState>,
    timeout_input: Entity<InputState>,
    redirects_input: Entity<InputState>,

    // ---- UI 状态 ----
    /// 请求区 Tab（0 Params / 1 Headers / 2 Body / 3 认证 / 4 设置）
    request_tab: usize,
    /// 响应区 Tab（0 美化 Body / 1 原始 Body / 2 Headers）
    response_tab: usize,
    /// 右栏 Tab（0 历史 / 1 收藏 / 2 环境）
    right_tab: usize,
    /// Body 形态选项下标
    body_option: usize,
    /// 认证方式选项下标
    auth_option: usize,
    /// ApiKey 放 Header（true）还是 Query（false）
    apikey_in_header: bool,
    /// 右栏环境编辑目标（envs 下标；None = 未选中）
    env_edit_index: Option<usize>,
    /// 环境变量编辑器（名称/值输入对；选中环境变更或增删变量时在事件上下文重建，
    /// 禁止渲染期创建实体 KI-012）
    env_var_rows: Vec<(Entity<InputState>, Entity<InputState>)>,

    _subs: Vec<Subscription>,
}

impl ApiDebugView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        service: Entity<ApiDebugService>,
        root: WeakEntity<Root>,
        export_dir: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("API 调试页创建");
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://api.example.com/v1/items")
        });
        let body_json = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("{\n  \"key\": \"value\"\n}")
        });
        let body_raw = cx.new(|cx| TextareaState::new(window, cx).placeholder("原始文本…"));
        let basic_user = cx.new(|cx| InputState::new(window, cx).placeholder("用户名"));
        let basic_pass = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("密码")
                .masked(true)
        });
        let bearer_token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Token")
                .masked(true)
        });
        let apikey_name = cx.new(|cx| InputState::new(window, cx).placeholder("X-API-Key"));
        let apikey_value = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("密钥值")
                .masked(true)
        });
        let timeout_input = cx.new(|cx| InputState::new(window, cx).placeholder("30"));
        let redirects_input = cx.new(|cx| InputState::new(window, cx).placeholder("5"));

        let mut view = Self {
            service: service.clone(),
            root,
            export_dir,
            url_input,
            body_json,
            body_raw,
            param_rows: Vec::new(),
            header_rows: Vec::new(),
            form_rows: Vec::new(),
            multipart_rows: Vec::new(),
            basic_user,
            basic_pass,
            bearer_token,
            apikey_name,
            apikey_value,
            timeout_input,
            redirects_input,
            request_tab: 0,
            response_tab: 0,
            right_tab: 0,
            body_option: 0,
            auth_option: 0,
            apikey_in_header: true,
            env_edit_index: None,
            env_var_rows: Vec::new(),
            _subs: Vec::new(),
        };

        // 服务事件 → 刷新；回填（load_request）触发编辑器重建
        view._subs.push(cx.subscribe(&service, |this, _, event: &ApiDebugEvent, cx| {
            match event {
                ApiDebugEvent::ResponseReady => {
                    this.response_tab = 0;
                    cx.notify();
                }
                ApiDebugEvent::Changed => cx.notify(),
            }
        }));

        // URL 输入 → draft 同步（Change 事件本身触发重绘，无需 notify）
        view._subs.push(cx.subscribe_in(
            &view.url_input.clone(),
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_input_changed(cx);
                }
            },
        ));
        // Body 编辑器 → draft 同步
        for state in [view.body_json.clone(), view.body_raw.clone()] {
            view._subs.push(cx.subscribe_in(
                &state,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.on_input_changed(cx);
                    }
                },
            ));
        }
        // 认证输入 → draft 同步
        for state in [
            view.basic_user.clone(),
            view.basic_pass.clone(),
            view.bearer_token.clone(),
            view.apikey_name.clone(),
            view.apikey_value.clone(),
        ] {
            view._subs.push(cx.subscribe_in(
                &state,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.on_input_changed(cx);
                    }
                },
            ));
        }

        // 初始状态：设置输入框回填服务值
        view.apply_settings_to_inputs(window, cx);
        view
    }

    // ---- draft 收集与回填 ----

    /// 从全部输入编辑器收集当前请求（输入变更时调用，写入服务 draft）。
    fn collect_draft(&mut self, cx: &mut Context<Self>) {
        let url = self.url_input.read(cx).value().to_string();
        let params: Vec<KvItem> = self
            .param_rows
            .iter()
            .map(|row| KvItem {
                key: row.key.read(cx).value().to_string(),
                value: row.value.read(cx).value().to_string(),
                enabled: row.enabled,
            })
            .collect();
        let headers: Vec<KvItem> = self
            .header_rows
            .iter()
            .map(|row| KvItem {
                key: row.key.read(cx).value().to_string(),
                value: row.value.read(cx).value().to_string(),
                enabled: row.enabled,
            })
            .collect();
        let auth = match self.auth_option {
            1 => AuthKind::Basic {
                user: self.basic_user.read(cx).value().to_string(),
                password: self.basic_pass.read(cx).value().to_string(),
            },
            2 => AuthKind::Bearer {
                token: self.bearer_token.read(cx).value().to_string(),
            },
            3 => AuthKind::ApiKey {
                name: self.apikey_name.read(cx).value().to_string(),
                value: self.apikey_value.read(cx).value().to_string(),
                in_header: self.apikey_in_header,
            },
            _ => AuthKind::None,
        };
        let body = match self.body_option {
            1 => BodyKind::Json(self.body_json.read(cx).value().to_string()),
            2 => BodyKind::Raw(self.body_raw.read(cx).value().to_string()),
            3 => BodyKind::FormUrlencoded(
                self.form_rows
                    .iter()
                    .map(|row| KvItem {
                        key: row.key.read(cx).value().to_string(),
                        value: row.value.read(cx).value().to_string(),
                        enabled: row.enabled,
                    })
                    .collect(),
            ),
            4 => BodyKind::Multipart(
                self.multipart_rows
                    .iter()
                    .map(|row| {
                        let filename = row.filename.read(cx).value().to_string();
                        MultipartField {
                            name: row.name.read(cx).value().to_string(),
                            value: row.value.read(cx).value().to_string(),
                            filename: if filename.trim().is_empty() {
                                None
                            } else {
                                Some(filename)
                            },
                            content_type: None,
                            enabled: row.enabled,
                        }
                    })
                    .collect(),
            ),
            _ => BodyKind::None,
        };
        // method 由 collect 前的最新 draft 提供（下拉直接写 draft）
        let method = self.service.read(cx).draft().method;
        let request = ApiRequest {
            method,
            url,
            params,
            headers,
            auth,
            body,
        };
        self.service.update(cx, |svc, _| {
            svc.update_draft(move |draft| *draft = request);
        });
    }

    /// 用服务 draft 重建全部输入编辑器（历史/收藏回填后调用一次）。
    fn apply_draft_to_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.service.read(cx).draft().clone();
        self.url_input.update(cx, |state, cx| {
            state.set_value(draft.url.clone(), window, cx);
        });
        // 方法对应的 UI 状态无需映射（method 只在 draft）
        // Body 形态与认证方式
        self.body_option = match &draft.body {
            BodyKind::None => 0,
            BodyKind::Json(_) => 1,
            BodyKind::Raw(_) => 2,
            BodyKind::FormUrlencoded(_) => 3,
            BodyKind::Multipart(_) => 4,
        };
        self.auth_option = match &draft.auth {
            AuthKind::None => 0,
            AuthKind::Basic { .. } => 1,
            AuthKind::Bearer { .. } => 2,
            AuthKind::ApiKey { .. } => 3,
        };
        match &draft.body {
            BodyKind::Json(text) => {
                let text = text.clone();
                self.body_json.update(cx, |state, cx| {
                    state.set_value(text, window, cx);
                });
            }
            BodyKind::Raw(text) => {
                let text = text.clone();
                self.body_raw.update(cx, |state, cx| {
                    state.set_value(text, window, cx);
                });
            }
            _ => {}
        }
        match &draft.auth {
            AuthKind::Basic { user, password } => {
                let (user, password) = (user.clone(), password.clone());
                self.basic_user.update(cx, |s, cx| s.set_value(user, window, cx));
                self.basic_pass.update(cx, |s, cx| s.set_value(password, window, cx));
            }
            AuthKind::Bearer { token } => {
                let token = token.clone();
                self.bearer_token.update(cx, |s, cx| s.set_value(token, window, cx));
            }
            AuthKind::ApiKey {
                name,
                value,
                in_header,
            } => {
                let (name, value) = (name.clone(), value.clone());
                self.apikey_in_header = *in_header;
                self.apikey_name.update(cx, |s, cx| s.set_value(name, window, cx));
                self.apikey_value
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
            AuthKind::None => {}
        }
        // KV 行重建
        let params = draft.params.clone();
        let headers = draft.headers.clone();
        self.param_rows = self.build_kv_rows(&params, window, cx);
        self.header_rows = self.build_kv_rows(&headers, window, cx);
        if let BodyKind::FormUrlencoded(items) = &draft.body {
            let items = items.clone();
            self.form_rows = self.build_kv_rows(&items, window, cx);
        } else {
            self.form_rows = Vec::new();
        }
        if let BodyKind::Multipart(fields) = &draft.body {
            let fields = fields.clone();
            self.multipart_rows = fields
                .into_iter()
                .map(|field| {
                    let name_state = cx.new(|cx| {
                        let mut s = InputState::new(window, cx);
                        s = s.placeholder("字段名");
                        s.set_value(field.name.clone(), window, cx);
                        s
                    });
                    let value_state = cx.new(|cx| {
                        let mut s = TextareaState::new(window, cx);
                        s = s.placeholder("字段值");
                        s.set_value(field.value.clone(), window, cx);
                        s
                    });
                    let filename_state = cx.new(|cx| {
                        let mut s = InputState::new(window, cx);
                        s = s.placeholder("文件名（可选）");
                        s.set_value(
                            field.filename.clone().unwrap_or_default(),
                            window,
                            cx,
                        );
                        s
                    });
                    MultipartRow {
                        name: name_state,
                        value: value_state,
                        filename: filename_state,
                        enabled: field.enabled,
                    }
                })
                .collect();
        } else {
            self.multipart_rows = Vec::new();
        }
    }

    /// 构建 KV 行编辑器（初始空一行，保证可输入）。
    fn build_kv_rows(
        &mut self,
        items: &[KvItem],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<KvRow> {
        let mut rows: Vec<KvRow> = items
            .iter()
            .map(|item| {
                let key = item.key.clone();
                let value = item.value.clone();
                let enabled = item.enabled;
                let key_state = cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    s = s.placeholder("键");
                    s.set_value(key, window, cx);
                    s
                });
                let value_state = cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    s = s.placeholder("值");
                    s.set_value(value, window, cx);
                    s
                });
                KvRow {
                    key: key_state,
                    value: value_state,
                    enabled,
                }
            })
            .collect();
        if rows.is_empty() {
            rows.push(KvRow {
                key: cx.new(|cx| InputState::new(window, cx).placeholder("键")),
                value: cx.new(|cx| InputState::new(window, cx).placeholder("值")),
                enabled: true,
            });
        }
        rows
    }

    /// 设置值回填输入框。
    fn apply_settings_to_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (timeout, redirects) = {
            let s = self.service.read(cx).settings();
            (s.timeout_secs.to_string(), s.max_redirects.to_string())
        };
        self.timeout_input.update(cx, |st, cx| {
            st.set_value(timeout, window, cx);
        });
        self.redirects_input.update(cx, |st, cx| {
            st.set_value(redirects, window, cx);
        });
    }

    // ---- 交互动作 ----

    /// 输入变更统一入口：收集 draft（不 notify——Change 事件本身会触发重绘）。
    fn on_input_changed(&mut self, cx: &mut Context<Self>) {
        self.collect_draft(cx);
    }

    fn set_method(&mut self, method: HttpMethod, cx: &mut Context<Self>) {
        self.service.update(cx, |svc, _| {
            svc.update_draft(|draft| draft.method = method);
        });
        cx.notify();
    }

    fn add_param_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.param_rows.push(KvRow {
            key: cx.new(|cx| InputState::new(window, cx).placeholder("键")),
            value: cx.new(|cx| InputState::new(window, cx).placeholder("值")),
            enabled: true,
        });
        self.collect_draft(cx);
        cx.notify();
    }

    fn add_header_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.header_rows.push(KvRow {
            key: cx.new(|cx| InputState::new(window, cx).placeholder("Header 名")),
            value: cx.new(|cx| InputState::new(window, cx).placeholder("Header 值")),
            enabled: true,
        });
        self.collect_draft(cx);
        cx.notify();
    }

    fn add_form_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form_rows.push(KvRow {
            key: cx.new(|cx| InputState::new(window, cx).placeholder("字段名")),
            value: cx.new(|cx| InputState::new(window, cx).placeholder("字段值")),
            enabled: true,
        });
        self.collect_draft(cx);
        cx.notify();
    }

    fn add_multipart_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.multipart_rows.push(MultipartRow {
            name: cx.new(|cx| InputState::new(window, cx).placeholder("字段名")),
            value: cx.new(|cx| TextareaState::new(window, cx).placeholder("字段值")),
            filename: cx.new(|cx| InputState::new(window, cx).placeholder("文件名（可选）")),
            enabled: true,
        });
        self.collect_draft(cx);
        cx.notify();
    }

    /// 发送（先收集 draft 再触发服务发送）。
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 设置输入框 → 服务设置（超时/重定向）
        let timeout: u64 = self
            .timeout_input
            .read(cx)
            .value()
            .trim()
            .parse()
            .unwrap_or(30);
        let redirects: u32 = self
            .redirects_input
            .read(cx)
            .value()
            .trim()
            .parse()
            .unwrap_or(5);
        self.service.update(cx, |svc, cx| {
            svc.set_timeout_secs(timeout, cx);
            svc.set_max_redirects(redirects, cx);
        });
        self.collect_draft(cx);
        self.service.update(cx, |svc, cx| svc.send(cx));
        let _ = window;
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.service.update(cx, |svc, cx| svc.cancel(cx));
    }

    /// 回填指定历史/收藏记录的请求。
    fn restore_record(&mut self, record_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let request = {
            let svc = self.service.read(cx);
            svc.history()
                .iter()
                .chain(svc.favorites().iter())
                .find(|r| r.id == record_id)
                .and_then(|r| r.request.clone())
        };
        let Some(request) = request else { return };
        self.service.update(cx, |svc, cx| {
            svc.load_request(request, cx);
        });
        // 事件上下文中直接重建编辑器（KI-012：不在渲染期做）
        self.apply_draft_to_inputs(window, cx);
        self.apply_settings_to_inputs(window, cx);
        cx.notify();
    }

    /// 依据服务当前 draft 重建全部输入编辑器（返工 R6：Root::fill_api_debug
    /// 已把外部请求写入 draft，view 懒创建/切页后调用本方法回填 UI）。
    /// 必须在事件上下文中调用（重建编辑器涉及实体更新，KI-012）。
    pub fn apply_draft_after_external_load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.service.read(cx).draft().clone();
        tracing::info!(
            "API 调试页回填外部请求：{} {}（{} 个头）",
            draft.method,
            draft.url,
            draft.headers.len()
        );
        self.apply_draft_to_inputs(window, cx);
        self.apply_settings_to_inputs(window, cx);
        cx.notify();
    }

    /// 清空历史确认对话框（约束 3.5-2 风格：破坏性操作二次确认）。
    fn confirm_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let service = self.service.clone();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let service = service.clone();
            alert
                .title("清空请求历史？")
                .width(px(420.))
                .description("全部历史记录将被删除，收藏与环境不受影响。此操作不可恢复。")
                .show_cancel(true)
                .ok_text("清空")
                .on_ok(move |_, _, cx| {
                    service.update(cx, |svc, cx| svc.clear_history(cx));
                    true
                })
        });
    }

    /// 导出历史为 HAR 文件（返工 R5 统一导出模式：已设默认导出目录直接
    /// 落地，未设弹自绘 DirPicker 可记住默认——不再用系统保存对话框）。
    fn export_har(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<u64> = {
            let svc = self.service.read(cx);
            svc.history().iter().map(|r| r.id).collect()
        };
        if ids.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "没有可导出的历史记录");
            return;
        }
        let Some(har) = self.service.read(cx).export_har_of(&ids) else {
            return;
        };
        let suggested = format!(
            "api_debug_{}.har",
            crate::domain::capture::compact_stamp(unix_now_secs())
        );
        let root = self.root.clone();
        let export_dir = self.export_dir.clone();
        crate::ui::export_flow::resolve_export_dir(
            self,
            root,
            export_dir,
            "选择 HAR 导出目录".into(),
            cx,
            move |view, dir, cx| {
                view.write_har(dir, suggested, har, cx);
            },
        );
    }

    /// 写盘 HAR（后台执行器；成功/失败弹通知）。
    fn write_har(
        &mut self,
        dir: PathBuf,
        suggested: String,
        har: String,
        cx: &mut Context<Self>,
    ) {
        let path = dir.join(suggested);
        let write_path = path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(parent) = write_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&write_path, har.as_bytes())
                })
                .await;
            let _ = this.update_in(cx, |_view, window, cx| match result {
                Ok(()) => {
                    tracing::info!("HAR 已导出：{}", path.display());
                    crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("HAR 已导出：{}", path.display()),
                    );
                }
                Err(err) => {
                    tracing::error!("导出 HAR 失败：{err}");
                    crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("导出 HAR 失败：{err}"),
                    );
                }
            });
        })
        .detach();
    }

    /// 默认导出目录同步（Root::set_export_dir 联动，返工 R5）。
    pub fn sync_export_dir(&mut self, dir: Option<String>) {
        self.export_dir = dir;
    }
}

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 状态码着色（成功绿/重定向蓝/客户端错误橙/服务端错误红）。
fn status_color(code: u16, cx: &gpui::App) -> gpui::Hsla {
    let theme = cx.theme();
    match code {
        200..=299 => theme.success,
        300..=399 => gpui::hsla(0.58, 0.65, 0.55, 1.0),
        400..=499 => theme.warning,
        _ => theme.danger,
    }
}

/// 响应内容类型的中文标签（概要行展示）。
fn content_kind_label(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Empty => "空响应",
        ContentKind::Json => "JSON",
        ContentKind::Html => "HTML",
        ContentKind::Text => "文本",
        ContentKind::Binary => "二进制",
    }
}

impl ApiDebugView {
    // ---- 请求区 ----

    fn render_request_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let weak = cx.weak_entity();

        let tab_titles = ["Params", "Headers", "Body", "认证", "设置"];
        let request_tab = self.request_tab;
        let weak_tab = weak.clone();
        let tab_bar = TabBar::new("api-request-tabs")
            .selected_index(request_tab)
            .children(tab_titles.iter().enumerate().map(|(ix, label)| {
                let weak = weak_tab.clone();
                Tab::new()
                    .label(*label)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.request_tab = ix;
                            cx.notify();
                        });
                    })
            }));

        let body: gpui::AnyElement = match self.request_tab {
            0 => self.render_kv_section(
                "api-params",
                "Query 参数（追加到 URL，自动百分号编码）",
                KvKind::Params,
                window,
                cx,
            ),
            1 => self.render_kv_section(
                "api-headers",
                "请求头（Content-Type 由 Body 形态自动补，此处显式设置优先）",
                KvKind::Headers,
                window,
                cx,
            ),
            2 => self.render_body_section(window, cx),
            3 => self.render_auth_section(window, cx),
            _ => self.render_settings_section(window, cx),
        };

        v_flex()
            .w_full()
            .h(px(260.))
            .flex_none()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Send).small().text_color(muted_fg))
                    .child(div().w(px(6.)))
                    .child(tab_bar),
            )
            .child(div().flex_1().min_h_0().w_full().child(body))
            .into_any_element()
    }

    /// KV 行区块（Params/Headers 共用）。
    fn render_kv_section(
        &mut self,
        id: &'static str,
        hint: &'static str,
        kind: KvKind,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.weak_entity();
        let weak_add = weak.clone();

        let rows_len = match kind {
            KvKind::Params => self.param_rows.len(),
            KvKind::Headers => self.header_rows.len(),
        };

        let mut rows_elements = Vec::with_capacity(rows_len);
        for ix in 0..rows_len {
            let weak_row = weak.clone();
            let (key_state, value_state, enabled) = match kind {
                KvKind::Params => {
                    let row = &self.param_rows[ix];
                    (row.key.clone(), row.value.clone(), row.enabled)
                }
                KvKind::Headers => {
                    let row = &self.header_rows[ix];
                    (row.key.clone(), row.value.clone(), row.enabled)
                }
            };
            let weak_enable = weak.clone();
            let key_input = crate::ui::theme::xp_input(Input::new(&key_state), cx).small();
            let value_input = crate::ui::theme::xp_input(Input::new(&value_state), cx).small();
            rows_elements.push(
                h_flex()
                    .id(SharedString::from(format!("{id}-row-{ix}")))
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new(SharedString::from(format!("{id}-toggle-{ix}")))
                            .ghost()
                            .small()
                            .icon(if enabled {
                                IconName::Check
                            } else {
                                IconName::Minus
                            })
                            .tooltip(if enabled { "点击禁用该行" } else { "点击启用该行" })
                            .on_click(move |_, _, cx| {
                                let _ = weak_enable.update(cx, |view, cx| {
                                    match kind {
                                        KvKind::Params => {
                                            if let Some(row) = view.param_rows.get_mut(ix) {
                                                row.enabled = !row.enabled;
                                            }
                                        }
                                        KvKind::Headers => {
                                            if let Some(row) = view.header_rows.get_mut(ix) {
                                                row.enabled = !row.enabled;
                                            }
                                        }
                                    }
                                    view.collect_draft(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(div().w(px(180.)).flex_none().child(key_input))
                    .child(div().flex_1().min_w(px(120.)).child(value_input)),
            );
            let _ = weak_row;
        }

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .h(px(24.))
                    .px_2()
                    .items_center()
                    .child(Label::new(hint).text_xs().text_color(muted_fg).truncate()),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(rows_elements)),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new(SharedString::from(format!("{id}-add")))
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("添加一行")
                            .on_click(move |_, window, cx| {
                                let _ = weak_add.update(cx, |view, cx| match kind {
                                    KvKind::Params => view.add_param_row(window, cx),
                                    KvKind::Headers => view.add_header_row(window, cx),
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    /// Body 区（五种形态）。
    fn render_body_section(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.weak_entity();
        let body_option = self.body_option;

        let weak_body_opt = weak.clone();
        let selector = Button::new("api-body-kind")
            .ghost()
            .small()
            .label(BODY_OPTIONS[body_option])
            .dropdown_caret(true)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.min_w(px(200.));
                for (ix, label) in BODY_OPTIONS.iter().enumerate() {
                    let weak = weak_body_opt.clone();
                    let is_current = ix == body_option;
                    menu = menu.item(
                        PopupMenuItem::new(format!("{}{label}", if is_current { "✓ " } else { "" }))
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.body_option = ix;
                                    view.collect_draft(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let editor: gpui::AnyElement = match body_option {
            1 => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_2()
                .child(Textarea::new(&self.body_json).small().h_full())
                .into_any_element(),
            2 => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_2()
                .child(Textarea::new(&self.body_raw).small().h_full())
                .into_any_element(),
            3 => {
                // x-www-form-urlencoded：字段行
                let rows_len = self.form_rows.len();
                let mut rows_elements = Vec::with_capacity(rows_len);
                for ix in 0..rows_len {
                    let weak_enable = weak.clone();
                    let row = &self.form_rows[ix];
                    let (key_state, value_state, enabled) =
                        (row.key.clone(), row.value.clone(), row.enabled);
                    rows_elements.push(
                        h_flex()
                            .id(SharedString::from(format!("api-form-row-{ix}")))
                            .w_full()
                            .h(px(30.))
                            .px_2()
                            .gap_1()
                            .items_center()
                            .child(
                                Button::new(SharedString::from(format!("api-form-toggle-{ix}")))
                                    .ghost()
                                    .small()
                                    .icon(if enabled {
                                        IconName::Check
                                    } else {
                                        IconName::Minus
                                    })
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_enable.update(cx, |view, cx| {
                                            if let Some(row) = view.form_rows.get_mut(ix) {
                                                row.enabled = !row.enabled;
                                            }
                                            view.collect_draft(cx);
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .w(px(170.)).flex_none()
                                    .min_w(px(80.))
                                    .child(crate::ui::theme::xp_input(Input::new(&key_state), cx).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(100.))
                                    .child(crate::ui::theme::xp_input(Input::new(&value_state), cx).small()),
                            ),
                    );
                }
                let weak_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().children(rows_elements)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(30.))
                            .px_2()
                            .items_center()
                            .child(
                                Button::new("api-form-add")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("添加字段")
                                    .on_click(move |_, window, cx| {
                                        let _ =
                                            weak_add.update(cx, |view, cx| view.add_form_row(window, cx));
                                    }),
                            ),
                    )
                    .into_any_element()
            }
            4 => {
                // multipart/form-data：字段行（名/值/文件名）
                let rows_len = self.multipart_rows.len();
                let mut rows_elements = Vec::with_capacity(rows_len);
                for ix in 0..rows_len {
                    let weak_enable = weak.clone();
                    let row = &self.multipart_rows[ix];
                    let (name_state, value_state, filename_state, enabled) = (
                        row.name.clone(),
                        row.value.clone(),
                        row.filename.clone(),
                        row.enabled,
                    );
                    rows_elements.push(
                        v_flex()
                            .id(SharedString::from(format!("api-mp-row-{ix}")))
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "api-mp-toggle-{ix}"
                                        )))
                                        .ghost()
                                        .small()
                                        .icon(if enabled {
                                            IconName::Check
                                        } else {
                                            IconName::Minus
                                        })
                                        .on_click(move |_, _, cx| {
                                            let _ = weak_enable.update(cx, |view, cx| {
                                                if let Some(row) = view.multipart_rows.get_mut(ix) {
                                                    row.enabled = !row.enabled;
                                                }
                                                view.collect_draft(cx);
                                                cx.notify();
                                            });
                                        }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(60.))
                                            .child(crate::ui::theme::xp_input(Input::new(&name_state), cx).small()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(80.))
                                            .child(crate::ui::theme::xp_input(Input::new(&filename_state), cx).small()),
                                    ),
                            )
                            .child(div().h(px(44.)).w_full().child(
                                Textarea::new(&value_state).small().h_full(),
                            )),
                    );
                }
                let weak_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().children(rows_elements)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(30.))
                            .px_2()
                            .items_center()
                            .child(
                                Button::new("api-mp-add")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("添加字段")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_add
                                            .update(cx, |view, cx| view.add_multipart_row(window, cx));
                                    }),
                            ),
                    )
                    .into_any_element()
            }
            _ => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(
                    Label::new("该请求不携带 Body")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .child(Label::new("Body 类型").text_xs().text_color(muted_fg).flex_none())
                    .child(selector),
            )
            .child(editor)
            .into_any_element()
    }

    /// 认证区（四种方式）。
    fn render_auth_section(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.weak_entity();
        let auth_option = self.auth_option;
        let apikey_in_header = self.apikey_in_header;

        let weak_auth = weak.clone();
        let selector = Button::new("api-auth-kind")
            .ghost()
            .small()
            .label(AUTH_OPTIONS[auth_option])
            .dropdown_caret(true)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.min_w(px(150.));
                for (ix, label) in AUTH_OPTIONS.iter().enumerate() {
                    let weak = weak_auth.clone();
                    let is_current = ix == auth_option;
                    menu = menu.item(
                        PopupMenuItem::new(format!("{}{label}", if is_current { "✓ " } else { "" }))
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.auth_option = ix;
                                    view.collect_draft(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let weak_loc = weak.clone();
        let editor: gpui::AnyElement = match auth_option {
            0 => Label::new("不携带认证信息")
                .text_xs()
                .text_color(muted_fg)
                .into_any_element(),
            1 => h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .w(px(200.))
                        .child(crate::ui::theme::xp_input(Input::new(&self.basic_user), cx).small()),
                )
                .child(
                    div()
                        .w(px(200.))
                        .child(crate::ui::theme::xp_input(Input::new(&self.basic_pass), cx).small().mask_toggle()),
                )
                .child(
                    Label::new("→ Authorization: Basic base64(用户:密码)")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element(),
            2 => h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .child(crate::ui::theme::xp_input(Input::new(&self.bearer_token), cx).small().mask_toggle()),
                )
                .child(
                    Label::new("→ Authorization: Bearer <token>")
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_none(),
                )
                .into_any_element(),
            _ => h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .w(px(160.))
                        .child(crate::ui::theme::xp_input(Input::new(&self.apikey_name), cx).small()),
                )
                .child(
                    div()
                        .w(px(240.))
                        .child(crate::ui::theme::xp_input(Input::new(&self.apikey_value), cx).small().mask_toggle()),
                )
                .child(
                    Button::new("api-apikey-loc")
                        .ghost()
                        .small()
                        .label(if apikey_in_header {
                            "放请求头"
                        } else {
                            "放 Query"
                        })
                        .tooltip("切换 API Key 的携带位置")
                        .on_click(move |_, _, cx| {
                            let _ = weak_loc.update(cx, |view, cx| {
                                view.apikey_in_header = !view.apikey_in_header;
                                view.collect_draft(cx);
                                cx.notify();
                            });
                        }),
                )
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .child(Label::new("认证方式").text_xs().text_color(muted_fg).flex_none())
                    .child(selector),
            )
            .child(div().flex_1().min_h_0().w_full().px_2().py_1().child(editor))
            .into_any_element()
    }

    /// 设置区（超时/重定向——发送时同步到服务）。
    fn render_settings_section(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let weak = cx.weak_entity();

        // Cookie 罐快照（10.3 Cookie 管理：可见、可清理）
        let (cookies, cookie_count): (Vec<(String, String, String)>, usize) = {
            let svc = self.service.read(cx);
            let jar = svc.cookie_jar();
            (
                jar.cookies
                    .iter()
                    .map(|c| (c.name.clone(), c.domain.clone(), c.path.clone()))
                    .collect(),
                jar.cookies.len(),
            )
        };

        let weak_clear = weak.clone();
        let cookie_rows = cookies
            .iter()
            .enumerate()
            .map(|(ix, (name, domain, path))| {
                h_flex()
                    .id(SharedString::from(format!("api-cookie-{ix}")))
                    .w_full()
                    .h(px(24.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new(name.clone())
                            .text_xs()
                            .w(px(140.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(
                        Label::new(format!("{domain}{path}"))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        v_flex()
            .size_full()
            .px_2()
            .py_1()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new("超时（秒）")
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(80.))
                            .flex_none(),
                    )
                    .child(div().w(px(100.)).child(crate::ui::theme::xp_input(Input::new(&self.timeout_input), cx).small())),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new("最大重定向")
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(80.))
                            .flex_none(),
                    )
                    .child(div().w(px(100.)).child(crate::ui::theme::xp_input(Input::new(&self.redirects_input), cx).small()))
                    .child(
                        Label::new("（0 = 不跟随重定向）")
                            .text_xs()
                            .text_color(muted_fg),
                    ),
            )
            .child(
                Label::new("发送时生效；取消为软取消：立即恢复可操作，飞行中的连接在超时内自然结束（结果丢弃）")
                    .text_xs()
                    .text_color(muted_fg),
            )
            // Cookie 管理（10.3）：响应的 Set-Cookie 自动入罐，同域请求自动回送
            .child(div().h(px(1.)).w_full().bg(border))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new(format!("Cookie 罐（{cookie_count} 条）"))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        Button::new("api-clear-cookies")
                            .ghost()
                            .small()
                            .icon(IconName::Trash)
                            .label("清空 Cookie")
                            .disabled(cookie_count == 0)
                            .on_click(move |_, _, cx| {
                                let _ = weak_clear.update(cx, |view, cx| {
                                    view.service
                                        .update(cx, |svc, cx| svc.clear_cookies(cx));
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(40.))
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(cookie_rows))
                    .when(cookie_count == 0, |this| {
                        this.child(
                            Label::new("暂无 Cookie（发送请求后自动收集 Set-Cookie）")
                                .text_xs()
                                .text_color(muted_fg),
                        )
                    }),
            )
            .into_any_element()
    }

    // ---- 响应区 ----

    fn render_response_area(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let danger = cx.theme().danger;
        let mono_font = cx.theme().mono_font_family.clone();

        let weak = cx.weak_entity();

        // 服务状态快照
        let (sending, latest, error, reveal, response_headers, display_headers) = {
            let svc = self.service.read(cx);
            let latest = svc.latest().cloned();
            (
                svc.sending(),
                latest.clone(),
                svc.error_message().cloned(),
                svc.reveal_sensitive(),
                latest.map(|l| l.headers.clone()),
                svc.display_response_headers(),
            )
        };

        // 概要行：状态码/耗时/大小/收藏/脱敏开关
        let weak_fav = weak.clone();
        let weak_reveal = weak.clone();
        let summary_row = {
            let mut row = h_flex()
                .w_full()
                .h(px(30.))
                .px_2()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(border);
            if sending {
                row = row.child(
                    Label::new("请求发送中…")
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_1(),
                );
            } else if let Some(live) = &latest {
                row = row
                    .child(
                        Label::new(format!("{}", live.status))
                            .text_xs()
                            .font_semibold()
                            .text_color(status_color(live.status, cx))
                            .flex_none(),
                    )
                    .child(
                        Label::new(status_group(live.status))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(
                        Label::new(format!("{} ms", live.duration_ms))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(
                        Label::new(human_size(live.body_size))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(
                        Label::new(content_kind_label(live.content_kind))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .when(live.truncated, |this| {
                        this.child(
                            Label::new("（已截断）")
                                .text_xs()
                                .text_color(cx.theme().warning)
                                .flex_none(),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("api-favorite")
                            .ghost()
                            .small()
                            .icon(IconName::Star)
                            .tooltip("收藏本次请求")
                            .on_click(move |_, _, cx| {
                                let _ = weak_fav.update(cx, |view, cx| {
                                    view.service
                                        .update(cx, |svc, cx| svc.favorite_latest(cx));
                                });
                            }),
                    )
                    .child(
                        Button::new("api-reveal")
                            .ghost()
                            .small()
                            .icon(if reveal {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            })
                            .label(if reveal { "隐藏敏感" } else { "显示敏感" })
                            .tooltip("切换敏感 Header/Token 的脱敏显示（仅本次会话，不持久化）")
                            .on_click(move |_, _, cx| {
                                let _ = weak_reveal.update(cx, |view, cx| {
                                    view.service
                                        .update(cx, |svc, cx| svc.toggle_reveal_sensitive(cx));
                                });
                            }),
                    );
            } else if error.is_some() {
                row = row.child(div().flex_1());
            } else {
                row = row.child(
                    Label::new("发送请求后在此查看响应")
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_1(),
                );
            }
            row
        };

        // 响应 Tab
        let response_tab = self.response_tab;
        let weak_tab = weak.clone();
        let tab_titles = ["美化", "原始", "Headers"];
        let tab_bar = TabBar::new("api-response-tabs")
            .selected_index(response_tab)
            .children(tab_titles.iter().enumerate().map(|(ix, label)| {
                let weak = weak_tab.clone();
                Tab::new()
                    .label(*label)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.response_tab = ix;
                            cx.notify();
                        });
                    })
            }));

        let body_element: gpui::AnyElement = if let Some(live) = &latest {
            let text = match self.response_tab {
                0 => live
                    .formatted_json
                    .clone()
                    .or_else(|| live.body_text.clone())
                    .unwrap_or_else(|| "[二进制响应，不支持文本展示]".to_string()),
                1 => live
                    .body_text
                    .clone()
                    .unwrap_or_else(|| "[二进制响应，不支持文本展示]".to_string()),
                _ => display_headers
                    .iter()
                    .map(|(n, v)| format!("{n}: {v}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            };
            let text_for_copy = text.clone();
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .child(
                    div()
                        .size_full()
                        .p_2()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .text_xs()
                                .font_family(mono_font.clone())
                                .child(text),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top_1()
                        .right_2()
                        .child(
                            Button::new("api-copy-resp")
                                .ghost()
                                .small()
                                .icon(IconName::Copy)
                                .tooltip("复制当前视图内容")
                                .on_click(move |_, window, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        text_for_copy.clone(),
                                    ));
                                    crate::services::operation_log::notify_info(
                                        window,
                                        cx,
                                        "响应内容已复制",
                                    );
                                }),
                        ),
                )
                .into_any_element()
        } else if let Some(err) = &error {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_3()
                .gap_1()
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                        .child(Label::new("请求失败").text_xs().text_color(danger)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .text_xs()
                                .font_family(mono_font.clone())
                                .text_color(danger)
                                .child(err.to_string()),
                        ),
                )
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::Globe).large().text_color(muted_fg))
                .child(
                    Label::new("暂无响应")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element()
        };

        let _ = response_headers;
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(summary_row)
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(tab_bar),
            )
            .child(body_element)
            .into_any_element()
    }

    // ---- 右栏：历史/收藏/环境 ----

    fn render_right_pane(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let border = cx.theme().border;
        let theme_bg = cx.theme().background;
        let weak = cx.weak_entity();

        let right_tab = self.right_tab;
        let weak_tab = weak.clone();
        let (history_len, favorites_len, envs_len) = {
            let svc = self.service.read(cx);
            (
                svc.history().len(),
                svc.favorites().len(),
                svc.envs().len(),
            )
        };
        let titles_with_count = [
            format!("历史（{history_len}）"),
            format!("收藏（{favorites_len}）"),
            format!("环境（{envs_len}）"),
        ];
        let tab_bar = TabBar::new("api-right-tabs")
            .selected_index(right_tab)
            .children(titles_with_count.iter().enumerate().map(|(ix, label)| {
                let weak = weak_tab.clone();
                Tab::new()
                    .label(label.clone())
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.right_tab = ix;
                            cx.notify();
                        });
                    })
            }));

        let pane_body: gpui::AnyElement = match self.right_tab {
            0 => self.render_record_list(RecordListKind::History, window, cx),
            1 => self.render_record_list(RecordListKind::Favorites, window, cx),
            _ => self.render_env_section(window, cx),
        };

        v_flex()
            .w(px(320.))
            .flex_none()
            .h_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(tab_bar),
            )
            .child(pane_body)
            .into_any_element()
    }

    /// 历史/收藏记录列表（复用同一渲染）。
    fn render_record_list(
        &mut self,
        kind: RecordListKind,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.weak_entity();

        let records: Vec<crate::domain::api_debug::ApiRecord> = {
            let svc = self.service.read(cx);
            match kind {
                RecordListKind::History => svc.history().to_vec(),
                RecordListKind::Favorites => svc.favorites().to_vec(),
            }
        };

        let mut row_elements = Vec::with_capacity(records.len());
        for record in records.iter() {
            let weak_restore = weak.clone();
            let weak_star = weak.clone();
            let id = record.id;
            let status = record.status;
            let status_text = record.status_text();
            let time_text = crate::domain::file::format_unix_time(record.timestamp_unix);
            let method_text = record.method.to_string();
            let url_text = record.url.clone();
            let duration = record.duration_ms;
            let err = record.error.clone();

            row_elements.push(
                v_flex()
                    .id(SharedString::from(format!("api-rec-{kind:?}-{id}")))
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_0p5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let _ = weak_restore.update(cx, |view, cx| {
                            view.restore_record(id, window, cx)
                        });
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(
                                Label::new(method_text)
                                    .text_xs()
                                    .font_semibold()
                                    .w(px(52.))
                                    .flex_none()
                                    .truncate(),
                            )
                            .child(match status {
                                Some(code) => Label::new(status_text.clone())
                                    .text_xs()
                                    .text_color(status_color(code, cx))
                                    .w(px(30.))
                                    .flex_none(),
                                None => Label::new(status_text.clone())
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .w(px(30.))
                                    .flex_none(),
                            })
                            .child(
                                Label::new(format!("{duration} ms"))
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .flex_none(),
                            )
                            .child(div().flex_1())
                            .child(
                                Label::new(time_text.clone())
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .w(px(104.))
                                    .flex_none()
                                    .truncate(),
                            )
                            .child(
                                Button::new(SharedString::from(format!("api-star-{id}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Star)
                                    .tooltip(match kind {
                                        RecordListKind::History => "收藏此请求",
                                        RecordListKind::Favorites => "取消收藏",
                                    })
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_star.update(cx, |view, cx| {
                                            view.service.update(cx, |svc, cx| match kind {
                                                RecordListKind::History => {
                                                    svc.favorite_record(id, cx)
                                                }
                                                RecordListKind::Favorites => {
                                                    svc.remove_favorite(id, cx)
                                                }
                                            });
                                        });
                                    }),
                            ),
                    )
                    .child(
                        Label::new(url_text)
                            .text_xs()
                            .text_color(muted_fg)
                            .w_full()
                            .truncate(),
                    )
                    .when_some(err, |this, err| {
                        this.child(
                            Label::new(err)
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .w_full()
                                .truncate(),
                        )
                    }),
            );
        }

        let weak_clear = weak.clone();
        let weak_export = weak.clone();
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(row_elements))
                    .when(records.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(
                                    Label::new(match kind {
                                        RecordListKind::History => "暂无请求历史",
                                        RecordListKind::Favorites => "暂无收藏",
                                    })
                                    .text_xs()
                                    .text_color(muted_fg),
                                ),
                        )
                    }),
            )
            .when(kind == RecordListKind::History && !records.is_empty(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .h(px(30.))
                        .px_2()
                        .gap_1()
                        .items_center()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(
                            Button::new("api-export-har")
                                .ghost()
                                .small()
                                .icon(IconName::Download)
                                .label("导出 HAR")
                                .tooltip("导出全部历史为 HAR 1.2 诊断文件（Header 已脱敏）")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_export.update(cx, |view, cx| {
                                        view.export_har(window, cx);
                                    });
                                }),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("api-clear-history")
                                .ghost()
                                .small()
                                .icon(IconName::Trash)
                                .label("清空")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_clear.update(cx, |view, cx| {
                                        view.confirm_clear_history(window, cx)
                                    });
                                }),
                        ),
                )
            })
            .into_any_element()
    }

    /// 环境管理区。
    fn render_env_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.weak_entity();

        let (envs, active_env) = {
            let svc = self.service.read(cx);
            (svc.envs().to_vec(), svc.active_env())
        };

        let mut env_rows = Vec::with_capacity(envs.len());
        for (ix, env) in envs.iter().enumerate() {
            let weak_sel = weak.clone();
            let weak_del = weak.clone();
            let is_active = active_env == Some(ix);
            let name = env.name.clone();
            let var_count = env.vars.len();
            env_rows.push(
                h_flex()
                    .id(SharedString::from(format!("api-env-{ix}")))
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let _ = weak_sel.update(cx, |view, cx| {
                            view.env_edit_index = Some(ix);
                            view.service.update(cx, |svc, cx| {
                                svc.set_active_env(Some(ix), cx)
                            });
                            // 事件上下文重建变量编辑器（KI-012：禁止渲染期创建实体）
                            view.rebuild_env_var_rows(window, cx);
                        });
                    })
                    .child(
                        Icon::new(if is_active {
                            IconName::CircleCheck
                        } else {
                            IconName::Circle
                        })
                        .small()
                        .text_color(if is_active {
                            cx.theme().success
                        } else {
                            muted_fg
                        }),
                    )
                    .child(
                        Label::new(name)
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Label::new(format!("{var_count} 变量"))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(
                        Button::new(SharedString::from(format!("api-env-del-{ix}")))
                            .ghost()
                            .small()
                            .icon(IconName::Trash)
                            .tooltip("删除环境")
                            .on_click(move |_, window, cx| {
                                let _ = weak_del.update(cx, |view, cx| {
                                    view.service
                                        .update(cx, |svc, cx| svc.remove_env(ix, cx));
                                    if view.env_edit_index == Some(ix) {
                                        view.env_edit_index = None;
                                    } else if let Some(edit_ix) = view.env_edit_index {
                                        if edit_ix > ix {
                                            view.env_edit_index = Some(edit_ix - 1);
                                        }
                                    }
                                    // 事件上下文重建变量编辑器（KI-012）
                                    view.rebuild_env_var_rows(window, cx);
                                });
                            }),
                    ),
            );
        }

        let weak_add = weak.clone();
        let vars_editor: gpui::AnyElement = match self.env_edit_index {
            Some(ix) if ix < envs.len() => self.render_env_vars(ix, window, cx),
            _ => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(
                    Label::new("点击环境行编辑其变量")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element(),
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .child(
                        Label::new("环境变量（{{name}} 发送时替换）")
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Button::new("api-env-add")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Plus)
                            .tooltip("新建环境")
                            .on_click(move |_, window, cx| {
                                let _ = weak_add.update(cx, |view, cx| {
                                    let new_ix = {
                                        let count = view.service.read(cx).envs().len();
                                        view.service.update(cx, |svc, cx| {
                                            svc.add_env(format!("环境 {}", count + 1), cx);
                                            svc.set_active_env(Some(count), cx);
                                        });
                                        count
                                    };
                                    view.env_edit_index = Some(new_ix);
                                    view.rebuild_env_var_rows(window, cx);
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .max_h(px(160.))
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(env_rows)),
            )
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(vars_editor)
            .into_any_element()
    }

    /// 在事件上下文重建选中环境的变量编辑器（名称/值 InputState 对）。
    /// KI-012：禁止渲染期创建实体——由选中环境/增删变量的回调调用。
    fn rebuild_env_var_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.env_var_rows.clear();
        let Some(ix) = self.env_edit_index else {
            return;
        };
        let vars = {
            let svc = self.service.read(cx);
            svc.envs()
                .get(ix)
                .map(|env| env.vars.clone())
                .unwrap_or_default()
        };
        for var in vars {
            let name = var.name.clone();
            let value = var.value.clone();
            let name_state = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s = s.placeholder("变量名");
                s.set_value(name, window, cx);
                s
            });
            let value_state = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s = s.placeholder("值");
                s.set_value(value, window, cx);
                s
            });
            self.env_var_rows.push((name_state, value_state));
        }
    }

    /// 把 env_var_rows 的当前输入写回服务（应用变量）。
    fn commit_env_vars(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.env_edit_index else {
            return;
        };
        let edits: Vec<(String, String)> = self
            .env_var_rows
            .iter()
            .map(|(name_state, value_state)| {
                (
                    name_state.read(cx).value().to_string(),
                    value_state.read(cx).value().to_string(),
                )
            })
            .collect();
        self.service.update(cx, |svc, cx| {
            for (vix, (name, value)) in edits.into_iter().enumerate() {
                svc.set_env_var(ix, vix, name, value, cx);
            }
        });
    }

    /// 选中环境的变量编辑（名称/值输入行 + 添加/删除/应用）。
    fn render_env_vars(
        &mut self,
        env_index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let weak = cx.weak_entity();

        let rows_len = self.env_var_rows.len();
        let mut var_rows = Vec::with_capacity(rows_len);
        for vix in 0..rows_len {
            let weak_del = weak.clone();
            let (name_state, value_state) = self.env_var_rows[vix].clone();
            var_rows.push(
                h_flex()
                    .id(SharedString::from(format!("api-env-var-{env_index}-{vix}")))
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .w(px(110.))
                            .flex_none()
                            .child(crate::ui::theme::xp_input(Input::new(&name_state), cx).small()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(80.))
                            .child(crate::ui::theme::xp_input(Input::new(&value_state), cx).small()),
                    )
                    .child(
                        Button::new(SharedString::from(format!("api-env-var-del-{vix}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .tooltip("删除变量")
                            .on_click(move |_, window, cx| {
                                let _ = weak_del.update(cx, |view, cx| {
                                    view.commit_env_vars(cx);
                                    view.service.update(cx, |svc, cx| {
                                        svc.remove_env_var(env_index, vix, cx)
                                    });
                                    view.rebuild_env_var_rows(window, cx);
                                });
                            }),
                    ),
            );
        }

        let weak_add = weak.clone();
        let weak_apply = weak.clone();
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(var_rows))
                    .when(rows_len == 0, |this| {
                        this.child(
                            v_flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .child(
                                    Label::new("暂无变量，点击下方添加")
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .border_t_1()
                    .border_color(border)
                    .child(
                        Button::new("api-env-var-add")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("添加变量")
                            .on_click(move |_, window, cx| {
                                let _ = weak_add.update(cx, |view, cx| {
                                    // 先提交已编辑的值，再加空行重建（避免丢失未保存输入）
                                    view.commit_env_vars(cx);
                                    view.service.update(cx, |svc, cx| {
                                        svc.add_env_var(env_index, cx)
                                    });
                                    view.rebuild_env_var_rows(window, cx);
                                });
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("api-env-var-apply")
                            .small()
                            .primary()
                            .label("应用变量")
                            .tooltip("保存当前变量编辑（增删已即时保存，此处保存名称/值修改）")
                            .on_click(move |_, _, cx| {
                                let _ = weak_apply.update(cx, |view, cx| {
                                    view.commit_env_vars(cx);
                                    crate::services::operation_log::record(
                                        cx,
                                        crate::services::operation_log::OpLogLevel::Success,
                                        "环境变量已保存",
                                    );
                                });
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// KV 行区块类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KvKind {
    Params,
    Headers,
}

/// 记录列表类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordListKind {
    History,
    Favorites,
}


impl Render for ApiDebugView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 注意：编辑器重建（apply_draft_to_inputs/rebuild_env_var_rows）只在
        // 事件回调中调用——渲染期创建实体会重入递归（KI-012）
        let _ = window;
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;

        let weak = cx.weak_entity();
        let sending = self.service.read(cx).sending();
        let draft_method = self.service.read(cx).draft().method;

        // ---------- 顶部：方法 + URL + 发送/取消 ----------
        let weak_method = weak.clone();
        let weak_send = weak.clone();
        let weak_cancel = weak.clone();

        let method_button = Button::new("api-method")
            .small()
            .outline()
            .label(draft_method.as_str())
            .w(px(96.))
            .disabled(sending)
            .dropdown_caret(true)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.min_w(px(110.));
                for method in HttpMethod::all() {
                    let weak = weak_method.clone();
                    let is_current = method == draft_method;
                    menu = menu.item(
                        PopupMenuItem::new(format!(
                            "{}{}",
                            if is_current { "✓ " } else { "" },
                            method.as_str()
                        ))
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| view.set_method(method, cx));
                        }),
                    );
                }
                menu
            });

        let top_row = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(method_button)
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .child(
                        crate::ui::theme::xp_input(Input::new(&self.url_input), cx)
                            .small()
                            .cleanable(true),
                    ),
            )
            .child(
                Button::new("api-send")
                    .primary()
                    .small()
                    .icon(IconName::Send)
                    .label(if sending { "发送中…" } else { "发送" })
                    .disabled(sending)
                    .tooltip("发送请求（{{变量}} 自动替换为当前环境值）")
                    .on_click(move |_, window, cx| {
                        let _ = weak_send.update(cx, |view, cx| view.send(window, cx));
                    }),
            )
            .when(sending, |this| {
                this.child(
                    Button::new("api-cancel")
                        .small()
                        .danger()
                        .icon(IconName::Square)
                        .label("取消")
                        .on_click(move |_, _, cx| {
                            let _ = weak_cancel.update(cx, |view, cx| view.cancel(cx));
                        }),
                )
            });

        // ---------- 中部左：请求区 ----------
        let request_area = self.render_request_area(window, cx);

        // ---------- 中部左：响应区 ----------
        let response_area = self.render_response_area(window, cx);

        // ---------- 右栏：历史/收藏/环境 ----------
        let right_pane = self.render_right_pane(window, cx);

        let _ = (danger, muted_fg);
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(top_row)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    // 左列：请求 + 响应上下分栏（KI-025：min_w 保底防塌缩）
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(380.))
                            .min_h_0()
                            .gap_2()
                            .child(request_area)
                            .child(response_area),
                    )
                    .child(right_pane),
            )
    }
}

