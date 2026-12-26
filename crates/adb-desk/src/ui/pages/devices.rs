// 模块 A：ADB 设备管理页面（第二阶段）。
//
// 功能：
// - 设备列表：序列号、状态（含中文提示）、型号、Android 版本、连接类型
// - 自动监听（track-devices 事件驱动）+ 手动刷新
// - 设备别名与收藏（持久化到配置）
// - 无线连接（adb connect）与 Android 11+ 配对（adb pair）
// - 重启 ADB Server（AlertDialog 二次确认，约束 3.1-9）
// - ADB 未配置 / 版本冲突（KI-002）的中文提示
use gpui::{
    AnyElement, App, AppContext as _, BoxShadow, IntoElement as _, ParentElement as _, Styled as _,
    Window, div, hsla, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::device::{ConnectionType, Device, DeviceState};
use crate::ui::pages::PageContext;

/// 渲染设备管理页。
pub fn render(ctx: &PageContext, _window: &mut Window, cx: &mut App) -> AnyElement {
    let service = ctx.device_service.read(cx);
    let devices = service.devices().to_vec();
    let last_error = service.last_error().cloned();
    let last_message = service.last_message().cloned();
    let is_tracking = service.is_tracking();
    let device_count = devices.len();

    let theme = cx.theme();
    let border = theme.border;
    let muted_fg = theme.muted_foreground;
    let danger = theme.danger;
    let online_color = hsla(0.38, 0.72, 0.45, 1.0);
    let xp = crate::ui::theme::is_xp_active(cx);

    // 顶部操作栏（返工 R6：IP 与端口拆成两个输入框——端口默认 5555，
    // 免去每次手输 ":5555"。输入框是 Root 长驻实体：跨模块切换保留内容，
    // 创建时按配置上次输入回填，回车触发连接；用户反馈修正）。
    let connect_ctx = ctx.clone();
    let ip_input = ctx.devices_ip_input.clone();
    let port_input = ctx.devices_port_input.clone();
    let refresh_ctx = ctx.clone();
    let pair_ctx = ctx.clone();
    let restart_ctx = ctx.clone();

    let toolbar_inner = h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(if xp {
            crate::ui::theme::xp_button(
                "refresh-devices-page",
                IconName::RefreshCw,
                "刷新",
                "立即执行一次 adb devices 刷新列表（后台已自动监听设备变化）",
                false,
                move |_, _, cx| {
                    refresh_ctx
                        .device_service
                        .update(cx, |service, cx| service.refresh_once(cx));
                },
            )
            .into_any_element()
        } else {
            Button::new("refresh-devices-page")
                .small()
                .outline()
                .icon(IconName::RefreshCw)
                .label("刷新")
                .tooltip("立即执行一次 adb devices 刷新列表（后台已自动监听设备变化）")
                .on_click(move |_, _, cx| {
                    refresh_ctx
                        .device_service
                        .update(cx, |service, cx| service.refresh_once(cx));
                })
                .into_any_element()
        })
        .child(div().w(px(190.)).flex_none().child(crate::ui::theme::xp_input(Input::new(&ip_input), cx).small().cleanable(true)))
        .child(div().w(px(80.)).flex_none().child(crate::ui::theme::xp_input(Input::new(&port_input), cx).small()))
        .child(
            Button::new("wireless-connect-inline")
                .small()
                .primary()
                .icon(IconName::Wifi)
                .label("连接")
                .tooltip("adb connect <IP>:<端口>")
                .on_click(move |_, window, cx| {
                    let ip_input = connect_ctx.devices_ip_input.clone();
                    let port_input = connect_ctx.devices_port_input.clone();
                    let _ = connect_ctx.root.update(cx, |root, cx| {
                        root.trigger_wireless_connect(ip_input, port_input, window, cx);
                    });
                }),
        )
        .child(if xp {
            crate::ui::theme::xp_button(
                "wireless-pair",
                IconName::KeyRound,
                "无线配对",
                "Android 11+ 无线调试配对（adb pair）",
                false,
                move |_, window, cx| {
                    open_pair_dialog(pair_ctx.clone(), window, cx);
                },
            )
            .into_any_element()
        } else {
            Button::new("wireless-pair")
                .small()
                .outline()
                .icon(IconName::KeyRound)
                .label("无线配对")
                .tooltip("Android 11+ 无线调试配对（adb pair）")
                .on_click(move |_, window, cx| {
                    open_pair_dialog(pair_ctx.clone(), window, cx);
                })
                .into_any_element()
        })
        .child(div().flex_1())
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    div()
                        .size_2()
                        .rounded_full()
                        .bg(if is_tracking { online_color } else { muted_fg }),
                )
                .child(
                    Label::new(if is_tracking { "自动监听中" } else { "监听未启动" })
                        .text_xs()
                        .text_color(muted_fg),
                ),
        )
        .child(
            Button::new("restart-adb-server")
                .small()
                .ghost()
                .icon(IconName::RotateCcw)
                .label("重启 ADB Server")
                .on_click(move |_, window, cx| {
                    confirm_restart_server(restart_ctx.clone(), window, cx);
                }),
        );
    // XP 经典 GroupBox 操作工具栏容器：4px 圆角、暖灰褐边框 #C5C2B2、
    // 柔象牙白底 #FCFBF7、顶部 1px 白色内高光（inset shadow 不占布局）。
    let toolbar: AnyElement = if xp {
        v_flex()
            .w_full()
            .p_2()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(0xC5C2B2))
            .bg(rgb(0xFCFBF7))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), rgb(0xFFFFFF).into()).inset(),
            ])
            .child(toolbar_inner)
            .into_any_element()
    } else {
        toolbar_inner.into_any_element()
    };

    // 设备列表 / 空状态
    let list_area: AnyElement = if devices.is_empty() {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(IconName::Smartphone)
                    .size_12()
                    .text_color(muted_fg),
            )
            .child(Label::new("未检测到设备").text_lg())
            .child(
                Label::new("请确认：设备已通过 USB 连接并开启 USB 调试；或使用「无线连接」添加设备。")
                    .text_sm()
                    .text_color(muted_fg),
            )
            .into_any_element()
    } else {
        v_flex()
            .w_full()
            .gap_2()
            .children(
                devices
                    .iter()
                    .map(|device| device_card(device, ctx, border, muted_fg, danger, xp)),
            )
            .into_any_element()
    };

    // 最近一次操作结果：错误优先（红色错误条），否则显示普通信息（如无线连接输出）
    let message_bar: Option<AnyElement> = if let Some(err) = last_error.clone() {
        Some(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(hsla(0.0, 0.7, 0.5, 0.14))
                .child(
                    Icon::new(IconName::CircleAlert)
                        .small()
                        .text_color(danger)
                        .flex_shrink_0(),
                )
                .child(Label::new(err.to_string()).text_xs().text_color(danger))
                .into_any_element(),
        )
    } else {
        last_message.map(|msg| {
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(hsla(0.58, 0.6, 0.5, 0.12))
                .child(Icon::new(IconName::Info).small().flex_shrink_0())
                .child(Label::new(msg.to_string()).text_xs())
                .into_any_element()
        })
    };

    v_flex()
        .size_full()
        .p_4()
        .gap_4()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_3()
                .child(Label::new("设备管理").text_xl().font_semibold())
                .child(div().flex_1())
                .child(
                    Label::new(format!("{device_count} 台设备"))
                        .text_sm()
                        .text_color(muted_fg),
                ),
        )
        .child(toolbar)
        .when_some(message_bar, |this, bar| this.child(bar))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(list_area),
        )
        .into_any_element()
}

