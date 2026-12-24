// 模块 M：设备发现与 UDP 救援（第十三阶段 N1，D-042/D-043）。
//
// 形态与 Logcat/设备信息一致（D-014）：实体页面，Root 在 set_module 事件
// 上下文懒创建（KI-012）。
//
// N1 范围（发现设备 FIND_DEVICE）：
// - 用户显式点击「开始发现」→ UDP 16666 受限广播（或填写已知 IP 单播）→
//   收集窗口内解析响应、按 MAC 去重、过滤自身回环（CMD: MedicalClient）；
// - 发现列表如实展示网段内所有应答设备（含 ESP32 等非 Android 设备）：
//   非 Android 行整体灰显、复选框禁用并带 tooltip「非 Android 设备，不支持
//   ADB 操作」（D-043：展示但不可操作）；
// - 批量选择：复选框多选 + 全选/清空 + 已选台数 + 已跳过非 Android 台数提示
//   （复用应用管理页批量卸载的交互模式；批量下发操作属 N2/N3）；
// - 能力边界与风险常驻提示（合规约束）。
//
// 渲染纪律（KI-011/012/014/019/025/031）：渲染期只读自身字段与下游
// devices 实体；对话框在同步事件回调打开；异步结果经 update_in 回投；
// 布局只用 v_flex/h_flex；滚动容器 flex_1 + min_h_0。

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::device::DeviceState;
use crate::domain::udp_rescue::{ChipKind, DiscoveredDevice};
use crate::services::device_discovery::{
    DeviceDiscoveryService, DEFAULT_COLLECT_WINDOW,
};
use crate::services::device_service::{DeviceService, DeviceServiceEvent};
use crate::services::operation_log::{self, OpLogLevel};

