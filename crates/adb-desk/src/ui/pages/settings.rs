// 设置页（第一阶段）：主题切换与后台任务演示。
// 后续阶段将扩展 ADB 路径管理、Logcat 缓存容量等配置项。
use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, WeakEntity};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};

use crate::ui::root::Root;

/// 渲染设置页。demo_state 来自 Root，展示后台任务状态。
pub fn render(root: WeakEntity<Root>, demo_state: &str, cx: &App) -> AnyElement {
    let theme_root = root.clone();
    let demo_root = root;
    let border = cx.theme().border;

    v_flex()
        .size_full()
        .p_6()
        .gap_4()
        .overflow_y_scrollbar()
        .child(Label::new("设置").text_xl().font_semibold())
        // 外观设置：主题循环切换
        .child(section(
            "外观",
            border,
            h_flex()
                .gap_3()
                .items_center()
                .child(Label::new("主题模式：").text_sm())
                .child(
                    Button::new("cycle-theme")
                        .small()
                        .outline()
                        .icon(IconName::SunMoon)
                        .label("切换主题")
                        .tooltip("浅色 → 深色 → 跟随系统 循环切换")
                        .on_click(move |_, window, cx| {
                            let _ = theme_root.update(cx, |r, cx| r.cycle_theme(window, cx));
                        }),
                ),
        ))
        // 后台任务演示：验证耗时任务不阻塞 UI（第一阶段任务 1.15）
        .child(section(
            "后台任务演示",
            border,
            v_flex()
                .gap_3()
                .child(
                    Label::new("点击下方按钮启动一个 3 秒后台任务。任务运行期间界面保持响应，可继续切换页面、折叠面板。")
                        .text_sm(),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Button::new("run-demo-task")
                                .small()
                                .primary()
                                .icon(IconName::Play)
                                .label("启动后台任务")
                                .on_click(move |_, window, cx| {
                                    let _ = demo_root.update(cx, |r, cx| r.run_demo_task(window, cx));
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Label::new("状态：").text_sm())
                                .child(Label::new(demo_state.to_string()).text_sm().font_medium()),
                        ),
                ),
        ))
        // ADB 设置占位说明
        .child(section(
            "ADB",
            border,
            Label::new("ADB 路径检测与管理将在第二阶段实现。").text_sm(),
        ))
        .into_any_element()
}

/// 设置分组卡片：标题 + 内容。
fn section(title: &str, border: gpui::Hsla, content: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_3()
        .p_4()
        .w_full()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .child(Label::new(title).font_semibold())
        .child(content)
}
