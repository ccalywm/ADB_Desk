// 模块 I：scrcpy 投屏（第八阶段）。
//
// 形态与截图录屏页一致（D-014）：实体页面，Root 在 set_module 事件上下文
// 懒创建（KI-012）。仅集成官方 scrcpy 可执行程序（禁止重写协议），
// 投屏窗口由 scrcpy 自己创建，本页面负责参数、会话生命周期与状态展示。
//
// 会话语义：scrcpy 窗口独立于应用窗口——切走页面/最小化应用投屏继续
// （与传输任务同语义）；多设备多会话互不干扰；用户直接关 scrcpy 窗口
// 会话自动移除（流消费 Exit 驱动，非轮询）。
//
// 渲染纪律（KI-011/019/025）：渲染期只读服务实体（read 其它实体合法）、
// 禁止 read_with Root；WeakEntity::update 只在事件回调；布局 v_flex/h_flex、
// 行内元素 min_w 保底，1280×800 不塌缩。

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::ScrcpyConfig;
use crate::domain::capture::recording_file_name;
use crate::domain::scrcpy::{params_summary, ScrcpyParams};
use crate::services::scrcpy_service::{ScrcpyEvent, ScrcpyService};
use crate::ui::pages::ModulePage;
use crate::ui::root::Root;

/// 分辨率上限可选项（-m；None = 不限制）。
const MAX_SIZE_OPTIONS: [Option<u32>; 5] = [None, Some(1920), Some(1280), Some(1024), Some(720)];
/// 码率可选项（-b Mbps；None = scrcpy 默认 8M）。
const BIT_RATE_OPTIONS: [Option<u32>; 4] = [None, Some(16), Some(4), Some(2)];
/// 帧率可选项（--max-fps；None = 不限制）。
const FPS_OPTIONS: [Option<u32>; 3] = [None, Some(60), Some(30)];

/// 页面实体：scrcpy 投屏。
pub struct ScrcpyView {
    /// scrcpy 服务（Root 长驻：会话跨页面存活）
    service: Entity<ScrcpyService>,
    /// Root 弱引用（参数持久化/跳设置页；仅事件回调中 update，KI-011）
    root: WeakEntity<Root>,

    /// 当前全局设备（启动投屏的默认目标）
    serial: Option<String>,
    /// 默认导出目录（录屏文件落地位置）
    export_dir: Option<String>,

    /// 投屏参数（来自配置，变更即持久化）
    params: ScrcpyConfig,
    /// 已运行时长展示 tick 代际号（有会话时每秒 notify，无会话自动退出）
    tick_generation: u64,

    _subs: Vec<Subscription>,
}

