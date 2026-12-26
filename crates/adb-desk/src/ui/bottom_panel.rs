// 底部可折叠面板：终端 / 任务进度 / 操作事件 / 错误信息 四个标签页。
// 第三阶段：「任务进度」接入 TransferCenter 真实任务列表（进度/取消/重试）；
// 终端在第六阶段（模块 F）实现；事件/错误流随对应功能接入。
// 第五阶段整改：顶部拖拽条支持鼠标调整面板高度（gpui on_drag/on_drag_move，
// 拖拽过程实时改高度，松手后由 Root 持久化）。
use gpui::{
    App, AppContext as _, BoxShadow, Context, DragMoveEvent, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::file::human_size;
use crate::services::transfer::{
    format_duration, status_label, TransferCenter, TransferDirection, TransferStatus,
};
use crate::ui::root::Root;
use crate::ui::theme;

/// 底部面板标签页定义。
const TABS: [&str; 4] = ["终端", "任务进度", "操作事件", "错误信息"];

/// 各占位标签页说明（任务进度/操作事件已有真实内容）。
const TAB_PLACEHOLDERS: [&str; 4] = [
    "ADB 终端将在第六阶段实现：选择设备、执行自定义命令、实时显示输出。",
    "",
    "",
    "错误信息将集中展示后台任务的错误输出（随各阶段功能接入）。",
];

/// 面板高度拖拽负载（仅作类型标识；高度用鼠标绝对位置计算，无需记录起点）。
struct PanelResize;

/// 拖拽预览（on_drag 必需；不可见，仅占位）。
struct PanelResizePreview;
impl Render for PanelResizePreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().w(px(1.)).h(px(1.))
    }
}