/// 单个设备卡片。
fn device_card(
    device: &Device,
    ctx: &PageContext,
    border: gpui::Hsla,
    muted_fg: gpui::Hsla,
    danger: gpui::Hsla,
    xp: bool,
) -> AnyElement {
    let (h, s, l) = device.state.color_hsl();
    let state_color = hsla(h, s, l, 1.0);
    let display_name = device.display_name().to_string();

    let serial = device.serial.clone();
    let alias_ctx = ctx.clone();
    let fav_ctx = ctx.clone();
    let disconnect_ctx = ctx.clone();
    let serial_for_alias = serial.clone();
    let alias_for_dialog = device.alias.clone().unwrap_or_default();
    let serial_for_fav = serial.clone();
    let serial_for_disconnect = serial.clone();
    // 快捷操作按钮组用（返工 R6）
    let device_serial_for_actions = serial.clone();
    // 无线设备才有「断开」按钮（USB 设备拔线即断，返工 R5）
    let is_wireless = matches!(device.connection, ConnectionType::Wireless);

    // 信息行：型号 · Android 版本 · SDK · 连接类型 · 序列号
    let mut info_parts: Vec<String> = Vec::new();
    if let Some(model) = &device.model {
        if *model != display_name {
            info_parts.push(model.clone());
        }
    }
    if let Some(version) = &device.android_version {
        match device.sdk_version {
            Some(sdk) => info_parts.push(format!("Android {version}（API {sdk}）")),
            None => info_parts.push(format!("Android {version}")),
        }
    }
    info_parts.push(device.connection.label().to_string());
    info_parts.push(serial.clone());

    let is_online = matches!(device.state, DeviceState::Online);
    let favorite = device.favorite;
    let hint = device.state.hint();
    let state_label = device.state.label();

    v_flex()
        .w_full()
        .p_3()
        .gap_2()
        // XP GroupBox：4px 圆角 + 暖灰褐边框 #C5C2B2 + 柔象牙白底 + 顶部 1px 白高光
        .when(xp, |this| {
            this.rounded(px(4.))
                .border_1()
                .border_color(rgb(0xC5C2B2))
                .bg(rgb(0xFCFBF7))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), rgb(0xFFFFFF).into()).inset(),
                ])
        })
        .when(!xp, |this| this.rounded_lg().border_1().border_color(border))
        // 第一行：状态点 + 显示名 + 状态文字 + 收藏
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(div().size_2p5().rounded_full().bg(state_color).flex_shrink_0())
                .child(Label::new(display_name).font_semibold())
                .child(
                    Label::new(state_label)
                        .text_xs()
                        .text_color(if is_online { state_color } else { danger }),
                )
                .child(div().flex_1())
                .child(
                    Button::new(format!("fav-{serial}"))
                        .ghost()
                        .small()
                        .icon(if favorite {
                            IconName::StarFill
                        } else {
                            IconName::Star
                        })
                        .tooltip(if favorite { "取消收藏" } else { "收藏设备" })
                        .on_click(move |_, _, cx| {
                            let _ = fav_ctx.root.update(cx, |root, cx| {
                                root.toggle_device_favorite(serial_for_fav.clone(), cx)
                            });
                        }),
                ),
        )
        // 第二行：详细信息
        .child(
            Label::new(info_parts.join(" · "))
                .text_xs()
                .text_color(muted_fg),
        )
        // 第三行：异常状态提示（未授权/离线等）
        .when_some(hint, |this, hint| {
            this.child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .small()
                            .text_color(danger),
                    )
                    .child(Label::new(hint).text_xs().text_color(danger)),
            )
        })
        // 第四行：设备快捷操作（返工 R6：彩色图标按钮，危险操作二次确认）
        .when(is_online, |this| {
            this.child(device_quick_actions(device_serial_for_actions, ctx, danger))
        })
        // 第五行：重命名 + 断开（无线设备专属，返工 R5）
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .child(
                    Button::new(format!("alias-{serial}"))
                        .ghost()
                        .small()
                        .icon(IconName::Pencil)
                        .label("重命名")
                        .on_click(move |_, window, cx| {
                            open_alias_dialog(
                                alias_ctx.clone(),
                                serial_for_alias.clone(),
                                alias_for_dialog.clone(),
                                window,
                                cx,
                            );
                        }),
                )
                .when(is_wireless, |this| {
                    this.child(
                        Button::new(format!("disconnect-{serial}"))
                            .ghost()
                            .small()
                            .danger()
                            .icon(IconName::WifiOff)
                            .label("断开")
                            .tooltip("adb disconnect（仅断开本机连接，不影响设备；列表随监听自动移除）")
                            .on_click(move |_, window, cx| {
                                let task = disconnect_ctx.device_service.update(
                                    cx,
                                    |service, cx| {
                                        service.disconnect_wireless(serial_for_disconnect.clone(), cx)
                                    },
                                );
                                let result_text = format!("断开无线设备 {serial_for_disconnect}");
                                cx.spawn(async move |_| {
                                    let _ = task.await;
                                })
                                .detach();
                                crate::services::operation_log::notify_info(
                                    window,
                                    cx,
                                    result_text,
                                );
                            }),
                    )
                }),
        )
        .into_any_element()
}