impl ScrcpyView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    pub fn new(
        service: Entity<ScrcpyService>,
        root: WeakEntity<Root>,
        serial: Option<String>,
        export_dir: Option<String>,
        params: ScrcpyConfig,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("scrcpy 投屏页创建：目标设备={serial:?}");
        let mut view = Self {
            service: service.clone(),
            root,
            serial,
            export_dir,
            params,
            tick_generation: 0,
            _subs: Vec::new(),
        };
        // 服务状态 → 页面刷新；会话数量变化联动时长 tick 循环
        view._subs.push(cx.subscribe(&service, |this, _, _event: &ScrcpyEvent, cx| {
            this.ensure_tick_loop(cx);
            cx.notify();
        }));
        view.ensure_tick_loop(cx);
        view
    }

    /// 同步全局状态（Root observe/select_device/set_export_dir 回调，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, export_dir: Option<String>, cx: &mut Context<Self>) {
        self.serial = serial;
        self.export_dir = export_dir;
        cx.notify();
    }

    /// 有会话时保证时长 tick 循环在跑（1 秒展示性刷新，无会话自动退出；
    /// 非数据采集轮询，同截图录屏页模式）。
    fn ensure_tick_loop(&mut self, cx: &mut Context<Self>) {
        let has_sessions = self.service.read(cx).session_count() > 0;
        if !has_sessions {
            self.tick_generation += 1; // 停掉旧循环
            return;
        }
        self.tick_generation += 1;
        let gen = self.tick_generation;
        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.tick_generation != gen {
                            return false;
                        }
                        if service.read(cx).session_count() == 0 {
                            return false;
                        }
                        cx.notify(); // 仅刷新已运行时长显示
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
        })
        .detach();
    }

    // ---- 参数变更（即持久化，低频写盘 D-009） ----

    fn update_params(&mut self, mutate: impl FnOnce(&mut ScrcpyConfig), cx: &mut Context<Self>) {
        mutate(&mut self.params);
        let params = self.params.clone();
        let root = self.root.clone();
        let _ = root.update(cx, |root, _| root.set_scrcpy_params(params));
        cx.notify();
    }

    // ---- 会话控制 ----

    /// 启动当前设备投屏。record 开关开启时组装录屏路径
    /// （export_dir 未设则回退下载/文档目录，同截图录屏页）。
    fn start_mirroring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备，无法投屏");
            return;
        };
        if self.service.read(cx).is_mirroring(&serial) {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                format!("设备 {serial} 已在投屏中"),
            );
            return;
        }
        let record_path = if self.params.record {
            let dir = self
                .export_dir
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(default_start_dir);
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some(dir.join(recording_file_name(&serial, now_secs)).to_string_lossy().to_string())
        } else {
            None
        };
        let params = ScrcpyParams {
            max_size: self.params.max_size,
            bit_rate_mbps: self.params.bit_rate_mbps,
            max_fps: self.params.max_fps,
            no_control: self.params.no_control,
            record_path,
        };
        let summary = params_summary(&params);
        let service = self.service.clone();
        service.update(cx, |svc, cx| svc.start(serial.clone(), params, cx));
        crate::services::operation_log::notify_info(
            window,
            cx,
            format!("启动投屏：{serial}（{summary}）"),
        );
    }

    /// 停止指定设备投屏。
    fn stop_mirroring(&mut self, serial: String, window: &mut Window, cx: &mut Context<Self>) {
        self.service
            .update(cx, |svc, cx| svc.stop(&serial, cx));
        crate::services::operation_log::notify_info(window, cx, format!("已停止投屏：{serial}"));
    }

    /// 跳转设置页（scrcpy 未检测到时引导配置路径）。
    fn goto_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let _ = root.update(cx, |root, cx| {
            root.set_module(ModulePage::Settings, window, cx)
        });
    }
}