/// 渲染底部面板。selected 为当前标签页索引；height 为面板高度（px，拖拽条可调）。
pub fn render(
    selected: usize,
    height: f32,
    root: WeakEntity<Root>,
    transfers: Entity<TransferCenter>,
    operation_log: Entity<crate::services::operation_log::OperationLog>,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let collapse_root = root.clone();
    let tab_root = root.clone();
    let resize_root = root.clone();
    let xp_tab_root = root.clone();
    let xp_collapse_root = root.clone();
    let clear_log_root = root;
    let xp = theme::is_xp_active(cx);

    let active_count = transfers.read(cx).active_count();
    let log_count = operation_log.read(cx).entries().len();
    let tab_titles: Vec<String> = TABS
        .iter()
        .enumerate()
        .map(|(ix, label)| {
            if ix == 1 && active_count > 0 {
                format!("{label}（{active_count}）")
            } else if ix == 2 && log_count > 0 {
                format!("{label}（{log_count}）")
            } else {
                (*label).to_string()
            }
        })
        .collect();

    // 底部标签页：XP 下自绘一体化标签条（激活项与内容区同浅底 + 顶部 2px
    // 琥珀橙高亮条，未激活为暗米色）；其他主题保持组件库 TabBar。
    let tab_bar: gpui::AnyElement = if xp {
        let mut tabs_row = h_flex()
            .w_full()
            .h(px(28.))
            .items_center()
            .bg(rgb(0xD9D0B8));
        for (ix, label) in tab_titles.into_iter().enumerate() {
            let active = ix == selected;
            let root = xp_tab_root.clone();
            tabs_row = tabs_row.child(
                div()
                    .id(("bottom-xp-tab", ix))
                    .relative()
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(if active {
                        rgb(0xECE9D8)
                    } else {
                        rgb(0xD9D0B8)
                    })
                    .when(active, |this| {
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
                    .when(!active, |this| this.hover(|s| s.bg(rgb(0xE8E2D0))))
                    .on_click(move |_, _, cx| {
                        let _ = root.update(cx, |r, cx| r.set_bottom_panel_tab(ix, cx));
                    })
                    .child(
                        Label::new(label)
                            .text_size(px(13.))
                            .text_color(if active {
                                rgb(0x0B3385)
                            } else {
                                rgb(0x4D4A3A)
                            })
                            .when(active, |l| l.font_semibold()),
                    ),
            );
        }
        let collapse_btn = Button::new("collapse-bottom-panel")
            .ghost()
            .small()
            .icon(IconName::ChevronDown)
            .tooltip("收起面板")
            .on_click(move |_, _, cx| {
                let _ = xp_collapse_root.update(cx, |r, cx| r.toggle_bottom_panel(cx));
            });
        v_flex()
            .w_full()
            .child(
                tabs_row
                    .child(div().flex_1())
                    .child(div().pr_1().child(collapse_btn)),
            )
            .into_any_element()
    } else {
        TabBar::new("bottom-panel-tabs")
            .selected_index(selected)
            .children(tab_titles.into_iter().enumerate().map(|(ix, label)| {
                let root = tab_root.clone();
                Tab::new().label(label).on_click(move |_, _, cx| {
                    let _ = root.update(cx, |r, cx| r.set_bottom_panel_tab(ix, cx));
                })
            }))
            .suffix(
                Button::new("collapse-bottom-panel")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronDown)
                    .tooltip("收起面板")
                    .on_click(move |_, _, cx| {
                        let _ = collapse_root.update(cx, |r, cx| r.toggle_bottom_panel(cx));
                    }),
            )
            .into_any_element()
    };

    // 标签页内容
    let body: gpui::AnyElement = match selected.min(TAB_PLACEHOLDERS.len() - 1) {
        1 => render_task_list(transfers, cx).into_any_element(),
        2 => render_operation_log(operation_log, clear_log_root, cx),
        ix => div()
            .p_4()
            .child(Label::new(TAB_PLACEHOLDERS[ix]).text_sm())
            .into_any_element(),
    };

    // 顶部拖拽条：鼠标上下拖动调整面板高度（向上拖变高）。
    // 面板锚定窗口底部，高度 = 视口高度 - 鼠标 y（绝对计算，幂等无漂移）；
    // on_drag_move 在拖拽期间持续回调（gpui 语义：含元素外的移动）。
    // 持久化在 Root::set_bottom_panel_height 内防抖写盘（拖拽中不逐帧 IO）。
    let resize_bar = div()
        .id("bottom-panel-resize-bar")
        .w_full()
        .h(px(5.))
        .flex_none()
        .cursor_row_resize()
        .on_drag(PanelResize, |_, _, _, cx| cx.new(|_| PanelResizePreview))
        .on_drag_move({
            let root = resize_root.clone();
            move |event: &DragMoveEvent<PanelResize>, window, cx| {
                let mouse_y = f32::from(event.event.position.y);
                let viewport_h = f32::from(window.viewport_size().height);
                let new_height = viewport_h - mouse_y;
                let _ = root.update(cx, |r, cx| {
                    r.set_bottom_panel_height(new_height, cx);
                });
            }
        });

    // XP：底部输出区域加经典内凹视口边框（上/左 1px #808080、下/右 1px #FFFFFF，
    // 圆角 2px；用两条 inset shadow 实现四边独立着色，不占布局）。
    let body_viewport: gpui::AnyElement = if xp {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(2.))
            .child(
                div()
                    .size_full()
                    .overflow_y_scrollbar()
                    .rounded(px(2.))
                    .bg(cx.theme().background)
                    .shadow(vec![
                        BoxShadow::new(px(1.), px(1.), rgb(0x808080).into()).inset(),
                        BoxShadow::new(px(-1.), px(-1.), rgb(0xFFFFFF).into()).inset(),
                    ])
                    .child(body),
            )
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scrollbar()
            .child(body)
            .into_any_element()
    };

    v_flex()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .border_t_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .child(resize_bar)
        .child(tab_bar)
        .child(body_viewport)
}

