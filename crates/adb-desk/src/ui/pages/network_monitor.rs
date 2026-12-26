// 模块 K：网络监控（第十一阶段 M1+M2）。
//
// 形态与 Logcat/设备信息一致（D-014）：实体页面，Root 在 set_module 事件
// 上下文懒创建（KI-012）。自有设计语言（总指令 2.3）：顶部控制栏 +
// 能力边界提示条 + 过滤行 + 左列表（虚拟滚动）+ 右详情面板。
//
// 数据流：NetworkMonitorService 事件驱动（Changed：记录到达与状态变化统一）；
// 列表为过滤后快照（渲染时应用过滤，不重查）；详情按选中下标读缓存记录。
// 十六进制/原始字节不作主要展示（总指令 5.8）；敏感头已在服务层脱敏存储。
//
// 渲染纪律（KI-011/013/014/017/019/025）：渲染期只读服务实体；对话框在
// 同步事件回调打开；v_flex/h_flex + items_stretch；列表 flex_1+min_h_0；
// 固定宽度列 truncate；1280×800 下左栏 min_w(380px) 保底。

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, WeakEntity, Window, div, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::api_debug::format_json;
use crate::domain::net_capture::{
    decode_url_for_display, header_get, now_unix_secs, CaptureFilter, CaptureKind, CaptureRecord,
    DecryptStatus,
};
use crate::services::network_monitor_service::{MonitorEvent, MonitorMode, NetworkMonitorService};
use crate::ui::root::Root;

/// 行高（虚拟列表统一行高，与其他页面一致）。
const ROW_HEIGHT: f32 = 26.0;

/// 详情面板 Tab（默认响应——返工 R2：Body 是用户最关心的内容）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DetailTab {
    Request,
    #[default]
    Response,
}

/// 列表列宽（返工 R4：表头分隔条可拖拽调整；URL/Topic 列 flex_1 占余量
/// 不可调。M5：跨重启持久化——拖拽中只更新内存，Root::save_on_close
/// 统一落盘 [network_monitor]，与 bottom_panel_height 同先例）。
#[derive(Debug, Clone, Copy)]
pub struct ColWidths {
    /// 方法+状态列
    pub method: f32,
    /// 耗时列
    pub duration: f32,
    /// 大小/解密状态列
    pub size: f32,
}

impl Default for ColWidths {
    fn default() -> Self {
        Self {
            method: 96.0,
            duration: 64.0,
            size: 72.0,
        }
    }
}

impl ColWidths {
    /// 钳制到合理范围（防拖没或拖爆；配置读取侧同样过钳制，
    /// 手改 config.toml 的异常值不会破坏布局）。
    pub fn clamped(self) -> Self {
        Self {
            method: self.method.clamp(60.0, 300.0),
            duration: self.duration.clamp(48.0, 160.0),
            size: self.size.clamp(56.0, 200.0),
        }
    }
}

/// 列宽拖拽进行中的状态。注意 gpui 的 on_drag 构造回调第二参是「光标
/// 相对元素原点的偏移」而非窗口绝对坐标（与 file_manager 栏宽拖拽同源
/// 踩坑，2026-12-25 修复）：绝对起点 = 首次 on_drag_move 时 handle 的
/// `bounds.origin.x`（此时列宽尚未变化，bounds 仍是初始值）+ 该偏移。
/// 拖拽结束（松手）后此状态残留无害：gpui 的 on_drag_move 仅在
/// active_drag 存在时触发，且下次 on_drag 起始会覆盖它，不需 on_drag_end
/// 清理（gpui 也未提供该回调）。
#[derive(Debug, Clone, Copy)]
struct ColResizeDragState {
    kind: ColResizeKind,
    /// 窗口绝对起点 x（首次 on_drag_move 补算）
    start_x: Option<f32>,
    /// 拖拽起始列宽
    start_w: f32,
    /// on_drag 构造回调给出的光标在 handle 内的偏移
    cursor_offset_x: f32,
}

/// 哪一列在调整（分隔条身份）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColResizeKind {
    Method,
    Duration,
    Size,
}

/// 时间范围过滤档位（M5；None = 全部）。记录时间戳为秒级，
/// 「最近 X」在每次重建可见列表时按当时系统时间换算 time_start
/// （数据到达/过滤变更驱动重算，无定时器轮询——约束 3.2/3.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum TimeRange {
    #[default]
    All,
    /// 最近 N 秒
    Last(u64),
}

impl TimeRange {
    fn label(&self) -> &'static str {
        match self {
            Self::All => "全部时间",
            Self::Last(60) => "最近 1 分钟",
            Self::Last(300) => "最近 5 分钟",
            Self::Last(900) => "最近 15 分钟",
            Self::Last(1800) => "最近 30 分钟",
            Self::Last(3600) => "最近 1 小时",
            Self::Last(_) => "自定义",
        }
    }

    /// 全部档位（下拉菜单选项）。
    const OPTIONS: [TimeRange; 6] = [
        TimeRange::All,
        TimeRange::Last(60),
        TimeRange::Last(300),
        TimeRange::Last(900),
        TimeRange::Last(1800),
        TimeRange::Last(3600),
    ];
}

/// 导出范围（M5：可见 = 当前过滤结果 / 选中 = 单条 / 全部 = 缓存全量）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportScope {
    Visible,
    Selected,
    All,
}

impl ExportScope {
    fn label(&self) -> &'static str {
        match self {
            Self::Visible => "当前可见",
            Self::Selected => "选中记录",
            Self::All => "全部缓存",
        }
    }
}

/// 导出诊断文件的写盘载荷（返工 R5：打包多字段避免 write_diagnostic
/// 参数过多——clippy too_many_arguments）。json/har 是已序列化的内容，
/// file_stem 是不含扩展名的文件名主干（.json 与 .har 共用）。
struct DiagnosticPayload {
    file_stem: String,
    json: String,
    har: String,
    scope_label: &'static str,
    count: usize,
}

/// 页面实体：网络监控。
pub struct NetworkMonitorView {
    /// 监控服务（Root 长驻）
    service: Entity<NetworkMonitorService>,
    /// Root 弱引用（返工 R5：导出经自绘 DirPicker 时需 Root 打开浮层；
    /// 仅事件回调/异步任务中 update，KI-011）
    root: WeakEntity<Root>,
    /// 当前全局设备（监控目标）
    serial: Option<String>,
    /// 默认导出目录（导出诊断文件/HAR 落地；None 弹自绘 DirPicker）
    export_dir: Option<String>,

    /// 监控模式选择（M4：代理 Standard / 抓包 Root；启动前可选，运行中锁定）
    mode: MonitorMode,
    /// MQTT 自定义端口输入（Root 模式判定端口集；标准 1883 恒在集内）
    mqtt_port_input: Entity<InputState>,

    /// 过滤输入（URL/Host 子串；渲染时应用到服务缓存）
    filter_input: Entity<InputState>,
    /// 协议类型过滤（None = 全部）
    kind_filter: Option<CaptureKind>,
    /// 解密状态过滤（None = 全部）
    decrypt_filter: Option<DecryptStatus>,
    /// 时间范围过滤（M5：全部 / 最近 X 分钟）
    time_range: TimeRange,
    /// 隐藏 MQTT 心跳包（PINGREQ/PINGRESP）开关：默认开启（隐藏），
    /// 用户 2026-12-25 新增；仅影响列表过滤，不丢弃缓存与导出「全部缓存」
    hide_mqtt_heartbeat: bool,

    /// 列表虚拟滚动状态
    list_state: ListState,
    /// 过滤后的可见记录快照（seq + 记录；渲染时重建）
    visible: Vec<(u64, CaptureRecord)>,
    /// 选中记录的 seq（返工 R4：按身份锚定而非下标——新记录到达时
    /// 列表整体前移，按下标选中会「内容漂移」成别的记录）
    selected_seq: Option<u64>,
    /// 详情面板 Tab
    detail_tab: DetailTab,
    /// 详情 Headers 是否展开（返工 R2：默认折叠，Body 优先）
    headers_expanded: bool,
    /// 列表列宽（返工 R4：可拖拽调整）
    col_widths: ColWidths,
    /// 列宽拖拽进行中状态（None = 未拖拽）
    col_resize: Option<ColResizeDragState>,

    _subs: Vec<Subscription>,
}

