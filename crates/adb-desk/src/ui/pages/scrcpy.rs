// 模块 I：scrcpy 投屏（第八阶段；返工 R6 阶段 2 并入模块 G 截图与录屏）。
//
// 形态（D-014）：实体页面，Root 在 set_module 事件上下文懒创建（KI-012）。
// 仅集成官方 scrcpy 可执行程序（禁止重写协议），投屏窗口由 scrcpy 自己创建，
// 本页面负责参数、会话生命周期与状态展示。
//
// 返工 R6 阶段 2 合并单页：
// - 多设备宫格：遍历全部在线设备，每格 screencap 缩略图 + 复选框；
//   3/5/10 秒定时刷新（默认 5，自动刷新默认开 + 可暂停 + 立即刷新，
//   代际号 + inflight 防堆积 + 离页 deactivate，复用 device_info 模式）；
//   宫格缩略图由页面层直接持 AdbService 按 serial 调 exec-out screencap
//   （D-028 二进制安全通道）——ScreenCaptureService.latest_screenshot
//   只存一份且绑定单 serial，不适合多设备；
// - 多选/单选投屏：ScrcpyService::start 按 serial 独立会话，循环调用；
// - 截图/录屏全部能力保留：截图预览+保存、screenrecord+moov 校验+
//   NeedPull→TransferCenter 拉取闭环、历史 20 条、取消二次确认；
// - 投屏参数（分辨率/码率/fps/只读/静音/同时录屏/宫格刷新）移设置模块。
//
// 会话语义：scrcpy 窗口独立于应用窗口——切走页面/最小化应用投屏继续
// （与传输任务同语义）；多设备多会话互不干扰；用户直接关 scrcpy 窗口
// 会话自动移除（流消费 Exit 驱动，非轮询）。
//
// 渲染纪律（KI-011/019/025/029/031）：渲染期只读服务实体、禁 read_with Root；
// WeakEntity::update 只在事件回调；卡片点击「设为当前设备」直接 root.update
// （不经本页实体 lease——select_device 会反向 sync 本页，经 view.update 中转
// 会二次 lease 闪退，KI-031）；对话框同步事件回调打开；v_flex/h_flex、
// 行内元素 min_w 保底，1280×800 不塌缩。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Context, Entity, Image, ImageFormat, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, WeakEntity, Window, div, img, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::ScrcpyConfig;
use crate::domain::capture::{is_png, recording_file_name, screenshot_file_name};
use crate::domain::device::DeviceState;
use crate::domain::file::human_size;
use crate::domain::scrcpy::{params_summary, ScrcpyParams};
use crate::services::adb::AdbService;
use crate::services::device_service::DeviceService;
use crate::services::screen_capture_service::{
    reveal_in_file_manager, CaptureEvent, RecordPhase, ScreenCaptureService,
};
use crate::services::scrcpy_service::{ScrcpyEvent, ScrcpyService};
use crate::services::transfer::{TransferCenter, TransferDirection, TransferEvent};
use crate::ui::pages::ModulePage;
use crate::ui::root::Root;

/// 宫格刷新间隔可选项（秒；R6 决策③：3/5/10，默认 5）。
const GRID_INTERVAL_OPTIONS: [u32; 3] = [3, 5, 10];

/// 宫格缩略图 screencap 超时（PNG 数 MB，无线设备留足余量，同截图服务）。
const GRID_SCREENCAP_TIMEOUT: Duration = Duration::from_secs(30);

/// 截图历史上限（本次会话，有界缓存约束 3.4-7；自 capture.rs 迁移）。
const HISTORY_LIMIT: usize = 20;

/// 录屏时长上限可选项（秒；自 capture.rs 迁移）。
const RECORD_LIMITS: [u32; 3] = [30, 60, 180];

/// 已保存产物条目（截图或录屏，历史列表共用；自 capture.rs 迁移）。
#[derive(Debug, Clone)]
struct SavedEntry {
    name: String,
    path: PathBuf,
    size: u64,
    time: String,
    is_video: bool,
}

/// 将 PNG 字节解码为 `RenderImage`（在后台执行器运行）。
///
/// 闪烁根因（用户 2026-12-25）：此前把 `Image::from_bytes` 直接交给
/// `img(Arc<Image>)`，gpui-pre 走 `Window::use_asset` 异步解码——替换后的
/// 第一帧（乃至解码完成前的若干帧）`use_asset` 返回 None，图片区域回落为
/// 空白背景，刷新就闪一下。改为先在后台执行器解码为 `RenderImage`，成功
/// 后主线程一次性替换 `Arc<RenderImage>`，`img(Arc<RenderImage>)` 在
/// paint 阶段同步命中 `ImageSource::Render`，旧图到新图同帧衔接，实现无感
/// 替换。解码失败保留旧图（不切空白）。
fn decode_png_render(
    bytes: Vec<u8>,
    svg_renderer: gpui::SvgRenderer,
) -> Result<Arc<RenderImage>, String> {
    let image = Image::from_bytes(ImageFormat::Png, bytes);
    image
        .to_image_data(svg_renderer)
        .map_err(|err| format!("PNG 解码失败：{err}"))
}

/// 截图预览状态（自 capture.rs 迁移）。
enum PreviewState {
    None,
    Image {
        /// 预解码后的位图（`img(Arc<RenderImage>)` 同步绘制，替换无闪烁）
        render: Arc<RenderImage>,
        suggested_name: String,
        png: Arc<Vec<u8>>,
    },
}

/// 宫格单元（每在线设备一格；缩略图仅内存展示，不落盘）。
#[derive(Default)]
struct GridCell {
    /// 已预解码缩略图（None = 尚未成功刷新）
    image: Option<Arc<RenderImage>>,
    /// 最近成功刷新时刻（本地时间戳展示）
    updated: Option<String>,
    /// 最近失败原因（中文 + 原始信息；成功时清空）
    error: Option<String>,
}

