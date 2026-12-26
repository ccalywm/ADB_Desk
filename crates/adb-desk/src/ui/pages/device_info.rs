// 模块 E：设备信息与监控（第六阶段）。
//
// 形态与文件管理/Logcat/应用管理一致（D-014）：实体页面 + ListState 虚拟列表，
// Root 在 set_module 事件上下文懒创建（KI-012：禁止渲染期创建实体）。
//
// 采集纪律（约束 3.4-6 / 计划"禁止频繁 dumpsys"）：
// - 静态信息（getprop/CPU/屏幕）进入页面采集一次并缓存，切设备才重查；
// - 动态信息（内存/存储/电池/网络/进程）手动刷新，或用户开启自动刷新后
//   按配置间隔（钳制 ≥1 秒）周期采集；离开页面停止自动刷新（Root 调 deactivate）；
// - 数据到达驱动 cx.notify；自动刷新是用户显式配置的监控语义，间隔下限保护。
//
// 渲染纪律（KI-011/012/013/014）：
// - 渲染期只读自身状态，禁止 read_with Root；WeakEntity::update 只在事件回调；
// - 布局只用 v_flex/h_flex；需要全高子元素的 h_flex 行加 items_stretch；
// - 滚动容器 flex_1 + min_h_0；危险操作（结束进程）AlertDialog 二次确认（约束 3.5-2）。


use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{
    rgb, App, AppContext as _, Context, Hsla, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement as _, Render, SharedString, Styled as _, Subscription, WeakEntity,
    Window, div, linear_color_stop, linear_gradient, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::device_info::{
    cpu_usage_percent, format_uptime, memory_used_percent, BatteryStatus, DeviceStaticInfo,
    ProcessEntry,
};
use crate::domain::file::human_size;
use crate::services::device_info_service::{DeviceInfoService, DynamicInfo, MIN_AUTO_REFRESH_SECS};
use crate::ui::root::Root;
use crate::ui::theme;

/// 进程行高（虚拟列表统一行高，与其他页面一致）。
const ROW_HEIGHT: f32 = 28.0;

/// 页面实体：设备信息与监控。
pub struct DeviceInfoView {
    service: DeviceInfoService,
    /// 设备快捷控制服务（返工 R5：亮度/音量卡片读取与调节共用）
    control: crate::services::device_control::DeviceControlService,
    /// Root 弱引用（自动刷新设置持久化；仅事件回调/异步任务中 update，KI-011）
    root: WeakEntity<Root>,

    /// 目标设备（跟随全局选择，D-015）
    serial: Option<String>,

    /// 静态信息（进页采集一次缓存；切设备重查）
    static_info: Option<DeviceStaticInfo>,
    static_loading: bool,
    /// 动态信息（手动/自动刷新）
    dynamic: Option<DynamicInfo>,
    /// 动态采集进行中（**仅手动刷新**）——驱动刷新按钮禁用态与卡片
    /// 「采集中…」；自动刷新不置位，避免按钮随采集周期反复禁用/恢复
    /// 产生闪烁（返工 M5）
    dynamic_loading: bool,
    /// 动态采集进行中（**仅自动刷新**）——仅供自动循环防命令堆积，
    /// 不参与任何 UI 渲染
    auto_inflight: bool,
    /// 采集错误（中文）
    error: Option<SharedString>,
    /// 上次刷新时间（本地时间戳展示）
    last_refresh: Option<String>,

    // ---- 亮度/音量卡片（返工 R5）----
    /// 当前亮度（含自动亮度标志；None = 未读取/读取失败）
    av_brightness: Option<crate::services::device_control::BrightnessState>,
    /// 五路音量（dumpsys audio 解析）
    av_volumes: Vec<crate::domain::device_control::StreamVolume>,
    /// 亮度/音量读取进行中（调节后立即回读时防重入）
    av_loading: bool,

    /// 自动刷新开关与间隔（秒；来自配置，改动即持久化）
    auto_refresh: bool,
    refresh_secs: u32,
    /// 自动刷新代际号（关闭/离开页面/切设备时递增，旧定时任务自行退出）
    refresh_generation: u64,

    /// 进程列表虚拟滚动状态
    list_state: ListState,
    /// 进程名过滤（渲染时应用，不重新采集）
    process_filter: gpui::Entity<InputState>,
    /// 进程列表排序
    process_sort: ProcessSort,

    // ---- Win11 任务管理器风格监控条（返工 P4）----
    // 四通道各 60 点历史（新样本在前；折线图从右向左绘制，右侧最新）
    /// CPU 占用率历史（%）
    cpu_hist: VecDeque<f32>,
    /// 内存占用率历史（%）
    mem_hist: VecDeque<f32>,
    /// 磁盘总吞吐历史（MB/s，/proc/diskstats 扇区差分）
    disk_hist: VecDeque<f32>,
    /// 网络总速率历史（KB/s，/proc/net/dev 累计字节差分）
    net_hist: VecDeque<f32>,
    /// 网络收/发分速（KB/s，最新值，辅助文字用）
    net_rx_kbps: f32,
    net_tx_kbps: f32,
    /// 磁盘读/写分速（MB/s，最新值）
    disk_read_mbps: f32,
    disk_write_mbps: f32,
    /// 差分基线快照
    prev_cpu_ticks: Option<crate::domain::device_info::CpuTicks>,
    prev_disk_sectors: Option<crate::domain::device_info::DiskSectors>,
    prev_net_bytes: Option<(u64, u64)>,
    /// 上次采样时刻（速率 = 增量 / 实际间隔，间隔抖动不影响数值）
    prev_sample_at: Option<Instant>,

    _subs: Vec<Subscription>,
}

/// 监控历史点数（返工 P4：Win11 任务管理器风格，60 个采样点，
/// 1 秒间隔 ≈ 1 分钟窗口；有界缓存约束 3.4-7）。
const HISTORY_LEN: usize = 60;

/// Win11 任务管理器四栏主题色（返工 P4 用户指定色值）。
const CHART_CPU: u32 = 0x0078D4; // 蓝
const CHART_MEM: u32 = 0x8764B8; // 紫
const CHART_DISK: u32 = 0xCA5010; // 橙
const CHART_NET: u32 = 0x107C10; // 绿

/// 进程列表排序方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ProcessSort {
    /// 按内存占用降序（默认：最有诊断价值）
    #[default]
    Memory,
    Name,
    Pid,
}

impl ProcessSort {
    fn label(&self) -> &'static str {
        match self {
            Self::Memory => "按内存",
            Self::Name => "按名称",
            Self::Pid => "按 PID",
        }
    }

    fn next(&self) -> Self {
        match self {
            Self::Memory => Self::Name,
            Self::Name => Self::Pid,
            Self::Pid => Self::Memory,
        }
    }
}