/// 渲染传输任务列表（含进度条/取消/重试/清空）。
fn render_task_list(transfers: Entity<TransferCenter>, cx: &App) -> impl IntoElement {
    let center = transfers.read(cx);
    let tasks = center.tasks();
    let muted_fg = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let success = cx.theme().success;

    if tasks.is_empty() {
        return v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Icon::new(IconName::ArrowUpDown).small().text_color(muted_fg))
            .child(
                Label::new("暂无传输任务：在「文件管理」页选择文件上传/下载后，任务会显示在这里")
                    .text_sm()
                    .text_color(muted_fg),
            );
    }

    v_flex()
        .w_full()
        .p_2()
        .gap_1()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .child(Label::new(format!("{} 个任务", tasks.len())).text_xs().text_color(muted_fg))
                .child(div().flex_1())
                .child({
                    let transfers = transfers.clone();
                    Button::new("clear-finished-tasks")
                        .ghost()
                        .small()
                        .icon(IconName::Trash)
                        .label("清空已完成")
                        .on_click(move |_, _, cx| {
                            let _ = transfers.update(cx, |center, cx| center.clear_finished(cx));
                        })
                }),
        )
        .children(tasks.iter().take(50).map(|task| {
            let transfers_cancel = transfers.clone();
            let transfers_retry = transfers.clone();
            let task_id = task.id;
            let dir_icon = match task.direction {
                TransferDirection::Upload => IconName::ArrowUpFromLine,
                TransferDirection::Download => IconName::ArrowDownToLine,
            };
            let dir_label = match task.direction {
                TransferDirection::Upload => "上传",
                TransferDirection::Download => "下载",
            };
            let progress = task.progress();
            let transferred = task.transferred;
            let total = task.total_size;
            let status = status_label(&task.status);
            let running = matches!(task.status, TransferStatus::Running);
            let failed = matches!(task.status, TransferStatus::Failed(_));
            let fail_msg = match &task.status {
                TransferStatus::Failed(msg) => Some(msg.clone()),
                _ => None,
            };
            let status_color = match &task.status {
                TransferStatus::Completed => success,
                TransferStatus::Failed(_) => danger,
                _ => muted_fg,
            };
            // 来源 → 目标 与用时（第三轮返工 #4）：运行中显示「已用」，
            // 终态显示「用时」（duration 在落终态时固化；运行中值随
            // 进度轮询 notify 刷新，非定时器）。
            let (source, target) = task.source_target();
            let duration_text = if running {
                format!("已用 {}", format_duration(task.elapsed()))
            } else {
                format!("用时 {}", format_duration(task.elapsed()))
            };

            v_flex()
                .w_full()
                .px_2()
                .py_1()
                .gap_1()
                .rounded_md()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(dir_icon).small().text_color(status_color))
                        .child(
                            Label::new(task.display_name.clone())
                                .text_sm()
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            Label::new(format!(
                                "{dir_label} · {status}{}",
                                match (total, progress) {
                                    (Some(total), Some(p)) if running =>
                                        format!(" · {} / {} ({:.0}%)", human_size(transferred), human_size(total), p * 100.0),
                                    (Some(total), _) if !running =>
                                        format!(" · {}", human_size(total)),
                                    _ => String::new(),
                                }
                            ))
                            .text_xs()
                            .text_color(status_color),
                        )
                        .child(
                            Label::new(duration_text)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_none(),
                        )
                        .when(running, |this| {
                            this.child(
                                Button::new(SharedStringId::cancel(task_id))
                                    .ghost()
                                    .small()
                                    .icon(IconName::Close)
                                    .tooltip("取消传输")
                                    .on_click(move |_, _, cx| {
                                        let _ = transfers_cancel.update(cx, |center, cx| {
                                            center.cancel(task_id, cx)
                                        });
                                    }),
                            )
                        })
                        .when(failed || matches!(task.status, TransferStatus::Cancelled), |this| {
                            this.child(
                                Button::new(SharedStringId::retry(task_id))
                                    .ghost()
                                    .small()
                                    .icon(IconName::RotateCcw)
                                    .tooltip("重试")
                                    .on_click(move |_, _, cx| {
                                        let _ = transfers_retry.update(cx, |center, cx| {
                                            center.retry(task_id, cx)
                                        });
                                    }),
                            )
                        }),
                )
                // 来源 → 目标 路径行（上传=本地→设备，下载=设备→本地；
                // 两端各自 truncate，中段箭头固定宽度）
                .child(
                    h_flex()
                        .w_full()
                        .gap_1()
                        .items_center()
                        .pl(px(22.))
                        .child(
                            Label::new(source)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(Icon::new(IconName::ArrowRight).small().text_color(muted_fg).flex_none())
                        .child(
                            Label::new(target)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
                // 运行中显示进度条（Progress::value 取值 0..100，非 0..1，整改⑦）
                .when(running, |this| {
                    this.child(
                        Progress::new(SharedStringId::progress(task_id))
                            .value(progress.unwrap_or(0.0) * 100.0)
                            .small(),
                    )
                })
                // 失败原因
                .when_some(fail_msg, |this, msg| {
                    this.child(
                        Label::new(msg)
                            .text_xs()
                            .text_color(danger)
                            .truncate(),
                    )
                })
        }))
}