impl NetworkMonitorView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    /// 设备与导出目录由 Root 经 sync 推入（快照语义）；root 弱引用供
    /// 导出经自绘 DirPicker 时打开浮层（返工 R5 统一导出模式）；
    /// 列宽初值由 Root 从配置读出后传入（M5 持久化）。
    pub fn new(
        service: Entity<NetworkMonitorService>,
        root: WeakEntity<Root>,
        serial: Option<String>,
        export_dir: Option<String>,
        col_widths: ColWidths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("网络监控页创建：目标设备={serial:?}");
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("过滤 URL / Host / Topic / 关键词…")
        });
        let mqtt_port_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("默认 1883")
        });
        let mut view = Self {
            service,
            root,
            serial,
            export_dir,
            mode: MonitorMode::default(),
            mqtt_port_input,
            filter_input: filter_input.clone(),
            kind_filter: None,
            decrypt_filter: None,
            time_range: TimeRange::default(),
            hide_mqtt_heartbeat: true,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            visible: Vec::new(),
            selected_seq: None,
            detail_tab: DetailTab::default(),
            headers_expanded: false,
            col_widths: col_widths.clamped(),
            col_resize: None,
            _subs: Vec::new(),
        };
        // 过滤输入 → 重建可见列表
        view._subs.push(cx.subscribe_in(
            &filter_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.rebuild_visible(cx);
                }
            },
        ));
        // 服务事件 → 刷新（记录到达与状态变化统一 Changed；回放结束/CA 导入弹通知）
        view._subs.push(cx.subscribe_in(
            &view.service.clone(),
            window,
            |this, _, event: &MonitorEvent, window, cx| {
                match event {
                    MonitorEvent::ReplayDone { message, is_error } => {
                        if *is_error {
                            crate::services::operation_log::notify_error(
                                window,
                                cx,
                                message.to_string(),
                            );
                        } else {
                            crate::services::operation_log::notify_success(
                                window,
                                cx,
                                message.to_string(),
                            );
                        }
                    }
                    MonitorEvent::CaInstallDone { local, remote, error } => {
                        match error {
                            None => crate::services::operation_log::notify_success(
                                window,
                                cx,
                                format!(
                                    "CA 证书已导出到本地 {} 并导入设备 {remote}；请在设备「设置 → 安全 → 加密与凭据 → 安装证书 → CA 证书」中选择 Download 里的同名文件完成安装",
                                    local.display()
                                ),
                            ),
                            Some(err) => crate::services::operation_log::notify_error(
                                window,
                                cx,
                                err.to_string(),
                            ),
                        }
                    }
                    MonitorEvent::Changed => {}
                }
                this.rebuild_visible(cx);
            },
        ));
        view
    }

    /// 同步全局状态（Root observe/select_device/set_export_dir 回调）。
    pub fn sync(
        &mut self,
        serial: Option<String>,
        export_dir: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.serial = serial;
        self.export_dir = export_dir;
        cx.notify();
    }

    /// 当前列宽（Root::save_on_close 读取后写入配置落盘，M5）。
    pub fn col_widths(&self) -> ColWidths {
        self.col_widths
    }

    // ---- 列表与过滤 ----

    /// 组装当前过滤条件（关键词框 + 协议/状态/时间范围下拉；过滤逻辑统一走
    /// domain::net_capture::CaptureFilter::matches，不重复实现）。
    fn current_filter(&self, cx: &Context<Self>) -> CaptureFilter {
        // 「最近 X」按当时系统时间换算起点（rebuild_visible 由数据到达/
        // 过滤变更驱动，无轮询；静止时窗口不滑动，导出范围以列表可见为准）
        let time_start = match self.time_range {
            TimeRange::All => None,
            TimeRange::Last(secs) => Some(now_unix_secs().saturating_sub(secs)),
        };
        CaptureFilter {
            keyword: self.filter_input.read(cx).value().trim().to_string(),
            kind: self.kind_filter,
            hide_mqtt_heartbeat: self.hide_mqtt_heartbeat,
            decrypt: self.decrypt_filter,
            time_start,
            time_end: None,
            ..Default::default()
        }
    }

    /// 重建可见记录快照（过滤在服务缓存上应用；渲染与行闭包共用下标）。
    fn rebuild_visible(&mut self, cx: &mut Context<Self>) {
        let filter = self.current_filter(cx);
        let records: Vec<(u64, CaptureRecord)> = {
            let svc = self.service.read(cx);
            svc.records()
                .iter()
                .filter(|(_, r)| filter.matches(r))
                .cloned()
                .collect()
        };

        // 选中按 seq 身份校验（返工 R4）：该记录被过滤掉或溢出缓存后才清除；
        // 新记录到达只是让列表前移，选中 seq 不变 → 详情内容不漂移
        if let Some(seq) = self.selected_seq {
            if !records.iter().any(|(s, _)| *s == seq) {
                self.selected_seq = None;
            }
        }
        self.visible = records;
        if self.list_state.item_count() != self.visible.len() {
            self.list_state
                .reset_with_uniform_height(self.visible.len(), px(ROW_HEIGHT));
        }
        cx.notify();
    }

    /// 当前选中记录（按 seq 在 visible 中定位；返工 R4）。
    fn selected_record(&self) -> Option<CaptureRecord> {
        let seq = self.selected_seq?;
        self.visible
            .iter()
            .find(|(s, _)| *s == seq)
            .map(|(_, r)| r.clone())
    }

    // ---- 控制动作 ----

    fn start_monitor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备");
            return;
        };
        // MQTT 自定义端口（Root 模式用；解析失败静默忽略保持默认）
        let ports: Vec<u16> = self
            .mqtt_port_input
            .read(cx)
            .value()
            .split([',', '，', ' '])
            .filter_map(|tok| tok.trim().parse::<u16>().ok())
            .filter(|p| *p > 0)
            .collect();
        let mode = self.mode;
        self.service.update(cx, |svc, cx| {
            if !ports.is_empty() {
                svc.set_mqtt_ports(ports, cx);
            }
            svc.start(serial, mode, cx)
        });
    }

    fn stop_monitor(&mut self, cx: &mut Context<Self>) {
        self.service.update(cx, |svc, cx| svc.stop(cx));
    }

    /// CA 安装引导对话框（总指令 5.4：设备安装引导；同步回调打开，KI-019）。
    /// 用户 2026-12-25 调整：确认后先导出 CA 到本地下载目录，再自动
    /// `adb push` 到设备固定目录 /sdcard/Download，无需用户再手动上传。
    fn show_ca_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                "没有可用的在线设备，无法把 CA 证书导入设备",
            );
            return;
        };
        let service = self.service.clone();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let service = service.clone();
            let serial = serial.clone();
            alert
                .title("安装 CA 证书（HTTPS 解密前提）")
                .width(px(560.))
                .description(
                    "Android 7+ 应用默认不信任用户安装的 CA：本工具解密的 HTTPS 仅对 \
                     targetSdk<24 或显式信任用户 CA 的应用有效；生产应用大多无法解密，\
                     此时仅记录隧道元数据（目标/SNI/时长）。\n\n\
                     点击下方按钮将自动：\n\
                     1. 导出 CA 证书到本地下载目录 adb-desk-ca.crt；\n\
                     2. 导入到设备固定目录 /sdcard/Download/adb-desk-ca.crt；\n\
                     3. 在设备「设置 → 安全 → 加密与凭据 → 安装证书 → CA 证书」中选择 \
                     Download 里的 adb-desk-ca.crt；\n\
                     4. 确认系统警告后完成安装。\n\n\
                     本 CA 仅在本机生成与使用，私钥不会离开这台电脑；\
                     卸载入口：设置 → 安全 → 加密与凭据 → 信任的凭据 → 用户。",
                )
                .show_cancel(true)
                .ok_text("导出并导入到设备")
                .on_ok(move |_, _window, cx| {
                    // 本地固定文件名（覆盖旧的同源 CA，避免下载目录堆积多份）
                    let dest = default_start_dir().join("adb-desk-ca.crt");
                    service.update(cx, |svc, cx| {
                        svc.install_ca_cert(serial.clone(), dest, cx);
                    });
                    true
                })
        });
    }

    /// 导出范围（M5：工具栏「导出」下拉菜单三项）。
    fn export_diagnostic(
        &mut self,
        scope: ExportScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 按范围收集记录（domain 导出函数接受任意切片，此处只换传入集合）
        let records: Vec<CaptureRecord> = match scope {
            ExportScope::Visible => {
                self.visible.iter().map(|(_, r)| r.clone()).collect()
            }
            ExportScope::Selected => match self.selected_record() {
                Some(r) => vec![r],
                None => Vec::new(),
            },
            ExportScope::All => self
                .service
                .read(cx)
                .records()
                .iter()
                .map(|(_, r)| r.clone())
                .collect(),
        };
        if records.is_empty() {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                match scope {
                    ExportScope::Selected => "没有选中的记录（先点击列表行选中）",
                    _ => "没有可导出的记录",
                },
            );
            return;
        }
        let scope_label = scope.label();
        let count = records.len();
        let refs: Vec<&CaptureRecord> = records.iter().collect();
        // 统一导出模式（返工 R5）：已设默认导出目录直接落地；未设弹自绘
        // DirPicker（可勾选记住默认）。文件名固定 net_capture_<stamp>.json，
        // 同目录同名 .har 一并导出。打包为 payload 传参（避免 write_diagnostic
        // 参数过多——clippy too_many_arguments）
        let stamp = crate::domain::capture::compact_stamp(now_unix_secs());
        let payload = DiagnosticPayload {
            file_stem: format!("net_capture_{stamp}"),
            json: crate::domain::net_capture::export_json_diagnostic(&refs),
            har: crate::domain::net_capture::export_capture_har(&refs),
            scope_label,
            count,
        };
        let root = self.root.clone();
        let export_dir = self.export_dir.clone();
        crate::ui::export_flow::resolve_export_dir(
            self,
            root,
            export_dir,
            "选择诊断文件导出目录".into(),
            cx,
            move |view, dir, cx| {
                view.write_diagnostic(dir, payload, cx);
            },
        );
    }

    /// 写盘诊断 JSON + 同名 HAR（后台执行器；成功/失败弹通知）。
    fn write_diagnostic(
        &mut self,
        dir: PathBuf,
        payload: DiagnosticPayload,
        cx: &mut Context<Self>,
    ) {
        let DiagnosticPayload { file_stem, json, har, scope_label, count } = payload;
        let path = dir.join(format!("{file_stem}.json"));
        let har_path = path.with_extension("har");
        let write_path = path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(parent) = write_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&write_path, json.as_bytes())?;
                    std::fs::write(&har_path, har.as_bytes())
                })
                .await;
            let _ = this.update_in(cx, |_view, window, cx| match result {
                Ok(()) => crate::services::operation_log::notify_success(
                    window,
                    cx,
                    format!(
                        "已导出{scope_label} {count} 条 → {}（另含同名 .har；请检查敏感数据后再分享）",
                        path.display()
                    ),
                ),
                Err(err) => crate::services::operation_log::notify_error(
                    window,
                    cx,
                    format!("导出诊断文件失败：{err}"),
                ),
            });
        })
        .detach();
    }

    /// 选择本地 pcap 文件回放（M5：系统文件选择框，apps.rs 先例）。
    /// 解析在后台执行器（服务层 replay_pcap），与监控可并存。
    fn pick_replay_pcap(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要回放的 pcap 文件（本工具抓包产物或 Wireshark 另存的 pcap）".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return, // 用户取消：零副作用
            };
            let Some(path) = picked.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.service.update(cx, |svc, cx| svc.replay_pcap(path, cx));
            });
        })
        .detach();
    }

    fn set_kind_filter(&mut self, kind: Option<CaptureKind>, cx: &mut Context<Self>) {
        self.kind_filter = kind;
        self.rebuild_visible(cx);
    }

    fn set_time_range(&mut self, range: TimeRange, cx: &mut Context<Self>) {
        self.time_range = range;
        self.rebuild_visible(cx);
    }

    fn set_decrypt_filter(&mut self, decrypt: Option<DecryptStatus>, cx: &mut Context<Self>) {
        self.decrypt_filter = decrypt;
        self.rebuild_visible(cx);
    }

    /// 切换「隐藏 MQTT 心跳包」开关（用户 2026-12-25）：过滤缓存列表即时生效。
    fn set_hide_mqtt_heartbeat(&mut self, hide: bool, cx: &mut Context<Self>) {
        self.hide_mqtt_heartbeat = hide;
        self.rebuild_visible(cx);
    }

    /// Root 能力探测（按钮触发；结果展示在状态条/详情）。
    fn probe_capability(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备");
            return;
        };
        self.service
            .update(cx, |svc, cx| svc.probe_capability(serial, cx));
    }

    fn row_click(&mut self, seq: u64, cx: &mut Context<Self>) {
        self.selected_seq = Some(seq);
        self.detail_tab = DetailTab::default();
        // 换记录时 Headers 回到默认折叠（返工 R2）
        self.headers_expanded = false;
        cx.notify();
    }
}

