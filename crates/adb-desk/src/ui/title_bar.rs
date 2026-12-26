// 顶部工具栏：应用名称、面板开关、设备下拉选择器与连接状态、刷新、主题切换。
// 设备选择器为全局设备切换入口（文件管理/Logcat 等模块共用当前设备）。
//
// 自绘标题栏（返工 P1，修复 G3 引入的按钮点击失效）：
// 根因——组件库 TitleBar 把 children 整个包进 `window_control_area(Drag)` 区域，
// Windows 下该区域命中测试返回 HTCAPTION，内核把按下当"拖动窗口"直接吞掉，
// 导致区内所有按钮（刷新/面板/主题/设备下拉）收不到 click。
// 修复：不用组件 TitleBar 包裹工具栏，改为自建 bar——
//   - 普通按钮不设 window_control_area，处于正常客户区，可正常点击；
//   - 仅在空白间隔 div 上设 `WindowControlArea::Drag`（拖空白处移动窗口）；
//   - 右侧最小化/最大化/关闭各自设 `WindowControlArea::Minimize/Maximize/Close`，
//     Windows 下点击经 gpui 的 NC 命中测试触发原生最小化/缩放/关闭
//     （关闭走 WM_CLOSE → on_window_should_close 保存，KI-006 路径不变）；
//     **Linux 下 NC 命中测试是空实现**（gpui-pre-linux X11/Wayland 均如此，
//     返工 R6 实测核对），故 window_button 另绑 on_click 兜底；关闭兜底
//     会先显式调 save_on_close（remove_window 不触发 on_should_close）。
// 窗口装饰仍由 main.rs 的 TitleBar::window_options（appears_transparent）隐藏原生白条。
use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity,
    WindowControlArea, div, hsla, linear_color_stop, linear_gradient, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::ThemeModeChoice;