/// 页面实体：scrcpy 投屏（含截图录屏，返工 R6 阶段 2 合并）。
pub struct ScrcpyView {
    /// scrcpy 服务（Root 长驻：会话跨页面存活）
    service: Entity<ScrcpyService>,
    /// 截图录屏服务（Root 长驻：录屏跨页面存活；绑定全局当前设备）
    capture: Entity<ScreenCaptureService>,
    /// 传输中心（录屏结束自动拉取走统一通道）
    transfers: Entity<TransferCenter>,
    /// 设备服务（宫格数据源：在线设备列表）
    devices: Entity<DeviceService>,
    /// ADB 服务（宫格 screencap 按 serial 直调，不经截图服务）
    adb: AdbService,
    /// Root 弱引用（跳设置页/设为当前设备/参数持久化；仅事件回调 update）
    root: WeakEntity<Root>,

    /// 当前全局设备（截图/录屏目标，跟随全局选择 D-015）
    serial: Option<String>,
    /// 默认导出目录（截图保存/录屏落地位置）
    export_dir: Option<String>,

    /// 投屏参数（来自配置；页面只改宫格刷新两项，其余在设置页维护）
    params: ScrcpyConfig,
    /// 会话时长 + 录屏时长展示 tick 代际号（任一活跃时每秒 notify）
    tick_generation: u64,

    // ---- 宫格（返工 R6 阶段 2）----
    /// serial → 缩略图单元
    grid_cells: HashMap<String, GridCell>,
    /// 勾选待投屏的设备
    grid_selected: HashSet<String>,
    /// 宫格刷新代际号（暂停/离页/间隔变更时递增停旧循环）
    grid_generation: u64,
    /// 一轮宫格刷新进行中（防堆积：上一轮未完成跳过本轮）
    grid_inflight: bool,
    /// 宫格刷新进行中（立即刷新按钮禁用态展示）
    grid_loading: bool,

    // ---- 截图录屏（自 capture.rs 迁移）----
    preview: PreviewState,
    history: Vec<SavedEntry>,
    record_limit: u32,
    /// 待识别的拉取任务（NeedPull 发起的 TransferCenter 任务 ID）
    pull_task_id: Option<u64>,
    /// 拉取任务的本地目标路径（终态回调传给服务校验完整性）
    pull_local_path: Option<PathBuf>,
    saving: bool,

    _subs: Vec<Subscription>,
}

