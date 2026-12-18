// 顶部工具栏：应用名称、面板开关、设备下拉选择器与连接状态、刷新、主题切换、设置入口。
// 设备选择器为全局设备切换入口（文件管理/Logcat 等模块共用当前设备）。
// 返工 G3：整个工具栏由组件库 TitleBar 包裹（自绘标题栏，替代 Windows 原生白条；
// 窗口控制按钮/拖拽移动由 TitleBar 内建，配合 main.rs 的 TitleBar::window_options）。
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, div, hsla, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, TitleBar, h_flex,
};

use crate::config::ThemeModeChoice;
use crate::domain::device::DeviceState;
use crate::ui::pages::PageContext;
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
    let has_abnormal = devices.iter().any(|d| {
        matches!(
            d.state,
            DeviceState::Unauthorized | DeviceState::Offline | DeviceState::Authorizing
        )
    });
    let tracking = service.is_tracking();
    let service_error = service.last_error().cloned();

    // 当前全局选中设备来自快照（渲染期禁止 read_with Root，KI-011）
    let selected_serial = ctx.snapshot.selected_device.clone();
    let selected_device = devices.iter().find(|d| Some(&d.serial) == selected_serial.as_ref());
    let (device_label, status_label, status_color) = match &selected_device {
        Some(device) => (
            device.display_name().to_string(),
            format!("{online_count} 台在线"),
            {
                let (h, s, l) = device.state.color_hsl();
                hsla(h, s, l, 1.0)
            }
        ),
        None => {
            if has_abnormal {
                (
                    "设备异常".to_string(),
                    "需要处理".to_string(),
                    hsla(0.09, 0.85, 0.5, 1.0),
                )
            } else if let Some(err) = service_error {
                (
                    "ADB 不可用".to_string(),
                    err.to_string(),
                    hsla(0.02, 0.75, 0.5, 1.0),
                )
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
            }
        }
    };

    // 设备下拉菜单项（构建闭包捕获设备快照，点击时切换全局设备）
    let menu_devices: Vec<(String, String, String, bool, bool)> = devices
        .iter()
        .map(|d| {
            (
                d.serial.clone(),
                d.display_name().to_string(),
                d.state.label(),
                matches!(d.state, DeviceState::Online),
                Some(d.serial.as_str()) == selected_serial.as_deref(),
            )
        })
        .collect();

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
    let refresh_root = root.clone();
    let refresh_service = ctx.device_service.clone();
    let theme_root = root.clone();
    let settings_root = root.clone();
    let menu_root = root.clone();
    let manage_root = root;

    let border = cx.theme().border;
    let muted_fg = cx.theme().muted_foreground;

    // 设备选择器：Button + dropdown_menu（PopupMenu 列出全部设备，当前设备打勾）。
    // 注意：dropdown_menu 闭包是 Fn（每次打开重新构建菜单），内部使用捕获变量必须 clone。
    let device_selector = Button::new("device-selector")
        .small()
        .outline()
        .icon(IconName::Smartphone)
        .label(device_label)
        .dropdown_caret(true)
        .tooltip("切换当前设备（对文件管理、Logcat 等模块全局生效）")
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(300.));
            if menu_devices.is_empty() {
                return menu
                    .item(PopupMenuItem::new("未检测到设备").disabled(true))
                    .item(
                        PopupMenuItem::new("设备管理…")
                            .icon(Icon::new(IconName::Settings))
                            .on_click({
                                let manage_root = manage_root.clone();
                                move |_, window, cx| {
                                    let _ = manage_root.update(cx, |r, cx| {
                                        r.set_module(crate::ui::pages::ModulePage::Devices, window, cx)
                                    });
                                }
                            }),
                    );
            }
            for (serial, name, state_label, online, selected) in &menu_devices {
                let root = menu_root.clone();
                let serial = serial.clone();
                let label = format!("{name} · {state_label}");
                let mut item = PopupMenuItem::new(label)
                    .checked(*selected)
                    .disabled(!*online)
                    .on_click(move |_, _, cx| {
                        let _ = root.update(cx, |r, cx| r.select_device(serial.clone(), cx));
                    });
                if !*online {
                    item = item.icon(Icon::new(IconName::CircleAlert));
                }
                menu = menu.item(item);
            }
            let manage_root = manage_root.clone();
            menu.separator().item(
                PopupMenuItem::new("设备管理…")
                    .icon(Icon::new(IconName::Settings))
                    .on_click(move |_, window, cx| {
                        let _ = manage_root.update(cx, |r, cx| {
                            r.set_module(crate::ui::pages::ModulePage::Devices, window, cx)
                        });
                    }),
            )
        });

    // 返工 G3：用组件库 TitleBar 自绘标题栏（隐藏 Windows 原生白条，
    // 深浅色随主题；最小化/最大化/关闭按钮与拖拽移动由组件内建）。
    // 组件固定高 34px，内部 bar 容器 flex_1 承载本工具栏（h_full 自适应）。
    TitleBar::new().child(
        h_flex()
            .w_full()
            .h_full()
            .px_3()
            .gap_3()
            .items_center()
            .flex_1()
            .min_w_0()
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
        // 设备下拉选择器（全局设备切换）
        .child(device_selector)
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
                    crate::services::operation_log::notify_info(window, cx, "正在刷新设备列表……");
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
                        root.set_module(crate::ui::pages::ModulePage::Settings, window, cx);
                    });
                }),
        ),
    )
}