/// 渲染操作日志列表（整改 #2/#3：右上角通知的历史记录，含错误完整原文）。
fn render_operation_log(
    operation_log: Entity<crate::services::operation_log::OperationLog>,
    root: WeakEntity<Root>,
    cx: &App,
) -> gpui::AnyElement {
    use crate::services::operation_log::{level_label, OpLogLevel};

    let entries: Vec<_> = operation_log.read(cx).entries().iter().cloned().collect();
    let muted_fg = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let success = cx.theme().success;
    let warning = cx.theme().warning;
    let info = cx.theme().info;
    let mono_font = cx.theme().mono_font_family.clone();

    if entries.is_empty() {
        return v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Icon::new(IconName::ScrollText).small().text_color(muted_fg))
            .child(
                Label::new("暂无操作记录：安装、导出、传输、主题切换等操作会显示在这里")
                    .text_sm()
                    .text_color(muted_fg),
            )
            .into_any_element();
    }

    v_flex()
        .w_full()
        .p_2()
        .gap_1()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .child(
                    Label::new(format!("{} 条操作记录（最多保留 500 条）", entries.len()))
                        .text_xs()
                        .text_color(muted_fg),
                )
                .child(div().flex_1())
                .child({
                    let log = operation_log.clone();
                    Button::new("clear-oplog")
                        .ghost()
                        .small()
                        .icon(IconName::Trash)
                        .label("清空记录")
                        .on_click(move |_, _, cx| {
                            log.update(cx, |oplog, cx| oplog.clear(cx));
                            let _ = root.update(cx, |_, cx| cx.notify());
                        })
                }),
        )
        .children(entries.iter().map(|entry| {
            let (icon, color) = match entry.level {
                OpLogLevel::Info => (IconName::Info, info),
                OpLogLevel::Success => (IconName::CircleCheck, success),
                OpLogLevel::Warning => (IconName::TriangleAlert, warning),
                OpLogLevel::Error => (IconName::CircleX, danger),
            };
            let is_error = entry.level == OpLogLevel::Error;
            // 时间戳与级别标签拆成两个固定宽度列并 truncate（KI-017 同源：
            // 150px 单 Label 装不下 19 字符时间戳+空格+级别词，默认换行挤压）。
            // 消息列允许换行展示全文（入队/完成详情含路径，第三轮返工 #3）。
            h_flex()
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .items_start()
                .child(
                    Label::new(entry.time.clone())
                        .text_xs()
                        .text_color(muted_fg)
                        .font_family(mono_font.clone())
                        .w(px(128.))
                        .flex_none()
                        .truncate(),
                )
                .child(Icon::new(icon).small().text_color(color).mt(px(2.)).flex_none())
                .child(
                    Label::new(level_label(entry.level))
                        .text_xs()
                        .text_color(color)
                        .w(px(34.))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(entry.message.clone())
                            .text_xs()
                            .text_color(if is_error { danger } else { cx.theme().foreground })
                            .w_full(),
                    ),
                )
                .into_any_element()
        }))
        .into_any_element()
}

/// 任务列表元素 ID 生成（避免同页面 ID 冲突）。
struct SharedStringId;
impl SharedStringId {
    fn cancel(id: u64) -> String {
        format!("task-cancel-{id}")
    }
    fn retry(id: u64) -> String {
        format!("task-retry-{id}")
    }
    fn progress(id: u64) -> String {
        format!("task-progress-{id}")
    }
}