use crate::domain::device::{ConnectionType, DeviceState};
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
            device_display_label(device),
            format!("{online_count} 台在线"),
            {
                let (h, s, l) = device.state.color_hsl();
                hsla(h, s, l, 1.0)
            },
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
                device_display_label(d),
                d.state.label(),
                matches!(d.state, DeviceState::Online),
                Some(d.serial.as_str()) == selected_serial.as_deref(),
            )
        })
        .collect();

    let is_xp = theme_mode.is_xp();

    // 主题按钮图标：深色显示太阳（点击切亮），XP 经典显示调色盘，其余显示月亮。
    let theme_icon = match theme_mode {
        ThemeModeChoice::Dark => IconName::Sun,
        ThemeModeChoice::XpLuna => IconName::Palette,
        _ => IconName::Moon,
    };
    let theme_tip = match theme_mode {
        ThemeModeChoice::Light => "当前：浅色主题（点击切换）",
        ThemeModeChoice::Dark => "当前：深色主题（点击切换）",
        ThemeModeChoice::System => "当前：跟随系统（点击切换）",
        ThemeModeChoice::XpLuna => "当前：XP 经典主题（点击切换）",
    };

    let sidebar_root = root.clone();
    let panel_root = root.clone();
    let refresh_root = root.clone();
    let refresh_service = ctx.device_service.clone();
    let theme_root = root.clone();
    let menu_root = root.clone();
    // 窗口控制按钮的 Linux on_click 兜底需要（返工 R6；manage_root 在下一行
    // move 掉 root，故此处必须先克隆）
    let winbtn_root = root.clone();
    let manage_root = root;

    let border = cx.theme().border;
    let muted_fg = cx.theme().muted_foreground;
    let title_bg = cx.theme().title_bar;

    // 设备选择器：Button + dropdown_menu（PopupMenu 列出全部设备，当前设备打勾）。
    // 注意：dropdown_menu 闭包是 Fn（每次打开重新构建菜单），内部使用捕获变量必须 clone。
    // XP 主题：标题栏蓝底上改用 ghost + 白字/白图标/白半透明 hover（▾ 并入 label 保证白色）；
    // 不改主题 token，避免污染全局按钮配色。
    let mut device_selector = Button::new("device-selector").small();
    if is_xp {
        // 注意（2026-12-26 闪退修复）：gpui 0.3.0 的 div 只允许设置一次 hover 样式，
        // Button 内部已设置 hover；外部再 `.hover(...)` 会在渲染期 panic
        // "hover style already set"。故这里只覆盖文字/图标为白色，hover 背景沿用
        // ghost 按钮的 accent 色（XP 主题下为 #316AC5 蓝底白字）。
        device_selector = device_selector
            .ghost()
            .icon(IconName::Smartphone)
            .label(format!("{device_label} ▾"))
            .text_color(rgb(0xFFFFFF))
            // 半透明深蓝内凹胶囊（rgba(0,28,95,0.35)）+ 1px 浅蓝微光描边，
            // 避免纯白方块破坏蓝天标题栏整体性（D-061 第 5 轮）。
            .bg(hsla(0.617, 1.0, 0.186, 0.35))
            .border_1()
            .border_color(hsla(0.58, 1.0, 0.78, 0.55))
            .rounded_full()
            .px(px(10.));
    } else {
        device_selector = device_selector
            .outline()
            .icon(IconName::Smartphone)
            .label(device_label)
            .dropdown_caret(true);
    }
    let device_selector = device_selector
        .tooltip("切换当前设备（对文件管理、Logcat 等模块全局生效）")
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(320.));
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
                                        r.set_module(
                                            crate::ui::pages::ModulePage::Devices,
                                            window,
                                            cx,
                                        )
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

    // 自绘标题栏（返工 P1）：普通按钮在正常客户区可点击；空白间隔设 Drag 拖拽区；
    // 右侧窗口控制按钮各自设对应 WindowControlArea（经 gpui NC 命中测试触发原生行为）。
    //
    // macOS（返工 M1）：红绿灯是系统原生按钮，appears_transparent 只隐藏标题
    // 文字、红绿灯仍在左上角（gpui-component 定位在 (9,9)）。故：
    // ① 左侧留出 80px 内边距（同 gpui-component TITLE_BAR_LEFT_PADDING）
    //    避免红绿灯盖住「ADB Desk」标题；
    // ② 不渲染自绘的 min/max/close（那是 Windows/Linux 的形态，macOS 上
    //    多余且错位）——用 window_controls().minimize/maximize 门控，
    //    红绿灯已覆盖全部窗口控制。
    const IS_MACOS: bool = cfg!(target_os = "macos");
    let left_pad = if IS_MACOS { px(80.) } else { px(8.) };
    let sidebar_icon = if sidebar_collapsed {
        IconName::PanelLeftOpen
    } else {
        IconName::PanelLeftClose
    };
    let sidebar_tip = if sidebar_collapsed {
        "展开侧栏"
    } else {
        "折叠侧栏"
    };
    let panel_icon = if bottom_panel_open {
        IconName::PanelBottomClose
    } else {
        IconName::PanelBottomOpen
    };
    let panel_tip = if bottom_panel_open {
        "收起底部面板"
    } else {
        "展开底部面板"
    };
    let sep_bg = if is_xp {
        hsla(0.0, 0.0, 1.0, 0.35)
    } else {
        border
    };
    let status_fg = if is_xp {
        hsla(0.0, 0.0, 1.0, 0.9)
    } else {
        muted_fg
    };

    // 辅助控件：XP 下用白图标 + 白半透明 hover 的自绘按钮；其他主题保持原 Button。
    let sidebar_btn: AnyElement = if is_xp {
        let r = sidebar_root.clone();
        xp_icon_button("toggle-sidebar", sidebar_icon, sidebar_tip, move |_, _, cx| {
            let _ = r.update(cx, |r, cx| r.toggle_sidebar(cx));
        })
        .into_any_element()
    } else {
        Button::new("toggle-sidebar")
            .small()
            .ghost()
            .icon(sidebar_icon)
            .tooltip(sidebar_tip)
            .on_click(move |_, _, cx| {
                let _ = sidebar_root.update(cx, |r, cx| r.toggle_sidebar(cx));
            })
            .into_any_element()
    };
    let refresh_btn: AnyElement = if is_xp {
        let r = refresh_root.clone();
        let svc = refresh_service.clone();
        xp_icon_button("refresh-devices", IconName::RefreshCw, "刷新设备列表", move |_, window, cx| {
            let _ = r.update(cx, |_, cx| {
                svc.update(cx, |service, cx| service.refresh_once(cx));
            });
            crate::services::operation_log::notify_info(window, cx, "正在刷新设备列表……");
        })
        .into_any_element()
    } else {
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
            })
            .into_any_element()
    };
    let panel_btn: AnyElement = if is_xp {
        let r = panel_root.clone();
        xp_icon_button("toggle-bottom-panel", panel_icon, panel_tip, move |_, _, cx| {
            let _ = r.update(cx, |r, cx| r.toggle_bottom_panel(cx));
        })
        .into_any_element()
    } else {
        Button::new("toggle-bottom-panel")
            .small()
            .ghost()
            .icon(panel_icon)
            .tooltip(panel_tip)
            .on_click(move |_, _, cx| {
                let _ = panel_root.update(cx, |r, cx| r.toggle_bottom_panel(cx));
            })
            .into_any_element()
    };
    let theme_btn: AnyElement = if is_xp {
        let r = theme_root.clone();
        xp_icon_button("toggle-theme", theme_icon, theme_tip, move |_, window, cx| {
            let _ = r.update(cx, |root, cx| {
                root.cycle_theme(window, cx);
            });
        })
        .into_any_element()
    } else {
        Button::new("toggle-theme")
            .small()
            .ghost()
            .icon(theme_icon)
            .tooltip(theme_tip)
            .mr_1()
            .on_click(move |_, window, cx| {
                let _ = theme_root.update(cx, |root, cx| {
                    root.cycle_theme(window, cx);
                });
            })
            .into_any_element()
    };
    // 应用名称：XP 下白色加粗 + 轻微深色投影（GPUI 无原生 text_shadow，
    // 用绝对定位的深蓝偏移底层文字模拟，不占布局空间）。
    let title_block: AnyElement = if is_xp {
        h_flex()
            .gap_2()
            .items_center()
            .pl_1()
            .child(Icon::new(IconName::Blocks).small().text_color(rgb(0xFFFFFF)))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .left(px(1.))
                            .child(
                                Label::new("ADB Desk")
                                    .font_semibold()
                                    .text_color(hsla(0.62, 0.8, 0.2, 0.75)),
                            ),
                    )
                    .child(
                        Label::new("ADB Desk")
                            .font_semibold()
                            .text_color(rgb(0xFFFFFF)),
                    ),
            )
            .into_any_element()
    } else {
        h_flex()
            .gap_2()
            .items_center()
            .pl_1()
            .child(Icon::new(IconName::Blocks).small())
            .child(Label::new("ADB Desk").font_semibold())
            .into_any_element()
    };

    // 自绘标题栏（返工 P1）：普通按钮在正常客户区可点击；空白间隔设 Drag 拖拽区；
    // 右侧窗口控制按钮各自设对应 WindowControlArea（经 gpui NC 命中测试触发原生行为）。
    //
    // macOS（返工 M1）：红绿灯是系统原生按钮，appears_transparent 只隐藏标题
    // 文字、红绿灯仍在左上角（gpui-component 定位在 (9,9)）。故：
    // ① 左侧留出 80px 内边距（同 gpui-component TITLE_BAR_LEFT_PADDING）
    //    避免红绿灯盖住「ADB Desk」标题；
    // ② 不渲染自绘的 min/max/close（那是 Windows/Linux 的形态，macOS 上
    //    多余且错位）——用 window_controls().minimize/maximize 门控，
    //    红绿灯已覆盖全部窗口控制。
    // 不手动裁切顶角：Windows 系统窗口自带原生圆角/边框裁剪，自绘标题栏与
    // 根容器保持 0px 圆角铺满矩形区域，避免露白与角部凸起穿帮（D-061 第 5 轮）。
    let mut bar = h_flex().w_full().flex_shrink_0().items_center();
    if is_xp {
        // XP Luna 标题栏（纯净两段平滑渐变，D-061 第 4 轮）：移除顶部 2px 高光层
        // 与多段细条纹，避免 Windows DPI 缩放下出现色阶断层/颗粒噪点；
        // 仅保留最底边 1px 深蓝边线 #002D96。
        bar = bar
            .h(px(30.))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0x0997FF), 0.0),
                linear_color_stop(rgb(0x0053EE), 1.0),
            ))
            .border_b_1()
            .border_color(rgb(0x002D96));
    } else {
        bar = bar
            .h(px(38.))
            .bg(title_bg)
            .border_b_1()
            .border_color(border);
    }
    let mut bar = bar
        // 侧栏折叠开关（macOS 下 left_pad 已为红绿灯留位，不再额外 pl）
        .child(div().pl(left_pad).child(sidebar_btn))
        // 应用名称
        .child(title_block)
        .child(div().mx_2().w(px(1.)).h_5().bg(sep_bg))
        // 设备下拉选择器（全局设备切换）
        .child(device_selector)
        // 连接状态指示
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .min_w_0()
                .pl_2()
                .child(div().size_2().rounded_full().bg(status_color).flex_shrink_0())
                .child(
                    Label::new(status_label)
                        .text_xs()
                        .text_color(status_fg)
                        .truncate(),
                ),
        )
        // 弹性拖拽区（空白处拖动窗口；带 id 才注册 hitbox，KI-015）。
        // 双机制并存（返工 M3，gpui-component TitleBar 同款）：
        // - Windows：window_control_area(Drag) → NC 命中测试返回 HTCAPTION，
        //   系统接管拖动（gpui 收不到该区鼠标事件，on_mouse_down 不会触发）；
        // - macOS/Linux：on_hit_test_window_control 是空实现（Drag 区无效），
        //   靠 on_mouse_down → window.start_window_move()（macOS 走
        //   performWindowDragWithEvent:）；该方法在 Windows 上是 no-op，无冲突。
        .child(
            div()
                .id("titlebar-drag-spacer")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                }),
        )
        // 刷新设备
        .child(refresh_btn)
        // 底部面板开关
        .child(panel_btn)
        // 主题切换（返工 P1：移除右侧「设置」按钮，与左下角侧栏设置入口重复）
        .child(theme_btn);
    // 窗口控制按钮（最小化/最大化/关闭）仅非 macOS 渲染（返工 M1）：
    // macOS 有系统原生红绿灯（左上角），无需也不应再画 Windows 式按钮。
    // 各自 window_control_area，点击经 gpui NC 命中测试触发原生行为
    // （关闭走 WM_CLOSE → 保存，KI-006）。
    if !IS_MACOS {
        if is_xp {
            // XP 主题：自绘经典立体窗口按钮（蓝色最小化/最大化 + 砖红关闭按钮），
            // 仍保留 WindowControlArea（Windows NC 命中）与 Linux on_click 兜底。
            bar = bar
                .child(div().mr(px(3.)))
                .child(xp_window_button(
                    "win-minimize",
                    WindowControlArea::Min,
                    false,
                    winbtn_root.clone(),
                ))
                .child(xp_window_button(
                    "win-maximize",
                    WindowControlArea::Max,
                    false,
                    winbtn_root.clone(),
                ))
                .child(xp_window_button(
                    "win-close",
                    WindowControlArea::Close,
                    true,
                    winbtn_root.clone(),
                ))
                .child(div().w(px(3.)));
        } else {
            bar = bar
                .child(div().mx_1().w(px(1.)).h_4().bg(border))
                .child(window_button(
                    "win-minimize",
                    IconName::WindowMinimize,
                    WindowControlArea::Min,
                    false,
                    winbtn_root.clone(),
                    cx,
                ))
                .child(window_button(
                    "win-maximize",
                    IconName::WindowMaximize,
                    WindowControlArea::Max,
                    false,
                    winbtn_root.clone(),
                    cx,
                ))
                .child(window_button(
                    "win-close",
                    IconName::WindowClose,
                    WindowControlArea::Close,
                    true,
                    winbtn_root.clone(),
                    cx,
                ));
        }
    }
    // XP 标题栏下沿：1px 深蓝边线（bar 自带 #002D96 border_b）+ 下方 1px
    // 高光白线，与淡黄色主工作区拉开物理层次（D-066）。
    if is_xp {
        gpui_kit::component::v_flex()
            .w_full()
            .flex_shrink_0()
            .child(bar)
            .child(div().w_full().h(px(1.)).bg(rgb(0xFFFFFF)))
            .into_any_element()
    } else {
        bar.into_any_element()
    }
}

