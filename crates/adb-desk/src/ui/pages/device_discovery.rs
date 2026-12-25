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
//   手术病区 / ICU 病区 / 养老系统 / 其他；nurse/duty 归普通病区，养老 host
//   按 26666 端口区分；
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
// 渲染纪律（KI-011/012/014/019/025/031）：渲染期只读自身字段与下游
// devices 实体；对话框在同步事件回调打开；异步结果经 update_in 回投；
// 布局只用 v_flex/h_flex；滚动容器 flex_1 + min_h_0。

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, div, px,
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
    DiscoveredDevice, DeviceGroup, adb_connect_addr, device_matches_filter, select_visible_devices,
};
use crate::services::adb::{AdbError, AdbService, CONNECT_TIMEOUT_SECS, connect_failure_explain};
use crate::services::device_discovery::{
    BATCH_DEVICE_INTERVAL, DEFAULT_COLLECT_WINDOW, DeviceDiscoveryService, OPEN_ADB_ATTEMPT_WAIT,
    OPEN_ADB_MAX_ATTEMPTS, OPEN_ADB_RETRY_INTERVAL, OpenAdbStatus,
};
use crate::services::device_service::{DeviceService, DeviceServiceEvent};
use crate::services::operation_log::{self, OpLogLevel};

/// 收到 OPEN_ADB 回执后自动 `adb connect` 的最大尝试次数（刚开启 adb 时
/// adbd 可能需片刻才监听 5555，失败时短暂重试）。
const ADB_CONNECT_ATTEMPTS: u32 = 3;
/// 自动 `adb connect` 重试间隔。
const ADB_CONNECT_RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// 单台设备的 N2 操作（OPEN_ADB + 自动连接）进度/结果（回写到列表行）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeviceOpenState {
    /// 正在下发 OPEN_ADB / 等待设备回执
    Opening,
    /// 已收到回执，正在 adb connect
    Connecting,
    /// 成功：收到回执且 adb connect 成功（携带 adb 原始成功输出）
    Connected(String),
    /// 失败：回执超时、发送失败或 adb connect 失败（中文原因）
    Failed(String),
    /// 用户取消 / 离页中止
    Cancelled,
}

impl DeviceOpenState {
    /// 是否仍在执行中（行内转圈）。
    fn is_active(&self) -> bool {
        matches!(self, Self::Opening | Self::Connecting)
    }

    /// 行内结果文案。
    fn label(&self) -> String {
        match self {
            Self::Opening => "正在打开 ADB（等待设备回执）…".to_string(),
            Self::Connecting => "已收到回执，正在自动 adb connect…".to_string(),
            Self::Connected(detail) => format!("已打开 ADB 并连接：{detail}"),
            Self::Failed(reason) => format!("失败：{reason}"),
            Self::Cancelled => "已取消".to_string(),
        }
    }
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
    /// N2 操作进行中（OPEN_ADB + 自动 adb connect，串行逐台）
    opening: bool,
    /// N2 操作代际号（离页/重新发起时递增，旧任务结果自行丢弃）
    op_generation: u64,
    /// 当前 N2 操作的取消标志（取消操作/离页时置位，串行循环尽快退出）
    op_cancel: Option<Arc<AtomicBool>>,
    /// N2 当前进度文案
    op_progress: Option<SharedString>,
    /// 逐台 N2 结果（键 = MAC 归一）
    op_status: HashMap<String, DeviceOpenState>,
    /// 可选单播目标 IP（留空 = 受限广播 255.255.255.255）
    ip_input: Entity<InputState>,
    /// 当前分组 Tab（None = 全部，默认选中；其余按病区/系统分组）
    active_group: Option<DeviceGroup>,
    /// 设备过滤输入框（按 IP / 设备名称 / 设备类型过滤当前分组列表）
    filter_input: Entity<InputState>,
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

