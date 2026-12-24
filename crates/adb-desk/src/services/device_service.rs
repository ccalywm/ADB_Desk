// DeviceService：设备发现与状态管理的唯一来源（架构约束：其他模块不得重复实现）。
//
// 数据流（事件驱动，无轮询，DECISIONS D-006 方案 1 已验证可行）：
//   adb track-devices 长驻子进程
//     → infra::process 流式读取（字节块）
//     → 按 4 位十六进制长度前缀分帧（domain::device::split_track_frames）
//     → 解析设备序列号与状态
//     → 更新设备表（保留已拉取的详情字段）
//     → 新上线设备异步拉取详情（getprop）
//     → cx.notify() 驱动 UI 重渲染 + 发出 DeviceServiceEvent 供订阅
//
// 进程生命周期：track 进程句柄保存在实体内；实体释放或显式 stop 时自动 kill
// （约束 3.4-3/5）。ADB Server 重启后旧 track 连接会断开（Exit 消息），
// 自动重连（指数退避，上限 8 秒，非高频轮询）。

use std::collections::HashMap;
use std::time::Duration;

use futures::StreamExt as _;
use gpui::{AsyncApp, Context, EventEmitter, SharedString};

use crate::domain::device::{
    Device, DeviceState, apply_props, parse_track_devices_payload, split_track_frames,
};
use crate::infra::process::{ProcessHandle, StreamChunk};
use crate::services::adb::{AdbError, AdbService, CONNECT_TIMEOUT_SECS, connect_failure_explain};

/// 设备服务事件（UI 订阅后触发重渲染；错误详情通过 last_error/last_message 承载）。
#[derive(Debug, Clone, Copy)]
pub enum DeviceServiceEvent {
    /// 设备列表发生变化（连接/断开/状态变化）
    DevicesChanged,
    /// 某设备详情（型号/系统版本）已更新
    DeviceDetailUpdated,
    /// track-devices 进程意外退出，正在重连
    TrackerDisconnected,
    /// ADB 路径未配置或失效
    AdbUnavailable,
}

/// track 进程重连的初始/最大退避间隔。
const RECONNECT_INITIAL_DELAY: Duration = Duration::from_millis(500);
const RECONNECT_MAX_DELAY: Duration = Duration::from_secs(8);

/// 设备发现与状态管理服务。
pub struct DeviceService {
    adb: AdbService,
    /// 当前设备表（serial → Device），保持 track-devices 消息顺序
    devices: Vec<Device>,
    /// 各序列号的别名/收藏（来自配置，注入 Device 展示字段）
    aliases: HashMap<String, (Option<String>, bool)>,
    /// track-devices 进程句柄（None = 未启动）
    tracker_handle: Option<ProcessHandle>,
    /// track 流消费任务是否在运行（防止重复启动）
    tracker_running: bool,
    /// 当前重连退避间隔
    reconnect_delay: Duration,
    /// 最近一次错误信息（UI 显示用，中文）
    last_error: Option<SharedString>,
    /// 最近一次操作结果消息（如无线连接输出，UI 显示用）
    last_message: Option<SharedString>,
}

impl EventEmitter<DeviceServiceEvent> for DeviceService {}

impl DeviceService {
    pub fn new(adb: AdbService) -> Self {
        Self {
            adb,
            devices: Vec::new(),
            aliases: HashMap::new(),
            tracker_handle: None,
            tracker_running: false,
            reconnect_delay: RECONNECT_INITIAL_DELAY,
            last_error: None,
            last_message: None,
        }
    }

    /// 注入设备别名与收藏（配置加载/变更时调用）。
    pub fn set_aliases(&mut self, aliases: HashMap<String, (Option<String>, bool)>) {
        self.aliases = aliases;
        for device in &mut self.devices {
            if let Some((alias, favorite)) = self.aliases.get(&device.serial) {
                device.alias = alias.clone();
                device.favorite = *favorite;
            }
        }
    }