/// XP 标题栏辅助按钮：白色图标、透明底、hover 白色半透明底（D-061）。
fn xp_icon_button(
    id: &'static str,
    icon: IconName,
    tip: &'static str,
    on_click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let tip = SharedString::from(tip);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(3.))
        .cursor_pointer()
        .text_color(rgb(0xFFFFFF))
        .hover(|s| s.bg(hsla(0.0, 0.0, 1.0, 0.18)))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .on_click(on_click)
        .child(Icon::new(icon).small().text_color(rgb(0xFFFFFF)))
}

/// XP 经典立体圆角方块窗口控制按钮（仅 Windows/Linux；macOS 保留原生红绿灯）。
/// 尺寸 21×21、圆角 3px、按钮间距 3px；1px 纯白描边 + 内部顶部高光；
/// 最小化/最大化亮天蓝 `#3D95FF → #1862D6`，关闭按钮亮砖红 `#F05A4F → #C92A1D`
/// （hover 珊瑚红）；图标/叉号均为 2px 粗度纯白自绘形状。
fn xp_window_button(
    id: &'static str,
    area: WindowControlArea,
    danger: bool,
    root: WeakEntity<Root>,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(21.))
        .mr(px(3.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0xFFFFFF))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(danger, |this| {
            this.bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0xF05A4F), 0.0),
                linear_color_stop(rgb(0xC92A1D), 1.0),
            ))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), hsla(0.0, 0.0, 1.0, 0.45)).inset(),
            ])
        })
        .when(!danger, |this| {
            this.bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0x3D95FF), 0.0),
                linear_color_stop(rgb(0x1862D6), 1.0),
            ))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), hsla(0.0, 0.0, 1.0, 0.55)).inset(),
            ])
        })
        .hover(move |s| {
            if danger {
                // 悬停：更亮的珊瑚红
                s.bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xFF7A66), 0.0),
                    linear_color_stop(rgb(0xFF5A45), 1.0),
                ))
            } else {
                // 悬停：内部提亮
                s.bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0x6FB6FF), 0.0),
                    linear_color_stop(rgb(0x2F7BFF), 1.0),
                ))
            }
        })
        .active(move |s| {
            if danger {
                s.bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xC42B1C), 0.0),
                    linear_color_stop(rgb(0x9E1F13), 1.0),
                ))
            } else {
                s.bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0x2E7AEE), 0.0),
                    linear_color_stop(rgb(0x0040C0), 1.0),
                ))
            }
        })
        .window_control_area(area)
        .on_click(move |_, window, cx| match area {
            WindowControlArea::Min => window.minimize_window(),
            WindowControlArea::Max => window.zoom_window(),
            WindowControlArea::Close => {
                let _ = root.update(cx, |root, cx| root.save_on_close(window, cx));
                window.remove_window();
            }
            _ => {}
        })
        .child(if danger {
            // 关闭：纯白加粗「×」（U+00D7，Tahoma 粗体约 2px 粗度）
            Label::new("×")
                .font_bold()
                .text_size(px(20.))
                .text_color(rgb(0xFFFFFF))
                .into_any_element()
        } else if area == WindowControlArea::Min {
            // 最小化：加粗纯白横条（贴近基线，XP 经典位置）
            div()
                .w(px(9.))
                .h(px(2.))
                .mt(px(6.))
                .rounded(px(1.))
                .bg(rgb(0xFFFFFF))
                .into_any_element()
        } else {
            // 最大化：加粗纯白方框（2px 描边）
            div()
                .w(px(10.))
                .h(px(9.))
                .border_2()
                .border_color(rgb(0xFFFFFF))
                .into_any_element()
        })
}