impl ScrcpyView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        service: Entity<ScrcpyService>,
        capture: Entity<ScreenCaptureService>,
        transfers: Entity<TransferCenter>,
        devices: Entity<DeviceService>,
        adb: AdbService,
        root: WeakEntity<Root>,
        serial: Option<String>,
        export_dir: Option<String>,
        params: ScrcpyConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("scrcpy 投屏页创建（含截图录屏）：目标设备={serial:?}");
        let mut view = Self {
            service: service.clone(),
            capture: capture.clone(),
            transfers: transfers.clone(),
            devices: devices.clone(),
            adb,
            root,
            serial: serial.clone(),
            export_dir,
            params: params.clone(),
            tick_generation: 0,
            grid_cells: HashMap::new(),
            grid_selected: HashSet::new(),
            grid_generation: 0,
            grid_inflight: false,
            grid_loading: false,
            preview: PreviewState::None,
            history: Vec::new(),
            record_limit: 60,
            pull_task_id: None,
            pull_local_path: None,
            saving: false,
            _subs: Vec::new(),
        };
        if let Some(serial) = &serial {
            view.grid_selected.insert(serial.clone());
        }
        // scrcpy 会话变化 → 刷新 + 时长 tick 联动
        view._subs.push(cx.subscribe(&service, |this, _, _event: &ScrcpyEvent, cx| {
            this.ensure_tick_loop(cx);
            cx.notify();
        }));
        // 截图录屏服务事件（subscribe_in 需 window，同原 capture.rs）
        view._subs.push(cx.subscribe_in(
            &capture,
            window,
            |this, _, event: &CaptureEvent, window, cx| match event {
                CaptureEvent::StatusChanged => {
                    this.ensure_tick_loop(cx);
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
                            this.capture.update(cx, |svc, cx| {
                                svc.pull_finished(*succeeded, local_path, cx)
                            });
                        }
                        cx.notify();
                    }
                }
            },
        ));
        // 设备列表变化 → 清理离线设备的宫格单元与勾选（渲染期不改状态）
        view._subs
            .push(cx.subscribe(&devices, |this, devices, _event, cx| {
                let online: HashSet<String> = {
                    let devs = devices.read(cx);
                    devs.devices()
                        .iter()
                        .filter(|d| d.state == DeviceState::Online)
                        .map(|d| d.serial.clone())
                        .collect()
                };
                this.prune_grid(&online, cx);
                cx.notify();
            }));
        view.ensure_tick_loop(cx);
        // 进页按开关启动定时循环 + 立即刷一轮宫格（R6 决策③默认开；
        // 顺序：先 spawn_grid_loop 递增代际号，refresh_grid 再捕获——
        // 反序会让首轮刷新被代际号检查误杀）
        view.spawn_grid_loop(cx);
        view.refresh_grid(cx);
        view
    }

    /// 同步全局状态（Root observe/select_device/set_export_dir 回调，非渲染期）。
    pub fn sync(
        &mut self,
        serial: Option<String>,
        export_dir: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.serial = serial.clone();
        self.export_dir = export_dir;
        // 录屏进行中服务内部会拒绝切换并给出提示
        self.capture
            .update(cx, |svc, cx| svc.set_serial(serial, cx));
        cx.notify();
    }

    /// 再次进入页面：同步 + 恢复宫格自动刷新（同 device_info activate 模式）。
    pub fn activate(
        &mut self,
        serial: Option<String>,
        export_dir: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.sync(serial, export_dir, cx);
        self.ensure_tick_loop(cx);
        self.spawn_grid_loop(cx);
        if self.params.grid_auto_refresh {
            self.refresh_grid(cx);
        }
    }

    /// 离开页面：停宫格采集循环（约束 3.4-9 非当前页面不采集数据；
    /// 投屏/录屏会话在长驻服务里不受影响，展示 tick 循环自行按活跃态退出）。
    pub fn deactivate(&mut self, _cx: &mut Context<Self>) {
        self.grid_generation += 1;
        self.grid_inflight = false;
        self.grid_loading = false;
    }

    /// 设置页参数变更推送（Root::set_scrcpy_params → 本方法；
    /// 宫格开关/间隔变化时重启循环应用新值）。
    pub fn apply_params(&mut self, params: ScrcpyConfig, cx: &mut Context<Self>) {
        let grid_changed = params.grid_auto_refresh != self.params.grid_auto_refresh
            || params.grid_refresh_secs != self.params.grid_refresh_secs;
        self.params = params;
        if grid_changed {
            // 先重启循环（递增代际号）再刷新，避免在途刷新被误杀
            self.spawn_grid_loop(cx);
            if self.params.grid_auto_refresh {
                self.refresh_grid(cx);
            }
        }
        cx.notify();
    }

    // ---- 宫格 ----

    /// 清理离线/移除设备的宫格单元与勾选（设备列表事件回调，非渲染期）。
    /// 移除单元时同步释放其缩略图在窗口 sprite atlas 中的纹理（KI-035；
    /// 现为预解码 RenderImage，不经 App 资源缓存，直接 drop_image 回收）。
    fn prune_grid(&mut self, online: &HashSet<String>, cx: &mut Context<Self>) {
        let removed: Vec<String> = self
            .grid_cells
            .keys()
            .filter(|serial| !online.contains(*serial))
            .cloned()
            .collect();
        for serial in removed {
            if let Some(cell) = self.grid_cells.remove(&serial) {
                if let Some(image) = cell.image {
                    cx.drop_image(image, None);
                }
            }
        }
        self.grid_selected.retain(|serial| online.contains(serial));
    }

    /// 宫格定时刷新循环（代际号防竞态 + inflight 防堆积，
    /// 复用 device_info::spawn_auto_refresh 模式；暂停=代际号递增不重启）。
    fn spawn_grid_loop(&mut self, cx: &mut Context<Self>) {
        self.grid_generation += 1;
        // 代际号已变：在途刷新到达检查点会自行退出（不碰状态），
        // 此处统一复位 inflight——否则暂停再开启时 refresh_grid
        // 会因残留的 inflight=true 永远早退（卡死）
        self.grid_inflight = false;
        self.grid_loading = false;
        if !self.params.grid_auto_refresh {
            return;
        }
        let generation = self.grid_generation;
        let interval = Duration::from_secs(self.params.grid_refresh_secs.clamp(3, 60) as u64);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.grid_generation != generation || !view.params.grid_auto_refresh {
                            return false;
                        }
                        // 上一轮未完成时跳过本轮（防命令堆积）
                        if !view.grid_inflight {
                            view.refresh_grid(cx);
                        }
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

    /// 刷新一轮宫格：逐台在线设备 exec-out screencap（顺序执行，
    /// 每张到达即更新对应格子——增量可见；inflight 期间重复调用忽略）。
    fn refresh_grid(&mut self, cx: &mut Context<Self>) {
        if self.grid_inflight {
            return;
        }
        let serials: Vec<String> = self
            .devices
            .read(cx)
            .devices()
            .iter()
            .filter(|d| d.state == DeviceState::Online)
            .map(|d| d.serial.clone())
            .collect();
        if serials.is_empty() {
            return;
        }
        self.grid_inflight = true;
        self.grid_loading = true;
        let generation = self.grid_generation;
        let adb = self.adb.clone();
        let svg_renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            for serial in serials {
                let result = adb
                    .run_bytes_for_device(
                        &serial,
                        &["exec-out", "screencap", "-p"],
                        GRID_SCREENCAP_TIMEOUT,
                    )
                    .await;
                // 先在后台执行器把 PNG 解码为 RenderImage（不阻塞 UI 线程），
                // 成功后再主线程原子替换 → 旧图到新图同帧衔接、无空白帧闪烁
                let decoded: Result<Result<Arc<RenderImage>, String>, String> = match result {
                    Ok(out) if out.code == Some(0) && is_png(&out.stdout) => {
                        let png = out.stdout;
                        let renderer = svg_renderer.clone();
                        Ok(cx
                            .background_executor()
                            .spawn(async move { decode_png_render(png, renderer) })
                            .await)
                    }
                    Ok(out) => Err(format!(
                        "screencap 失败（退出码 {:?}）：{}",
                        out.code,
                        tail_chars(out.stderr.trim(), 200)
                    )),
                    Err(err) => Err(format!("screencap 失败：{err}")),
                };
                let alive = this
                    .update(cx, |view, cx| {
                        if view.grid_generation != generation {
                            return false; // 暂停/离页：中途退出
                        }
                        let cell = view.grid_cells.entry(serial.clone()).or_default();
                        match decoded {
                            Ok(Ok(render_image)) => {
                                // 直接替换预解码位图；旧纹理交由 drop_image 回收
                                // （KI-035，防每轮刷新新增驻留位图）
                                if let Some(old) = cell.image.replace(render_image) {
                                    cx.drop_image(old, None);
                                }
                                cell.updated =
                                    Some(crate::services::operation_log::local_timestamp());
                                cell.error = None;
                            }
                            Ok(Err(decode_err)) => {
                                // 解码失败保留旧图，只更新错误信息（避免闪空白）
                                cell.error = Some(decode_err);
                            }
                            Err(err) => {
                                cell.error = Some(err);
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    // 代际号已变（暂停/离页）：直接退出。不碰 inflight——
                    // 新一轮循环可能已开始并置位，复位会造成重复刷新；
                    // deactivate/apply_params 负责按新状态复位标志。
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| {
                view.grid_inflight = false;
                view.grid_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// 勾选切换（复选框回调）。
    fn toggle_grid_select(&mut self, serial: String, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.grid_selected.insert(serial);
        } else {
            self.grid_selected.remove(&serial);
        }
        cx.notify();
    }

    // ---- 投屏会话 ----

    /// 启动单台设备投屏（已在投屏返回 false）。record 开关开启时组装
    /// 录屏路径（export_dir 未设回退下载/文档目录）。
    fn mirror_one(&mut self, serial: &str, cx: &mut Context<Self>) -> bool {
        if self.service.read(cx).is_mirroring(serial) {
            return false;
        }
        let record_path = if self.params.record {
            let dir = self
                .export_dir
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(default_start_dir);
            let now_secs = unix_now_secs();
            Some(
                dir.join(recording_file_name(serial, now_secs))
                    .to_string_lossy()
                    .to_string(),
            )
        } else {
            None
        };
        let params = ScrcpyParams {
            max_size: self.params.max_size,
            bit_rate_mbps: self.params.bit_rate_mbps,
            max_fps: self.params.max_fps,
            no_control: self.params.no_control,
            no_audio: self.params.no_audio,
            record_path,
        };
        let started = serial.to_string();
        self.service
            .update(cx, |svc, cx| svc.start(started, params, cx));
        true
    }

    /// 多选投屏（工具栏「投屏所选设备」：勾选集合中未投屏的逐台启动，
    /// ScrcpyService::start 按 serial 独立会话）。
    fn start_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let online: HashSet<String> = self
            .devices
            .read(cx)
            .devices()
            .iter()
            .filter(|d| d.state == DeviceState::Online)
            .map(|d| d.serial.clone())
            .collect();
        let targets: Vec<String> = self
            .grid_selected
            .iter()
            .filter(|s| online.contains(*s))
            .cloned()
            .collect();
        if targets.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "请先勾选要投屏的设备");
            return;
        }
        let summary = params_summary(&ScrcpyParams {
            max_size: self.params.max_size,
            bit_rate_mbps: self.params.bit_rate_mbps,
            max_fps: self.params.max_fps,
            no_control: self.params.no_control,
            no_audio: self.params.no_audio,
            record_path: None,
        });
        let mut started = 0usize;
        let mut skipped = 0usize;
        for serial in &targets {
            if self.mirror_one(serial, cx) {
                started += 1;
                tracing::info!("启动投屏：{serial}（{summary}）");
            } else {
                skipped += 1;
            }
        }
        let tail = if skipped > 0 {
            format!("，{skipped} 台已在投屏中跳过")
        } else {
            String::new()
        };
        if started > 0 {
            crate::services::operation_log::notify_info(
                window,
                cx,
                format!("已启动 {started} 台设备投屏（{summary}）{tail}"),
            );
        } else {
            crate::services::operation_log::notify_warn(
                window,
                cx,
                format!("所选 {skipped} 台设备均已在投屏中"),
            );
        }
    }

    /// 停止指定设备投屏。
    fn stop_mirroring(&mut self, serial: String, window: &mut Window, cx: &mut Context<Self>) {
        self.service.update(cx, |svc, cx| svc.stop(&serial, cx));
        crate::services::operation_log::notify_info(window, cx, format!("已停止投屏：{serial}"));
    }

    /// 停止全部会话（多选投屏的批量收尾）。
    fn stop_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let serials: Vec<String> = self
            .service
            .read(cx)
            .sessions()
            .into_iter()
            .map(|(serial, _, _)| serial.to_string())
            .collect();
        let count = serials.len();
        for serial in &serials {
            self.service.update(cx, |svc, cx| svc.stop(serial, cx));
        }
        crate::services::operation_log::notify_info(window, cx, format!("已停止全部投屏（{count} 台）"));
    }

    /// 宫格设置变更（自动刷新开关/间隔；持久化经 Root，不推回本页
    /// ——本页 lease 中经 Root 再 update 本实体会二次 lease 闪退，KI-031）。
    fn update_grid_settings(
        &mut self,
        mutate: impl FnOnce(&mut ScrcpyConfig),
        cx: &mut Context<Self>,
    ) {
        mutate(&mut self.params);
        let params = self.params.clone();
        let root = self.root.clone();
        let _ = root.update(cx, |root, _| root.persist_scrcpy_params(params));
        // 先重启循环（递增代际号）再按需刷新，避免在途刷新被误杀
        self.spawn_grid_loop(cx);
        if self.params.grid_auto_refresh {
            self.refresh_grid(cx);
        }
        cx.notify();
    }

    /// 跳转设置页（scrcpy 未检测到时引导配置路径/投屏参数）。
    fn goto_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let _ = root.update(cx, |root, cx| {
            root.set_module(ModulePage::Settings, window, cx)
        });
    }

    /// 会话/录屏活跃时保证时长 tick 循环在跑（1 秒展示性刷新，
    /// 全部不活跃自动退出；非数据采集轮询）。
    fn ensure_tick_loop(&mut self, cx: &mut Context<Self>) {
        let active =
            self.service.read(cx).session_count() > 0 || self.capture.read(cx).is_recording();
        self.tick_generation += 1;
        if !active {
            return;
        }
        let gen = self.tick_generation;
        let service = self.service.clone();
        let capture = self.capture.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.tick_generation != gen {
                            return false;
                        }
                        let active_now = service.read(cx).session_count() > 0
                            || capture.read(cx).is_recording();
                        if !active_now {
                            return false;
                        }
                        cx.notify(); // 仅刷新已运行/已录时长显示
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

    // ---- 截图（自 capture.rs 迁移）----

    /// 替换预览状态：先释放旧预览位图在窗口 sprite atlas 中的纹理（KI-035），
    /// 避免连续截图/切历史预览时内存持续增长。新预览已预解码完成，同帧切换
    /// 不会出现空白闪烁。
    fn replace_preview(&mut self, preview: PreviewState, cx: &mut Context<Self>) {
        if let PreviewState::Image { render, .. } = &self.preview {
            cx.drop_image(render.clone(), None);
        }
        self.preview = preview;
    }

    /// 从服务读取最新 PNG 字节，在后台执行器解码为 `RenderImage` 后替换预览
    /// （预解码避免 `img(Image)` 异步解码空窗导致的截图预览闪烁）。
    fn load_preview_from_service(&mut self, cx: &mut Context<Self>) {
        let (png, serial) = {
            let svc = self.capture.read(cx);
            (
                svc.latest_screenshot().map(|v| v.to_vec()),
                svc.serial().map(|s| s.to_string()),
            )
        };
        let Some(png) = png else { return };
        let name = screenshot_file_name(serial.as_deref().unwrap_or("device"), unix_now_secs());
        let svg_renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let png_for_decode = png.clone();
            let renderer = svg_renderer.clone();
            let decoded = cx
                .background_executor()
                .spawn(async move { decode_png_render(png_for_decode, renderer) })
                .await;
            let _ = this.update(cx, |view, cx| {
                match decoded {
                    Ok(render) => {
                        view.replace_preview(
                            PreviewState::Image {
                                render,
                                suggested_name: name,
                                png: Arc::new(png),
                            },
                            cx,
                        );
                    }
                    Err(err) => {
                        tracing::warn!("截图预览解码失败：{err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 保存当前预览截图（统一导出模式，返工 R5：已设默认导出目录直接
    /// 落地，未设弹自绘 DirPicker）。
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
        let root = self.root.clone();
        let export_dir = self.export_dir.clone();
        crate::ui::export_flow::resolve_export_dir(
            self,
            root,
            export_dir,
            "选择截图保存目录".into(),
            cx,
            move |view, dir, cx| {
                view.write_screenshot(dir, suggested, png, cx);
            },
        );
    }

    /// 写盘截图（后台执行器；成功入历史列表并弹通知）。
    fn write_screenshot(
        &mut self,
        dir: PathBuf,
        suggested: String,
        png: Arc<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        let target = dir.join(&suggested);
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
    }

    /// 历史条目入列（有界：超出丢弃最旧）。
    fn push_history(&mut self, path: &Path, size: u64, is_video: bool) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.history.insert(
            0,
            SavedEntry {
                name,
                path: path.to_path_buf(),
                size,
                time: crate::services::operation_log::local_timestamp(),
                is_video,
            },
        );
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop();
        }
    }

    /// 历史截图重新预览（后台读取并预解码为 `RenderImage`，避免切历史闪空白）。
    fn repreview(&mut self, path: &Path, cx: &mut Context<Self>) {
        let path = path.to_path_buf();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        let svg_renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let path_for_read = path.clone();
            let renderer = svg_renderer.clone();
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path_for_read)
                        .map_err(|err| format!("读取历史截图失败：{err}"))?;
                    let render = decode_png_render(bytes.clone(), renderer)?;
                    Ok::<(Vec<u8>, Arc<RenderImage>), String>((bytes, render))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                match decoded {
                    Ok((bytes, render)) => {
                        view.replace_preview(
                            PreviewState::Image {
                                render,
                                suggested_name: name,
                                png: Arc::new(bytes),
                            },
                            cx,
                        );
                    }
                    Err(err) => {
                        tracing::warn!("{err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 录屏（自 capture.rs 迁移）----

    /// 开始录屏（时长 tick 由 ensure_tick_loop 统一驱动）。
    fn start_recording(&mut self, cx: &mut Context<Self>) {
        let limit = self.record_limit;
        self.capture
            .update(cx, |svc, cx| svc.start_recording(limit, cx));
        self.ensure_tick_loop(cx);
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
                .description("本次录屏内容将被丢弃，设备端临时文件会被删除，且不可恢复。")
                .show_cancel(true)
                .ok_text("取消录屏")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |view, cx| {
                        view.capture
                            .update(cx, |svc, cx| svc.cancel_recording(cx));
                    });
                    true
                })
        });
    }

    /// 录屏结束：经 TransferCenter 拉取到本地（统一进度/取消/日志通道）。
    fn start_pull(
        &mut self,
        serial: String,
        remote: String,
        local_name: String,
        cx: &mut Context<Self>,
    ) {
        let dir = self
            .export_dir
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(default_start_dir);
        let local_path = dir.join(&local_name);
        tracing::info!("录屏拉取任务已创建：→ {}", local_path.display());
        self.pull_local_path = Some(local_path);
        let transfers = self.transfers.clone();
        let task_id = transfers.update(cx, |center, cx| {
            center.download(serial, remote, dir, Some(local_name), false, cx)
        });
        self.pull_task_id = Some(task_id);
        cx.notify();
    }
}

impl Render for ScrcpyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let success = cx.theme().success;
        let accent = cx.theme().accent;

        let weak = cx.weak_entity();

        // 服务状态快照（渲染期只读其它实体合法，KI-011）
        let (scrcpy_path, sessions, scrcpy_status, scrcpy_status_err) = {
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
        let (capture_busy, record, last_result, capture_status, capture_status_err) = {
            let svc = self.capture.read(cx);
            (
                svc.capture_busy(),
                svc.record().cloned(),
                svc.last_result().cloned(),
                svc.status_message().cloned(),
                svc.status_is_error(),
            )
        };
        // 在线设备快照（宫格数据源）：序列号 + 显示名（别名 > 型号 > 序列号）
        // + 地址（无线默认 5555 端口只显示 IP、非 5555 显示 IP:端口、USB 显示
        // 序列号；用户 2026-12-25：多台同名设备需可区分）
        let online_devices: Vec<(String, String, String)> = {
            let svc = self.devices.read(cx);
            svc.devices()
                .iter()
                .filter(|d| d.state == DeviceState::Online)
                .map(|d| {
                    (
                        d.serial.clone(),
                        d.display_name().to_string(),
                        d.address_label(),
                    )
                })
                .collect()
        };
        let scrcpy_ready = scrcpy_path.is_some();
        let recording_active = matches!(
            record.as_ref().map(|r| r.phase),
            Some(RecordPhase::Recording) | Some(RecordPhase::Stopping) | Some(RecordPhase::Cancelling)
        );
        let pulling = matches!(record.as_ref().map(|r| r.phase), Some(RecordPhase::Pulling));
        let capture_busy_now = capture_busy || recording_active || pulling;
        let no_device = self.serial.is_none();
        let current_serial = self.serial.clone();
        let selected_count = self.grid_selected.len();
        let session_count = sessions.len();
        let grid_auto = self.params.grid_auto_refresh;
        let grid_secs = self.params.grid_refresh_secs;
        let grid_loading = self.grid_loading;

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
                    Some(path) => format!("scrcpy：{path}（投屏参数在设置页维护）"),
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
                    .tooltip("前往设置页配置 scrcpy 路径与投屏参数")
                    .on_click(move |_, window, cx| {
                        let _ = weak_settings.update(cx, |view, cx| {
                            view.goto_settings(window, cx)
                        });
                    }),
            );

        // ---------- 宫格工具栏 ----------
        let weak_auto = weak.clone();
        let weak_interval = weak.clone();
        let weak_refresh = weak.clone();
        let weak_start_selected = weak.clone();
        let weak_stop_all = weak.clone();
        let toolbar = h_flex()
            .w_full()
            .h(px(38.))
            .px_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Label::new("自动刷新").text_xs().text_color(muted_fg).flex_none())
                    .child(
                        Switch::new("grid-auto")
                            .small()
                            .checked(grid_auto)
                            .tooltip("宫格缩略图定时自动刷新（暂停后仍可手动「立即刷新」）")
                            .on_change(move |checked, _, cx| {
                                let _ = weak_auto.update(cx, |view, cx| {
                                    view.update_grid_settings(|p| p.grid_auto_refresh = *checked, cx)
                                });
                            }),
                    ),
            )
            .child(
                Button::new("grid-interval")
                    .ghost()
                    .small()
                    .icon(IconName::Timer)
                    .label(format!("{grid_secs} 秒"))
                    .dropdown_caret(true)
                    .tooltip("宫格刷新间隔（3/5/10 秒）")
                    .dropdown_menu(move |menu: PopupMenu, _, _| {
                        let mut menu = menu.min_w(px(90.));
                        for option in GRID_INTERVAL_OPTIONS {
                            let weak = weak_interval.clone();
                            let is_current = option == grid_secs;
                            menu = menu.item(
                                PopupMenuItem::new(format!(
                                    "{}{option} 秒",
                                    if is_current { "✓ " } else { "" }
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.update_grid_settings(
                                            |p| p.grid_refresh_secs = option,
                                            cx,
                                        )
                                    });
                                }),
                            );
                        }
                        menu
                    }),
            )
            .child(
                Button::new("grid-refresh-now")
                    .ghost()
                    .small()
                    .icon(IconName::RotateCw)
                    .label(if grid_loading { "刷新中…" } else { "立即刷新" })
                    .disabled(grid_loading)
                    .tooltip("立即刷新全部宫格缩略图")
                    .on_click(move |_, _, cx| {
                        let _ = weak_refresh.update(cx, |view, cx| view.refresh_grid(cx));
                    }),
            )
            .child(div().flex_1())
            .child(
                Label::new(format!("已勾选 {selected_count} 台"))
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_none(),
            )
            .child(
                Button::new("grid-mirror-selected")
                    .primary()
                    .small()
                    .icon(IconName::Cast)
                    .label("投屏所选设备")
                    .disabled(!scrcpy_ready || selected_count == 0)
                    .tooltip("为勾选的每台设备启动独立 scrcpy 投屏会话（已在投屏的自动跳过）")
                    .on_click(move |_, window, cx| {
                        let _ = weak_start_selected.update(cx, |view, cx| {
                            view.start_selected(window, cx)
                        });
                    }),
            )
            .when(session_count > 0, |this| {
                this.child(
                    Button::new("grid-stop-all")
                        .small()
                        .danger()
                        .icon(IconName::Square)
                        .label("停止全部")
                        .tooltip("停止所有投屏会话")
                        .on_click(move |_, window, cx| {
                            let _ = weak_stop_all.update(cx, |view, cx| {
                                view.stop_all(window, cx)
                            });
                        }),
                )
            });

        // ---------- 设备宫格 ----------
        let grid_cards = online_devices
            .iter()
            .enumerate()
            .map(|(ix, (serial, display, address))| {
                let weak_check = weak.clone();
                let weak_mirror = weak.clone();
                let weak_stop = weak.clone();
                // 卡片点击「设为当前设备」：直接 root.update，不经本页实体
                // （select_device 会反向 sync 本页，经 view 中转会二次 lease
                // 闪退，KI-031）
                let root_for_select = self.root.clone();
                let serial_for_select = serial.clone();
                let serial_for_check = serial.clone();
                let serial_for_mirror = serial.clone();
                let serial_for_stop = serial.clone();
                let checked = self.grid_selected.contains(serial);
                let mirroring = sessions.iter().any(|(s, _, _)| s == serial);
                let is_current = current_serial.as_deref() == Some(serial.as_str());
                let cell = self.grid_cells.get(serial);
                let (thumb, updated_text) = match cell {
                    Some(c) => (
                        c.image.clone(),
                        c.error.clone().unwrap_or_else(|| {
                            c.updated
                                .clone()
                                .unwrap_or_else(|| "等待刷新…".to_string())
                        }),
                    ),
                    None => (None, "等待刷新…".to_string()),
                };
                let has_thumb = thumb.is_some();
                let has_error = cell
                    .map(|c| c.error.is_some())
                    .unwrap_or(false);
                div()
                    .id(SharedString::from(format!("grid-card-{ix}")))
                    .w(px(210.))
                    .border_1()
                    .border_color(if is_current { accent } else { border })
                    .rounded_lg()
                    .overflow_hidden()
                    .bg(theme_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = root_for_select.update(cx, |root, cx| {
                            root.select_device(serial_for_select.clone(), cx)
                        });
                    })
                    // 顶行：勾选 + 名称 + 投屏状态点；第二行：地址（IP 或 IP:端口/
                    // 序列号），多台同名设备可区分（对齐设备管理页展示口径）
                    .child(
                        v_flex()
                            .w_full()
                            .px_2()
                            .pt_1()
                            .pb_1()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(22.))
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        Checkbox::new(SharedString::from(format!(
                                            "grid-check-{ix}"
                                        )))
                                        .small()
                                        .checked(checked)
                                        .on_change(move |value, _, cx| {
                                            let _ = weak_check.update(cx, |view, cx| {
                                                view.toggle_grid_select(
                                                    serial_for_check.clone(),
                                                    *value,
                                                    cx,
                                                )
                                            });
                                        }),
                                    )
                                    .child(
                                        Label::new(display.clone())
                                            .text_xs()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate(),
                                    )
                                    .when(mirroring, |this| {
                                        this.child(
                                            div()
                                                .size(px(8.))
                                                .rounded_full()
                                                .flex_none()
                                                .bg(success),
                                        )
                                    })
                                    .when(is_current, |this| {
                                        this.child(
                                            Label::new("当前")
                                                .text_xs()
                                                .text_color(accent)
                                                .flex_none(),
                                        )
                                    }),
                            )
                            .child(
                                Label::new(address.clone())
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .w_full()
                                    .truncate(),
                            ),
                    )
                    // 缩略图区
                    .child(
                        div()
                            .w_full()
                            .h(px(150.))
                            .bg(cx.theme().muted)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .children(thumb.map(|image| {
                                img(image)
                                    .size_full()
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element()
                            }))
                            .when(!has_thumb, |this| {
                                this.child(
                                    v_flex()
                                        .gap_1()
                                        .items_center()
                                        .px_2()
                                        .child(
                                            Icon::new(if has_error {
                                                IconName::CircleAlert
                                            } else {
                                                IconName::Image
                                            })
                                            .small()
                                            .text_color(if has_error { danger } else { muted_fg }),
                                        )
                                        .child(
                                            Label::new(updated_text.clone())
                                                .text_xs()
                                                .text_color(if has_error { danger } else { muted_fg })
                                                .truncate(),
                                        ),
                                )
                            }),
                    )
                    // 底行：更新时间 + 投屏/停止
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(32.))
                            .px_2()
                            .gap_1()
                            .items_center()
                            .child(
                                Label::new(updated_text.clone())
                                    .text_xs()
                                    .text_color(if has_error { danger } else { muted_fg })
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(if mirroring {
                                Button::new(SharedString::from(format!("grid-stop-{ix}")))
                                    .small()
                                    .danger()
                                    .icon(IconName::Square)
                                    .label("停止")
                                    .tooltip("停止该设备投屏")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_stop.update(cx, |view, cx| {
                                            view.stop_mirroring(
                                                serial_for_stop.clone(),
                                                window,
                                                cx,
                                            )
                                        });
                                    })
                                    .into_any_element()
                            } else {
                                Button::new(SharedString::from(format!("grid-mirror-{ix}")))
                                    .small()
                                    .icon(IconName::Cast)
                                    .label("投屏")
                                    .disabled(!scrcpy_ready)
                                    .tooltip("启动该设备的 scrcpy 投屏")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_mirror.update(cx, |view, cx| {
                                            if view.mirror_one(&serial_for_mirror, cx) {
                                                crate::services::operation_log::notify_info(
                                                    window,
                                                    cx,
                                                    format!("启动投屏：{serial_for_mirror}"),
                                                );
                                            } else {
                                                crate::services::operation_log::notify_warn(
                                                    window,
                                                    cx,
                                                    format!("设备 {serial_for_mirror} 已在投屏中"),
                                                );
                                            }
                                        });
                                    })
                                    .into_any_element()
                            }),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let online_count = online_devices.len();

        let grid_panel = v_flex()
            .flex_1()
            // KI-025：flex_1 栏 min_w 保底防 1280 塌缩
            .min_w(px(440.))
            .h_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::LayoutGrid).small().text_color(muted_fg))
                    .child(
                        Label::new(format!("设备宫格（{online_count} 台在线）"))
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_none(),
                    )
                    .child(div().flex_1())
                    .child(
                        Label::new("点击卡片设为当前设备（截图/录屏目标）")
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate(),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        h_flex()
                            .w_full()
                            .p_2()
                            .gap_2()
                            .flex_wrap()
                            .items_start()
                            .children(grid_cards),
                    )
                    .when(online_count == 0, |this| {
                        this.child(
                            v_flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(Icon::new(IconName::Smartphone).large().text_color(muted_fg))
                                .child(
                                    Label::new("没有在线设备")
                                        .text_xs()
                                        .text_color(muted_fg),
                                ),
                        )
                    }),
            );

        // ---------- 右栏：截图预览 ----------
        let weak_shot = weak.clone();
        let weak_save = weak.clone();
        let saving = self.saving;
        let preview_card = v_flex()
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
                            .disabled(capture_busy_now || no_device)
                            .tooltip("截取当前设备屏幕（adb exec-out screencap）")
                            .on_click(move |_, _, cx| {
                                let weak = weak_shot.clone();
                                let _ = weak.update(cx, |view, cx| {
                                    view.capture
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
            .child(
                div()
                    .w_full()
                    .h(px(240.))
                    .p_2()
                    .overflow_hidden()
                    .child(match &self.preview {
                        PreviewState::Image { render, .. } => div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img(render.clone())
                                    .max_w_full()
                                    .max_h_full()
                                    .object_fit(ObjectFit::Contain),
                            )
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

        // ---------- 右栏：录屏 ----------
        let weak_start_rec = weak.clone();
        let weak_stop_rec = weak.clone();
        let weak_cancel_rec = weak.clone();
        let weak_limit = weak.clone();
        let record_limit = self.record_limit;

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
                                    let _ = weak_stop_rec.update(cx, |view, cx| {
                                        view.capture
                                            .update(cx, |svc, cx| svc.stop_recording(cx));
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
                                    let _ = weak_cancel_rec.update(cx, |view, cx| {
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

        let record_card = v_flex()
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
                    .child(
                        Button::new("record-limit")
                            .ghost()
                            .small()
                            .icon(IconName::Timer)
                            .label(format!("{record_limit} 秒"))
                            .dropdown_caret(true)
                            .disabled(capture_busy_now)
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
                            .disabled(capture_busy_now || no_device)
                            .on_click(move |_, _, cx| {
                                let _ = weak_start_rec.update(cx, |view, cx| {
                                    view.start_recording(cx)
                                });
                            }),
                    ),
            )
            .when_some(record_status_row, |this, row| this.child(row))
            .when(pulling || recording_active, |this| {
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
            })
            // 截图录屏服务状态条（录屏错误/设备切换拒绝等如实展示）
            .when_some(capture_status, |this, msg| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_t_1()
                        .border_color(border)
                        .child(
                            Icon::new(if capture_status_err {
                                IconName::CircleAlert
                            } else {
                                IconName::Info
                            })
                            .small()
                            .text_color(if capture_status_err { danger } else { muted_fg }),
                        )
                        .child(
                            Label::new(msg.to_string())
                                .text_xs()
                                .text_color(if capture_status_err { danger } else { muted_fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
            });

        // ---------- 右栏：历史 ----------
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
                            .w(px(58.))
                            .flex_none()
                            .truncate(),
                    )
                    .child(
                        Label::new(entry.time.clone())
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(84.))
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
        let history_count = self.history.len();

        let history_card = v_flex()
            .w_full()
            .flex_1()
            .min_h(px(120.))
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
                        Label::new(format!("本次会话已保存（{history_count}）"))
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
                    .when(history_count == 0, |this| {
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

        // ---------- 右栏容器（KI-025：固定 400px，1280 下左栏不塌缩）----------
        let right_pane = v_flex()
            .w(px(400.))
            .flex_none()
            .h_full()
            .gap_2()
            .child(preview_card)
            .child(record_card)
            .child(history_card);

        // ---------- 会话列表（底部固定高度，KI-014）----------
        let session_rows = sessions
            .iter()
            .enumerate()
            .map(|(ix, (serial, summary, elapsed))| {
                let weak_stop = weak.clone();
                let serial_for_stop = serial.clone();
                // 会话行展示「设备名 · 地址」（在线设备快照中查找；已离线回退序列号）
                let session_device_label = online_devices
                    .iter()
                    .find(|(s, _, _)| s == serial)
                    .map(|(_, display, address)| format!("{display} · {address}"))
                    .unwrap_or_else(|| serial.clone());
                h_flex()
                    .id(SharedString::from(format!("scrcpy-session-{ix}")))
                    .w_full()
                    .h(px(30.))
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
                        Label::new(session_device_label)
                            .text_xs()
                            .w(px(240.))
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

        let sessions_panel = v_flex()
            .w_full()
            .h(px(150.))
            .flex_none()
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
                    )
                    .when_some(scrcpy_status, |this, msg| {
                        this.child(
                            Label::new(msg.to_string())
                                .text_xs()
                                .text_color(if scrcpy_status_err { danger } else { muted_fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                    }),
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
                                .child(
                                    Label::new("没有进行中的投屏会话（勾选宫格设备后点「投屏所选设备」）")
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
            .child(toolbar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    .child(grid_panel)
                    .child(right_pane),
            )
            .child(sessions_panel)
    }
}

/// 未设默认导出目录时的回退目录（下载 → 文档 → 当前目录）。
/// pub：Root::start_mirroring_device（设备管理页投屏按钮）复用。
pub fn default_start_dir() -> PathBuf {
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

/// 取文本尾部 n 个字符（错误展示截断，保留最有信息量的尾部）。
fn tail_chars(text: &str, n: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= n {
        text.to_string()
    } else {
        chars[chars.len() - n..].iter().collect()
    }
}