    /// 当前设备列表（只读快照引用）。
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    /// 最近一次错误（中文）。
    pub fn last_error(&self) -> Option<&SharedString> {
        self.last_error.as_ref()
    }

    /// 最近一次操作结果消息（如无线连接输出）。
    pub fn last_message(&self) -> Option<&SharedString> {
        self.last_message.as_ref()
    }

    /// track 进程是否在运行。
    pub fn is_tracking(&self) -> bool {
        self.tracker_running
    }

    /// 启动设备事件监听（幂等：已在运行则忽略）。
    /// ADB 未配置时记录中文错误并发出 AdbUnavailable 事件。
    pub fn start_tracking(&mut self, cx: &mut Context<Self>) {
        if self.tracker_running {
            return;
        }
        if self.adb.adb_path().is_none() {
            let message: SharedString = "尚未配置 ADB，无法监听设备：请在设置中指定 adb 路径".into();
            self.last_error = Some(message.clone());
            cx.emit(DeviceServiceEvent::AdbUnavailable);
            return;
        }

        match self.adb.track_devices() {
            Ok((handle, mut receiver)) => {
                self.tracker_handle = Some(handle);
                self.tracker_running = true;
                self.reconnect_delay = RECONNECT_INITIAL_DELAY;
                self.last_error = None;

                // 流消费任务：分帧 → 解析 → 更新 → 通知。
                // 数据到达驱动，无定时器轮询（约束 3.2/3.4-6）。
                cx.spawn(async move |this, cx| {
                    let mut buffer = String::new();
                    while let Some(chunk) = receiver.next().await {
                        match chunk {
                            StreamChunk::Stdout(bytes) => {
                                buffer.push_str(&String::from_utf8_lossy(&bytes));
                                let (messages, consumed) = split_track_frames(&buffer);
                                if consumed > 0 {
                                    buffer.drain(..consumed);
                                }
                                for message in messages {
                                    let entries = parse_track_devices_payload(&message);
                                    let should_fetch = this
                                        .update(cx, |service, cx| {
                                            service.apply_device_entries(entries, cx)
                                        })
                                        .unwrap_or_default();
                                    // 新上线设备：异步拉取详情（不阻塞流消费）
                                    for serial in should_fetch {
                                        Self::fetch_device_detail(serial, this.clone(), cx.clone());
                                    }
                                }
                            }
                            StreamChunk::Stderr(bytes) => {
                                let text = String::from_utf8_lossy(&bytes);
                                if !text.trim().is_empty() {
                                    tracing::warn!("track-devices stderr：{}", text.trim());
                                }
                            }
                            StreamChunk::Exit(code) => {
                                // 进程退出（Server 重启/adb 崩溃/被 kill）：标记断开并安排重连
                                let _ = this.update(cx, |service, cx| {
                                    service.tracker_running = false;
                                    service.tracker_handle = None;
                                    let reason: SharedString = match code {
                                        Some(code) => format!("track-devices 进程退出（退出码 {code}）"),
                                        None => "track-devices 进程被终止".to_string(),
                                    }.into();
                                    tracing::info!("{reason}，准备重连");
                                    cx.emit(DeviceServiceEvent::TrackerDisconnected);
                                });
                                Self::schedule_reconnect(this.clone(), cx.clone());
                                return;
                            }
                        }
                    }
                    // channel 关闭（接收端被释放）：同样安排重连
                    let _ = this.update(cx, |service, cx| {
                        if service.tracker_running {
                            service.tracker_running = false;
                            service.tracker_handle = None;
                            cx.emit(DeviceServiceEvent::TrackerDisconnected);
                            Self::schedule_reconnect_into(service, cx);
                        }
                    });
                })
                .detach();
            }
            Err(err) => {
                let message: SharedString = format!("启动设备监听失败：{err}").into();
                self.last_error = Some(message.clone());
                cx.emit(DeviceServiceEvent::AdbUnavailable);
            }
        }
    }