// 无线连接对话框已移除（返工 R5：IP 输入框 + 连接按钮常驻工具栏，
// 无需先点「无线连接」再弹窗输入）。

/// 快捷操作按钮的彩色图标（返工 R6，用户要求「做好看一点，最好带有颜色的 icon」）。
/// 色值沿用 ui/icon_colors.rs 的固定 HSL 调色板风格——深浅主题下均清晰，
/// 不引入第三方图标/主题库（依赖纪律）。
mod quick_colors {
    use gpui::{Hsla, hsla};
    /// 返回桌面（绿）
    pub const HOME: Hsla = hsla(0.35, 0.62, 0.48, 1.0);
    /// 投屏（蓝）
    pub const MIRROR: Hsla = hsla(0.58, 0.72, 0.55, 1.0);
    /// 关闭当前应用（紫）
    pub const STOP_APP: Hsla = hsla(0.76, 0.58, 0.58, 1.0);
    /// 重启（橙）
    pub const REBOOT: Hsla = hsla(0.07, 0.78, 0.52, 1.0);
    /// 关机（红）
    pub const SHUTDOWN: Hsla = hsla(0.02, 0.68, 0.52, 1.0);
}

/// 设备卡片的快捷操作按钮行（返工 R6，第 8 点）：
/// 返回桌面 / 投屏 / 关闭当前应用 / 重启 / 关机。
///
/// 纪律：重启与关机是危险操作，AlertDialog Danger 二次确认（约束 3.5-2，
/// 对话框在同步事件回调中打开，KI-019）；服务经 ctx.root.update 取用
/// （KI-011：事件回调中 update Root 合法，渲染期禁止）。
fn device_quick_actions(serial: String, ctx: &PageContext, danger: gpui::Hsla) -> AnyElement {
    // 返回桌面（HOME）
    let home_ctx = ctx.clone();
    let home_serial = serial.clone();
    let home_btn = Button::new(format!("qa-home-{serial}"))
        .ghost()
        .small()
        .icon(Icon::new(IconName::House).text_color(quick_colors::HOME))
        .label("桌面")
        .tooltip("发送 HOME 键返回桌面")
        .on_click(move |_, _window, cx| {
            let root = home_ctx.root.clone();
            let s = home_serial.clone();
            let _ = root.update(cx, |root, cx| root.device_quick_home(s, cx));
        });

    // 投屏（跳投屏页并启动会话）
    let mirror_ctx = ctx.clone();
    let mirror_serial = serial.clone();
    let mirror_btn = Button::new(format!("qa-mirror-{serial}"))
        .ghost()
        .small()
        .icon(Icon::new(IconName::Cast).text_color(quick_colors::MIRROR))
        .label("投屏")
        .tooltip("用当前 scrcpy 参数启动投屏（参数在设置页可调）")
        .on_click(move |_, window, cx| {
            let root = mirror_ctx.root.clone();
            let s = mirror_serial.clone();
            let _ = root.update(cx, |root, cx| {
                root.start_mirroring_device(s, window, cx);
            });
        });

    // 关闭当前前台应用
    let stop_ctx = ctx.clone();
    let stop_serial = serial.clone();
    let stop_btn = Button::new(format!("qa-stop-{serial}"))
        .ghost()
        .small()
        .icon(Icon::new(IconName::CircleX).text_color(quick_colors::STOP_APP))
        .label("关闭前台")
        .tooltip("查询当前前台应用并 am force-stop（桌面前台时拒绝执行）")
        .on_click(move |_, _window, cx| {
            let root = stop_ctx.root.clone();
            let s = stop_serial.clone();
            let _ = root.update(cx, |root, cx| root.device_quick_stop_foreground(s, cx));
        });

    // 重启设备（危险，二次确认）
    let reboot_ctx = ctx.clone();
    let reboot_serial = serial.clone();
    let reboot_btn = Button::new(format!("qa-reboot-{serial}"))
        .ghost()
        .small()
        .icon(Icon::new(IconName::RotateCw).text_color(quick_colors::REBOOT))
        .label("重启")
        .tooltip("重启设备（adb reboot，需二次确认）")
        .on_click(move |_, window, cx| {
            confirm_power(
                reboot_ctx.clone(),
                reboot_serial.clone(),
                window,
                cx,
                PowerAction::Reboot,
                danger,
            );
        });

    // 关机（危险，二次确认）
    let shutdown_ctx = ctx.clone();
    let shutdown_serial = serial.clone();
    let shutdown_btn = Button::new(format!("qa-shutdown-{serial}"))
        .ghost()
        .small()
        .icon(Icon::new(IconName::Power).text_color(quick_colors::SHUTDOWN))
        .label("关机")
        .tooltip("关闭设备（adb reboot -p，需二次确认）")
        .on_click(move |_, window, cx| {
            confirm_power(
                shutdown_ctx.clone(),
                shutdown_serial.clone(),
                window,
                cx,
                PowerAction::Shutdown,
                danger,
            );
        });

    h_flex()
        .w_full()
        .gap_1()
        .items_center()
        .child(home_btn)
        .child(mirror_btn)
        .child(stop_btn)
        .child(div().w(px(1.)).h(px(16.)).bg(gpui::hsla(0.0, 0.0, 0.5, 0.25)))
        .child(reboot_btn)
        .child(shutdown_btn)
        .into_any_element()
}