impl DeviceInfoView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        service: DeviceInfoService,
        control: crate::services::device_control::DeviceControlService,
        root: WeakEntity<Root>,
        serial: Option<String>,
        auto_refresh: bool,
        refresh_secs: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("设备信息页创建：目标设备={serial:?}");
        let process_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("过滤进程名…"));

        let mut view = Self {
            service,
            control,
            root,
            serial,
            static_info: None,
            static_loading: false,
            dynamic: None,
            dynamic_loading: false,
            auto_inflight: false,
            error: None,
            last_refresh: None,
            av_brightness: None,
            av_volumes: Vec::new(),
            av_loading: false,
            auto_refresh,
            refresh_secs: refresh_secs.max(MIN_AUTO_REFRESH_SECS),
            refresh_generation: 0,
            list_state: ListState::new(0, ListAlignment::Top, px(600.)),
            process_filter: process_filter.clone(),
            process_sort: ProcessSort::default(),
            cpu_hist: VecDeque::new(),
            mem_hist: VecDeque::new(),
            disk_hist: VecDeque::new(),
            net_hist: VecDeque::new(),
            net_rx_kbps: 0.0,
            net_tx_kbps: 0.0,
            disk_read_mbps: 0.0,
            disk_write_mbps: 0.0,
            prev_cpu_ticks: None,
            prev_disk_sectors: None,
            prev_net_bytes: None,
            prev_sample_at: None,
            _subs: Vec::new(),
        };

        // 过滤输入 → 重渲染（过滤在渲染时应用，不重新采集）
        view._subs.push(cx.subscribe_in(
            &process_filter,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        view.reload_all(cx);
        view
    }

    /// 同步目标设备（Root 的 observe/select_device 回调调用，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial != serial {
            self.serial = serial;
            // 切设备：静态缓存作废（新设备重新采集），停止旧自动刷新循环
            self.static_info = None;
            self.dynamic = None;
            self.error = None;
            // 亮度/音量属于旧设备，清空避免跨设备残值闪现（返工 R5）
            self.av_brightness = None;
            self.av_volumes.clear();
            // 监控历史与差分基线属于旧设备，清空避免跨设备混样（返工 G6/P4）
            self.reset_monitor();
            self.refresh_generation += 1;
            self.reload_all(cx);
        }
    }

    /// 清空监控历史与差分基线（切设备时调用，避免跨设备数据混淆）。
    fn reset_monitor(&mut self) {
        self.cpu_hist.clear();
        self.mem_hist.clear();
        self.disk_hist.clear();
        self.net_hist.clear();
        self.net_rx_kbps = 0.0;
        self.net_tx_kbps = 0.0;
        self.disk_read_mbps = 0.0;
        self.disk_write_mbps = 0.0;
        self.prev_cpu_ticks = None;
        self.prev_disk_sectors = None;
        self.prev_net_bytes = None;
        self.prev_sample_at = None;
    }

    /// 离开页面：停止自动刷新（Root set_module 调用，约束 3.4-9）。
    /// 只递增代际号让定时任务退出，已采集数据保留（回来仍可见）。
    pub fn deactivate(&mut self, _cx: &mut Context<Self>) {
        self.refresh_generation += 1;
    }

    /// 再次进入页面：按当前开关状态恢复自动刷新循环（静态信息已缓存不重查）。
    pub fn activate(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial != serial {
            self.sync(serial, cx);
            return;
        }
        if self.auto_refresh {
            self.spawn_auto_refresh(cx);
        }
    }

    // ---- 数据采集 ----

    /// 全量刷新：静态 + 动态（进入页面/切设备）。
    fn reload_all(&mut self, cx: &mut Context<Self>) {
        self.load_static(cx);
        self.load_dynamic(false, cx);
        // 亮度/音量卡片（返工 R5）：进页/切设备/手动刷新时读取。
        // 不并入 1 秒自动刷新——亮度音量不会自变，且 dumpsys audio 偏重，
        // 只在手动刷新与调节后回读（按需，约束 3.4-6）
        self.load_av(cx);
        if self.auto_refresh {
            self.spawn_auto_refresh(cx);
        }
    }

    // ---- 亮度/音量卡片（返工 R5，D-040） ----

    /// 读取当前亮度与五路音量（并发；单项失败降级，不弹错误——辅助信息）。
    fn load_av(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.av_brightness = None;
            self.av_volumes.clear();
            return;
        };
        if self.av_loading {
            return;
        }
        self.av_loading = true;
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let (brightness, volumes) =
                futures::join!(control.get_brightness(&serial), control.get_volumes(&serial));
            let _ = this.update(cx, |view, cx| {
                view.av_loading = false;
                view.av_brightness = Some(brightness);
                view.av_volumes = volumes.unwrap_or_else(|err| {
                    tracing::warn!("读取设备音量失败（卡片显示 —）：{err}");
                    Vec::new()
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// 亮度步进（+/-；当前值未知时不盲调）。调节后回读刷新。
    fn adjust_av_brightness(&mut self, delta: i16, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备");
            return;
        };
        let Some(current) = self.av_brightness.and_then(|b| b.value) else {
            return;
        };
        let target = ((current as i16 + delta).clamp(0, 255)) as u8;
        if target == current {
            return;
        }
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.set_brightness(&serial, target).await;
            let _ = this.update_in(cx, |view, window, cx| {
                if let Err(err) = result {
                    crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("调节亮度失败：{err}"),
                    );
                }
                view.load_av(cx);
            });
        })
        .detach();
    }

    /// 指定流音量步进（+/-；服务按流 [min,max] 钳制）。调节后回读刷新。
    fn adjust_av_volume(
        &mut self,
        stream: crate::domain::device_control::AudioStream,
        delta: i16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备");
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.adjust_volume(&serial, stream, delta).await;
            let _ = this.update_in(cx, |view, window, cx| {
                if let Err(err) = result {
                    crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("调节{}音量失败：{err}", stream.label()),
                    );
                }
                view.load_av(cx);
            });
        })
        .detach();
    }

    /// 采集静态信息（缓存语义：已有结果时跳过——getprop/dumpsys 属重量命令）。
    fn load_static(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.error = Some("没有可用的在线设备，请先在设备管理页连接设备。".into());
            return;
        };
        if self.static_info.is_some() {
            return;
        }
        let service = self.service.clone();
        self.static_loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.collect_static(&serial).await;
            let _ = this.update(cx, |view, cx| {
                view.static_loading = false;
                match result {
                    Ok(info) => {
                        tracing::info!(
                            "设备静态信息采集成功：{:?}（Android {:?}，SDK {:?}）",
                            info.model, info.android_version, info.sdk_version
                        );
                        view.static_info = Some(info);
                        view.error = None;
                    }
                    Err(err) => {
                        view.error = Some(format!("设备信息采集失败：{err}").into());
                        tracing::warn!("设备静态信息采集失败：{err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 监控采样入历史（返工 P4：Win11 风格四通道，60 点有界环形）。
    ///
    /// 速率类指标（磁盘/网络）用累计计数器差分 ÷ 实际采样间隔——间隔抖动
    /// （命令耗时不均）不影响数值准确性；CPU 用 jiffies 差分（自带时间归一）；
    /// 内存为瞬时占比。首次采样只存基线不产点（无差分依据）。
    fn push_monitor_samples(&mut self, info: &DynamicInfo) {
        let now = Instant::now();
        let elapsed = self.prev_sample_at.map(|t| now.duration_since(t).as_secs_f32());
        self.prev_sample_at = Some(now);

        // CPU：jiffies 差分（cpu_usage_percent 内部已按 busy/total 归一）
        if let Some(cur) = info.cpu_ticks {
            if let Some(prev) = self.prev_cpu_ticks {
                if let Some(usage) = cpu_usage_percent(prev, cur) {
                    push_hist(&mut self.cpu_hist, usage);
                }
            }
            self.prev_cpu_ticks = Some(cur);
        }

        // 内存：瞬时占比
        if let Some(pct) = memory_used_percent(&info.memory) {
            push_hist(&mut self.mem_hist, pct);
        }

        // 磁盘：扇区差分 ÷ 实际间隔 → MB/s（扇区固定 512 字节）
        if let Some(cur) = info.disk_sectors {
            if let (Some(prev), Some(secs)) = (self.prev_disk_sectors, elapsed) {
                if secs > 0.05 && cur.read >= prev.read && cur.written >= prev.written {
                    let read_mbps =
                        (cur.read - prev.read) as f32 * 512.0 / secs / (1024.0 * 1024.0);
                    let write_mbps =
                        (cur.written - prev.written) as f32 * 512.0 / secs / (1024.0 * 1024.0);
                    self.disk_read_mbps = read_mbps;
                    self.disk_write_mbps = write_mbps;
                    push_hist(&mut self.disk_hist, read_mbps + write_mbps);
                }
            }
            self.prev_disk_sectors = Some(cur);
        }

        // 网络：全接口累计字节差分 ÷ 实际间隔 → KB/s（收+发合计驱动折线）
        let (rx, tx): (u64, u64) = info
            .net_stats
            .iter()
            .fold((0u64, 0u64), |(r, t), s| (r + s.rx_bytes, t + s.tx_bytes));
        if let (Some((prev_rx, prev_tx)), Some(secs)) = (self.prev_net_bytes, elapsed) {
            if secs > 0.05 && rx >= prev_rx && tx >= prev_tx {
                let rx_kbps = (rx - prev_rx) as f32 / secs / 1024.0;
                let tx_kbps = (tx - prev_tx) as f32 / secs / 1024.0;
                self.net_rx_kbps = rx_kbps;
                self.net_tx_kbps = tx_kbps;
                push_hist(&mut self.net_hist, rx_kbps + tx_kbps);
            }
        }
        self.prev_net_bytes = Some((rx, tx));
    }

    /// 采集动态信息。
    ///
    /// 返工 M5：`silent=true`（自动刷新循环专用）**不置 dynamic_loading、
    /// 不发起始 notify**——否则刷新按钮随采集周期反复「禁用变暗→恢复」
    /// 产生闪烁。手动来源（刷新按钮/进页/切设备/结束进程后）一律
    /// `silent=false`，行为不变（按钮禁用防重复点击 + 卡片「采集中…」）。
    fn load_dynamic(&mut self, silent: bool, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let service = self.service.clone();
        if silent {
            self.auto_inflight = true;
        } else {
            self.dynamic_loading = true;
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            let result = service.collect_dynamic(&serial).await;
            let _ = this.update(cx, |view, cx| {
                if silent {
                    view.auto_inflight = false;
                } else {
                    view.dynamic_loading = false;
                }
                match result {
                    Ok(info) => {
                        let procs = info.processes.len();
                        tracing::info!("设备动态信息采集成功：进程 {procs} 个");
                        view.push_monitor_samples(&info);
                        view.dynamic = Some(info);
                        view.error = None;
                        view.last_refresh =
                            Some(crate::services::operation_log::local_timestamp());
                        view.sync_list_count(cx);
                    }
                    Err(err) => {
                        view.error = Some(format!("设备信息采集失败：{err}").into());
                        tracing::warn!("设备动态信息采集失败：{err}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 自动刷新循环（代际号防竞态：关闭/离开页面/切设备后旧任务自行退出）。
    /// 定时器只在 auto_refresh 开启期间存在，间隔钳制 ≥ MIN_AUTO_REFRESH_SECS。
    fn spawn_auto_refresh(&mut self, cx: &mut Context<Self>) {
        if !self.auto_refresh {
            return;
        }
        self.refresh_generation += 1;
        let generation = self.refresh_generation;
        let interval =
            Duration::from_secs(self.refresh_secs.max(MIN_AUTO_REFRESH_SECS) as u64);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.refresh_generation != generation || !view.auto_refresh {
                            return false;
                        }
                        // 上一轮采集未完成时跳过本轮（防命令堆积；
                        // 手动刷新进行中同样跳过）
                        if !view.auto_inflight && !view.dynamic_loading {
                            view.load_dynamic(true, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
        })
        .detach();
    }

    /// 切换自动刷新（Switch 回调；经 Root 持久化配置）。
    fn toggle_auto_refresh(&mut self, on: bool, cx: &mut Context<Self>) {
        self.auto_refresh = on;
        if on {
            self.spawn_auto_refresh(cx);
        } else {
            self.refresh_generation += 1; // 停掉旧循环
        }
        let root = self.root.clone();
        let secs = self.refresh_secs;
        let _ = root.update(cx, |root, cx| {
            root.set_device_info_refresh(on, secs, cx);
        });
        cx.notify();
    }

    /// 设置刷新间隔（下拉选择回调；重开循环以应用新间隔）。
    fn set_refresh_secs(&mut self, secs: u32, cx: &mut Context<Self>) {
        self.refresh_secs = secs.max(MIN_AUTO_REFRESH_SECS);
        if self.auto_refresh {
            self.spawn_auto_refresh(cx);
        }
        let root = self.root.clone();
        let on = self.auto_refresh;
        let secs = self.refresh_secs;
        let _ = root.update(cx, |root, cx| {
            root.set_device_info_refresh(on, secs, cx);
        });
        cx.notify();
    }

    /// 结束进程（AlertDialog 确认后调用，约束 3.5-2）。
    /// 应用进程走 am force-stop（返工 F1：shell 用户 kill 应用进程必然
    /// Operation not permitted），非应用进程走 kill（权限不足时中文解释）。
    fn kill_process(
        &mut self,
        pid: u32,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let service = self.service.clone();
        let name_for_cmd = name.clone();
        cx.spawn(async move |this, cx| {
            let result = service.kill_process(&serial, pid, &name_for_cmd).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => {
                        tracing::info!("已结束进程：{name}（PID {pid}）");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已结束进程：{name}（PID {pid}，设备 {serial}）"),
                        );
                        view.load_dynamic(false, cx);
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("结束进程 {name}（PID {pid}）失败：{err}"),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 结束进程确认对话框（约束 3.5-2；对话框在同步事件回调中打开，KI-019）。
    fn confirm_kill(
        &mut self,
        pid: u32,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            let name = name.clone();
            alert
                .title(format!("结束进程：{name}（PID {pid}）？"))
                .width(px(460.))
                .description(
                    "进程将被立即终止，未保存的数据会丢失。应用进程经 am force-stop 停止；系统进程受设备权限保护，普通 shell 无法结束。",
                )
                .show_cancel(true)
                .ok_text("结束进程")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |view, cx| view.kill_process(pid, name.clone(), cx));
                    true
                })
        });
    }

    // ---- 渲染辅助 ----

    /// 过滤+排序后的进程列表（渲染与行闭包共用）。
    fn filtered_processes(&self, cx: &App) -> Vec<ProcessEntry> {
        let Some(dynamic) = &self.dynamic else {
            return Vec::new();
        };
        let query = self.process_filter.read(cx).value().trim().to_lowercase();
        let mut list: Vec<ProcessEntry> = dynamic
            .processes
            .iter()
            .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        match self.process_sort {
            ProcessSort::Memory => list.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb)),
            ProcessSort::Name => list.sort_by(|a, b| a.name.cmp(&b.name)),
            ProcessSort::Pid => list.sort_by_key(|p| p.pid),
        }
        list
    }

    /// 同步行数（过滤后的数量）并刷新。
    fn sync_list_count(&mut self, cx: &mut Context<Self>) {
        let count = self.filtered_processes(cx).len();
        if self.list_state.item_count() != count {
            self.list_state
                .reset_with_uniform_height(count, px(ROW_HEIGHT));
        }
        cx.notify();
    }
}

impl Render for DeviceInfoView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let xp = theme::is_xp_active(cx);

        let weak = cx.weak_entity();
        let no_device = self.serial.is_none();
        let dynamic_loading = self.dynamic_loading;
        let error = self.error.clone();
        let auto_refresh = self.auto_refresh;
        let refresh_secs = self.refresh_secs;
        let last_refresh = self.last_refresh.clone();
        let sort_label = self.process_sort.label();
        let process_sort = self.process_sort;

        // ---------- 顶部工具栏 ----------
        let weak_refresh = weak.clone();
        let weak_auto = weak.clone();
        let weak_secs = weak.clone();
        let weak_sort = weak.clone();

        // XP 主题下「刷新」「按内存」改用自绘 XP 按钮（深蓝灰边框 + 乳白微渐变 +
        // hover 琥珀橙描边）；其他主题保持组件库 Button，避免影响默认外观。
        let refresh_btn: gpui::AnyElement = if xp {
            theme::xp_button(
                "devinfo-refresh",
                IconName::RefreshCw,
                "刷新",
                "重新采集动态信息（内存/存储/电池/网络/进程 + 亮度/音量）",
                dynamic_loading || no_device,
                move |_, _, cx| {
                    let _ = weak_refresh.update(cx, |view, cx| {
                        view.load_dynamic(false, cx);
                        view.load_av(cx);
                    });
                },
            )
            .into_any_element()
        } else {
            Button::new("devinfo-refresh")
                .ghost()
                .small()
                .icon(IconName::RefreshCw)
                .label("刷新")
                .tooltip("重新采集动态信息（内存/存储/电池/网络/进程 + 亮度/音量）")
                .disabled(dynamic_loading || no_device)
                .on_click(move |_, _, cx| {
                    let _ = weak_refresh.update(cx, |view, cx| {
                        view.load_dynamic(false, cx);
                        view.load_av(cx);
                    });
                })
                .into_any_element()
        };

        let sort_btn: gpui::AnyElement = if xp {
            theme::xp_button(
                "devinfo-proc-sort",
                IconName::ArrowUpDown,
                sort_label,
                "进程列表排序方式（内存/名称/PID 循环切换）",
                false,
                move |_, _, cx| {
                    let _ = weak_sort.update(cx, |view, cx| {
                        view.process_sort = process_sort.next();
                        view.sync_list_count(cx);
                    });
                },
            )
            .into_any_element()
        } else {
            Button::new("devinfo-proc-sort")
                .ghost()
                .small()
                .icon(IconName::ArrowUpDown)
                .label(sort_label)
                .tooltip("进程列表排序方式（内存/名称/PID 循环切换）")
                .on_click(move |_, _, cx| {
                    let _ = weak_sort.update(cx, |view, cx| {
                        view.process_sort = process_sort.next();
                        view.sync_list_count(cx);
                    });
                })
                .into_any_element()
        };

        let toolbar = h_flex()
            .w_full()
            .h(px(34.))
            .px_2()
            .gap_2()
            .items_center()
            .when(xp, |this| this.border_b_1().border_color(rgb(0xACA899)))
            .when(!xp, |this| this.border_b_1().border_color(border))
            .child(refresh_btn)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("自动刷新").text_xs().text_color(muted_fg))
                    .child(
                        Switch::new("devinfo-auto-refresh")
                            .small()
                            .checked(auto_refresh)
                            .disabled(no_device)
                            .tooltip("按设定间隔周期采集动态信息（最短 1 秒）")
                            .on_change(move |checked, _, cx| {
                                let _ = weak_auto.update(cx, |view, cx| {
                                    view.toggle_auto_refresh(*checked, cx)
                                });
                            }),
                    ),
            )
            .child(
                Button::new("devinfo-interval")
                    .ghost()
                    .small()
                    .icon(IconName::Timer)
                    .label(format!("{refresh_secs} 秒"))
                    .dropdown_caret(true)
                    .disabled(!auto_refresh)
                    .dropdown_menu(move |menu: PopupMenu, _, _| {
                        let mut menu = menu.min_w(px(120.));
                        for secs in [1u32, 2, 3, 5, 10, 30] {
                            let weak = weak_secs.clone();
                            let is_current = secs == refresh_secs;
                            menu = menu.item(
                                PopupMenuItem::new(format!(
                                    "{}每 {secs} 秒",
                                    if is_current { "✓ " } else { "" }
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.set_refresh_secs(secs, cx)
                                    });
                                }),
                            );
                        }
                        menu
                    }),
            )
            .child(div().flex_1())
            .when_some(last_refresh, |this, t| {
                this.child(
                    Label::new(format!("上次刷新：{t}"))
                        .text_xs()
                        .text_color(muted_fg),
                )
            })
            .child(sort_btn);

        // XP 主题：工具栏底部双线凹凸分隔条（上 1px #ACA899 已由 toolbar 底边提供，
        // 下接 1px #FFFFFF 高光），形成工具栏与工作区的物理层级隔离。
        let toolbar_section = v_flex()
            .w_full()
            .flex_none()
            .child(toolbar)
            .when(xp, |this| {
                this.child(div().w_full().h(px(1.)).bg(rgb(0xFFFFFF)))
            });

        // ---------- 信息卡片区 ----------
        let cards = self.render_cards(&weak, cx);

        // ---------- 进程列表（右侧虚拟列表） ----------
        let processes = self.filtered_processes(cx);
        if self.list_state.item_count() != processes.len() {
            self.list_state
                .reset_with_uniform_height(processes.len(), px(ROW_HEIGHT));
        }
        let process_count = processes.len();

        let weak_kill = weak.clone();
        let proc_list = list(self.list_state.clone(), move |ix, _window, _cx| {
            let Some(proc) = processes.get(ix) else {
                return div().into_any_element();
            };
            let name = proc.name.clone();
            let pid = proc.pid;
            let kill_weak = weak_kill.clone();
            let kill_name = name.clone();
            h_flex()
                .id(SharedString::from(format!("proc-row-{pid}")))
                .h(px(ROW_HEIGHT))
                .w_full()
                .px_2()
                .gap_2()
                .items_center()
                .child(
                    Label::new(proc.user.clone())
                        .text_xs()
                        .text_color(muted_fg)
                        .w(px(80.))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    Label::new(format!("{pid}"))
                        .text_xs()
                        .text_color(muted_fg)
                        .w(px(60.))
                        .flex_none(),
                )
                .child(
                    Label::new(name)
                        .text_xs()
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    Label::new(human_size(proc.rss_kb * 1024))
                        .text_xs()
                        .text_color(muted_fg)
                        .w(px(70.))
                        .flex_none(),
                )
                .child(
                    Button::new(SharedString::from(format!("proc-kill-{pid}")))
                        .ghost()
                        .small()
                        .icon(IconName::CircleX)
                        .tooltip("结束进程（二次确认）")
                        .on_click(move |_, window, cx| {
                            let _ = kill_weak.update(cx, |view, cx| {
                                view.confirm_kill(pid, kill_name.clone(), window, cx)
                            });
                        }),
                )
                .into_any_element()
        });

        let process_pane = v_flex()
            .w(px(480.))
            .flex_none()
            .h_full()
            .border_1()
            .when(xp, |this| {
                this.border_color(rgb(0x919B9C))
                    .rounded(px(4.))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgb(0xFFFFFF), 0.0),
                        linear_color_stop(rgb(0xF1EFE2), 1.0),
                    ))
            })
            .when(!xp, |this| this.border_color(border).rounded_lg().bg(theme_bg))
            .overflow_hidden()
            .when(xp, |this| {
                this.child(div().w_full().h(px(1.)).bg(rgb(0xFFFFFF)))
            })
            // 进程标题行 + 过滤框
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Activity).small().text_color(muted_fg))
                    .child(
                        Label::new(format!("进程列表（{process_count}）"))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .w(px(180.))
                            .child(crate::ui::theme::xp_input(Input::new(&self.process_filter), cx).small().cleanable(true)),
                    ),
            )
            // 列标题
            .child(
                h_flex()
                    .w_full()
                    .h(px(24.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Label::new("用户").text_xs().text_color(muted_fg).w(px(80.)).flex_none())
                    .child(Label::new("PID").text_xs().text_color(muted_fg).w(px(60.)).flex_none())
                    .child(Label::new("名称").text_xs().text_color(muted_fg).flex_1().min_w_0())
                    .child(Label::new("内存").text_xs().text_color(muted_fg).w(px(70.)).flex_none())
                    .child(div().w(px(24.)).flex_none()),
            )
            // 虚拟列表（flex_1 + min_h_0，KI-014）
            .child(
                div()
                    .id("devinfo-proc-list-area")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(proc_list.size_full())
                    // 虚拟列表纵向滚动条（ListState 实现 ScrollbarHandle；
                    // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                    // 必须包一层 absolute + inset_0（原因同应用管理滚动条）。
                    .child(
                        div().absolute().inset_0().child(
                            Scrollbar::vertical(&self.list_state)
                                .id("devinfo-proc-vscroll")
                                .mode(ScrollbarMode::Always)
                                .viewport_from_layout(),
                        ),
                    )
                    .when(process_count == 0, |this| {
                        this.child(
                            v_flex()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(Icon::new(IconName::Activity).large().text_color(muted_fg))
                                .child(
                                    Label::new(if no_device {
                                        "没有可用的在线设备"
                                    } else {
                                        "暂无进程数据，点击刷新采集"
                                    })
                                    .text_xs()
                                    .text_color(muted_fg),
                                ),
                        )
                    }),
            );

        // ---------- Win11 任务管理器风格监控条（返工 P4：4 栏横向） ----------
        let monitor_strip = self.render_monitor_strip(cx);

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(toolbar_section)
            .when_some(error, |this, err| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                        .child(
                            Label::new(err.to_string())
                                .text_xs()
                                .text_color(danger)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
            })
            .child(
                // 主体：左列（信息卡片+进程面板）——监控条在下方通栏（M2e：
                // 原监控条嵌在左列内，左列被 480px 进程面板+220px 侧栏挤压，
                // 1280px 默认窗口（macOS）下每栏图表区宽度为负被 flex 压成
                // 零宽——四轮「图表不渲染」的真正根因是布局塌缩而非渲染
                // 管线，KI-025）
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .pb_0()
                    .gap_2()
                    .items_stretch()
                    // 左列：信息卡片（滚动）
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scrollbar()
                            .child(cards),
                    )
                    .child(process_pane),
            )
            // 监控条：页面底部通栏（全宽 4 栏，任何窗口宽度下图表区不塌缩）
            .child(
                div().w_full().px_2().pt_2().pb_2().child(monitor_strip),
            )
    }
}

