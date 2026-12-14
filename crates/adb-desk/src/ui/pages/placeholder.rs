// 占位页面公共构建函数。所有占位页必须明确标注"未实现"，不得伪装成已完成功能。
use gpui::{AnyElement, Hsla, IntoElement as _, ParentElement as _, Styled as _, hsla};
use gpui_kit::assets::IconName;
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex, v_flex};

/// 渲染一个统一的占位页面。
///
/// - `title`：模块名称
/// - `stage`：计划实现阶段（如"第二阶段"）
/// - `features`：该模块规划的功能要点列表
pub fn placeholder(title: &str, stage: &str, features: &[&str]) -> AnyElement {
    // 警示徽标背景：琥珀色半透明，深浅主题下都可读。
    let badge_bg: Hsla = hsla(0.11, 0.85, 0.55, 0.18);

    v_flex()
        .size_full()
        .p_6()
        .gap_4()
        .child(Label::new(title).text_xl().font_semibold())
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(badge_bg)
                .child(Icon::new(IconName::Info).xsmall())
                .child(
                    Label::new(format!("占位页面 · 计划于{stage}实现 · 当前未实现任何真实功能"))
                        .text_sm(),
                ),
        )
        .child(Label::new("规划功能：").text_sm().font_medium())
        .child(
            v_flex().gap_2().children(features.iter().map(|f| {
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(Icon::new(IconName::CircleDot).xsmall().mt(gpui::px(3.)))
                    .child(Label::new(*f).text_sm())
            })),
        )
        .into_any_element()
}