/// 电源类危险操作（重启/关机）区分。
#[derive(Clone, Copy)]
enum PowerAction {
    Reboot,
    Shutdown,
}

/// 电源操作二次确认（约束 3.5-2；文案与快捷操作页一致）。
/// 确认后经 Root 代理执行（Root 是窗口根实体，异步任务里 update_in 拿
/// window 弹通知有效——函数页自身的 cx.spawn 无 window，KI-029 同源教训）。
fn confirm_power(
    ctx: PageContext,
    serial: String,
    window: &mut Window,
    cx: &mut App,
    action: PowerAction,
    danger: gpui::Hsla,
) {
    let (title, warn_text, ok_text, desc) = match action {
        PowerAction::Reboot => (
            "重启设备？",
            "重启将中断设备上的全部操作（未保存数据可能丢失），设备断开约 1~2 分钟。",
            "确认重启",
            format!("目标设备：{serial}"),
        ),
        PowerAction::Shutdown => (
            "关闭设备？",
            "关机将中断设备上的全部操作（未保存数据可能丢失）。部分设备关机后进入充电模式而非完全断电，属正常现象。关机后无线连接将断开，需要设备端重新开机才能再连接。",
            "确认关机",
            format!("目标设备：{serial}"),
        ),
    };
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let ctx = ctx.clone();
        let serial = serial.clone();
        // desc 是 String 且本闭包是 Fn（可能多次调用）：每次克隆出新所有权
        let desc = desc.clone();
        alert
            .title(title)
            .width(px(460.))
            .child(Label::new(warn_text).text_sm().text_color(danger))
            .description(desc)
            .show_cancel(true)
            .ok_text(ok_text)
            .ok_variant(ButtonVariant::Danger)
            .cancel_text("取消")
            .on_ok(move |_, _window, cx| {
                let root = ctx.root.clone();
                let s = serial.clone();
                let _ = root.update(cx, |root, cx| {
                    root.device_quick_power(s, matches!(action, PowerAction::Reboot), cx)
                });
                true
            })
    });
}