    /// 停止设备监听并清理进程（页面关闭/切换 adb 路径时调用，约束 3.4-5）。
    pub fn stop_tracking(&mut self, _cx: &mut Context<Self>) {
        if let Some(handle) = self.tracker_handle.take() {
            handle.kill();
        }
        self.tracker_running = false;
    }

    /// 手动刷新：一次性 `adb devices -l`（track 不可用时的兜底 + 用户主动刷新）。
    /// 刷新会补全 model/product 字段（track-devices 消息不含这些字段）。
    pub fn refresh_once(&mut self, cx: &mut Context<Self>) {
        if self.adb.adb_path().is_none() {
            let message: SharedString = "尚未配置 ADB，无法刷新设备列表".into();
            self.last_error = Some(message.clone());
            cx.emit(DeviceServiceEvent::AdbUnavailable);
            cx.notify();
            return;
        }
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.devices().await;
            let need_fetch = this
                .update(cx, |service, cx| match result {
                    Ok(output) => {
                        let devices = crate::domain::device::parse_devices_output(&output.stdout);
                        let entries: Vec<(String, DeviceState)> = devices
                            .iter()
                            .map(|d| (d.serial.clone(), d.state.clone()))
                            .collect();
                        let models: HashMap<String, (Option<String>, Option<String>)> = devices
                            .into_iter()
                            .map(|d| (d.serial.clone(), (d.model, d.product)))
                            .collect();
                        let need_fetch = service.apply_device_entries(entries, cx);
                        // 用 devices -l 的 model/product 补充（track 消息不含这些字段）
                        for device in &mut service.devices {
                            if let Some((model, product)) = models.get(&device.serial) {
                                if device.model.is_none() {
                                    device.model = model.clone();
                                }
                                if device.product.is_none() {
                                    device.product = product.clone();
                                }
                            }
                        }
                        service.last_error = None;
                        cx.emit(DeviceServiceEvent::DevicesChanged);
                        cx.notify();
                        need_fetch
                    }
                    Err(err) => {
                        service.last_error = Some(err.to_string().into());
                        cx.notify();
                        Vec::new()
                    }
                })
                .unwrap_or_default();
            for serial in need_fetch {
                Self::fetch_device_detail(serial, this.clone(), cx.clone());
            }
        })
        .detach();
    }

    /// 应用一条 track-devices 解析结果，返回需要拉取详情的新上线序列号列表。
    /// 保留已有设备的详情字段（model/android_version 等），仅更新状态。
    fn apply_device_entries(
        &mut self,
        entries: Vec<(String, DeviceState)>,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let mut need_fetch = Vec::new();
        let mut next_devices = Vec::with_capacity(entries.len());
        // 变更检测基线：修改前的 (serial, state) 快照
        let before: Vec<(String, DeviceState)> = self
            .devices
            .iter()
            .map(|d| (d.serial.clone(), d.state.clone()))
            .collect();

        for (serial, state) in entries {
            let existing = self.devices.iter().position(|d| d.serial == serial);
            let mut device = match existing {
                Some(ix) => self.devices.remove(ix),
                None => {
                    let mut device = Device::new(serial.clone(), state.clone());
                    if let Some((alias, favorite)) = self.aliases.get(&serial) {
                        device.alias = alias.clone();
                        device.favorite = *favorite;
                    }
                    device
                }
            };
            // 新上线且缺系统版本信息 → 拉取详情
            if matches!(state, DeviceState::Online) && device.android_version.is_none() {
                need_fetch.push(serial.clone());
            }
            device.state = state;
            next_devices.push(device);
        }

        let after: Vec<(String, DeviceState)> = next_devices
            .iter()
            .map(|d| (d.serial.clone(), d.state.clone()))
            .collect();
        self.devices = next_devices;

        if before != after {
            tracing::info!(
                "设备列表变更：{}",
                after
                    .iter()
                    .map(|(serial, state)| format!("{serial}={}", state.label()))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            cx.emit(DeviceServiceEvent::DevicesChanged);
            cx.notify();
        }
        need_fetch
    }

    /// 异步拉取单个设备详情（getprop）。失败仅记日志，不打扰用户（设备可能瞬间断开）。
    fn fetch_device_detail(serial: String, this: gpui::WeakEntity<Self>, mut cx: AsyncApp) {
        let adb_result = this.update(&mut cx, |service, _| service.adb.clone());
        let Ok(adb) = adb_result else { return };
        cx.spawn(async move |cx| {
            let props = adb.getprops(&serial).await;
            let _ = this.update(cx, |service, cx| match props {
                Ok(props) => {
                    if let Some(device) = service.devices.iter_mut().find(|d| d.serial == serial) {
                        apply_props(device, &props);
                        tracing::info!(
                            "设备详情已更新：{}（Android {:?}，API {:?}）",
                            serial,
                            device.android_version,
                            device.sdk_version
                        );
                        cx.emit(DeviceServiceEvent::DeviceDetailUpdated);
                        cx.notify();
                    }
                }
                Err(err) => {
                    tracing::warn!("拉取设备 {serial} 详情失败：{err}");
                }
            });
        })
        .detach();
    }

    /// 安排重连（退避递增）。必须在实体 update 上下文中调用。
    fn schedule_reconnect_into(this: &mut Self, cx: &mut Context<Self>) {
        let delay = this.reconnect_delay;
        this.reconnect_delay = (delay * 2).min(RECONNECT_MAX_DELAY);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |service, cx| {
                // 仅当仍未运行时重连（用户可能已手动 stop 或重启了 track）
                if !service.tracker_running {
                    tracing::info!("重连 track-devices（退避 {:?}）", delay);
                    service.start_tracking(cx);
                }
            });
        })
        .detach();
    }

    /// 安排重连（弱引用入口，供流任务在实体更新后调用）。
    fn schedule_reconnect(this: gpui::WeakEntity<Self>, cx: AsyncApp) {
        cx.spawn(async move |cx| {
            let _ = this.update(cx, |service, cx| {
                if !service.tracker_running {
                    Self::schedule_reconnect_into(service, cx);
                }
            });
        })
        .detach();
    }

    /// 重启 ADB Server（仅供 UI 在用户二次确认后调用，约束 3.1-9）。
    /// 重启前停止 track 进程，重启完成后自动重新监听。
    pub fn restart_adb_server(&mut self, cx: &mut Context<Self>) {
        self.stop_tracking(cx);
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.restart_server().await;
            let _ = this.update(cx, |service, cx| match result {
                Ok(()) => {
                    service.last_error = None;
                    // Server 重启后重新建立监听；设备表清空等待 track 推送
                    service.devices.clear();
                    service.start_tracking(cx);
                    cx.emit(DeviceServiceEvent::DevicesChanged);
                    cx.notify();
                }
                Err(err) => {
                    service.last_error = Some(format!("重启 ADB Server 失败：{err}").into());
                    // 失败也尝试恢复监听（Server 可能仍存活）
                    service.start_tracking(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 无线连接设备（adb connect）。返回 Task，完成后给出结果文本（UI 通知展示）。
    /// track-devices 会随后自动推送新设备状态。
    ///
    /// 注意：`adb connect` 失败时退出码仍可能为 0（输出 "failed to connect to ..."），
    /// 需按输出判断成功与否；超时错误单独映射为含目标地址的中文提示，方便定位
    /// IP/端口填错（用户反馈：终端能连、应用超时，实际是应用连了另一个 IP）。
    pub fn connect_wireless(
        &mut self,
        host_port: String,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Option<String>> {
        let adb = self.adb.clone();
        let target = host_port.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.connect(&host_port).await;
            this.update(cx, |service, cx| {
                let message: SharedString = match result {
                    Ok(output) => {
                        // 不同 adb 版本成功/失败信息所在流不一致，取非空流
                        let raw = if output.stdout.trim().is_empty() {
                            output.stderr.trim().to_string()
                        } else {
                            output.stdout.trim().to_string()
                        };
                        if let Some(explain) = connect_failure_explain(&raw) {
                            let msg = format!("{explain}（目标：{target}；ADB 原始输出：{raw}）");
                            service.last_error = Some(msg.clone().into());
                            msg
                        } else {
                            // track-devices 会随后推送新设备
                            service.last_error = None;
                            if raw.is_empty() {
                                format!("已连接 {target}")
                            } else {
                                raw
                            }
                        }
                    }
                    Err(err) => {
                        let msg = match err {
                            AdbError::Timeout { .. } => format!(
                                "无线连接超时：{target} 在 {CONNECT_TIMEOUT_SECS} 秒内无响应。请确认 IP 与端口填写正确（可先在终端执行 adb connect {target} 验证），且设备与电脑在同一局域网"
                            ),
                            other => format!("无线连接失败：{other}"),
                        };
                        service.last_error = Some(msg.clone().into());
                        msg
                    }
                }
                .into();
                service.last_message = Some(message.clone());
                cx.notify();
                message.to_string()
            })
            .ok()
        })
    }

    /// 断开无线设备（adb disconnect <serial>，返工 R5）。
    /// track-devices 会随后自动推送该设备移除，列表无需手动删。
    /// 非破坏性操作（只断开连接，设备端无副作用），不要求二次确认。
    pub fn disconnect_wireless(
        &mut self,
        serial: String,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Option<String>> {
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.disconnect(Some(&serial)).await;
            this.update(cx, |service, cx| {
                let message: SharedString = match result {
                    Ok(output) => {
                        let text = output.stdout.trim().to_string();
                        let text = if text.is_empty() {
                            format!("已断开 {serial}")
                        } else {
                            text
                        };
                        service.last_error = None;
                        text
                    }
                    Err(err) => {
                        service.last_error = Some(err.to_string().into());
                        format!("断开 {serial} 失败：{err}")
                    }
                }
                .into();
                service.last_message = Some(message.clone());
                cx.notify();
                message.to_string()
            })
            .ok()
        })
    }

    /// Android 11+ 无线调试配对（adb pair）。返回 Task，完成后给出结果文本。
    /// 配对码为一次性敏感信息：不写日志、不持久化。
    /// 注意：部分 adb 版本配对成功也返回非零码，需按输出内容判断成功与否。
    pub fn pair_wireless(
        &mut self,
        host_port: String,
        pairing_code: String,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Option<String>> {
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.pair(&host_port, &pairing_code).await;
            // 输出文本合并 stdout+stderr（不同 adb 版本成功信息所在流不一致）
            let combined = |output: &crate::infra::process::CommandOutput| {
                let mut text = output.stdout.trim().to_string();
                let err = output.stderr.trim();
                if !err.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(err);
                }
                text
            };
            let message: String = match &result {
                Ok(output) => combined(output),
                Err(err) => err.to_string(),
            };
            let succeeded = message.contains("Successfully paired");
            this.update(cx, |service, cx| {
                if succeeded {
                    service.last_error = None;
                } else {
                    service.last_error = Some(message.clone().into());
                }
                service.last_message = Some(message.clone().into());
                cx.notify();
                message
            })
            .ok()
        })
    }

    /// 更新内部 AdbService 的 adb 路径（设置变更后调用），并重启监听。
    pub fn update_adb_path(&mut self, path: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.stop_tracking(cx);
        self.adb.set_adb_path(path);
        self.devices.clear();
        self.start_tracking(cx);
        cx.notify();
    }
}

impl Drop for DeviceService {
    fn drop(&mut self) {
        // 实体释放时终止 track 进程，防止孤儿进程（约束 3.4-5）
        if let Some(handle) = self.tracker_handle.take() {
            handle.kill();
        }
    }
}