impl Render for NetworkMonitorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;
        let warning = cx.theme().warning;

        let weak = cx.weak_entity();
        let no_device = self.serial.is_none();

        // 服务状态快照（渲染期只读其它实体合法）
        let (running, monitoring_serial, status, status_is_error, total, dropped, decrypted, not_decrypted, ca_ready, stats, capability, replaying, cached_count) = {
            let svc = self.service.read(cx);
            let stats = svc.stats();
            (
                svc.is_running(),
                svc.monitoring_serial().map(|s| s.to_string()),
                svc.status_message().cloned(),
                svc.status_is_error(),
                svc.total_count(),
                svc.dropped_count(),
                svc.https_decrypted(),
                svc.tls_not_decrypted(),
                svc.ca_ready(),
                stats,
                svc.capability().cloned(),
                svc.is_replaying(),
                svc.records().len(),
            )
        };
        let active_conns = stats
            .as_ref()
            .map(|s| s.active_conns.load(Ordering::Relaxed))
            .unwrap_or(0);

        // ---------- 顶部控制栏 ----------
        let weak_start = weak.clone();
        let weak_stop = weak.clone();
        let weak_ca = weak.clone();
        let weak_export = weak.clone();
        let weak_replay = weak.clone();
        let weak_clear = weak.clone();
        let weak_probe = weak.clone();
        let weak_mode = weak.clone();
        let mode = self.mode;
        // 导出菜单计数快照（渲染期只读自身字段合法）
        let visible_count = self.visible.len();
        let all_count = cached_count;
        let has_selected = self.selected_seq.is_some();

        let toolbar = h_flex()
            .w_full()
            .h(px(38.))
            .px_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(border)
            // 监控模式选择（M4：代理 / 抓包；运行中锁定不可切换）
            .child(
                Button::new("netmon-mode")
                    .ghost()
                    .small()
                    .label(mode.label())
                    .disabled(running)
                    .dropdown_caret(true)
                    .tooltip("代理（Standard）：ADB 全局代理 + 桌面 MITM，可解密 HTTPS（需装 CA）；\n抓包（Root）：tcpdump 被动捕获，覆盖不遵循代理的直连 HTTP 与明文 MQTT（需 root）")
                    .dropdown_menu(move |menu: gpui_kit::component::menu::PopupMenu, _, _| {
                        let options = [
                            (MonitorMode::Proxy, "代理（Standard）"),
                            (MonitorMode::Tcpdump, "抓包（Root）"),
                        ];
                        let mut menu = menu.min_w(px(190.));
                        for (value, label) in options {
                            let weak = weak_mode.clone();
                            let is_current = mode == value;
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(format!(
                                    "{}{label}",
                                    if is_current { "✓ " } else { "" }
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.mode = value;
                                        cx.notify();
                                    });
                                }),
                            );
                        }
                        menu
                    }),
            )
            // Root 模式：MQTT 自定义端口（标准 1883 恒在判定集）。
            // 返工 R3：固定标签「MQTT 端口」始终完整可见，输入框只放短占位
            // （旧版把整句说明塞进 placeholder，170px 框内显示不全）
            .when(mode == MonitorMode::Tcpdump, |this| {
                this.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .flex_none()
                        .child(
                            Label::new("MQTT 端口")
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_none(),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .flex_none()
                                .child(crate::ui::theme::xp_input(Input::new(&self.mqtt_port_input), cx).small()),
                        ),
                )
            })
            .child(
                Button::new("netmon-start")
                    .primary()
                    .small()
                    .icon(IconName::Play)
                    .label("开始监控")
                    .disabled(running || no_device)
                    .tooltip(if mode == MonitorMode::Tcpdump {
                        "启动设备端 tcpdump 被动抓包（不改防火墙；需 su+tcpdump，可先「探测 Root 能力」）"
                    } else {
                        "启动桌面代理并把当前设备的全局 HTTP 代理指向它（停止时自动恢复）"
                    })
                    .on_click(move |_, window, cx| {
                        let _ = weak_start.update(cx, |view, cx| view.start_monitor(window, cx));
                    }),
            )
            .child(
                Button::new("netmon-stop")
                    .small()
                    .danger()
                    .icon(IconName::Square)
                    .label("停止")
                    .disabled(!running)
                    .tooltip(if mode == MonitorMode::Tcpdump {
                        "停止抓包并差集清理设备端 tcpdump 进程（只杀本工具启动的）"
                    } else {
                        "停止代理并恢复设备原代理设置"
                    })
                    .on_click(move |_, _, cx| {
                        let _ = weak_stop.update(cx, |view, cx| view.stop_monitor(cx));
                    }),
            )
            .child(div().w(px(8.)))
            // CA 引导只对代理模式有意义（被动抓包不做 MITM，Root 模式隐藏
            // 且省出 1280 宽度下的工具栏空间，KI-025）
            .when(mode == MonitorMode::Proxy, |this| {
                this.child(
                    Button::new("netmon-ca")
                        .ghost()
                        .small()
                        .icon(IconName::ShieldCheck)
                        .label("CA 证书")
                        .tooltip("HTTPS 解密前提：导出 CA 到本地并自动导入设备 /sdcard/Download")
                        .on_click(move |_, window, cx| {
                            let _ = weak_ca.update(cx, |view, cx| view.show_ca_guide(window, cx));
                        }),
                )
            })
            // 导出下拉（M5：可见/选中/全部三种范围；JSON 诊断 + HAR 双文件）
            .child(
                Button::new("netmon-export")
                    .ghost()
                    .small()
                    .icon(IconName::Download)
                    .label("导出")
                    .disabled(cached_count == 0)
                    .dropdown_caret(true)
                    .tooltip("导出为 JSON 诊断文件 + HAR（Header 已脱敏；导出后请检查敏感数据）")
                    .dropdown_menu(move |menu: gpui_kit::component::menu::PopupMenu, _, _| {
                        let options = [
                            (ExportScope::Visible, format!("导出当前可见（{visible_count} 条）"), visible_count > 0),
                            (ExportScope::Selected, "导出选中记录（1 条）".to_string(), has_selected),
                            (ExportScope::All, format!("导出全部缓存（{all_count} 条）"), all_count > 0),
                        ];
                        let mut menu = menu.min_w(px(210.));
                        for (scope, label, enabled) in options {
                            let weak = weak_export.clone();
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(label)
                                    .disabled(!enabled)
                                    // 注意：菜单项 handler 自带 &mut Window，直接用外层
                                    // window 捕获（CA 按钮同款）。不得用 weak.update_in——
                                    // 它要求实体是 window root，子实体静默失败
                                    // （M5 真机实测踩坑：点击导出菜单项零反应）
                                    .on_click(move |_, window, cx| {
                                        let _ = weak.update(cx, |view, cx| {
                                            view.export_diagnostic(scope, window, cx)
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .child(
                Button::new("netmon-clear")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .label("清空")
                    .disabled(total == 0)
                    .on_click(move |_, _, cx| {
                        let _ = weak_clear.update(cx, |view, cx| {
                            view.service.update(cx, |svc, cx| svc.clear_records(cx));
                            view.selected_seq = None;
                            view.rebuild_visible(cx);
                        });
                    }),
            )
            // pcap 文件回放（M5：本地文件当 tcpdump 流喂同一解析管线，
            // 记录标注「文件回放」；与监控可并存，不碰设备）
            .child(
                Button::new("netmon-replay")
                    .ghost()
                    .small()
                    .icon(IconName::FolderOpen)
                    .label(if replaying { "回放中…" } else { "回放 pcap" })
                    .disabled(replaying)
                    .tooltip("回放本地 pcap 文件（本工具抓包产物或 Wireshark 另存的经典 pcap；不支持 pcapng）")
                    .on_click(move |_, _, cx| {
                        let _ = weak_replay.update(cx, |view, cx| view.pick_replay_pcap(cx));
                    }),
            )
            .child(div().flex_1())
            // Root 能力探测（M4 前置：展示设备是否具备 tcpdump/iptables）
            .child(
                Button::new("netmon-probe")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .label("探测 Root 能力")
                    .disabled(no_device)
                    .tooltip("检测设备 su/tcpdump/iptables（Root 增强模式前置探测，M4）")
                    .on_click(move |_, window, cx| {
                        let _ = weak_probe.update(cx, |view, cx| {
                            view.probe_capability(window, cx)
                        });
                    }),
            )
            .child(
                Label::new(if running {
                    match &monitoring_serial {
                        Some(s) => format!("监控中：{s}"),
                        None => "监控中".to_string(),
                    }
                } else {
                    "未监控".to_string()
                })
                .text_xs()
                .text_color(if running { success } else { muted_fg }),
            );

        // ---------- 能力边界提示条（总指令 5.3：代理开启 ≠ 全部流量已捕获）----------
        let boundary_bar = h_flex()
            .w_full()
            .px_3()
            .py_1()
            .gap_1()
            .items_center()
            .bg(gpui::hsla(0.12, 0.6, 0.5, 0.12))
            .child(Icon::new(IconName::Info).small().text_color(warning).flex_none())
            .child(
                Label::new(
                    "能力边界：仅捕获遵循系统代理的 HTTP 栈流量；原生 socket/直连 TCP 不经代理；\
                     Android 7+ 应用默认不信任用户 CA（HTTPS 多数只能拿隧道元数据）；\
                     Certificate Pinning 与 HTTP/3/QUIC 无法捕获",
                )
                .text_xs()
                .text_color(muted_fg)
                .flex_1()
                .min_w_0()
                // 能力边界是常驻合规提示，必须完整换行显示，不能单行截断
                .whitespace_normal(),
            );

        // ---------- 过滤行 ----------
        let weak_kind = weak.clone();
        let weak_decrypt = weak.clone();
        let weak_time = weak.clone();
        let weak_heartbeat = weak.clone();
        let kind_filter = self.kind_filter;
        let decrypt_filter = self.decrypt_filter;
        let time_range = self.time_range;
        let hide_mqtt_heartbeat = self.hide_mqtt_heartbeat;
        let filter_row = h_flex()
            .w_full()
            .h(px(32.))
            .px_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .w(px(280.))
                    .flex_none()
                    .child(crate::ui::theme::xp_input(Input::new(&self.filter_input), cx).small().cleanable(true)),
            )
            // 协议类型
            .child(
                Button::new("netmon-kind")
                    .ghost()
                    .small()
                    .label(match kind_filter {
                        None => "全部协议".to_string(),
                        Some(CaptureKind::Http) => "HTTP".to_string(),
                        Some(CaptureKind::Tls) => "TLS 隧道".to_string(),
                        Some(CaptureKind::Mqtt) => "MQTT".to_string(),
                    })
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu: gpui_kit::component::menu::PopupMenu, _, _| {
                        let options = [
                            (None, "全部协议"),
                            (Some(CaptureKind::Http), "HTTP"),
                            (Some(CaptureKind::Tls), "TLS 隧道"),
                            (Some(CaptureKind::Mqtt), "MQTT"),
                        ];
                        let mut menu = menu.min_w(px(130.));
                        for (value, label) in options {
                            let weak = weak_kind.clone();
                            let is_current = kind_filter == value;
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(format!(
                                    "{}{label}",
                                    if is_current { "✓ " } else { "" }
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak
                                        .update(cx, |view, cx| view.set_kind_filter(value, cx));
                                }),
                            );
                        }
                        menu
                    }),
            )
            // 解密状态
            .child(
                Button::new("netmon-decrypt")
                    .ghost()
                    .small()
                    .label(match decrypt_filter {
                        None => "全部状态".to_string(),
                        Some(d) => d.label().to_string(),
                    })
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu: gpui_kit::component::menu::PopupMenu, _, _| {
                        let options = [
                            (None, "全部状态"),
                            (Some(DecryptStatus::Decrypted), "已解密"),
                            (Some(DecryptStatus::CapturedNotDecrypted), "未解密"),
                            (Some(DecryptStatus::CertUntrusted), "证书不受信任"),
                            (Some(DecryptStatus::PinningFailed), "Pinning 失败"),
                            (Some(DecryptStatus::NotViaProxy), "未经过代理"),
                            (Some(DecryptStatus::HandshakeFailed), "握手失败"),
                        ];
                        let mut menu = menu.min_w(px(150.));
                        for (value, label) in options {
                            let weak = weak_decrypt.clone();
                            let is_current = decrypt_filter == value;
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(format!(
                                    "{}{label}",
                                    if is_current { "✓ " } else { "" }
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak
                                        .update(cx, |view, cx| view.set_decrypt_filter(value, cx));
                                }),
                            );
                        }
                        menu
                    }),
            )
            // 时间范围（M5：「最近 X」在重建可见列表时按当时系统时间换算，
            // 数据到达/过滤变更驱动，无轮询；导出「当前可见」即含此过滤结果）
            .child(
                Button::new("netmon-time")
                    .ghost()
                    .small()
                    .label(time_range.label())
                    .dropdown_caret(true)
                    .tooltip("按记录时间过滤（时间戳为捕获/抓包时刻，秒级精度）")
                    .dropdown_menu(move |menu: gpui_kit::component::menu::PopupMenu, _, _| {
                        let mut menu = menu.min_w(px(140.));
                        for option in TimeRange::OPTIONS {
                            let weak = weak_time.clone();
                            let is_current = time_range == option;
                            menu = menu.item(
                                gpui_kit::component::menu::PopupMenuItem::new(format!(
                                    "{}{}",
                                    if is_current { "✓ " } else { "" },
                                    option.label()
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak
                                        .update(cx, |view, cx| view.set_time_range(option, cx));
                                }),
                            );
                        }
                        menu
                    }),
            )
            // 隐藏 MQTT 心跳开关（默认开启，用户 2026-12-25）：
            // 只过滤心跳 PINGREQ/PINGRESP，缓存与「全部缓存」导出不受影响
            .child(
                Switch::new("netmon-hide-mqtt-heartbeat")
                    .small()
                    .checked(hide_mqtt_heartbeat)
                    .label("隐藏 MQTT 心跳")
                    .tooltip("默认开启：过滤 MQTT 心跳包（PINGREQ / PINGRESP），关闭后显示")
                    .on_change(move |checked, _, cx| {
                        let _ = weak_heartbeat.update(cx, |view, cx| {
                            view.set_hide_mqtt_heartbeat(*checked, cx);
                        });
                    }),
            )
            .child(div().flex_1())
            // 统计（有界缓存计数，约束 3.4-7 的可视化）
            .child(
                Label::new(format!(
                    "共 {total} ｜ 缓存 {} ｜ 溢出丢弃 {dropped} ｜ 活跃连接 {active_conns} ｜ 已解密 {decrypted} ｜ 未解密隧道 {not_decrypted}",
                    self.visible.len()
                ))
                .text_xs()
                .text_color(muted_fg),
            );

        // ---------- 列表（虚拟滚动；返工 R4：seq 锚定选中 + 列宽可调） ----------
        let weak_row = weak.clone();
        let rows = self.visible.clone();
        let selected_seq = self.selected_seq;
        let cw = self.col_widths;
        let row_list = list(self.list_state.clone(), move |ix, _window, cx| {
            let Some((seq, record)) = rows.get(ix) else {
                return div().into_any_element();
            };
            let seq = *seq;
            let muted = cx.theme().muted_foreground;
            let accent_fg = cx.theme().accent_foreground;
            let is_selected = selected_seq == Some(seq);
            let row_muted = if is_selected { accent_fg } else { muted };
            let weak_click = weak_row.clone();

            let (icon, icon_color, col1, col2, col3, col4) = record_row_cells(record, cx);
            // 悬停提示完整 URL/Topic（返工 R2：列表列宽有限必截断，
            // 用 tooltip 补全信息，点击进详情可复制）
            let tooltip_text = col2.clone();

            h_flex()
                .id(SharedString::from(format!("netmon-row-{ix}")))
                .h(px(ROW_HEIGHT))
                .w_full()
                .px_2()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .when(is_selected, |this| this.bg(cx.theme().list_active))
                .tooltip(move |_window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip_text.clone()).build(_window, cx)
                })
                .on_click(move |_, _, cx| {
                    let _ = weak_click.update(cx, |view, cx| view.row_click(seq, cx));
                })
                .child(
                    Icon::new(icon)
                        .small()
                        .text_color(if is_selected { accent_fg } else { icon_color })
                        .flex_none(),
                )
                .child(
                    Label::new(col1)
                        .text_xs()
                        .text_color(if is_selected {
                            accent_fg
                        } else {
                            cx.theme().foreground
                        })
                        .w(px(cw.method))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    Label::new(col2)
                        .text_xs()
                        .text_color(row_muted)
                        .flex_1()
                        .min_w(px(80.))
                        .truncate(),
                )
                .child(
                    Label::new(col3)
                        .text_xs()
                        .text_color(row_muted)
                        .w(px(cw.duration))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    Label::new(col4)
                        .text_xs()
                        .text_color(row_muted)
                        .w(px(cw.size))
                        .flex_none()
                        .truncate(),
                )
                .into_any_element()
        });

        // 表头（与行同列结构；分隔条可拖拽调整列宽，返工 R4）
        let weak_m = weak.clone();
        let weak_d = weak.clone();
        let weak_s = weak.clone();
        let list_header = h_flex()
            .w_full()
            .h(px(26.))
            .px_2()
            .gap_2()
            .items_center()
            .flex_none()
            .border_b_1()
            .border_color(border)
            .bg(cx.theme().muted)
            .child(div().w(px(16.)).flex_none()) // 图标占位
            .child(Label::new("方法/状态").text_xs().text_color(muted_fg).w(px(cw.method)).flex_none().truncate())
            .child(col_resize_handle("netmon-rs-method", weak_m, ColResizeKind::Method, cw.method))
            .child(Label::new("URL / Host / Topic").text_xs().text_color(muted_fg).flex_1().min_w(px(80.)).truncate())
            .child(Label::new("耗时").text_xs().text_color(muted_fg).w(px(cw.duration)).flex_none().truncate())
            .child(col_resize_handle("netmon-rs-duration", weak_d, ColResizeKind::Duration, cw.duration))
            .child(Label::new("大小/状态").text_xs().text_color(muted_fg).w(px(cw.size)).flex_none().truncate())
            .child(col_resize_handle("netmon-rs-size", weak_s, ColResizeKind::Size, cw.size));

        let list_pane = v_flex()
            .flex_1()
            // KI-025：flex_1 栏保底防塌缩
            .min_w(px(380.))
            .min_h_0()
            .h_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(list_header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(row_list.size_full())
                    // 虚拟列表纵向滚动条（ListState 实现 ScrollbarHandle；
                    // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                    // 必须包一层 absolute + inset_0（原因同应用管理滚动条）。
                    .child(
                        div().absolute().inset_0().child(
                            Scrollbar::vertical(&self.list_state)
                                .id("netmon-vscroll")
                                .mode(ScrollbarMode::Always)
                                .viewport_from_layout(),
                        ),
                    )
                    .when(self.visible.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .child(Icon::new(IconName::Network).large().text_color(muted_fg))
                                .child(
                                    Label::new(if running {
                                        "监控中，等待流量…（应用触发网络请求后自动出现）"
                                    } else {
                                        "点击「开始监控」捕获设备 HTTP/HTTPS 流量"
                                    })
                                    .text_xs()
                                    .text_color(muted_fg),
                                ),
                        )
                    }),
            );

        // ---------- 详情面板 ----------
        let detail_pane = self.render_detail(cx);

        // ---------- Root 能力探测结果条 ----------
        let capability_bar = capability.map(|cap| {
            h_flex()
                .w_full()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(border)
                .child(
                    Label::new(format!(
                        "Root 能力（{}）：su {} ｜ tcpdump {} ｜ iptables {} ｜ ip6tables {} ｜ nft {} ｜ 接口 {}",
                        cap.serial,
                        yn(cap.su_available),
                        yn(cap.tcpdump),
                        yn(cap.iptables),
                        yn(cap.ip6tables),
                        yn(cap.nft),
                        if cap.interfaces.is_empty() {
                            "—".to_string()
                        } else {
                            cap.interfaces.join(",")
                        }
                    ))
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
                )
                .child(
                    Label::new("（Root 被动抓包为 M4 范围，本阶段仅探测；不改防火墙，D-033）")
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_none(),
                )
        });

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(toolbar)
            .child(boundary_bar)
            .child(filter_row)
            .when_some(status, |this, msg| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            Icon::new(if status_is_error {
                                IconName::CircleAlert
                            } else {
                                IconName::Info
                            })
                            .small()
                            .text_color(if status_is_error { danger } else { muted_fg }),
                        )
                        .child(
                            Label::new(msg.to_string())
                                .text_xs()
                                .text_color(if status_is_error { danger } else { muted_fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    .child(list_pane)
                    .child(detail_pane),
            )
            .when_some(capability_bar, |this, bar| this.child(bar))
            .when(!ca_ready && running, |this| {
                // CA 未就绪却在运行（理论上不会出现：start 会先 ensure_ca）
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1()
                        .child(
                            Label::new("警告：本地 CA 未就绪，HTTPS 无法解密")
                                .text_xs()
                                .text_color(danger),
                        ),
                )
            })
    }
}

