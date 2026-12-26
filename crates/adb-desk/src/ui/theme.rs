// 主题切换封装：把配置中的 ThemeModeChoice 应用到 gpui-component 的全局 Theme，
// 并叠加 ADB Desk 自己的视觉调整（返工 G3：夜间柔化；D-061：XP Luna 自定义主题）。
//
// 标题栏说明（返工 G3 实测结论）：Windows 原生标题栏不跟随应用内主题
// （gpui 的 App::set_window_appearance 在非 macOS 是 no-op；DWM 的
// IMMERSIVE_DARK_MODE 属性设置返回成功但对 gpui 窗口不生效，实测白条依旧）。
// 解法与 Argus 同款：main.rs 用 TitleBar::window_options()
// （appears_transparent=true）隐藏原生标题栏，工具栏由组件库 TitleBar
// 自绘（title_bar.rs 包装），深浅色自然跟随主题，窗口控制按钮/拖拽/
// 边缘缩放由组件与 gpui 内建处理。
use std::rc::Rc;

use gpui::{
    App, BoxShadow, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, hsla,
    linear_color_stop, linear_gradient, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::label::Label;
use gpui_kit::component::theme::{Theme, ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::ThemeModeChoice;

/// 内嵌的 Windows XP Luna 主题配置（gpui-component ThemeSet JSON，D-061）。
const XP_LUNA_THEME_JSON: &str = include_str!("themes/xp_luna.json");

/// XP 主题名称（与 xp_luna.json 的 ThemeConfig.name 保持一致）。
const XP_THEME_NAME: &str = "XP 经典";

/// XP 按钮底部 1px 阴影描边（`#ACA899`，模拟物理凸起按键；inset 负 Y 落在底边）。
fn xp_button_bottom_shadow() -> BoxShadow {
    BoxShadow::new(px(0.), px(-1.), rgb(0xACA899).into()).inset()
}

/// 当前生效的是否为 XP 经典主题（页面局部 XP 皮肤用，如卡片/工具栏）。
pub fn is_xp_active(cx: &App) -> bool {
    Theme::global(cx).light_theme.name.as_ref() == XP_THEME_NAME
}

/// XP 经典工具栏按钮（普通按钮质感，精修版 D-061）：
/// 深蓝灰边框 `#003C74`、乳白→浅米黄微渐变 `#FFFFFF → #E3DFCE`，
/// hover 琥珀橙高光描边 `#F8B330`；仅用于 XP 主题下需要精修的业务按钮
/// （不改组件库 Button，避免重复 hover 样式冲突）。
pub fn xp_button(
    id: &'static str,
    icon: IconName,
    label: impl Into<SharedString>,
    tip: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip = SharedString::from(tip);
    let label = label.into();
    div()
        .id(id)
        .h(px(24.))
        .px(px(8.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0x003C74))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0xFFFFFF), 0.0),
            linear_color_stop(rgb(0xE3DFCE), 1.0),
        ))
        .shadow(vec![xp_button_bottom_shadow()])
        .text_color(rgb(0x111111))
        .opacity(if disabled { 0.55 } else { 1.0 })
        .when(!disabled, |this| {
            this.hover(|s| {
                s.border_color(rgb(0xF8B330)).bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xFFFDF5), 0.0),
                    linear_color_stop(rgb(0xF3EDD8), 1.0),
                ))
            })
            .cursor_pointer()
            .on_click(on_click)
        })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(
            gpui_kit::component::h_flex()
                .gap_1()
                .items_center()
                .child(Icon::new(icon).small().text_color(rgb(0x111111)))
                .child(Label::new(label).text_xs().text_color(rgb(0x111111))),
        )
}

/// XP 主题下统一美化输入框（内凹控件质感，D-061 视觉精修）：
/// 深蓝灰边框 `#7F9DB9`、纯白底 `#FFFFFF`、2px 圆角、左右 8px 内边距、
/// 高度下限 27px。非 XP 主题原样返回，不影响浅色/深色外观。
pub fn xp_input(input: Input, cx: &App) -> Input {
    xp_input_with(input, is_xp_active(cx))
}

/// 同 `xp_input`，但接收预先计算的 XP 激活状态——用于 AlertDialog 等
/// 需要 `'static` 闭包的场景（闭包内无法再借用 `cx`）。
pub fn xp_input_with(input: Input, xp: bool) -> Input {
    if !xp {
        return input;
    }
    input
        .bg(rgb(0xFFFFFF))
        .border_1()
        .border_color(rgb(0x7F9DB9))
        .rounded(px(2.))
        // 模拟 XP 经典文本框下陷内阴影：顶/左极细暗影（inset，不占布局）。
        .shadow(vec![BoxShadow::new(
            px(1.),
            px(1.),
            hsla(0.58, 0.28, 0.28, 0.28),
        )
        .blur_radius(px(1.5))
        .inset()])
        .px(px(8.))
        .min_h(px(27.))
}

