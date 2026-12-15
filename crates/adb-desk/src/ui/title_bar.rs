// 顶部工具栏：应用名称、面板开关、设备选择与真实连接状态、刷新、主题切换、设置入口。
// 第二阶段：设备区域接入 DeviceService 实时状态（track-devices 事件驱动）。
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, div, hsla, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
};

use crate::config::ThemeModeChoice;
use crate::domain::device::DeviceState;
use crate::ui::pages::{ModulePage, PageContext};
use crate::ui::root::Root;

/// 渲染顶部工具栏。回调通过 WeakEntity<Root> 修改全局状态。
pub fn render(
    ctx: &PageContext,
    theme_mode: ThemeModeChoice,
    sidebar_collapsed: bool,
    bottom_panel_open: bool,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let root = ctx.root.clone();

    // 从 DeviceService 读取实时设备状态（只读，事件到达时 Root 会收到 notify 重渲染）。
    let service = ctx.device_service.read(cx);
    let devices = service.devices();
    let online_count = devices
        .iter()
        .filter(|d| matches!(d.state, DeviceState::Online))
        .count();
    // 状态摘要：无设备 / N 台在线 / 存在异常设备（未授权、离线）
    let has_abnormal = devices.iter().any(|d| {
        matches!(
            d.state,
            DeviceState::Unauthorized | DeviceState::Offline | DeviceState::Authorizing
        )
    });
    let primary_device_name = devices
        .iter()
        .find(|d| matches!(d.state, DeviceState::Online))
        .map(|d| d.display_name().to_string());
    let tracking = service.is_tracking();
    let service_error = service.last_error().cloned();

    let (device_label, status_label, status_color) = if !devices.is_empty() && online_count > 0 {
        let name = primary_device_name.unwrap_or_default();
        let label = if devices.len() > 1 {
            format!("{name} 等 {} 台", devices.len())
        } else {
            name
        };
        (
            label,
            format!("{online_count} 台在线"),
            hsla(0.38, 0.72, 0.45, 1.0),
        )
    } else if has_abnormal {
        (
            "设备异常".to_string(),
            "需要处理".to_string(),
            hsla(0.09, 0.85, 0.5, 1.0),
        )
    } else if let Some(err) = service_error {
        ("ADB 不可用".to_string(), err.to_string(), hsla(0.02, 0.75, 0.5, 1.0))
    } else if tracking {
        (
            "未连接设备".to_string(),
            "监听中".to_string(),
            cx.theme().muted_foreground,
        )
    } else {
        (
            "未连接设备".to_string(),
            "未连接".to_string(),
            cx.theme().muted_foreground,
        )
    };

    // 主题按钮图标：深色显示太阳（点击切亮），浅色/跟随系统显示月亮。
    let theme_icon = match theme_mode {
        ThemeModeChoice::Dark => IconName::Sun,
        _ => IconName::Moon,
    };
    let theme_tip = match theme_mode {
        ThemeModeChoice::Light => "当前：浅色主题（点击切换）",
        ThemeModeChoice::Dark => "当前：深色主题（点击切换）",
        ThemeModeChoice::System => "当前：跟随系统（点击切换）",
    };

    let sidebar_root = root.clone();
    let panel_root = root.clone();
    let device_root = root.clone();
    let refresh_root = root.clone();
    let refresh_service = ctx.device_service.clone();
    let theme_root = root.clone();
    let settings_root = root;

    let border = cx.theme().border;
    let title_bar_bg = cx.theme().title_bar;
    let muted_fg = cx.theme().muted_foreground;

    h_flex()
        .w_full()
        .h(px(44.))
        .px_3()
        .gap_3()
        .flex_shrink_0()
        .bg(title_bar_bg)
        .border_b_1()
        .border_color(border)
        // 侧栏折叠开关
        .child(
            Button::new("toggle-sidebar")
                .small()
                .ghost()
                .icon(if sidebar_collapsed {
                    IconName::PanelLeftOpen
                } else {
                    IconName::PanelLeftClose
                })
                .tooltip(if sidebar_collapsed {
                    "展开侧栏"
                } else {
                    "折叠侧栏"
                })
                .on_click(move |_, _, cx| {
                    let _ = sidebar_root.update(cx, |r, cx| r.toggle_sidebar(cx));
                }),
        )
        // 应用名称
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(Icon::new(IconName::Blocks).small())
                .child(Label::new("ADB Desk").font_semibold()),
        )
        .child(div().w(px(1.)).h_5().bg(border))
        // 设备选择（点击进入设备管理页）
        .child(
            Button::new("device-selector")
                .small()
                .outline()
                .icon(IconName::Smartphone)
                .label(device_label)
                .tooltip("打开设备管理")
                .on_click(move |_, window, cx| {
                    let _ = device_root.update(cx, |r, cx| r.set_module(ModulePage::Devices, window, cx));
                }),
        )
        // 连接状态指示
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .min_w_0()
                .child(div().size_2().rounded_full().bg(status_color).flex_shrink_0())
                .child(
                    Label::new(status_label)
                        .text_xs()
                        .text_color(muted_fg)
                        .truncate(),
                ),
        )
        // 右侧弹性占位
        .child(div().flex_1())
        // 刷新设备
        .child(
            Button::new("refresh-devices")
                .small()
                .ghost()
                .icon(IconName::RefreshCw)
                .tooltip("刷新设备列表")
                .on_click(move |_, window, cx| {
                    let _ = refresh_root.update(cx, |_, cx| {
                        refresh_service.update(cx, |service, cx| service.refresh_once(cx));
                    });
                    window.push_notification(Notification::info("正在刷新设备列表……"), cx);
                }),
        )
        // 底部面板开关
        .child(
            Button::new("toggle-bottom-panel")
                .small()
                .ghost()
                .icon(if bottom_panel_open {
                    IconName::PanelBottomClose
                } else {
                    IconName::PanelBottomOpen
                })
                .tooltip(if bottom_panel_open {
                    "收起底部面板"
                } else {
                    "展开底部面板"
                })
                .on_click(move |_, _, cx| {
                    let _ = panel_root.update(cx, |r, cx| r.toggle_bottom_panel(cx));
                }),
        )
        // 主题切换
        .child(
            Button::new("toggle-theme")
                .small()
                .ghost()
                .icon(theme_icon)
                .tooltip(theme_tip)
                .on_click(move |_, window, cx| {
                    let _ = theme_root.update(cx, |root, cx| {
                        root.cycle_theme(window, cx);
                    });
                }),
        )
        // 设置入口
        .child(
            Button::new("open-settings")
                .small()
                .ghost()
                .icon(IconName::Settings)
                .tooltip("设置")
                .on_click(move |_, window, cx| {
                    let _ = settings_root.update(cx, |root, cx| {
                        root.set_module(ModulePage::Settings, window, cx);
                    });
                }),
        )
}