/// 设备显示名（返工 P2）：无线连接（serial 为 IP:端口）时在名称/别名后追加
/// `(IP:端口)`，便于区分多台同型号设备；名称本身已是 serial 时不重复追加。
fn device_display_label(device: &crate::domain::device::Device) -> String {
    let name = device.display_name().to_string();
    if device.connection == ConnectionType::Wireless && name != device.serial {
        format!("{} ({})", name, device.serial)
    } else {
        name
    }
}

/// 自绘窗口控制按钮（最小化/最大化/关闭）。
/// danger=true 用于关闭按钮（悬停红底白字，符合平台惯例）。
///
/// 双机制并存（返工 R6 补 Linux，与拖拽区 titlebar-drag-spacer 同款思路）：
/// - **Windows**：`window_control_area` 使 hitbox 命中测试返回 NC 区域码，
///   gpui 的 NC 鼠标处理触发原生行为，该区域收不到普通鼠标事件，
///   下面的 on_click 不会触发（无双执行）；
/// - **Linux**：gpui-pre-linux 的 `on_hit_test_window_control` 在 X11 与
///   Wayland 后端**都是空实现**（实测核对 gpui-pre-linux 0.3.16 源码），
///   NC 机制完全失效 → 按钮点了没反应，必须靠 on_click 兜底；
/// - **macOS**：不渲染自绘按钮（系统红绿灯），本函数不参与。
///
/// 关闭兜底必须先 `save_on_close`：`Window::remove_window()` 只是标记移除、
/// **不触发 on_window_should_close**，直接调用会绕过窗口位置/列宽的持久化
/// （KI-006 同源问题：配置保存只能挂在这一处）。
fn window_button(
    id: &'static str,
    icon: IconName,
    area: WindowControlArea,
    danger: bool,
    root: WeakEntity<Root>,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let fg = cx.theme().foreground;
    let hover_bg = if danger {
        cx.theme().danger
    } else {
        cx.theme().accent
    };
    let hover_fg = if danger {
        cx.theme().danger_foreground
    } else {
        fg
    };
    div()
        .id(id)
        .w(px(44.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(fg)
        .hover(|s| s.bg(hover_bg).text_color(hover_fg))
        .window_control_area(area)
        .on_click(move |_, window, cx| {
            match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                WindowControlArea::Close => {
                    // 先保存（remove_window 不触发 on_should_close）
                    let _ = root.update(cx, |root, cx| root.save_on_close(window, cx));
                    window.remove_window();
                }
                // 拖拽区不会走到这里（无 on_click），其余区域无操作
                _ => {}
            }
        })
        .child(Icon::new(icon).small())
}