/// XP 主题下可自定义前景色（如暗砖红危险文字）的普通按钮：
/// 与 `xp_button` 同一套乳白微渐变 + `#003C74` 边框 + hover 琥珀橙描边，
/// 仅图标/文字颜色由 `fg` 指定；支持禁用态与可选 tooltip。
pub fn xp_tinted_button(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    label: impl Into<SharedString>,
    fg: gpui::Rgba,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label = label.into();
    div()
        .id(id)
        .h(px(24.))
        .px(px(8.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0x003C74))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0xFFFFFF), 0.0),
            linear_color_stop(rgb(0xE3DFCE), 1.0),
        ))
        .shadow(vec![xp_button_bottom_shadow()])
        .opacity(if disabled { 0.55 } else { 1.0 })
        .when(!disabled, |this| {
            this.hover(|s| {
                s.border_color(rgb(0xF8B330)).bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xFFFDF5), 0.0),
                    linear_color_stop(rgb(0xF3EDD8), 1.0),
                ))
            })
            .cursor_pointer()
            .on_click(on_click)
        })
        .when_some(tooltip, |this, tip| {
            this.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        })
        .child(
            gpui_kit::component::h_flex()
                .gap_1()
                .items_center()
                .child(Icon::new(icon).small().text_color(fg))
                .child(Label::new(label).text_xs().text_color(fg)),
        )
}

/// 同 `xp_tinted_button`，但为常规尺寸（32px 高、text_sm），用于快捷操作页
/// 与默认尺寸 `Button` 并排的按钮，保持行内高度一致。
pub fn xp_tinted_button_md(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    label: impl Into<SharedString>,
    fg: gpui::Rgba,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label = label.into();
    div()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0x003C74))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0xFFFFFF), 0.0),
            linear_color_stop(rgb(0xE3DFCE), 1.0),
        ))
        .shadow(vec![xp_button_bottom_shadow()])
        .opacity(if disabled { 0.55 } else { 1.0 })
        .when(!disabled, |this| {
            this.hover(|s| {
                s.border_color(rgb(0xF8B330)).bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xFFFDF5), 0.0),
                    linear_color_stop(rgb(0xF3EDD8), 1.0),
                ))
            })
            .cursor_pointer()
            .on_click(on_click)
        })
        .when_some(tooltip, |this, tip| {
            this.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        })
        .child(
            gpui_kit::component::h_flex()
                .gap_1()
                .items_center()
                .child(Icon::new(icon).small().text_color(fg))
                .child(Label::new(label).text_sm().text_color(fg)),
        )
}

/// 把配置枚举转换为组件库主题模式。
/// System 模式跟随窗口外观；无窗口上下文（如启动阶段）时回退为浅色。
/// XP Luna 主题基于浅色模式 + 自定义 ThemeConfig 实现，故映射为 Light。
pub fn to_theme_mode(choice: ThemeModeChoice, window: Option<&Window>) -> ThemeMode {
    match choice {
        ThemeModeChoice::Dark => ThemeMode::Dark,
        ThemeModeChoice::Light | ThemeModeChoice::XpLuna => ThemeMode::Light,
        ThemeModeChoice::System => match window {
            Some(w) => ThemeMode::from(w.appearance()),
            None => ThemeMode::Light,
        },
    }
}

/// 解析内嵌 XP 主题配置；解析失败返回中文错误（启动/切换时记录日志并退回默认浅色）。
fn xp_luna_theme_config() -> Result<Rc<ThemeConfig>, String> {
    let set: ThemeSet = serde_json::from_str(XP_LUNA_THEME_JSON)
        .map_err(|err| format!("内置 XP 主题配置解析失败：{err}"))?;
    let mut config = set
        .themes
        .into_iter()
        .next()
        .ok_or_else(|| "内置 XP 主题配置缺少主题条目".to_string())?;
    // Windows 优先使用 XP 经典 Tahoma 字体（缺失时由 GPUI/系统回退中文宋体）；
    // macOS/Linux 不设，走系统默认字体近似（不内置版权字体，D-061）。
    #[cfg(target_os = "windows")]
    {
        config.font_family = Some("Tahoma".into());
    }
    Ok(Rc::new(config))
}