impl DeviceInfoView {
    /// 信息卡片区：设备/系统/CPU/屏幕/内存/存储/电池。
    fn render_cards(&self, weak: &WeakEntity<Self>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let warning = cx.theme().warning;
        let theme_bg = cx.theme().background;
        let success = cx.theme().success;
        let xp = theme::is_xp_active(cx);

        let static_info = self.static_info.clone().unwrap_or_default();
        let dynamic = self.dynamic.clone();
        let static_loading = self.static_loading;
        let dynamic_loading = self.dynamic_loading;

        // ---- 设备卡片 ----
        let device_rows: Vec<(&str, String)> = vec![
            ("型号", static_info.model.clone().unwrap_or_else(|| "—".into())),
            ("品牌", static_info.brand.clone().unwrap_or_else(|| "—".into())),
            ("制造商", static_info.manufacturer.clone().unwrap_or_else(|| "—".into())),
            ("序列号", static_info.serial_no.clone().unwrap_or_else(|| "—".into())),
            ("硬件平台", static_info.hardware.clone().unwrap_or_else(|| "—".into())),
            ("主板平台", static_info.board_platform.clone().unwrap_or_else(|| "—".into())),
        ];

        // ---- 系统卡片 ----
        let system_rows: Vec<(&str, String)> = vec![
            (
                "Android 版本",
                static_info.android_version.clone().unwrap_or_else(|| "—".into()),
            ),
            (
                "SDK API",
                static_info
                    .sdk_version
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "Build",
                static_info.build_id.clone().unwrap_or_else(|| "—".into()),
            ),
            (
                "开机时长",
                dynamic
                    .as_ref()
                    .and_then(|d| d.uptime_secs)
                    .map(format_uptime)
                    .unwrap_or_else(|| "—".into()),
            ),
        ];

        // ---- 屏幕卡片 ----
        // （返工 R6：原 CPU 静态卡片已删除——核数/最大频率与底部监控条
        // CPU 栏的辅助小字重复，ABI 已并入监控条 CPU 栏第三行）
        let display_rows: Vec<(&str, String)> = {
            let d = &static_info.display;
            vec![
                (
                    "分辨率",
                    d.physical_size
                        .map(|(w, h)| format!("{w} × {h}"))
                        .unwrap_or_else(|| "—".into()),
                ),
                (
                    "密度 DPI",
                    match (d.physical_density, d.override_density) {
                        (Some(p), Some(o)) if o != p => format!("{p}（覆盖 {o}）"),
                        (Some(p), _) => format!("{p}"),
                        _ => "—".into(),
                    },
                ),
                (
                    "刷新率",
                    d.refresh_rate_hz
                        .map(|r| format!("{r:.2} Hz"))
                        .unwrap_or_else(|| "—".into()),
                ),
            ]
        };

        // ---- 内存卡片 ----
        let mem_rows: Vec<(&str, String)> = dynamic
            .as_ref()
            .map(|d| {
                let mem = &d.memory;
                let fmt = |kb: &Option<u64>| {
                    kb.map(|v| human_size(v * 1024))
                        .unwrap_or_else(|| "—".into())
                };
                let used_text = match (mem.total_kb, mem.available_kb) {
                    (Some(total), Some(avail)) => {
                        let used = total.saturating_sub(avail);
                        let pct = if total > 0 {
                            format!("（{:.0}%）", used as f32 / total as f32 * 100.0)
                        } else {
                            String::new()
                        };
                        format!("{} {pct}", human_size(used * 1024))
                    }
                    _ => "—".to_string(),
                };
                vec![
                    ("总内存", fmt(&mem.total_kb)),
                    ("已用（总量-可用）", used_text),
                    ("可用", fmt(&mem.available_kb)),
                    ("空闲", fmt(&mem.free_kb)),
                ]
            })
            .unwrap_or_default();

        // ---- 存储卡片（返工 F2：df -k 全部用户相关分区，不再只看 /data）----
        let storage_rows: Vec<(&str, String)> = match dynamic.as_ref() {
            Some(d) if !d.df_entries.is_empty() => {
                let mut rows: Vec<(&str, String)> = Vec::new();
                // 内部存储总量汇总（返工 G7：用户要看"总存储大小"，/data 为主体）
                if let Some((total, used, avail)) =
                    crate::domain::device_info::internal_storage(&d.df_entries)
                {
                    let pct = if total > 0 { used * 100 / total } else { 0 };
                    rows.push((
                        "内部存储",
                        format!(
                            "{} / {}（{}%，剩 {}）",
                            human_size(used * 1024),
                            human_size(total * 1024),
                            pct,
                            human_size(avail * 1024)
                        ),
                    ));
                }
                // 各分区明细（已按同物理存储去重：/data、/storage/emulated、
                // /sdcard 只保留 /data 一条）
                for e in &d.df_entries {
                    rows.push((
                        e.mount.as_str(),
                        format!(
                            "{} / {}（{}%，剩 {}）",
                            human_size(e.used_kb * 1024),
                            human_size(e.total_kb * 1024),
                            e.used_percent,
                            human_size(e.avail_kb * 1024)
                        ),
                    ));
                }
                rows
            }
            // df 失败回退：stat -f 的 /data 单项
            Some(d) => d
                .data_fs
                .as_ref()
                .map(|fs| {
                    vec![
                        (
                            "/data",
                            format!(
                                "{} / {}（{:.0}%，剩 {}）",
                                human_size(fs.used_bytes()),
                                human_size(fs.total_bytes()),
                                fs.used_percent().unwrap_or(0.0),
                                human_size(fs.avail_bytes())
                            ),
                        ),
                    ]
                })
                .unwrap_or_default(),
            None => Vec::new(),
        };

        // ---- 电池卡片 ----
        let battery_rows: Vec<(&str, String)> =
            match dynamic.as_ref().and_then(|d| d.battery.as_ref()) {
                Some(b) => {
                    let power: Vec<&str> = [
                        if b.ac_powered { Some("AC") } else { None },
                        if b.usb_powered { Some("USB") } else { None },
                        if b.wireless_powered { Some("无线") } else { None },
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
                    let status_text = b
                        .status
                        .map(|s| {
                            // rk 工控板外接供电但 status 常报 Unknown/Discharging，
                            // 有供电标记时补充说明（真实数据展示，不臆断）
                            if s == BatteryStatus::Unknown && !power.is_empty() {
                                "外接供电".to_string()
                            } else {
                                s.label().to_string()
                            }
                        })
                        .unwrap_or_else(|| "—".into());
                    vec![
                        ("电量", b.level.map(|l| format!("{l}%")).unwrap_or_else(|| "—".into())),
                        ("状态", status_text),
                        ("健康", b.health.clone().unwrap_or_else(|| "—".into())),
                        (
                            "温度",
                            b.temperature_c
                                .map(|t| format!("{t:.1} °C"))
                                .unwrap_or_else(|| "—".into()),
                        ),
                        (
                            "电压",
                            b.voltage_v
                                .map(|v| format!("{v:.2} V"))
                                .unwrap_or_else(|| "—".into()),
                        ),
                        ("技术", b.technology.clone().unwrap_or_else(|| "—".into())),
                        (
                            "供电",
                            if power.is_empty() { "无".to_string() } else { power.join(" + ") },
                        ),
                    ]
                }
                // 动态已采集但无电池（工控板常见）
                None if dynamic.is_some() => {
                    vec![("电池", "该设备无电池或未上报（工控板常见）".to_string())]
                }
                None => Vec::new(),
            };

        // 单项采集失败提示（partial_errors）
        let partial: Vec<String> = dynamic
            .as_ref()
            .map(|d| d.partial_errors.clone())
            .unwrap_or_default();

        // 卡片构造闭包（同构卡片统一样式）
        let card = |title: &'static str,
                    icon: IconName,
                    rows: Vec<(&str, String)>,
                    loading: bool| {
            v_flex()
                .flex_1()
                .min_w(px(300.))
                .border_1()
                .when(xp, |this| {
                    // XP 双色浮雕边：暖灰描边 #919B9C + 顶部 1px 白色内高光 +
                    // 极柔和垂直渐变 #FFFFFF → #F1EFE2。
                    this.border_color(rgb(0x919B9C))
                        .rounded(px(4.))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(rgb(0xFFFFFF), 0.0),
                            linear_color_stop(rgb(0xF1EFE2), 1.0),
                        ))
                })
                .when(!xp, |this| {
                    this.border_color(border).rounded_lg().bg(theme_bg)
                })
                .overflow_hidden()
                .when(xp, |this| {
                    this.child(div().w_full().h(px(1.)).bg(rgb(0xFFFFFF)))
                })
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .when(xp, |this| this.border_color(rgb(0xACA899)))
                        .when(!xp, |this| this.border_color(border))
                        .child(Icon::new(icon).small().text_color(muted_fg))
                        .child(Label::new(title).text_xs().font_semibold()),
                )
                .child(
                    v_flex()
                        .w_full()
                        .p_2()
                        .gap_0p5()
                        .when(loading && rows.is_empty(), |this| {
                            this.child(Label::new("采集中…").text_xs().text_color(muted_fg))
                        })
                        .when(!loading && rows.is_empty(), |this| {
                            this.child(Label::new("暂无数据").text_xs().text_color(muted_fg))
                        })
                        .children(rows.into_iter().map(|(label, value)| {
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_start()
                                .child(
                                    Label::new(label)
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .w(px(120.))
                                        .flex_none()
                                        .truncate(),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Label::new(value).text_xs().w_full()),
                                )
                        })),
                )
        };

        // ---- 亮度/音量卡片（返工 R5，D-040）：当前值 + 步进调节按钮 ----
        // 与其它卡片同构外框；行内容是可交互控件，card 闭包只渲染静态
        // (label, value) 行，故单独构造
        let no_device = self.serial.is_none();
        let av_loading = self.av_loading;
        let brightness = self.av_brightness;
        let volumes = self.av_volumes.clone();

        // 步进按钮行：标签 + 当前值 + [−] [+]（回调经 weak，事件闭包 KI-011）
        let mut av_rows: Vec<gpui::AnyElement> = Vec::new();
        {
            // 亮度行（0~255；自动亮度时值仍显示，调节会先切手动——服务层语义）
            let bri_text = match brightness {
                Some(b) => match b.value {
                    Some(v) if b.auto => format!("{v} / 255（自动）"),
                    Some(v) => format!("{v} / 255"),
                    None => "—".to_string(),
                },
                None => "—".to_string(),
            };
            let w_minus = weak.clone();
            let w_plus = weak.clone();
            let bri_disabled = no_device || brightness.and_then(|b| b.value).is_none();
            av_rows.push(
                av_step_row(
                    IconName::Sun,
                    "屏幕亮度",
                    bri_text,
                    bri_disabled,
                    muted_fg,
                    move |_, window, cx| {
                        let _ = w_minus.update(cx, |view, cx| {
                            view.adjust_av_brightness(-25, window, cx)
                        });
                    },
                    move |_, window, cx| {
                        let _ = w_plus.update(cx, |view, cx| {
                            view.adjust_av_brightness(25, window, cx)
                        });
                    },
                )
                .into_any_element(),
            );
        }
        // 五路音量行（通话/系统/铃声/媒体/闹钟）
        for stream in crate::domain::device_control::AudioStream::ALL {
            let vol = volumes.iter().find(|v| v.stream == stream).copied();
            let vol_text = match vol {
                Some(v) => format!("{} / {}", v.current, v.max),
                None => "—".to_string(),
            };
            let w_minus = weak.clone();
            let w_plus = weak.clone();
            let disabled = no_device || vol.is_none();
            let icon = match stream {
                crate::domain::device_control::AudioStream::Music => IconName::Music,
                crate::domain::device_control::AudioStream::Ring => IconName::Phone,
                crate::domain::device_control::AudioStream::Alarm => IconName::AlarmClock,
                _ => IconName::Volume2,
            };
            let label = match stream {
                crate::domain::device_control::AudioStream::VoiceCall => "通话音量",
                crate::domain::device_control::AudioStream::System => "系统音量",
                crate::domain::device_control::AudioStream::Ring => "铃声音量",
                crate::domain::device_control::AudioStream::Music => "媒体音量",
                crate::domain::device_control::AudioStream::Alarm => "闹钟音量",
            };
            av_rows.push(
                av_step_row(
                    icon,
                    label,
                    vol_text,
                    disabled,
                    muted_fg,
                    move |_, window, cx| {
                        let _ = w_minus.update(cx, |view, cx| {
                            view.adjust_av_volume(stream, -1, window, cx)
                        });
                    },
                    move |_, window, cx| {
                        let _ = w_plus.update(cx, |view, cx| {
                            view.adjust_av_volume(stream, 1, window, cx)
                        });
                    },
                )
                .into_any_element(),
            );
        }

        let av_card = v_flex()
            .flex_1()
            .min_w(px(300.))
            .border_1()
            .when(xp, |this| {
                this.border_color(rgb(0x919B9C))
                    .rounded(px(4.))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgb(0xFFFFFF), 0.0),
                        linear_color_stop(rgb(0xF1EFE2), 1.0),
                    ))
            })
            .when(!xp, |this| this.border_color(border).rounded_lg().bg(theme_bg))
            .overflow_hidden()
            .when(xp, |this| {
                this.child(div().w_full().h(px(1.)).bg(rgb(0xFFFFFF)))
            })
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .when(xp, |this| this.border_color(rgb(0xACA899)))
                    .when(!xp, |this| this.border_color(border))
                    .child(Icon::new(IconName::SlidersHorizontal).small().text_color(muted_fg))
                    .child(Label::new("亮度 / 音量").text_xs().font_semibold())
                    .child(div().flex_1())
                    .when(av_loading, |this| {
                        this.child(Label::new("读取中…").text_xs().text_color(muted_fg))
                    }),
            )
            .child(v_flex().w_full().p_2().gap_1().children(av_rows));

        v_flex()
            .w_full()
            .gap_2()
            .when(!partial.is_empty(), |this| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_0p5()
                        .children(partial.into_iter().map(|msg| {
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .small()
                                        .text_color(warning),
                                )
                                .child(Label::new(msg).text_xs().text_color(warning))
                        })),
                )
            })
            // 第一行：设备 + 系统
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card("设备", IconName::Smartphone, device_rows, static_loading))
                    .child(card(
                        "系统",
                        IconName::Cog,
                        system_rows,
                        static_loading || dynamic_loading,
                    )),
            )
            // 第二行：屏幕 + 内存（返工 R6：CPU 卡已删，卡片顺次上移）
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card("屏幕", IconName::Monitor, display_rows, static_loading))
                    .child(card("内存", IconName::MemoryStick, mem_rows, dynamic_loading)),
            )
            // 第三行：存储 + 电池
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card(
                        "存储分区",
                        IconName::HardDrive,
                        storage_rows,
                        dynamic_loading,
                    ))
                    .child(card("电池", IconName::BatteryMedium, battery_rows, dynamic_loading)),
            )
            // 第四行：亮度/音量（通栏；返工 R5 新增的可调卡片，R6 起独占一行）
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(av_card),
            )
            .when(self.serial.is_none(), |this| {
                this.child(
                    Label::new("没有可用的在线设备，请先在设备管理页连接设备。")
                        .text_xs()
                        .text_color(success),
                )
            })
            .into_any_element()
    }

    /// Win11 任务管理器风格监控条（返工 P4）：单行 4 等分横向容器，
    /// 从左到右 CPU / 内存 / 磁盘 / 网络；子栏间仅 1px 竖线分隔（无圆角无间距）。
    /// 浅色模式白底 + #E5E5E5 外框（用户指定），深色模式随主题（夜间柔化一致）。
    fn render_monitor_strip(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let theme_bg = cx.theme().background;
        let fg = cx.theme().foreground;
        let muted_fg = cx.theme().muted_foreground;
        let frame = if cx.theme().mode.is_dark() {
            border
        } else {
            rgb(0xE5E5E5).into()
        };
        let xp = theme::is_xp_active(cx);

        // 内存量程上限：物理总内存
        let mem_total_text = self
            .dynamic
            .as_ref()
            .and_then(|d| d.memory.total_kb)
            .map(|kb| human_size(kb * 1024))
            .unwrap_or_else(|| "—".to_string());

        // 磁盘/网络量程上限：近期峰值动态计算（下限保底防全零扁平）
        let disk_peak = self.disk_hist.iter().fold(1.0f32, |m, v| m.max(*v));
        let net_peak = self.net_hist.iter().fold(10.0f32, |m, v| m.max(*v));

        // CPU 辅助小字：核数 + 最大频率（静态缓存）
        let cpu_sub = {
            let si = self.static_info.as_ref();
            let cores = si.and_then(|s| s.cpu_cores).map(|c| format!("{c} 核"));
            let freq = si
                .and_then(|s| s.cpu_max_freq_khz)
                .map(|f| format!("{:.2} GHz", f as f64 / 1_000_000.0));
            match (cores, freq) {
                (Some(c), Some(f)) => format!("{c} · {f}"),
                (Some(c), None) => c,
                (None, Some(f)) => f,
                (None, None) => "—".to_string(),
            }
        };
        // CPU 第三行小字：ABI（返工 R6 并入——原静态 CPU 卡片已删，
        // 核数/频率在 cpu_sub 已有，ABI 是该卡片唯一不重复的信息）
        let cpu_sub2 = self
            .static_info
            .as_ref()
            .and_then(|s| s.abi.clone())
            .map(|abi| format!("ABI {abi}"));
        // 内存辅助小字：占用百分比
        let mem_sub = self
            .mem_hist
            .front()
            .map(|p| format!("{p:.0}%"))
            .unwrap_or_else(|| "—".to_string());
        // 磁盘辅助小字：读/写分速
        let disk_sub = format!(
            "读 {} · 写 {}",
            format_rate_mbps(self.disk_read_mbps),
            format_rate_mbps(self.disk_write_mbps)
        );
        // 网络辅助小字：活跃网卡 · IP（动态取首个 UP 接口，严禁写死）+ 收/发分速
        let (net_iface_sub, net_rate_sub) = self
            .dynamic
            .as_ref()
            .map(|d| {
                let iface = d
                    .interfaces
                    .iter()
                    .find(|i| i.up)
                    .map(|i| format!("{} · {}", i.name, i.ipv4))
                    .unwrap_or_else(|| "无活跃网卡".to_string());
                (
                    iface,
                    format!(
                        "收 {} · 发 {}",
                        format_rate_kbps(self.net_rx_kbps),
                        format_rate_kbps(self.net_tx_kbps)
                    ),
                )
            })
            .unwrap_or_else(|| ("—".to_string(), "—".to_string()));

        // 主数值（22px 细体）
        let cpu_main = self
            .cpu_hist
            .front()
            .map(|v| format!("{v:.0}%"))
            .unwrap_or_else(|| "—".to_string());
        let mem_main = self
            .dynamic
            .as_ref()
            .and_then(|d| {
                let total = d.memory.total_kb?;
                let avail = d.memory.available_kb?;
                Some(format!(
                    "{:.1} / {:.1} GB",
                    total.saturating_sub(avail) as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ))
            })
            .unwrap_or_else(|| "—".to_string());
        let disk_main = format_rate_mbps(*self.disk_hist.front().unwrap_or(&0.0));
        let net_main = format_rate_kbps(*self.net_hist.front().unwrap_or(&0.0));

        // 图表数据：存储为新在前，rev 成旧→新（画布左旧右新）
        let cpu_hist: Vec<f32> = self.cpu_hist.iter().rev().copied().collect();
        let mem_hist: Vec<f32> = self.mem_hist.iter().rev().copied().collect();
        let disk_hist: Vec<f32> = self.disk_hist.iter().rev().copied().collect();
        let net_hist: Vec<f32> = self.net_hist.iter().rev().copied().collect();

        h_flex()
            .w_full()
            .h(px(130.))
            .flex_none()
            .border_1()
            .when(xp, |this| {
                this.relative()
                    .border_color(rgb(0x919B9C))
                    .rounded(px(4.))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgb(0xFFFFFF), 0.0),
                        linear_color_stop(rgb(0xF1EFE2), 1.0),
                    ))
            })
            .when(!xp, |this| this.border_color(frame).bg(theme_bg))
            .overflow_hidden()
            .when(xp, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(1.))
                        .left_0()
                        .right_0()
                        .h(px(1.))
                        .bg(rgb(0xFFFFFF)),
                )
            })
            .child(monitor_column(
                "CPU",
                rgb(CHART_CPU).into(),
                "100%".to_string(),
                cpu_main,
                cpu_sub,
                cpu_sub2,
                cpu_hist,
                100.0,
                (fg, muted_fg),
            ))
            .child(column_divider(border))
            .child(monitor_column(
                "内存",
                rgb(CHART_MEM).into(),
                mem_total_text,
                mem_main,
                mem_sub,
                None,
                mem_hist,
                100.0,
                (fg, muted_fg),
            ))
            .child(column_divider(border))
            .child(monitor_column(
                "磁盘",
                rgb(CHART_DISK).into(),
                format!("{}/s", format_rate_mbps(disk_peak)),
                disk_main,
                disk_sub,
                None,
                disk_hist,
                disk_peak,
                (fg, muted_fg),
            ))
            .child(column_divider(border))
            .child(monitor_column(
                "网络",
                rgb(CHART_NET).into(),
                format!("{}/s", format_rate_kbps(net_peak)),
                net_main,
                net_iface_sub,
                Some(net_rate_sub),
                net_hist,
                net_peak,
                (fg, muted_fg),
            ))
            .into_any_element()
    }
}

