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
use std::time::Duration;

use gpui::{
    point, size, App, AppContext as _, Bounds, Context, Hsla, InteractiveElement as _, IntoElement,
    ListAlignment, ListState, ParentElement as _, Pixels, Render, SharedString, Styled as _,
    Subscription, WeakEntity, Window, canvas, div, fill, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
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

/// 进程行高（虚拟列表统一行高，与其他页面一致）。
const ROW_HEIGHT: f32 = 28.0;

/// 页面实体：设备信息与监控。
pub struct DeviceInfoView {
    service: DeviceInfoService,
    /// Root 弱引用（自动刷新设置持久化；仅事件回调/异步任务中 update，KI-011）
    root: WeakEntity<Root>,

    /// 目标设备（跟随全局选择，D-015）
    serial: Option<String>,

    /// 静态信息（进页采集一次缓存；切设备重查）
    static_info: Option<DeviceStaticInfo>,
    static_loading: bool,
    /// 动态信息（手动/自动刷新）
    dynamic: Option<DynamicInfo>,
    dynamic_loading: bool,
    /// 采集错误（中文）
    error: Option<SharedString>,
    /// 上次刷新时间（本地时间戳展示）
    last_refresh: Option<String>,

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

    /// CPU 占用率历史（%，返工 G6 监控图表；有界环形，新样本在前）
    cpu_history: VecDeque<f32>,
    /// 内存占用率历史（%）
    mem_history: VecDeque<f32>,
    /// 上一次 CPU jiffies 快照（相邻两次动态采集差分算占用率，零额外命令）
    prev_cpu_ticks: Option<crate::domain::device_info::CpuTicks>,

    _subs: Vec<Subscription>,
}

/// 监控历史样本上限（1 秒间隔 ≈ 2 分钟窗口，有界缓存约束 3.4-7）。
const HISTORY_LEN: usize = 120;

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
            root,
            serial,
            static_info: None,
            static_loading: false,
            dynamic: None,
            dynamic_loading: false,
            error: None,
            last_refresh: None,
            auto_refresh,
            refresh_secs: refresh_secs.max(MIN_AUTO_REFRESH_SECS),
            refresh_generation: 0,
            list_state: ListState::new(0, ListAlignment::Top, px(600.)),
            process_filter: process_filter.clone(),
            process_sort: ProcessSort::default(),
            cpu_history: VecDeque::new(),
            mem_history: VecDeque::new(),
            prev_cpu_ticks: None,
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
            // 监控历史属于旧设备，清空避免图表跨设备混样（返工 G6）
            self.cpu_history.clear();
            self.mem_history.clear();
            self.prev_cpu_ticks = None;
            self.refresh_generation += 1;
            self.reload_all(cx);
        }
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
        self.load_dynamic(cx);
        if self.auto_refresh {
            self.spawn_auto_refresh(cx);
        }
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

    /// 监控采样入历史（返工 G6）：CPU 用相邻两次 /proc/stat 快照差分算占用率
    /// （零额外命令、无延迟——复用自动刷新周期），内存用 (total-available)/total。
    /// 首次采样只有 CPU 快照无差分基线，跳过 CPU 点；历史上限 HISTORY_LEN 丢最旧。
    fn push_monitor_samples(&mut self, info: &DynamicInfo) {
        if let Some(cur) = info.cpu_ticks {
            if let Some(prev) = self.prev_cpu_ticks {
                if let Some(usage) = cpu_usage_percent(prev, cur) {
                    self.cpu_history.push_front(usage);
                    while self.cpu_history.len() > HISTORY_LEN {
                        self.cpu_history.pop_back();
                    }
                }
            }
            self.prev_cpu_ticks = Some(cur);
        }
        if let Some(pct) = memory_used_percent(&info.memory) {
            self.mem_history.push_front(pct);
            while self.mem_history.len() > HISTORY_LEN {
                self.mem_history.pop_back();
            }
        }
    }

    /// 采集动态信息（手动刷新/自动刷新）。
    fn load_dynamic(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let service = self.service.clone();
        self.dynamic_loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.collect_dynamic(&serial).await;
            let _ = this.update(cx, |view, cx| {
                view.dynamic_loading = false;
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
                        // 上一轮采集未完成时跳过本轮（防命令堆积）
                        if !view.dynamic_loading {
                            view.load_dynamic(cx);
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
                        view.load_dynamic(cx);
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

        let toolbar = h_flex()
            .w_full()
            .h(px(34.))
            .px_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("devinfo-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label("刷新")
                    .tooltip("重新采集动态信息（内存/存储/电池/网络/进程）")
                    .disabled(dynamic_loading || no_device)
                    .on_click(move |_, _, cx| {
                        let _ = weak_refresh.update(cx, |view, cx| view.load_dynamic(cx));
                    }),
            )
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
            .child(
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
                    }),
            );

        // ---------- 信息卡片区 ----------
        let cards = self.render_cards(cx);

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
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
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
                            .child(Input::new(&self.process_filter).small().cleanable(true)),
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

        // ---------- 网络区 ----------
        let net_pane = self.render_network(cx);
        let monitor_pane = self.render_monitor(cx);

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(toolbar)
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
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    // 左列：信息卡片（滚动）+ CPU/内存监控 + 网络区
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scrollbar()
                                    .child(cards),
                            )
                            .child(monitor_pane)
                            .child(net_pane),
                    )
                    .child(process_pane),
            )
    }
}