/// 应用主题。window 传 None 时按浅色处理（仅启动阶段使用）。
///
/// D-061 状态还原：`Theme::apply_config` 会把 XP 配置写入 `theme.light_theme`，
/// 所以每次切换前先把 live 的 `light_theme`/`dark_theme` 重置为注册表默认值，
/// 再执行 `Theme::change`，避免 XP 的自定义 token 污染浅色/深色/跟随系统。
pub fn apply_theme(choice: ThemeModeChoice, window: Option<&mut Window>, cx: &mut App) {
    let xp_config = if choice.is_xp() {
        match xp_luna_theme_config() {
            Ok(config) => Some(config),
            Err(err) => {
                tracing::error!("{err}，已回退默认浅色主题");
                None
            }
        }
    } else {
        None
    };
    let default_light = ThemeRegistry::global(cx).default_light_theme().clone();
    let default_dark = ThemeRegistry::global(cx).default_dark_theme().clone();
    Theme::update(cx, |theme| {
        theme.light_theme = default_light;
        theme.dark_theme = default_dark;
    });

    let mode = to_theme_mode(choice, window.as_deref());
    // Theme::change 会用注册主题覆盖全部颜色/圆角/字体，自定义编辑必须在其后单独 update。
    Theme::change(mode, window, cx);
    match xp_config {
        Some(config) => {
            Theme::update(cx, |theme| theme.apply_config(&config));
            // XP 经典天蓝立体滚动条：常驻显示（不做 Windows 自动隐藏），
            // 宽度 14px（轨道）/ 10px（滑块）+ inset 2px，圆角 2px。
            Theme::set_scrollbar_mode(gpui_kit::base::ScrollbarMode::Always, cx);
            apply_xp_scrollbar_metrics(cx);
        }
        None => {
            soften_dark_mode(cx);
            // 还原平台默认滚动条模式（避免 XP 常驻设置污染其他主题）。
            Theme::sync_scrollbar_appearance(cx);
        }
    }
}

/// XP 滚动条尺寸/圆角微调（ThemeConfig 仅支持 scrollbar 三种颜色，宽度/圆角/
/// 常驻显示需写入 Base 主题滚动条样式；须在 Theme::set_scrollbar_mode 之后调用，
/// 因为组件库 sync_base 会用 Theme 字段重建 Base 投影）。
fn apply_xp_scrollbar_metrics(cx: &mut App) {
    let styles = gpui_kit::base::Theme::global(cx)
        .scrollbar
        .styles()
        .clone()
        .track(|s| s.width(px(14.)))
        .track_hover(|s| s.width(px(14.)))
        .track_active(|s| s.width(px(14.)))
        .thumb(|s| s.width(px(10.)).inset(px(2.)).radius(px(2.)))
        .thumb_hover(|s| s.width(px(10.)).inset(px(2.)).radius(px(2.)))
        .thumb_active(|s| s.width(px(10.)).inset(px(2.)).radius(px(2.)));
    let scrollbar = gpui_kit::base::ScrollbarTheme::new()
        .with_mode(gpui_kit::base::ScrollbarMode::Always)
        .with_styles(styles);
    gpui_kit::base::Theme::global_mut(cx).scrollbar = scrollbar;
}