/// Android 11+ 无线调试配对对话框：输入配对地址与配对码 → adb pair。
fn open_pair_dialog(ctx: PageContext, window: &mut Window, cx: &mut App) {
    let host_state = cx.new(|cx| InputState::new(window, cx).placeholder("192.168.1.100:37123"));
    let code_state = cx.new(|cx| InputState::new(window, cx).placeholder("6 位配对码"));
    let xp_theme = crate::ui::theme::is_xp_active(cx);
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let host_state = host_state.clone();
        let code_state = code_state.clone();
        let ctx = ctx.clone();
        alert
            .title("无线调试配对（Android 11+）")
            .width(px(440.))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(Label::new("配对地址（IP:配对端口）").text_sm())
                            .child(crate::ui::theme::xp_input_with(Input::new(&host_state), xp_theme).cleanable(true)),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(Label::new("配对码").text_sm())
                            .child(crate::ui::theme::xp_input_with(Input::new(&code_state), xp_theme).cleanable(true)),
                    ),
            )
            .description("在设备「开发者选项 → 无线调试 → 使用配对码配对」中查看地址与配对码。配对码为一次性信息，不会被保存或上传。")
            .show_cancel(true)
            .ok_text("配对")
            .on_ok(move |_, window, cx| {
                let host = host_state.read(cx).value().trim().to_string();
                let code = code_state.read(cx).value().trim().to_string();
                if host.is_empty() || code.is_empty() {
                    crate::services::operation_log::notify_warn(window, cx, "请输入配对地址与配对码");
                    return false;
                }
                let task = ctx
                    .device_service
                    .update(cx, |service, cx| service.pair_wireless(host, code, cx));
                cx.spawn(async move |_| {
                    let _ = task.await;
                })
                .detach();
                true
            })
    });
}