/// 记录行单元格内容（图标/着色/四列文本）。
fn record_row_cells(
    record: &CaptureRecord,
    cx: &gpui::App,
) -> (IconName, gpui::Hsla, String, String, String, String) {
    let muted = cx.theme().muted_foreground;
    match record {
        CaptureRecord::Http(h) => {
            let status_color = match h.status {
                Some(code) => match code {
                    200..=299 => cx.theme().success,
                    300..=399 => gpui::hsla(0.58, 0.65, 0.55, 1.0),
                    400..=499 => cx.theme().warning,
                    _ => cx.theme().danger,
                },
                None => cx.theme().danger,
            };
            let time = crate::domain::file::format_unix_time(h.timestamp_unix);
            let col1 = format!(
                "{} {}",
                h.method,
                h.status
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "—".to_string())
            );
            let col3 = format!("{} ms", h.duration_ms);
            let col4 = if h.is_https {
                h.decrypt.label().to_string()
            } else {
                crate::domain::file::human_size(h.response_size)
            };
            let _ = (status_color, muted, time);
            (
                if h.is_https {
                    IconName::Lock
                } else {
                    IconName::Globe
                },
                status_color,
                col1,
                // 列表/悬停展示解码后的 URL（返工 R2：`data=%7B...%7D`
                // 这类参数编码不可读）；记录与导出仍存原始编码
                decode_url_for_display(&h.url),
                col3,
                col4,
            )
        }
        CaptureRecord::Tls(t) => {
            let col1 = format!("TLS {}", t.decrypt.label());
            let col2 = t
                .sni
                .clone()
                .unwrap_or_else(|| t.target.clone());
            let col3 = format!("{} ms", t.duration_ms);
            let col4 = t.mode.label().to_string();
            (IconName::GlobeLock, cx.theme().warning, col1, col2, col3, col4)
        }
        CaptureRecord::Mqtt(m) => {
            let col1 = format!(
                "{} {}",
                m.packet_type.label(),
                if m.outgoing { "→" } else { "←" }
            );
            let col2 = m.topic.clone().unwrap_or_else(|| m.broker.clone());
            let col3 = if let Some(q) = m.qos {
                format!("QoS{q}")
            } else {
                "—".to_string()
            };
            let col4 = m.mode.label().to_string();
            (IconName::Radio, gpui::hsla(0.75, 0.6, 0.6, 1.0), col1, col2, col3, col4)
        }
    }
}

