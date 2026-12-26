// 模块 M：设备发现与 UDP 救援（第十三阶段 N1/N2，D-042/D-043/D-047/D-048）。
//
// 形态与 Logcat/设备信息一致（D-014）：实体页面，Root 在 set_module 事件
// 上下文懒创建（KI-012）。
//
// N1 范围（发现设备 FIND_DEVICE）：
// - 用户显式点击「开始发现」→ 同时向 UDP 16666（普通系统）与 26666
//   （养老系统）受限广播（或填写已知 IP 单播）→ 收集窗口内从两个端口解析
//   响应、按 MAC 去重、过滤自身回环（CMD: MedicalClient）；每台设备记录
//   收到其响应的协议端口（protocol_port），N2 下发 OPEN_ADB 与等待回执
//   使用同一端口；
// - 发现列表如实展示网段内所有应答设备（含音频交换机/控制器等非 Android 设备）：
//   非 Android 行整体灰显、复选框禁用并带 tooltip「非 Android 设备，不支持
//   ADB 操作」（D-043：展示但不可操作）；
// - 类型展示按 DEVICE_TYPE 映射为「中文名（device_type）」（如
//   「手术状态屏（ss_state）」），未收录类型展示「未知类型（原值）」；
//   平台判定以 DEVICE_TYPE 为准（用户 2026-12-25 确认：除明确非 Android
//   的类型外均为 Android，pda 也是 Android）；
// - 批量选择：复选框多选 + 全选/清空 + 已选台数 + 已跳过非 Android 台数提示
//   （复用应用管理页批量卸载的交互模式）；
// - 分组 Tab（用户 2026-12-25 确认按病区/系统）：全部（默认）/ 普通病区 /
//   ICU 病区 / 手术室病区 / 养老病区 / 其他（末尾兜底）；nurse/duty 归普通
//   病区，养老 host 按 26666 端口区分；
// - 过滤输入框：按 IP / 设备名称 / 设备类型（中文名与原始 device_type）
//   过滤当前分组列表，忽略大小写；Tab 数量随过滤词联动；
// - 非 Android 设备排到底部（组内保持发现顺序稳定）；全选/取消全选仅作用于
//   当前可见列表的可操作 Android 设备；
// - 能力边界与风险常驻提示（合规约束）。
//
// N2 范围（打开 ADB OPEN_ADB + 自动连接，单个 + 批量）：
// - 行内「打开 ADB」按钮 + 批量条「打开 ADB（N）」：均经 AlertDialog Danger
//   二次确认（列出目标设备名称/类型/IP/MAC 与全部下发参数），绝不静默发送；
// - 确认后串行逐台下发 OPEN_ADB（带各自目标 MAC，单播设备 ip:16666）→
//   收到 `MedicalRequestOpenAdb` + `CMD: MedicalClient` 回执 → 自动
//   `adb connect <IP>:5555`（经 AdbService，短暂重试）→ 逐台结果回写列表行
//   并写 operation_log（复用设备发现服务 / 批量间隔 300ms）；
// - 非 Android 设备按钮灰显 + tooltip（不可操作）；发现与打开 ADB 共用 UDP
//   套接字，故二者互斥（一方进行中时另一方禁用）；
// - 支持取消操作与离页中止（取消标志 + 代际号丢弃旧结果）。
//
// N3 范围（改 IP UPDATE_IP + 重启设备 RESTART_DEVICE，单个 + 批量重启）：
// - 行内「改 IP」→ 页内内联表单（新 IP / 掩码 / 网关 / DNS，预填当前配置
//   并展示原配置供回滚）→ 校验（`UpdateIpConfig::parse`：严格四段 IPv4、
//   连续掩码、非网络/广播地址、IP≠网关；且不得与其它已发现设备当前 IP
//   冲突；新 IP 与网关不同网段不阻断，仅在确认框醒目提示——现网存在
//   172.16.14.x/24 + 网关 172.16.15.254 的历史配置，D-053）
//   → AlertDialog Danger 二次确认（回显目标、旧配置、新配置与全部下发参数）
//   → 经设备发现服务单播旧 IP 下发 UPDATE_IP；
// - 批量「改 IP（N）」：用户 2026-12-25 选定「基准 IP + 自动递增」方案——
//   按已勾选设备顺序逐台 +1 生成新 IP（`plan_incremental_ip_batch`），确认框
//   逐台预览原 IP → 新 IP 与掩码/网关/DNS，发送前校验唯一、网段合法且不与
//   其它已发现设备冲突；任一不合法整批拒绝；
// - 行内「重启」+ 批量「重启（N）」：AlertDialog Danger（批量逐台列出）→
//   下发 RESTART_DEVICE（`PHYSICAL_ADDRESS` 强制携带目标 MAC，空 MAC 整批
//   拒绝，绝不发送空 MAC 包——设备端空 MAC 会重启全网）；
// - UPDATE_IP / RESTART_DEVICE 均必然重启设备；设备端无参数校验；收到
//   对应 ACTIONCODE + CMD=MedicalClient 回执记为已确认，超时无回执记为
//   「已发送未收到回执（设备可能已重启）」，发送与结果（含旧/新配置）全部
//   写 operation_log；发现/打开 ADB/改 IP/重启共用 UDP 套接字与写操作锁
//   （同一时刻只允许一个写操作或发现，串行逐台、相邻 ≥300ms、可取消）。
//
// 渲染纪律（KI-011/012/014/019/025/031）：渲染期只读自身字段与下游
// devices 实体；对话框/创建 InputState 在同步事件回调完成（cx.new）；
// 异步结果经 update_in 回投；布局只用 v_flex/h_flex；滚动容器 flex_1 + min_h_0。

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    linear_color_stop, linear_gradient, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::device::DeviceState;
use crate::domain::udp_rescue::{
    DEVICE_GROUPS, DiscoveredDevice, DeviceGroup, UpdateIpConfig, adb_connect_addr,
    build_restart_device_packet, build_update_ip_packet, device_matches_filter,
    ip_conflicts_with_other_device, plan_incremental_ip_batch, select_visible_devices,
};
use crate::services::adb::{AdbError, AdbService, CONNECT_TIMEOUT_SECS, connect_failure_explain};
use crate::services::device_discovery::{
    BATCH_DEVICE_INTERVAL, COMMAND_ATTEMPT_WAIT, COMMAND_MAX_ATTEMPTS, COMMAND_RETRY_INTERVAL,
    CommandStatus, DEFAULT_COLLECT_WINDOW, DeviceDiscoveryService,
};
use crate::services::device_service::{DeviceService, DeviceServiceEvent};
use crate::services::operation_log::{self, OpLogLevel};
use crate::ui::theme;

/// 收到 OPEN_ADB 回执后自动 `adb connect` 的最大尝试次数（刚开启 adb 时
/// adbd 可能需片刻才监听 5555，失败时短暂重试）。
const ADB_CONNECT_ATTEMPTS: u32 = 3;
/// 自动 `adb connect` 重试间隔。
const ADB_CONNECT_RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// 单台设备的写操作（N2 OPEN_ADB + 自动连接；N3 UPDATE_IP / RESTART_DEVICE）
/// 进度/结果（回写到列表行；同一台设备只保留最近一次操作的结果）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeviceOpenState {
    /// 正在下发 OPEN_ADB / 等待设备回执
    Opening,
    /// 已收到回执，正在 adb connect
    Connecting,
    /// 成功：收到回执且 adb connect 成功（携带 adb 原始成功输出）
    Connected(String),
    /// 正在下发 UPDATE_IP / 等待设备回执
    UpdatingIp,
    /// 正在下发 RESTART_DEVICE / 等待设备回执
    Restarting,
    /// UPDATE_IP 已收到回执（携带新 IP；设备将重启，原连接地址失效）
    IpAcked(String),
    /// UPDATE_IP 已发送但未收到回执（携带新 IP；设备可能已重启生效）
    IpUnacked(String),
    /// RESTART_DEVICE 已收到回执（设备将重启）
    RestartAcked,
    /// RESTART_DEVICE 已发送但未收到回执（设备可能已重启）
    RestartUnacked,
    /// 失败：回执超时、发送失败或 adb connect 失败（中文原因）
    Failed(String),
    /// 用户取消 / 离页中止
    Cancelled,
}

impl DeviceOpenState {
    /// 是否仍在执行中（行内转圈）。
    fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Opening | Self::Connecting | Self::UpdatingIp | Self::Restarting
        )
    }

    /// 行内结果文案。
    fn label(&self) -> String {
        match self {
            Self::Opening => "正在打开 ADB（等待设备回执）…".to_string(),
            Self::Connecting => "已收到回执，正在自动 adb connect…".to_string(),
            Self::Connected(detail) => format!("已打开 ADB 并连接：{detail}"),
            Self::UpdatingIp => "正在修改 IP（等待设备回执）…".to_string(),
            Self::Restarting => "正在重启设备（等待设备回执）…".to_string(),
            Self::IpAcked(new_ip) => format!(
                "已修改 IP 并收到回执：新地址 {new_ip}，设备将重启；请按新地址重新发现并连接"
            ),
            Self::IpUnacked(new_ip) => format!(
                "已发送改 IP 指令但未收到回执（设备可能已重启；请按新地址 {new_ip} 重新发现确认）"
            ),
            Self::RestartAcked => "已发送重启指令并收到回执，设备将重启".to_string(),
            Self::RestartUnacked => {
                "已发送重启指令但未收到回执（设备可能已重启；若长时间未恢复可稍后重试）"
                    .to_string()
            }
            Self::Failed(reason) => format!("失败：{reason}"),
            Self::Cancelled => "已取消".to_string(),
        }
    }
}

/// 改 IP 表单模式：单台精确修改，或批量「基准 IP + 自动递增」
/// （用户 2026-12-25 选定方案）。
#[derive(Debug, Clone)]
enum IpFormMode {
    /// 单台：直接填写新 IP / 掩码 / 网关 / DNS
    Single(DiscoveredDevice),
    /// 批量：基准 IP 按勾选顺序逐台 +1（确认框逐台预览）
    Batch { targets: Vec<DiscoveredDevice> },
}

/// 页内内联「改 IP」表单状态（非模态；点「下一步」后弹 AlertDialog Danger
/// 二次确认，取消确认时保留表单便于修改）。
struct IpForm {
    mode: IpFormMode,
    ip_input: Entity<InputState>,
    mask_input: Entity<InputState>,
    gateway_input: Entity<InputState>,
    dns_input: Entity<InputState>,
    /// 校验错误（中文，展示在表单内）
    error: Option<SharedString>,
}

/// N3 单台下发动作（UPDATE_IP 带各自新配置；RESTART_DEVICE 无参数）。
#[derive(Debug, Clone)]
enum N3Action {
    UpdateIp(UpdateIpConfig),
    Restart,
}

/// N3 串行下发任务（目标设备 + 动作）。
#[derive(Debug, Clone)]
struct N3Task {
    device: DiscoveredDevice,
    action: N3Action,
}

/// 设备名称展示文本（空名称回退占位）。
fn device_display_name(device: &DiscoveredDevice) -> String {
    if device.name.trim().is_empty() {
        "（未命名设备）".to_string()
    } else {
        device.name.clone()
    }
}

/// 收到 OPEN_ADB 回执后自动连接 ADB（`adb connect <IP>:5555`）。
/// 刚开启 adb 时 adbd 可能需片刻才监听 5555，失败时短暂重试（最多
/// ADB_CONNECT_ATTEMPTS 次，间隔 ADB_CONNECT_RETRY_INTERVAL，可被取消）。
/// 返回 Ok(adb 原始成功输出) 或 Err(中文失败原因，保留 ADB 原始输出)。
async fn connect_adb_with_retry(
    adb: &AdbService,
    host_port: &str,
    cancel: &Arc<AtomicBool>,
    executor: &gpui::BackgroundExecutor,
) -> Result<String, String> {
    let mut last_err = String::new();
    for attempt in 1..=ADB_CONNECT_ATTEMPTS {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".to_string());
        }
        match adb.connect(host_port).await {
            Ok(output) => {
                // 不同 adb 版本成功/失败信息所在流不一致，取非空流
                let raw = if output.stdout.trim().is_empty() {
                    output.stderr.trim().to_string()
                } else {
                    output.stdout.trim().to_string()
                };
                if let Some(explain) = connect_failure_explain(&raw) {
                    last_err = format!("{explain}（ADB 原始输出：{raw}）");
                } else if raw.is_empty() {
                    return Ok(format!("已连接 {host_port}"));
                } else {
                    return Ok(raw);
                }
            }
            Err(err) => {
                last_err = match err {
                    AdbError::Timeout { .. } => {
                        format!("连接超时：{host_port} 在 {CONNECT_TIMEOUT_SECS} 秒内无响应")
                    }
                    other => format!("{other}"),
                };
            }
        }
        if attempt < ADB_CONNECT_ATTEMPTS {
            executor.timer(ADB_CONNECT_RETRY_INTERVAL).await;
        }
    }
    Err(last_err)
}

