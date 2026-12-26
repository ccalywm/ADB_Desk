// 模块 F：ADB 命令终端（第六阶段）。
//
// 形态与 Logcat 页一致（D-014）：实体页面 + ListState 虚拟列表，
// Root 在 set_module 事件上下文懒创建（KI-012）。
//
// 命令语义：输入的是 adb 可执行文件之后的参数（如 `devices -l`、
// `-s ${device_serial} shell ls`）；前导 "adb" 自动剥离。参数经
// CommandService::split_args 拆成 argv 数组直传进程（绝不拼接本地
// Shell，约束 3.1-5/3.5-1）。
//
// 数据流：spawn_streaming → 字节块 → LineFramer 行分帧（stdout/stderr 各自）
// → 80ms 批量合并 flush（数据到达驱动，同 Logcat 约束 3.2-4）→ ListState
// splice 增量上屏（FollowMode::Tail 自动跟随）；退出码/用时/取消如实展示。
//
// 安全（约束 3.5-1/3.5-2）：
// - 危险命令（rm/reboot/dd/uninstall/pm clear 等）AlertDialog 二次确认；
// - kill-server 直接拒绝并引导到设备管理页（约束 3.1-9）；
// - 运行中禁止并发执行第二条命令（单命令模型，取消后才可继续）。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{
    AppContext as _, ClipboardItem, Context, Entity, FollowMode, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, WeakEntity, Window, div, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::log::LineFramer;
use crate::infra::process::{ProcessHandle, StreamChunk};
use crate::services::command_service::{CommandRisk, CommandService, CommandVars};
use crate::ui::root::Root;

/// 输出行高（等宽字体单行，虚拟列表统一行高）。
const ROW_HEIGHT: f32 = 20.0;
/// 输出缓冲上限（行；溢出丢弃最旧——有界缓存，约束 3.4-7）。
const MAX_OUTPUT_LINES: usize = 5000;
/// 批量合并窗口（同 Logcat 的 80ms，数据到达驱动非轮询）。
const FLUSH_INTERVAL: Duration = Duration::from_millis(80);

/// 输出行类别（着色与图标依据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputKind {
    /// 命令回显（$ adb …）
    Echo,
    Stdout,
    Stderr,
    /// 中性信息（开始/结束/退出码）
    Info,
    /// 错误信息（启动失败/取消/危险拒绝）
    Error,
}

/// 单条输出行。
#[derive(Debug, Clone)]
struct OutputLine {
    kind: OutputKind,
    text: String,
}

/// 页面实体：ADB 命令终端。
pub struct TerminalView {
    service: CommandService,
    /// Root 弱引用（历史/收藏持久化；仅事件回调中 update，KI-011）
    root: WeakEntity<Root>,

    /// 目标设备（跟随全局选择，D-015；用于 ${device_serial} 变量与提示）
    serial: Option<String>,
    /// 默认导出目录（${output_directory} 变量取值）
    output_dir: Option<String>,

    /// 命令输入框
    command_input: Entity<InputState>,
    /// ${package_name} 变量输入框
    package_input: Entity<InputState>,

    /// 输出行（有界 5000，溢出丢最旧）
    lines: VecDeque<OutputLine>,
    /// 输出虚拟列表状态
    list_state: ListState,
    /// 批量合并：待 flush 行 + 是否已排定定时器（同 Logcat 模式）
    pending: Vec<OutputLine>,
    flush_scheduled: bool,

    /// 运行中命令（句柄供取消；代际号防旧消费任务竞态）
    running: Option<ProcessHandle>,
    run_generation: u64,
    run_started: Option<Instant>,

    /// 命令历史（新→旧；来自配置，持久化）
    history: Vec<String>,
    /// 收藏命令（来自配置，持久化）
    favorites: Vec<String>,

    _subs: Vec<Subscription>,
}

/// 常用命令模板（占位符用变量语法，执行时替换；每条为单一 adb 调用，
/// 不含 shell 连接符——参数数组直传 adb，无本地 Shell，约束 3.1-5）。
const TEMPLATES: &[(&str, &str)] = &[
    ("设备列表", "devices -l"),
    ("ADB 版本", "version"),
    ("全部属性", "-s ${device_serial} shell getprop"),
    ("电池状态", "-s ${device_serial} shell dumpsys battery"),
    ("屏幕尺寸", "-s ${device_serial} shell wm size"),
    ("屏幕密度", "-s ${device_serial} shell wm density"),
    ("第三方包列表", "-s ${device_serial} shell pm list packages -3"),
    ("包 APK 路径", "-s ${device_serial} shell pm path ${package_name}"),
    ("强制停止应用", "-s ${device_serial} shell am force-stop ${package_name}"),
    ("无线连接", "connect 192.168.1.100:5555"),
    ("拉取目录到导出目录", "-s ${device_serial} pull /sdcard/Download ${output_directory}"),
];