impl DeviceInfoView {
    /// 信息卡片区：设备/系统/CPU/屏幕/内存/存储/电池。
    fn render_cards(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let warning = cx.theme().warning;
        let theme_bg = cx.theme().background;
        let success = cx.theme().success;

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

        // ---- CPU 卡片 ----
        let cpu_rows: Vec<(&str, String)> = vec![
            (
                "核心数",
                static_info
                    .cpu_cores
                    .map(|c| format!("{c} 核"))
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "最大频率",
                static_info
                    .cpu_max_freq_khz
                    .map(|f| format!("{:.2} GHz", f as f64 / 1_000_000.0))
                    .unwrap_or_else(|| "—（无权限读取）".into()),
            ),
            ("ABI", static_info.abi.clone().unwrap_or_else(|| "—".into())),
        ];

        // ---- 屏幕卡片 ----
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
                .border_color(border)
                .rounded_lg()
                .bg(theme_bg)
                .overflow_hidden()
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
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
            // 第二行：CPU + 屏幕
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card("CPU", IconName::Cpu, cpu_rows, static_loading))
                    .child(card("屏幕", IconName::Monitor, display_rows, static_loading)),
            )
            // 第三行：内存 + 存储
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card("内存", IconName::MemoryStick, mem_rows, dynamic_loading))
                    .child(card(
                        "存储分区",
                        IconName::HardDrive,
                        storage_rows,
                        dynamic_loading,
                    )),
            )
            // 第四行：电池
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_stretch()
                    .child(card("电池", IconName::BatteryMedium, battery_rows, dynamic_loading))
                    .child(div().flex_1().min_w(px(300.))),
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

    /// CPU/内存监控（返工 G6）：当前占用 + 历史柱状图。
    /// 图表用 gpui 原生 canvas 自绘（fill 矩形逐柱），**不引入任何第三方
    /// 图表库**（依赖纪律：用户明确要求不得私自引入）；形态参考 Android
    /// Studio Profiler 的滚动时序图——新样本从右侧进入，最多 120 点。
    fn render_monitor(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let cpu_color = cx.theme().info;
        let mem_color = cx.theme().warning;
        let grid_color = cx.theme().border;

        let cpu_now = self.cpu_history.front().copied();
        let mem_now = self.mem_history.front().copied();
        // 历史（新→旧）；图表从右向左绘制，右侧为最新样本
        let cpu_data: Vec<f32> = self.cpu_history.iter().copied().collect();
        let mem_data: Vec<f32> = self.mem_history.iter().copied().collect();
        let enough = !cpu_data.is_empty();

        /// 自绘柱状时序图（数据 0~100，右端最新）。
        fn sparkline(data: Vec<f32>, color: Hsla, grid: Hsla) -> gpui::AnyElement {
            canvas(
                move |_bounds, _window, _cx| data,
                move |bounds: Bounds<Pixels>, data: Vec<f32>, window: &mut Window, _cx: &mut App| {
                    let w = bounds.size.width;
                    let h = bounds.size.height;
                    // 背景参考线：50% / 100%（0% 即底边）
                    for frac in [0.0f32, 0.5] {
                        let y = bounds.origin.y + h * frac;
                        window.paint_quad(fill(
                            Bounds::new(point(bounds.origin.x, y), size(w, px(1.0))),
                            grid,
                        ));
                    }
                    if data.is_empty() {
                        return;
                    }
                    let n = data.len() as f32;
                    let bar_w = (w / n).max(px(1.0));
                    for (i, v) in data.iter().enumerate() {
                        let bh = h * (v.clamp(0.0, 100.0) / 100.0);
                        if bh <= px(0.5) {
                            continue; // 近零样本不画（避免底边噪点）
                        }
                        // data[0] 最新 → 贴右缘；越旧越靠左
                        let x = bounds.origin.x + w - bar_w * (i as f32 + 1.0);
                        if x < bounds.origin.x {
                            break;
                        }
                        let y = bounds.origin.y + h - bh;
                        window.paint_quad(fill(
                            Bounds::new(point(x, y), size(bar_w - px(0.5), bh)),
                            color,
                        ));
                    }
                },
            )
            .w_full()
            .h(px(56.))
            .into_any_element()
        }

        let cpu_text = cpu_now
            .map(|v| format!("{v:.0}%"))
            .unwrap_or_else(|| "—".to_string());
        let mem_text = mem_now
            .map(|v| format!("{v:.0}%"))
            .unwrap_or_else(|| "—".to_string());

        v_flex()
            .w_full()
            .flex_none()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .bg(theme_bg)
            .overflow_hidden()
            // 标题行：两列当前值
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Gauge).small().text_color(muted_fg))
                    .child(
                        Label::new("CPU / 内存监控")
                            .text_xs()
                            .font_semibold(),
                    )
                    .child(div().flex_1())
                    .child(
                        Label::new(format!("CPU {cpu_text}"))
                            .text_xs()
                            .text_color(cpu_color),
                    )
                    .child(
                        Label::new(format!("内存 {mem_text}"))
                            .text_xs()
                            .text_color(mem_color),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .p_2()
                    .gap_1()
                    .when(!enough, |this| {
                        this.child(
                            Label::new(
                                "开启自动刷新（建议 1 秒）后积累 CPU/内存监控曲线；CPU 需两次采样差分，首个刷新周期后开始出图",
                            )
                            .text_xs()
                            .text_color(muted_fg),
                        )
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(Label::new("CPU").text_xs().text_color(muted_fg).w(px(34.)).flex_none())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(56.))
                                    .child(sparkline(cpu_data, cpu_color, grid_color)),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(Label::new("内存").text_xs().text_color(muted_fg).w(px(34.)).flex_none())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(56.))
                                    .child(sparkline(mem_data, mem_color, grid_color)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// 网络区：接口 IP 表 + 累计流量表（左右两块，固定高度）。
    fn render_network(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let success = cx.theme().success;

        let Some(dynamic) = &self.dynamic else {
            return v_flex()
                .w_full()
                .h(px(130.))
                .flex_none()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .bg(theme_bg)
                .items_center()
                .justify_center()
                .child(Label::new("网络信息：点击刷新采集").text_xs().text_color(muted_fg))
                .into_any_element();
        };

        let iface_rows: Vec<gpui::AnyElement> = dynamic
            .interfaces
            .iter()
            .map(|i| {
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(IconName::Network)
                            .small()
                            .text_color(if i.up { success } else { muted_fg }),
                    )
                    .child(
                        Label::new(i.name.clone())
                            .text_xs()
                            .w(px(80.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(
                        Label::new(i.ipv4.clone())
                            .text_xs()
                            .text_color(if i.up { success } else { muted_fg })
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Label::new(if i.up { "UP" } else { "DOWN" })
                            .text_xs()
                            .text_color(if i.up { success } else { muted_fg })
                            .flex_none(),
                    )
                    .into_any_element()
            })
            .collect();

        let net_rows: Vec<gpui::AnyElement> = dynamic
            .net_stats
            .iter()
            .map(|s| {
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new(s.name.clone())
                            .text_xs()
                            .w(px(70.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(Icon::new(IconName::ArrowDownToLine).small().text_color(success))
                    .child(
                        Label::new(human_size(s.rx_bytes))
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(Icon::new(IconName::ArrowUpFromLine).small().text_color(muted_fg))
                    .child(
                        Label::new(human_size(s.tx_bytes))
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .into_any_element()
            })
            .collect();

        h_flex()
            .w_full()
            .h(px(130.))
            .flex_none()
            .gap_2()
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .border_1()
                    .border_color(border)
                    .rounded_lg()
                    .bg(theme_bg)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_center()
                            .border_b_1()
                            .border_color(border)
                            .child(Icon::new(IconName::Wifi).small().text_color(muted_fg))
                            .child(Label::new("网络接口 / IP").text_xs().font_semibold()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .p_2()
                                    .gap_0p5()
                                    .when(iface_rows.is_empty(), |this| {
                                        this.child(
                                            Label::new("无 IPv4 接口")
                                                .text_xs()
                                                .text_color(muted_fg),
                                        )
                                    })
                                    .children(iface_rows),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .border_1()
                    .border_color(border)
                    .rounded_lg()
                    .bg(theme_bg)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_center()
                            .border_b_1()
                            .border_color(border)
                            .child(Icon::new(IconName::Gauge).small().text_color(muted_fg))
                            .child(Label::new("流量（开机以来累计）").text_xs().font_semibold()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .p_2()
                                    .gap_0p5()
                                    .when(net_rows.is_empty(), |this| {
                                        this.child(
                                            Label::new("无流量数据")
                                                .text_xs()
                                                .text_color(muted_fg),
                                        )
                                    })
                                    .children(net_rows),
                            ),
                    ),
            )
            .into_any_element()
    }
}