/// 是/否中文短标签。
fn yn(v: bool) -> &'static str {
    if v {
        "✓"
    } else {
        "✗"
    }
}

/// 列宽拖拽负载（on_drag 类型标记；起点/列身份记在 view.col_resize，
/// on_drag_move 闭包直接捕获 kind，payload 本身不携带数据）。
#[derive(Clone, Copy)]
struct ColResizeDrag;

/// 拖拽 ghost（gpui on_drag 要求 Render 实体；画一条主题色竖线）。
struct ColResizeGhost;

impl Render for ColResizeGhost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(2.))
            .h(px(24.))
            .bg(cx.theme().primary)
    }
}

/// 列宽拖拽增量公式（纯函数便于单测）：起始列宽 + (当前鼠标 x − 起始鼠标 x)。
fn col_width_from_drag(start_w: f32, start_x: f32, mouse_x: f32) -> f32 {
    start_w + (mouse_x - start_x)
}

/// 表头列宽分隔条（4px 宽热区，col-resize 光标；按住拖动调整左侧列宽，
/// 返工 R4）。同源隐患修复（2026-12-25，对齐 file_manager 栏宽拖拽）：
/// on_drag 构造回调的 point 是相对元素原点的偏移，绝对起点在首次
/// on_drag_move 用 handle 的 `bounds.origin.x + 偏移` 补算；
/// on_drag_move 按 gpui 语义「拖拽从本元素发起后，鼠标无论移到哪都触发」，
/// 增量 = 当前 x − 固定起点 x（手柄随列宽移动无累积漂移）。
fn col_resize_handle(
    id: &'static str,
    weak: gpui::WeakEntity<NetworkMonitorView>,
    kind: ColResizeKind,
    start_w: f32,
) -> gpui::AnyElement {
    let payload = ColResizeDrag;
    let weak_start = weak.clone();
    let weak_move = weak.clone();
    div()
        .id(SharedString::from(id))
        .w(px(4.))
        .h_full()
        .mx(px(-2.)) // 热区居中在列边界上，不吃相邻列点击
        .flex_none()
        .cursor_col_resize()
        .on_drag(payload, move |_value, point, _window, cx| {
            // 拖拽起始：point 是相对 handle 原点的偏移（不是窗口绝对坐标），
            // 先记偏移与起始列宽，绝对起点在首次 on_drag_move 补算
            let cursor_offset_x = f32::from(point.x);
            let _ = weak_start.update(cx, |view, cx| {
                view.col_resize = Some(ColResizeDragState {
                    kind,
                    start_x: None,
                    start_w,
                    cursor_offset_x,
                });
                cx.notify();
            });
            cx.new(|_| ColResizeGhost)
        })
        .on_drag_move::<ColResizeDrag>(move |event, _window, cx| {
            let mouse_x = f32::from(event.event.position.x);
            let handle_origin_x = f32::from(event.bounds.origin.x);
            let _ = weak_move.update(cx, |view, cx| {
                let Some(state) = view.col_resize.as_mut() else {
                    return;
                };
                if state.kind != kind {
                    return; // 不是本列的拖拽
                }
                // 首次 move：列宽尚未变化，handle bounds 仍是初始位置
                let start_x = *state
                    .start_x
                    .get_or_insert(handle_origin_x + state.cursor_offset_x);
                let new_w = col_width_from_drag(state.start_w, start_x, mouse_x);
                let mut cw = view.col_widths;
                match state.kind {
                    ColResizeKind::Method => cw.method = new_w,
                    ColResizeKind::Duration => cw.duration = new_w,
                    ColResizeKind::Size => cw.size = new_w,
                }
                let clamped = cw.clamped();
                view.col_widths = clamped;
                cx.notify();
            });
        })
        .into_any_element()
}

