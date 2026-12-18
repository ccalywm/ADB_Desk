// 模块 G：截图与录屏（第七阶段）。
//
// 形态与设备信息/终端一致（D-014）：实体页面，Root 在 set_module 事件上下文
// 懒创建（KI-012：禁止渲染期创建实体）。
//
// 功能：
// - 截图：exec-out screencap -p（ScreenCaptureService 二进制安全通道）→
//   页面预览（Image::from_bytes 解码）→ 保存（已设默认导出目录直接落地，
//   未设走系统保存对话框，同 Logcat 导出）→ 本次会话历史列表（有界 20 条）；
// - 录屏：时长上限下拉（30/60/180 秒，screenrecord 硬上限 3 分钟）→
//   开始/停止并保存/取消（取消 AlertDialog 二次确认，约束 3.5-2）；
//   录屏中红点 + 已录时长（1 秒展示性 tick，非数据采集轮询）；
//   结束后服务发 NeedPull 事件，页面经 TransferCenter 统一拉取
//   （进度/取消/操作日志复用）；落地后显示路径 + 打开所在目录。
//
// 渲染纪律（KI-011/013/014/025）：只用 v_flex/h_flex；全高行 items_stretch；
// 预览/历史两栏在 1280×800（macOS 默认窗口）下不塌缩：固定栏 min_w 保底、
// flex_1 栏 min_w(px(360.))；对话框在同步事件回调打开（KI-019）。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Context, Entity, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    Window, div, img, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::capture::screenshot_file_name;
use crate::domain::file::human_size;
use crate::services::screen_capture_service::{
    reveal_in_file_manager, CaptureEvent, RecordPhase, ScreenCaptureService,
};
use crate::services::transfer::{TransferCenter, TransferDirection, TransferEvent};

/// 截图历史上限（本次会话，有界缓存约束 3.4-7）。
const HISTORY_LIMIT: usize = 20;

/// 录屏时长上限可选项（秒）。
const RECORD_LIMITS: [u32; 3] = [30, 60, 180];

/// 已保存产物条目（截图或录屏，历史列表共用）。
#[derive(Debug, Clone)]
struct SavedEntry {
    /// 文件名
    name: String,
    /// 本地完整路径
    path: PathBuf,
    /// 字节数
    size: u64,
    /// 保存时刻（本地时间戳）
    time: String,
    /// 是否录屏视频（图标区分）
    is_video: bool,
}

/// 预览状态。
enum PreviewState {
    None,
    /// 已解码图像 + 建议保存文件名 + 原始 PNG 字节（保存用）
    Image {
        image: Arc<Image>,
        suggested_name: String,
        png: Arc<Vec<u8>>,
    },
}

/// 页面实体：截图与录屏。
pub struct CaptureView {
    /// 截图录屏服务（Root 长驻，跨页面存活：录屏不因切页面中断）
    service: Entity<ScreenCaptureService>,
    /// 传输中心（录屏结束自动拉取走统一通道）
    transfers: Entity<TransferCenter>,

    /// 目标设备（跟随全局选择，D-015；录屏进行中服务拒绝切换）
    serial: Option<String>,
    /// 默认导出目录（None = 保存时弹系统对话框）
    export_dir: Option<String>,

    /// 截图预览
    preview: PreviewState,
    /// 本次会话已保存产物历史（新→旧，有界 HISTORY_LIMIT）
    history: Vec<SavedEntry>,
    /// 录屏时长上限（秒）
    record_limit: u32,
    /// 待识别的拉取任务（NeedPull 发起的 TransferCenter 任务 ID）
    pull_task_id: Option<u64>,
    /// 拉取任务的本地目标路径（终态回调传给服务校验完整性）
    pull_local_path: Option<PathBuf>,
    /// 已录时长展示 tick 代际号（录屏开始递增启动循环，结束递增退出）
    tick_generation: u64,
    /// 保存进行中（防重复点击）
    saving: bool,

    _subs: Vec<Subscription>,
}