/// 页面实体：设备发现。
pub struct DeviceDiscoveryView {
    /// 设备发现服务（Clone 共享同一个复用 UDP 套接字，跨轮次不重新 bind）
    service: DeviceDiscoveryService,
    /// ADB 服务（N2：收到回执后自动 adb connect，统一经 AdbService）
    adb: AdbService,
    /// ADB 设备服务（仅读取在线状态作辅助标记，不作灰显依据，D-043）
    devices: Entity<DeviceService>,
    /// 发现到的设备（按 MAC 去重，保持首次出现顺序）
    discovered: Vec<DiscoveredDevice>,
    /// 批量勾选集合（键 = MAC 归一；非 Android 设备不可被勾选）
    checked: HashSet<String>,
    /// 发现收集进行中
    scanning: bool,
    /// 发现代际号（重新发起/离页时递增，旧任务结果自行丢弃）
    generation: u64,
    /// 当前发现任务的取消标志（取消/离页时置位，socket 收集循环尽快退出）
    cancel_flag: Option<Arc<AtomicBool>>,
    /// 写操作进行中（N2 OPEN_ADB + 自动 adb connect / N3 改 IP / N3 重启，
    /// 共用 UDP 套接字故串行且与发现互斥）
    opening: bool,
    /// 写操作代际号（离页/重新发起时递增，旧任务结果自行丢弃）
    op_generation: u64,
    /// 当前写操作的取消标志（取消操作/离页时置位，串行循环尽快退出）
    op_cancel: Option<Arc<AtomicBool>>,
    /// 当前写操作进度文案
    op_progress: Option<SharedString>,
    /// 逐台写操作最近结果（键 = MAC 归一）
    op_status: HashMap<String, DeviceOpenState>,
    /// 可选单播目标 IP（留空 = 受限广播 255.255.255.255）
    ip_input: Entity<InputState>,
    /// 当前分组 Tab（None = 全部，默认选中；其余按病区/系统分组）
    active_group: Option<DeviceGroup>,
    /// 设备过滤输入框（按 IP / 设备名称 / 设备类型过滤当前分组列表）
    filter_input: Entity<InputState>,
    /// N3 改 IP 页内内联表单（Some = 正在填写新配置）
    ip_form: Option<IpForm>,
    /// 最近一次状态提示（中文）
    status: Option<SharedString>,
    /// 最近一次错误（中文，保留原始错误）
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

impl DeviceDiscoveryView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    /// 进页不自动发送发现报文、不自动下发写操作（合规：绝不静默发送）。
    pub fn new(
        devices: Entity<DeviceService>,
        adb: AdbService,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("设备发现页创建");
        let ip_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("指定设备 IP（可选，留空=广播发现）")
        });
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("按 IP / 设备名称 / 设备类型过滤…")
        });
        let mut view = Self {
            service: DeviceDiscoveryService::new(),
            adb,
            devices: devices.clone(),
            discovered: Vec::new(),
            checked: HashSet::new(),
            scanning: false,
            generation: 0,
            cancel_flag: None,
            opening: false,
            op_generation: 0,
            op_cancel: None,
            op_progress: None,
            op_status: HashMap::new(),
            ip_input,
            active_group: None,
            filter_input: filter_input.clone(),
            ip_form: None,
            status: None,
            error: None,
            _subs: Vec::new(),
        };
        // ADB 设备列表变化 → 刷新「ADB 已在线」辅助标记
        view._subs
            .push(cx.subscribe(&devices, |_, _, _event: &DeviceServiceEvent, cx| {
                cx.notify();
            }));
        // 过滤输入 → 重渲染（过滤在渲染时应用，不重新发起发现）
        view._subs.push(cx.subscribe_in(
            &filter_input,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        view
    }

    /// 离开页面（Root set_module 调用）：取消进行中的发现/写操作并丢弃
    /// 其结果（约束 3.4-9：非当前页面不采集数据）。
    pub fn deactivate(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.generation += 1;
        if self.scanning {
            self.scanning = false;
            self.status = Some("已离开页面，发现已取消".into());
        }
        if let Some(flag) = self.op_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.op_generation += 1;
        if self.opening {
            self.opening = false;
            self.op_progress = None;
            self.op_status.clear();
            self.status = Some("已离开页面，写操作已取消".into());
        }
        self.ip_form = None;
        cx.notify();
    }

    /// 发起一次设备发现（用户显式点击触发）。
    fn start_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening {
            operation_log::notify_warn(
                window,
                cx,
                "已有下发操作进行中，请等待完成或取消后再开始发现",
            );
            return;
        }
        // 新发现会替换设备列表：关闭旧的内联改 IP 表单，避免目标陈旧
        self.ip_form = None;
        let raw = self.ip_input.read(cx).value().trim().to_string();
        let targets = if raw.is_empty() {
            DeviceDiscoveryService::broadcast_targets()
        } else {
            match raw.parse::<Ipv4Addr>() {
                Ok(ip) => DeviceDiscoveryService::unicast_targets(ip),
                Err(_) => {
                    operation_log::notify_warn(
                        window,
                        cx,
                        format!("设备 IP 无效：{raw}（应为 IPv4，如 172.16.14.9；留空则广播发现）"),
                    );
                    return;
                }
            }
        };
        let target_desc = if raw.is_empty() {
            "受限广播 255.255.255.255:16666 与 :26666（普通系统/养老系统）".to_string()
        } else {
            format!("单播 {raw}:16666 与 :26666（普通系统/养老系统）")
        };

        // 取消上一轮（若有）并开启新代际：旧任务结果因代际不符被丢弃
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.generation += 1;
        let gen = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel.clone());
        self.scanning = true;
        self.error = None;
        self.status = Some(format!("正在发现设备（{target_desc}）…").into());
        tracing::info!("设备发现开始：{target_desc}（代际 {gen}）");
        operation_log::record(
            cx,
            OpLogLevel::Info,
            format!("设备发现：开始扫描（{target_desc}）"),
        );
        cx.notify();

        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let result = service
                .discover(&executor, targets, DEFAULT_COLLECT_WINDOW, cancel)
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                if view.generation != gen {
                    // 已离页或被新一轮取代：丢弃结果
                    return;
                }
                let was_cancelled = view
                    .cancel_flag
                    .as_ref()
                    .map(|flag| flag.load(Ordering::Relaxed))
                    .unwrap_or(false);
                view.scanning = false;
                view.cancel_flag = None;
                match result {
                    Ok(devices) => {
                        let count = devices.len();
                        let non_android = devices.iter().filter(|d| !d.is_operable()).count();
                        view.discovered = devices;
                        // 勾选集合只保留仍存在且可操作的设备（防陈旧勾选）
                        let discovered = view.discovered.clone();
                        view.checked.retain(|key| {
                            discovered
                                .iter()
                                .any(|d| d.dedup_key() == *key && d.is_operable())
                        });
                        // N2 逐台结果只保留仍在列表中的设备（防陈旧结果残留）
                        view.op_status.retain(|key, _| {
                            discovered.iter().any(|d| d.dedup_key() == *key)
                        });
                        let summary = if was_cancelled {
                            format!("已取消发现（已收集 {count} 台）")
                        } else if non_android > 0 {
                            format!("发现 {count} 台设备（其中非 Android {non_android} 台）")
                        } else {
                            format!("发现 {count} 台设备")
                        };
                        view.status = Some(summary.clone().into());
                        tracing::info!("设备发现完成：{summary}（代际 {gen}）");
                        operation_log::record(cx, OpLogLevel::Info, format!("设备发现：{summary}"));
                    }
                    Err(err) => {
                        let message = format!("设备发现失败：{err}");
                        view.error = Some(message.clone().into());
                        view.status = None;
                        tracing::warn!("{message}");
                        operation_log::notify_error(window, cx, message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 取消进行中的发现（软取消：置位后收集循环最多 100ms 内结束）。
    fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if !self.scanning {
            return;
        }
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        self.status = Some("正在取消发现…".into());
        tracing::info!("设备发现：用户请求取消");
        cx.notify();
    }

    /// 勾选/取消勾选一台设备（非 Android 设备不可勾选，D-043）。
    fn toggle_check(&mut self, key: String, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.checked.insert(key);
        } else {
            self.checked.remove(&key);
        }
        cx.notify();
    }

    /// 勾选/取消勾选当前可见列表（分组 Tab + 过滤后）的可操作设备；
    /// 非 Android 设备不可勾选（D-043）。已勾选但被当前 Tab/过滤隐藏的
    /// 设备保持原勾选状态不变。
    fn set_visible_checked(&mut self, keys: Vec<String>, select: bool, cx: &mut Context<Self>) {
        for key in keys {
            if select {
                self.checked.insert(key);
            } else {
                self.checked.remove(&key);
            }
        }
        cx.notify();
    }

    /// 清空全部勾选（含被当前 Tab/过滤隐藏的已选设备）。
    fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.checked.clear();
        cx.notify();
    }

    /// 检查是否允许发起写操作（OPEN_ADB / UPDATE_IP / RESTART_DEVICE）：
    /// 发现与写操作共用 UDP 套接字，须互斥（一方进行中时另一方禁用并提示）。
    fn write_op_blocked(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.scanning {
            operation_log::notify_warn(
                window,
                cx,
                "正在发现设备，请等待发现结束或取消后再执行下发操作",
            );
            return true;
        }
        if self.opening {
            operation_log::notify_warn(
                window,
                cx,
                "已有下发操作进行中，请等待完成或取消",
            );
            return true;
        }
        false
    }

    /// 当前已勾选且可操作的设备（按发现顺序，即列表顺序；批量打开 ADB /
    /// 批量改 IP / 批量重启共用）。
    fn checked_operable_devices(&self) -> Vec<DiscoveredDevice> {
        self.discovered
            .iter()
            .filter(|d| d.is_operable() && self.checked.contains(&d.dedup_key()))
            .cloned()
            .collect()
    }

    /// 单台设备「打开 ADB」二次确认（约束 3.5-2 / D-042：AlertDialog Danger
    /// 列出目标设备与全部下发参数；绝不静默发送，KI-019 同步回调打开）。
    fn confirm_open_adb_single(
        &mut self,
        device: DiscoveredDevice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !device.is_operable() {
            operation_log::notify_warn(window, cx, "非 Android 设备，不支持 ADB 操作");
            return;
        }
        if self.write_op_blocked(window, cx) {
            return;
        }
        if device.mac.trim().is_empty() {
            operation_log::notify_warn(
                window,
                cx,
                "目标 MAC 为空，已拒绝发送（写操作必须显式携带目标 MAC）",
            );
            return;
        }
        let this = cx.weak_entity();
        let device_for_ok = device.clone();
        let mac = device.mac.trim().to_string();
        let protocol_port = device.protocol_port;
        let connect_addr = adb_connect_addr(&device.ip);
        let name = device_display_name(&device);
        let type_label = device.type_label();
        let ip = device.ip.clone();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let device_for_ok = device_for_ok.clone();
            alert
                .title("打开设备 ADB 并自动连接？")
                .width(px(560.))
                .child(
                    Label::new(
                        "将通过 ITC UDP 协议向该设备下发 OPEN_ADB 命令开启网络调试端口（5555），随后自动执行 adb connect。该操作不重启设备；协议无鉴权，请确认目标无误。",
                    )
                    .text_sm()
                    .text_color(danger),
                )
                .description(format!(
                    "目标设备：{name}\n类型：{type_label}\nIP：{ip}\nUDP 端口：{protocol_port}\nMAC：{mac}\n\n下发参数：ACTIONCODE=MedicalRequestOpenAdb，CMD=MedicalServer，PHYSICAL_ADDRESS={mac}（单播目标 {ip}:{protocol_port}）\n自动连接：adb connect {connect_addr}"
                ))
                .show_cancel(true)
                .ok_text("确认打开 ADB")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let device = device_for_ok.clone();
                    let _ = this.update(cx, |view, cx| {
                        view.execute_open_adb(vec![device], cx)
                    });
                    true
                })
        });
    }

    /// 批量「打开 ADB」二次确认（D-043：仅勾选的可操作设备；逐台回显目标与
    /// 全部参数，非 Android 自动跳过）。
    fn confirm_open_adb_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.write_op_blocked(window, cx) {
            return;
        }
        let targets = self.checked_operable_devices();
        if targets.is_empty() {
            operation_log::notify_warn(window, cx, "请先勾选要打开 ADB 的设备");
            return;
        }
        // 防御：任一目标 MAC 为空即整批拒绝（绝不发送空 MAC 写报文）
        if targets.iter().any(|d| d.mac.trim().is_empty()) {
            operation_log::notify_warn(
                window,
                cx,
                "存在 MAC 为空的目标设备，已拒绝发送（写操作必须显式携带目标 MAC）",
            );
            return;
        }
        let count = targets.len();
        let non_android = self.discovered.iter().filter(|d| !d.is_operable()).count();
        let mut lines = String::new();
        for (ix, device) in targets.iter().enumerate() {
            lines.push_str(&format!(
                "{}. {}（{}） IP {} UDP 端口 {} MAC {}\n   下发 PHYSICAL_ADDRESS={}（单播 {}:{}），自动 adb connect {}\n",
                ix + 1,
                device_display_name(device),
                device.type_label(),
                device.ip,
                device.protocol_port,
                device.mac,
                device.mac,
                device.ip,
                device.protocol_port,
                adb_connect_addr(&device.ip),
            ));
        }
        let skip_note = if non_android > 0 {
            format!("\n非 Android 设备（{non_android} 台）不支持 ADB 操作，已自动跳过。")
        } else {
            String::new()
        };
        let description = format!(
            "将按顺序逐台下发（相邻设备间隔 ≥{}ms；单台最多尝试 {} 次、每次等待 {}ms、重试间隔 ≥{}ms），收到回执后自动 adb connect：\n{}下发参数：ACTIONCODE=MedicalRequestOpenAdb，CMD=MedicalServer，PHYSICAL_ADDRESS=<各自 MAC 原样回传>{skip_note}",
            BATCH_DEVICE_INTERVAL.as_millis(),
            COMMAND_MAX_ATTEMPTS,
            COMMAND_ATTEMPT_WAIT.as_millis(),
            COMMAND_RETRY_INTERVAL.as_millis(),
            lines,
        );
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let targets = targets.clone();
            alert
                .title(format!("批量打开 ADB 并自动连接（{count} 台）？"))
                .width(px(640.))
                .child(
                    Label::new(
                        "将按顺序逐台下发 OPEN_ADB 命令开启网络调试端口（5555），并在收到各台回执后自动执行 adb connect。该操作不重启设备；协议无鉴权，请核对下列全部目标。",
                    )
                    .text_sm()
                    .text_color(danger),
                )
                .description(description.clone())
                .show_cancel(true)
                .ok_text(format!("确认打开 {count} 台"))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let targets = targets.clone();
                    let _ = this.update(cx, |view, cx| view.execute_open_adb(targets, cx));
                    true
                })
        });
    }

    /// 执行 N2 操作：串行逐台下发 OPEN_ADB（每台带各自目标 MAC，单播设备
    /// ip:16666）→ 收到回执后自动 `adb connect <IP>:5555`（短暂重试）→
    /// 逐台结果回写列表行并写 operation_log；批量相邻两台间隔 ≥300ms。
    /// 取消/离页置位取消标志，代际号变化后旧结果自行丢弃。
    fn execute_open_adb(&mut self, devices: Vec<DiscoveredDevice>, cx: &mut Context<Self>) {
        if devices.is_empty() || self.opening {
            return;
        }
        // 防御：空 MAC 整批拒绝（硬性安全规则：绝不发送空 MAC 写报文）
        if devices.iter().any(|d| d.mac.trim().is_empty()) {
            self.error =
                Some("存在 MAC 为空的目标设备，已拒绝发送（写操作必须显式携带目标 MAC）".into());
            cx.notify();
            return;
        }
        if let Some(flag) = self.op_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.op_generation += 1;
        let gen = self.op_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.op_cancel = Some(cancel.clone());
        self.opening = true;
        self.error = None;
        self.checked.clear();
        for device in &devices {
            self.op_status
                .insert(device.dedup_key(), DeviceOpenState::Opening);
        }
        let total = devices.len();
        let targets_summary: Vec<String> = devices
            .iter()
            .map(|d| {
                format!(
                    "{}（{}） IP {} UDP 端口 {} MAC {}",
                    device_display_name(d),
                    d.type_label(),
                    d.ip,
                    d.protocol_port,
                    d.mac
                )
            })
            .collect();
        self.op_progress = Some(format!("正在打开 ADB（0/{total}）…").into());
        tracing::info!("打开 ADB 开始：共 {total} 台（代际 {gen}）");
        operation_log::record(
            cx,
            OpLogLevel::Info,
            format!(
                "设备发现：下发 OPEN_ADB（共 {total} 台，ACTIONCODE=MedicalRequestOpenAdb，CMD=MedicalServer）：{}",
                targets_summary.join("；")
            ),
        );
        cx.notify();

        let service = self.service.clone();
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let mut ok_count = 0usize;
            let mut fail_count = 0usize;
            let mut cancelled_count = 0usize;
            for (ix, device) in devices.iter().enumerate() {
                let key = device.dedup_key();
                let name = device_display_name(device);
                let type_label = device.type_label();
                let mac = device.mac.trim().to_string();
                // 批量相邻两台间隔 ≥300ms（首台不等；可被取消打断）
                if ix > 0 && !cancel.load(Ordering::Relaxed) {
                    executor.timer(BATCH_DEVICE_INTERVAL).await;
                }
                let current = this
                    .update(cx, |view, _| view.op_generation == gen)
                    .unwrap_or(false);
                if !current {
                    return;
                }
                if cancel.load(Ordering::Relaxed) {
                    cancelled_count += 1;
                    let _ = this.update(cx, |view, cx| {
                        view.op_status
                            .insert(key.clone(), DeviceOpenState::Cancelled);
                        cx.notify();
                    });
                    continue;
                }
                let _ = this.update(cx, |view, cx| {
                    view.op_progress = Some(
                        format!("正在打开 ADB（{}/{}）：{}…", ix + 1, total, name).into(),
                    );
                    view.op_status
                        .insert(key.clone(), DeviceOpenState::Opening);
                    cx.notify();
                });

                // 1) UDP 下发 OPEN_ADB 并等待回执（重试 3 次、间隔 ≥2s、可取消）
                let result = service
                    .open_adb(
                        &executor,
                        &device.ip,
                        &device.mac,
                        device.protocol_port,
                        cancel.clone(),
                    )
                    .await;
                let current = this
                    .update(cx, |view, _| view.op_generation == gen)
                    .unwrap_or(false);
                if !current {
                    return;
                }
                match result {
                    Ok(CommandStatus::Receipt) => {
                        // 2) 收到回执：自动 adb connect <IP>:5555（短暂重试）
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Connecting);
                            view.op_progress = Some(
                                format!(
                                    "已收到回执，正在连接 ADB（{}/{}）：{}…",
                                    ix + 1,
                                    total,
                                    name
                                )
                                .into(),
                            );
                            cx.notify();
                        });
                        let host_port = adb_connect_addr(&device.ip);
                        let connect_result =
                            connect_adb_with_retry(&adb, &host_port, &cancel, &executor).await;
                        let current = this
                            .update(cx, |view, _| view.op_generation == gen)
                            .unwrap_or(false);
                        if !current {
                            return;
                        }
                        match connect_result {
                            Ok(detail) => {
                                ok_count += 1;
                                tracing::info!(
                                    "打开 ADB 成功：{name}（{host_port}）：{detail}"
                                );
                                let _ = this.update(cx, |view, cx| {
                                    view.op_status.insert(
                                        key.clone(),
                                        DeviceOpenState::Connected(detail.clone()),
                                    );
                                    operation_log::record(
                                        cx,
                                        OpLogLevel::Success,
                                        format!(
                                            "设备发现：OPEN_ADB 成功（{name} {type_label} MAC {mac}）：已收到回执并连接 {host_port}（{detail}）"
                                        ),
                                    );
                                    cx.notify();
                                });
                            }
                            Err(reason) => {
                                if cancel.load(Ordering::Relaxed) {
                                    // 用户在自动连接阶段取消：记为已取消而非连接失败
                                    cancelled_count += 1;
                                    tracing::info!(
                                        "打开 ADB 已取消（已收到回执，连接阶段中止）：{name}（{host_port}）"
                                    );
                                    let _ = this.update(cx, |view, cx| {
                                        view.op_status.insert(
                                            key.clone(),
                                            DeviceOpenState::Cancelled,
                                        );
                                        operation_log::record(
                                            cx,
                                            OpLogLevel::Warning,
                                            format!(
                                                "设备发现：OPEN_ADB 已收到回执（{name} {type_label} MAC {mac}），但自动 adb connect {host_port} 被用户取消或离页中止"
                                            ),
                                        );
                                        cx.notify();
                                    });
                                } else {
                                    fail_count += 1;
                                    tracing::warn!(
                                        "打开 ADB 后连接失败：{name}（{host_port}）：{reason}"
                                    );
                                    let state_reason = format!(
                                        "已收到设备回执，但自动 adb connect 失败：{reason}"
                                    );
                                    let _ = this.update(cx, |view, cx| {
                                        view.op_status.insert(
                                            key.clone(),
                                            DeviceOpenState::Failed(state_reason.clone()),
                                        );
                                        operation_log::record(
                                            cx,
                                            OpLogLevel::Error,
                                            format!(
                                                "设备发现：OPEN_ADB 已收到回执（{name} {type_label} MAC {mac}），但 adb connect {host_port} 失败：{reason}"
                                            ),
                                        );
                                        cx.notify();
                                    });
                                }
                            }
                        }
                    }
                    Ok(CommandStatus::Timeout) => {
                        fail_count += 1;
                        let reason = format!(
                            "未收到设备回执（最多尝试 {COMMAND_MAX_ATTEMPTS} 次，每次等待 {} 秒、重试间隔 ≥{} 秒；请确认设备内 ITC 医护 App 正在运行、网络可达）",
                            COMMAND_ATTEMPT_WAIT.as_secs_f32(),
                            COMMAND_RETRY_INTERVAL.as_secs_f32(),
                        );
                        tracing::warn!(
                            "打开 ADB 超时：{name} MAC {mac}：{reason}"
                        );
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Failed(reason.clone()));
                            operation_log::record(
                                cx,
                                OpLogLevel::Error,
                                format!(
                                    "设备发现：OPEN_ADB 超时无响应（{name} {type_label} IP {} MAC {mac}）：{reason}",
                                    device.ip
                                ),
                            );
                            cx.notify();
                        });
                    }
                    Ok(CommandStatus::Cancelled) => {
                        cancelled_count += 1;
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Cancelled);
                            cx.notify();
                        });
                    }
                    Err(err) => {
                        fail_count += 1;
                        let reason = format!("下发 OPEN_ADB 失败：{err}");
                        tracing::warn!("打开 ADB 失败：{name} MAC {mac}：{err}");
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Failed(reason.clone()));
                            operation_log::record(
                                cx,
                                OpLogLevel::Error,
                                format!(
                                    "设备发现：{reason}（{name} {type_label} IP {} MAC {mac}）",
                                    device.ip
                                ),
                            );
                            cx.notify();
                        });
                    }
                }
            }
            // 3) 收尾：回写汇总状态 + 通知（按代际号丢弃过期结果）
            let _ = this.update_in(cx, |view, window, cx| {
                if view.op_generation != gen {
                    return;
                }
                view.opening = false;
                view.op_cancel = None;
                view.op_progress = None;
                let summary = if cancelled_count > 0 && ok_count == 0 && fail_count == 0 {
                    format!("打开 ADB 已取消（共 {total} 台）")
                } else if cancelled_count > 0 {
                    format!(
                        "打开 ADB 已取消：成功 {ok_count} 台、失败 {fail_count} 台、取消 {cancelled_count} 台（共 {total} 台）"
                    )
                } else if fail_count == 0 {
                    format!("打开 ADB 完成：成功 {ok_count} 台（已自动 adb connect）")
                } else if ok_count == 0 {
                    format!("打开 ADB 失败：{fail_count} 台均未成功（共 {total} 台）")
                } else {
                    format!(
                        "打开 ADB 部分成功：成功 {ok_count} 台、失败 {fail_count} 台（共 {total} 台）"
                    )
                };
                view.status = Some(summary.clone().into());
                tracing::info!("打开 ADB 结束：{summary}");
                operation_log::record(cx, OpLogLevel::Info, format!("设备发现：{summary}"));
                if cancelled_count > 0 {
                    operation_log::notify_warn(window, cx, summary);
                } else if fail_count == 0 {
                    operation_log::notify_success(window, cx, summary);
                } else if ok_count == 0 {
                    operation_log::notify_error(window, cx, summary);
                } else {
                    operation_log::notify_warn(window, cx, summary);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 取消进行中的写操作（OPEN_ADB / UPDATE_IP / RESTART_DEVICE 共用；
    /// 软取消：置位后单台当前等待最多 100ms 内结束，剩余设备在线程内标记已取消）。
    fn cancel_write_op(&mut self, cx: &mut Context<Self>) {
        if !self.opening {
            return;
        }
        if let Some(flag) = &self.op_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        self.op_progress = Some("正在取消操作…".into());
        tracing::info!("写操作：用户请求取消");
        cx.notify();
    }

    // ================= N3：改 IP 与重启 =================

    /// 打开单台「改 IP」内联表单（预填当前 IP / 掩码 / 网关 / DNS，便于微调
    /// 或仅改网关/DNS；当前配置会随确认框与操作日志记录以便回滚）。
    fn open_ip_form_single(
        &mut self,
        device: DiscoveredDevice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !device.is_operable() {
            operation_log::notify_warn(window, cx, "非 Android 设备，不支持 ADB 操作");
            return;
        }
        if self.write_op_blocked(window, cx) {
            return;
        }
        let ip_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("新 IP（如 172.16.14.30）")
                .default_value(device.ip.trim().to_string())
        });
        let mask_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("子网掩码（如 255.255.255.0）")
                .default_value(device.mask.trim().to_string())
        });
        let gateway_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("网关（如 172.16.14.254）")
                .default_value(device.gateway.trim().to_string())
        });
        let dns_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("DNS（如 8.8.8.8）")
                .default_value(device.dns.trim().to_string())
        });
        self.ip_form = Some(IpForm {
            mode: IpFormMode::Single(device),
            ip_input,
            mask_input,
            gateway_input,
            dns_input,
            error: None,
        });
        cx.notify();
    }

    /// 打开批量「改 IP」内联表单（用户选定「基准 IP + 自动递增」：
    /// 按已勾选设备顺序逐台 +1；掩码/网关/DNS 沿用首台当前值，可修改）。
    fn open_ip_form_batch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.write_op_blocked(window, cx) {
            return;
        }
        let targets = self.checked_operable_devices();
        if targets.is_empty() {
            operation_log::notify_warn(window, cx, "请先勾选要改 IP 的设备（仅 Android 设备）");
            return;
        }
        let first = &targets[0];
        let ip_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("基准 IP（如 172.16.14.30，按顺序逐台 +1）")
        });
        let mask_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("子网掩码（如 255.255.255.0）")
                .default_value(first.mask.trim().to_string())
        });
        let gateway_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("网关（如 172.16.14.254）")
                .default_value(first.gateway.trim().to_string())
        });
        let dns_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("DNS（如 8.8.8.8）")
                .default_value(first.dns.trim().to_string())
        });
        self.ip_form = Some(IpForm {
            mode: IpFormMode::Batch { targets },
            ip_input,
            mask_input,
            gateway_input,
            dns_input,
            error: None,
        });
        cx.notify();
    }

    /// 收起改 IP 内联表单（不发送任何报文）。
    fn cancel_ip_form(&mut self, cx: &mut Context<Self>) {
        if self.ip_form.take().is_some() {
            tracing::info!("设备发现：取消改 IP 表单（未发送报文）");
            cx.notify();
        }
    }

    /// 改 IP 表单「下一步」：校验 → 打开 AlertDialog Danger 二次确认
    /// （单台回显旧/新配置与全部参数；批量逐台预览原 IP → 新 IP）。
    /// 校验失败只更新表单内错误，不弹窗、不发送。
    fn confirm_ip_form_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.ip_form.as_ref() else {
            return;
        };
        if self.write_op_blocked(window, cx) {
            return;
        }
        let mode = form.mode.clone();
        let ip_raw = form.ip_input.read(cx).value().to_string();
        let mask_raw = form.mask_input.read(cx).value().to_string();
        let gateway_raw = form.gateway_input.read(cx).value().to_string();
        let dns_raw = form.dns_input.read(cx).value().to_string();

        let prepared: Result<(Vec<N3Task>, bool), String> = (|| {
            match mode {
                IpFormMode::Single(device) => {
                    let config =
                        UpdateIpConfig::parse(&ip_raw, &mask_raw, &gateway_raw, &dns_raw)?;
                    // 组包前校验全部必需字段（MAC / DEVICE_NAME / DEVICE_TYPE 回显）
                    build_update_ip_packet(
                        &device.mac,
                        &config,
                        &device.name,
                        &device.device_type,
                    )?;
                    let target_macs = vec![device.dedup_key()];
                    if let Some(conflict) = ip_conflicts_with_other_device(
                        &config.ip,
                        &self.discovered,
                        &target_macs,
                    ) {
                        return Err(format!(
                            "新 IP {0} 与已发现的其他设备当前 IP 冲突：{conflict}（请更换地址）",
                            config.ip
                        ));
                    }
                    Ok((
                        vec![N3Task {
                            device,
                            action: N3Action::UpdateIp(config),
                        }],
                        false,
                    ))
                }
                IpFormMode::Batch { targets } => {
                    let configs = plan_incremental_ip_batch(
                        &ip_raw,
                        &mask_raw,
                        &gateway_raw,
                        &dns_raw,
                        targets.len(),
                    )?;
                    let target_macs: Vec<String> =
                        targets.iter().map(|d| d.dedup_key()).collect();
                    let mut tasks = Vec::with_capacity(targets.len());
                    for (ix, (device, config)) in targets.into_iter().zip(configs).enumerate() {
                        build_update_ip_packet(
                            &device.mac,
                            &config,
                            &device.name,
                            &device.device_type,
                        )
                        .map_err(|err| {
                            format!("第 {} 台（{}）：{err}", ix + 1, device_display_name(&device))
                        })?;
                        if let Some(conflict) = ip_conflicts_with_other_device(
                            &config.ip,
                            &self.discovered,
                            &target_macs,
                        ) {
                            return Err(format!(
                                "第 {} 台（{}）新 IP {} 与已发现的其他设备当前 IP 冲突：{conflict}（请更换基准 IP）",
                                ix + 1,
                                device_display_name(&device),
                                config.ip
                            ));
                        }
                        tasks.push(N3Task {
                            device,
                            action: N3Action::UpdateIp(config),
                        });
                    }
                    Ok((tasks, true))
                }
            }
        })();
        let (tasks, is_batch) = match prepared {
            Ok(value) => value,
            Err(message) => {
                if let Some(form) = self.ip_form.as_mut() {
                    form.error = Some(message.clone().into());
                }
                tracing::warn!("设备发现：改 IP 表单校验失败：{message}");
                cx.notify();
                return;
            }
        };
        let count = tasks.len();
        // D-053：新 IP 与网关不同网段不阻断，但确认框醒目提示（现网存在
        // 172.16.14.x/24 + 网关 172.16.15.254 的真实配置）
        let subnet_warning: Option<String> = tasks.iter().find_map(|task| match &task.action {
            N3Action::UpdateIp(config) => config.subnet_warning(),
            N3Action::Restart => None,
        });
        if let Some(warning) = &subnet_warning {
            tracing::warn!("设备发现：改 IP 确认前网段提示：{warning}");
        }
        let this = cx.weak_entity();
        let tasks_for_ok = tasks.clone();
        let description = if is_batch {
            let mut lines = String::new();
            let first_new = match &tasks[0].action {
                N3Action::UpdateIp(config) => config.clone(),
                N3Action::Restart => unreachable!("改 IP 表单只会生成 UPDATE_IP 任务"),
            };
            for (ix, task) in tasks.iter().enumerate() {
                if let N3Action::UpdateIp(config) = &task.action {
                    lines.push_str(&format!(
                        "{}. {}（{}） MAC {}：原 IP {} → 新 IP {}（掩码 {} / 网关 {} / DNS {}）\n",
                        ix + 1,
                        device_display_name(&task.device),
                        task.device.type_label(),
                        task.device.mac,
                        task.device.ip,
                        config.ip,
                        config.mask,
                        config.gateway,
                        config.dns,
                    ));
                }
            }
            format!(
                "批量改 IP（基准 IP + 自动递增，共 {count} 台）。将按下列顺序逐台下发 UPDATE_IP（相邻设备间隔 ≥{}ms；单台最多尝试 {} 次、每次等待 {}ms、重试间隔 ≥{}ms）：\n{lines}\n下发参数：ACTIONCODE=MedicalModifyNet，CMD=MedicalServer，PHYSICAL_ADDRESS_0=<各自 MAC>，IP_0=<逐台新 IP>，MASK_0={}，GATEWAY_0={}，DNS_0={}，DEVICE_NAME=<回显设备原名称>，DEVICE_TYPE=<回显设备原类型>\n旧配置（每台原 IP/掩码/网关/DNS）与全部新配置将写入操作日志以便回滚。\n设备改完 IP 后必然重启且可能来不及回执；重启后原 adb connect 地址失效，请按各自新 IP 重新发现并连接。",
                BATCH_DEVICE_INTERVAL.as_millis(),
                COMMAND_MAX_ATTEMPTS,
                COMMAND_ATTEMPT_WAIT.as_millis(),
                COMMAND_RETRY_INTERVAL.as_millis(),
                first_new.mask,
                first_new.gateway,
                first_new.dns,
            )
        } else {
            let task = &tasks[0];
            let device = &task.device;
            let config = match &task.action {
                N3Action::UpdateIp(config) => config,
                N3Action::Restart => unreachable!("改 IP 表单只会生成 UPDATE_IP 任务"),
            };
            format!(
                "目标设备：{}（{}）\nMAC：{}\n下发目标（旧 IP）：{}:{}\n\n当前配置（已记入操作日志，可用于回滚）：\n  IP {} / 掩码 {} / 网关 {} / DNS {}\n新配置：\n  IP {} / 掩码 {} / 网关 {} / DNS {}\n\n下发参数：ACTIONCODE=MedicalModifyNet，CMD=MedicalServer，PHYSICAL_ADDRESS_0={}，IP_0={}，MASK_0={}，GATEWAY_0={}，DNS_0={}，DEVICE_NAME={}，DEVICE_TYPE={}\n重试：最多 {} 次、每次等待 {}ms、重试间隔 ≥{}ms\n提示：设备将立即重启；原 adb connect 地址失效，请按新 IP {} 重新发现并连接。",
                device_display_name(device),
                device.type_label(),
                device.mac,
                device.ip,
                device.protocol_port,
                device.ip,
                device.mask,
                device.gateway,
                device.dns,
                config.ip,
                config.mask,
                config.gateway,
                config.dns,
                device.mac,
                config.ip,
                config.mask,
                config.gateway,
                config.dns,
                device.name.trim(),
                device.device_type.trim(),
                COMMAND_MAX_ATTEMPTS,
                COMMAND_ATTEMPT_WAIT.as_millis(),
                COMMAND_RETRY_INTERVAL.as_millis(),
                config.ip,
            )
        };
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let warning_color = cx.theme().warning;
            let this = this.clone();
            let tasks_for_ok = tasks_for_ok.clone();
            let subnet_warning = subnet_warning.clone();
            alert
                .title(if is_batch {
                    format!("批量修改设备 IP 并重启设备（{count} 台）？")
                } else {
                    "修改设备 IP 并重启设备？".to_string()
                })
                .width(px(if is_batch { 720. } else { 620. }))
                .child(
                    Label::new(
                        "将通过 ITC UDP 协议向设备下发 UPDATE_IP（MedicalModifyNet）修改网络配置。设备端对参数无任何校验，且改完必然重启（异常路径也重启）；IP/掩码/网关配错将导致设备失联、需现场救砖。请逐项核对下列地址与参数。",
                    )
                    .text_sm()
                    .text_color(danger),
                )
                .when_some(subnet_warning, |this, warning| {
                    this.child(
                        Label::new(format!("网段提示（不影响下发，请自行确认网关可达）：{warning}"))
                            .text_sm()
                            .text_color(warning_color),
                    )
                })
                .description(description.clone())
                .show_cancel(true)
                .ok_text(if is_batch {
                    format!("确认修改 {count} 台 IP 并重启")
                } else {
                    "确认修改 IP 并重启".to_string()
                })
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let tasks = tasks_for_ok.clone();
                    let _ = this.update(cx, |view, cx| {
                        // 已二次确认：关闭表单并串行下发
                        view.ip_form = None;
                        view.execute_n3_batch(tasks, cx);
                    });
                    true
                })
        });
    }

    /// 单台「重启」确认（AlertDialog Danger：回显目标设备与全部参数）。
    fn confirm_restart_single(
        &mut self,
        device: DiscoveredDevice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !device.is_operable() {
            operation_log::notify_warn(window, cx, "非 Android 设备，不支持 ADB 操作");
            return;
        }
        if self.write_op_blocked(window, cx) {
            return;
        }
        if device.mac.trim().is_empty() || build_restart_device_packet(&device.mac).is_none() {
            operation_log::notify_warn(
                window,
                cx,
                "目标 MAC 为空或非法，已拒绝发送（空 MAC 的 RESTART_DEVICE 会重启全网所有设备）",
            );
            return;
        }
        let this = cx.weak_entity();
        let task_for_ok = N3Task {
            device: device.clone(),
            action: N3Action::Restart,
        };
        let mac = device.mac.trim().to_string();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let task_for_ok = task_for_ok.clone();
            alert
                .title("重启该设备？")
                .width(px(580.))
                .child(
                    Label::new(
                        "将通过 ITC UDP 协议向设备下发 RESTART_DEVICE（MedicalRequestReboot）指令，设备将立即重启（医疗终端会短暂离线）。指令强制携带目标 MAC，仅命中所列设备；协议无鉴权，请确认目标无误。",
                    )
                    .text_sm()
                    .text_color(danger),
                )
                .description(format!(
                    "目标设备：{}（{}）\nIP：{}\nUDP 端口：{}\nMAC：{}\n\n下发参数：ACTIONCODE=MedicalRequestReboot，CMD=MedicalServer，PHYSICAL_ADDRESS={}（单播目标 {}:{}）\n重试：最多 {} 次、每次等待 {}ms、重试间隔 ≥{}ms；设备重启可能来不及回执，此时按「已发送未收到回执」记录。",
                    device_display_name(&device),
                    device.type_label(),
                    device.ip,
                    device.protocol_port,
                    device.mac,
                    mac,
                    device.ip,
                    device.protocol_port,
                    COMMAND_MAX_ATTEMPTS,
                    COMMAND_ATTEMPT_WAIT.as_millis(),
                    COMMAND_RETRY_INTERVAL.as_millis(),
                ))
                .show_cancel(true)
                .ok_text("确认重启")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let task = task_for_ok.clone();
                    let _ = this.update(cx, |view, cx| view.execute_n3_batch(vec![task], cx));
                    true
                })
        });
    }

    /// 批量「重启」确认（最强二次确认：逐台列出目标设备名称/类型/IP/UDP
    /// 端口/MAC，空 MAC 整批拒绝）。
    fn confirm_restart_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.write_op_blocked(window, cx) {
            return;
        }
        let targets = self.checked_operable_devices();
        if targets.is_empty() {
            operation_log::notify_warn(window, cx, "请先勾选要重启的设备");
            return;
        }
        if targets
            .iter()
            .any(|d| d.mac.trim().is_empty() || build_restart_device_packet(&d.mac).is_none())
        {
            operation_log::notify_warn(
                window,
                cx,
                "存在 MAC 为空或非法的目标设备，已整批拒绝发送（空 MAC 的 RESTART_DEVICE 会重启全网所有设备）",
            );
            return;
        }
        let count = targets.len();
        let mut lines = String::new();
        for (ix, device) in targets.iter().enumerate() {
            lines.push_str(&format!(
                "{}. {}（{}） IP {} UDP 端口 {} MAC {}\n",
                ix + 1,
                device_display_name(device),
                device.type_label(),
                device.ip,
                device.protocol_port,
                device.mac,
            ));
        }
        let description = format!(
            "将按顺序逐台下发 RESTART_DEVICE（相邻设备间隔 ≥{}ms；单台最多尝试 {} 次、每次等待 {}ms、重试间隔 ≥{}ms）：\n{lines}\n下发参数：ACTIONCODE=MedicalRequestReboot，CMD=MedicalServer，PHYSICAL_ADDRESS=<各自 MAC 原样回传，单播各自 IP:端口>\n设备会立即重启并短暂离线；重启可能来不及回执，未收到回执时按「已发送未收到回执」记录。",
            BATCH_DEVICE_INTERVAL.as_millis(),
            COMMAND_MAX_ATTEMPTS,
            COMMAND_ATTEMPT_WAIT.as_millis(),
            COMMAND_RETRY_INTERVAL.as_millis(),
        );
        let this = cx.weak_entity();
        let tasks: Vec<N3Task> = targets
            .into_iter()
            .map(|device| N3Task {
                device,
                action: N3Action::Restart,
            })
            .collect();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let tasks = tasks.clone();
            alert
                .title(format!("批量重启设备（{count} 台）？"))
                .width(px(660.))
                .child(
                    Label::new(
                        "将向下列每一台设备下发 RESTART_DEVICE（MedicalRequestReboot）指令，所有设备会立即重启（约造成全部目标短暂离线）。请逐台核对名称、IP 与 MAC；协议无鉴权且不可撤销。",
                    )
                    .text_sm()
                    .text_color(danger),
                )
                .description(description.clone())
                .show_cancel(true)
                .ok_text(format!("确认重启 {count} 台"))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let tasks = tasks.clone();
                    let _ = this.update(cx, |view, cx| view.execute_n3_batch(tasks, cx));
                    true
                })
        });
    }

    /// 执行 N3 批量写操作（UPDATE_IP 或 RESTART_DEVICE）：串行逐台下发，
    /// 相邻间隔 ≥300ms、可取消；逐台回写列表行并写 operation_log（含旧/新
    /// 配置）；默认重试 3 次/等待 1.5s/间隔 ≥2s；收到回执记已确认，超时无回执
    /// 记「已发送未收到回执（设备可能已重启）」。
    fn execute_n3_batch(&mut self, tasks: Vec<N3Task>, cx: &mut Context<Self>) {
        if tasks.is_empty() || self.opening {
            return;
        }
        // 防御 1：任一目标 MAC 为空/非法整批拒绝（空 MAC 的 RESTART_DEVICE 会重启全网）
        if tasks
            .iter()
            .any(|t| t.device.mac.trim().is_empty())
        {
            self.error =
                Some("存在 MAC 为空的目标设备，已拒绝发送（写操作必须显式携带目标 MAC）".into());
            cx.notify();
            return;
        }
        // 防御 2：UPDATE_IP 任务再次校验必需字段（MAC/DEVICE_NAME/DEVICE_TYPE/配置）
        if let Some(err) = tasks.iter().enumerate().find_map(|(ix, task)| {
            match &task.action {
                N3Action::UpdateIp(config) => {
                    build_update_ip_packet(
                        &task.device.mac,
                        config,
                        &task.device.name,
                        &task.device.device_type,
                    )
                    .err()
                    .map(|msg| {
                        format!(
                            "第 {} 台（{}）{msg}",
                            ix + 1,
                            device_display_name(&task.device)
                        )
                    })
                }
                N3Action::Restart => build_restart_device_packet(&task.device.mac)
                    .is_none()
                    .then(|| {
                        format!(
                            "第 {} 台（{}）目标 MAC 为空或非法，已拒绝发送",
                            ix + 1,
                            device_display_name(&task.device)
                        )
                    }),
            }
        }) {
            self.error = Some(format!("已拒绝发送：{err}").into());
            cx.notify();
            return;
        }
        let is_update_ip = matches!(&tasks[0].action, N3Action::UpdateIp(_));
        let action_label = if is_update_ip {
            "UPDATE_IP"
        } else {
            "RESTART_DEVICE"
        };
        let action_code = if is_update_ip {
            "MedicalModifyNet"
        } else {
            "MedicalRequestReboot"
        };
        let total = tasks.len();

        if let Some(flag) = self.op_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.op_generation += 1;
        let gen = self.op_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.op_cancel = Some(cancel.clone());
        self.opening = true;
        self.error = None;
        self.ip_form = None;
        self.checked.clear();
        for task in &tasks {
            let key = task.device.dedup_key();
            let initial = match &task.action {
                N3Action::UpdateIp(_) => DeviceOpenState::UpdatingIp,
                N3Action::Restart => DeviceOpenState::Restarting,
            };
            self.op_status.insert(key, initial);
        }
        self.op_progress = Some(
            if is_update_ip {
                format!("正在修改 IP（0/{total}）…")
            } else {
                format!("正在重启设备（0/{total}）…")
            }
            .into(),
        );

        // 发送前记录目标与完整配置（UPDATE_IP 含旧配置以便回滚）
        let targets_summary: Vec<String> = tasks
            .iter()
            .map(|task| match &task.action {
                N3Action::UpdateIp(config) => format!(
                    "{}（{}） MAC {}：旧配置 IP {} / 掩码 {} / 网关 {} / DNS {} → 新配置 IP {} / 掩码 {} / 网关 {} / DNS {}（DEVICE_NAME={}，DEVICE_TYPE={}）",
                    device_display_name(&task.device),
                    task.device.type_label(),
                    task.device.mac,
                    task.device.ip,
                    task.device.mask,
                    task.device.gateway,
                    task.device.dns,
                    config.ip,
                    config.mask,
                    config.gateway,
                    config.dns,
                    task.device.name.trim(),
                    task.device.device_type.trim(),
                ),
                N3Action::Restart => format!(
                    "{}（{}） IP {} UDP 端口 {} MAC {}",
                    device_display_name(&task.device),
                    task.device.type_label(),
                    task.device.ip,
                    task.device.protocol_port,
                    task.device.mac,
                ),
            })
            .collect();
        let subnet_note = tasks
            .iter()
            .find_map(|task| match &task.action {
                N3Action::UpdateIp(config) => config.subnet_warning(),
                N3Action::Restart => None,
            })
            .map(|warning| format!("；网段提示：{warning}"))
            .unwrap_or_default();
        tracing::info!("{action_label} 开始：共 {total} 台（代际 {gen}）");
        operation_log::record(
            cx,
            OpLogLevel::Info,
            format!(
                "设备发现：下发 {action_label}（共 {total} 台，ACTIONCODE={action_code}，CMD=MedicalServer）：{}{subnet_note}",
                targets_summary.join("；")
            ),
        );
        cx.notify();

        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let mut acked = 0usize;
            let mut unacked = 0usize;
            let mut failed = 0usize;
            let mut cancelled_count = 0usize;
            for (ix, task) in tasks.iter().enumerate() {
                let key = task.device.dedup_key();
                let name = device_display_name(&task.device);
                let type_label = task.device.type_label();
                let mac = task.device.mac.trim().to_string();
                // 批量相邻两台间隔 ≥300ms（首台不等；可被取消打断）
                if ix > 0 && !cancel.load(Ordering::Relaxed) {
                    executor.timer(BATCH_DEVICE_INTERVAL).await;
                }
                let current = this
                    .update(cx, |view, _| view.op_generation == gen)
                    .unwrap_or(false);
                if !current {
                    return;
                }
                if cancel.load(Ordering::Relaxed) {
                    cancelled_count += 1;
                    let _ = this.update(cx, |view, cx| {
                        view.op_status
                            .insert(key.clone(), DeviceOpenState::Cancelled);
                        cx.notify();
                    });
                    continue;
                }
                let (active_state, progress_text) = match &task.action {
                    N3Action::UpdateIp(_) => (
                        DeviceOpenState::UpdatingIp,
                        format!("正在修改 IP（{}/{}）：{}…", ix + 1, total, name),
                    ),
                    N3Action::Restart => (
                        DeviceOpenState::Restarting,
                        format!("正在重启设备（{}/{}）：{}…", ix + 1, total, name),
                    ),
                };
                let _ = this.update(cx, |view, cx| {
                    view.op_progress = Some(progress_text.into());
                    view.op_status.insert(key.clone(), active_state);
                    cx.notify();
                });

                let result = match &task.action {
                    N3Action::UpdateIp(config) => {
                        service
                            .update_ip(
                                &executor,
                                &task.device.ip,
                                &task.device.mac,
                                config.clone(),
                                &task.device.name,
                                &task.device.device_type,
                                task.device.protocol_port,
                                cancel.clone(),
                            )
                            .await
                    }
                    N3Action::Restart => {
                        service
                            .restart_device(
                                &executor,
                                &task.device.ip,
                                &task.device.mac,
                                task.device.protocol_port,
                                cancel.clone(),
                            )
                            .await
                    }
                };
                let current = this
                    .update(cx, |view, _| view.op_generation == gen)
                    .unwrap_or(false);
                if !current {
                    return;
                }
                match result {
                    Ok(CommandStatus::Receipt) => {
                        acked += 1;
                        match &task.action {
                            N3Action::UpdateIp(config) => {
                                let new_ip = config.ip.clone();
                                tracing::info!(
                                    "UPDATE_IP 成功：{name} MAC {mac} {} → {new_ip}（已收到回执，设备将重启）",
                                    task.device.ip
                                );
                                let _ = this.update(cx, |view, cx| {
                                    view.op_status.insert(
                                        key.clone(),
                                        DeviceOpenState::IpAcked(new_ip.clone()),
                                    );
                                    operation_log::record(
                                        cx,
                                        OpLogLevel::Success,
                                        format!(
                                            "设备发现：UPDATE_IP 已收到回执（{name} {type_label} MAC {mac}）：旧配置 IP {} / 掩码 {} / 网关 {} / DNS {} → 新配置 IP {} / 掩码 {} / 网关 {} / DNS {}；设备将重启，请按新 IP {new_ip} 重新发现/连接",
                                            task.device.ip,
                                            task.device.mask,
                                            task.device.gateway,
                                            task.device.dns,
                                            config.ip,
                                            config.mask,
                                            config.gateway,
                                            config.dns,
                                        ),
                                    );
                                    cx.notify();
                                });
                            }
                            N3Action::Restart => {
                                tracing::info!(
                                    "RESTART_DEVICE 成功：{name} MAC {mac}（已收到回执，设备将重启）"
                                );
                                let _ = this.update(cx, |view, cx| {
                                    view.op_status
                                        .insert(key.clone(), DeviceOpenState::RestartAcked);
                                    operation_log::record(
                                        cx,
                                        OpLogLevel::Success,
                                        format!(
                                            "设备发现：RESTART_DEVICE 已收到回执（{name} {type_label} IP {} MAC {mac}），设备将重启",
                                            task.device.ip
                                        ),
                                    );
                                    cx.notify();
                                });
                            }
                        }
                    }
                    Ok(CommandStatus::Timeout) => {
                        unacked += 1;
                        match &task.action {
                            N3Action::UpdateIp(config) => {
                                let new_ip = config.ip.clone();
                                tracing::warn!(
                                    "UPDATE_IP 未收到回执：{name} MAC {mac} {} → {new_ip}（已发送，设备可能已重启）",
                                    task.device.ip
                                );
                                let _ = this.update(cx, |view, cx| {
                                    view.op_status.insert(
                                        key.clone(),
                                        DeviceOpenState::IpUnacked(new_ip.clone()),
                                    );
                                    operation_log::record(
                                        cx,
                                        OpLogLevel::Warning,
                                        format!(
                                            "设备发现：UPDATE_IP 已发送但未收到回执（{name} {type_label} MAC {mac}）：旧配置 IP {} / 掩码 {} / 网关 {} / DNS {} → 新配置 IP {} / 掩码 {} / 网关 {} / DNS {}；设备可能已改完 IP 并重启，请按新 IP {new_ip} 重新发现确认",
                                            task.device.ip,
                                            task.device.mask,
                                            task.device.gateway,
                                            task.device.dns,
                                            config.ip,
                                            config.mask,
                                            config.gateway,
                                            config.dns,
                                        ),
                                    );
                                    cx.notify();
                                });
                            }
                            N3Action::Restart => {
                                tracing::warn!(
                                    "RESTART_DEVICE 未收到回执：{name} MAC {mac}（已发送，设备可能已重启）"
                                );
                                let _ = this.update(cx, |view, cx| {
                                    view.op_status.insert(
                                        key.clone(),
                                        DeviceOpenState::RestartUnacked,
                                    );
                                    operation_log::record(
                                        cx,
                                        OpLogLevel::Warning,
                                        format!(
                                            "设备发现：RESTART_DEVICE 已发送但未收到回执（{name} {type_label} IP {} MAC {mac}）；设备可能已重启，若长时间未恢复可稍后重试",
                                            task.device.ip
                                        ),
                                    );
                                    cx.notify();
                                });
                            }
                        }
                    }
                    Ok(CommandStatus::Cancelled) => {
                        cancelled_count += 1;
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Cancelled);
                            cx.notify();
                        });
                    }
                    Err(err) => {
                        failed += 1;
                        let reason = format!("下发 {action_label} 失败：{err}");
                        tracing::warn!("{action_label} 失败：{name} MAC {mac}：{err}");
                        let _ = this.update(cx, |view, cx| {
                            view.op_status
                                .insert(key.clone(), DeviceOpenState::Failed(reason.clone()));
                            operation_log::record(
                                cx,
                                OpLogLevel::Error,
                                format!(
                                    "设备发现：{reason}（{name} {type_label} IP {} MAC {mac}）",
                                    task.device.ip
                                ),
                            );
                            cx.notify();
                        });
                    }
                }
            }
            // 收尾：汇总状态 + 通知（按代际号丢弃过期结果）
            let _ = this.update_in(cx, |view, window, cx| {
                if view.op_generation != gen {
                    return;
                }
                view.opening = false;
                view.op_cancel = None;
                view.op_progress = None;
                let op_name = if is_update_ip { "改 IP" } else { "重启" };
                let summary = if cancelled_count > 0 && acked == 0 && unacked == 0 && failed == 0 {
                    format!("{op_name}已取消（共 {total} 台）")
                } else if cancelled_count > 0 {
                    format!(
                        "{op_name}已取消：已确认 {acked} 台、已发送未确认 {unacked} 台、失败 {failed} 台、取消 {cancelled_count} 台（共 {total} 台）"
                    )
                } else if failed == 0 && unacked == 0 {
                    format!("{op_name}完成：已收到设备回执 {acked} 台（共 {total} 台）")
                } else if acked == 0 && failed == 0 {
                    format!(
                        "{op_name}指令已发送：{unacked} 台未收到回执（设备可能已重启生效；共 {total} 台）"
                    )
                } else if acked == 0 {
                    format!(
                        "{op_name}失败：{failed} 台未发出、{unacked} 台已发送未确认（共 {total} 台）"
                    )
                } else {
                    format!(
                        "{op_name}部分完成：已确认 {acked} 台、已发送未确认 {unacked} 台、失败 {failed} 台（共 {total} 台）"
                    )
                };
                view.status = Some(summary.clone().into());
                tracing::info!("{action_label} 结束：{summary}");
                operation_log::record(cx, OpLogLevel::Info, format!("设备发现：{summary}"));
                if cancelled_count > 0 {
                    operation_log::notify_warn(window, cx, summary);
                } else if failed == 0 && unacked == 0 {
                    operation_log::notify_success(window, cx, summary);
                } else if acked == 0 && failed > 0 {
                    operation_log::notify_error(window, cx, summary);
                } else {
                    operation_log::notify_warn(window, cx, summary);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for DeviceDiscoveryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let foreground = cx.theme().foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;
        let warning = cx.theme().warning;
        let accent_fg = cx.theme().accent_foreground;
        let list_bg = cx.theme().colors.list;
        let list_even = cx.theme().colors.list_even;
        let list_hover = cx.theme().colors.list_hover;
        let list_active = cx.theme().colors.list_active;
        let primary = cx.theme().primary;
        let xp = theme::is_xp_active(cx);

        let weak = cx.weak_entity();

        // 在线 ADB 设备 IP 集合（辅助标记，不作灰显依据）
        let online_ips: HashSet<String> = {
            let svc = self.devices.read(cx);
            svc.devices()
                .iter()
                .filter(|d| d.state == DeviceState::Online)
                .filter_map(|d| d.serial.split(':').next().map(|s| s.to_string()))
                .collect()
        };

        let scanning = self.scanning;
        let opening = self.opening;
        let op_progress = self.op_progress.clone();
        let op_status = self.op_status.clone();
        let status = self.status.clone();
        let error = self.error.clone();
        let discovered = self.discovered.clone();
        let active_group = self.active_group;
        let query = self.filter_input.read(cx).value().to_string();

        // 分组 Tab：第一个固定为「全部」并默认选中；其余顺序与名称以
        // domain 的 DEVICE_GROUPS 为准（普通病区 / ICU 病区 / 手术室病区 /
        // 养老病区 / 其他）
        let mut group_tabs: Vec<(Option<DeviceGroup>, &'static str)> = vec![(None, "全部")];
        for group in DEVICE_GROUPS {
            group_tabs.push((Some(group), group.label()));
        }
        let selected_tab = group_tabs
            .iter()
            .position(|(group, _)| *group == active_group)
            .unwrap_or(0);
        // Tab 数量随当前过滤词联动（显示该分组下匹配过滤词的设备台数）
        let tab_labels: Vec<String> = group_tabs
            .iter()
            .map(|(group, name)| {
                let count = discovered
                    .iter()
                    .filter(|device| group.is_none_or(|g| device.group() == g))
                    .filter(|device| device_matches_filter(device, &query))
                    .count();
                format!("{name}（{count}）")
            })
            .collect();

        // 当前可见列表：分组 + 过滤词筛选，非 Android 设备排到底部（组内稳定）
        let visible: Vec<DiscoveredDevice> =
            select_visible_devices(&discovered, active_group, &query)
                .into_iter()
                .cloned()
                .collect();
        let visible_total = visible.len();
        let operable_count = visible.iter().filter(|d| d.is_operable()).count();
        let non_android_count = visible_total - operable_count;
        let visible_operable_keys: Vec<String> = visible
            .iter()
            .filter(|d| d.is_operable())
            .map(|d| d.dedup_key())
            .collect();
        let checked_count = self.checked.len();
        let all_checked = !visible_operable_keys.is_empty()
            && visible_operable_keys
                .iter()
                .all(|key| self.checked.contains(key));

        // ---------- 顶部：标题 + 操作 ----------
        let weak_start = weak.clone();
        let weak_cancel = weak.clone();
        let header = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(Label::new("设备发现").text_xl().font_semibold())
            .child(
                Label::new("ITC 专用协议 · UDP 16666/26666")
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_none(),
            )
            .child(div().flex_1())
            .child(
                div()
                    .w(px(240.))
                    .flex_none()
                    .child(crate::ui::theme::xp_input(Input::new(&self.ip_input), cx).small().cleanable(true)),
            )
            .when(scanning, |this| {
                this.child(
                    Button::new("discovery-cancel")
                        .outline()
                        .small()
                        .icon(IconName::X)
                        .label("取消发现")
                        .on_click(move |_, _, cx| {
                            let _ = weak_cancel.update(cx, |view, cx| view.cancel_scan(cx));
                        }),
                )
            })
            .when(!scanning, |this| {
                this.child(
                    Button::new("discovery-start")
                        .primary()
                        .small()
                        .icon(IconName::Radar)
                        .label("开始发现")
                        .tooltip("向 UDP 16666（普通系统）与 26666（养老系统）发送 FIND_DEVICE 发现包（留空 IP = 受限广播；填写 IP = 单播）")
                        .disabled(opening)
                        .on_click(move |_, window, cx| {
                            let _ = weak_start
                                .update(cx, |view, cx| view.start_scan(window, cx));
                        }),
                )
            });

        // ---------- 能力边界与风险提示（合规约束：常驻提示） ----------
        let boundary_banner = v_flex()
            .w_full()
            .min_w_0()
            .gap_1()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(gpui::hsla(0.09, 0.85, 0.5, 0.12))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .small()
                            .text_color(cx.theme().warning)
                            .flex_none(),
                    )
                    .child(
                        Label::new(
                            "ITC 专用协议，非通用能力：仅适用于设备内 ITC 医护 App（com.itc.medicalcare 等）正在运行并监听 UDP 16666（普通系统）/ 26666（养老系统）的设备；App 未运行或设备关机时无法发现与救援。",
                        )
                        .text_xs()
                        // h_flex 子项需显式可收缩 + 允许换行，否则长文案会横向溢出
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal(),
                    ),
            )
            .child(
                Label::new(
                    "协议无鉴权、无校验位（同网段任何人都可下发同样指令，属 App 既有设计）；广播仅同子网可达，跨网段请填写已知 IP 单播发现；Windows 首次使用可能需在防火墙放行 UDP 16666 与 26666 入站。非 Android 设备（音频交换机、控制器、走廊屏等）会如实展示但不可操作。",
                )
                .text_xs()
                .text_color(muted_fg)
                // 第二段常驻提示同样需要显式收缩 + 换行，避免在窄容器
                // 或 XP 主题多一层包裹时被横向裁剪隐藏
                .w_full()
                .min_w_0()
                .whitespace_normal(),
            );

        // ---------- 状态行（发现/打开 ADB 中：转圈 + 主色文字；失败：危险色；其余：次要色） ----------
        let busy = scanning || opening;
        let status_text = if opening {
            op_progress
                .clone()
                .map(|text| text.to_string())
                .unwrap_or_else(|| "正在执行下发操作…".to_string())
        } else {
            match (&status, &error) {
                (_, Some(err)) => err.to_string(),
                (Some(text), None) => text.to_string(),
                (None, None) => "尚未发现设备：点击「开始发现」通过 UDP 16666/26666 搜索应答设备。"
                    .to_string(),
            }
        };
        let status_row = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .when(busy, |this| {
                this.child(Spinner::new().small().color(primary))
            })
            .child(
                Label::new(status_text)
                    .text_xs()
                    .text_color(if opening {
                        primary
                    } else if error.is_some() {
                        danger
                    } else if scanning {
                        primary
                    } else {
                        muted_fg
                    }),
            );

        // ---------- 分组 Tab + 过滤输入（设备非空时显示；第一个 Tab「全部」默认） ----------
        // 分组筛选 Tab：XP 下采用经典分段立体按钮（未选米白微渐变 + 暖灰边 +
        // hover 琥珀橙描边；选中 XP 蓝底白字加粗 + 顶部 2px 琥珀橙高亮条）；
        // 其他主题保持组件库 TabBar。
        let tabs_element: gpui::AnyElement = if xp {
            h_flex()
                .gap(px(4.))
                .items_center()
                .flex_wrap()
                .children(group_tabs.iter().enumerate().map(|(ix, (group, _))| {
                    let weak_tab = weak.clone();
                    let group = *group;
                    let label = tab_labels[ix].clone();
                    let selected = ix == selected_tab;
                    div()
                        .id(("discovery-xp-tab", ix))
                        .relative()
                        .h(px(26.))
                        .px(px(10.))
                        .rounded(px(3.))
                        .border_1()
                        .overflow_hidden()
                        .border_color(if selected {
                            rgb(0x316AC5)
                        } else {
                            rgb(0xACA899)
                        })
                        .when(selected, |this| this.bg(rgb(0x316AC5)))
                        .when(!selected, |this| {
                            this.bg(linear_gradient(
                                180.0,
                                linear_color_stop(rgb(0xFFFFFF), 0.0),
                                linear_color_stop(rgb(0xE3DFCE), 1.0),
                            ))
                            .hover(|s| {
                                s.border_color(rgb(0xF8B330)).bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgb(0xFFFDF5), 0.0),
                                    linear_color_stop(rgb(0xF3EDD8), 1.0),
                                ))
                            })
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let _ = weak_tab.update(cx, |view, cx| {
                                view.active_group = group;
                                cx.notify();
                            });
                        })
                        .when(selected, |this| {
                            this.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(2.))
                                    .bg(rgb(0xF8B330)),
                            )
                        })
                        .child(
                            Label::new(label)
                                .text_xs()
                                .when(selected, |l| {
                                    l.font_semibold().text_color(rgb(0xFFFFFF))
                                })
                                .when(!selected, |l| l.text_color(rgb(0x222222))),
                        )
                }))
                .into_any_element()
        } else {
            TabBar::new("discovery-group-tabs")
                .selected_index(selected_tab)
                .children(group_tabs.iter().enumerate().map(|(ix, (group, _))| {
                    let weak_tab = weak.clone();
                    let group = *group;
                    let label = tab_labels[ix].clone();
                    Tab::new().label(label).on_click(move |_, _, cx| {
                        let _ = weak_tab.update(cx, |view, cx| {
                            view.active_group = group;
                            cx.notify();
                        });
                    })
                }))
                .into_any_element()
        };
        let filter_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(div().flex_1().min_w_0().child(tabs_element))
            .child(
                div()
                    .w(px(280.))
                    .flex_none()
                    .child(crate::ui::theme::xp_input(Input::new(&self.filter_input), cx).small().cleanable(true)),
            );

        // ---------- 批量选择条（复用应用管理页批量卸载交互模式；勾选作用于当前可见列表） ----------
        let batch_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(
                Label::new(format!(
                    "当前列表 {} 台 ｜ 可操作 {} 台 ｜ 非 Android {} 台",
                    visible_total, operable_count, non_android_count
                ))
                .text_xs()
                .text_color(muted_fg),
            )
            .when(operable_count > 0, |this| {
                let weak_all = weak.clone();
                let weak_clear = weak.clone();
                let visible_keys_for_all = visible_operable_keys.clone();
                this.child(
                    Button::new("discovery-check-all")
                        .ghost()
                        .small()
                        .icon(if all_checked {
                            IconName::SquareCheck
                        } else {
                            IconName::Square
                        })
                        .label(if all_checked {
                            "取消全选当前列表"
                        } else {
                            "全选当前列表"
                        })
                        .tooltip("仅勾选当前分组 Tab 与过滤条件下的可操作 Android 设备")
                        .on_click(move |_, _, cx| {
                            let select = !all_checked;
                            let keys = visible_keys_for_all.clone();
                            let _ = weak_all.update(cx, |view, cx| {
                                view.set_visible_checked(keys, select, cx)
                            });
                        }),
                )
                .when(checked_count > 0, |this| {
                    this.child(
                        Label::new(format!("已选 {checked_count} 台"))
                            .text_xs()
                            .text_color(foreground),
                    )
                    .child(
                        Button::new("discovery-check-clear")
                            .ghost()
                            .small()
                            .label("清空勾选")
                            .tooltip("清空全部已勾选设备（含被当前分组/过滤隐藏的）")
                            .on_click(move |_, _, cx| {
                                let _ = weak_clear.update(cx, |view, cx| view.clear_checked(cx));
                            }),
                    )
                    .when(!opening, |this| {
                        let weak_batch_open = weak.clone();
                        let weak_batch_ip = weak.clone();
                        let weak_batch_restart = weak.clone();
                        let batch_open_label = format!("打开 ADB（{checked_count}）");
                        let batch_ip_label = format!("改 IP（{checked_count}）");
                        let batch_restart_label = format!("重启（{checked_count}）");
                        let batch_open_tip = "对已勾选的 Android 设备逐台下发 OPEN_ADB（二次确认后执行），收到回执后自动 adb connect <IP>:5555";
                        let batch_ip_tip = "批量改 IP（基准 IP + 自动递增）：在表单填写基准 IP/掩码/网关/DNS，确认框逐台预览新地址后才会发送；每台设备改完必然重启";
                        let batch_restart_tip = "对已勾选的 Android 设备逐台下发 RESTART_DEVICE（最强二次确认后执行；设备将立即重启）";
                        this.child(if xp {
                            theme::xp_tinted_button(
                                "discovery-batch-open-adb",
                                IconName::Smartphone,
                                batch_open_label,
                                rgb(0x1A1A1A),
                                scanning,
                                Some(SharedString::from(batch_open_tip)),
                                move |_, window, cx| {
                                    let _ = weak_batch_open.update(cx, |view, cx| {
                                        view.confirm_open_adb_checked(window, cx)
                                    });
                                },
                            )
                            .into_any_element()
                        } else {
                            Button::new("discovery-batch-open-adb")
                                .danger()
                                .small()
                                .icon(IconName::Smartphone)
                                .label(batch_open_label)
                                .disabled(scanning)
                                .tooltip(batch_open_tip)
                                .on_click(move |_, window, cx| {
                                    let _ = weak_batch_open.update(cx, |view, cx| {
                                        view.confirm_open_adb_checked(window, cx)
                                    });
                                })
                                .into_any_element()
                        })
                        .child(if xp {
                            theme::xp_tinted_button(
                                "discovery-batch-ip",
                                IconName::Pencil,
                                batch_ip_label,
                                rgb(0x1A1A1A),
                                scanning,
                                Some(SharedString::from(batch_ip_tip)),
                                move |_, window, cx| {
                                    let _ = weak_batch_ip.update(cx, |view, cx| {
                                        view.open_ip_form_batch(window, cx)
                                    });
                                },
                            )
                            .into_any_element()
                        } else {
                            Button::new("discovery-batch-ip")
                                .danger()
                                .small()
                                .icon(IconName::Pencil)
                                .label(batch_ip_label)
                                .disabled(scanning)
                                .tooltip(batch_ip_tip)
                                .on_click(move |_, window, cx| {
                                    let _ = weak_batch_ip.update(cx, |view, cx| {
                                        view.open_ip_form_batch(window, cx)
                                    });
                                })
                                .into_any_element()
                        })
                        .child(if xp {
                            theme::xp_tinted_button(
                                "discovery-batch-restart",
                                IconName::RotateCw,
                                batch_restart_label,
                                rgb(0xB81D13),
                                scanning,
                                Some(SharedString::from(batch_restart_tip)),
                                move |_, window, cx| {
                                    let _ = weak_batch_restart.update(cx, |view, cx| {
                                        view.confirm_restart_checked(window, cx)
                                    });
                                },
                            )
                            .into_any_element()
                        } else {
                            Button::new("discovery-batch-restart")
                                .danger()
                                .small()
                                .icon(IconName::RotateCw)
                                .label(batch_restart_label)
                                .disabled(scanning)
                                .tooltip(batch_restart_tip)
                                .on_click(move |_, window, cx| {
                                    let _ = weak_batch_restart.update(cx, |view, cx| {
                                        view.confirm_restart_checked(window, cx)
                                    });
                                })
                                .into_any_element()
                        })
                    })
                })
            })
            .when(opening, |this| {
                let weak_op_cancel = weak.clone();
                this.child(
                    Label::new("下发操作进行中…")
                        .text_xs()
                        .text_color(primary),
                )
                .child(
                    Button::new("discovery-op-cancel")
                        .outline()
                        .small()
                        .icon(IconName::X)
                        .label("取消操作")
                        .on_click(move |_, _, cx| {
                            let _ = weak_op_cancel
                                .update(cx, |view, cx| view.cancel_write_op(cx));
                        }),
                )
            })
            .when(non_android_count > 0, |this| {
                // XP 米黄底上主题 warning 亮黄对比度不足，改深琥珀褐；其他主题保持 warning。
                let skipped_fg: gpui::Hsla = if xp {
                    rgb(0x9A5B00).into()
                } else {
                    warning
                };
                this.child(
                    Label::new(format!(
                        "已跳过 {non_android_count} 台非 Android 设备（不支持 ADB 操作）"
                    ))
                    .text_xs()
                    .text_color(skipped_fg),
                )
            });

        // ---------- N3 改 IP 内联表单（单台精确修改 / 批量基准 IP + 自动递增） ----------
        let ip_form_panel: Option<gpui::AnyElement> = self.ip_form.as_ref().map(|form| {
            let field = |label: String, input: &Entity<InputState>| {
                v_flex()
                    .gap_1()
                    .child(Label::new(label).text_xs().text_color(muted_fg))
                    .child(
                        div()
                            .w(px(180.))
                            .child(crate::ui::theme::xp_input(Input::new(input), cx).small().cleanable(true)),
                    )
            };
            let (title, hint, ip_label_text) = match &form.mode {
                IpFormMode::Single(device) => (
                    format!(
                        "改 IP：{}（{}） 当前 IP {} / 掩码 {} / 网关 {} / DNS {}",
                        device_display_name(device),
                        device.type_label(),
                        device.ip,
                        device.mask,
                        device.gateway,
                        device.dns,
                    ),
                    "填写新配置后点「下一步」，会弹出二次确认逐项回显旧配置与新配置（不会立即发送）。确认后下发 UPDATE_IP，设备必然重启并可能来不及回执；原配置会写入操作日志以便回滚。".to_string(),
                    "新 IP".to_string(),
                ),
                IpFormMode::Batch { targets } => (
                    format!("批量改 IP（基准 IP + 自动递增，共 {} 台）", targets.len()),
                    "按已勾选设备顺序逐台 +1 递增（首台 = 基准 IP）；掩码/网关/DNS 已预填首台当前值。下一步会逐台预览原 IP → 新 IP，确认后才逐台发送；每台设备改完必然重启，原配置写入操作日志。".to_string(),
                    "基准 IP（自动 +1）".to_string(),
                ),
            };
            let form_error = form.error.clone();
            let weak_form_cancel = weak.clone();
            let weak_form_next = weak.clone();
            let danger_color = danger;
            // IP 表单卡片：XP 下统一表面层级（象牙奶黄 #F6F4EA + 暖灰边框
            // #ACA899 + 4px 圆角），修复非选中卡片误用蓝色主题色背景。
            let form_card_bg: gpui::Hsla = if xp {
                rgb(0xF6F4EA).into()
            } else {
                cx.theme().group_box
            };
            let form_card_border: gpui::Hsla = if xp {
                rgb(0xACA899).into()
            } else {
                warning
            };
            v_flex()
                .w_full()
                .gap_2()
                .p_3()
                .when(xp, |this| this.rounded(px(4.)))
                .when(!xp, |this| this.rounded_lg())
                .border_1()
                .border_color(form_card_border)
                .bg(form_card_bg)
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(IconName::Pencil).small().text_color(primary).flex_none())
                        .child(Label::new(title).text_sm().font_semibold()),
                )
                .child(Label::new(hint).text_xs().text_color(muted_fg))
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .items_end()
                        .flex_wrap()
                        .child(field(ip_label_text, &form.ip_input))
                        .child(field("子网掩码".to_string(), &form.mask_input))
                        .child(field("网关".to_string(), &form.gateway_input))
                        .child(field("DNS".to_string(), &form.dns_input)),
                )
                .when_some(form_error, |this, err| {
                    this.child(
                        Label::new(format!("校验失败：{err}"))
                            .text_xs()
                            .text_color(danger_color),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(
                            Label::new("下一步仅校验并弹出二次确认，不会立即发送报文")
                                .text_xs()
                                .text_color(muted_fg),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("discovery-ip-form-cancel")
                                .outline()
                                .small()
                                .icon(IconName::X)
                                .label("取消")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_form_cancel
                                        .update(cx, |view, cx| view.cancel_ip_form(cx));
                                }),
                        )
                        .child(
                            Button::new("discovery-ip-form-next")
                                .danger()
                                .small()
                                .icon(IconName::Send)
                                .label("下一步：确认下发")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_form_next.update(cx, |view, cx| {
                                        view.confirm_ip_form_next(window, cx)
                                    });
                                }),
                        ),
                )
                .into_any_element()
        });

        // ---------- 设备列表 ----------
        let list_area: gpui::AnyElement = if discovered.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(Icon::new(IconName::Radar).size_12().text_color(muted_fg))
                .when(scanning, |this| {
                    this.child(Spinner::new().color(primary))
                })
                .child(
                    Label::new(if scanning {
                        "正在搜索网段内应答设备…"
                    } else {
                        "尚未发现设备"
                    })
                    .text_lg(),
                )
                .child(
                    Label::new(
                        "点击「开始发现」通过 UDP 16666（普通系统）/ 26666（养老系统）搜索应答 ITC 协议的设备（Android 医护终端含 PDA 与非 Android 设备都会如实展示，并按设备类型标注名称）。",
                    )
                    .text_sm()
                    .text_color(muted_fg),
                )
                .into_any_element()
        } else if visible.is_empty() {
            // 已发现设备，但当前分组 Tab 或过滤词下无匹配：给出可操作提示
            let active_tab_name = group_tabs
                .get(selected_tab)
                .map(|(_, name)| *name)
                .unwrap_or("全部");
            let detail = if query.trim().is_empty() {
                format!(
                    "「{active_tab_name}」分组下暂无设备：请切换上方分组 Tab 或重新开始发现。"
                )
            } else {
                format!(
                    "「{active_tab_name}」分组下没有匹配「{}」的设备：请清空或修改过滤关键词，或切换分组 Tab。",
                    query.trim()
                )
            };
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(Icon::new(IconName::Radar).size_12().text_color(muted_fg))
                .child(Label::new("当前条件下没有匹配的设备").text_lg())
                .child(
                    Label::new(detail)
                        .text_sm()
                        .text_color(muted_fg),
                )
                .into_any_element()
        } else {
            let rows: Vec<gpui::AnyElement> = visible
                .iter()
                .enumerate()
                .map(|(idx, device)| {
                    let operable = device.is_operable();
                    let key = device.dedup_key();
                    let is_checked = self.checked.contains(&key);
                    let online = online_ips.contains(&device.ip);
                    // 列表行配色（D-061 修复“蓝底黑字”）：
                    // - 未选中常态：柔象牙白 #FCFBF7 / 斑马纹 #F3F1E6，暖灰边框 #ACA899；
                    // - hover：淡天蓝 #E8F1FC（保持深色文字）；
                    // - 选中（已勾选）：XP 选中蓝 #316AC5，全部主次文字反白。
                    let row_bg: gpui::Hsla = if is_checked {
                        if xp {
                            rgb(0x316AC5).into()
                        } else {
                            list_active
                        }
                    } else if xp {
                        if idx % 2 == 1 {
                            rgb(0xF3F1E6).into()
                        } else {
                            rgb(0xFCFBF7).into()
                        }
                    } else if idx % 2 == 1 {
                        list_even
                    } else {
                        list_bg
                    };
                    let row_hover_bg: gpui::Hsla = if xp {
                        rgb(0xE8F1FC).into()
                    } else {
                        list_hover
                    };
                    let row_border: gpui::Hsla = if xp {
                        if is_checked {
                            rgb(0x316AC5).into()
                        } else {
                            rgb(0xACA899).into()
                        }
                    } else {
                        border
                    };
                    let text_color: gpui::Hsla = if is_checked {
                        accent_fg
                    } else if xp {
                        rgb(0x111111).into()
                    } else if operable {
                        foreground
                    } else {
                        muted_fg
                    };
                    let secondary_color: gpui::Hsla = if is_checked {
                        rgb(0xFFFFFF).into()
                    } else if xp {
                        rgb(0x555555).into()
                    } else {
                        muted_fg
                    };
                    let name_text = if device.name.trim().is_empty() {
                        "（未命名设备）".to_string()
                    } else {
                        device.name.clone()
                    };
                    let weak_check = weak.clone();
                    let check_key = key.clone();
                    let check_id = SharedString::from(format!("discovery-check-{key}"));
                    let weak_open = weak.clone();
                    let device_for_open = device.clone();
                    let open_id = SharedString::from(format!("discovery-open-adb-{key}"));
                    let weak_ip = weak.clone();
                    let device_for_ip = device.clone();
                    let ip_id = SharedString::from(format!("discovery-ip-{key}"));
                    let weak_restart = weak.clone();
                    let device_for_restart = device.clone();
                    let restart_id = SharedString::from(format!("discovery-restart-{key}"));
                    let can_open = operable && !scanning && !opening;
                    let op_state = op_status.get(&key).cloned();
                    let open_tip = if !operable {
                        "非 Android 设备，不支持 ADB 操作"
                    } else if scanning {
                        "正在发现设备，请等待发现结束或取消"
                    } else if opening {
                        "已有下发操作进行中，请等待完成或取消"
                    } else {
                        "二次确认后下发 OPEN_ADB（开启网络调试端口 5555）并自动 adb connect"
                    };
                    let ip_tip = if !operable {
                        "非 Android 设备，不支持 ADB 操作"
                    } else if scanning {
                        "正在发现设备，请等待发现结束或取消"
                    } else if opening {
                        "已有下发操作进行中，请等待完成或取消"
                    } else {
                        "填写新 IP/掩码/网关/DNS 并二次确认后下发 UPDATE_IP；设备将立即重启"
                    };
                    let restart_tip = if !operable {
                        "非 Android 设备，不支持 ADB 操作"
                    } else if scanning {
                        "正在发现设备，请等待发现结束或取消"
                    } else if opening {
                        "已有下发操作进行中，请等待完成或取消"
                    } else {
                        "二次确认后下发 RESTART_DEVICE（强制携带目标 MAC）；设备将立即重启"
                    };

                    // XP 下三个行内操作统一为乳白微渐变立体按钮（#003C74 边框 +
                    // hover 琥珀橙描边）；「重启」仅图标/文字用暗砖红 #B81D13，
                    // 避免列表大面积纯红底色。
                    let open_btn: gpui::AnyElement = if xp {
                        theme::xp_tinted_button(
                            open_id,
                            IconName::Smartphone,
                            "打开 ADB",
                            rgb(0x1A1A1A),
                            !can_open,
                            Some(SharedString::from(open_tip)),
                            move |_, window, cx| {
                                let device = device_for_open.clone();
                                let _ = weak_open.update(cx, |view, cx| {
                                    view.confirm_open_adb_single(device, window, cx)
                                });
                            },
                        )
                        .into_any_element()
                    } else {
                        Button::new(open_id)
                            .outline()
                            .small()
                            .icon(IconName::Smartphone)
                            .label("打开 ADB")
                            .disabled(!can_open)
                            .when(!operable, |this| {
                                this.tooltip("非 Android 设备，不支持 ADB 操作")
                            })
                            .when(operable && scanning, |this| {
                                this.tooltip("正在发现设备，请等待发现结束或取消")
                            })
                            .when(operable && opening, |this| {
                                this.tooltip("已有下发操作进行中，请等待完成或取消")
                            })
                            .on_click(move |_, window, cx| {
                                let device = device_for_open.clone();
                                let _ = weak_open.update(cx, |view, cx| {
                                    view.confirm_open_adb_single(device, window, cx)
                                });
                            })
                            .into_any_element()
                    };

                    let ip_btn: gpui::AnyElement = if xp {
                        theme::xp_tinted_button(
                            ip_id,
                            IconName::Pencil,
                            "改 IP",
                            rgb(0x1A1A1A),
                            !can_open,
                            Some(SharedString::from(ip_tip)),
                            move |_, window, cx| {
                                let device = device_for_ip.clone();
                                let _ = weak_ip.update(cx, |view, cx| {
                                    view.open_ip_form_single(device, window, cx)
                                });
                            },
                        )
                        .into_any_element()
                    } else {
                        Button::new(ip_id)
                            .outline()
                            .small()
                            .icon(IconName::Pencil)
                            .label("改 IP")
                            .disabled(!can_open)
                            .when(!operable, |this| {
                                this.tooltip("非 Android 设备，不支持 ADB 操作")
                            })
                            .when(operable && scanning, |this| {
                                this.tooltip("正在发现设备，请等待发现结束或取消")
                            })
                            .when(operable && opening, |this| {
                                this.tooltip("已有下发操作进行中，请等待完成或取消")
                            })
                            .when(can_open, |this| {
                                this.tooltip("填写新 IP/掩码/网关/DNS 并二次确认后下发 UPDATE_IP；设备将立即重启")
                            })
                            .on_click(move |_, window, cx| {
                                let device = device_for_ip.clone();
                                let _ = weak_ip.update(cx, |view, cx| {
                                    view.open_ip_form_single(device, window, cx)
                                });
                            })
                            .into_any_element()
                    };

                    let restart_btn: gpui::AnyElement = if xp {
                        theme::xp_tinted_button(
                            restart_id,
                            IconName::RotateCw,
                            "重启",
                            rgb(0xB81D13),
                            !can_open,
                            Some(SharedString::from(restart_tip)),
                            move |_, window, cx| {
                                let device = device_for_restart.clone();
                                let _ = weak_restart.update(cx, |view, cx| {
                                    view.confirm_restart_single(device, window, cx)
                                });
                            },
                        )
                        .into_any_element()
                    } else {
                        Button::new(restart_id)
                            .danger()
                            .small()
                            .icon(IconName::RotateCw)
                            .label("重启")
                            .disabled(!can_open)
                            .when(!operable, |this| {
                                this.tooltip("非 Android 设备，不支持 ADB 操作")
                            })
                            .when(operable && scanning, |this| {
                                this.tooltip("正在发现设备，请等待发现结束或取消")
                            })
                            .when(operable && opening, |this| {
                                this.tooltip("已有下发操作进行中，请等待完成或取消")
                            })
                            .when(can_open, |this| {
                                this.tooltip(
                                    "二次确认后下发 RESTART_DEVICE（强制携带目标 MAC）；设备将立即重启",
                                )
                            })
                            .on_click(move |_, window, cx| {
                                let device = device_for_restart.clone();
                                let _ = weak_restart.update(cx, |view, cx| {
                                    view.confirm_restart_single(device, window, cx)
                                });
                            })
                            .into_any_element()
                    };

                    v_flex()
                        .id(SharedString::from(format!("discovery-row-{key}")))
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .when(xp, |this| this.rounded(px(4.)))
                        .when(!xp, |this| this.rounded_lg())
                        .border_1()
                        .border_color(row_border)
                        .bg(row_bg)
                        .hover(move |s| {
                            if is_checked {
                                s
                            } else {
                                s.bg(row_hover_bg)
                            }
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    Checkbox::new(check_id)
                                        .small()
                                        .checked(is_checked)
                                        .disabled(!operable)
                                        .when(!operable, |this| {
                                            this.tooltip("非 Android 设备，不支持 ADB 操作")
                                        })
                                        .on_change(move |value, _, cx| {
                                            let key = check_key.clone();
                                            let _ = weak_check.update(cx, |view, cx| {
                                                view.toggle_check(key.clone(), *value, cx)
                                            });
                                        }),
                                )
                                .child(
                                    Icon::new(if operable {
                                        IconName::Smartphone
                                    } else {
                                        IconName::Cpu
                                    })
                                    .small()
                                    .text_color(if is_checked {
                                        rgb(0xFFFFFF).into()
                                    } else if operable {
                                        success
                                    } else {
                                        secondary_color
                                    })
                                    .flex_none(),
                                )
                                .child(
                                    Label::new(name_text)
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(text_color)
                                        .flex_none(),
                                )
                                .child(
                                    Label::new(format!(
                                        "类型：{}",
                                        device.type_label()
                                    ))
                                    .text_xs()
                                    .text_color(text_color)
                                    .flex_none(),
                                )
                                .child(
                                    Label::new(format!(
                                        "芯片：{}",
                                        if device.chip_information.trim().is_empty() {
                                            "未知"
                                        } else {
                                            device.chip_information.as_str()
                                        }
                                    ))
                                    .text_xs()
                                    .text_color(secondary_color)
                                    .flex_none(),
                                )
                                .when(online, |this| {
                                    this.child(
                                        Label::new("ADB 已在线")
                                            .text_xs()
                                            .text_color(if is_checked {
                                                rgb(0xFFFFFF).into()
                                            } else {
                                                success
                                            })
                                            .flex_none(),
                                    )
                                })
                                .when(!operable, |this| {
                                    this.child(
                                        Label::new("非 Android 设备，不支持 ADB 操作")
                                            .text_xs()
                                            .text_color(danger)
                                            .flex_none(),
                                    )
                                })
                                .child(div().flex_1())
                                .child(open_btn)
                                .child(ip_btn)
                                .child(restart_btn),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .pl(px(22.))
                                .gap_3()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    Label::new(format!("IP：{}", device.ip))
                                        .text_xs()
                                        .text_color(text_color),
                                )
                                .child(
                                    Label::new(format!("UDP 端口：{}", device.protocol_port))
                                        .text_xs()
                                        .text_color(secondary_color),
                                )
                                .child(
                                    Label::new(format!("MAC：{}", device.mac))
                                        .text_xs()
                                        .text_color(text_color),
                                )
                                .child(
                                    Label::new(format!("掩码：{}", device.mask))
                                        .text_xs()
                                        .text_color(secondary_color),
                                )
                                .child(
                                    Label::new(format!("网关：{}", device.gateway))
                                        .text_xs()
                                        .text_color(secondary_color),
                                )
                                .child(
                                    Label::new(format!("DNS：{}", device.dns))
                                        .text_xs()
                                        .text_color(secondary_color),
                                )
                                .child(
                                    Label::new(format!("来源：{}", device.source_ip))
                                        .text_xs()
                                        .text_color(secondary_color),
                                ),
                        )
                        .when(op_state.is_some(), |this| {
                            let state = op_state.clone().expect("op_state 已判空");
                            let state_color: gpui::Hsla = if is_checked {
                                rgb(0xFFFFFF).into()
                            } else {
                                match &state {
                                    DeviceOpenState::Opening
                                    | DeviceOpenState::Connecting
                                    | DeviceOpenState::UpdatingIp
                                    | DeviceOpenState::Restarting => primary,
                                    DeviceOpenState::Connected(_)
                                    | DeviceOpenState::IpAcked(_)
                                    | DeviceOpenState::RestartAcked => success,
                                    DeviceOpenState::IpUnacked(_)
                                    | DeviceOpenState::RestartUnacked => warning,
                                    DeviceOpenState::Failed(_) => danger,
                                    DeviceOpenState::Cancelled => muted_fg,
                                }
                            };
                            let active = state.is_active();
                            this.child(
                                h_flex()
                                    .w_full()
                                    .pl(px(22.))
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .when(active, |this| {
                                        this.child(
                                            Spinner::new().small().color(if is_checked {
                                                rgb(0xFFFFFF).into()
                                            } else {
                                                primary
                                            }),
                                        )
                                    })
                                    .child(
                                        Label::new(format!("操作：{}", state.label()))
                                            .text_xs()
                                            .text_color(state_color),
                                    ),
                            )
                        })
                        .into_any_element()
                })
                .collect();

            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(v_flex().w_full().gap_2().children(rows))
                .into_any_element()
        };

        v_flex()
            .size_full()
            .bg(theme_bg)
            .p_4()
            .gap_3()
            .child(header)
            .child(boundary_banner)
            .child(status_row)
            .when(!discovered.is_empty(), |this| this.child(filter_bar))
            .when(!discovered.is_empty(), |this| this.child(batch_bar))
            .when_some(ip_form_panel, |this, panel| this.child(panel))
            .child(list_area)
    }
}