// ---- Win11 风格监控条自由函数（返工 P4） ----

/// 历史入队（新样本在前，有界 HISTORY_LEN 丢最旧）。
fn push_hist(hist: &mut VecDeque<f32>, value: f32) {
    hist.push_front(value);
    while hist.len() > HISTORY_LEN {
        hist.pop_back();
    }
}

/// KB/s 速率友好格式。
fn format_rate_kbps(v: f32) -> String {
    if v < 1024.0 {
        format!("{v:.0} KB/s")
    } else {
        format!("{:.1} MB/s", v / 1024.0)
    }
}

/// MB/s 速率友好格式（小值降级 KB/s 保可读）。
fn format_rate_mbps(v: f32) -> String {
    if v < 0.1 {
        format!("{:.0} KB/s", v * 1024.0)
    } else {
        format!("{v:.1} MB/s")
    }
}

/// 栏间 1px 竖线分隔（无圆角无间距，Win11 任务管理器同款）。
fn column_divider(border: Hsla) -> gpui::AnyElement {
    div()
        .w(px(1.))
        .h_full()
        .bg(border)
        .flex_none()
        .into_any_element()
}

/// 亮度/音量卡片的步进调节行（返工 R5，D-040）：
/// 图标 + 标签 + 当前值 + [−] [+] 按钮。
/// 点击回调由调用方构造（捕获 WeakEntity，事件闭包内 update，KI-011/029）；
/// muted 色由调用方传入（本函数无 theme 上下文）。
fn av_step_row(
    icon: IconName,
    label: &'static str,
    value: String,
    disabled: bool,
    muted_fg: Hsla,
    on_minus: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_plus: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(Icon::new(icon).small().text_color(muted_fg).flex_none())
        .child(
            Label::new(label)
                .text_xs()
                .w(px(72.))
                .flex_none()
                .truncate(),
        )
        .child(
            Label::new(value)
                .text_xs()
                .text_color(muted_fg)
                .w(px(88.))
                .flex_none(),
        )
        .child(div().flex_1())
        .child(
            Button::new(SharedString::from(format!("av-{label}-minus")))
                .ghost()
                .xsmall()
                .icon(IconName::Minus)
                .disabled(disabled)
                .tooltip("减小")
                .on_click(on_minus),
        )
        .child(
            Button::new(SharedString::from(format!("av-{label}-plus")))
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .disabled(disabled)
                .tooltip("增大")
                .on_click(on_plus),
        )
        .into_any_element()
}

