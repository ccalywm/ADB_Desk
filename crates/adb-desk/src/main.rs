// ADB Desk 入口：初始化应用、加载配置、恢复主题并打开主窗口。
// Release 构建隐藏控制台窗口；Debug 保留以便查看日志输出。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod config;
mod domain;
mod infra;
mod services;
mod ui;

use config::AppConfig;
use gpui::{
    actions, AppContext as _, Bounds, Menu, MenuItem, OsAction, TaskExt as _, WindowBounds,
    WindowOptions, point, px, size,
};
use ui::root::Root;

// macOS 应用菜单所需的标准动作（返工 M4：gpui_kit 不设默认菜单，
// macOS 应用没有主菜单时菜单栏异常——苹果图标不可点、应用不进菜单栏，
// 用户实测复现。Windows/Linux 下 set_menus 无视觉效果，注册无害）。
// gpui-pre 不内置 Hide/Quit/Cut 等 Zed actions（那些属 zed_actions crate），
// 故本项目自定义；os_action 字段负责 macOS 系统级剪贴板接线。
actions!(adb_desk, [Quit, Hide, HideOthers, ShowAll]);
actions!(adb_desk_edit, [Cut, Copy, Paste, SelectAll]);

/// 构建应用主菜单（macOS 菜单栏；其他平台无效果）。
/// Edit 菜单用 OsAction 直连系统剪贴板（输入框 Cut/Copy/Paste/SelectAll）。
fn app_menus() -> Vec<Menu> {
    vec![
        Menu::new("ADB Desk").items([
            MenuItem::os_submenu("Services", gpui::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide ADB Desk", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit ADB Desk", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
    ]
}

/// Windows 11：明确请求 DWM 为顶层窗口启用原生圆角（DWMWA_WINDOW_CORNER_PREFERENCE
/// = 33, DWMWCP_ROUND = 2）。gpui 本身未设置该属性，Win11 默认对带 WS_THICKFRAME
/// 的窗口圆角裁切，但 DirectComposition 无重定向位图下需显式声明以确保平滑圆角；
/// Win10 及以下忽略该属性无副作用。不引入 windows 依赖，直接 FFI 调 dwmapi。
#[cfg(target_os = "windows")]
fn enable_dwm_rounded_corners(window: &gpui::Window) {
    use raw_window_handle::RawWindowHandle;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attr: u32,
            pv: *const core::ffi::c_void,
            cb: u32,
        ) -> i32;
    }
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
        let hwnd = win32.hwnd.get();
        let preference: u32 = 2; // DWMWCP_ROUND
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                33, // DWMWA_WINDOW_CORNER_PREFERENCE
                (&preference as *const u32).cast::<core::ffi::c_void>(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        if result != 0 {
            tracing::debug!("设置 DWM 窗口圆角失败（系统可能低于 Win11）：HRESULT={result}");
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn enable_dwm_rounded_corners(_window: &gpui::Window) {}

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

    // rustls 加密后端（ring）全局安装一次（D-031/D-032）：
    // ureq（API 调试 HTTPS）与网络监控 MITM 代理都用 rustls-no-provider，
    // 必须先装默认 provider 才能构建 TLS 配置。放在启动最前，保证任何服务
    // （含 CertAuthority 动态签发叶子证书）构造时 provider 已就绪，
    // 不依赖服务创建顺序。ring 的 default_provider 因无后量子算法被标记
    // deprecated，功能正常，与项目 rustls 0.23 + ring 选型一致。
    #[allow(deprecated)]
    if let Err(err) =
        rustls::crypto::CryptoProvider::install_default(rustls::crypto::ring::default_provider())
    {
        tracing::warn!("安装 rustls ring 后端失败（可能已安装）：{err:?}");
    }

    // AllAssets 嵌入完整 Lucide 图标目录（1830 个）；默认 Assets 只含组件库
    // 内置的 106 个图标，不够本项目导航使用。
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            // 必须先于任何组件使用之前初始化。
            gpui_kit::init(cx);

            // macOS 主菜单（返工 M4）：App 菜单动作走全局 action 监听；
            // Edit 菜单的 os_action（Cut/Copy/Paste/SelectAll）由 macOS
            // 系统响应链直接处理，无需注册。Windows/Linux 无菜单效果。
            cx.on_action(|_: &Quit, cx: &mut gpui::App| cx.quit());
            cx.on_action(|_: &Hide, cx: &mut gpui::App| cx.hide());
            cx.on_action(|_: &HideOthers, cx: &mut gpui::App| cx.hide_other_apps());
            cx.on_action(|_: &ShowAll, cx: &mut gpui::App| cx.unhide_other_apps());
            cx.set_menus(app_menus());

            // 启动时加载配置并恢复主题（System 模式无窗口上下文，先按浅色显示，
            // 窗口创建后外观会自动跟随系统）。
            let config = AppConfig::load();
            // D-061：统一走 ui::theme::apply_theme（支持 XP 经典自定义 ThemeConfig）；
            // System 无窗口上下文回退浅色，窗口创建后由 Root 渲染前再次应用。
            ui::theme::apply_theme(config.theme_mode, None, cx);

            // 主窗口：优先使用上次保存的位置尺寸，否则居中 1280x800。
            let bounds = config
                .window_bounds
                .map(|b| Bounds::new(point(px(b.x), px(b.y)), size(px(b.width), px(b.height))))
                .unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(800.)), cx));

            // 隐藏 Windows 原生标题栏（返工 G3：原生白条不跟随应用主题，
            // 深色模式下刺眼；gpui 的 DirectComposition 渲染使 DWM 深色属性
            // 无效，实测设置返回成功但标题栏仍白）。改用组件库 TitleBar 自绘
            // 方案（Argus 同款）：title_bar_options 的 appears_transparent
            // 隐藏原生条，Root::render 里用 TitleBar 包装工具栏，
            // 窗口控制按钮/拖拽移动/边缘缩放由组件与 gpui 内建处理。
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..gpui_kit::component::TitleBar::window_options()
            };

            // 主题模式先拷出（ThemeModeChoice 是 Copy），config 整体 move 进闭包
            let startup_theme = config.theme_mode;
            gpui_kit::open_window(options, cx, move |window, cx| {
                // 窗口已创建：请求系统原生圆角裁切（Win11）后再挂 Root。
                enable_dwm_rounded_corners(window);
                let root = cx.new(|cx| Root::new(config, window, cx));
                // 窗口已创建：应用主题（含夜间柔化 + 原生标题栏深浅色同步）。
                // 启动前的 Theme::change 在 HWND 创建前调用，柔化能生效但
                // 标题栏同步无效，故此处用真实 window 再走一次完整 apply_theme。
                ui::theme::apply_theme(startup_theme, Some(window), cx);
                // 窗口关闭前同步保存位置与布局（返回 true 允许关闭）。
                // 不能用 on_app_quit：窗口关闭先释放 Root，回调永远不触发（实测，KI-006）。
                let weak_root = root.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let _ = weak_root.update(cx, |root, cx| root.save_on_close(window, cx));
                    true
                });
                root
            })
            .detach_and_log_err(cx);
        });
}