/// 页面实体：设备发现。
pub struct DeviceDiscoveryView {
    /// 设备发现服务（Clone 共享同一个复用 UDP 套接字，跨轮次不重新 bind）
    service: DeviceDiscoveryService,
    /// ADB 设备服务（仅读取在线状态作辅助标记，不作灰显依据，D-043）
    devices: Entity<DeviceService>,
    /// 发现到的设备（按 MAC 去重，保持首次出现顺序）
    discovered: Vec<DiscoveredDevice>,
    /// 批量勾选集合（键 = MAC 归一；非 Android 设备不可被勾选）
    checked: HashSet<String>,
    /// 发现收集进行中
    scanning: bool,
    /// 发现代际号（重新发起/离页时递增，旧任务结果自行丢弃）
    generation: u64,
    /// 当前发现任务的取消标志（取消/离页时置位，socket 收集循环尽快退出）
    cancel_flag: Option<Arc<AtomicBool>>,
    /// 可选单播目标 IP（留空 = 受限广播 255.255.255.255）
    ip_input: Entity<InputState>,
    /// 最近一次状态提示（中文）
    status: Option<SharedString>,
    /// 最近一次错误（中文，保留原始错误）
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

impl DeviceDiscoveryView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    /// 进页不自动发送发现报文（合规：绝不静默发送，须用户显式点击）。
    pub fn new(
        devices: Entity<DeviceService>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("设备发现页创建");
        let ip_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("指定设备 IP（可选，留空=广播发现）")
        });
        let mut view = Self {
            service: DeviceDiscoveryService::new(),
            devices: devices.clone(),
            discovered: Vec::new(),
            checked: HashSet::new(),
            scanning: false,
            generation: 0,
            cancel_flag: None,
            ip_input,
            status: None,
            error: None,
            _subs: Vec::new(),
        };
        // ADB 设备列表变化 → 刷新「ADB 已在线」辅助标记
        view._subs
            .push(cx.subscribe(&devices, |_, _, _event: &DeviceServiceEvent, cx| {
                cx.notify();
            }));
        view
    }

    /// 离开页面（Root set_module 调用）：取消进行中的发现并丢弃其结果
    /// （约束 3.4-9：非当前页面不采集数据；socket 在收集循环退出后释放）。
    pub fn deactivate(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.generation += 1;
        if self.scanning {
            self.scanning = false;
            self.status = Some("已离开页面，发现已取消".into());
        }
        cx.notify();
    }

    /// 发起一次设备发现（用户显式点击触发）。
    fn start_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.ip_input.read(cx).value().trim().to_string();
        let target = if raw.is_empty() {
            DeviceDiscoveryService::broadcast_target()
        } else {
            match raw.parse::<Ipv4Addr>() {
                Ok(ip) => DeviceDiscoveryService::unicast_target(ip),
                Err(_) => {
                    operation_log::notify_warn(
                        window,
                        cx,
                        format!("设备 IP 无效：{raw}（应为 IPv4，如 172.16.14.9；留空则广播发现）"),
                    );
                    return;
                }
            }
        };
        let target_desc = if raw.is_empty() {
            "受限广播 255.255.255.255:16666".to_string()
        } else {
            format!("单播 {target}")
        };

        // 取消上一轮（若有）并开启新代际：旧任务结果因代际不符被丢弃
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.generation += 1;
        let gen = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel.clone());
        self.scanning = true;
        self.error = None;
        self.status = Some(format!("正在发现设备（{target_desc}）…").into());
        tracing::info!("设备发现开始：{target_desc}（代际 {gen}）");
        operation_log::record(
            cx,
            OpLogLevel::Info,
            format!("设备发现：开始扫描（{target_desc}）"),
        );
        cx.notify();

        let service = self.service.clone();
        let targets = vec![target];
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let result = service
                .discover(&executor, targets, DEFAULT_COLLECT_WINDOW, cancel)
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                if view.generation != gen {
                    // 已离页或被新一轮取代：丢弃结果
                    return;
                }
                let was_cancelled = view
                    .cancel_flag
                    .as_ref()
                    .map(|flag| flag.load(Ordering::Relaxed))
                    .unwrap_or(false);
                view.scanning = false;
                view.cancel_flag = None;
                match result {
                    Ok(devices) => {
                        let count = devices.len();
                        let non_android = devices.iter().filter(|d| !d.is_operable()).count();
                        view.discovered = devices;
                        // 勾选集合只保留仍存在且可操作的设备（防陈旧勾选）
                        let discovered = view.discovered.clone();
                        view.checked.retain(|key| {
                            discovered
                                .iter()
                                .any(|d| d.dedup_key() == *key && d.is_operable())
                        });
                        let summary = if was_cancelled {
                            format!("已取消发现（已收集 {count} 台）")
                        } else if non_android > 0 {
                            format!("发现 {count} 台设备（其中非 Android {non_android} 台）")
                        } else {
                            format!("发现 {count} 台设备")
                        };
                        view.status = Some(summary.clone().into());
                        tracing::info!("设备发现完成：{summary}（代际 {gen}）");
                        operation_log::record(cx, OpLogLevel::Info, format!("设备发现：{summary}"));
                    }
                    Err(err) => {
                        let message = format!("设备发现失败：{err}");
                        view.error = Some(message.clone().into());
                        view.status = None;
                        tracing::warn!("{message}");
                        operation_log::notify_error(window, cx, message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 取消进行中的发现（软取消：置位后收集循环最多 100ms 内结束）。
    fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if !self.scanning {
            return;
        }
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        self.status = Some("正在取消发现…".into());
        tracing::info!("设备发现：用户请求取消");
        cx.notify();
    }

    /// 勾选/取消勾选一台设备（非 Android 设备不可勾选，D-043）。
    fn toggle_check(&mut self, key: String, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.checked.insert(key);
        } else {
            self.checked.remove(&key);
        }
        cx.notify();
    }

    /// 全选/清空可操作设备（灰显的非 Android 设备自动跳过，D-043）。
    fn set_checked_all(&mut self, select_all: bool, cx: &mut Context<Self>) {
        self.checked.clear();
        if select_all {
            for device in &self.discovered {
                if device.is_operable() {
                    self.checked.insert(device.dedup_key());
                }
            }
        }
        cx.notify();
    }
}

