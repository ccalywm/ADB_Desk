// 模块 C：Logcat 日志查看器（第四阶段）。
//
// 形态与文件管理器一致（D-014）：实体页面 + ListState 虚拟列表，
// Root 在 set_module 事件上下文懒创建（KI-012：禁止渲染期创建实体）。
//
// 渲染纪律：
// - 日志行数据来自 render 时克隆的 Arc 快照（行闭包在 paint 阶段回调，
//   禁止反向读实体，KI-011）；
// - 服务事件（Appended/Rebuilt/StatusChanged）在订阅回调中更新列表状态：
//   Appended 用 splice 增量更新（保留滚动位置），Rebuilt 全量 reset；
// - 自动滚动用 ListState 原生 FollowMode::Tail：跟随尾部，用户上滚自动
//   暂停跟随，滚回底部自动恢复（gpui-pre 0.3.16 内建行为）；
// - 布局只用 v_flex/h_flex（KI-005）；工具栏/状态栏为固定高度行，
//   列表区 flex_1 + min_h_0（KI-013/KI-014 同源教训）。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, ClipboardItem, Context, Entity, FollowMode, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Subscription, Styled as _, Task, WeakEntity, Window, div,
    list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::list::{
    ListDelegate, ListItem, ListState as PopupListState,
};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, StyledExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::LogcatViewConfig;
use crate::domain::file::format_unix_time;
use crate::domain::log::{format_log_timestamp, stack_block_range, LogEntry, LogLevel, LogcatTimeFormat};
use crate::domain::log_filter::{LogFilter, MinLevel};
use crate::services::logcat_service::{LogcatEvent, LogcatService};
use crate::ui::root::Root;

/// 行高（虚拟列表统一行高；等宽字体 12px 单行）。
const ROW_HEIGHT: f32 = 22.0;

/// 可切换显示的日志列（时间列始终显示，格式可调）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnToggle {
    Pid,
    Tid,
    Level,
    Tag,
}

/// 进程名补全 delegate：数据源为设备包名列表（LogcatService::load_packages），
/// 挂在进程名输入框的 list 弹窗上（Input::list，HTML `<input list>` 等价物）。
/// 参照 gpui-component 官方 list_popup 测试示例实现。
/// 返工 R5：空查询默认只列**第三方**包（日常过滤目标），输入子串时从
/// 全量包名过滤（系统应用仍可搜到）。
struct PackageDelegate {
    /// 补全目标输入框（confirm 时写入选中包名）
    input: Entity<InputState>,
    /// 全量包名（PackagesUpdated 时整体替换）
    all: Vec<String>,
    /// 第三方包名子集（空查询的默认候选）
    third_party: Vec<String>,
    /// 当前查询命中的包名
    items: Vec<String>,
    /// 弹窗中高亮的行
    selected: Option<IndexPath>,
}

impl PackageDelegate {
    fn new(input: Entity<InputState>) -> Self {
        Self {
            input,
            all: Vec::new(),
            third_party: Vec::new(),
            items: Vec::new(),
            selected: None,
        }
    }
}