impl TerminalView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    pub fn new(
        service: CommandService,
        root: WeakEntity<Root>,
        serial: Option<String>,
        output_dir: Option<String>,
        history: Vec<String>,
        favorites: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("ADB 终端页创建：目标设备={serial:?}");
        let command_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入 adb 命令参数，如 devices -l 或 -s ${device_serial} shell ls，回车执行")
        });
        let package_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("${package_name} 的值（可选）"));

        let mut view = Self {
            service,
            root,
            serial,
            output_dir,
            command_input: command_input.clone(),
            package_input,
            lines: VecDeque::new(),
            list_state: {
                let list = ListState::new(0, ListAlignment::Top, px(600.));
                // 自动跟随尾部：新输出滚到底，用户上滚查看历史自动暂停跟随（gpui 原生）
                list.set_follow_mode(FollowMode::Tail);
                list
            },
            pending: Vec::new(),
            flush_scheduled: false,
            running: None,
            run_generation: 0,
            run_started: None,
            history,
            favorites,
            _subs: Vec::new(),
        };

        // 回车执行命令（PressEnter 是同步事件回调，可安全弹确认对话框，KI-019）
        view._subs.push(cx.subscribe_in(
            &command_input,
            window,
            |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    view.submit_command(window, cx);
                }
            },
        ));

        view.push_line(
            OutputKind::Info,
            "ADB 终端就绪：输入 adb 之后的参数（前导 adb 自动省略），回车执行；危险命令会二次确认。".to_string(),
            cx,
        );
        view.sync_list_count(cx);
        view
    }

    /// 同步目标设备与导出目录（Root observe/select_device/设置页回调，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, output_dir: Option<String>) {
        if self.serial != serial || self.output_dir != output_dir {
            self.serial = serial;
            self.output_dir = output_dir;
        }
    }

    // ---- 命令提交与执行 ----

    /// 提交命令：变量替换 → 拆分 → 风险识别 →（危险则确认）→ 执行。
    fn submit_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                "上一条命令仍在运行，请先取消或等待其结束",
            );
            return;
        }
        let raw = self.command_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        let vars = CommandVars {
            device_serial: self.serial.clone().unwrap_or_default(),
            package_name: self.package_input.read(cx).value().trim().to_string(),
            output_directory: self.output_dir.clone().unwrap_or_default(),
        };
        let substituted = CommandService::substitute(&raw, &vars);
        let mut args = match CommandService::split_args(&substituted) {
            Ok(args) => args,
            Err(err) => {
                self.push_line(OutputKind::Error, format!("命令解析失败：{err}"), cx);
                crate::services::operation_log::notify_error(window, cx, format!("命令解析失败：{err}"));
                return;
            }
        };
        // 前导 adb/adb.exe 自动剥离（用户习惯性输入完整命令）
        if matches!(args.first().map(|s| s.as_str()), Some("adb") | Some("adb.exe")) {
            args.remove(0);
            if args.is_empty() {
                self.push_line(OutputKind::Error, "命令为空（只有 adb 本身）".to_string(), cx);
                return;
            }
        }

        match CommandService::assess_risk(&args) {
            CommandRisk::Forbidden { reason } => {
                self.push_line(
                    OutputKind::Error,
                    format!("命令被拒绝：{reason}"),
                    cx,
                );
                crate::services::operation_log::notify_error(
                    window,
                    cx,
                    format!("终端命令被拒绝：{}（命令：{raw}）", reason),
                );
            }
            CommandRisk::Destructive { reason } => {
                self.confirm_destructive(raw, args, reason, window, cx);
            }
            CommandRisk::Normal => {
                self.execute(raw, args, cx);
            }
        }
    }

    /// 危险命令二次确认对话框（约束 3.5-2；同步事件回调中打开，KI-019）。
    fn confirm_destructive(
        &mut self,
        raw: String,
        args: Vec<String>,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            // build 与 on_ok 均为 Fn 闭包：执行时克隆出新所有权（同批量卸载模式）
            let this = this.clone();
            let raw = raw.clone();
            let args = args.clone();
            alert
                .title("执行破坏性命令？")
                .width(px(520.))
                .description(format!(
                    "识别为破坏性操作：{reason}\n\n将执行：adb {raw}\n\n请确认命令内容与目标设备无误，此操作可能不可恢复。"
                ))
                .show_cancel(true)
                .ok_text("仍要执行")
                .on_ok(move |_, _, cx| {
                    let raw = raw.clone();
                    let args = args.clone();
                    let _ = this.update(cx, |view, cx| view.execute(raw, args, cx));
                    true
                })
        });
    }

    /// 执行命令：spawn_streaming 启动 + 消费任务流式上屏。
    /// 调用点均已经过风险判定（普通命令直达；破坏性命令确认后到达）。
    fn execute(&mut self, raw: String, args: Vec<String>, cx: &mut Context<Self>) {
        // 历史：去重后置顶，持久化经 Root（低频写盘）
        self.push_history(raw.clone(), cx);

        let adb_path_text = self
            .service
            .adb_path_text();
        let Some(_adb) = adb_path_text else {
            self.push_line(
                OutputKind::Error,
                "尚未检测到可用的 adb 可执行文件，请先在设备管理/设置页配置。".to_string(),
                cx,
            );
            return;
        };

        match self.service.spawn(&args) {
            Ok((handle, receiver)) => {
                self.run_generation += 1;
                let generation = self.run_generation;
                self.running = Some(handle.clone());
                self.run_started = Some(Instant::now());
                // 命令回显 + 开始信息
                self.push_line(OutputKind::Echo, format!("$ adb {}", args.join(" ")), cx);
                self.flush_now(cx);
                self.sync_list_count(cx);
                self.spawn_consumer(generation, handle, receiver, cx);
            }
            Err(err) => {
                self.push_line(OutputKind::Error, format!("命令启动失败：{err}"), cx);
                self.sync_list_count(cx);
            }
        }
    }

    /// 输出流消费任务：字节块 → LineFramer 行分帧 → pending → 批量 flush；
    /// Exit 时收尾（退出码/用时/取消状态）。
    fn spawn_consumer(
        &mut self,
        generation: u64,
        handle: ProcessHandle,
        mut receiver: futures::channel::mpsc::UnboundedReceiver<StreamChunk>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut out_framer = LineFramer::new();
            let mut err_framer = LineFramer::new();
            let mut exit_code: Option<i32> = None;
            while let Some(chunk) = receiver.next().await {
                match chunk {
                    StreamChunk::Stdout(bytes) => {
                        let lines = out_framer.push(&bytes);
                        if lines.is_empty() {
                            continue;
                        }
                        let stale = this
                            .update(cx, |view, cx| {
                                if view.run_generation != generation {
                                    return true;
                                }
                                for line in lines {
                                    view.pending.push(OutputLine {
                                        kind: OutputKind::Stdout,
                                        text: line,
                                    });
                                }
                                view.schedule_flush(cx);
                                false
                            })
                            .unwrap_or(true);
                        if stale {
                            return;
                        }
                    }
                    StreamChunk::Stderr(bytes) => {
                        let lines = err_framer.push(&bytes);
                        if lines.is_empty() {
                            continue;
                        }
                        let stale = this
                            .update(cx, |view, cx| {
                                if view.run_generation != generation {
                                    return true;
                                }
                                for line in lines {
                                    view.pending.push(OutputLine {
                                        kind: OutputKind::Stderr,
                                        text: line,
                                    });
                                }
                                view.schedule_flush(cx);
                                false
                            })
                            .unwrap_or(true);
                        if stale {
                            return;
                        }
                    }
                    StreamChunk::Exit(code) => {
                        exit_code = code;
                        break;
                    }
                }
            }
            // 残余不完整行（进程退出时管道尾部无换行）
            let mut tail = Vec::new();
            if let Some(rest) = out_framer.take_remainder() {
                tail.push((OutputKind::Stdout, rest));
            }
            if let Some(rest) = err_framer.take_remainder() {
                tail.push((OutputKind::Stderr, rest));
            }
            let killed = handle.is_kill_requested();
            let _ = this.update(cx, |view, cx| {
                if view.run_generation != generation {
                    return; // 已被取消/新命令取代
                }
                for (kind, text) in tail {
                    view.pending.push(OutputLine { kind, text });
                }
                let elapsed = view
                    .run_started
                    .map(|t| crate::services::transfer::format_duration(t.elapsed()))
                    .unwrap_or_else(|| "—".to_string());
                let (kind, summary) = if killed {
                    (
                        OutputKind::Error,
                        format!("命令已取消（用时 {elapsed}）"),
                    )
                } else {
                    let code_text = exit_code
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "未知".to_string());
                    let ok = exit_code == Some(0);
                    (
                        if ok { OutputKind::Info } else { OutputKind::Error },
                        format!("命令结束：退出码 {code_text}（用时 {elapsed}）"),
                    )
                };
                view.pending.push(OutputLine {
                    kind,
                    text: summary.clone(),
                });
                view.running = None;
                view.run_started = None;
                view.flush_now(cx);
                view.sync_list_count(cx);
                tracing::info!("终端命令结束：{summary}");
            });
        })
        .detach();
    }

    /// 取消运行中的命令（kill 进程；消费任务收到 Exit 后标记取消）。
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.running.take() {
            handle.kill();
        }
        cx.notify();
    }

    /// 清空输出。
    fn clear_output(&mut self, cx: &mut Context<Self>) {
        self.lines.clear();
        self.pending.clear();
        self.list_state.reset_with_uniform_height(0, px(ROW_HEIGHT));
        cx.notify();
    }

    /// 复制全部输出到剪贴板。
    fn copy_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text: Vec<String> = self
            .lines
            .iter()
            .map(|l| match l.kind {
                OutputKind::Stderr => format!("[stderr] {}", l.text),
                OutputKind::Echo => l.text.clone(),
                _ => l.text.clone(),
            })
            .collect();
        let joined = text.join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(joined.clone()));
        crate::services::operation_log::notify_info(
            window,
            cx,
            format!("已复制终端输出 {} 行到剪贴板", text.len()),
        );
    }

    // ---- 历史与收藏 ----

    /// 加入历史（连续重复不入；上限由配置 limit 截断），经 Root 持久化。
    fn push_history(&mut self, raw: String, cx: &mut Context<Self>) {
        if self.history.first().map(|h| h == &raw).unwrap_or(false) {
            return;
        }
        self.history.retain(|h| h != &raw);
        self.history.insert(0, raw);
        while self.history.len() > 100 {
            self.history.pop();
        }
        self.persist_lists(cx);
    }

    /// 收藏/取消收藏当前输入的命令（toggle；去重），经 Root 持久化。
    fn toggle_favorite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.command_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "输入框为空，无命令可收藏");
            return;
        }
        if let Some(index) = self.favorites.iter().position(|f| f == &raw) {
            self.favorites.remove(index);
            self.persist_lists(cx);
            crate::services::operation_log::notify_info(window, cx, format!("已取消收藏：{raw}"));
        } else {
            self.favorites.push(raw.clone());
            self.persist_lists(cx);
            crate::services::operation_log::notify_success(window, cx, format!("已收藏命令：{raw}"));
        }
    }

    /// 历史/收藏写回配置（经 Root；低频小文件同步写盘，D-009 策略）。
    fn persist_lists(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let history = self.history.clone();
        let favorites = self.favorites.clone();
        let _ = root.update(cx, |root, cx| {
            root.set_terminal_lists(history, favorites, cx);
        });
    }

    /// 用命令文本填充输入框（历史/收藏/模板点击）。
    fn fill_command(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.command_input.clone();
        input.update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    // ---- 输出行与列表 ----

    fn push_line(&mut self, kind: OutputKind, text: String, cx: &mut Context<Self>) {
        self.pending.push(OutputLine { kind, text });
        self.flush_now(cx);
    }

    /// 安排批量 flush（合并窗口内多次到达只安排一次定时器；同 Logcat 模式）。
    fn schedule_flush(&mut self, cx: &mut Context<Self>) {
        if self.flush_scheduled {
            return;
        }
        self.flush_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLUSH_INTERVAL).await;
            let _ = this.update(cx, |view, cx| {
                view.flush_scheduled = false;
                view.flush_now(cx);
                view.sync_list_count(cx);
            });
        })
        .detach();
    }

    /// pending 合入 lines（有界：溢出丢最旧），ListState splice 增量追加。
    fn flush_now(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_empty() {
            return;
        }
        let appended = self.pending.len();
        let mut trimmed = 0usize;
        for line in self.pending.drain(..) {
            self.lines.push_back(line);
            while self.lines.len() > MAX_OUTPUT_LINES {
                self.lines.pop_front();
                trimmed += 1;
            }
        }
        if trimmed > 0 {
            self.list_state.splice(0..trimmed, 0);
        }
        let insert_at = self.lines.len() - appended;
        self.list_state.splice(insert_at..insert_at, appended);
        cx.notify();
    }

    fn sync_list_count(&mut self, cx: &mut Context<Self>) {
        if self.list_state.item_count() != self.lines.len() {
            self.list_state.reset_with_uniform_height(self.lines.len(), px(ROW_HEIGHT));
        }
        cx.notify();
    }
}