/// MQTT 详情字段行（返工 R3：按报文类型只列有意义的字段——
/// PINGREQ/PINGRESP/DISCONNECT 无 Topic/QoS/ClientID，CONNACK/SUBACK 无
/// Topic；避免整排「—」与「✗/✗」误导。Broker/采集方式恒在）。
fn mqtt_detail_rows(m: &crate::domain::net_capture::MqttCapture) -> Vec<(String, String)> {
    use crate::domain::net_capture::MqttPacketType as T;
    let mut rows: Vec<(String, String)> = Vec::new();
    rows.push(("Broker".to_string(), m.broker.clone()));
    if let Some(cid) = &m.client_id {
        // Client ID 只有 CONNECT 携带（管线会沿流标注到后续报文，
        // 但只对 CONNECT 展示——其余报文的标注是推断值）
        if matches!(m.packet_type, T::Connect) {
            rows.push(("Client ID".to_string(), cid.clone()));
        }
    }
    match m.packet_type {
        T::Publish => {
            if let Some(t) = &m.topic {
                rows.push(("Topic".to_string(), t.clone()));
            }
            if let Some(q) = m.qos {
                rows.push(("QoS".to_string(), q.to_string()));
            }
            // Retain/DUP 只对 PUBLISH 有意义，且只列置位的（✗/✗ 无信息量）
            if m.retain {
                rows.push(("Retain".to_string(), "是".to_string()));
            }
            if m.dup {
                rows.push(("DUP".to_string(), "是（重发）".to_string()));
            }
        }
        T::Subscribe | T::Unsubscribe => {
            if let Some(t) = &m.topic {
                rows.push((
                    if matches!(m.packet_type, T::Subscribe) {
                        "首个订阅".to_string()
                    } else {
                        "首个退订".to_string()
                    },
                    t.clone(),
                ));
            }
        }
        // CONNACK/SUBACK/UNSUBACK/PUBACK 等：细节全在 status_note
        // （返回码中文/订阅列表/包 ID），无独立字段可列
        _ => {}
    }
    rows.push(("采集".to_string(), m.mode.label().to_string()));
    if !m.status_note.is_empty() {
        rows.push(("说明".to_string(), m.status_note.clone()));
    }
    rows
}