impl CaptureView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    /// 不需要 Root 反向引用：设备与导出目录由 Root 经 sync 推入（快照语义）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        service: Entity<ScreenCaptureService>,
        transfers: Entity<TransferCenter>,
        serial: Option<String>,
        export_dir: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("截图录屏页创建：目标设备={serial:?}");
        let mut view = Self {
            service: service.clone(),
            transfers: transfers.clone(),
            serial,
            export_dir,
            preview: PreviewState::None,
            history: Vec::new(),
            record_limit: 60,
            pull_task_id: None,
            pull_local_path: None,
            tick_generation: 0,
            saving: false,
            _subs: Vec::new(),
        };
        // 服务 serial 由 Root 在创建后经 sync 同步（set_module 事件上下文）
        // 服务状态 → 页面刷新；截图完成 → 解码预览；NeedPull → 发起拉取
        view._subs.push(cx.subscribe_in(
            &service,
            window,
            |this, _, event: &CaptureEvent, window, cx| match event {
                CaptureEvent::StatusChanged => {
                    // 录屏会话结束（进入拉取或清理）时停掉时长 tick
                    let recording = this.service.read(cx).is_recording();
                    if !recording {
                        this.tick_generation += 1;
                    }
                    cx.notify();
                }
                CaptureEvent::ScreenshotTaken => {
                    this.load_preview_from_service(cx);
                    crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!(
                            "截图完成（设备 {}）",
                            this.serial.as_deref().unwrap_or("?")
                        ),
                    );
                }
                CaptureEvent::NeedPull {
                    serial,
                    remote,
                    local_name,
                } => {
                    this.start_pull(serial.clone(), remote.clone(), local_name.clone(), cx);
                }
            },
        ));
        // 传输任务终态 → 识别自己发起的录屏拉取任务，通知服务收尾
        view._subs.push(cx.subscribe_in(
            &transfers,
            window,
            |this, _, event: &TransferEvent, _, cx| {
                if let TransferEvent::TaskFinished {
                    task_id,
                    direction,
                    succeeded,
                    ..
                } = event
                {
                    if *direction == TransferDirection::Download
                        && this.pull_task_id == Some(*task_id)
                    {
                        this.pull_task_id = None;
                        if let Some(local_path) = this.pull_local_path.take() {
                            this.service.update(cx, |svc, cx| {
                                svc.pull_finished(*succeeded, local_path, cx)
                            });
                        }
                        cx.notify();
                    }
                }
            },
        ));
        view
    }

    /// 同步全局状态（Root observe/select_device/set_export_dir 回调，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, export_dir: Option<String>, cx: &mut Context<Self>) {
        self.serial = serial.clone();
        self.export_dir = export_dir;
        // 录屏进行中服务内部会拒绝切换并给出提示
        self.service.update(cx, |svc, cx| svc.set_serial(serial, cx));
        cx.notify();
    }

    // ---- 截图 ----

    /// 从服务读取最新 PNG 字节并解码为预览图像。
    fn load_preview_from_service(&mut self, cx: &mut Context<Self>) {
        let (png, serial) = {
            let svc = self.service.read(cx);
            (
                svc.latest_screenshot().map(|v| v.to_vec()),
                svc.serial().map(|s| s.to_string()),
            )
        };
        let Some(png) = png else { return };
        // Image::from_bytes 返回 Image 本体（解码失败为内部错误状态，不崩溃）
        let image = Image::from_bytes(ImageFormat::Png, png.clone());
        let name = screenshot_file_name(
            serial.as_deref().unwrap_or("device"),
            unix_now_secs(),
        );
        self.preview = PreviewState::Image {
            image: Arc::new(image),
            suggested_name: name,
            png: Arc::new(png),
        };
        cx.notify();
    }

    /// 保存当前预览截图：已设默认导出目录直接落地；未设走系统保存对话框
    /// （对话框由 gpui prompt_for_new_path 原生提供，异步等待无 KI-019 问题）。
    fn save_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let (png, suggested) = match &self.preview {
            PreviewState::Image {
                png,
                suggested_name,
                ..
            } => (png.clone(), suggested_name.clone()),
            PreviewState::None => {
                crate::services::operation_log::notify_warn(window, cx, "没有可保存的截图");
                return;
            }
        };
        if let Some(dir) = self.export_dir.clone() {
            let target = PathBuf::from(&dir).join(&suggested);
            self.saving = true;
            cx.notify();
            let write_target = target.clone();
            let write_png = png.clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some(parent) = write_target.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        std::fs::write(&write_target, &write_png[..])
                    })
                    .await;
                let size = png.len() as u64;
                let _ = this.update_in(cx, |view, window, cx| {
                    view.saving = false;
                    match result {
                        Ok(()) => {
                            view.push_history(&target, size, false);
                            crate::services::operation_log::notify_success(
                                window,
                                cx,
                                format!("截图已保存：{}", target.display()),
                            );
                        }
                        Err(err) => {
                            crate::services::operation_log::notify_error(
                                window,
                                cx,
                                format!("保存截图失败：{err}"),
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            // 未设默认目录：系统保存对话框（起始目录 = 下载/文档，同 Logcat 导出）
            let start_dir = default_start_dir();
            let receiver = cx.prompt_for_new_path(&start_dir, Some(&suggested));
            self.saving = true;
            cx.notify();
            cx.spawn(async move |this, cx| {
                let path = match receiver.await {
                    Ok(Ok(Some(path))) => path,
                    _ => {
                        // 取消或对话框失败：静默恢复
                        let _ = this.update(cx, |view, cx| {
                            view.saving = false;
                            cx.notify();
                        });
                        return;
                    }
                };
                let write_path = path.clone();
                let size = png.len() as u64;
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some(parent) = write_path.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        std::fs::write(&write_path, &png[..])
                    })
                    .await;
                let _ = this.update_in(cx, |view, window, cx| {
                    view.saving = false;
                    match result {
                        Ok(()) => {
                            view.push_history(&path, size, false);
                            crate::services::operation_log::notify_success(
                                window,
                                cx,
                                format!("截图已保存：{}", path.display()),
                            );
                        }
                        Err(err) => {
                            crate::services::operation_log::notify_error(
                                window,
                                cx,
                                format!("保存截图失败：{err}"),
                            );
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// 历史条目入列（有界：超出丢弃最旧）。
    fn push_history(&mut self, path: &PathBuf, size: u64, is_video: bool) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.history.insert(
            0,
            SavedEntry {
                name,
                path: path.clone(),
                size,
                time: crate::services::operation_log::local_timestamp(),
                is_video,
            },
        );
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop();
        }
    }

    // ---- 录屏 ----

    /// 开始录屏 + 启动已录时长 tick 循环。
    fn start_recording(&mut self, cx: &mut Context<Self>) {
        let limit = self.record_limit;
        self.service
            .update(cx, |svc, cx| svc.start_recording(limit, cx));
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
                        if !service.read(cx).is_recording() {
                            return false;
                        }
                        cx.notify(); // 仅刷新已录时长显示（展示性 tick）
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// 取消录屏确认对话框（约束 3.5-2；同步事件回调中打开，KI-019）。
    fn confirm_cancel_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            alert
                .title("取消录屏？")
                .width(px(440.))
                .description(
                    "本次录屏内容将被丢弃，设备端临时文件会被删除，且不可恢复。",
                )
                .show_cancel(true)
                .ok_text("取消录屏")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |view, cx| {
                        view.service
                            .update(cx, |svc, cx| svc.cancel_recording(cx));
                    });
                    true
                })
        });
    }

    /// 录屏结束：经 TransferCenter 拉取到本地（进度/取消/操作日志统一通道）。
    /// 目标目录：已设默认导出目录用之；未设回退下载/文档目录（录屏是后台
    /// 自动收尾流程，不宜中途弹系统对话框打断）。
    fn start_pull(&mut self, serial: String, remote: String, local_name: String, cx: &mut Context<Self>) {
        let dir = self
            .export_dir
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(default_start_dir);
        let local_path = dir.join(&local_name);
        tracing::info!(
            "录屏拉取任务已创建：→ {}",
            local_path.display()
        );
        self.pull_local_path = Some(local_path);
        let transfers = self.transfers.clone();
        let task_id = transfers.update(cx, |center, cx| {
            center.download(serial, remote, dir, Some(local_name), false, cx)
        });
        self.pull_task_id = Some(task_id);
        cx.notify();
    }

    // ---- 渲染 ----
}

impl Render for CaptureView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;

        let weak = cx.weak_entity();
        let no_device = self.serial.is_none();
        let saving = self.saving;

        // 服务状态快照（渲染期只读其它实体合法；自身状态用字段）
        let (capture_busy, record, last_result, status, status_is_error) = {
            let svc = self.service.read(cx);
            (
                svc.capture_busy(),
                svc.record().cloned(),
                svc.last_result().cloned(),
                svc.status_message().cloned(),
                svc.status_is_error(),
            )
        };
        let recording_active = matches!(
            record.as_ref().map(|r| r.phase),
            Some(RecordPhase::Recording) | Some(RecordPhase::Stopping) | Some(RecordPhase::Cancelling)
        );
        let pulling = matches!(record.as_ref().map(|r| r.phase), Some(RecordPhase::Pulling));
        let busy = capture_busy || recording_active || pulling;

        // ---------- 左栏：截图预览 ----------
        let weak_shot = weak.clone();
        let weak_save = weak.clone();
        let preview_area = v_flex()
            .flex_1()
            // KI-025：flex_1 栏内含图像，必须 min_w 保底防塌缩
            .min_w(px(360.))
            .h_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            // 预览标题行 + 操作按钮
            .child(
                h_flex()
                    .w_full()
                    .h(px(38.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Camera).small().text_color(muted_fg))
                    .child(
                        Label::new("屏幕截图")
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("capture-shot")
                            .primary()
                            .small()
                            .icon(IconName::Camera)
                            .label(if capture_busy { "截图中…" } else { "截图" })
                            .disabled(busy || no_device)
                            .tooltip("截取当前设备屏幕（adb exec-out screencap）")
                            .on_click(move |_, _, cx| {
                                let weak = weak_shot.clone();
                                let _ = weak.update(cx, |view, cx| {
                                    view.service
                                        .update(cx, |svc, cx| svc.take_screenshot(cx));
                                });
                            }),
                    )
                    .child(
                        Button::new("capture-save")
                            .small()
                            .icon(IconName::Save)
                            .label("保存到…")
                            .disabled(saving || !matches!(self.preview, PreviewState::Image { .. }))
                            .tooltip("保存当前预览截图（已设默认导出目录时直接落地）")
                            .on_click(move |_, window, cx| {
                                let _ = weak_save.update(cx, |view, cx| {
                                    view.save_screenshot(window, cx)
                                });
                            }),
                    ),
            )
            // 预览主体
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_3()
                    .overflow_hidden()
                    .child(match &self.preview {
                        PreviewState::Image { image, .. } => div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(image.clone()).max_w(px(640.)).max_h(px(520.)))
                            .into_any_element(),
                        PreviewState::None => v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(Icon::new(IconName::Image).large().text_color(muted_fg))
                            .child(
                                Label::new(if no_device {
                                    "没有可用的在线设备"
                                } else {
                                    "点击「截图」获取当前设备屏幕"
                                })
                                .text_xs()
                                .text_color(muted_fg),
                            )
                            .into_any_element(),
                    }),
            );

        // ---------- 右栏：录屏 + 历史 ----------
        let weak_start = weak.clone();
        let weak_stop = weak.clone();
        let weak_cancel = weak.clone();
        let weak_limit = weak.clone();
        let record_limit = self.record_limit;

        // 录屏状态行
        let record_status_row = if let Some(rec) = &record {
            let elapsed = rec.started_at.elapsed();
            let phase_text = match rec.phase {
                RecordPhase::Recording => format!(
                    "录屏中 {:02}:{:02} / 上限 {} 秒",
                    elapsed.as_secs() / 60,
                    elapsed.as_secs() % 60,
                    rec.time_limit
                ),
                RecordPhase::Stopping => "正在停止（收尾中）…".to_string(),
                RecordPhase::Cancelling => "正在取消…".to_string(),
                RecordPhase::Pulling => "正在拉取到本地…".to_string(),
            };
            let is_stopping = rec.phase != RecordPhase::Recording;
            Some(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .child(
                        // 录制红点（收尾/拉取阶段转为警示色）
                        div()
                            .size(px(10.))
                            .rounded_full()
                            .flex_none()
                            .bg(if rec.phase == RecordPhase::Recording {
                                danger
                            } else {
                                cx.theme().warning
                            }),
                    )
                    .child(
                        Label::new(phase_text)
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when(!is_stopping, |this| {
                        this.child(
                            Button::new("record-stop")
                                .primary()
                                .small()
                                .icon(IconName::Square)
                                .label("停止并保存")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_stop.update(cx, |view, cx| {
                                        view.service.update(cx, |svc, cx| svc.stop_recording(cx));
                                    });
                                }),
                        )
                        .child(
                            Button::new("record-cancel")
                                .small()
                                .danger()
                                .label("取消")
                                .tooltip("丢弃本次录屏并清理设备端临时文件（二次确认）")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_cancel.update(cx, |view, cx| {
                                        view.confirm_cancel_recording(window, cx)
                                    });
                                }),
                        )
                    })
                    .into_any_element(),
            )
        } else if let Some(result) = &last_result {
            let path = result.local_path.clone();
            Some(
                v_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Check).small().text_color(success))
                            .child(
                                Label::new(format!(
                                    "录屏已保存（时长 {:.0} 秒）",
                                    result.duration.as_secs_f32()
                                ))
                                .text_xs()
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(
                                Label::new(path.display().to_string())
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(
                                Button::new("record-open-dir")
                                    .ghost()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .tooltip("在文件管理器中打开所在目录")
                                    .on_click(move |_, _, _cx| {
                                        reveal_in_file_manager(&path);
                                    }),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let record_panel = v_flex()
            .w_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(
                h_flex()
                    .w_full()
                    .h(px(38.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Video).small().text_color(muted_fg))
                    .child(
                        Label::new("屏幕录屏")
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(div().flex_1())
                    // 时长上限下拉（录屏中禁用）
                    .child(
                        Button::new("record-limit")
                            .ghost()
                            .small()
                            .icon(IconName::Timer)
                            .label(format!("{record_limit} 秒"))
                            .dropdown_caret(true)
                            .disabled(busy)
                            .tooltip("录屏时长上限（screenrecord 最长 3 分钟，到时自动结束并保存）")
                            .dropdown_menu(move |menu: PopupMenu, _, _| {
                                let mut menu = menu.min_w(px(120.));
                                for limit in RECORD_LIMITS {
                                    let weak = weak_limit.clone();
                                    let is_current = limit == record_limit;
                                    menu = menu.item(
                                        PopupMenuItem::new(format!(
                                            "{}{limit} 秒",
                                            if is_current { "✓ " } else { "" }
                                        ))
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.record_limit = limit;
                                                cx.notify();
                                            });
                                        }),
                                    );
                                }
                                menu
                            }),
                    )
                    .child(
                        Button::new("record-start")
                            .primary()
                            .small()
                            .icon(IconName::Video)
                            .label("开始录屏")
                            .disabled(busy || no_device)
                            .on_click(move |_, _, cx| {
                                let _ = weak_start.update(cx, |view, cx| {
                                    view.start_recording(cx)
                                });
                            }),
                    ),
            )
            .when_some(record_status_row, |this, row| this.child(row))
            .when(pulling || recording_active, |this| {
                // 拉取/收尾阶段的提示行（进度细节在底部「任务进度」面板）
                this.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .pb_1()
                        .child(
                            Label::new("拉取进度见底部「任务进度」面板")
                                .text_xs()
                                .text_color(muted_fg),
                        ),
                )
            });

        // 历史列表（有界 20 条）
        let history_rows = self
            .history
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                let weak_repreview = weak.clone();
                let path = entry.path.clone();
                let preview_path = path.clone();
                let is_video = entry.is_video;
                h_flex()
                    .id(SharedString::from(format!("capture-history-{ix}")))
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(if is_video {
                            IconName::Video
                        } else {
                            IconName::Image
                        })
                        .small()
                        .text_color(if is_video {
                            gpui::hsla(0.75, 0.6, 0.6, 1.0)
                        } else {
                            gpui::hsla(0.9, 0.6, 0.6, 1.0)
                        })
                        .flex_none(),
                    )
                    .child(
                        Label::new(entry.name.clone())
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Label::new(human_size(entry.size))
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(64.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(
                        Label::new(entry.time.clone())
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(128.))
                            .flex_none()
                            .truncate(),
                    )
                    .when(!is_video, |this| {
                        this.child(
                            Button::new(SharedString::from(format!("hist-preview-{ix}")))
                                .ghost()
                                .small()
                                .icon(IconName::Eye)
                                .tooltip("重新预览")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_repreview.update(cx, |view, cx| {
                                        view.repreview(&preview_path, cx)
                                    });
                                }),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("hist-open-{ix}")))
                            .ghost()
                            .small()
                            .icon(IconName::FolderOpen)
                            .tooltip("在文件管理器中打开所在目录")
                            .on_click(move |_, _, _cx| {
                                reveal_in_file_manager(&path);
                            }),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let history_panel = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::ClockArrowLeft).small().text_color(muted_fg))
                    .child(
                        Label::new(format!("本次会话已保存（{}）", self.history.len()))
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
                    .child(v_flex().w_full().children(history_rows))
                    .when(self.history.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .child(
                                    Label::new("保存的截图与录屏会出现在这里")
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                    }),
            );

        // ---------- 右栏容器 ----------
        // KI-025：右栏固定 400px；1280 窗口下左栏 = 1280−220−32−400−16 ≈ 612px
        // > min_w(360)，不塌缩
        let right_pane = v_flex()
            .w(px(400.))
            .flex_none()
            .h_full()
            .gap_2()
            .child(record_panel)
            .child(history_panel);

        // ---------- 主体 ----------
        v_flex()
            .size_full()
            .bg(theme_bg)
            // 状态消息条
            .when_some(status, |this, msg| {
                this.child(
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px_3()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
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
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    .child(preview_area)
                    .child(right_pane),
            )
    }
}

impl CaptureView {
    /// 历史截图重新预览（从磁盘读取解码；文件被移动/删除时中文提示）。
    fn repreview(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        let path = path.clone();
        let path_for_read = path.clone();
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_executor()
                .spawn(async move { std::fs::read(&path_for_read) })
                .await;
            let _ = this.update(cx, |view, cx| {
                match bytes {
                    Ok(bytes) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        let image = Image::from_bytes(ImageFormat::Png, bytes.clone());
                        view.preview = PreviewState::Image {
                            image: Arc::new(image),
                            suggested_name: name,
                            png: Arc::new(bytes),
                        };
                    }
                    Err(err) => {
                        tracing::warn!("读取历史截图失败：{err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// 未设默认导出目录时的回退目录（下载 → 文档 → 当前目录，同 Logcat 导出）。
fn default_start_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| {
            dirs.download_dir()
                .or_else(|| dirs.document_dir())
                .map(|p| p.to_path_buf())
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 当前 UNIX 时间戳（秒）。
fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