/// 单个监控栏：顶部（色点+指标名 | 量程上限）+ 左数据区（固定 115px 防挤压）
/// + 右图表区（flex_1 + h_full，平滑面积折线）。
///
/// scale_max 为纵轴量程（百分比栏固定 100，速率栏为近期峰值动态上限）。
#[allow(clippy::too_many_arguments)]
fn monitor_column(
    name: &'static str,
    color: Hsla,
    scale_text: String,
    main_text: String,
    sub_text: String,
    sub_text2: Option<String>,
    history: Vec<f32>,
    scale_max: f32,
    theme: (Hsla, Hsla),
) -> gpui::AnyElement {
    let (fg, muted_fg) = theme;
    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .px_3()
        .py_2()
        .gap_1()
        // 顶部栏：左 6px 色点+指标名，右 11px 浅灰量程
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1p5()
                .child(div().size(px(6.)).rounded_full().bg(color).flex_none())
                .child(
                    Label::new(name)
                        .text_size(px(11.))
                        .text_color(fg)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    Label::new(scale_text)
                        .text_size(px(11.))
                        .text_color(muted_fg)
                        .flex_none(),
                ),
        )
        // 主体：左数据区（固定宽防挤压）+ 右图表区
        .child(
            h_flex()
                .w_full()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .gap_2()
                .child(
                    v_flex()
                        .w(px(115.))
                        .flex_none()
                        .justify_center()
                        .gap_0p5()
                        .child(
                            Label::new(main_text)
                                .text_size(px(22.))
                                .font_thin()
                                .text_color(fg)
                                .w_full()
                                .truncate(),
                        )
                        .child(
                            Label::new(sub_text)
                                .text_size(px(11.))
                                .text_color(muted_fg)
                                .w_full()
                                .truncate(),
                        )
                        .when_some(sub_text2, |this, t| {
                            this.child(
                                Label::new(t)
                                    .text_size(px(11.))
                                    .text_color(muted_fg)
                                    .w_full()
                                    .truncate(),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        // 保底宽：任何窗口尺寸下图表区不得塌缩为零宽
                        // （M2e 教训：min_w_0 允许压缩到 0，窄窗口下
                        // 图表整体不可见）
                        .min_w(px(40.))
                        .h_full()
                        .overflow_hidden()
                        .child(area_chart(history, color, scale_max)),
                ),
        )
        .into_any_element()
}

/// 平滑连续面积折线图（M2e 恢复第一版视觉：canvas + PathBuilder）。
///
/// 四轮「macOS 不渲染」的真正根因是**布局塌缩**而非渲染管线（KI-025）：
/// 监控条原嵌在左列（被 480px 进程面板 + 220px 侧栏挤压），1280px 默认
/// 窗口（macOS）下每栏图表区宽度为负、被 flex_1+min_w_0 压成零宽——
/// 容器零宽时 path/div/paint_quad 画什么都不可见，而同栏数据文字
/// （固定 115px）与顶部色点正常，造成「图表不渲染」的假象。监控条移到
/// 页面底部通栏后此画法在双平台均正常（Windows 1280px 窗口实测复现
/// 塌缩并验证修复；path 管线在 Windows 一直可靠，macOS Metal 为
/// Zed 官方支持后端）。
///
/// - 数据左旧右新，最近 60 点；
/// - 相邻点二次贝塞尔平滑（控制点取水平中点，曲线连续无折角）；
/// - 1.5px 描边 + 底部线性渐变填充（主题色 35% → 透明，自上而下）；
/// - 无坐标轴无网格线（Win11 任务管理器同款极简风格）。
fn area_chart(history: Vec<f32>, color: Hsla, scale_max: f32) -> gpui::AnyElement {
    use gpui::{
        canvas, linear_color_stop, linear_gradient, point, Bounds, PathBuilder, Pixels,
    };

    canvas(
        move |_bounds, _window, _cx| history,
        move |bounds: Bounds<Pixels>, data: Vec<f32>, window: &mut Window, _cx: &mut App| {
            if data.len() < 2 {
                return;
            }
            let w = bounds.size.width;
            let h = bounds.size.height;
            if w <= px(1.0) || h <= px(1.0) {
                return;
            }
            let max = if scale_max > 0.0 { scale_max } else { 1.0 };
            let n = data.len();
            let step_x = w / (n - 1) as f32;

            // 数据点 → 画布坐标（值钳制 [0, max]；底边为 0 值线）
            let points: Vec<gpui::Point<Pixels>> = data
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = bounds.origin.x + step_x * i as f32;
                    let ratio = (v / max).clamp(0.0, 1.0);
                    let y = bounds.origin.y + h * (1.0 - ratio);
                    point(x, y)
                })
                .collect();

            // 1) 渐变填充：平滑折线 + 底边闭合
            let mut fill_path = PathBuilder::fill();
            fill_path.move_to(points[0]);
            for pair in points.windows(2) {
                let (p0, p1) = (pair[0], pair[1]);
                let ctrl = point((p0.x + p1.x) / 2.0, p0.y);
                fill_path.curve_to(p1, ctrl);
            }
            let last = *points.last().unwrap();
            let bottom_y = bounds.origin.y + h;
            fill_path.line_to(point(last.x, bottom_y));
            fill_path.line_to(point(points[0].x, bottom_y));
            fill_path.close();
            if let Ok(path) = fill_path.build() {
                let mut top = color;
                top.a = 0.35;
                let mut bottom_color = color;
                bottom_color.a = 0.0;
                window.paint_path(
                    path,
                    linear_gradient(
                        180.0,
                        linear_color_stop(top, 0.0),
                        linear_color_stop(bottom_color, 1.0),
                    ),
                );
            }

            // 2) 1.5px 描边（同一条平滑折线，不闭合）
            let mut stroke_path = PathBuilder::stroke(px(1.5));
            stroke_path.move_to(points[0]);
            for pair in points.windows(2) {
                let (p0, p1) = (pair[0], pair[1]);
                let ctrl = point((p0.x + p1.x) / 2.0, p0.y);
                stroke_path.curve_to(p1, ctrl);
            }
            if let Ok(path) = stroke_path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
    .into_any_element()
}
