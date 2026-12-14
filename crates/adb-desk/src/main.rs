// ADB Desk 入口：初始化应用、加载配置、恢复主题并打开主窗口。
// Release 构建隐藏控制台窗口；Debug 保留以便查看日志输出。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod config;
mod domain;
mod infra;
mod services;
mod ui;

use config::{AppConfig, ThemeModeChoice};
use gpui::{
    AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions, point, px,
    size,
};
use gpui_kit::component::theme::{Theme, ThemeMode};
use ui::root::Root;

fn main() {
    // 初始化 tracing：日志输出到 stderr（Debug 构建控制台可见），
    // 后续阶段按需接入文件日志。
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    tracing::info!("ADB Desk 启动");

    // AllAssets 嵌入完整 Lucide 图标目录（1830 个）；默认 Assets 只含组件库
    // 内置的 106 个图标，不够本项目导航使用。
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            // 必须先于任何组件使用之前初始化。
            gpui_kit::init(cx);

            // 启动时加载配置并恢复主题（System 模式无窗口上下文，先按浅色显示，
            // 窗口创建后外观会自动跟随系统）。
            let config = AppConfig::load();
            let mode = match config.theme_mode {
                ThemeModeChoice::Dark => ThemeMode::Dark,
                _ => ThemeMode::Light,
            };
            Theme::change(mode, None, cx);

            // 主窗口：优先使用上次保存的位置尺寸，否则居中 1280x800。
            let bounds = config
                .window_bounds
                .map(|b| Bounds::new(point(px(b.x), px(b.y)), size(px(b.width), px(b.height))))
                .unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(800.)), cx));

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ADB Desk".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                let root = cx.new(|cx| Root::new(config, cx));
                // 窗口关闭前同步保存位置与布局（返回 true 允许关闭）。
                // 不能用 on_app_quit：窗口关闭先释放 Root，回调永远不触发（实测，KI-006）。
                let weak_root = root.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let _ = weak_root.update(cx, |root, _| root.save_on_close(window));
                    true
                });
                root
            })
            .detach_and_log_err(cx);
        });
}