impl Render for ScrcpyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;

        let weak = cx.weak_entity();
        let no_device = self.serial.is_none();

        // 服务状态快照（渲染期只读其它实体合法）
        let (scrcpy_path, sessions, status, status_is_error) = {
            let svc = self.service.read(cx);
            (
                svc.scrcpy_path().map(|p| p.display().to_string()),
                svc.sessions()
                    .into_iter()
                    .map(|(serial, params, started)| {
                        (serial.to_string(), params_summary(params), started.elapsed())
                    })
                    .collect::<Vec<_>>(),
                svc.status_message().cloned(),
                svc.status_is_error(),
            )
        };
        let scrcpy_ready = scrcpy_path.is_some();
        let current_mirroring = self
            .serial
            .as_ref()
            .map(|s| sessions.iter().any(|(serial, _, _)| serial == s))
            .unwrap_or(false);

        let params = self.params.clone();

        // ---------- scrcpy 状态行 ----------
        let weak_settings = weak.clone();
        let status_row = h_flex()
            .w_full()
            .h(px(34.))
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Icon::new(if scrcpy_ready {
                    IconName::CircleCheck
                } else {
                    IconName::CircleAlert
                })
                .small()
                .text_color(if scrcpy_ready { success } else { danger }),
            )
            .child(
                Label::new(match &scrcpy_path {
                    Some(path) => format!("scrcpy：{path}"),
                    None => "未检测到 scrcpy，请前往设置页指定可执行文件路径".to_string(),
                })
                .text_xs()
                .text_color(if scrcpy_ready {
                    cx.theme().foreground
                } else {
                    danger
                })
                .flex_1()
                .min_w_0()
                .truncate(),
            )
            .child(
                Button::new("scrcpy-goto-settings")
                    .ghost()
                    .small()
                    .icon(IconName::Settings)
                    .label("设置…")
                    .tooltip("前往设置页配置 scrcpy 路径")
                    .on_click(move |_, window, cx| {
                        let _ = weak_settings.update(cx, |view, cx| {
                            view.goto_settings(window, cx)
                        });
                    }),
            );

        // ---------- 参数区 ----------
        let weak_size = weak.clone();
        let weak_rate = weak.clone();
        let weak_fps = weak.clone();
        let weak_ctrl = weak.clone();
        let weak_rec = weak.clone();

        let params_row = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_3()
            .items_center()
            .flex_wrap()
            // 分辨率
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("分辨率上限").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Button::new("scrcpy-max-size")
                            .ghost()
                            .small()
                            .label(match params.max_size {
                                Some(v) => format!("≤{v}px"),
                                None => "不限制".to_string(),
                            })
                            .dropdown_caret(true)
                            .dropdown_menu(move |menu: PopupMenu, _, _| {
                                let mut menu = menu.min_w(px(110.));
                                for option in MAX_SIZE_OPTIONS {
                                    let weak = weak_size.clone();
                                    let is_current = option == params.max_size;
                                    let label = match option {
                                        Some(v) => format!("≤{v}px"),
                                        None => "不限制".to_string(),
                                    };
                                    menu = menu.item(
                                        PopupMenuItem::new(format!(
                                            "{}{label}",
                                            if is_current { "✓ " } else { "" }
                                        ))
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.update_params(|p| p.max_size = option, cx)
                                            });
                                        }),
                                    );
                                }
                                menu
                            }),
                    ),
            )
            // 码率
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("码率").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Button::new("scrcpy-bit-rate")
                            .ghost()
                            .small()
                            .label(match params.bit_rate_mbps {
                                Some(v) => format!("{v}Mbps"),
                                None => "默认 8M".to_string(),
                            })
                            .dropdown_caret(true)
                            .dropdown_menu(move |menu: PopupMenu, _, _| {
                                let mut menu = menu.min_w(px(110.));
                                for option in BIT_RATE_OPTIONS {
                                    let weak = weak_rate.clone();
                                    let is_current = option == params.bit_rate_mbps;
                                    let label = match option {
                                        Some(v) => format!("{v}Mbps"),
                                        None => "默认 8M".to_string(),
                                    };
                                    menu = menu.item(
                                        PopupMenuItem::new(format!(
                                            "{}{label}",
                                            if is_current { "✓ " } else { "" }
                                        ))
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.update_params(|p| p.bit_rate_mbps = option, cx)
                                            });
                                        }),
                                    );
                                }
                                menu
                            }),
                    ),
            )
            // 帧率
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("帧率").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Button::new("scrcpy-max-fps")
                            .ghost()
                            .small()
                            .label(match params.max_fps {
                                Some(v) => format!("{v}fps"),
                                None => "不限制".to_string(),
                            })
                            .dropdown_caret(true)
                            .dropdown_menu(move |menu: PopupMenu, _, _| {
                                let mut menu = menu.min_w(px(110.));
                                for option in FPS_OPTIONS {
                                    let weak = weak_fps.clone();
                                    let is_current = option == params.max_fps;
                                    let label = match option {
                                        Some(v) => format!("{v}fps"),
                                        None => "不限制".to_string(),
                                    };
                                    menu = menu.item(
                                        PopupMenuItem::new(format!(
                                            "{}{label}",
                                            if is_current { "✓ " } else { "" }
                                        ))
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.update_params(|p| p.max_fps = option, cx)
                                            });
                                        }),
                                    );
                                }
                                menu
                            }),
                    ),
            )
            // 只读
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("只读投屏").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Switch::new("scrcpy-no-control")
                            .small()
                            .checked(params.no_control)
                            .tooltip("禁用设备控制（仅镜像画面，键鼠不生效）")
                            .on_change(move |checked, _, cx| {
                                let _ = weak_ctrl.update(cx, |view, cx| {
                                    view.update_params(|p| p.no_control = *checked, cx)
                                });
                            }),
                    ),
            )
            // 同时录屏
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("同时录屏").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Switch::new("scrcpy-record")
                            .small()
                            .checked(params.record)
                            .tooltip("投屏同时录制到本地 mp4（scrcpy 原生 -r，落地默认导出目录）")
                            .on_change(move |checked, _, cx| {
                                let _ = weak_rec.update(cx, |view, cx| {
                                    view.update_params(|p| p.record = *checked, cx)
                                });
                            }),
                    ),
            );

        // ---------- 当前设备操作区 ----------
        let weak_start = weak.clone();
        let weak_stop_current = weak.clone();
        let serial_text = self
            .serial
            .clone()
            .unwrap_or_else(|| "未连接设备".to_string());
        let action_row = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(border)
            .child(
                Label::new(format!("当前设备：{serial_text}"))
                    .text_xs()
                    .flex_none(),
            )
            .child(div().flex_1())
            .child(
                Button::new("scrcpy-start")
                    .primary()
                    .small()
                    .icon(IconName::Cast)
                    .label("开始投屏")
                    .disabled(!scrcpy_ready || no_device || current_mirroring)
                    .on_click(move |_, window, cx| {
                        let _ = weak_start.update(cx, |view, cx| {
                            view.start_mirroring(window, cx)
                        });
                    }),
            )
            .when(current_mirroring, |this| {
                let serial_for_stop = serial_text.clone();
                this.child(
                    Button::new("scrcpy-stop-current")
                        .small()
                        .danger()
                        .icon(IconName::Square)
                        .label("停止投屏")
                        .on_click(move |_, window, cx| {
                            let _ = weak_stop_current.update(cx, |view, cx| {
                                view.stop_mirroring(serial_for_stop.clone(), window, cx)
                            });
                        }),
                )
            });

        // ---------- 会话列表 ----------
        let session_rows = sessions
            .iter()
            .enumerate()
            .map(|(ix, (serial, summary, elapsed))| {
                let weak_stop = weak.clone();
                let serial_for_stop = serial.clone();
                h_flex()
                    .id(SharedString::from(format!("scrcpy-session-{ix}")))
                    .w_full()
                    .h(px(32.))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .flex_none()
                            .bg(success),
                    )
                    .child(
                        Label::new(serial.clone())
                            .text_xs()
                            .w(px(180.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(
                        Label::new(summary.clone())
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_1()
                            .min_w(px(120.))
                            .truncate(),
                    )
                    .child(
                        Label::new(format!(
                            "已运行 {:02}:{:02}",
                            elapsed.as_secs() / 60,
                            elapsed.as_secs() % 60
                        ))
                        .text_xs()
                        .text_color(muted_fg)
                        .w(px(90.))
                        .flex_none(),
                    )
                    .child(
                        Button::new(SharedString::from(format!("scrcpy-stop-{ix}")))
                            .ghost()
                            .small()
                            .icon(IconName::Square)
                            .tooltip("停止该设备投屏")
                            .on_click(move |_, window, cx| {
                                let _ = weak_stop.update(cx, |view, cx| {
                                    view.stop_mirroring(serial_for_stop.clone(), window, cx)
                                });
                            }),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let session_count = sessions.len();

        let sessions_panel = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .border_t_1()
            .border_color(border)
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Cast).small().text_color(muted_fg))
                    .child(
                        Label::new(format!("活跃投屏会话（{session_count}）"))
                            .text_xs()
                            .text_color(muted_fg),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(session_rows))
                    .when(session_count == 0, |this| {
                        this.child(
                            v_flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(Icon::new(IconName::Cast).large().text_color(muted_fg))
                                .child(
                                    Label::new("没有进行中的投屏会话")
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                    }),
            );

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(status_row)
            .child(params_row)
            .child(action_row)
            .when_some(status, |this, msg| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            Icon::new(if status_is_error {
                                IconName::CircleAlert
                            } else {
                                IconName::Info
                            })
                            .small()
                            .text_color(if status_is_error { danger } else { muted_fg }),
                        )
                        .child(
                            Label::new(msg.to_string())
                                .text_xs()
                                .text_color(if status_is_error { danger } else { muted_fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
            })
            .child(sessions_panel)
    }
}

/// 未设默认导出目录时的录屏回退目录（下载 → 文档 → 当前目录）。
/// pub：返工 R6 起 Root::start_mirroring_device（设备管理页投屏按钮）复用。
pub fn default_start_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| {
            dirs.download_dir()
                .or_else(|| dirs.document_dir())
                .map(|p| p.to_path_buf())
        })
        .unwrap_or_else(|| PathBuf::from("."))
}