impl NetworkMonitorView {
    /// 详情面板（右栏固定 420px，KI-025：不与左栏争弹性空间）。
    fn render_detail(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let warning = cx.theme().warning;
        let mono_font = cx.theme().mono_font_family.clone();
        let weak = cx.weak_entity();

        let selected_record = self.selected_record();

        let body: gpui::AnyElement = match &selected_record {
            Some(CaptureRecord::Http(h)) => {
                let weak_tab1 = weak.clone();
                let weak_tab2 = weak.clone();
                let weak_headers = weak.clone();
                let detail_tab = self.detail_tab;
                let headers_expanded = self.headers_expanded;

                // 概要区（方法/状态/耗时/大小 + 完整 URL 换行全显 + 复制）
                // 展示解码后的 URL（返工 R2：query 百分号编码不可读）；
                // 复制按钮保留原始编码（可直接重放请求）
                let url_for_copy = h.url.clone();
                let url_display = decode_url_for_display(&h.url);
                let query_params = crate::domain::net_capture::split_query_params(&h.url);
                let summary = v_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_0p5()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                Label::new(format!(
                                    "{} {}",
                                    h.method,
                                    h.status
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| "失败".to_string())
                                ))
                                .text_sm()
                                .font_semibold(),
                            )
                            .child(
                                Label::new(format!(
                                    "{} ms ｜ 请求 {} ｜ 响应 {}",
                                    h.duration_ms,
                                    crate::domain::file::human_size(h.request_size),
                                    crate::domain::file::human_size(h.response_size)
                                ))
                                .text_xs()
                                .text_color(muted_fg),
                            ),
                    )
                    // 完整 URL：解码显示 + 不截断（换行全显，返工 R2）+ 复制原始
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_start()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(url_display),
                            )
                            .child(
                                Button::new("netmon-detail-copy-url")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .flex_none()
                                    .tooltip("复制原始 URL（保留 %编码，可直接重放）")
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            url_for_copy.clone(),
                                        ));
                                        crate::services::operation_log::notify_info(
                                            window,
                                            cx,
                                            "URL 已复制",
                                        );
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .pb_1()
                            .child(
                                Label::new(format!(
                                    "采集：{} ｜ 解密：{}",
                                    h.mode.label(),
                                    h.decrypt.label()
                                ))
                                .text_xs()
                                .text_color(muted_fg),
                            )
                            .when_some(h.client_addr.clone(), |this, addr| {
                                this.child(
                                    Label::new(format!("客户端 {addr}"))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                            }),
                    )
                    // Query 参数表（返工 R2：解码后逐行可读；JSON 值原样
                    // 展示不二次美化——参数值语义由业务决定）
                    .when(!query_params.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .w_full()
                                .gap_0p5()
                                .pb_1()
                                .children(query_params.into_iter().map(|(k, v)| {
                                    h_flex()
                                        .w_full()
                                        .gap_1()
                                        .items_start()
                                        .child(
                                            Label::new(k)
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .flex_none()
                                                .max_w(px(120.))
                                                .truncate(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .font_family(mono_font.clone())
                                                .child(if v.is_empty() {
                                                    "—".to_string()
                                                } else {
                                                    v
                                                }),
                                        )
                                        .into_any_element()
                                })),
                        )
                    });

                // Tab 切换（请求/响应；默认响应，返工 R2）
                let tabs = h_flex()
                    .w_full()
                    .h(px(28.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Button::new("netmon-detail-req")
                            .ghost()
                            .xsmall()
                            .label("请求")
                            .on_click(move |_, _, cx| {
                                let _ = weak_tab1.update(cx, |view, cx| {
                                    view.detail_tab = DetailTab::Request;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("netmon-detail-resp")
                            .ghost()
                            .xsmall()
                            .label("响应")
                            .on_click(move |_, _, cx| {
                                let _ = weak_tab2.update(cx, |view, cx| {
                                    view.detail_tab = DetailTab::Response;
                                    cx.notify();
                                });
                            }),
                    );

                // 内容（Body 优先展示；Headers 默认折叠，返工 R2）
                let (headers, body_text, body_note) = match detail_tab {
                    DetailTab::Request => (
                        &h.request_headers,
                        &h.request_body,
                        h.request_body_note.clone(),
                    ),
                    DetailTab::Response => (
                        &h.response_headers,
                        &h.response_body,
                        h.response_body_note.clone(),
                    ),
                };
                let headers_text = headers
                    .iter()
                    .map(|(n, v)| {
                        if crate::domain::net_capture::is_sensitive(n) {
                            format!("{n}: {v}（已脱敏）")
                        } else {
                            format!("{n}: {v}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                // Body 展示文本：JSON 自动美化（保序格式化；失败回退原文）；
                // 二进制/不可文本展示时用解码 note 如实说明（不伪装明文）
                let ct = header_get(headers, "content-type").unwrap_or("");
                let body_display = match body_text {
                    Some(text) => {
                        if ct.contains("json") || looks_like_json(text) {
                            format_json(text).unwrap_or_else(|| text.clone())
                        } else {
                            text.clone()
                        }
                    }
                    None => body_note
                        .clone()
                        .unwrap_or_else(|| "（无 Body）".to_string()),
                };
                // Body 区标签行：标题 + 解码说明（gzip/GBK/截断等如实标注）
                let body_label_row = h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new("Body")
                            .text_xs()
                            .text_color(muted_fg)
                            .font_semibold()
                            .flex_none(),
                    )
                    .when_some(body_note.clone(), |this, note| {
                        this.child(
                            Label::new(note)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                    });

                // 转 API 调试请求（返工 R6 第 5 点 + 阶段 1 反馈）：渲染期只做
                // 纯函数转换与克隆快照，点击回调里经 root.update 填入并跳页
                // （KI-011）。敏感头以捕获时保留的原值明文填入（仅内存，
                // 展示仍脱敏），拿不到原值才跳过并计数
                let (api_request, sensitive_filled, sensitive_missing) =
                    crate::domain::net_capture::http_capture_to_api_request(h);

                let weak_copy_body = weak.clone();
                let weak_to_api = weak.clone();
                let body_copy_text = body_display.clone();
                let content = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap_1()
                                    .p_2()
                                    // ---- Body（优先，占满剩余高度）----
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_1()
                                            .min_h(px(120.))
                                            .gap_1()
                                            .child(body_label_row)
                                            .child(
                                                div()
                                                    .w_full()
                                                    .flex_1()
                                                    .min_h(px(80.))
                                                    .p_2()
                                                    .rounded_md()
                                                    .bg(cx.theme().muted)
                                                    .overflow_y_scrollbar()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_family(mono_font.clone())
                                                            .child(body_display.clone()),
                                                    ),
                                            ),
                                    )
                                    // ---- Headers（默认折叠，返工 R2）----
                                    .child(
                                        h_flex()
                                            .id("netmon-detail-headers-toggle")
                                            .w_full()
                                            .py_1()
                                            .gap_1()
                                            .items_center()
                                            .cursor_pointer()
                                            .border_t_1()
                                            .border_color(border)
                                            .child(
                                                Icon::new(if headers_expanded {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                })
                                                .xsmall()
                                                .text_color(muted_fg),
                                            )
                                            .child(
                                                Label::new(format!(
                                                    "Headers（{}）",
                                                    headers.len()
                                                ))
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .font_semibold(),
                                            )
                                            .on_click(move |_, _, cx| {
                                                let _ = weak_headers.update(cx, |view, cx| {
                                                    view.headers_expanded = !view.headers_expanded;
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                    .when(headers_expanded, |this| {
                                        // 逐行渲染（返工 R6）：每行 name + value +
                                        // 单条复制按钮——原整块 mono 文本无法单独复制某条。
                                        // 敏感头存储即脱敏，行尾标注「已脱敏」不伪装明文。
                                        let tab_key = match detail_tab {
                                            DetailTab::Request => "req",
                                            DetailTab::Response => "resp",
                                        };
                                        this.child(
                                            v_flex()
                                                .w_full()
                                                .gap_0p5()
                                                .children(headers.iter().enumerate().map(
                                                    |(ix, (name, value))| {
                                                        let sensitive =
                                                            crate::domain::net_capture::is_sensitive(name);
                                                        let line = format!("{name}: {value}");
                                                        let line_for_copy = line.clone();
                                                        // 通知文案需 owned（闭包 'static，
                                                        // 不得捕获借用自 selected_record 的 &String）
                                                        let name_for_notify = name.clone();
                                                        h_flex()
                                                            .w_full()
                                                            .gap_1()
                                                            .items_start()
                                                            .child(
                                                                Label::new(name.clone())
                                                                    .text_xs()
                                                                    .text_color(muted_fg)
                                                                    .flex_none()
                                                                    .max_w(px(150.))
                                                                    .truncate(),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .text_xs()
                                                                    .font_family(mono_font.clone())
                                                                    .child(value.clone()),
                                                            )
                                                            .when(sensitive, |row| {
                                                                row.child(
                                                                    Label::new("已脱敏")
                                                                        .text_xs()
                                                                        .text_color(warning)
                                                                        .flex_none(),
                                                                )
                                                            })
                                                            .child(
                                                                Button::new(format!(
                                                                    "netmon-hdr-copy-{tab_key}-{ix}"
                                                                ))
                                                                .ghost()
                                                                .xsmall()
                                                                .icon(IconName::Copy)
                                                                .tooltip("复制此条 Header")
                                                                .on_click(move |_, window, cx| {
                                                                    cx.write_to_clipboard(
                                                                        gpui::ClipboardItem::new_string(
                                                                            line_for_copy.clone(),
                                                                        ),
                                                                    );
                                                                    crate::services::operation_log::notify_info(
                                                                        window,
                                                                        cx,
                                                                        format!("已复制 Header：{name_for_notify}"),
                                                                    );
                                                                }),
                                                            )
                                                            .into_any_element()
                                                    },
                                                )),
                                        )
                                    }),
                            ),
                    )
                    // 复制按钮组（返工 R6：Body + Headers 全部）
                    .child(
                        div()
                            .absolute()
                            .top_1()
                            .right_2()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        Button::new("netmon-detail-to-api")
                                            .ghost()
                                            .small()
                                            .icon(IconName::Send)
                                            .label("填入 API 调试")
                                            .tooltip("把此请求（方法/URL/Headers/Body）填入 API 调试页并跳转；Authorization/Cookie 等敏感头以捕获原值填入，可直接发送（列表展示仍脱敏）")
                                            .on_click(move |_, window, cx| {
                                                let req = api_request.clone();
                                                let filled = sensitive_filled;
                                                let missing = sensitive_missing;
                                                let root = weak_to_api.clone();
                                                // 经 Root 填入并跳页（KI-011：事件回调中 update root；
                                                // KI-029：不对本页实体用 update_in）
                                                let _ = root.update(cx, |view, cx| {
                                                    let _ = view.root.update(cx, |rt, cx| {
                                                        rt.fill_api_debug(req, window, cx);
                                                    });
                                                    if missing > 0 {
                                                        crate::services::operation_log::notify_warn(
                                                            window,
                                                            cx,
                                                            format!(
                                                                "已填入 API 调试；{missing} 个敏感头（Authorization/Cookie 等）无原值可还原（旧记录），请手动补全"
                                                            ),
                                                        );
                                                    } else if filled > 0 {
                                                        crate::services::operation_log::notify_info(
                                                            window,
                                                            cx,
                                                            format!(
                                                                "已填入 API 调试（含 {filled} 个敏感头原值，可直接发送）"
                                                            ),
                                                        );
                                                    } else {
                                                        crate::services::operation_log::notify_info(
                                                            window,
                                                            cx,
                                                            "已填入 API 调试",
                                                        );
                                                    }
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("netmon-detail-copy-headers")
                                            .ghost()
                                            .small()
                                            .icon(IconName::List)
                                            .label("复制 Headers")
                                            .tooltip("复制当前 Tab（请求/响应）的全部 Headers（敏感头已脱敏）")
                                            .on_click(move |_, window, cx| {
                                                cx.write_to_clipboard(
                                                    gpui::ClipboardItem::new_string(
                                                        headers_text.clone(),
                                                    ),
                                                );
                                                crate::services::operation_log::notify_info(
                                                    window,
                                                    cx,
                                                    "Headers 已复制（敏感头为脱敏值）",
                                                );
                                            }),
                                    )
                                    .child(
                                        Button::new("netmon-detail-copy")
                                            .ghost()
                                            .small()
                                            .icon(IconName::Copy)
                                            .tooltip("复制 Body 内容")
                                            .on_click(move |_, window, cx| {
                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                    body_copy_text.clone(),
                                                ));
                                                crate::services::operation_log::notify_info(
                                                    window,
                                                    cx,
                                                    "Body 已复制",
                                                );
                                                let _ = weak_copy_body.update(cx, |_view, _cx| {});
                                            }),
                                    ),
                            ),
                    );

                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(summary)
                    .child(tabs)
                    .child(content)
                    .into_any_element()
            }
            Some(CaptureRecord::Tls(t)) => {
                // TLS 元数据（未解密：只展示合法可获取信息，总指令 5.4）
                let rows: Vec<(String, String)> = vec![
                    ("目标".to_string(), t.target.clone()),
                    ("SNI".to_string(), t.sni.clone().unwrap_or_else(|| "—".into())),
                    (
                        "状态".to_string(),
                        t.decrypt.label().to_string(),
                    ),
                    (
                        "时长".to_string(),
                        format!("{} ms", t.duration_ms),
                    ),
                    (
                        "TLS 版本".to_string(),
                        t.tls_version.clone().unwrap_or_else(|| "—".into()),
                    ),
                    (
                        "证书主体".to_string(),
                        t.cert_subject.clone().unwrap_or_else(|| "—".into()),
                    ),
                    ("采集模式".to_string(), t.mode.label().to_string()),
                    (
                        "说明".to_string(),
                        t.note.clone().unwrap_or_else(|| "—".into()),
                    ),
                ];
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .child(
                        Label::new("TLS 隧道元数据（未解密）")
                            .text_sm()
                            .font_semibold(),
                    )
                    .child(
                        Label::new(
                            "客户端不信任代理 CA / Pinning / 非 HTTP 隧道时仅能获取以下信息；\
                             加密内容不会伪装成明文展示。",
                        )
                        .text_xs()
                        .text_color(muted_fg),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().gap_1().children(rows.into_iter().map(
                                |(k, v)| {
                                    h_flex()
                                        .w_full()
                                        .gap_2()
                                        .items_start()
                                        .child(
                                            Label::new(k)
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .w(px(80.))
                                                .flex_none(),
                                        )
                                        .child(
                                            Label::new(v)
                                                .text_xs()
                                                .flex_1()
                                                .min_w_0(),
                                        )
                                        .into_any_element()
                                },
                            ))),
                    )
                    .into_any_element()
            }
            Some(CaptureRecord::Mqtt(m)) => {
                // 按报文类型只列有意义的字段（返工 R3：PINGREQ/PINGRESP 等
                // 本无 Topic/QoS/ClientID，整排「—」与「✗/✗」是误导）
                let rows = mqtt_detail_rows(m);
                let payload_raw = m.payload.clone().unwrap_or_else(|| "（无 Payload）".into());
                let payload_display = if m.payload_is_text {
                    format_json(&payload_raw).unwrap_or_else(|| payload_raw.clone())
                } else {
                    payload_raw.clone()
                };
                let payload_len = m.payload.as_ref().map(|p| p.len()).unwrap_or(0);

                // 复制内容：报文全文（字段 + Payload）
                // 复制内容：报文全文（类型+方向 抬头，其余字段来自 rows——
                // 不在这里重复 Broker，mqtt_detail_rows 已含，否则复制出现两行）
                let mut copy_text = format!(
                    "{} {}\n",
                    m.packet_type.label(),
                    if m.outgoing { "发送 →" } else { "接收 ←" },
                );
                for (k, v) in &rows {
                    copy_text.push_str(&format!("{k}: {v}\n"));
                }
                if m.payload.is_some() {
                    copy_text.push_str(&format!("\nPayload:\n{payload_raw}"));
                }

                let weak_copy = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    // ---- 概要（类型 + 方向，大字）----
                    .child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .child(
                                Label::new(m.packet_type.label())
                                    .text_sm()
                                    .font_semibold(),
                            )
                            .child(
                                Label::new(if m.outgoing {
                                    "发送 →".to_string()
                                } else {
                                    "接收 ←".to_string()
                                })
                                .text_xs()
                                .text_color(muted_fg),
                            ),
                    )
                    // ---- Payload 优先大区（返工 R3：用户最关心）----
                    .child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .gap_2()
                            .items_center()
                            .child(
                                Label::new(if payload_len > 0 {
                                    format!("Payload（{payload_len} 字节）")
                                } else {
                                    "Payload".to_string()
                                })
                                .text_xs()
                                .text_color(muted_fg)
                                .font_semibold()
                                .flex_none(),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("netmon-mqtt-copy-payload")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .flex_none()
                                    .tooltip("复制 Payload")
                                    .on_click({
                                        let payload_raw = payload_raw.clone();
                                        move |_, window, cx| {
                                            cx.write_to_clipboard(
                                                gpui::ClipboardItem::new_string(payload_raw.clone()),
                                            );
                                            crate::services::operation_log::notify_info(
                                                window,
                                                cx,
                                                "Payload 已复制",
                                            );
                                        }
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex_1()
                            .min_h(px(120.))
                            .mx_2()
                            .mb_1()
                            .p_2()
                            .rounded_md()
                            .bg(cx.theme().muted)
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .font_family(mono_font.clone())
                                    .child(payload_display),
                            ),
                    )
                    // ---- 字段表（按类型过滤后；整块可滚动）----
                    .child(
                        div()
                            .w_full()
                            .max_h(px(220.))
                            .px_2()
                            .pb_1()
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().gap_1().children(rows.into_iter().map(
                                |(k, v)| {
                                    h_flex()
                                        .w_full()
                                        .gap_2()
                                        .items_start()
                                        .child(
                                            Label::new(k)
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .w(px(80.))
                                                .flex_none(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .font_family(mono_font.clone())
                                                .child(v),
                                        )
                                        .into_any_element()
                                },
                            ))),
                    )
                    // ---- 右上角：复制整条报文 ----
                    .child(
                        div().absolute().top_1().right_2().child(
                            Button::new("netmon-mqtt-copy-all")
                                .ghost()
                                .small()
                                .icon(IconName::Copy)
                                .tooltip("复制整条报文（字段 + Payload）")
                                .on_click(move |_, window, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copy_text.clone(),
                                    ));
                                    crate::services::operation_log::notify_info(
                                        window,
                                        cx,
                                        "MQTT 报文已复制",
                                    );
                                    let _ = weak_copy.update(cx, |_view, _cx| {});
                                }),
                        ),
                    )
                    .into_any_element()
            }
            None => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap_1()
                .child(Icon::new(IconName::FileText).large().text_color(muted_fg))
                .child(
                    Label::new("点击左侧记录查看详情")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element(),
        };

        v_flex()
            .w(px(420.))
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
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::FileText).small().text_color(muted_fg))
                    .child(
                        Label::new("详情")
                            .text_xs()
                            .text_color(muted_fg),
                    ),
            )
            .child(body)
            .into_any_element()
    }
}

