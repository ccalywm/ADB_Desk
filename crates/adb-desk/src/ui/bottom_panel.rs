// 底部可折叠面板：终端 / 任务进度 / 操作事件 / 错误信息 四个标签页。
// 第三阶段：「任务进度」接入 TransferCenter 真实任务列表（进度/取消/重试）；
// 终端在第六阶段（模块 F）实现；事件/错误流随对应功能接入。
// 第五阶段整改：顶部拖拽条支持鼠标调整面板高度（gpui on_drag/on_drag_move，
// 拖拽过程实时改高度，松手后由 Root 持久化）。
use gpui::{
    App, AppContext as _, Context, DragMoveEvent, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
    div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::file::human_size;
use crate::services::transfer::{status_label, TransferCenter, TransferDirection, TransferStatus};
use crate::ui::root::Root;

/// 底部面板标签页定义。
const TABS: [&str; 4] = ["终端", "任务进度", "操作事件", "错误信息"];

/// 各占位标签页说明（任务进度已有真实内容）。
const TAB_PLACEHOLDERS: [&str; 4] = [
    "ADB 终端将在第六阶段实现：选择设备、执行自定义命令、实时显示输出。",
    "",
    "操作事件将记录设备连接/断开、安装、传输等关键事件（随各阶段功能接入）。",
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
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let collapse_root = root.clone();
    let tab_root = root.clone();
    let resize_root = root;

    let active_count = transfers.read(cx).active_count();
    let tab_titles: Vec<String> = TABS
        .iter()
        .enumerate()
        .map(|(ix, label)| {
            if ix == 1 && active_count > 0 {
                format!("{label}（{active_count}）")
            } else {
                (*label).to_string()
            }
        })
        .collect();

    let tab_bar = TabBar::new("bottom-panel-tabs")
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
                .xsmall()
                .icon(IconName::ChevronDown)
                .tooltip("收起面板")
                .on_click(move |_, _, cx| {
                    let _ = collapse_root.update(cx, |r, cx| r.toggle_bottom_panel(cx));
                }),
        );

    // 标签页内容
    let body: gpui::AnyElement = match selected.min(TAB_PLACEHOLDERS.len() - 1) {
        1 => render_task_list(transfers, cx).into_any_element(),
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

    v_flex()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .border_t_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .child(resize_bar)
        .child(tab_bar)
        .child(div().flex_1().min_h_0().w_full().overflow_y_scrollbar().child(body))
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
                        .xsmall()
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
                        .child(Icon::new(dir_icon).xsmall().text_color(status_color))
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
                        .when(running, |this| {
                            this.child(
                                Button::new(SharedStringId::cancel(task_id))
                                    .ghost()
                                    .xsmall()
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
                                    .xsmall()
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
                // 运行中显示进度条
                .when(running, |this| {
                    this.child(
                        Progress::new(SharedStringId::progress(task_id))
                            .value(progress.unwrap_or(0.0))
                            .xsmall(),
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