    /// 离开页面（Root set_module 调用）：取消进行中的发现/打开 ADB 并丢弃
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
            self.status = Some("已离开页面，打开 ADB 操作已取消".into());
        }
        cx.notify();
    }

    /// 发起一次设备发现（用户显式点击触发）。
    fn start_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening {
            operation_log::notify_warn(
                window,
                cx,
                "正在打开 ADB，请等待完成或取消后再开始发现",
            );
            return;
        }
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

    /// 检查是否允许发起 N2 操作：发现与打开 ADB 共用 UDP 套接字，须互斥
    /// （一方进行中时另一方禁用并提示）。
    fn open_adb_blocked(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.scanning {
            operation_log::notify_warn(
                window,
                cx,
                "正在发现设备，请等待发现结束或取消后再打开 ADB",
            );
            return true;
        }
        if self.opening {
            operation_log::notify_warn(
                window,
                cx,
                "已有打开 ADB 操作进行中，请等待完成或取消",
            );
            return true;
        }
        false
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
        if self.open_adb_blocked(window, cx) {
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
        if self.open_adb_blocked(window, cx) {
            return;
        }
        let targets: Vec<DiscoveredDevice> = self
            .discovered
            .iter()
            .filter(|d| d.is_operable() && self.checked.contains(&d.dedup_key()))
            .cloned()
            .collect();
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
            OPEN_ADB_MAX_ATTEMPTS,
            OPEN_ADB_ATTEMPT_WAIT.as_millis(),
            OPEN_ADB_RETRY_INTERVAL.as_millis(),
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
                    Ok(OpenAdbStatus::Receipt) => {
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
                    Ok(OpenAdbStatus::Timeout) => {
                        fail_count += 1;
                        let reason = format!(
                            "未收到设备回执（最多尝试 {OPEN_ADB_MAX_ATTEMPTS} 次，每次等待 {} 秒、重试间隔 ≥{} 秒；请确认设备内 ITC 医护 App 正在运行、网络可达）",
                            OPEN_ADB_ATTEMPT_WAIT.as_secs_f32(),
                            OPEN_ADB_RETRY_INTERVAL.as_secs_f32(),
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
                    Ok(OpenAdbStatus::Cancelled) => {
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

    /// 取消进行中的 N2 操作（软取消：置位后单台当前等待最多 100ms 内结束，
    /// 剩余设备在线程内标记为已取消）。
    fn cancel_open_adb(&mut self, cx: &mut Context<Self>) {
        if !self.opening {
            return;
        }
        if let Some(flag) = &self.op_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        self.op_progress = Some("正在取消打开 ADB…".into());
        tracing::info!("打开 ADB：用户请求取消");
        cx.notify();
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
        let accent_bg = cx.theme().accent;
        let primary = cx.theme().primary;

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

        // 分组 Tab：第一个固定为「全部」并默认选中；其余按病区/系统分组
        let group_tabs: Vec<(Option<DeviceGroup>, &'static str)> = vec![
            (None, "全部"),
            (Some(DeviceGroup::General), DeviceGroup::General.label()),
            (Some(DeviceGroup::Surgery), DeviceGroup::Surgery.label()),
            (Some(DeviceGroup::Icu), DeviceGroup::Icu.label()),
            (Some(DeviceGroup::Elderly), DeviceGroup::Elderly.label()),
            (Some(DeviceGroup::Other), DeviceGroup::Other.label()),
        ];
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
                    .child(Input::new(&self.ip_input).small().cleanable(true)),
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
            .gap_1()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(gpui::hsla(0.09, 0.85, 0.5, 0.12))
            .child(
                h_flex()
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
                        .text_xs(),
                    ),
            )
            .child(
                Label::new(
                    "协议无鉴权、无校验位（同网段任何人都可下发同样指令，属 App 既有设计）；广播仅同子网可达，跨网段请填写已知 IP 单播发现；Windows 首次使用可能需在防火墙放行 UDP 16666 与 26666 入站。非 Android 设备（音频交换机、控制器、走廊屏等）会如实展示但不可操作。",
                )
                .text_xs()
                .text_color(muted_fg),
            );

        // ---------- 状态行（发现/打开 ADB 中：转圈 + 主色文字；失败：危险色；其余：次要色） ----------
        let busy = scanning || opening;
        let status_text = if opening {
            op_progress
                .clone()
                .map(|text| text.to_string())
                .unwrap_or_else(|| "正在打开 ADB…".to_string())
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
        let filter_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(
                div().flex_1().min_w_0().child(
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
                        })),
                ),
            )
            .child(
                div()
                    .w(px(280.))
                    .flex_none()
                    .child(Input::new(&self.filter_input).small().cleanable(true)),
            );

        // ---------- 批量选择条（复用应用管理页批量卸载交互模式；勾选作用于当前可见列表） ----------
        let batch_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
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
                        this.child(
                            Button::new("discovery-batch-open-adb")
                                .danger()
                                .small()
                                .icon(IconName::Smartphone)
                                .label(format!("打开 ADB（{checked_count}）"))
                                .disabled(scanning)
                                .tooltip("对已勾选的 Android 设备逐台下发 OPEN_ADB（二次确认后执行），收到回执后自动 adb connect <IP>:5555")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_batch_open.update(cx, |view, cx| {
                                        view.confirm_open_adb_checked(window, cx)
                                    });
                                }),
                        )
                    })
                })
            })
            .when(opening, |this| {
                let weak_op_cancel = weak.clone();
                this.child(
                    Label::new("打开 ADB 进行中…")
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
                                .update(cx, |view, cx| view.cancel_open_adb(cx));
                        }),
                )
            })
            .when(non_android_count > 0, |this| {
                this.child(
                    Label::new(format!(
                        "已跳过 {non_android_count} 台非 Android 设备（不支持 ADB 操作）"
                    ))
                    .text_xs()
                    .text_color(cx.theme().warning),
                )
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
                .map(|device| {
                    let operable = device.is_operable();
                    let key = device.dedup_key();
                    let is_checked = self.checked.contains(&key);
                    let online = online_ips.contains(&device.ip);
                    let text_color = if operable { foreground } else { muted_fg };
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
                    let can_open = operable && !scanning && !opening;
                    let op_state = op_status.get(&key).cloned();

                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(border)
                        .bg(accent_bg)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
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
                                    .text_color(if operable { success } else { muted_fg })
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
                                    .text_color(if operable { foreground } else { muted_fg })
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
                                    .text_color(muted_fg)
                                    .flex_none(),
                                )
                                .when(online, |this| {
                                    this.child(
                                        Label::new("ADB 已在线")
                                            .text_xs()
                                            .text_color(success)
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
                                .child(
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
                                            this.tooltip("正在打开 ADB，请等待完成或取消")
                                        })
                                        .on_click(move |_, window, cx| {
                                            let device = device_for_open.clone();
                                            let _ = weak_open.update(cx, |view, cx| {
                                                view.confirm_open_adb_single(device, window, cx)
                                            });
                                        }),
                                ),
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
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("MAC：{}", device.mac))
                                        .text_xs()
                                        .text_color(text_color),
                                )
                                .child(
                                    Label::new(format!("掩码：{}", device.mask))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("网关：{}", device.gateway))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("DNS：{}", device.dns))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("来源：{}", device.source_ip))
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                        .when(op_state.is_some(), |this| {
                            let state = op_state.clone().expect("op_state 已判空");
                            let state_color = match &state {
                                DeviceOpenState::Opening | DeviceOpenState::Connecting => primary,
                                DeviceOpenState::Connected(_) => success,
                                DeviceOpenState::Failed(_) => danger,
                                DeviceOpenState::Cancelled => muted_fg,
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
                                        this.child(Spinner::new().small().color(primary))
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
            .child(list_area)
    }
}
