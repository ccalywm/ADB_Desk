// 根视图：持有全局应用状态，组合顶部工具栏、左侧导航、中间内容区与底部面板。
// 第二阶段起持有 DeviceService（设备发现与状态管理的唯一来源）。
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, IntoElement,
    ParentElement as _, Render, SharedString, Subscription, Styled as _, Window, div, px, rgb,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::{AppConfig, ThemeModeChoice, WindowBoundsConfig};
use crate::services::adb::locator::parse_adb_version;
use crate::services::adb::{AdbLocator, AdbService};
use crate::services::app_service::ApkManagerService;
use crate::services::device_service::{DeviceService, DeviceServiceEvent};
use crate::services::file_service::FileManagerService;
use crate::services::logcat_service::LogcatService;
use crate::services::operation_log::{OperationLog, OperationLogGlobal};
use crate::services::transfer::TransferCenter;
use crate::ui::pages::{self, ModulePage, PageContext, RootSnapshot};
use crate::ui::{bottom_panel, sidebar, theme, title_bar};

/// 单个 ADB 候选的展示信息（设置页用）。
#[derive(Debug, Clone)]
pub struct AdbCandidateInfo {
    pub path: String,
    pub version: Option<String>,
    pub source: String,
}

/// ADB 检测结果的展示快照（设置页/设备页用）。
#[derive(Debug, Clone, Default)]
pub struct AdbInfo {
    /// 当前选定的 adb 路径
    pub path: Option<String>,
    /// 选定 adb 的版本
    pub version: Option<String>,
    /// 全部候选（含版本探测结果）
    pub candidates: Vec<AdbCandidateInfo>,
    /// 检测到的版本冲突（KI-002：本机可能存在多个 adb）
    pub conflict: Option<(String, String)>,
    /// 用户手动指定的路径探测失败、已回退自动检测（返工 R6：原来静默回退，
    /// 用户点「应用」后看不到任何反馈，误以为按钮无效）
    pub manual_rejected: Option<String>,
}

/// 单个 scrcpy 候选的展示信息（设置页用，第八阶段）。
#[derive(Debug, Clone)]
pub struct ScrcpyCandidateInfo {
    pub path: String,
    pub version: Option<String>,
    pub source: String,
}

/// scrcpy 检测结果的展示快照（设置页用）。
#[derive(Debug, Clone, Default)]
pub struct ScrcpyInfo {
    /// 当前选定的 scrcpy 路径
    pub path: Option<String>,
    /// 选定 scrcpy 的版本
    pub version: Option<String>,
    /// 全部候选（含版本探测结果）
    pub candidates: Vec<ScrcpyCandidateInfo>,
    /// 用户手动指定的路径探测失败、已回退自动检测（返工 R6，同 AdbInfo）
    pub manual_rejected: Option<String>,
}

/// 应用根状态。UI 状态集中于此，避免各页面互相持有。
pub struct Root {
    /// 应用配置（退出时持久化窗口位置等）。
    config: AppConfig,
    /// 当前激活的模块页面。
    active_module: ModulePage,
    /// 左侧导航栏是否折叠（仅图标模式）。
    sidebar_collapsed: bool,
    /// 底部面板是否展开。
    bottom_panel_open: bool,
    /// 底部面板当前选中的标签页索引。
    bottom_panel_tab: usize,
    /// 底部面板高度（px，顶部拖拽条可调，持久化到配置）。
    bottom_panel_height: f32,
    /// 后台任务演示状态（验证 UI 不被耗时任务阻塞）。
    demo_state: SharedString,
    /// 持有窗口句柄，用于退出时保存窗口位置。
    window_handle: Option<AnyWindowHandle>,
    /// 设备服务：设备发现与状态管理唯一来源。
    device_service: Entity<DeviceService>,
    /// ADB 服务（无状态 Clone 共享 adb 路径）。投屏页宫格多设备 screencap
    /// 直接用之（不经 ScreenCaptureService——后者 latest_screenshot 只存
    /// 一份且绑定单 serial，宫格需按 serial 并发，返工 R6 阶段 2）。
    adb: AdbService,
    /// 文件服务（阶段三）：设备端/本地文件操作。
    file_service: FileManagerService,
    /// 传输任务中心（长驻：切走页面后传输继续）。
    transfer_center: Entity<TransferCenter>,
    /// 文件管理器页面实体（首次进入文件管理页时在 set_module 中懒创建）。
    file_browser: Option<Entity<crate::ui::pages::file_manager::FileBrowser>>,
    /// Logcat 会话服务（阶段四，长驻：进程生命周期由服务管理）。
    logcat_service: Entity<LogcatService>,
    /// Logcat 页面实体（首次进入 Logcat 页时在 set_module 中懒创建）。
    logcat_view: Option<Entity<crate::ui::pages::logcat::LogcatView>>,
    /// APK 管理服务（阶段五，无状态 Clone 共享 adb 路径）。
    app_service: ApkManagerService,
    /// 应用管理页面实体（首次进入应用管理页时在 set_module 中懒创建）。
    apps_view: Option<Entity<crate::ui::pages::apps::AppsView>>,
    /// 设备信息采集服务（阶段六，无状态 Clone 共享 adb 路径）。
    device_info_service: crate::services::device_info_service::DeviceInfoService,
    /// 设备快捷控制服务（返工 R5，D-040，无状态 Clone；快捷操作页与
    /// 设备信息页亮度/音量卡片共用）。
    device_control_service: crate::services::device_control::DeviceControlService,
    /// 快捷操作页面实体（首次进入时在 set_module 中懒创建）。
    quick_actions_view: Option<Entity<crate::ui::pages::quick_actions::QuickActionsView>>,
    /// 设备发现页面实体（第十三阶段 N1，模块 M；首次进入时在 set_module 中懒创建）。
    device_discovery_view:
        Option<Entity<crate::ui::pages::device_discovery::DeviceDiscoveryView>>,
    /// 设备管理页无线连接 IP/端口输入框（长驻实体：跨模块切换保留内容，
    /// 订阅回车触发连接；用户反馈修正）。
    devices_ip_input: Entity<InputState>,
    devices_port_input: Entity<InputState>,
    /// 设备信息页面实体（首次进入设备信息页时在 set_module 中懒创建）。
    device_info_view: Option<Entity<crate::ui::pages::device_info::DeviceInfoView>>,
    /// ADB 终端命令服务（阶段六，无状态 Clone 共享 adb 路径）。
    command_service: crate::services::command_service::CommandService,
    /// ADB 终端页面实体（首次进入终端页时在 set_module 中懒创建）。
    terminal_view: Option<Entity<crate::ui::pages::terminal::TerminalView>>,
    /// 截图录屏服务（阶段七，长驻实体：录屏跨页面继续，与传输任务同语义；
    /// 返工 R6 阶段 2 起 UI 并入 scrcpy 投屏页，服务保留）。
    screen_capture_service: Entity<crate::services::screen_capture_service::ScreenCaptureService>,
    /// scrcpy 投屏服务（阶段八，长驻实体：投屏会话跨页面存活）。
    scrcpy_service: Entity<crate::services::scrcpy_service::ScrcpyService>,
    /// scrcpy 投屏页面实体（首次进入投屏页时在 set_module 中懒创建）。
    scrcpy_view: Option<Entity<crate::ui::pages::scrcpy::ScrcpyView>>,
    /// scrcpy 检测结果快照（设置页展示）。
    scrcpy_info: ScrcpyInfo,
    /// API 调试服务（阶段十，长驻实体：历史/收藏/环境/Cookie 跨页面保留）。
    api_debug_service: Entity<crate::services::api_debug_service::ApiDebugService>,
    /// API 调试页面实体（首次进入 API 调试页时在 set_module 中懒创建）。
    api_debug_view: Option<Entity<crate::ui::pages::api_debug::ApiDebugView>>,
    /// 网络监控服务（阶段十一，长驻实体：代理与记录跨页面存活）。
    network_monitor_service:
        Entity<crate::services::network_monitor_service::NetworkMonitorService>,
    /// 网络监控页面实体（首次进入网络监控页时在 set_module 中懒创建）。
    network_monitor_view:
        Option<Entity<crate::ui::pages::network_monitor::NetworkMonitorView>>,
    /// 操作日志实体（长驻；同时注册为 Global 供各页面写入，底部面板「操作事件」渲染）。
    operation_log: Entity<OperationLog>,
    /// 自绘目录选择器浮层（Some = 打开中；整改 #6/#8：不用系统对话框）。
    /// 应用管理导出与设置页共用，经 open_dir_picker 以回调方式接入。
    dir_picker: Option<Entity<crate::ui::dir_picker::DirPickerView>>,
    /// ADB 检测结果快照（UI 展示用）。
    adb_info: AdbInfo,
    /// 事件订阅（持有防止提前释放，字段本身不读取）。
    _subscriptions: Vec<Subscription>,
}

