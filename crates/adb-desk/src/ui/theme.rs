// 主题切换封装：把配置中的 ThemeModeChoice 应用到 gpui-component 的全局 Theme，
// 并叠加 ADB Desk 自己的视觉调整（返工 G3：夜间柔化，不引入第三方主题库）。
//
// 标题栏说明（返工 G3 实测结论）：Windows 原生标题栏不跟随应用内主题
// （gpui 的 App::set_window_appearance 在非 macOS 是 no-op；DWM 的
// IMMERSIVE_DARK_MODE 属性设置返回成功但对 gpui 窗口不生效，实测白条依旧）。
// 解法与 Argus 同款：main.rs 用 TitleBar::window_options()
// （appears_transparent=true）隐藏原生标题栏，工具栏由组件库 TitleBar
// 自绘（title_bar.rs 包装），深浅色自然跟随主题，窗口控制按钮/拖拽/
// 边缘缩放由组件与 gpui 内建处理。
use gpui::{App, Window, hsla};
use gpui_kit::component::theme::{Theme, ThemeMode};

use crate::config::ThemeModeChoice;

/// 把配置枚举转换为组件库主题模式。
/// System 模式跟随窗口外观；无窗口上下文（如启动阶段）时回退为浅色。
pub fn to_theme_mode(choice: ThemeModeChoice, window: Option<&Window>) -> ThemeMode {
    match choice {
        ThemeModeChoice::Dark => ThemeMode::Dark,
        ThemeModeChoice::Light => ThemeMode::Light,
        ThemeModeChoice::System => match window {
            Some(w) => ThemeMode::from(w.appearance()),
            None => ThemeMode::Light,
        },
    }
}

/// 应用主题。window 传 None 时按浅色处理（仅启动阶段使用）。
pub fn apply_theme(choice: ThemeModeChoice, window: Option<&mut Window>, cx: &mut App) {
    let mode = to_theme_mode(choice, window.as_deref());
    Theme::change(mode, window, cx);
    // Theme::change 会用注册主题覆盖全部颜色，柔化必须在其后单独 update
    // （组件库文档明确要求分两步编辑）。
    soften_dark_mode(cx);
}

/// 夜间模式柔化（返工 G3：用户反馈"黑底白字亮瞎眼"）。
///
/// 默认深色主题是 neutral-950（#0a0a0a）纯黑底 + neutral-50（#fafafa）
/// 纯白字，对比度接近 20:1，长时间注视刺眼。参考 Argus/VS Code 暗色调
/// 的做法：底色抬到深灰（#1b1d21，带一点冷色调避免死黑）、正文降到
/// 柔和灰白（#d6dae0）、次级文字与边框相应调亮，把对比度收敛到
/// 舒适区间（正文约 11:1，仍远高于 WCAG AA 的 4.5:1，可读性无损）。
/// 浅色模式不动（用户未反馈刺眼，改白底反而影响观感）。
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