/// 重命名（设置别名）对话框。`current_alias` 为当前已保存别名（回填到输入框，
/// 再次编辑在原名基础上修改，用户反馈修正）。
fn open_alias_dialog(
    ctx: PageContext,
    serial: String,
    current_alias: String,
    window: &mut Window,
    cx: &mut App,
) {
    tracing::info!("打开重命名对话框：{serial}（当前别名：{current_alias:?}）");
    let input_state = cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder("设备别名（留空清除）");
        if !current_alias.is_empty() {
            // set_value 单行输入光标落在末尾（default_value 会停在最左），
            // 用户反馈：再次编辑应在原名基础上继续输入
            state.set_value(current_alias, window, cx);
        }
        state
    });
    let xp_theme = crate::ui::theme::is_xp_active(cx);
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let input_state = input_state.clone();
        let ctx = ctx.clone();
        let serial = serial.clone();
        alert
            .title(format!("重命名设备：{serial}"))
            .width(px(440.))
            .child(crate::ui::theme::xp_input_with(Input::new(&input_state), xp_theme).cleanable(true))
            .description("别名保存在本地配置文件，仅用于显示。")
            .show_cancel(true)
            .ok_text("保存")
            .on_ok(move |_, _, cx| {
                let alias = input_state.read(cx).value().to_string();
                let _ = ctx.root.update(cx, |root, cx| {
                    root.set_device_alias(serial.clone(), alias, cx);
                });
                true
            })
    });
}

/// 重启 ADB Server 二次确认（约束 3.1-9：影响共享 Server 的操作必须用户明确确认）。
fn confirm_restart_server(ctx: PageContext, window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
        let ctx = ctx.clone();
        let danger = cx.theme().danger;
        alert
            .title("重启 ADB Server？")
            .width(px(460.))
            .child(
                Label::new("ADB Server 可能被 Android Studio、其他工具或你的脚本共享，重启会中断它们的连接。请确认没有其他工具正在使用 ADB。")
                    .text_sm()
                    .text_color(danger),
            )
            .description("此操作将执行 adb kill-server 与 adb start-server。")
            .show_cancel(true)
            .ok_text("确认重启")
            .ok_variant(ButtonVariant::Danger)
            .cancel_text("取消")
            .on_ok(move |_, _, cx| {
                let _ = ctx
                    .device_service
                    .update(cx, |service, cx| service.restart_adb_server(cx));
                true
            })
    });
}