impl Root {
    /// 创建根视图：初始化设备服务并启动 ADB 检测（异步，不阻塞窗口显示）。
    /// `window` 用于创建长驻输入框实体（设备管理页无线连接 IP/端口）。
    pub fn new(config: AppConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let adb = AdbService::new(cx.background_executor().clone());
        let device_service = cx.new(|_| DeviceService::new(adb.clone()));
        let file_service = FileManagerService::new(adb.clone());
        let file_service_for_center = FileManagerService::new(adb.clone());
        let transfer_center = cx.new(|_| TransferCenter::new(file_service_for_center));
        // Logcat 服务长驻（进程句柄由服务持有，Drop/停止即 kill，约束 3.4-5）；
        // 缓存容量来自配置（约束 3.2-5，服务内部再钳制到 1k~1M）。
        let logcat_capacity = config.logcat_buffer_capacity;
        let logcat_service =
            cx.new(|_| LogcatService::new(adb.clone(), logcat_capacity));
        // APK 管理服务（阶段五，无状态 Clone，共享 adb 路径）。
        let app_service = ApkManagerService::new(adb.clone());
        // 设备信息采集服务 + 终端命令服务（阶段六，无状态 Clone，共享 adb 路径）。
        let device_info_service =
            crate::services::device_info_service::DeviceInfoService::new(adb.clone());
        // 设备快捷控制服务（返工 R5，D-040，无状态 Clone；快捷操作页与
        // 设备信息页亮度/音量卡片共用）
        let device_control_service =
            crate::services::device_control::DeviceControlService::new(adb.clone());
        let command_service = crate::services::command_service::CommandService::new(adb.clone());
        // 截图录屏服务（阶段七，长驻实体：录屏进程生命周期由服务管理，
        // 跨页面切换继续，与传输任务同语义；Drop 即 kill，约束 3.4-5）。
        let screen_capture_service = cx.new(|_| {
            crate::services::screen_capture_service::ScreenCaptureService::new(adb.clone())
        });
        // scrcpy 投屏服务（阶段八，长驻实体：多设备会话管理；Drop 即 kill）。
        let scrcpy_service = cx.new(|_| crate::services::scrcpy_service::ScrcpyService::new());
        // API 调试服务（阶段十，长驻实体：历史/收藏/环境/Cookie 持久化跨页面保留）。
        let api_debug_service = cx.new(|_| crate::services::api_debug_service::ApiDebugService::new());
        // 网络监控服务（阶段十一，长驻实体：代理/CA/记录跨页面存活；Drop 停代理）。
        let network_monitor_service = cx.new(|_| {
            crate::services::network_monitor_service::NetworkMonitorService::new(adb.clone())
        });
        // 操作日志（整改 #2/#3）：长驻实体 + Global 注册，
        // 各页面经 operation_log::notify_* 封装"弹通知 + 记日志"。
        let operation_log = cx.new(|_| OperationLog::new());
        cx.set_global(OperationLogGlobal {
            entity: operation_log.clone(),
        });
        // 日志变化 → 刷新底部面板「操作事件」Tab
        let oplog_sub = cx.observe(&operation_log, |_, _, cx| cx.notify());

        // 设备服务 notify → 刷新界面（数据到达驱动，无轮询）。
        // observe 回调处于事件上下文（非渲染期），可安全 update 子实体：
        // 目标设备变化时同步给已懒创建的文件管理器/Logcat/应用管理页（KI-012）。
        let observe_sub = cx.observe(&device_service, |root, _device_service, cx| {
            let serial = root.selected_device_serial(cx);
            if let Some(browser) = &root.file_browser {
                browser.update(cx, |browser, cx| browser.sync(serial.clone(), cx));
            }
            // Logcat 跟随全局设备切换：运行中会杀旧进程、清缓存、按新设备重启（会话隔离）
            if let Some(view) = &root.logcat_view {
                view.update(cx, |view, cx| view.sync_serial(serial.clone(), cx));
            }
            // 应用管理跟随全局设备切换：重新加载应用列表
            if let Some(view) = &root.apps_view {
                view.update(cx, |view, cx| view.sync(serial.clone(), cx));
            }
            // 设备信息跟随全局设备切换：静态缓存作废并重新采集
            if let Some(view) = &root.device_info_view {
                view.update(cx, |view, cx| view.sync(serial.clone(), cx));
            }
            // 快捷操作跟随全局设备切换（返回桌面/音量/亮度等目标设备）
            if let Some(view) = &root.quick_actions_view {
                view.update(cx, |view, cx| view.sync_serial(serial.clone(), cx));
            }
            // 终端跟随全局设备切换与导出目录变化（${device_serial} 变量取值）
            if let Some(view) = &root.terminal_view {
                let export_dir = root.config.export_dir.clone();
                view.update(cx, |view, _| view.sync(serial.clone(), export_dir.clone()));
            }
            // scrcpy 投屏页跟随全局设备切换（含截图录屏能力，返工 R6 阶段 2）
            if let Some(view) = &root.scrcpy_view {
                let export_dir = root.config.export_dir.clone();
                view.update(cx, |view, cx| view.sync(serial.clone(), export_dir, cx));
            }
            // 网络监控页跟随全局设备切换（阶段十一）
            if let Some(view) = &root.network_monitor_view {
                let export_dir = root.config.export_dir.clone();
                view.update(cx, |view, cx| view.sync(serial.clone(), export_dir, cx));
            }
            // 网络监控断开联动（阶段十一）：被监控设备离线即停止监控
            // （恢复设备代理设置由 stop 内部异步执行）
            {
                let devices = root.device_service.read(cx).devices();
                let monitoring_offline = root
                    .network_monitor_service
                    .read(cx)
                    .monitoring_serial()
                    .map(|serial| {
                        !devices.iter().any(|d| {
                            d.serial == serial
                                && matches!(
                                    d.state,
                                    crate::domain::device::DeviceState::Online
                                )
                        })
                    })
                    .unwrap_or(false);
                if monitoring_offline {
                    if let Some(serial) = root
                        .network_monitor_service
                        .read(cx)
                        .monitoring_serial()
                        .map(|s| s.to_string())
                    {
                        root.network_monitor_service
                            .update(cx, |svc, cx| svc.on_device_disconnected(&serial, cx));
                    }
                }
            }
            // scrcpy 会话断开联动清理（第八阶段）：活跃会话的设备不再在线
            // 即 kill 兜底（scrcpy 进程通常随设备断开自行退出，此处防孤儿）
            {
                let devices = root.device_service.read(cx).devices().to_vec();
                root.scrcpy_service.update(cx, |svc, cx| {
                    let offline: Vec<String> = svc
                        .sessions()
                        .iter()
                        .map(|(serial, _, _)| serial.to_string())
                        .filter(|serial| {
                            !devices.iter().any(|d| {
                                &d.serial == serial
                                    && matches!(
                                        d.state,
                                        crate::domain::device::DeviceState::Online
                                    )
                            })
                        })
                        .collect();
                    for serial in offline {
                        svc.on_device_disconnected(&serial, cx);
                    }
                });
            }
            cx.notify();
        });
        let event_sub =
            cx.subscribe(&device_service, |_, _, _event: &DeviceServiceEvent, cx| {
                cx.notify();
            });
        // 传输任务变化 → 刷新底部面板任务页
        let transfer_sub = cx.observe(&transfer_center, |_, _, cx| cx.notify());
        // 新传输任务创建（上传/下载/导出 APK）→ 自动展开底部面板并跳到「任务进度」Tab。
        // 用户只要有任务在跑就应该立刻看到进度，不需要自己去找面板（整改③）。
        let transfer_event_sub = cx.subscribe(
            &transfer_center,
            |root, _, event: &crate::services::transfer::TransferEvent, cx| {
                if matches!(event, crate::services::transfer::TransferEvent::TaskCreated) {
                    root.reveal_task_panel(cx);
                }
            },
        );

        // 设备管理页无线连接输入框（长驻实体）：跨模块切换保留内容，
        // 创建时按配置上次输入回填（用户反馈：连接失败后切模块再回来 IP 丢失）。
        // 订阅两个输入框的回车事件触发连接（与「连接」按钮共用同一逻辑）。
        let saved_ip = config.wireless_connect_ip.clone();
        let saved_port = if config.wireless_connect_port.is_empty() {
            "5555".to_string()
        } else {
            config.wireless_connect_port.clone()
        };
        let devices_ip_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("设备 IP，如 192.168.1.100");
            if !saved_ip.is_empty() {
                // set_value 单行输入光标落在末尾（default_value 会停在最左）
                state.set_value(saved_ip, window, cx);
            }
            state
        });
        let devices_port_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("5555");
            state.set_value(saved_port, window, cx);
            state
        });
        let ip_for_enter = devices_ip_input.clone();
        let port_for_enter = devices_port_input.clone();
        let enter_ip_sub = cx.subscribe_in(
            &devices_ip_input,
            window,
            move |root: &mut Self, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    root.trigger_wireless_connect(
                        ip_for_enter.clone(),
                        port_for_enter.clone(),
                        window,
                        cx,
                    );
                }
            },
        );
        let ip_for_enter_port = devices_ip_input.clone();
        let port_for_enter_port = devices_port_input.clone();
        let enter_port_sub = cx.subscribe_in(
            &devices_port_input,
            window,
            move |root: &mut Self, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    root.trigger_wireless_connect(
                        ip_for_enter_port.clone(),
                        port_for_enter_port.clone(),
                        window,
                        cx,
                    );
                }
            },
        );

        let mut root = Self {
            sidebar_collapsed: config.sidebar_collapsed,
            bottom_panel_open: config.bottom_panel_open,
            bottom_panel_height: config.bottom_panel_height.clamp(120.0, 600.0),
            config,
            active_module: ModulePage::default(),
            bottom_panel_tab: 0,
            demo_state: "空闲".into(),
            window_handle: None,
            device_service,
            adb: adb.clone(),
            file_service,
            transfer_center,
            file_browser: None,
            logcat_service,
            logcat_view: None,
            app_service,
            apps_view: None,
            device_info_service,
            device_control_service,
            quick_actions_view: None,
            device_discovery_view: None,
            devices_ip_input,
            devices_port_input,
            device_info_view: None,
            command_service,
            terminal_view: None,
            screen_capture_service,
            scrcpy_service,
            scrcpy_view: None,
            scrcpy_info: ScrcpyInfo::default(),
            api_debug_service,
            api_debug_view: None,
            network_monitor_service,
            network_monitor_view: None,
            operation_log,
            dir_picker: None,
            adb_info: AdbInfo::default(),
            _subscriptions: vec![
                observe_sub,
                event_sub,
                transfer_sub,
                transfer_event_sub,
                oplog_sub,
                enter_ip_sub,
                enter_port_sub,
            ],
        };
        root.start_adb_detection(cx);
        root.start_scrcpy_detection(cx);
        root
    }

    /// 打开自绘目录选择器浮层（整改 #6/#8：不用系统对话框）。
    /// on_done 回调收到 Some((目录, 是否记住), window) 或 None（取消）。
    /// 应用管理导出与设置页共用本入口。
    pub fn open_dir_picker(
        &mut self,
        title: SharedString,
        on_done: crate::ui::dir_picker::DirPickerCallback,
        cx: &mut Context<Self>,
    ) {
        let root = cx.weak_entity();
        let picker = cx.new(|_| {
            crate::ui::dir_picker::DirPickerView::new(root, None, true, title, on_done)
        });
        self.dir_picker = Some(picker);
        cx.notify();
    }

    /// 打开自绘**文件**选择器浮层（返工 R6：设置页选 adb/scrcpy 可执行文件）。
    /// `allowed_names` 为允许的文件名精确匹配列表（大小写不敏感）；
    /// `start` 为起始浏览目录（传当前配置路径的父目录更顺手）。
    pub fn open_file_picker(
        &mut self,
        title: SharedString,
        start: Option<PathBuf>,
        allowed_names: Vec<String>,
        on_done: crate::ui::dir_picker::DirPickerCallback,
        cx: &mut Context<Self>,
    ) {
        let root = cx.weak_entity();
        let picker = cx.new(|_| {
            crate::ui::dir_picker::DirPickerView::new_file(
                root,
                start,
                allowed_names,
                title,
                on_done,
            )
        });
        self.dir_picker = Some(picker);
        cx.notify();
    }

    /// 关闭目录选择器浮层（DirPickerView 确认/取消后回调）。
    pub fn close_dir_picker(&mut self, cx: &mut Context<Self>) {
        self.dir_picker = None;
        cx.notify();
    }

    /// 文件服务（供页面构建使用）。
    #[allow(dead_code)]
    pub fn file_manager_service(&self) -> FileManagerService {
        self.file_service.clone()
    }

    /// 传输任务中心（供底部面板任务页渲染）。
    #[allow(dead_code)]
    pub fn transfer_center(&self) -> Entity<TransferCenter> {
        self.transfer_center.clone()
    }

    /// 对指定设备启动投屏（返工 R6：设备管理页卡片「投屏」按钮）。
    /// 用当前 scrcpy 参数配置；scrcpy 未检测到时服务内部给中文提示。
    /// 成功后跳到投屏页展示会话。
    pub fn start_mirroring_device(
        &mut self,
        serial: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scrcpy_service.read(cx).is_mirroring(&serial) {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                format!("{serial} 已在投屏中"),
            );
            return;
        }
        // 组投屏参数（与 scrcpy 页 start_mirroring 同构：配置字段逐个映射，
        // 录屏开启时落地 export_dir 或回退下载目录）
        let cfg = &self.config.scrcpy;
        let export_dir = self.config.export_dir.clone();
        let record_path = if cfg.record {
            let dir = export_dir
                .as_ref()
                .map(std::path::PathBuf::from)
                .unwrap_or_else(crate::ui::pages::scrcpy::default_start_dir);
            let now_secs = crate::domain::net_capture::now_unix_secs();
            Some(
                dir.join(crate::domain::capture::recording_file_name(&serial, now_secs))
                    .to_string_lossy()
                    .to_string(),
            )
        } else {
            None
        };
        let params = crate::domain::scrcpy::ScrcpyParams {
            max_size: cfg.max_size,
            bit_rate_mbps: cfg.bit_rate_mbps,
            max_fps: cfg.max_fps,
            no_control: cfg.no_control,
            no_audio: cfg.no_audio,
            record_path,
        };
        let summary = crate::domain::scrcpy::params_summary(&params);
        self.scrcpy_service.update(cx, |svc, cx| {
            svc.start(serial.clone(), params, cx);
        });
        crate::services::operation_log::notify_info(
            window,
            cx,
            format!("启动投屏：{serial}（{summary}）"),
        );
        self.set_module(ModulePage::Scrcpy, window, cx);
    }

    /// 设备管理页快捷操作：返回桌面（HOME 键，返工 R6）。
    pub fn device_quick_home(&mut self, serial: String, cx: &mut Context<Self>) {
        let control = self.device_control_service.clone();
        cx.spawn(async move |this, cx| {
            let result = control
                .keyevent(&serial, crate::domain::device_control::keyevent::HOME)
                .await;
            let _ = this.update_in(cx, |_root, window, cx| match result {
                Ok(()) => crate::services::operation_log::notify_info(
                    window,
                    cx,
                    format!("已发送返回桌面（{serial}）"),
                ),
                Err(err) => crate::services::operation_log::notify_error(
                    window,
                    cx,
                    format!("返回桌面失败：{err}"),
                ),
            });
        })
        .detach();
    }

    /// 设备管理页快捷操作：关闭当前前台应用（返工 R6）。
    pub fn device_quick_stop_foreground(
        &mut self,
        serial: String,
        cx: &mut Context<Self>,
    ) {
        let control = self.device_control_service.clone();
        cx.spawn(async move |this, cx| {
            let result = control.stop_foreground_app(&serial).await;
            let _ = this.update_in(cx, |_root, window, cx| match result {
                Ok(package) => crate::services::operation_log::notify_success(
                    window,
                    cx,
                    format!("已关闭前台应用：{package}（{serial}）"),
                ),
                Err(err) => crate::services::operation_log::notify_warn(
                    window,
                    cx,
                    format!("关闭前台应用未执行：{err}"),
                ),
            });
        })
        .detach();
    }

    /// 设备管理页快捷操作：重启/关机（UI 已二次确认，返工 R6）。
    pub fn device_quick_power(
        &mut self,
        serial: String,
        reboot: bool,
        cx: &mut Context<Self>,
    ) {
        let control = self.device_control_service.clone();
        cx.spawn(async move |this, cx| {
            let result = if reboot {
                control.reboot(&serial).await
            } else {
                control.shutdown(&serial).await
            };
            let _ = this.update_in(cx, |_root, window, cx| match result {
                Ok(()) => crate::services::operation_log::notify_success(
                    window,
                    cx,
                    format!(
                        "{}命令已发送：{serial}",
                        if reboot { "重启" } else { "关机" }
                    ),
                ),
                Err(err) => crate::services::operation_log::notify_error(
                    window,
                    cx,
                    format!("{}失败：{err}", if reboot { "重启" } else { "关机" }),
                ),
            });
        })
        .detach();
    }

    /// 全局当前设备序列号：优先用户显式选择的（且仍在线）；否则回退第一台在线设备。
    /// 文件管理/Logcat 等模块共用（用户在顶栏下拉切换）。
    pub fn selected_device_serial(&self, cx: &App) -> Option<String> {
        let devices = self.device_service.read(cx).devices();
        // 用户选择的设备仍在线 → 用它
        if let Some(selected) = &self.config.selected_device {
            if devices.iter().any(|d| {
                &d.serial == selected
                    && matches!(d.state, crate::domain::device::DeviceState::Online)
            }) {
                return Some(selected.clone());
            }
        }
        // 回退：第一台在线设备
        devices
            .iter()
            .find(|d| matches!(d.state, crate::domain::device::DeviceState::Online))
            .map(|d| d.serial.clone())
    }

    /// 切换全局当前设备（顶栏下拉选择；持久化并同步到文件管理/Logcat/应用管理页）。
    pub fn select_device(&mut self, serial: String, cx: &mut Context<Self>) {
        self.config.selected_device = Some(serial.clone());
        self.config.save();
        tracing::info!("切换当前设备：{serial}");
        if let Some(browser) = &self.file_browser {
            browser.update(cx, |browser, cx| browser.sync(Some(serial.clone()), cx));
        }
        if let Some(view) = &self.logcat_view {
            view.update(cx, |view, cx| view.sync_serial(Some(serial.clone()), cx));
        }
        if let Some(view) = &self.apps_view {
            view.update(cx, |view, cx| view.sync(Some(serial.clone()), cx));
        }
        // 返工 F3（用户报告：信息页切设备不刷新）——select_device 是手动切换
        // 的唯一入口（observe 只覆盖设备插拔），必须同样同步信息页与终端页
        if let Some(view) = &self.device_info_view {
            view.update(cx, |view, cx| view.sync(Some(serial.clone()), cx));
        }
        // 快捷操作页跟随全局设备切换
        if let Some(view) = &self.quick_actions_view {
            view.update(cx, |view, cx| view.sync_serial(Some(serial.clone()), cx));
        }
        if let Some(view) = &self.terminal_view {
            let export_dir = self.config.export_dir.clone();
            view.update(cx, |view, _| view.sync(Some(serial.clone()), export_dir));
        }
        // scrcpy 投屏页跟随全局设备切换（含截图录屏：录屏进行中服务拒绝
        // 切换并提示，页面状态如实展示；返工 R6 阶段 2 合并）
        if let Some(view) = &self.scrcpy_view {
            let export_dir = self.config.export_dir.clone();
            view.update(cx, |view, cx| view.sync(Some(serial.clone()), export_dir, cx));
        }
        // 网络监控页跟随全局设备切换（监控中的设备不变，只改默认目标；
        // 监控设备的切换由用户先停止再启动，服务内不做隐式迁移）
        if let Some(view) = &self.network_monitor_view {
            let export_dir = self.config.export_dir.clone();
            view.update(cx, |view, cx| view.sync(Some(serial), export_dir, cx));
        }
        cx.notify();
    }

    // ---- ADB 检测与路径管理 ----

    /// 启动 ADB 检测：收集候选路径 → 后台逐个探测版本 → 选定并启动设备监听。
    /// 全程异步；探测失败的候选保留在列表中（版本为 None）。
    fn start_adb_detection(&mut self, cx: &mut Context<Self>) {
        let configured = self.config.adb_path.clone();
        let aliases = Self::aliases_from_config(&self.config);
        let svc = self.device_service.clone();

        cx.spawn(async move |this, cx| {
            // 文件系统扫描（快速，放后台避免任何主线程 IO）
            let locator = AdbLocator::collect(configured.as_deref());
            let candidates: Vec<_> = locator.candidates().to_vec();

            // 逐个探测版本（最多前 6 个候选，避免坏路径拖慢启动；
            // 6 = 5 个系统候选 + 1 个程序自带兜底——自带排最后必须被探测到）
            let mut probed: Vec<(PathBuf, Option<String>)> = Vec::new();
            for candidate in candidates.iter().take(6) {
                let probe = AdbService::new(cx.background_executor().clone());
                probe.set_adb_path(Some(candidate.path.clone()));
                let version = match probe.version().await {
                    Ok(output) => parse_adb_version(&output.stdout),
                    Err(_) => None,
                };
                probed.push((candidate.path.clone(), version));
            }

            let _ = this.update(cx, |root, cx| {
                root.apply_detection(candidates, probed, aliases, svc, cx);
            });
        })
        .detach();
    }

    /// 应用检测结果：选定 adb、更新快照、注入别名、启动设备监听。
    fn apply_detection(
        &mut self,
        candidates: Vec<crate::services::adb::AdbCandidate>,
        probed: Vec<(PathBuf, Option<String>)>,
        aliases: HashMap<String, (Option<String>, bool)>,
        svc: Entity<DeviceService>,
        cx: &mut Context<Self>,
    ) {
        let version_of = |path: &PathBuf| -> Option<String> {
            probed
                .iter()
                .find(|(p, _)| p == path)
                .and_then(|(_, v)| v.clone())
        };

        // 选定：优先用户配置且探测成功的；否则第一个探测成功的
        let chosen = probed
            .iter()
            .find(|(_, v)| v.is_some())
            .map(|(p, v)| (p.clone(), v.clone()));

        // 版本冲突检测（只提示，不处理，约束 3.1-10 / KI-002）
        let versions: Vec<String> = probed.iter().filter_map(|(_, v)| v.clone()).collect();
        let conflict = versions
            .iter()
            .find(|v| versions.first().map(|f| f != *v).unwrap_or(false))
            .map(|other| (versions[0].clone(), other.clone()));

        // 手动指定路径被拒（返工 R6）：配置里有值但选定结果不是它，
        // 说明该路径探测失败（文件不存在 / `adb version` 执行失败）。
        // 原来静默回退，用户点「应用」看不到任何反馈 → 误判「按钮无效」。
        let manual_rejected = self.config.adb_path.as_ref().and_then(|cfg_path| {
            let cfg = PathBuf::from(cfg_path);
            let chosen_is_cfg = chosen
                .as_ref()
                .map(|(p, _)| *p == cfg)
                .unwrap_or(false);
            if chosen_is_cfg {
                None
            } else {
                let reason = if !cfg.is_file() {
                    "文件不存在".to_string()
                } else {
                    "无法执行（adb version 失败）".to_string()
                };
                Some(format!("{cfg_path}（{reason}）"))
            }
        });

        self.adb_info = AdbInfo {
            path: chosen.as_ref().map(|(p, _)| p.to_string_lossy().to_string()),
            version: chosen.as_ref().and_then(|(_, v)| v.clone()),
            candidates: candidates
                .into_iter()
                .map(|c| AdbCandidateInfo {
                    path: c.path.to_string_lossy().to_string(),
                    version: version_of(&c.path),
                    source: c.source.to_string(),
                })
                .collect(),
            conflict,
            manual_rejected,
        };

        let chosen_path = chosen.map(|(p, _)| p);
        // AdbService 内部 adb_path 为 Arc 共享：device_service.update_adb_path
        // 设置一次即对 file_service / transfer_center 的克隆全部生效。
        svc.update(cx, |service, cx| {
            service.set_aliases(aliases);
            // update_adb_path 内部会停止旧监听并按新路径重启（None 时给出中文提示事件）
            service.update_adb_path(chosen_path, cx);
        });

        if let Some(path) = &self.adb_info.path {
            match &self.adb_info.version {
                Some(version) => tracing::info!("已选定 ADB：{path}（版本 {version}）"),
                None => tracing::info!("已选定 ADB：{path}（版本未知）"),
            }
        } else {
            tracing::warn!("未检测到可用的 ADB，设备功能不可用");
        }
        if let Some((v1, v2)) = &self.adb_info.conflict {
            tracing::warn!("检测到 ADB 版本冲突：{v1} 与 {v2}（仅提示，不做处理）");
        }
        tracing::info!(
            "ADB 候选共 {} 个：{}",
            self.adb_info.candidates.len(),
            self.adb_info
                .candidates
                .iter()
                .map(|c| format!(
                    "{}（{}，版本 {}）",
                    c.path,
                    c.source,
                    c.version.as_deref().unwrap_or("未知")
                ))
                .collect::<Vec<_>>()
                .join("；")
        );
        // 同步 adb 路径给 scrcpy 服务（启动会话时注入 ADB 环境变量，
        // D-029：scrcpy 必须与项目用同一个 adb，防 Server 版本冲突）
        let adb_path_for_scrcpy = self.adb_info.path.as_ref().map(PathBuf::from);
        self.scrcpy_service.update(cx, |svc, _| {
            svc.set_adb_path(adb_path_for_scrcpy);
        });
        cx.notify();
    }

    // ---- scrcpy 检测与路径管理（第八阶段） ----

    /// 启动 scrcpy 检测：收集候选路径 → 后台逐个探测版本 → 选定并注入服务。
    /// 全程异步（同 ADB 检测模式，不阻塞窗口显示）。
    fn start_scrcpy_detection(&mut self, cx: &mut Context<Self>) {
        let configured = self.config.scrcpy_path.clone();
        let svc = self.scrcpy_service.clone();

        cx.spawn(async move |this, cx| {
            let locator = crate::services::scrcpy_locator::ScrcpyLocator::collect(
                configured.as_deref(),
            );
            let candidates: Vec<_> = locator.candidates().to_vec();

            // 逐个探测版本（最多前 4 个候选 = 3 系统 + 1 程序自带兜底；经 infra::process::run
            // 保证 Windows 下无控制台窗口闪现）
            let mut probed: Vec<(PathBuf, Option<String>)> = Vec::new();
            for candidate in candidates.iter().take(4) {
                let program = candidate.path.to_string_lossy().to_string();
                let probe = crate::infra::process::run(&program, &["--version".to_string()]);
                let version = match probe {
                    Ok((_handle, future)) => future.await.ok().and_then(|out| {
                        crate::domain::scrcpy::parse_scrcpy_version(&out.stdout)
                    }),
                    Err(_) => None,
                };
                probed.push((candidate.path.clone(), version));
            }

            let _ = this.update(cx, |root, cx| {
                root.apply_scrcpy_detection(candidates, probed, svc, cx);
            });
        })
        .detach();
    }

    /// 应用 scrcpy 检测结果：选定（优先用户配置且探测成功）、更新快照、注入服务。
    fn apply_scrcpy_detection(
        &mut self,
        candidates: Vec<crate::services::scrcpy_locator::ScrcpyCandidate>,
        probed: Vec<(PathBuf, Option<String>)>,
        svc: Entity<crate::services::scrcpy_service::ScrcpyService>,
        cx: &mut Context<Self>,
    ) {
        let version_of = |path: &PathBuf| -> Option<String> {
            probed
                .iter()
                .find(|(p, _)| p == path)
                .and_then(|(_, v)| v.clone())
        };
        // 选定：优先用户配置且探测成功的；否则第一个探测成功的
        let chosen = probed
            .iter()
            .find(|(_, v)| v.is_some())
            .map(|(p, v)| (p.clone(), v.clone()));

        // 手动指定路径被拒（返工 R6，同 ADB）：配置有值但选定结果不是它
        let manual_rejected = self.config.scrcpy_path.as_ref().and_then(|cfg_path| {
            let cfg = PathBuf::from(cfg_path);
            let chosen_is_cfg = chosen.as_ref().map(|(p, _)| *p == cfg).unwrap_or(false);
            if chosen_is_cfg {
                None
            } else {
                let reason = if !cfg.is_file() {
                    "文件不存在".to_string()
                } else {
                    "无法执行（scrcpy --version 失败）".to_string()
                };
                Some(format!("{cfg_path}（{reason}）"))
            }
        });

        self.scrcpy_info = ScrcpyInfo {
            path: chosen.as_ref().map(|(p, _)| p.to_string_lossy().to_string()),
            version: chosen.as_ref().and_then(|(_, v)| v.clone()),
            candidates: candidates
                .into_iter()
                .map(|c| ScrcpyCandidateInfo {
                    path: c.path.to_string_lossy().to_string(),
                    version: version_of(&c.path),
                    source: c.source.to_string(),
                })
                .collect(),
            manual_rejected,
        };

        let chosen_path = chosen.map(|(p, _)| p);
        svc.update(cx, |service, cx| {
            service.set_scrcpy_path(chosen_path, cx);
        });

        match (&self.scrcpy_info.path, &self.scrcpy_info.version) {
            (Some(path), Some(version)) => {
                tracing::info!("已选定 scrcpy：{path}（版本 {version}）")
            }
            (Some(path), None) => tracing::info!("已选定 scrcpy：{path}（版本未知）"),
            _ => tracing::warn!("未检测到 scrcpy，投屏功能不可用（可在设置页手动指定）"),
        }
        cx.notify();
    }

    /// 手动指定 scrcpy 路径（设置页）。空字符串表示恢复自动检测。
    pub fn apply_manual_scrcpy_path(&mut self, path: String, cx: &mut Context<Self>) {
        let trimmed = path.trim();
        // 返工 R6：补日志（原来零反馈）
        tracing::info!(
            "手动指定 scrcpy 路径：{}",
            if trimmed.is_empty() { "（清空，恢复自动检测）" } else { trimmed }
        );
        self.config.scrcpy_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.config.save();
        self.start_scrcpy_detection(cx);
        cx.notify();
    }

    /// 保存 scrcpy 投屏参数（返工 R6 阶段 2：设置页维护；低频变更即写盘）。
    /// 同步推给已存在的投屏页——否则设置页改了、投屏页仍用旧值启动。
    pub fn set_scrcpy_params(
        &mut self,
        params: crate::config::ScrcpyConfig,
        cx: &mut Context<Self>,
    ) {
        self.config.scrcpy = params.clone();
        self.config.save();
        if let Some(view) = &self.scrcpy_view {
            view.update(cx, |view, cx| view.apply_params(params, cx));
        }
        cx.notify();
    }

    /// 仅持久化 scrcpy 参数（投屏页宫格设置变更回调用）。
    /// **不推回投屏页**——调用方正处于投屏页实体的 lease 中，
    /// 经 Root 再 update 同一实体会二次 lease 闪退（KI-031）。
    pub fn persist_scrcpy_params(&mut self, params: crate::config::ScrcpyConfig) {
        self.config.scrcpy = params;
        self.config.save();
    }

    /// 手动指定 adb 路径（设置页）。空字符串表示恢复自动检测。
    pub fn apply_manual_adb_path(&mut self, path: String, cx: &mut Context<Self>) {
        let trimmed = path.trim();
        // 返工 R6：补日志——原来点「应用」零反馈，用户无法确认是否生效
        tracing::info!(
            "手动指定 ADB 路径：{}",
            if trimmed.is_empty() { "（清空，恢复自动检测）" } else { trimmed }
        );
        self.config.adb_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.config.save();
        self.start_adb_detection(cx);
        cx.notify();
    }

    /// 从配置构造别名表（注入 DeviceService）。
    fn aliases_from_config(config: &AppConfig) -> HashMap<String, (Option<String>, bool)> {
        config
            .devices
            .iter()
            .map(|(serial, entry)| (serial.clone(), (entry.alias.clone(), entry.favorite)))
            .collect()
    }

    // ---- 设备别名与收藏 ----

    /// 设置设备别名（空串清除）。持久化并同步到 DeviceService。
    pub fn set_device_alias(&mut self, serial: String, alias: String, cx: &mut Context<Self>) {
        let trimmed = alias.trim().to_string();
        tracing::info!("设备 {serial} 别名已更新为：{trimmed:?}");
        let entry = self.config.devices.entry(serial).or_default();
        entry.alias = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        self.config.save();
        self.push_aliases(cx);
    }

    /// 保存设备管理页无线连接输入框上次内容（IP/端口）。
    /// 切换模块后页面重建时按此回填（用户反馈：连接失败后切模块再回来 IP 丢失），
    /// 同时持久化到配置（重启后也保留）。
    pub fn set_wireless_connect_input(&mut self, ip: String, port: String, cx: &mut Context<Self>) {
        if self.config.wireless_connect_ip == ip && self.config.wireless_connect_port == port {
            return;
        }
        self.config.wireless_connect_ip = ip;
        self.config.wireless_connect_port = port;
        self.config.save();
        cx.notify();
    }

    /// 触发无线连接（「连接」按钮与 IP/端口输入框回车共用）：
    /// 校验 IP → 记录本次输入 → 拼 host:port → 调 DeviceService.connect_wireless。
    pub fn trigger_wireless_connect(
        &mut self,
        ip_input: Entity<InputState>,
        port_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ip = ip_input.read(cx).value().trim().to_string();
        if ip.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "请输入设备 IP");
            return;
        }
        // 记录本次输入（含连接失败场景）：切模块/重启后输入框按此回填
        let raw_port = port_input.read(cx).value().trim().to_string();
        self.set_wireless_connect_input(ip.clone(), raw_port.clone(), cx);
        // IP 里自带端口（用户粘了完整 host:port）则原样用；
        // 否则拼端口框的值（空回退 adb tcpip 默认 5555）
        let host = if ip.contains(':') {
            ip
        } else {
            let port = if raw_port.is_empty() {
                "5555".to_string()
            } else {
                raw_port
            };
            format!("{ip}:{port}")
        };
        // 结果写入 service.last_message / last_error，页面自动刷新
        let task = self
            .device_service
            .update(cx, |service, cx| service.connect_wireless(host, cx));
        cx.spawn(async move |_this, _cx| {
            let _ = task.await;
        })
        .detach();
    }

    /// 切换设备收藏状态。
    pub fn toggle_device_favorite(&mut self, serial: String, cx: &mut Context<Self>) {
        let entry = self.config.devices.entry(serial).or_default();
        entry.favorite = !entry.favorite;
        self.config.save();
        self.push_aliases(cx);
    }

    /// 把配置中的别名/收藏推送给 DeviceService 并刷新 UI。
    fn push_aliases(&mut self, cx: &mut Context<Self>) {
        let aliases = Self::aliases_from_config(&self.config);
        self.device_service.update(cx, |service, cx| {
            service.set_aliases(aliases);
            cx.notify();
        });
        cx.notify();
    }

    // ---- 窗口与布局状态 ----

    /// 窗口即将关闭时同步保存窗口位置与布局状态。
    /// 说明：不能用 on_app_quit——窗口关闭会先释放 Root 实体，
    /// 届时 WeakEntity 更新静默失败，回调永远不会执行（已实测验证，KI-006）。
    /// cx 参数用于读网络监控页列宽（M5：高频拖拽只改内存，此处统一落盘，
    /// 与 bottom_panel_height 同先例；read 在事件回调非 render，KI-011 合规）。
    pub fn save_on_close(&mut self, window: &Window, cx: &Context<Self>) {
        if let gpui::WindowBounds::Windowed(bounds) = window.window_bounds() {
            self.config.window_bounds = Some(WindowBoundsConfig {
                x: bounds.origin.x.into(),
                y: bounds.origin.y.into(),
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
            });
        }
        if let Some(view) = &self.network_monitor_view {
            let cw = view.read(cx).col_widths();
            self.config.network_monitor.method_width = cw.method;
            self.config.network_monitor.duration_width = cw.duration;
            self.config.network_monitor.size_width = cw.size;
        }
        // 文件管理页样式（返工 R6 阶段 3：隐藏本地栏/视图模式/栏宽；
        // 拖拽与切换只改内存，此处统一落盘）
        if let Some(browser) = &self.file_browser {
            self.config.file_manager = browser.read(cx).style();
        }
        self.config.save();
    }

    /// 首次 render 时记录窗口句柄（构造时尚无窗口）。
    fn ensure_window_handle(&mut self, window: &Window) {
        if self.window_handle.is_none() {
            self.window_handle = Some(window.window_handle());
        }
    }

    /// 切换当前模块页面。
    /// 文件管理/Logcat 页实体在首次进入时懒创建（事件上下文，有 window；约束 3.4-10）。
    /// 离开 Logcat 页时停止日志进程（约束 3.4-9：未激活模块不留后台任务）。
    /// 注意：不得在 render 中创建/update 实体——渲染期修改实体会重入递归导致栈溢出（KI-012）。
    /// 把一条网络监控捕获的 HTTP 请求填入 API 调试页并跳转（返工 R6，第 5 点）。
    ///
    /// 链路：ApiDebugService.load_request（写 draft）→ set_module(ApiDebug)
    /// 触发懒创建/复用 → view.load_external_request 重建全部输入编辑器。
    /// **必须在事件上下文中调用**（网络监控页 on_click 经 root.update 进来，
    /// KI-011/KI-012 合规）；重建编辑器需 window，故 set_module 后 view 必已存在。
    pub fn fill_api_debug(
        &mut self,
        request: crate::domain::api_debug::ApiRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(
            "填入 API 调试：{} {}（{} 个头）",
            request.method,
            request.url,
            request.headers.len()
        );
        // 先写入服务 draft（无论 view 是否已创建，draft 都在服务里）
        self.api_debug_service.update(cx, |svc, cx| {
            svc.load_request(request, cx);
        });
        // 跳转（会懒创建 ApiDebugView；已存在则直接切页）
        self.set_module(ModulePage::ApiDebug, window, cx);
        // view 现已存在：重建编辑器（new 只回填 settings 不回填 draft）
        if let Some(view) = &self.api_debug_view {
            view.update(cx, |view, cx| {
                view.apply_draft_after_external_load(window, cx);
            });
        }
    }

    pub fn set_module(
        &mut self,
        module: ModulePage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_module == module {
            return;
        }
        tracing::info!("切换页面到：{:?}", module);
        // 离开 Logcat 页：停止日志进程（已接收数据保留，回来可导出；stop 幂等）
        if self.active_module == ModulePage::Logcat && module != ModulePage::Logcat {
            self.logcat_service.update(cx, |svc, cx| svc.stop(cx));
        }
        // 离开设备信息页：停止自动刷新循环（已采集数据保留；约束 3.4-9）
        if self.active_module == ModulePage::DeviceInfo && module != ModulePage::DeviceInfo {
            if let Some(view) = &self.device_info_view {
                view.update(cx, |view, cx| view.deactivate(cx));
            }
        }
        // 离开投屏页：停宫格自动刷新循环（投屏/录屏会话在长驻服务里不受
        // 影响；约束 3.4-9，返工 R6 阶段 2）
        if self.active_module == ModulePage::Scrcpy && module != ModulePage::Scrcpy {
            if let Some(view) = &self.scrcpy_view {
                view.update(cx, |view, cx| view.deactivate(cx));
            }
        }
        // 离开设备发现页：取消进行中的 UDP 发现并丢弃结果（约束 3.4-9，
        // 第十三阶段 N1）
        if self.active_module == ModulePage::DeviceDiscovery
            && module != ModulePage::DeviceDiscovery
        {
            if let Some(view) = &self.device_discovery_view {
                view.update(cx, |view, cx| view.deactivate(cx));
            }
        }
        self.active_module = module;
        if module == ModulePage::FileManager && self.file_browser.is_none() {
            let serial = self.selected_device_serial(cx);
            let file_service = self.file_service.clone();
            let transfers = self.transfer_center.clone();
            let style = self.config.file_manager.clone();
            let sidebar_collapsed = self.sidebar_collapsed;
            let browser = cx.new(|cx| {
                crate::ui::pages::file_manager::FileBrowser::new(
                    file_service,
                    transfers,
                    serial,
                    style,
                    sidebar_collapsed,
                    window,
                    cx,
                )
            });
            self.file_browser = Some(browser);
        }
        if module == ModulePage::Logcat {
            if self.logcat_view.is_none() {
                let serial = self.selected_device_serial(cx);
                let service = self.logcat_service.clone();
                let root = cx.weak_entity();
                let cols = self.config.logcat_view.clone();
                let export_dir = self.config.export_dir.clone();
                // D-069：现场包需截图、设备信息与网络抓包记录
                let control = self.device_control_service.clone();
                let info = self.device_info_service.clone();
                let monitor = self.network_monitor_service.clone();
                let view = cx.new(|cx| {
                    crate::ui::pages::logcat::LogcatView::new(
                        service, root, serial, cols, export_dir, control, info, monitor, window, cx,
                    )
                });
                self.logcat_view = Some(view);
            } else if let Some(view) = &self.logcat_view {
                // 再次进入：重新启动会话 + 刷新包名补全数据（离开时已停止；start 幂等）
                let serial = self.selected_device_serial(cx);
                view.update(cx, |view, cx| view.activate(serial, cx));
            }
        }
        if module == ModulePage::Apps && self.apps_view.is_none() {
            let serial = self.selected_device_serial(cx);
            let app_service = self.app_service.clone();
            let transfers = self.transfer_center.clone();
            let root = cx.weak_entity();
            let export_dir = self.config.export_dir.clone();
            let view = cx.new(|cx| {
                crate::ui::pages::apps::AppsView::new(
                    app_service,
                    transfers,
                    root,
                    serial,
                    export_dir,
                    window,
                    cx,
                )
            });
            self.apps_view = Some(view);
        }
        // 设备信息页（阶段六）：懒创建；再次进入时按开关状态恢复自动刷新
        if module == ModulePage::DeviceInfo {
            if self.device_info_view.is_none() {
                let serial = self.selected_device_serial(cx);
                let service = self.device_info_service.clone();
                let control = self.device_control_service.clone();
                let root = cx.weak_entity();
                let auto = self.config.device_info.auto_refresh;
                let secs = self.config.device_info.refresh_secs;
                let view = cx.new(|cx| {
                    crate::ui::pages::device_info::DeviceInfoView::new(
                        service, control, root, serial, auto, secs, window, cx,
                    )
                });
                self.device_info_view = Some(view);
            } else if let Some(view) = &self.device_info_view {
                let serial = self.selected_device_serial(cx);
                view.update(cx, |view, cx| view.activate(serial, cx));
            }
        }
        // 快捷操作页（返工 R5，D-040）：懒创建；再次进入时同步当前设备
        if module == ModulePage::QuickActions {
            let serial = self.selected_device_serial(cx);
            if self.quick_actions_view.is_none() {
                let control = self.device_control_service.clone();
                let app_service = self.app_service.clone();
                let root = cx.weak_entity();
                let view = cx.new(|cx| {
                    crate::ui::pages::quick_actions::QuickActionsView::new(
                        control, app_service, root, serial, window, cx,
                    )
                });
                self.quick_actions_view = Some(view);
            } else if let Some(view) = &self.quick_actions_view {
                view.update(cx, |view, cx| view.sync_serial(serial, cx));
            }
        }
        // 设备发现页（第十三阶段 N1/N2，模块 M）：懒创建；进页不自动发送发现
        // 报文、不自动下发写操作（合规约束：绝不静默发送，须用户显式点击
        // 「开始发现」或「打开 ADB」并二次确认）
        if module == ModulePage::DeviceDiscovery && self.device_discovery_view.is_none() {
            let devices = self.device_service.clone();
            let adb = self.adb.clone();
            let view = cx.new(|cx| {
                crate::ui::pages::device_discovery::DeviceDiscoveryView::new(
                    devices, adb, window, cx,
                )
            });
            self.device_discovery_view = Some(view);
        }
        // ADB 终端页（阶段六）：懒创建（历史/收藏来自配置）
        if module == ModulePage::Terminal && self.terminal_view.is_none() {
            let serial = self.selected_device_serial(cx);
            let service = self.command_service.clone();
            let root = cx.weak_entity();
            let output_dir = self.config.export_dir.clone();
            let history = self.config.terminal.history.clone();
            let favorites = self.config.terminal.favorites.clone();
            let view = cx.new(|cx| {
                crate::ui::pages::terminal::TerminalView::new(
                    service, root, serial, output_dir, history, favorites, window, cx,
                )
            });
            self.terminal_view = Some(view);
        }
        // scrcpy 投屏页（阶段八；返工 R6 阶段 2 并入截图录屏能力）：
        // 懒创建；scrcpy/截图录屏两个服务长驻，会话与录屏跨页面存活。
        // 再次进入时同步设备与导出目录并恢复宫格自动刷新（activate）。
        if module == ModulePage::Scrcpy {
            let serial = self.selected_device_serial(cx);
            let export_dir = self.config.export_dir.clone();
            if self.scrcpy_view.is_none() {
                let service = self.scrcpy_service.clone();
                let capture = self.screen_capture_service.clone();
                let transfers = self.transfer_center.clone();
                let devices = self.device_service.clone();
                let adb = self.adb.clone();
                let root = cx.weak_entity();
                let params = self.config.scrcpy.clone();
                let capture_for_sync = capture.clone();
                let serial_for_sync = serial.clone();
                let view = cx.new(|cx| {
                    crate::ui::pages::scrcpy::ScrcpyView::new(
                        service, capture, transfers, devices, adb, root,
                        serial, export_dir, params, window, cx,
                    )
                });
                // 创建后把当前设备同步给截图录屏长驻服务（事件上下文，非构造期）
                capture_for_sync.update(cx, |svc, cx| {
                    svc.set_serial(serial_for_sync, cx)
                });
                self.scrcpy_view = Some(view);
            } else if let Some(view) = &self.scrcpy_view {
                view.update(cx, |view, cx| view.activate(serial, export_dir, cx));
            }
        }
        // API 调试页（阶段十）：懒创建；服务长驻（历史/收藏/环境跨页面保留）
        if module == ModulePage::ApiDebug && self.api_debug_view.is_none() {
            let service = self.api_debug_service.clone();
            // 导出 HAR 经自绘 DirPicker 需 Root 弱引用（返工 R5 统一导出模式）
            let root = cx.weak_entity();
            let export_dir = self.config.export_dir.clone();
            let view = cx.new(|cx| {
                crate::ui::pages::api_debug::ApiDebugView::new(
                    service, root, export_dir, window, cx,
                )
            });
            self.api_debug_view = Some(view);
        }
        // 网络监控页（阶段十一）：懒创建；服务长驻（监控跨页面继续，
        // 代理与记录不因切页面中断）
        if module == ModulePage::NetworkMonitor {
            let serial = self.selected_device_serial(cx);
            let export_dir = self.config.export_dir.clone();
            if self.network_monitor_view.is_none() {
                let service = self.network_monitor_service.clone();
                // 导出经自绘 DirPicker 需 Root 弱引用（返工 R5 统一导出模式）
                let root = cx.weak_entity();
                // 列宽初值从配置读入（M5 跨重启持久化）
                let nmc = self.config.network_monitor;
                let col_widths = crate::ui::pages::network_monitor::ColWidths {
                    method: nmc.method_width,
                    duration: nmc.duration_width,
                    size: nmc.size_width,
                };
                let view = cx.new(|cx| {
                    crate::ui::pages::network_monitor::NetworkMonitorView::new(
                        service, root, serial, export_dir, col_widths, window, cx,
                    )
                });
                self.network_monitor_view = Some(view);
            } else if let Some(view) = &self.network_monitor_view {
                view.update(cx, |view, cx| view.sync(serial, export_dir, cx));
            }
        }
        cx.notify();
    }

    /// 保存设备信息页刷新设置（DeviceInfoView 事件回调调用；低频变更即写盘）。
    pub fn set_device_info_refresh(&mut self, on: bool, secs: u32, _cx: &mut Context<Self>) {
        self.config.device_info.auto_refresh = on;
        self.config.device_info.refresh_secs = secs;
        self.config.save();
    }

    /// 保存终端命令历史/收藏（TerminalView 事件回调调用；低频变更即写盘）。
    pub fn set_terminal_lists(
        &mut self,
        history: Vec<String>,
        favorites: Vec<String>,
        _cx: &mut Context<Self>,
    ) {
        self.config.terminal.history = history;
        self.config.terminal.favorites = favorites;
        self.config.save();
    }

    /// 保存 Logcat 列显示设置（LogcatView 事件回调调用；低频变更即写盘）。
    pub fn save_logcat_view_config(
        &mut self,
        cols: crate::config::LogcatViewConfig,
        _cx: &mut Context<Self>,
    ) {
        self.config.logcat_view = cols;
        self.config.save();
    }

    /// 设置默认导出目录（设置页 / 导出对话框「设为默认」调用；持久化）。
    pub fn set_export_dir(&mut self, dir: Option<String>, cx: &mut Context<Self>) {
        tracing::info!("默认导出目录已更新：{dir:?}");
        self.config.export_dir = dir.clone();
        self.config.save();
        if let Some(view) = &self.apps_view {
            view.update(cx, |view, _| view.sync_export_dir(dir.clone()));
        }
        // Logcat 页导出目录跟随默认导出目录（返工 R5 统一导出模式）
        if let Some(view) = &self.logcat_view {
            view.update(cx, |view, _| view.sync_export_dir(dir.clone()));
        }
        // API 调试页导出目录跟随默认导出目录（返工 R5 统一导出模式）
        if let Some(view) = &self.api_debug_view {
            view.update(cx, |view, _| view.sync_export_dir(dir.clone()));
        }
        // 终端 ${output_directory} 变量跟随默认导出目录（保留当前设备）
        if let Some(view) = &self.terminal_view {
            let serial = self.selected_device_serial(cx);
            view.update(cx, |view, _| view.sync(serial, dir.clone()));
        }
        // scrcpy 投屏页的截图保存/录屏拉取落地目录跟随默认导出目录
        // （返工 R6 阶段 2 合并截图录屏能力）
        if let Some(view) = &self.scrcpy_view {
            let serial = self.selected_device_serial(cx);
            view.update(cx, |view, cx| view.sync(serial, dir.clone(), cx));
        }
        // 网络监控页的导出目录跟随默认导出目录
        if let Some(view) = &self.network_monitor_view {
            let serial = self.selected_device_serial(cx);
            view.update(cx, |view, cx| view.sync(serial, dir, cx));
        }
        cx.notify();
    }

    /// 新传输任务创建时自动展示任务进度：展开底部面板并切到「任务进度」Tab（整改③）。
    fn reveal_task_panel(&mut self, cx: &mut Context<Self>) {
        if !self.bottom_panel_open {
            self.bottom_panel_open = true;
            self.config.bottom_panel_open = true;
            self.config.save();
        }
        self.bottom_panel_tab = 1; // 「任务进度」
        cx.notify();
    }

    /// 拖拽调整底部面板高度（顶部拖拽条 on_drag_move 每帧调用；钳制 120~600px）。
    /// 仅更新内存字段与 config 内存值，**不逐帧写盘**（避免拖拽期间高频 IO）；
    /// 由 save_on_close（窗口关闭）统一持久化——与窗口位置同策略（D-009）。
    pub fn set_bottom_panel_height(&mut self, height: f32, cx: &mut Context<Self>) {
        let clamped = height.clamp(120.0, 600.0);
        if (clamped - self.bottom_panel_height).abs() < 0.5 {
            return;
        }
        self.bottom_panel_height = clamped;
        self.config.bottom_panel_height = clamped;
        cx.notify();
    }

    /// 切换左侧导航栏折叠状态。状态变化即时持久化（点击频率低，无需防抖）。
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.config.sidebar_collapsed = self.sidebar_collapsed;
        self.config.save();
        // 同步文件管理页（宫格列数估算依赖侧栏宽度）
        if let Some(browser) = &self.file_browser {
            let collapsed = self.sidebar_collapsed;
            browser.update(cx, |browser, cx| browser.set_sidebar_collapsed(collapsed, cx));
        }
        cx.notify();
    }

    /// 切换底部面板展开状态。状态变化即时持久化。
    pub fn toggle_bottom_panel(&mut self, cx: &mut Context<Self>) {
        self.bottom_panel_open = !self.bottom_panel_open;
        self.config.bottom_panel_open = self.bottom_panel_open;
        self.config.save();
        cx.notify();
    }

    /// 设置底部面板标签页。
    pub fn set_bottom_panel_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.bottom_panel_tab = index;
        cx.notify();
    }

    /// 主题选择统一入口（标题栏循环与设置页下拉共用，D-061）：
    /// 应用主题、持久化配置并通知。选择与当前一致时不做无意义重绘/通知。
    pub fn set_theme_mode(
        &mut self,
        choice: ThemeModeChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.theme_mode == choice {
            return;
        }
        self.config.theme_mode = choice;
        theme::apply_theme(choice, Some(window), cx);
        self.config.save();
        crate::services::operation_log::notify_info(
            window,
            cx,
            format!("主题已切换为：{}", choice.label()),
        );
        cx.notify();
    }

    /// 循环切换主题：浅色 → 深色 → 跟随系统 → XP 经典 → 浅色，并持久化到配置文件。
    pub fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.config.theme_mode.next();
        self.set_theme_mode(next, window, cx);
    }

    /// 演示后台任务：后台执行器上等待 3 秒后回投 UI 更新状态。
    /// 用于验证耗时任务不会阻塞界面（AGENTS.md 约束 3.4-1）。
    pub fn run_demo_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.demo_state = "后台任务运行中……".into();
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |root, cx| {
                root.demo_state = "后台任务已完成（3 秒耗时未阻塞界面）".into();
                cx.notify();
            });
        })
        .detach();

        crate::services::operation_log::notify_info(
            window,
            cx,
            "已启动 3 秒后台任务，期间界面可正常操作",
        );
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_window_handle(window);

        // 组装渲染数据快照：页面渲染期间禁止 read_with Root（实体借用冲突，KI-011），
        // 页面需要的 Root 数据全部在此处拷贝传入。
        let ctx = PageContext {
            root: cx.weak_entity(),
            device_service: self.device_service.clone(),
            snapshot: RootSnapshot {
                adb_info: self.adb_info.clone(),
                scrcpy_info: self.scrcpy_info.clone(),
                config_adb_path: self.config.adb_path.clone(),
                config_scrcpy_path: self.config.scrcpy_path.clone(),
                scrcpy_params: self.config.scrcpy.clone(),
                demo_state: self.demo_state.clone(),
                selected_device: self.selected_device_serial(cx),
                export_dir: self.config.export_dir.clone(),
                theme_mode: self.config.theme_mode,
            },
            devices_ip_input: self.devices_ip_input.clone(),
            devices_port_input: self.devices_port_input.clone(),
        };
        let theme_mode = self.config.theme_mode;

        // 顶部工具栏（含真实设备状态）。
        let title_bar = title_bar::render(
            &ctx,
            theme_mode,
            self.sidebar_collapsed,
            self.bottom_panel_open,
            cx,
        );

        // 左侧导航栏。
        let nav = sidebar::render(
            self.sidebar_collapsed,
            self.active_module,
            ctx.root.clone(),
            cx,
        );

        // 中间内容区：仅渲染当前模块页面（未激活模块不创建视图、不启动后台任务）。
        // 注意：必须用 v_flex/h_flex（= display:flex + 方向）；
        // gpui 的 flex_col()/flex_row() 只设方向不设 display，单独使用无效（KI-005）。
        // 文件管理/Logcat 页是实体，已在 set_module（事件上下文）懒创建；
        // render 中只读句柄渲染，禁止创建/update 实体（渲染期副作用会重入递归栈溢出，KI-012）。
        let content_element: gpui::AnyElement = match self.active_module {
            ModulePage::FileManager => match &self.file_browser {
                Some(browser) => browser.clone().into_any_element(),
                // 防御分支：正常流程 set_module 已创建；未创建时显示占位页
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::Logcat => match &self.logcat_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::Apps => match &self.apps_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::DeviceInfo => match &self.device_info_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::Terminal => match &self.terminal_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::Scrcpy => match &self.scrcpy_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::ApiDebug => match &self.api_debug_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::NetworkMonitor => match &self.network_monitor_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::QuickActions => match &self.quick_actions_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            ModulePage::DeviceDiscovery => match &self.device_discovery_view {
                Some(view) => view.clone().into_any_element(),
                None => pages::render(self.active_module, &ctx, window, cx),
            },
            _ => pages::render(self.active_module, &ctx, window, cx),
        };

        let content = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(content_element);

        // 内容列：内容区 + 可选的底部面板。
        let main_area = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(content)
            .when(self.bottom_panel_open, |this| {
                this.child(bottom_panel::render(
                    self.bottom_panel_tab,
                    self.bottom_panel_height,
                    ctx.root.clone(),
                    self.transfer_center.clone(),
                    self.operation_log.clone(),
                    cx,
                ))
            });

        // 自绘目录选择器浮层（整改 #6/#8）：打开时覆盖整个窗口（模态）。
        // Entity 渲染天然规避 KI-011（不在 Root 渲染中 read_with 自身）。
        let picker_overlay = self
            .dir_picker
            .as_ref()
            .map(|picker| picker.clone().into_any_element());

        // 工作区主体（侧栏 + 2px 分栏双线 + 主内容列）。
        let body_inner = h_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .items_stretch()
            .child(nav)
            // XP 分栏立体边界：任务窗格与右侧工作区之间加 2px 垂直
            // 双线分隔（左 1px #5A7EDC + 右 1px #FFFFFF），消除硬拼接。
            .when(theme_mode.is_xp(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .h_full()
                        .child(div().w(px(1.)).h_full().bg(rgb(0x5A7EDC)))
                        .child(div().w(px(1.)).h_full().bg(rgb(0xFFFFFF))),
                )
            })
            .child(main_area);

        // XP 经典蓝色窗口外框（D-067）：标题栏向下延伸环绕左/右/下三边 3px
        // #0054E3，内侧 1px #3D95FF 高光，把左右分栏工作区完整包裹。
        let body: AnyElement = if theme_mode.is_xp() {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(rgb(0x0054E3))
                .pl(px(3.))
                .pr(px(3.))
                .pb(px(3.))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .w_full()
                        .bg(rgb(0x3D95FF))
                        .p(px(1.))
                        .items_stretch()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_h_0()
                                .min_w_0()
                                .w_full()
                                .items_stretch()
                                .child(body_inner),
                        ),
                )
                .into_any_element()
        } else {
            body_inner.into_any_element()
        };

        // 根容器不手动加圆角/裁剪：交由 Windows 原生窗口边框统一平滑裁剪。
        v_flex()
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(title_bar)
            .child(body)
            .when_some(picker_overlay, |this, overlay| this.child(overlay))
    }
}
