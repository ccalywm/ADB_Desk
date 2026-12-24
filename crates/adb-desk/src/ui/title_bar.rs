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
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, WindowControlArea, div, hsla, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex};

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
    let device_selector = Button::new("device-selector")
        .small()
        .outline()
        .icon(IconName::Smartphone)
        .label(device_label)
        .dropdown_caret(true)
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
    let mut bar = h_flex()
        .w_full()
        .h(px(38.))
        .flex_shrink_0()
        .items_center()
        .bg(title_bg)
        .border_b_1()
        .border_color(border)
        // 侧栏折叠开关（macOS 下 left_pad 已为红绿灯留位，不再额外 pl）
        .child(
            div().pl(left_pad).child(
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
            ),
        )
        // 应用名称
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .pl_1()
                .child(Icon::new(IconName::Blocks).small())
                .child(Label::new("ADB Desk").font_semibold()),
        )
        .child(div().mx_2().w(px(1.)).h_5().bg(border))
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
                        .text_color(muted_fg)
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
        // 主题切换（返工 P1：移除右侧「设置」按钮，与左下角侧栏设置入口重复）
        .child(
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
                }),
        );
    // 窗口控制按钮（最小化/最大化/关闭）仅非 macOS 渲染（返工 M1）：
    // macOS 有系统原生红绿灯（左上角），无需也不应再画 Windows 式按钮。
    // 各自 window_control_area，点击经 gpui NC 命中测试触发原生行为
    // （关闭走 WM_CLOSE → 保存，KI-006）。
    if !IS_MACOS {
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
    bar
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