/// 粗判 JSON（美化尝试前置过滤，避免对大文本白跑解析）。
fn looks_like_json(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('{') || t.starts_with('[')
}

/// 导出/CA 对话框回退目录（下载 → 文档 → 当前目录）。
pub fn default_start_dir() -> std::path::PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| {
            dirs.download_dir()
                .or_else(|| dirs.document_dir())
                .map(|p| p.to_path_buf())
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::{col_width_from_drag, mqtt_detail_rows, ColWidths};
    use crate::domain::net_capture::{CaptureMode, MqttCapture, MqttPacketType};

    #[test]
    #[allow(non_snake_case)]
    fn 列宽拖拽_绝对起点补算与钳制() {
        // 模拟 handle 原点 x=400、光标在 handle 内偏移 2px → 绝对起点 402。
        // 旧实现误把相对偏移 2 当绝对起点：首次 move（鼠标 442）算出
        // 96 + (442 - 2) = 536 → 立刻被钳到上限 300，表现为一跳到位拖不动。
        let start_x = 400.0 + 2.0;
        // 右移 40px：96 + 40 = 136，正常跟随
        assert!((col_width_from_drag(96.0, start_x, 442.0) - 136.0).abs() < 0.01);
        // 左移 40px：96 - 40 = 56（低于下限时由 clamped 收敛到 60）
        assert!((col_width_from_drag(96.0, start_x, 362.0) - 56.0).abs() < 0.01);
        let mut cw = ColWidths {
            method: col_width_from_drag(96.0, start_x, 362.0),
            ..ColWidths::default()
        };
        assert_eq!(cw.clamped().method, 60.0);
        // 大幅右移由 clamped 收敛到 300
        cw.method = col_width_from_drag(96.0, start_x, 1000.0);
        assert_eq!(cw.clamped().method, 300.0);
        // 耗时/大小列同样按增量计算并钳制
        cw.duration = col_width_from_drag(64.0, start_x, 402.0 + 200.0);
        cw.size = col_width_from_drag(72.0, start_x, 402.0 - 200.0);
        let clamped = cw.clamped();
        assert_eq!(clamped.duration, 160.0);
        assert_eq!(clamped.size, 56.0);
    }

    fn mqtt(packet_type: MqttPacketType, topic: Option<&str>, qos: Option<u8>, retain: bool, dup: bool, client_id: Option<&str>, note: &str) -> MqttCapture {
        MqttCapture {
            timestamp_unix: 1,
            broker: "172.16.13.28:1883".to_string(),
            client_id: client_id.map(|s| s.to_string()),
            outgoing: true,
            packet_type,
            topic: topic.map(|s| s.to_string()),
            qos,
            retain,
            dup,
            payload: None,
            payload_is_text: true,
            mode: CaptureMode::Tcpdump,
            status_note: note.to_string(),
        }
    }

    fn has_key(rows: &[(String, String)], key: &str) -> bool {
        rows.iter().any(|(k, _)| k == key)
    }

    #[test]
    fn mqtt详情_pingreq无topic_qos() {
        // 返工 R3 核心：心跳报文不该显示 Topic/QoS/Retain/DUP（整排 —/✗✗ 误导）
        let rows = mqtt_detail_rows(&mqtt(MqttPacketType::Pingreq, None, None, false, false, None, ""));
        assert!(has_key(&rows, "Broker"), "Broker 恒在");
        assert!(!has_key(&rows, "Topic"), "PINGREQ 无 Topic");
        assert!(!has_key(&rows, "QoS"), "PINGREQ 无 QoS");
        assert!(!has_key(&rows, "Retain") && !has_key(&rows, "DUP"));
        assert!(!has_key(&rows, "Client ID"), "非 CONNECT 不显示推断的 ClientID");
    }

    #[test]
    fn mqtt详情_publish完整字段() {
        let rows = mqtt_detail_rows(&mqtt(
            MqttPacketType::Publish,
            Some("device/x/set"),
            Some(1),
            true,
            false,
            None,
            "",
        ));
        assert!(has_key(&rows, "Topic"));
        assert!(has_key(&rows, "QoS"));
        assert!(has_key(&rows, "Retain"), "retain=true 应列");
        assert!(!has_key(&rows, "DUP"), "dup=false 不列（✗ 无信息量）");
    }

    #[test]
    fn mqtt详情_connect显示clientid() {
        let rows = mqtt_detail_rows(&mqtt(
            MqttPacketType::Connect,
            None,
            None,
            false,
            false,
            Some("TH-3100R"),
            "协议 MQTT v4 ｜ keepalive 10s",
        ));
        assert!(has_key(&rows, "Client ID"), "CONNECT 应显示 ClientID");
        assert!(rows.iter().any(|(k, v)| k == "Client ID" && v == "TH-3100R"));
        assert!(has_key(&rows, "说明"), "status_note 进「说明」行");
    }

    #[test]
    fn mqtt详情_connack无topic有说明() {
        let rows = mqtt_detail_rows(&mqtt(
            MqttPacketType::Connack,
            None,
            None,
            false,
            false,
            None,
            "返回码 0（连接已接受）",
        ));
        assert!(!has_key(&rows, "Topic"));
        assert!(rows.iter().any(|(k, v)| k == "说明" && v.contains("连接已接受")));
    }
}