impl Render for TerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let muted_bg = cx.theme().muted;
        let success = cx.theme().success;
        let danger = cx.theme().danger;
        let info = cx.theme().info;
        let warning = cx.theme().warning;
        let mono_font = cx.theme().mono_font_family.clone();

        let weak = cx.weak_entity();
        let running = self.running.is_some();
        let serial_text = self
            .serial
            .clone()
            .unwrap_or_else(|| "无设备（全局命令可用）".to_string());

        // ---------- 工具栏：历史 / 收藏 / 模板 / 清空 / 复制 ----------
        // 下拉菜单闭包捕获渲染前克隆的快照（渲染期只读自身状态，KI-011）
        let weak_history = weak.clone();
        let history_snapshot = self.history.clone();
        let weak_fav_menu = weak.clone();
        let favorites_snapshot = self.favorites.clone();
        let weak_tpl = weak.clone();
        let weak_clear = weak.clone();
        let weak_copy = weak.clone();
        let weak_fav_add = weak.clone();

        let toolbar = h_flex()
            .w_full()
            .h(px(34.))
            .px_2()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Label::new(format!("设备：{serial_text}"))
                    .text_xs()
                    .text_color(muted_fg)
                    .max_w(px(260.))
                    .truncate(),
            )
            .child(div().flex_1())
            .child(
                Button::new("term-history")
                    .ghost()
                    .small()
                    .icon(IconName::Clock)
                    .label(format!("历史（{}）", history_snapshot.len()))
                    .dropdown_caret(true)
                    .dropdown_menu({
                        let history_snapshot = history_snapshot.clone();
                        move |menu: PopupMenu, _, _| {
                            let mut menu = menu.min_w(px(360.)).max_h(px(400.)).scrollable(true);
                            if history_snapshot.is_empty() {
                                return menu.item(PopupMenuItem::new("（暂无历史）"));
                            }
                            for (index, item) in history_snapshot.iter().enumerate() {
                                let weak = weak_history.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(item.clone()).on_click(
                                        move |_, window, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                // 点击时按快照索引取当前历史（历史可能已变化，
                                                // 索引越界则忽略——菜单展示与执行的最终一致）
                                                if let Some(text) =
                                                    view.history.get(index).cloned()
                                                {
                                                    view.fill_command(text, window, cx);
                                                }
                                            });
                                        },
                                    ),
                                );
                            }
                            menu
                        }
                    }),
            )
            .child(
                Button::new("term-favorites")
                    .ghost()
                    .small()
                    .icon(IconName::Star)
                    .label(format!("收藏（{}）", favorites_snapshot.len()))
                    .dropdown_caret(true)
                    .dropdown_menu({
                        let favorites_snapshot = favorites_snapshot.clone();
                        move |menu: PopupMenu, _, _| {
                            let mut menu = menu.min_w(px(360.)).max_h(px(400.)).scrollable(true);
                            if favorites_snapshot.is_empty() {
                                return menu
                                    .item(PopupMenuItem::new("（暂无收藏：输入命令后点星标添加）"));
                            }
                            for (index, item) in favorites_snapshot.iter().enumerate() {
                                let weak = weak_fav_menu.clone();
                                let label = format!("★ {item}");
                                menu = menu.item(
                                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                        let _ = weak.update(cx, |view, cx| {
                                            if let Some(text) = view.favorites.get(index).cloned() {
                                                view.fill_command(text, window, cx);
                                            }
                                        });
                                    }),
                                );
                            }
                            menu
                        }
                    }),
            )
            .child(
                Button::new("term-templates")
                    .ghost()
                    .small()
                    .icon(IconName::ListOrdered)
                    .label("模板")
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu: PopupMenu, _, _| {
                        let mut menu = menu.min_w(px(320.)).max_h(px(400.)).scrollable(true);
                        for (name, cmd) in TEMPLATES {
                            let weak = weak_tpl.clone();
                            let cmd = (*cmd).to_string();
                            let label = format!("{name}｜{cmd}");
                            menu = menu.item(
                                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.fill_command(cmd.clone(), window, cx)
                                    });
                                }),
                            );
                        }
                        menu
                    }),
            )
            .child(
                Button::new("term-fav-add")
                    .ghost()
                    .small()
                    .icon(IconName::Star)
                    .tooltip("收藏/取消收藏输入框中的当前命令")
                    .on_click(move |_, window, cx| {
                        let _ = weak_fav_add.update(cx, |view, cx| view.toggle_favorite(window, cx));
                    }),
            )
            .child(
                Button::new("term-copy")
                    .ghost()
                    .small()
                    .icon(IconName::Copy)
                    .tooltip("复制全部输出")
                    .on_click(move |_, window, cx| {
                        let _ = weak_copy.update(cx, |view, cx| view.copy_all(window, cx));
                    }),
            )
            .child(
                Button::new("term-clear")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .tooltip("清空输出")
                    .on_click(move |_, _, cx| {
                        let _ = weak_clear.update(cx, |view, cx| view.clear_output(cx));
                    }),
            );

        // ---------- 输出区（虚拟列表，FollowMode::Tail 自动跟随） ----------
        let lines: Vec<OutputLine> = self.lines.iter().cloned().collect();
        let output_mono = mono_font.clone();
        let output_list = list(self.list_state.clone(), move |ix, _window, cx| {
            let Some(line) = lines.get(ix) else {
                return div().into_any_element();
            };
            let fg = cx.theme().foreground;
            let (color, prefix) = match line.kind {
                OutputKind::Echo => (info, ""),
                OutputKind::Stdout => (fg, ""),
                OutputKind::Stderr => (danger, ""),
                OutputKind::Info => (success, ""),
                OutputKind::Error => (danger, "✗ "),
            };
            h_flex()
                .id(SharedString::from(format!("term-line-{ix}")))
                .h(px(ROW_HEIGHT))
                .w_full()
                .px_2()
                .items_center()
                .overflow_hidden()
                .child(
                    Label::new(format!("{prefix}{}", line.text))
                        .text_xs()
                        .font_family(output_mono.clone())
                        .text_color(color)
                        .w_full()
                        .truncate(),
                )
                .into_any_element()
        });

        // ---------- 输入区 ----------
        let weak_exec = weak.clone();
        let weak_cancel = weak.clone();
        let input_bar = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(border)
            .child(Label::new("adb").text_xs().font_family(mono_font.clone()).text_color(muted_fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(crate::ui::theme::xp_input(Input::new(&self.command_input), cx).small()),
            )
            .child(
                Button::new("term-exec")
                    .primary()
                    .small()
                    .icon(IconName::Play)
                    .label("执行")
                    .disabled(running)
                    .on_click(move |_, window, cx| {
                        let _ = weak_exec.update(cx, |view, cx| view.submit_command(window, cx));
                    }),
            )
            .child(
                Button::new("term-cancel")
                    .danger()
                    .small()
                    .icon(IconName::CircleX)
                    .label("取消")
                    .tooltip("终止运行中的命令进程")
                    .disabled(!running)
                    .on_click(move |_, _, cx| {
                        let _ = weak_cancel.update(cx, |view, cx| view.cancel(cx));
                    }),
            );

        // ---------- 变量区 ----------
        let vars_bar = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(border)
            .bg(muted_bg)
            .child(
                Label::new("变量：${device_serial} 自动取全局设备；${output_directory} 取默认导出目录")
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_none(),
            )
            .child(
                div()
                    .w(px(260.))
                    .child(crate::ui::theme::xp_input(Input::new(&self.package_input), cx).small()),
            )
            .when(running, |this| {
                this.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(Icon::new(IconName::LoaderCircle).small().text_color(warning))
                        .child(Label::new("命令执行中…").text_xs().text_color(warning)),
                )
            });

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(toolbar)
            .child(
                div()
                    .id("term-output-area")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(output_list.size_full()),
            )
            .child(vars_bar)
            .child(input_bar)
    }
}