/// 夜间模式柔化（返工 G3：用户反馈"黑底白字亮瞎眼"）。
///
/// 默认深色主题是 neutral-950（#0a0a0a）纯黑底 + neutral-50（#fafafa）
/// 纯白字，对比度接近 20:1，长时间注视刺眼。参考 Argus/VS Code 暗色调
/// 的做法：底色抬到深灰（#1b1d21，带一点冷色调避免死黑）、正文降到
/// 柔和灰白（#d6dae0）、次级文字与边框相应调亮，把对比度收敛到
/// 舒适区间（正文约 11:1，仍远高于 WCAG AA 的 4.5:1，可读性无损）。
/// 浅色/XP 模式不动。
fn soften_dark_mode(cx: &mut App) {
    let is_dark = Theme::global(cx).mode.is_dark();
    if !is_dark {
        return;
    }
    Theme::update(cx, |theme| {
        let c = &mut theme.colors;
        // 底色：深冷灰（非纯黑）
        let bg = hsla(0.6, 0.06, 0.12, 1.0); // ≈ #1b1d21
        c.background = bg;
        c.title_bar = hsla(0.6, 0.06, 0.14, 1.0);
        c.sidebar = hsla(0.6, 0.06, 0.135, 1.0);
        c.popover = hsla(0.6, 0.06, 0.15, 1.0);
        c.tab_bar = hsla(0.6, 0.06, 0.135, 1.0);
        c.status_bar = hsla(0.6, 0.06, 0.135, 1.0);
        c.table = bg;
        c.list = bg;
        c.group_box = bg;
        c.input = hsla(0.6, 0.05, 0.17, 1.0);
        // 正文：柔和灰白（非纯白）
        c.foreground = hsla(0.6, 0.06, 0.84, 1.0); // ≈ #d6dae0
        c.popover_foreground = c.foreground;
        c.group_box_foreground = c.foreground;
        c.sidebar_foreground = c.foreground;
        c.table_head_foreground = c.foreground;
        // 次级文字与边框：微提亮，保持层次
        c.muted_foreground = hsla(0.6, 0.04, 0.62, 1.0);
        c.muted = hsla(0.6, 0.05, 0.18, 1.0);
        c.border = hsla(0.6, 0.05, 0.24, 1.0);
        c.drag_border = hsla(0.6, 0.05, 0.3, 1.0);
        c.title_bar_border = c.border;
        c.sidebar_border = c.border;
        c.status_bar_border = c.border;
        // 交互态：悬停/选中在柔和底色上仍清晰
        c.list_hover = hsla(0.6, 0.05, 0.19, 1.0);
        c.list_active = hsla(0.58, 0.28, 0.28, 1.0);
        c.table_hover = c.list_hover;
        c.table_active = c.list_active;
        c.sidebar_accent = hsla(0.6, 0.05, 0.2, 1.0);
        c.accent = hsla(0.6, 0.05, 0.2, 1.0);
        c.accent_foreground = c.foreground;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn XP主题配置可解析且关键色值与圆角符合规范() {
        let config = xp_luna_theme_config().expect("内置 XP 主题 JSON 必须可解析");
        assert_eq!(config.name.as_ref(), "XP 经典");
        assert_eq!(config.mode, ThemeMode::Light);
        assert_eq!(config.radius, Some(3));
        assert_eq!(config.radius_lg, Some(4));
        assert_eq!(config.window_radius, Some(0));
        let c = &config.colors;
        assert_eq!(c.background.as_deref(), Some("#ECE9D8"));
        assert_eq!(c.popover.as_deref(), Some("#F6F4EA"));
        assert_eq!(c.border.as_deref(), Some("#ACA899"));
        assert_eq!(c.input.as_deref(), Some("#7F9DB9"));
        assert_eq!(c.list.as_deref(), Some("#FCFBF7"));
        assert_eq!(c.table.as_deref(), Some("#FCFBF7"));
        assert_eq!(c.list_active.as_deref(), Some("#316AC5"));
        assert_eq!(c.table_active.as_deref(), Some("#316AC5"));
        assert_eq!(c.accent.as_deref(), Some("#316AC5"));
        assert_eq!(c.accent_foreground.as_deref(), Some("#FFFFFF"));
        assert_eq!(c.sidebar.as_deref(), Some("#D6DFF7"));
        assert_eq!(c.sidebar_foreground.as_deref(), Some("#0B3385"));
        assert_eq!(c.sidebar_accent.as_deref(), Some("#316AC5"));
        assert_eq!(c.sidebar_accent_foreground.as_deref(), Some("#FFFFFF"));
        assert_eq!(c.selection.as_deref(), Some("#316AC5"));
        assert_eq!(c.scrollbar.as_deref(), Some("#EAE8DC"));
        assert_eq!(c.scrollbar_thumb.as_deref(), Some("#A6C4F5"));
        assert_eq!(c.scrollbar_thumb_hover.as_deref(), Some("#7AA6EC"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn 主题模式映射与XP循环顺序() {
        assert_eq!(
            to_theme_mode(ThemeModeChoice::XpLuna, None),
            ThemeMode::Light
        );
        assert_eq!(to_theme_mode(ThemeModeChoice::Dark, None), ThemeMode::Dark);
        assert_eq!(to_theme_mode(ThemeModeChoice::Light, None), ThemeMode::Light);
        assert_eq!(
            to_theme_mode(ThemeModeChoice::System, None),
            ThemeMode::Light
        );
        assert_eq!(ThemeModeChoice::Light.next(), ThemeModeChoice::Dark);
        assert_eq!(ThemeModeChoice::Dark.next(), ThemeModeChoice::System);
        assert_eq!(ThemeModeChoice::System.next(), ThemeModeChoice::XpLuna);
        assert_eq!(ThemeModeChoice::XpLuna.next(), ThemeModeChoice::Light);
        assert_eq!(ThemeModeChoice::XpLuna.label(), "XP 经典");
        assert!(ThemeModeChoice::XpLuna.is_xp());
    }
}