impl Render for DeviceDiscoveryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let foreground = cx.theme().foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;
        let accent_bg = cx.theme().accent;
        let primary = cx.theme().primary;

        let weak = cx.weak_entity();

        // 在线 ADB 设备 IP 集合（辅助标记，不作灰显依据）
        let online_ips: HashSet<String> = {
            let svc = self.devices.read(cx);
            svc.devices()
                .iter()
                .filter(|d| d.state == DeviceState::Online)
                .filter_map(|d| d.serial.split(':').next().map(|s| s.to_string()))
                .collect()
        };

        let scanning = self.scanning;
        let status = self.status.clone();
        let error = self.error.clone();
        let discovered = self.discovered.clone();
        let operable_count = discovered.iter().filter(|d| d.is_operable()).count();
        let non_android_count = discovered.len() - operable_count;
        let checked_count = self.checked.len();
        let all_checked = operable_count > 0 && checked_count == operable_count;

        // ---------- 顶部：标题 + 操作 ----------
        let weak_start = weak.clone();
        let weak_cancel = weak.clone();
        let header = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(Label::new("设备发现").text_xl().font_semibold())
            .child(
                Label::new("ITC 专用协议 · UDP 16666")
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_none(),
            )
            .child(div().flex_1())
            .child(
                div()
                    .w(px(240.))
                    .flex_none()
                    .child(Input::new(&self.ip_input).small().cleanable(true)),
            )
            .when(scanning, |this| {
                this.child(
                    Button::new("discovery-cancel")
                        .outline()
                        .small()
                        .icon(IconName::X)
                        .label("取消发现")
                        .on_click(move |_, _, cx| {
                            let _ = weak_cancel.update(cx, |view, cx| view.cancel_scan(cx));
                        }),
                )
            })
            .when(!scanning, |this| {
                this.child(
                    Button::new("discovery-start")
                        .primary()
                        .small()
                        .icon(IconName::Radar)
                        .label("开始发现")
                        .tooltip("向 UDP 16666 发送 FIND_DEVICE 发现包（留空 IP = 受限广播；填写 IP = 单播）")
                        .on_click(move |_, window, cx| {
                            let _ = weak_start
                                .update(cx, |view, cx| view.start_scan(window, cx));
                        }),
                )
            });

        // ---------- 能力边界与风险提示（合规约束：常驻提示） ----------
        let boundary_banner = v_flex()
            .w_full()
            .gap_1()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(gpui::hsla(0.09, 0.85, 0.5, 0.12))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .small()
                            .text_color(cx.theme().warning)
                            .flex_none(),
                    )
                    .child(
                        Label::new(
                            "ITC 专用协议，非通用能力：仅适用于设备内 ITC 医护 App（com.itc.medicalcare 等）正在运行并监听 UDP 16666 的设备；App 未运行或设备关机时无法发现与救援。",
                        )
                        .text_xs(),
                    ),
            )
            .child(
                Label::new(
                    "协议无鉴权、无校验位（同网段任何人都可下发同样指令，属 App 既有设计）；广播仅同子网可达，跨网段请填写已知 IP 单播发现；Windows 首次使用可能需在防火墙放行 UDP 16666 入站。非 Android 设备（如 ESP32 交换机）会如实展示但不可操作。",
                )
                .text_xs()
                .text_color(muted_fg),
            );

        // ---------- 状态行（发现中：转圈 + 主色文字；失败：危险色；其余：次要色） ----------
        let status_row = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .when(scanning, |this| {
                this.child(Spinner::new().small().color(primary))
            })
            .child(
                Label::new(match (&status, &error) {
                    (_, Some(err)) => err.to_string(),
                    (Some(text), None) => text.to_string(),
                    (None, None) => "尚未发现设备：点击「开始发现」通过 UDP 16666 搜索应答设备。"
                        .to_string(),
                })
                .text_xs()
                .text_color(if error.is_some() {
                    danger
                } else if scanning {
                    primary
                } else {
                    muted_fg
                }),
            );

        // ---------- 批量选择条（复用应用管理页批量卸载交互模式） ----------
        let batch_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(
                Label::new(format!(
                    "共 {} 台 ｜ 可操作 {} 台 ｜ 非 Android {} 台",
                    discovered.len(),
                    operable_count,
                    non_android_count
                ))
                .text_xs()
                .text_color(muted_fg),
            )
            .when(operable_count > 0, |this| {
                let weak_all = weak.clone();
                let weak_clear = weak.clone();
                this.child(
                    Button::new("discovery-check-all")
                        .ghost()
                        .small()
                        .icon(if all_checked {
                            IconName::SquareCheck
                        } else {
                            IconName::Square
                        })
                        .label(if all_checked { "取消全选" } else { "全选可操作设备" })
                        .on_click(move |_, _, cx| {
                            let select = !all_checked;
                            let _ = weak_all.update(cx, |view, cx| {
                                view.set_checked_all(select, cx)
                            });
                        }),
                )
                .when(checked_count > 0, |this| {
                    this.child(
                        Label::new(format!("已选 {checked_count} 台"))
                            .text_xs()
                            .text_color(foreground),
                    )
                    .child(
                        Button::new("discovery-check-clear")
                            .ghost()
                            .small()
                            .label("清空勾选")
                            .on_click(move |_, _, cx| {
                                let _ = weak_clear.update(cx, |view, cx| {
                                    view.set_checked_all(false, cx)
                                });
                            }),
                    )
                })
            })
            .when(non_android_count > 0, |this| {
                this.child(
                    Label::new(format!(
                        "已跳过 {non_android_count} 台非 Android 设备（不支持 ADB 操作）"
                    ))
                    .text_xs()
                    .text_color(cx.theme().warning),
                )
            });

        // ---------- 设备列表 ----------
        let list_area: gpui::AnyElement = if discovered.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(Icon::new(IconName::Radar).size_12().text_color(muted_fg))
                .when(scanning, |this| {
                    this.child(Spinner::new().color(primary))
                })
                .child(
                    Label::new(if scanning {
                        "正在搜索网段内应答设备…"
                    } else {
                        "尚未发现设备"
                    })
                    .text_lg(),
                )
                .child(
                    Label::new(
                        "点击「开始发现」通过 UDP 16666 搜索应答 ITC 协议的设备（Android 医护终端与 ESP32 等非 Android 设备都会如实展示）。",
                    )
                    .text_sm()
                    .text_color(muted_fg),
                )
                .into_any_element()
        } else {
            let rows: Vec<gpui::AnyElement> = discovered
                .iter()
                .map(|device| {
                    let operable = device.is_operable();
                    let kind = device.chip_kind();
                    let key = device.dedup_key();
                    let is_checked = self.checked.contains(&key);
                    let online = online_ips.contains(&device.ip);
                    let text_color = if operable { foreground } else { muted_fg };
                    let name_text = if device.name.trim().is_empty() {
                        "（未命名设备）".to_string()
                    } else {
                        device.name.clone()
                    };
                    let weak_check = weak.clone();
                    let check_key = key.clone();
                    let check_id = SharedString::from(format!("discovery-check-{key}"));

                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(border)
                        .bg(accent_bg)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    Checkbox::new(check_id)
                                        .small()
                                        .checked(is_checked)
                                        .disabled(!operable)
                                        .when(!operable, |this| {
                                            this.tooltip("非 Android 设备，不支持 ADB 操作")
                                        })
                                        .on_change(move |value, _, cx| {
                                            let key = check_key.clone();
                                            let _ = weak_check.update(cx, |view, cx| {
                                                view.toggle_check(key.clone(), *value, cx)
                                            });
                                        }),
                                )
                                .child(
                                    Icon::new(if operable {
                                        IconName::Smartphone
                                    } else {
                                        IconName::Cpu
                                    })
                                    .small()
                                    .text_color(if operable { success } else { muted_fg })
                                    .flex_none(),
                                )
                                .child(
                                    Label::new(name_text)
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(text_color)
                                        .flex_none(),
                                )
                                .child(
                                    Label::new(format!(
                                        "芯片：{}（{}）",
                                        if device.chip_information.trim().is_empty() {
                                            "未知"
                                        } else {
                                            device.chip_information.as_str()
                                        },
                                        kind.label()
                                    ))
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .flex_none(),
                                )
                                .child(
                                    Label::new(format!(
                                        "类型：{}",
                                        if device.device_type.trim().is_empty() {
                                            "未知"
                                        } else {
                                            device.device_type.as_str()
                                        }
                                    ))
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .flex_none(),
                                )
                                .when(online, |this| {
                                    this.child(
                                        Label::new("ADB 已在线")
                                            .text_xs()
                                            .text_color(success)
                                            .flex_none(),
                                    )
                                })
                                .when(!operable, |this| {
                                    this.child(
                                        Label::new("非 Android 设备，不支持 ADB 操作")
                                            .text_xs()
                                            .text_color(danger)
                                            .flex_none(),
                                    )
                                })
                                .when(kind == ChipKind::Unknown, |this| {
                                    this.child(
                                        Label::new("类型未知，默认按可操作处理")
                                            .text_xs()
                                            .text_color(muted_fg)
                                            .flex_none(),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .pl(px(22.))
                                .gap_3()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    Label::new(format!("IP：{}", device.ip))
                                        .text_xs()
                                        .text_color(text_color),
                                )
                                .child(
                                    Label::new(format!("MAC：{}", device.mac))
                                        .text_xs()
                                        .text_color(text_color),
                                )
                                .child(
                                    Label::new(format!("掩码：{}", device.mask))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("网关：{}", device.gateway))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("DNS：{}", device.dns))
                                        .text_xs()
                                        .text_color(muted_fg),
                                )
                                .child(
                                    Label::new(format!("来源：{}", device.source_ip))
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(v_flex().w_full().gap_2().children(rows))
                .into_any_element()
        };

        v_flex()
            .size_full()
            .bg(theme_bg)
            .p_4()
            .gap_3()
            .child(header)
            .child(boundary_banner)
            .child(status_row)
            .when(!discovered.is_empty(), |this| this.child(batch_bar))
            .child(list_area)
    }
}
