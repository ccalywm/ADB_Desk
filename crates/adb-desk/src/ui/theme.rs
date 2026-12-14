// 主题切换封装：把配置中的 ThemeModeChoice 应用到 gpui-component 的全局 Theme。
use gpui::{App, Window};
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
}
