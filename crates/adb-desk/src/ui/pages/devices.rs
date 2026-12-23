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
    AnyElement, App, AppContext as _, IntoElement as _, ParentElement as _, Styled as _, Window,
    div, hsla, px,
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
pub fn render(ctx: &PageContext, window: &mut Window, cx: &mut App) -> AnyElement {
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

    // 顶部操作栏（返工 R5：IP 输入框 + 连接按钮常驻，替代原「无线连接」对话框；
    // 「无线配对」保留二级入口。use_keyed_state 跨渲染保留输入内容，
    // settings.rs 同款先例——render/paint 阶段调用，KI-010 合规）
    let connect_ctx = ctx.clone();
    let ip_input = window.use_keyed_state("devices-ip-input", cx, |window, cx| {
        InputState::new(window, cx).placeholder("IP:端口，如 192.168.1.100:5555")
    });
    let ip_for_click = ip_input.clone();
    let refresh_ctx = ctx.clone();
    let pair_ctx = ctx.clone();
    let restart_ctx = ctx.clone();

    let toolbar = h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            Button::new("refresh-devices-page")
                .small()
                .outline()
                .icon(IconName::RefreshCw)
                .label("刷新")
                .tooltip("立即执行一次 adb devices 刷新列表（后台已自动监听设备变化）")
                .on_click(move |_, _, cx| {
                    let _ = refresh_ctx
                        .device_service
                        .update(cx, |service, cx| service.refresh_once(cx));
                }),
        )
        .child(div().w(px(220.)).flex_none().child(Input::new(&ip_input).small().cleanable(true)))
        .child(
            Button::new("wireless-connect-inline")
                .small()
                .primary()
                .icon(IconName::Wifi)
                .label("连接")
                .tooltip("adb connect IP:端口（只填 IP 时自动补默认端口 :5555）")
                .on_click(move |_, window, cx| {
                    let host = ip_for_click.read(cx).value().trim().to_string();
                    if host.is_empty() {
                        crate::services::operation_log::notify_warn(
                            window,
                            cx,
                            "请输入设备地址（IP:端口）",
                        );
                        return;
                    }
                    // 只填 IP 时自动补 adb tcpip 默认端口（常见使用形态）
                    let host = if host.contains(':') {
                        host
                    } else {
                        format!("{host}:5555")
                    };
                    // 结果写入 service.last_message / last_error，页面自动刷新
                    let task = connect_ctx
                        .device_service
                        .update(cx, |service, cx| service.connect_wireless(host, cx));
                    cx.spawn(async move |_| {
                        let _ = task.await;
                    })
                    .detach();
                }),
        )
        .child(
            Button::new("wireless-pair")
                .small()
                .outline()
                .icon(IconName::KeyRound)
                .label("无线配对")
                .tooltip("Android 11+ 无线调试配对（adb pair）")
                .on_click(move |_, window, cx| {
                    open_pair_dialog(pair_ctx.clone(), window, cx);
                }),
        )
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
            .when_some(last_error.clone(), |this, err| {
                this.child(Label::new(err.to_string()).text_sm().text_color(danger))
            })
            .into_any_element()
    } else {
        v_flex()
            .w_full()
            .gap_2()
            .children(
                devices
                    .iter()
                    .map(|device| device_card(device, ctx, border, muted_fg, danger)),
            )
            .into_any_element()
    };

    // 最近一次操作结果消息（如无线连接输出）
    let message_bar = last_message.map(|msg| {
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
    });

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
) -> AnyElement {
    let (h, s, l) = device.state.color_hsl();
    let state_color = hsla(h, s, l, 1.0);
    let display_name = device.display_name().to_string();

    let serial = device.serial.clone();
    let alias_ctx = ctx.clone();
    let fav_ctx = ctx.clone();
    let disconnect_ctx = ctx.clone();
    let serial_for_alias = serial.clone();
    let serial_for_fav = serial.clone();
    let serial_for_disconnect = serial.clone();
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
        .rounded_lg()
        .border_1()
        .border_color(border)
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
        // 第四行：重命名 + 断开（无线设备专属，返工 R5）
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
                            open_alias_dialog(alias_ctx.clone(), serial_for_alias.clone(), window, cx);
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

/// Android 11+ 无线调试配对对话框：输入配对地址与配对码 → adb pair。
fn open_pair_dialog(ctx: PageContext, window: &mut Window, cx: &mut App) {
    let host_state = cx.new(|cx| InputState::new(window, cx).placeholder("192.168.1.100:37123"));
    let code_state = cx.new(|cx| InputState::new(window, cx).placeholder("6 位配对码"));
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
                            .child(Input::new(&host_state).cleanable(true)),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(Label::new("配对码").text_sm())
                            .child(Input::new(&code_state).cleanable(true)),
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

/// 重命名（设置别名）对话框。
fn open_alias_dialog(ctx: PageContext, serial: String, window: &mut Window, cx: &mut App) {
    tracing::info!("打开重命名对话框：{serial}");
    let input_state =
        cx.new(|cx| InputState::new(window, cx).placeholder("设备别名（留空清除）"));
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let input_state = input_state.clone();
        let ctx = ctx.clone();
        let serial = serial.clone();
        alert
            .title(format!("重命名设备：{serial}"))
            .width(px(440.))
            .child(Input::new(&input_state).cleanable(true))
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
