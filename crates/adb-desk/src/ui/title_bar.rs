// 顶部工具栏：应用名称、面板开关、设备选择（占位）、连接状态、刷新、主题切换、设置入口。
// 第一阶段无真实设备能力，设备区域显示"未连接设备"。
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, WeakEntity, div, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
};

use crate::config::ThemeModeChoice;
use crate::ui::pages::ModulePage;
use crate::ui::root::Root;

/// 渲染顶部工具栏。回调通过 WeakEntity<Root> 修改全局状态。
pub fn render(
    root: WeakEntity<Root>,
    theme_mode: ThemeModeChoice,
    sidebar_collapsed: bool,
    bottom_panel_open: bool,
    cx: &mut Context<Root>,
) -> impl IntoElement {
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
        // 设备选择（占位）：第二阶段接入 DeviceService
        .child(
            Button::new("device-selector")
                .small()
                .outline()
                .icon(IconName::Smartphone)
                .label("未连接设备")
                .tooltip("设备选择（第二阶段实现）")
                .on_click(move |_, window, cx| {
                    window.push_notification(
                        Notification::info("设备管理将在第二阶段实现，当前为占位入口"),
                        cx,
                    );
                    let _ = &device_root;
                }),
        )
        // 连接状态指示
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(div().size_2().rounded_full().bg(muted_fg))
                .child(Label::new("未连接").text_xs().text_color(muted_fg)),
        )
        // 右侧弹性占位
        .child(div().flex_1())
        // 刷新设备（占位）
        .child(
            Button::new("refresh-devices")
                .small()
                .ghost()
                .icon(IconName::RefreshCw)
                .tooltip("刷新设备列表（第二阶段实现）")
                .on_click(move |_, window, cx| {
                    window.push_notification(Notification::info("刷新设备将在第二阶段实现"), cx);
                    let _ = &refresh_root;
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
                .on_click(move |_, _, cx| {
                    let _ = settings_root.update(cx, |root, cx| {
                        root.set_module(ModulePage::Settings, cx);
                    });
                }),
        )
}
