// 底部可折叠面板：终端 / 任务进度 / 操作事件 / 错误信息 四个标签页。
// 第一阶段仅实现面板框架与标签切换，内容为占位说明；
// 真实终端在第六阶段（模块 F）实现，任务/事件流在对应功能阶段接入。
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, WeakEntity, div, px};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, v_flex};
use gpui_kit::assets::IconName;

use crate::ui::root::Root;

/// 底部面板标签页定义。
const TABS: [&str; 4] = ["终端", "任务进度", "操作事件", "错误信息"];

/// 每个标签页对应的占位说明。
const TAB_PLACEHOLDERS: [&str; 4] = [
    "ADB 终端将在第六阶段实现：选择设备、执行自定义命令、实时显示输出。",
    "任务进度面板将在文件传输（第三阶段）、APK 安装（第五阶段）等功能接入后显示真实任务。",
    "操作事件将记录设备连接/断开、安装、传输等关键事件（随各阶段功能接入）。",
    "错误信息将集中展示后台任务的错误输出（随各阶段功能接入）。",
];

/// 渲染底部面板。selected 为当前标签页索引。
pub fn render(selected: usize, root: WeakEntity<Root>, cx: &mut Context<Root>) -> impl IntoElement {
    let collapse_root = root.clone();
    let tab_root = root;

    let tab_bar = TabBar::new("bottom-panel-tabs")
        .selected_index(selected)
        .children(TABS.iter().enumerate().map(|(ix, label)| {
            let root = tab_root.clone();
            Tab::new().label(*label).on_click(move |_, _, cx| {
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

    v_flex()
        .w_full()
        .h(px(220.))
        .flex_shrink_0()
        .border_t_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .child(tab_bar)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_4()
                .overflow_y_scrollbar()
                .child(
                    Label::new(TAB_PLACEHOLDERS[selected.min(TAB_PLACEHOLDERS.len() - 1)])
                        .text_sm(),
                ),
        )
}