impl ListDelegate for PackageDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _window: &mut Window,
        _cx: &mut Context<PopupListState<Self>>,
    ) -> Task<()> {
        self.items = filter_package_candidates(&self.all, &self.third_party, query);
        Task::ready(())
    }

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.items.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<PopupListState<Self>>,
    ) -> Option<ListItem> {
        let item = self.items.get(ix.row)?;
        let selected = self.selected == Some(ix);
        // 候选行必须单行：ListItem 默认 text_base 大字 + 允许换行，长包名在窄
        // 弹窗内折行后被行高裁剪（KI-017 同源问题）。text_xs + truncate 保证
        // 一行省略号收尾。
        // 选中态：ListItem 的背景由主题在 refine_style 之后覆盖（浅色主题下
        // list_active 与背景几乎同色，肉眼难辨），故另用主色 + 加粗标识当前
        // 高亮行，保证键盘上下移动时选中项明确可见。
        let primary = cx.theme().primary;
        let muted = cx.theme().muted_foreground;
        Some(
            ListItem::new(ix.row)
                .selected(selected)
                .child(
                    Label::new(item.clone())
                        .text_xs()
                        .truncate()
                        .text_color(if selected { primary } else { muted })
                        .when(selected, |l| l.font_semibold()),
                ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<PopupListState<Self>>,
    ) {
        self.selected = ix;
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        window: &mut Window,
        cx: &mut Context<PopupListState<Self>>,
    ) {
        let Some(item) = self
            .selected
            .and_then(|ix| self.items.get(ix.row))
            .cloned()
        else {
            return;
        };
        // 选中的包名写入进程名输入框（保留 undo 历史，官方示例同款做法）
        self.input
            .update(cx, |input, cx| input.replace_all(item, window, cx));
    }
}

/// 页面实体：Logcat 日志查看器。
pub struct LogcatView {
    /// 日志会话服务（Root 长驻持有，本页面是唯一订阅者）
    service: Entity<LogcatService>,
    /// Root 弱引用（列设置变更时持久化到配置；仅事件回调中 update，KI-011）
    root: WeakEntity<Root>,
    /// 默认导出目录（返工 R5：导出 TXT 已设目录直接落地，未设弹自绘
    /// DirPicker——与其它导出场景统一，不再用系统保存对话框）
    export_dir: Option<String>,
    /// 虚拟列表状态
    list: ListState,
    /// 可见行快照（与 list 状态同步；Arc 共享，克隆成本低）
    rows: VecDeque<Arc<LogEntry>>,
    /// 选中行（复制单条/完整堆栈的锚点）
    selected: Option<usize>,
    /// 是否跟随尾部（ListState FollowMode::Tail）
    follow_tail: bool,
    /// 最低级别过滤（下拉选择，视图状态）
    min_level: MinLevel,
    /// 是否启用正则过滤
    use_regex: bool,
    /// 列显示设置（时间格式/PID/TID/级别/Tag 开关；持久化到配置）
    cols: LogcatViewConfig,
    /// 过滤输入框（PID / 进程名 / Tag / 关键词 / 正则）
    pid_input: Entity<InputState>,
    process_input: Entity<InputState>,
    tag_input: Entity<InputState>,
    keyword_input: Entity<InputState>,
    regex_input: Entity<InputState>,
    /// 进程名输入框的包名补全弹窗
    package_list: Entity<PopupListState<PackageDelegate>>,
    /// 过滤输入错误提示（如 PID 非法、正则无效）
    filter_error: Option<SharedString>,
    /// 过滤防抖代际号（返工 R5：输入即过滤，300ms 无新输入才应用；
    /// 数据驱动重置计时，非定时器轮询）
    filter_debounce_gen: u64,
    /// 可见行最长消息的估算像素宽（返工 R5：非换行模式横向滚动的内容宽
    /// 依据；增量追加 O(1) 更新，全量重建时重扫。等宽 12px ≈ 7.2px/字符）
    max_msg_px: f32,
    /// 导出结果状态（状态栏显示）
    export_status: Option<SharedString>,
    _subs: Vec<Subscription>,
}

impl LogcatView {
    /// 创建页面并立即启动日志会话（Root 在 set_module 事件上下文调用）。
    /// cols 为持久化的列显示设置；root 弱引用仅用于事件回调中写回配置（KI-011）。
    pub fn new(
        service: Entity<LogcatService>,
        root: WeakEntity<Root>,
        serial: Option<String>,
        cols: LogcatViewConfig,
        export_dir: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("Logcat 页面创建：目标设备={serial:?}");
        let pid_input = cx.new(|cx| InputState::new(window, cx).placeholder("PID"));
        let process_input = cx.new(|cx| InputState::new(window, cx).placeholder("包名/进程名"));
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("Tag"));
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder("关键词"));
        let regex_input = cx.new(|cx| InputState::new(window, cx).placeholder("正则表达式"));

        // 进程名输入框的包名补全弹窗（Input::list：输入即过滤，回车/点击选中写回）
        let package_list = {
            let input = process_input.clone();
            cx.new(|cx| PopupListState::new(PackageDelegate::new(input), window, cx))
        };

        let list = ListState::new(0, ListAlignment::Top, px(600.));
        // 默认跟随尾部：新日志到达自动滚到底；用户上滚自动暂停（gpui 内建）
        list.set_follow_mode(FollowMode::Tail);

        let mut view = Self {
            service: service.clone(),
            root,
            export_dir,
            list,
            rows: VecDeque::new(),
            selected: None,
            follow_tail: true,
            min_level: MinLevel::Verbose,
            use_regex: false,
            cols,
            pid_input: pid_input.clone(),
            process_input: process_input.clone(),
            tag_input: tag_input.clone(),
            keyword_input: keyword_input.clone(),
            regex_input: regex_input.clone(),
            package_list,
            filter_error: None,
            filter_debounce_gen: 0,
            max_msg_px: 0.0,
            export_status: None,
            _subs: Vec::new(),
        };

        // 服务事件 → 增量/全量更新虚拟列表（数据到达驱动，约束 3.2-4）
        view._subs.push(cx.subscribe(&service, |view, service, event, cx| {
            view.on_service_event(service, event, cx);
        }));
        // 过滤输入框（返工 R5）：输入即过滤——Change 300ms 防抖自动应用，
        // 回车立即应用（无需再点「应用过滤」按钮，该按钮已移除）
        for input in [&pid_input, &process_input, &tag_input, &keyword_input, &regex_input] {
            view._subs.push(cx.subscribe_in(
                input,
                window,
                |view, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        view.filter_debounce_gen += 1; // 取消飞行中的防抖
                        view.apply_filter(cx);
                    }
                    InputEvent::Change => view.schedule_filter_debounce(cx),
                    _ => {}
                },
            ));
        }

        // 进入页面即启动会话 + 拉取包名补全数据（页面激活才采集，约束 3.4-9）
        view.activate(serial, cx);
        view
    }

    /// 启动/恢复日志会话（进入页面时调用；幂等）。
    /// 同时拉取设备包名列表（进程名补全数据源；服务内按设备缓存）。
    pub fn activate(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        let service = self.service.clone();
        service.update(cx, |svc, cx| {
            svc.start(serial, cx);
            svc.load_packages(cx);
        });
        cx.notify();
    }

    /// 全局设备切换跟随（Root 的 observe/select_device 回调调用，非渲染期）。
    /// 运行中会杀旧进程、清缓存、按新设备重启（会话隔离，约束 3.2-7）；
    /// 包名补全数据源随设备失效重拉。
    pub fn sync_serial(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        let service = self.service.clone();
        service.update(cx, |svc, cx| {
            svc.set_serial(serial, cx);
            if svc.is_running() {
                svc.load_packages(cx);
            }
        });
        self.sync_rows_full(cx);
    }

    // ---- 服务事件处理 ----

    fn on_service_event(
        &mut self,
        service: Entity<LogcatService>,
        event: &LogcatEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            LogcatEvent::Appended {
                trim_front,
                appended,
            } => {
                // 增量更新：先裁剪头部（缓存溢出），再追加尾部；
                // splice 会自动修正滚动锚（用户上滚查看历史时画面不跳动）。
                let visible = service.read(cx).visible();
                if *trim_front > 0 {
                    for _ in 0..*trim_front {
                        self.rows.pop_front();
                    }
                    self.list.splice(0..*trim_front, 0);
                    // 选中行随头部裁剪平移
                    self.selected = self.selected.and_then(|s| {
                        if s < *trim_front {
                            None
                        } else {
                            Some(s - *trim_front)
                        }
                    });
                }
                if *appended > 0 {
                    let start = visible.len().saturating_sub(*appended);
                    let insert_at = self.rows.len();
                    // O(1) 维护最长消息宽度（只增不减；裁剪导致的偏高在
                    // 下次全量重建时重扫——横向滚动内容宽略宽无害）
                    for entry in visible.range(start..) {
                        let w = est_msg_px(&entry.message);
                        if w > self.max_msg_px {
                            self.max_msg_px = w;
                        }
                    }
                    self.rows.extend(visible.range(start..).cloned());
                    self.list.splice(insert_at..insert_at, *appended);
                }
                cx.notify();
            }
            LogcatEvent::Rebuilt => {
                self.sync_rows_full(cx);
            }
            LogcatEvent::StatusChanged => {
                cx.notify();
            }
            LogcatEvent::PackagesUpdated => {
                // 包名补全数据到达：整体替换 delegate 的数据源（全量+第三方）
                let packages: Vec<String> = service.read(cx).packages().to_vec();
                let third_party: Vec<String> =
                    service.read(cx).third_party_packages().to_vec();
                self.package_list.update(cx, |list, cx| {
                    let delegate = list.delegate_mut();
                    delegate.all = packages;
                    delegate.third_party = third_party;
                    cx.notify();
                });
            }
        }
    }

    /// 全量同步行快照并重置虚拟列表（清空/过滤变更/切设备/换行开关切换）。
    fn sync_rows_full(&mut self, cx: &mut Context<Self>) {
        let visible = self.service.read(cx).visible();
        self.rows = visible.iter().cloned().collect();
        self.selected = None;
        // 换行模式（返工 R5）：行高动态——reset 后由 gpui 逐行测量；
        // 非换行模式：统一行高（虚拟列表性能最优路径）
        if self.cols.wrap_message {
            self.list.reset(self.rows.len());
        } else {
            self.list
                .reset_with_uniform_height(self.rows.len(), px(ROW_HEIGHT));
        }
        // 重扫最长消息（横向滚动内容宽依据，非换行模式使用）
        self.max_msg_px = self
            .rows
            .iter()
            .map(|e| est_msg_px(&e.message))
            .fold(0.0f32, f32::max);
        if self.follow_tail {
            // reset 清除了滚动锚，Tail 模式会在下次布局自动吸附到底部
            self.list.set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

    // ---- 过滤 ----

    /// 防抖调度（返工 R5：输入即过滤）。代际号模式：每次输入递增并起一个
    /// 300ms 延时任务，任务醒来时代际号已变（期间又有输入）则静默退出——
    /// 只有最后一次输入后的任务真正应用过滤。数据驱动，无轮询（约束 3.4-3）。
    fn schedule_filter_debounce(&mut self, cx: &mut Context<Self>) {
        self.filter_debounce_gen += 1;
        let gen = self.filter_debounce_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.filter_debounce_gen == gen {
                    view.apply_filter(cx);
                }
            });
        })
        .detach();
    }

    /// 收集输入框 → LogFilter 并应用到服务（对缓存重过滤，约束 3.2-7）。
    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        let mut filter = LogFilter::default();
        filter.min_level = self.min_level;

        let pid_text = self.pid_input.read(cx).value().trim().to_string();
        if pid_text.is_empty() {
            filter.pid = None;
        } else {
            match pid_text.parse::<u32>() {
                Ok(pid) => filter.pid = Some(pid),
                Err(_) => {
                    self.filter_error = Some(format!("PID 无效：{pid_text}（应为数字）").into());
                    cx.notify();
                    return;
                }
            }
        }
        filter.process = self.process_input.read(cx).value().trim().to_string();
        filter.set_tag(&self.tag_input.read(cx).value());
        filter.set_keyword(&self.keyword_input.read(cx).value());
        if self.use_regex {
            filter.set_regex(&self.regex_input.read(cx).value());
            if let Some(err) = &filter.regex_error {
                self.filter_error = Some(err.clone().into());
                cx.notify();
                return;
            }
        }
        self.filter_error = None;

        let service = self.service.clone();
        service.update(cx, |svc, cx| svc.apply_filter(filter, cx));
        cx.notify();
    }

    fn set_min_level(&mut self, level: MinLevel, cx: &mut Context<Self>) {
        self.min_level = level;
        self.apply_filter(cx);
    }

    fn toggle_regex(&mut self, cx: &mut Context<Self>) {
        self.use_regex = !self.use_regex;
        if !self.use_regex {
            self.filter_error = None;
        }
        self.apply_filter(cx);
    }

    // ---- 会话控制按钮 ----

    fn toggle_run(&mut self, cx: &mut Context<Self>) {
        let running = self.service.read(cx).is_running();
        let service = self.service.clone();
        if running {
            service.update(cx, |svc, cx| svc.stop(cx));
        } else {
            let serial = service.read(cx).serial().map(|s| s.to_string());
            service.update(cx, |svc, cx| svc.start(serial, cx));
        }
        cx.notify();
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let paused = self.service.read(cx).is_paused();
        let service = self.service.clone();
        if paused {
            service.update(cx, |svc, cx| svc.resume(cx));
        } else {
            service.update(cx, |svc, cx| svc.pause(cx));
        }
        cx.notify();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let service = self.service.clone();
        service.update(cx, |svc, cx| svc.clear(cx));
        cx.notify();
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        self.follow_tail = !self.follow_tail;
        self.list.set_follow_mode(if self.follow_tail {
            FollowMode::Tail
        } else {
            FollowMode::Normal
        });
        cx.notify();
    }

    // ---- 复制与导出 ----

    /// 复制选中单条日志（threadtime 原格式）。
    fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else {
            crate::services::operation_log::notify_warn(window, cx, "请先点击选中一条日志");
            return;
        };
        let Some(entry) = self.rows.get(ix) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(entry.to_threadtime()));
        crate::services::operation_log::notify_info(window, cx, "已复制该条日志");
    }

    /// 复制选中条目所在的完整堆栈块（FATAL EXCEPTION / Caused by / 连续同
    /// PID+Tag 条目，见 domain::log::stack_block_range）。
    fn copy_stack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else {
            crate::services::operation_log::notify_warn(window, cx, "请先点击选中崩溃或错误日志");
            return;
        };
        let (start, end) = stack_block_range(self.rows.iter().map(|e| e.as_ref()), ix);
        let text = self.rows
            .range(start..end)
            .map(|e| e.to_threadtime())
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        crate::services::operation_log::notify_info(window, cx, format!("已复制完整堆栈（{} 行）", end - start));
    }

    // ---- 列显示设置（第四阶段返工：时间格式自定义 + PID/TID/级别/Tag 列开关） ----

    /// 修改列设置并持久化到配置（事件回调中经 WeakEntity 写回 Root，KI-011）。
    fn save_cols(&self, cx: &mut Context<Self>) {
        let cols = self.cols.clone();
        let root = self.root.clone();
        // WeakEntity::update 只出现在事件回调/异步任务中（AGENTS.md 第 4 节渲染纪律）
        let _ = root.update(cx, |root, cx| {
            root.save_logcat_view_config(cols, cx);
        });
    }

    /// 设置时间显示格式。
    fn set_time_format(&mut self, fmt: LogcatTimeFormat, cx: &mut Context<Self>) {
        self.cols.time_format = fmt;
        self.save_cols(cx);
        cx.notify();
    }

    /// 切换某一列的显示开关。
    fn toggle_column(&mut self, column: ColumnToggle, cx: &mut Context<Self>) {
        match column {
            ColumnToggle::Pid => self.cols.show_pid = !self.cols.show_pid,
            ColumnToggle::Tid => self.cols.show_tid = !self.cols.show_tid,
            ColumnToggle::Level => self.cols.show_level = !self.cols.show_level,
            ColumnToggle::Tag => self.cols.show_tag = !self.cols.show_tag,
        }
        self.save_cols(cx);
        cx.notify();
    }

    /// 切换消息自动换行（返工 R5：开=动态行高换行，关=单行+横向滚动）。
    /// 行高模型切换必须全量重置虚拟列表（uniform height ↔ 动态测量互斥）。
    fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        self.cols.wrap_message = !self.cols.wrap_message;
        self.save_cols(cx);
        self.sync_rows_full(cx);
    }

    /// 导出当前可见日志为 TXT（返工 R5 统一导出模式，与 apps 导出 APK 同款）：
    /// 已设默认导出目录 → 直接落地 `目录/logcat_<stamp>.txt` + 通知；
    /// 未设 → 弹自绘 DirPickerView（可勾选记住为默认），不再用系统对话框。
    /// 内容与显示一致——同为过滤后的 visible 列表、threadtime 原格式重建。
    /// 大字符串拼接与写盘都在后台执行器（约束 3.4-1：UI 线程不做耗时操作）。
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 只在块作用域内借用服务，取出需要克隆的 Arc 列表后即释放借用
        let (count, entries) = {
            let service = self.service.read(cx);
            let count = service.visible_len();
            // 只克隆 Arc 列表（O(n) 指针拷贝），字符串拼接放后台
            let entries: Vec<Arc<LogEntry>> = service.visible().iter().cloned().collect();
            (count, entries)
        };
        if count == 0 {
            crate::services::operation_log::notify_warn(window, cx, "当前没有可导出的日志");
            return;
        }

        // 建议文件名：logcat_<时间戳>.txt（复用 civil 算法格式化，去掉非法字符）
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let stamp = format_unix_time(now_secs)
            .replace('-', "")
            .replace(' ', "_")
            .replace(':', "");
        let suggested = format!("logcat_{stamp}.txt");

        match self.export_dir.clone() {
            // 已配置默认导出目录：直接落地
            Some(dir) => {
                self.do_export_text(entries, count, PathBuf::from(dir), suggested, cx)
            }
            // 未配置：经 Root 打开自绘目录选择器（取消零副作用）
            None => self.open_export_dir_picker(entries, count, suggested, cx),
        }
    }

    /// 经 Root 打开自绘目录选择器（apps.rs 同款模式；回调纪律 KI-029：
    /// 用 weak.update 不用 update_in——本页实体非窗口根）。
    fn open_export_dir_picker(
        &mut self,
        entries: Vec<Arc<LogEntry>>,
        count: usize,
        suggested: String,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        let this = cx.weak_entity();
        let root_for_cb = self.root.clone();
        let _ = root.update(cx, |root, cx| {
            root.open_dir_picker(
                "选择日志导出目录".into(),
                Box::new(move |result, _window, cx| {
                    let Some((dir, remember)) = result else {
                        return; // 取消：零副作用
                    };
                    if remember {
                        let dir_text = dir.to_string_lossy().to_string();
                        let _ = root_for_cb.update(cx, |root, cx| {
                            root.set_export_dir(Some(dir_text), cx);
                        });
                    }
                    let _ = this.update(cx, |view, cx| {
                        view.do_export_text(entries, count, dir, suggested, cx);
                    });
                }),
                cx,
            );
        });
        cx.notify();
    }

    /// 执行导出写盘（后台拼接 threadtime 文本；成功/失败弹通知+状态栏）。
    fn do_export_text(
        &mut self,
        entries: Vec<Arc<LogEntry>>,
        count: usize,
        dir: PathBuf,
        suggested: String,
        cx: &mut Context<Self>,
    ) {
        let path = dir.join(suggested);
        let write_path = path.clone();
        self.export_status = Some("导出中…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut text = String::with_capacity(entries.len() * 128);
                    for (ix, entry) in entries.iter().enumerate() {
                        if ix > 0 {
                            text.push('\n');
                        }
                        text.push_str(&entry.to_threadtime());
                    }
                    if let Some(parent) = write_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&write_path, &text)
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                match &result {
                    Ok(()) => {
                        tracing::info!("日志已导出：{}（{count} 行）", path.display());
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("日志已导出 {count} 行：{}", path.display()),
                        );
                    }
                    Err(err) => {
                        tracing::error!("导出日志失败：{err}");
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("导出日志失败：{err}"),
                        );
                    }
                }
                view.export_status = Some(match &result {
                    Ok(()) => format!("已导出 {count} 行：{}", path.display()).into(),
                    Err(err) => format!("导出失败：{err}").into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// 默认导出目录同步（Root::set_export_dir 联动，返工 R5）。
    pub fn sync_export_dir(&mut self, dir: Option<String>) {
        self.export_dir = dir;
    }

    // ---- 行选中 ----

    fn row_click(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = Some(ix);
        cx.notify();
    }
}

/// 级别着色（深浅主题下均可读，取主题语义色 + 固定色相）。
fn level_color(level: LogLevel, cx: &gpui::App) -> gpui::Hsla {
    let theme = cx.theme();
    match level {
        LogLevel::Verbose => theme.muted_foreground,
        LogLevel::Debug => gpui::hsla(0.58, 0.65, 0.62, 1.0),
        LogLevel::Info => theme.success,
        LogLevel::Warn => theme.warning,
        LogLevel::Error => theme.danger,
        LogLevel::Fatal => theme.danger,
        LogLevel::Unknown(_) => theme.foreground,
    }
}

/// 估算一条消息在等宽 12px 下的像素宽度（返工 R5：非换行模式横向滚动的
/// 内容宽依据）。ASCII ≈ 7.2px/字符，宽字符（CJK 等）≈ 12px/字符。
/// 只求单调够用的近似（滚动范围略宽无害），不做精确文本测量。
fn est_msg_px(message: &str) -> f32 {
    let mut px = 0.0f32;
    for ch in message.chars() {
        px += if ch.is_ascii() { 7.2 } else { 12.0 };
    }
    px
}

/// 包名补全候选过滤（返工 R5 B1）：空查询只列**第三方**包（日常过滤目标），
/// 输入子串时从**全量**包名过滤（大小写不敏感）——系统应用仍可搜到。
/// 抽为纯函数以便单测锁定行为（下拉弹窗本身需真实焦点，自动化环境不易模拟）。
fn filter_package_candidates(all: &[String], third_party: &[String], query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        third_party.to_vec()
    } else {
        all.iter()
            .filter(|p| p.to_lowercase().contains(&q))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::filter_package_candidates;

    #[test]
    fn 包名下拉_空查询只列第三方() {
        let all = vec![
            "com.android.settings".to_string(),
            "com.itc.medicalcare".to_string(),
            "li.songe.gkd".to_string(),
        ];
        let third_party = vec!["com.itc.medicalcare".to_string(), "li.songe.gkd".to_string()];
        // 空查询 → 第三方子集（系统应用 com.android.settings 不出现）
        let got = filter_package_candidates(&all, &third_party, "");
        assert_eq!(got, third_party);
        // 纯空白同样视为空查询
        assert_eq!(filter_package_candidates(&all, &third_party, "   "), third_party);
    }

    #[test]
    fn 包名下拉_输入子串搜全量含系统应用() {
        let all = vec![
            "com.android.settings".to_string(),
            "com.itc.medicalcare".to_string(),
            "li.songe.gkd".to_string(),
        ];
        let third_party = vec!["com.itc.medicalcare".to_string()];
        // 输入 "android" → 命中系统应用（不在第三方子集里也搜得到）
        assert_eq!(
            filter_package_candidates(&all, &third_party, "android"),
            vec!["com.android.settings".to_string()]
        );
        // 大小写不敏感
        assert_eq!(
            filter_package_candidates(&all, &third_party, "ITC"),
            vec!["com.itc.medicalcare".to_string()]
        );
        // 无命中 → 空
        assert!(filter_package_candidates(&all, &third_party, "zzz").is_empty());
    }
}

/// 关键词高亮分段：返回 (文本, 是否命中) 序列。keyword 为空或未命中时整段返回。
/// 大小写不敏感。实现说明：在原文上按字节窗口做 lowercase 比较——关键词统一
/// 小写（apply_filter/渲染快照保证），ASCII 关键词用 eq_ignore_ascii_case，
/// 非 ASCII 关键词退化为 to_lowercase 后比较（日志热路径避免整行分配）。
fn split_highlight(text: &str, keyword_lowercase: &str) -> Vec<(String, bool)> {
    if keyword_lowercase.is_empty() {
        return vec![(text.to_string(), false)];
    }
    let needle_bytes = keyword_lowercase.as_bytes();
    let nlen = needle_bytes.len();
    let hay = text.as_bytes();
    if hay.len() < nlen {
        return vec![(text.to_string(), false)];
    }

    // 找出全部命中区间（不重叠；从上一次命中结束处继续）
    let mut hits: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i + nlen <= hay.len() {
        let window = &hay[i..i + nlen];
        let matched = if keyword_lowercase.is_ascii() {
            window.eq_ignore_ascii_case(needle_bytes)
        } else {
            // 非 ASCII：只对窗口做 lowercase 比较，且需 char 边界对齐
            text.is_char_boundary(i)
                && text.is_char_boundary(i + nlen)
                && text[i..i + nlen].to_lowercase() == keyword_lowercase
        };
        if matched {
            // 命中起点必须在 char 边界（防止切碎多字节字符）
            if text.is_char_boundary(i) && text.is_char_boundary(i + nlen) {
                hits.push((i, i + nlen));
                i += nlen;
                continue;
            }
        }
        i += 1;
    }
    if hits.is_empty() {
        return vec![(text.to_string(), false)];
    }

    let mut segments = Vec::with_capacity(hits.len() * 2 + 1);
    let mut cursor = 0usize;
    for (start, end) in hits {
        if start > cursor {
            segments.push((text[cursor..start].to_string(), false));
        }
        segments.push((text[start..end].to_string(), true));
        cursor = end;
    }
    if cursor < text.len() {
        segments.push((text[cursor..].to_string(), false));
    }
    segments
}

impl Render for LogcatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let accent_fg = cx.theme().accent_foreground;
        let success = cx.theme().success;
        let warning = cx.theme().warning;
        let danger = cx.theme().danger;
        let foreground = cx.theme().foreground;
        let mono_font = cx.theme().mono_font_family.clone();
        let fatal_bg = gpui::hsla(0.0, 0.75, 0.5, 0.16);
        let highlight_bg = gpui::hsla(0.14, 0.9, 0.55, 0.35);
        let tag_color = gpui::hsla(0.55, 0.55, 0.62, 1.0);

        // 防御性同步：正常由事件驱动 splice/reset，此处兜底数量漂移
        if self.list.item_count() != self.rows.len() {
            if self.cols.wrap_message {
                self.list.reset(self.rows.len());
            } else {
                self.list
                    .reset_with_uniform_height(self.rows.len(), px(ROW_HEIGHT));
            }
        }

        // 服务状态快照（渲染期只读其他实体是安全的：service 不在当前渲染实体链上；
        // 禁止的是 read_with 正在渲染的实体自身/上游，KI-011）
        let (
            running,
            paused,
            received,
            dropped_count,
            visible_len,
            capacity,
            serial_text,
            status_message,
        ) = {
            let service = self.service.read(cx);
            (
                service.is_running(),
                service.is_paused(),
                service.received(),
                service.dropped(),
                service.visible_len(),
                service.capacity(),
                service.serial().unwrap_or("无设备").to_string(),
                service.status_message().cloned(),
            )
        };

        // 高亮关键词（与过滤关键词一致；渲染快照）
        let highlight_keyword = self
            .keyword_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();

        let rows = self.rows.clone();
        let selected = self.selected;
        let weak = cx.weak_entity();
        // 列显示设置快照（行闭包在 paint 阶段回调，不得读实体，KI-011）
        let cols = self.cols.clone();
        let time_width = cols.time_format.column_width();
        // 换行模式（返工 R5）：行高动态测量；非换行模式统一行高 + 横向滚动
        let wrap = cols.wrap_message;
        // 非换行模式的横向滚动内容宽 = 前缀列总宽 + 最长消息估算宽 + 边距
        // （估算：等宽 12px ASCII≈7.2px/字符，CJK≈12px；钳制上限防极端行拖爆）
        let prefix_w = time_width
            + if cols.show_pid { 52.0 } else { 0.0 }
            + if cols.show_tid { 52.0 } else { 0.0 }
            + if cols.show_level { 18.0 } else { 0.0 }
            + if cols.show_tag { 154.0 } else { 0.0 };
        let content_w = (prefix_w + self.max_msg_px + 24.0).clamp(0.0, 20000.0);

        // ---------- 日志行虚拟列表 ----------
        let weak_rows = weak.clone();
        let row_list = list(self.list.clone(), move |ix, _window, cx| {
            let Some(entry) = rows.get(ix) else {
                return div().into_any_element();
            };
            let is_selected = selected == Some(ix);
            let color = level_color(entry.level, cx);
            // XP 主题选中行为经典蓝底白字；默认主题 accent_foreground 与 accent 对比色一致
            let row_color = if is_selected { accent_fg } else { color };
            let row_muted = if is_selected { accent_fg } else { muted_fg };
            let row_tag = if is_selected { accent_fg } else { tag_color };
            let click_weak = weak_rows.clone();

            let base = h_flex()
                .id(SharedString::from(format!("log-row-{ix}")))
                // 换行模式：min_h 保底 + 高度随内容测量；非换行：固定行高
                .when(wrap, |this| this.min_h(px(ROW_HEIGHT)).items_start())
                .when(!wrap, |this| {
                    this.h(px(ROW_HEIGHT)).items_center().min_w(px(content_w))
                })
                .w_full()
                .px_1()
                .gap_1()
                .cursor_pointer()
                .font_family(mono_font.clone())
                .overflow_hidden()
                .when(is_selected, |this| this.bg(accent))
                .when(entry.is_fatal_exception, |this| this.bg(fatal_bg))
                .on_click(move |_, _, cx| {
                    let _ = click_weak.update(cx, |view, cx| view.row_click(ix, cx));
                });

            // 各列宽度（续行缩进 = 已显示列宽度之和 + 列间 gap_1(4px)，
            // 使续行消息与表头行消息列左缘对齐；spacer 与消息间还有一个 gap 两侧抵消）
            let mut indent = time_width;
            if cols.show_pid {
                indent += 4.0 + 48.0;
            }
            if cols.show_tid {
                indent += 4.0 + 48.0;
            }
            if cols.show_level {
                indent += 4.0 + 14.0;
            }
            if cols.show_tag {
                indent += 4.0 + 150.0;
            }

            if entry.is_continuation {
                // 续行（多行消息/堆栈）：左侧留白对齐消息列；Caused by 用危险色。
                // 高亮分段在续行上意义不大（堆栈行），直接整行着色。
                let cont_color = if is_selected {
                    accent_fg
                } else if entry.is_caused_by {
                    danger
                } else {
                    color
                };
                base.child(div().w(px(indent)).flex_none())
                    .child(
                        Label::new(entry.message.clone())
                            .text_xs()
                            .text_color(cont_color)
                            .when(entry.is_caused_by, |l| l.font_semibold())
                            // 换行模式：不截断，随内容换行（行高动态测量）
                            .when(!wrap, |l| l.truncate())
                            .flex_1()
                            .min_w_0(),
                    )
                    .into_any_element()
            } else {
                // 消息区：非换行 = 关键词高亮分段多 Label（单行截断）；
                // 换行模式 = 单 Label 自然换行 + Label 内建子串高亮
                // （多分段 Label 在 h_flex 里不会跨段换行，只能单元素承载）
                let message_el: gpui::AnyElement = if wrap {
                    let mut label =
                        Label::new(entry.message.clone()).text_xs().text_color(row_color);
                    if !highlight_keyword.is_empty() {
                        label = label.highlights(highlight_keyword.clone());
                    }
                    label.flex_1().min_w_0().into_any_element()
                } else {
                    let message_children: Vec<gpui::AnyElement> =
                        split_highlight(&entry.message, &highlight_keyword)
                            .into_iter()
                            .map(|(seg, hit)| {
                                let mut label = Label::new(seg).text_xs().text_color(row_color);
                                if hit {
                                    label = label.bg(highlight_bg);
                                }
                                label.into_any_element()
                            })
                            .collect();
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0()
                        .overflow_hidden()
                        .children(message_children)
                        .into_any_element()
                };

                // 时间列：宽度随所选格式自适应（返工：原 116px 装不下 18 字符
                // 完整时间戳导致换行重叠）；truncate 兜底防溢出；格式只影响
                // 显示截取，不修改原始数据（约束 3.3-4）
                let time_text = format_log_timestamp(&entry.timestamp, cols.time_format).to_string();
                base.child(
                    Label::new(time_text)
                        .text_xs()
                        .text_color(row_muted)
                        .w(px(time_width))
                        .flex_none()
                        .truncate(),
                )
                .when(cols.show_pid, |this| {
                    this.child(
                        Label::new(entry.pid.to_string())
                            .text_xs()
                            .text_color(row_muted)
                            .w(px(48.))
                            .flex_none()
                            .truncate(),
                    )
                })
                .when(cols.show_tid, |this| {
                    this.child(
                        Label::new(entry.tid.to_string())
                            .text_xs()
                            .text_color(row_muted)
                            .w(px(48.))
                            .flex_none()
                            .truncate(),
                    )
                })
                .when(cols.show_level, |this| {
                    this.child(
                        Label::new(entry.level.to_char().to_string())
                            .text_xs()
                            .text_color(row_color)
                            .w(px(14.))
                            .flex_none()
                            .when(matches!(entry.level, LogLevel::Fatal), |l| {
                                l.font_semibold()
                            }),
                    )
                })
                .when(cols.show_tag, |this| {
                    this.child(
                        Label::new(entry.tag.clone())
                            .text_xs()
                            .text_color(row_tag)
                            .w(px(150.))
                            .flex_none()
                            .truncate(),
                    )
                })
                .child(message_el)
                .into_any_element()
            }
        });

        // ---------- 工具栏 ----------
        let weak_run = weak.clone();
        let weak_pause = weak.clone();
        let weak_clear = weak.clone();
        let weak_follow = weak.clone();
        let weak_wrap = weak.clone();
        let weak_export = weak.clone();
        let weak_copy = weak.clone();
        let weak_stack = weak.clone();
        let weak_level = weak.clone();
        let weak_regex = weak.clone();

        let run_button = Button::new("logcat-run")
            .ghost()
            .small()
            .icon(if running {
                IconName::Square
            } else {
                IconName::Play
            })
            .label(if running { "停止" } else { "启动" })
            .tooltip(if running {
                "停止日志进程（数据保留可导出）"
            } else {
                "启动 adb logcat 实时流"
            })
            .on_click(move |_, _, cx| {
                let _ = weak_run.update(cx, |view, cx| view.toggle_run(cx));
            });

        let pause_button = Button::new("logcat-pause")
            .ghost()
            .small()
            .icon(if paused { IconName::Play } else { IconName::Pause })
            .label(if paused { "继续" } else { "暂停" })
            .disabled(!running)
            .tooltip("暂停/继续显示（后台仍接收，缓存有界不涨内存）")
            .on_click(move |_, _, cx| {
                let _ = weak_pause.update(cx, |view, cx| view.toggle_pause(cx));
            });

        let clear_button = Button::new("logcat-clear")
            .ghost()
            .small()
            .icon(IconName::Eraser)
            .tooltip("清空缓存与列表（进程不停止）")
            .on_click(move |_, _, cx| {
                let _ = weak_clear.update(cx, |view, cx| view.clear(cx));
            });

        let follow_button = Button::new("logcat-follow")
            .ghost()
            .small()
            .icon(IconName::ArrowDownToLine)
            .label("跟随尾部")
            .when(self.follow_tail, |b| b.primary())
            .tooltip("自动滚动到最新日志；上滚查看历史时自动暂停跟随")
            .on_click(move |_, _, cx| {
                let _ = weak_follow.update(cx, |view, cx| view.toggle_follow(cx));
            });

        // 消息换行开关（返工 R5）：开=长消息自动换行（行高动态）；
        // 关=单行截断 + 列表可横向滚动看全长
        let wrap_button = Button::new("logcat-wrap")
            .ghost()
            .small()
            .icon(IconName::TextWrap)
            .label("换行")
            .when(self.cols.wrap_message, |b| b.primary())
            .tooltip("消息自动换行（开）；关闭时长日志单行显示、列表可左右拖动查看")
            .on_click(move |_, _, cx| {
                let _ = weak_wrap.update(cx, |view, cx| view.toggle_wrap(cx));
            });

        let export_button = Button::new("logcat-export")
            .ghost()
            .small()
            .icon(IconName::Download)
            .label("导出 TXT")
            .tooltip("导出当前过滤后的可见日志（threadtime 原格式）")
            .on_click(move |_, window, cx| {
                let _ = weak_export.update(cx, |view, cx| view.export(window, cx));
            });

        let copy_button = Button::new("logcat-copy")
            .ghost()
            .small()
            .icon(IconName::Copy)
            .label("复制单条")
            .tooltip("复制选中日志（threadtime 原格式）")
            .on_click(move |_, window, cx| {
                let _ = weak_copy.update(cx, |view, cx| view.copy_selected(window, cx));
            });

        let stack_button = Button::new("logcat-copy-stack")
            .ghost()
            .small()
            .icon(IconName::Braces)
            .label("复制堆栈")
            .tooltip("复制选中崩溃/错误所在的完整堆栈块")
            .on_click(move |_, window, cx| {
                let _ = weak_stack.update(cx, |view, cx| view.copy_stack(window, cx));
            });

        // 级别下拉（当前级别先快照为局部量：闭包要求 'static，不得捕获 self）
        let current_level = self.min_level;
        let current_level_label = current_level.label();
        let level_menu = Button::new("logcat-level")
            .ghost()
            .small()
            .icon(IconName::Funnel)
            .label(current_level_label)
            .dropdown_caret(true)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.min_w(px(180.));
                for level in MinLevel::ALL {
                    let weak = weak_level.clone();
                    let label = level.label();
                    let is_current = level == current_level;
                    menu = menu.item(
                        PopupMenuItem::new(format!(
                            "{}{}",
                            if is_current { "✓ " } else { "" },
                            label
                        ))
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| view.set_min_level(level, cx));
                        }),
                    );
                }
                menu
            });

        let regex_button = Button::new("logcat-regex-toggle")
            .ghost()
            .small()
            .icon(IconName::Regex)
            .tooltip("启用/停用正则过滤（匹配 Tag 或消息）")
            .when(self.use_regex, |b| b.primary())
            .on_click(move |_, _, cx| {
                let _ = weak_regex.update(cx, |view, cx| view.toggle_regex(cx));
            });

        // 「应用过滤」按钮已移除（返工 R5：输入即过滤——Change 300ms 防抖
        // 自动应用，回车立即应用；错误提示仍在状态栏）

        // 列设置菜单（返工新增：时间格式自定义 + PID/TID/级别/Tag 列开关）
        let weak_cols = weak.clone();
        let cols_snapshot = self.cols.clone();
        let columns_button = Button::new("logcat-columns")
            .ghost()
            .small()
            .icon(IconName::ListFilter)
            .tooltip("列显示设置：时间格式 / PID / TID / 级别 / Tag")
            .dropdown_caret(true)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.min_w(px(240.));
                // 时间格式子项（单选）
                let fmts = [
                    LogcatTimeFormat::Full,
                    LogcatTimeFormat::TimeOnly,
                    LogcatTimeFormat::NoMillis,
                    LogcatTimeFormat::Short,
                ];
                for fmt in fmts {
                    let weak = weak_cols.clone();
                    let is_current = fmt == cols_snapshot.time_format;
                    menu = menu.item(
                        PopupMenuItem::new(format!(
                            "{}时间：{}",
                            if is_current { "✓ " } else { "　" },
                            fmt.label()
                        ))
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| view.set_time_format(fmt, cx));
                        }),
                    );
                }
                menu = menu.item(PopupMenuItem::separator());
                // 列开关（多选）
                let toggles = [
                    (ColumnToggle::Pid, "显示 PID 列", cols_snapshot.show_pid),
                    (ColumnToggle::Tid, "显示 TID 列", cols_snapshot.show_tid),
                    (ColumnToggle::Level, "显示级别列", cols_snapshot.show_level),
                    (ColumnToggle::Tag, "显示 Tag 列", cols_snapshot.show_tag),
                ];
                for (column, label, checked) in toggles {
                    let weak = weak_cols.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("{}{}", if checked { "✓ " } else { "　" }, label))
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| view.toggle_column(column, cx));
                            }),
                    );
                }
                menu
            });

        let toolbar_main = h_flex()
            .w_full()
            .h(px(30.))
            .px_2()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(run_button)
            .child(pause_button)
            .child(clear_button)
            .child(follow_button)
            .child(wrap_button)
            .child(div().w(px(8.)))
            .child(export_button)
            .child(copy_button)
            .child(stack_button)
            .child(div().flex_1())
            .child(columns_button)
            .child({
                // 运行状态灯
                let (dot_color, state_text) = if running && !paused {
                    (success, "运行中")
                } else if paused {
                    (warning, "已暂停")
                } else {
                    (muted_fg, "已停止")
                };
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(div().size(px(8.)).rounded_full().bg(dot_color))
                    .child(Label::new(state_text).text_xs().text_color(muted_fg))
            });

        let toolbar_filter = h_flex()
            .w_full()
            .h(px(32.))
            .px_2()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(level_menu)
            .child(div().w(px(70.)).child(crate::ui::theme::xp_input(Input::new(&self.pid_input), cx).small()))
            .child(
                div().w(px(240.)).child(
                    // 进程名输入框挂包名补全弹窗：输入即过滤设备包名列表，
                    // 回车/点击选中写回（Input::list，HTML <input list> 等价物）。
                    // 弹窗宽度跟随输入框，240px 尽量多显示长包名。
                    crate::ui::theme::xp_input(Input::new(&self.process_input), cx)
                        .small()
                        .list(&self.package_list),
                ),
            )
            .child(div().w(px(120.)).child(crate::ui::theme::xp_input(Input::new(&self.tag_input), cx).small()))
            .child(div().w(px(140.)).child(crate::ui::theme::xp_input(Input::new(&self.keyword_input), cx).small()))
            .child(regex_button)
            .child(
                div()
                    .w(px(160.))
                    .child(crate::ui::theme::xp_input(Input::new(&self.regex_input), cx).small().disabled(!self.use_regex)),
            );

        // ---------- 状态栏 ----------
        let stats_text = format!(
            "设备 {serial_text} ｜ 接收 {received} ｜ 显示 {visible_len} ｜ 缓存上限 {capacity} ｜ 溢出丢弃 {dropped_count}"
        );
        let status_bar = h_flex()
            .w_full()
            .h(px(24.))
            .px_2()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(border)
            .child(
                Label::new(stats_text)
                    .text_xs()
                    .text_color(muted_fg),
            )
            .when_some(status_message.clone(), |this, msg| {
                this.child(
                    Label::new(msg.to_string())
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
            })
            .when_some(self.export_status.clone(), |this, msg| {
                this.child(Label::new(msg.to_string()).text_xs().text_color(muted_fg))
            });

        // 错误提示行（过滤输入错误 / 正则无效）
        let error_row = self.filter_error.clone().map(|err| {
            h_flex()
                .w_full()
                .px_2()
                .py_0p5()
                .gap_1()
                .items_center()
                .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                .child(Label::new(err.to_string()).text_xs().text_color(danger))
        });

        // ---------- 主体 ----------
        let empty_hint = !running && visible_len == 0;

        v_flex()
            .size_full()
            .bg(theme_bg)
            .text_color(foreground)
            .child(toolbar_main)
            .child(toolbar_filter)
            .when_some(error_row, |this, row| this.child(row))
            .child({
                // 非换行模式：横向滚动看全长日志（返工 R5）。
                // KI-014：Scrollable 包装根 size_full，本容器 flex_1+min_h_0
                // 已限定高度；KI-015：滚动条需挂带 id 的元素。
                // overflow_x_scrollbar 改变元素类型，无法用 when 条件化，两分支显式构造
                let empty_overlay = empty_hint.then(|| {
                    v_flex()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::ScrollText)
                                .large()
                                .text_color(muted_fg),
                        )
                        .child(
                            Label::new("暂无日志：点击「启动」开始接收设备日志")
                                .text_sm()
                                .text_color(muted_fg),
                        )
                });
                if wrap {
                    div()
                        .id(SharedString::from("logcat-list-scroll"))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        .child(row_list.size_full())
                        .when_some(empty_overlay, |this, overlay| this.child(overlay))
                        // 虚拟列表纵向滚动条（ListState 实现 ScrollbarHandle；
                        // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                        // 必须包一层 absolute + inset_0（原因同应用管理滚动条）。
                        .child(
                            div().absolute().inset_0().child(
                                Scrollbar::vertical(&self.list)
                                    .id("logcat-vscroll")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                        )
                        .into_any_element()
                } else {
                    div()
                        .id(SharedString::from("logcat-list-scroll"))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        // 横向滚动容器包一层，避免纵向滚动条随横向内容滚出视口
                        .child(
                            div().size_full().overflow_x_scrollbar().child(
                                row_list
                                    .size_full()
                                    // 内容宽撑出横向滚动范围（估算值，钳制上限防拖爆）
                                    .min_w(px(content_w)),
                            ),
                        )
                        .when_some(empty_overlay, |this, overlay| this.child(overlay))
                        // 虚拟列表纵向滚动条（ListState 实现 ScrollbarHandle；
                        // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                        // 必须包一层 absolute + inset_0（原因同应用管理滚动条）。
                        .child(
                            div().absolute().inset_0().child(
                                Scrollbar::vertical(&self.list)
                                    .id("logcat-vscroll")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                        )
                        .into_any_element()
                }
            })
            .child(status_bar)
    }
}
