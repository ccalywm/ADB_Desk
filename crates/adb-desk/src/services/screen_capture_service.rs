// ScreenCaptureService：截图与录屏服务（第七阶段，Root 长驻实体）。
//
// 截图：`adb -s <serial> exec-out screencap -p` 输出 PNG 原始字节流。
//   必须走二进制安全通道 run_bytes_for_device——普通 run 的 stdout 做
//   UTF-8 有损转换会破坏 PNG 数据（D-028）。exec-out 在 Windows 下
//   无换行转换问题（真机预采样：魔数完整）。
//
// 录屏：`adb -s <serial> shell screenrecord --time-limit N <设备临时路径>`
//   长驻流式进程（spawn_streaming，代际号防竞态，同 LogcatService 模式）。
//   - 设备临时文件固定管理在 /data/local/tmp/adbdesk_record_<时间戳>.mp4；
//   - 启动前 `pidof screenrecord` 预检，已有录屏在跑则中文报错拒绝（防双录）；
//   - 结束一律经 `pkill -2 -x screenrecord`（SIGINT）让 muxer 正常收尾——
//     直接 kill 本地 adb 进程会导致 mp4 缺 moov 原子不可播放（D-027，
//     真机预采样：SIGINT 停止后 moov 位于文件头，87589 字节完整可拉取）；
//   - 到时（--time-limit）自然结束与用户「停止」同路径：发 NeedPull 事件，
//     由页面经 TransferCenter 统一拉取（进度/取消/操作日志复用）；
//   - 用户取消：SIGINT 收尾后不拉取，直接删除设备端临时文件；
//   - 设备断开：流收到 Exit 且非用户触发 → 中文状态提示 + 尽力清理残留。
//
// 生命周期（约束 3.4-3/5）：录屏进程句柄由服务持有，Drop 即 kill 本地
// adb 进程（adbd 随之终止设备端 screenrecord）；录屏进行中拒绝切换设备。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, SharedString};

use crate::domain::capture::{
    explain_record_failure, is_png, mp4_has_moov, recording_file_name, recording_remote_path,
};
use crate::infra::process::{quote_device_arg, ProcessHandle, StreamChunk};
use crate::services::adb::AdbService;

/// 截图命令超时（PNG 数 MB，无线设备留足余量）。
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(30);

/// stderr 尾部保留长度（录屏异常退出时展示原始错误，约束 3.3-5）。
const STDERR_TAIL_LIMIT: usize = 4096;

/// 录屏阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordPhase {
    /// 录制中
    Recording,
    /// 用户已点「停止并保存」：SIGINT 已发出，等待进程收尾退出
    Stopping,
    /// 用户已点「取消」：SIGINT 已发出，退出后删除设备端临时文件（不拉取）
    Cancelling,
    /// 进程已退出，等待页面经 TransferCenter 拉取完成
    Pulling,
}

/// 进行中的录屏会话。
#[derive(Debug, Clone)]
pub struct ActiveRecord {
    pub serial: String,
    /// 设备端临时文件路径
    pub remote: String,
    /// 拉取到本地后的文件名
    pub local_name: String,
    /// 录制起点（已录时长展示）
    pub started_at: Instant,
    /// 时长上限（秒；到时 screenrecord 自动结束）
    pub time_limit: u32,
    pub phase: RecordPhase,
}

/// 最近一次成功录屏的结果（页面展示 + 打开目录）。
#[derive(Debug, Clone)]
pub struct RecordResult {
    /// 本地落地完整路径
    pub local_path: PathBuf,
    /// 实际录制时长
    pub duration: Duration,
}

/// 截图/录屏服务事件（页面订阅刷新）。
#[derive(Debug, Clone)]
pub enum CaptureEvent {
    /// 状态变化（忙碌标志/状态消息/录屏阶段），页面刷新
    StatusChanged,
    /// 截图完成（页面读取 latest_screenshot 渲染预览）
    ScreenshotTaken,
    /// 录屏进程已正常收尾，页面应经 TransferCenter 拉取到本地
    NeedPull {
        serial: String,
        remote: String,
        local_name: String,
    },
}

impl EventEmitter<CaptureEvent> for ScreenCaptureService {}

/// 截图与录屏服务实体（Root 长驻持有；跨页面切换录屏继续，与传输任务同语义）。
pub struct ScreenCaptureService {
    adb: AdbService,
    /// 目标设备序列号（跟随全局选择）
    serial: Option<String>,
    /// 录屏中被拒绝的设备切换请求（录屏会话结束后自动应用）
    pending_serial: Option<Option<String>>,
    /// 录屏子进程句柄（None = 未录屏；Drop/kill 即终止本地 adb 进程）
    handle: Option<ProcessHandle>,
    /// 进程代际号：每次启动录屏递增，旧消费任务发现代际不符即退出
    generation: u64,
    /// 进行中的录屏会话（含收尾/拉取阶段）
    record: Option<ActiveRecord>,
    /// 截图进行中标志（按钮禁用态）
    capture_busy: bool,
    /// 最近一次截图（PNG 原始字节；页面预览与保存共用）
    latest_screenshot: Option<Vec<u8>>,
    /// 最近一次成功录屏结果
    last_result: Option<RecordResult>,
    /// 最近状态消息（中文；错误场景附原始输出）
    status_message: Option<SharedString>,
    /// 状态消息是否为错误（页面着色区分）
    status_is_error: bool,
    /// 录屏进程 stderr 尾部（异常退出时展示）
    stderr_tail: String,
}

impl ScreenCaptureService {
    pub fn new(adb: AdbService) -> Self {
        Self {
            adb,
            serial: None,
            pending_serial: None,
            handle: None,
            generation: 0,
            record: None,
            capture_busy: false,
            latest_screenshot: None,
            last_result: None,
            status_message: None,
            status_is_error: false,
            stderr_tail: String::new(),
        }
    }

    // ---- 只读访问（页面渲染用） ----

    pub fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }

    pub fn capture_busy(&self) -> bool {
        self.capture_busy
    }

    pub fn latest_screenshot(&self) -> Option<&[u8]> {
        self.latest_screenshot.as_deref()
    }

    pub fn record(&self) -> Option<&ActiveRecord> {
        self.record.as_ref()
    }

    /// 是否处于录屏进程存活阶段（录制/收尾中；拉取阶段进程已退出）。
    pub fn is_recording(&self) -> bool {
        matches!(
            self.record.as_ref().map(|r| r.phase),
            Some(RecordPhase::Recording) | Some(RecordPhase::Stopping) | Some(RecordPhase::Cancelling)
        )
    }

    pub fn last_result(&self) -> Option<&RecordResult> {
        self.last_result.as_ref()
    }

    pub fn status_message(&self) -> Option<&SharedString> {
        self.status_message.as_ref()
    }

    pub fn status_is_error(&self) -> bool {
        self.status_is_error
    }

    /// 切换目标设备（Root observe/select_device 回调经页面转入）。
    /// 录屏进行中不打断会话：记入 pending，会话结束后自动应用。
    pub fn set_serial(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.is_recording() {
            if self.serial != serial {
                self.pending_serial = Some(serial);
                self.set_status(
                    format!(
                        "录屏进行中（设备 {}），设备切换将在录屏结束后自动生效",
                        self.serial.as_deref().unwrap_or("?")
                    ),
                    true,
                );
                cx.emit(CaptureEvent::StatusChanged);
            }
            return;
        }
        if self.serial != serial {
            self.serial = serial;
            cx.emit(CaptureEvent::StatusChanged);
        }
    }

    /// 应用录屏期间挂起的设备切换（会话全部结束后调用）。
    fn apply_pending_serial(&mut self, cx: &mut Context<Self>) {
        if let Some(serial) = self.pending_serial.take() {
            tracing::info!("录屏结束，应用挂起的设备切换：{serial:?}");
            self.serial = serial;
            cx.emit(CaptureEvent::StatusChanged);
        }
    }

    // ---- 截图 ----

    /// 截取当前设备屏幕（exec-out screencap -p，二进制安全通道）。
    /// 结果存入 latest_screenshot 并发 ScreenshotTaken 事件。
    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        if self.capture_busy {
            return;
        }
        let Some(serial) = self.serial.clone() else {
            self.set_status("没有可用的在线设备，无法截图", true);
            cx.emit(CaptureEvent::StatusChanged);
            return;
        };
        self.capture_busy = true;
        self.set_status("正在截图…", false);
        cx.emit(CaptureEvent::StatusChanged);

        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb
                .run_bytes_for_device(&serial, &["exec-out", "screencap", "-p"], SCREENSHOT_TIMEOUT)
                .await;
            let _ = this.update(cx, |svc, cx| {
                svc.capture_busy = false;
                match result {
                    Ok(out) if is_png(&out.stdout) => {
                        tracing::info!(
                            "截图成功：设备 {serial}（{} 字节）",
                            out.stdout.len()
                        );
                        svc.latest_screenshot = Some(out.stdout);
                        svc.set_status(
                            format!(
                                "截图成功：设备 {serial}（{}）",
                                crate::domain::file::human_size(
                                    svc.latest_screenshot.as_ref().map(|v| v.len() as u64).unwrap_or(0)
                                )
                            ),
                            false,
                        );
                        cx.emit(CaptureEvent::ScreenshotTaken);
                    }
                    Ok(out) => {
                        // 输出不是 PNG：常见为设备端错误信息混入 stdout
                        let head = String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(120)]);
                        svc.set_status(
                            format!("截图失败：输出不是有效的 PNG 数据（原始输出：{head}）"),
                            true,
                        );
                    }
                    Err(err) => {
                        tracing::warn!("截图失败：{err}");
                        svc.set_status(format!("截图失败：{err}"), true);
                    }
                }
                cx.emit(CaptureEvent::StatusChanged);
            });
        })
        .detach();
    }

    // ---- 录屏 ----

    /// 开始录屏。time_limit 钳制 1~180 秒（screenrecord 硬上限 3 分钟）。
    /// 异步预检 pidof screenrecord 后拉起长驻进程。
    pub fn start_recording(&mut self, time_limit: u32, cx: &mut Context<Self>) {
        if self.record.is_some() {
            self.set_status("已有录屏会话在进行中", true);
            cx.emit(CaptureEvent::StatusChanged);
            return;
        }
        let Some(serial) = self.serial.clone() else {
            self.set_status("没有可用的在线设备，无法录屏", true);
            cx.emit(CaptureEvent::StatusChanged);
            return;
        };
        let time_limit = time_limit.clamp(1, 180);
        self.generation += 1;
        let gen = self.generation;
        let adb = self.adb.clone();
        self.set_status("正在启动录屏…", false);
        cx.emit(CaptureEvent::StatusChanged);

        cx.spawn(async move |this, cx| {
            // 预检：设备上已有 screenrecord 在跑（其它工具或上次残留）则拒绝。
            // pidof 无匹配时退出码 1 → CommandFailed（raw 空），视为无进程。
            let precheck = adb
                .run_for_device(&serial, &["shell", "pidof", "screenrecord"])
                .await;
            let busy = matches!(&precheck, Ok(out) if !out.stdout.trim().is_empty());
            let _ = this.update(cx, |svc, cx| {
                if svc.generation != gen || svc.record.is_some() {
                    return; // 已被新操作取代
                }
                if busy {
                    svc.set_status(
                        "设备上已有录屏进程（screenrecord）在运行，请等待其结束或重启设备后再试",
                        true,
                    );
                    cx.emit(CaptureEvent::StatusChanged);
                    return;
                }
                svc.spawn_record_process(&serial, time_limit, cx);
            });
        })
        .detach();
    }

    /// 拉起 screenrecord 长驻进程（主线程实体上下文，预检通过后调用）。
    fn spawn_record_process(&mut self, serial: &str, time_limit: u32, cx: &mut Context<Self>) {
        let now_secs = unix_now_secs();
        let remote = recording_remote_path(now_secs);
        let local_name = recording_file_name(serial, now_secs);
        let limit_arg = time_limit.to_string();
        // argv 数组直传（约束 3.1-5/6）：设备端路径是固定前缀生成，无用户输入
        match self.adb.spawn_streaming(&[
            "-s",
            serial,
            "shell",
            "screenrecord",
            "--time-limit",
            &limit_arg,
            &remote,
        ]) {
            Ok((handle, receiver)) => {
                self.generation += 1;
                let gen = self.generation;
                self.handle = Some(handle);
                self.stderr_tail.clear();
                self.record = Some(ActiveRecord {
                    serial: serial.to_string(),
                    remote: remote.clone(),
                    local_name,
                    started_at: Instant::now(),
                    time_limit,
                    phase: RecordPhase::Recording,
                });
                self.set_status(
                    format!("录屏中（上限 {time_limit} 秒）：{remote}"),
                    false,
                );
                tracing::info!(
                    "录屏启动：设备 {serial}，上限 {time_limit}s，设备端临时文件 {remote}（代际 {gen}）"
                );
                cx.emit(CaptureEvent::StatusChanged);
                self.spawn_record_consumer(receiver, gen, cx);
            }
            Err(err) => {
                tracing::error!("启动录屏失败：{err}");
                self.set_status(format!("启动录屏失败：{err}"), true);
                cx.emit(CaptureEvent::StatusChanged);
            }
        }
    }

    /// 用户「停止并保存」：SIGINT 让 muxer 正常收尾，退出后自动拉取。
    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.finish_recording(RecordPhase::Stopping, cx);
    }

    /// 用户「取消」：SIGINT 收尾后删除设备端临时文件，不拉取
    /// （UI 层先经 AlertDialog 二次确认——约束 3.5-2）。
    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        self.finish_recording(RecordPhase::Cancelling, cx);
    }

    /// 停止/取消共用：置目标阶段并向设备端 screenrecord 发 SIGINT。
    /// 不能直接 kill 本地 adb 进程——那样 muxer 不收尾，mp4 缺 moov 不可播放（D-027）。
    fn finish_recording(&mut self, phase: RecordPhase, cx: &mut Context<Self>) {
        let Some(record) = self.record.clone() else {
            return;
        };
        if record.phase != RecordPhase::Recording {
            return; // 已在收尾/拉取阶段，忽略重复操作
        }
        if let Some(rec) = self.record.as_mut() {
            rec.phase = phase;
        }
        self.set_status(
            if phase == RecordPhase::Cancelling {
                "正在停止录屏（取消）…"
            } else {
                "正在停止录屏…"
            },
            false,
        );
        cx.emit(CaptureEvent::StatusChanged);

        // SIGINT：pkill -2 -x 精确匹配进程名（真机 Android 11/13 预采样可用）
        let adb = self.adb.clone();
        let serial = record.serial.clone();
        let gen = self.generation;
        let handle = self.handle.clone();
        cx.spawn(async move |this, cx| {
            let result = adb
                .run_for_device(&serial, &["shell", "pkill", "-2", "-x", "screenrecord"])
                .await;
            let _ = this.update(cx, |svc, cx| {
                if svc.generation != gen {
                    return;
                }
                match result {
                    Ok(_) => {
                        // SIGINT 已送达，等待消费任务收到 Exit 后走收尾路径
                        tracing::info!("录屏 SIGINT 已发送：设备 {serial}");
                    }
                    Err(err) => {
                        // SIGINT 发送失败（设备断开等）：直接 kill 本地进程兜底。
                        // 此时 mp4 大概率缺 moov——停止路径按失败处理并清理。
                        tracing::warn!("发送 SIGINT 失败：{err}，改为强制终止");
                        if let Some(handle) = &handle {
                            handle.kill();
                        }
                        svc.on_sigint_failed(err.to_string(), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// SIGINT 发送失败后的兜底处理（进程已被 kill，会话按失败收尾）。
    fn on_sigint_failed(&mut self, reason: String, cx: &mut Context<Self>) {
        if let Some(record) = self.record.take() {
            self.handle = None;
            // 尽力清理设备端残留（设备可能已断开，失败仅记日志）
            self.spawn_remote_cleanup(record.serial.clone(), record.remote.clone(), cx);
        }
        self.set_status(format!("停止录屏失败：{reason}"), true);
        self.apply_pending_serial(cx);
        cx.emit(CaptureEvent::StatusChanged);
    }

    /// 录屏进程流消费：stderr 收集 + Exit 收尾（同 LogcatService 代际号模式）。
    fn spawn_record_consumer(
        &mut self,
        mut receiver: futures::channel::mpsc::UnboundedReceiver<StreamChunk>,
        gen: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(chunk) = receiver.next().await {
                match chunk {
                    // screenrecord 正常运行时无 stdout 输出，忽略
                    StreamChunk::Stdout(_) => {}
                    StreamChunk::Stderr(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let _ = this.update(cx, |svc, _| {
                            if svc.generation == gen {
                                svc.stderr_tail.push_str(&text);
                                if svc.stderr_tail.len() > STDERR_TAIL_LIMIT {
                                    let drain_to = svc.stderr_tail.len() - STDERR_TAIL_LIMIT;
                                    svc.stderr_tail.drain(..drain_to);
                                }
                            }
                        });
                    }
                    StreamChunk::Exit(code) => {
                        let _ = this.update(cx, |svc, cx| {
                            if svc.generation != gen {
                                return; // 已被新会话取代
                            }
                            svc.on_record_exit(code, cx);
                        });
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// 录屏进程退出处理：按退出前所处阶段分流。
    fn on_record_exit(&mut self, code: Option<i32>, cx: &mut Context<Self>) {
        self.handle = None;
        let Some(record) = self.record.take() else {
            return;
        };
        let elapsed = record.started_at.elapsed();
        let stderr = self.stderr_tail.trim().to_string();
        self.stderr_tail.clear();
        tracing::info!(
            "录屏进程退出：code={code:?}，阶段={:?}，已录 {:.1}s，stderr={:?}",
            record.phase,
            elapsed.as_secs_f32(),
            stderr
        );

        match record.phase {
            RecordPhase::Cancelling => {
                // 取消：删除设备端临时文件，不拉取（验收标准：取消资源正确清理）
                self.spawn_remote_cleanup(record.serial.clone(), record.remote.clone(), cx);
                self.set_status(
                    format!(
                        "录屏已取消（已录 {:.0} 秒），设备端临时文件已提交清理",
                        elapsed.as_secs_f32()
                    ),
                    false,
                );
                self.apply_pending_serial(cx);
                cx.emit(CaptureEvent::StatusChanged);
            }
            RecordPhase::Stopping => {
                // 用户停止：进入拉取阶段，页面收到 NeedPull 后经 TransferCenter 拉取
                self.enter_pulling(record, cx);
            }
            RecordPhase::Recording => {
                if code == Some(0) {
                    // 到时自然结束（--time-limit）：与用户停止同路径，自动保存
                    self.set_status(
                        format!("录屏到达时长上限（{:.0} 秒），自动结束", elapsed.as_secs_f32()),
                        false,
                    );
                    self.enter_pulling(record, cx);
                } else {
                    // 非用户触发的异常退出（设备断开/编码器错误）
                    let explain = explain_record_failure(&stderr);
                    let mut message = format!("录屏中断：{explain}");
                    if !stderr.is_empty() {
                        // 外部英文错误保留原文（约束 3.3-5）
                        message.push_str("（ADB 原始输出：");
                        message.push_str(&stderr);
                        message.push('）');
                    }
                    self.spawn_remote_cleanup(record.serial.clone(), record.remote.clone(), cx);
                    self.set_status(message, true);
                    self.apply_pending_serial(cx);
                    cx.emit(CaptureEvent::StatusChanged);
                }
            }
            RecordPhase::Pulling => {
                // 拉取阶段进程早已退出，不应走到这里
                self.record = Some(record);
            }
        }
    }

    /// 进入拉取阶段：恢复会话记录并发 NeedPull 事件（页面触发 TransferCenter）。
    fn enter_pulling(&mut self, mut record: ActiveRecord, cx: &mut Context<Self>) {
        record.phase = RecordPhase::Pulling;
        self.record = Some(record.clone());
        self.set_status("录屏已结束，正在拉取文件到本地…", false);
        cx.emit(CaptureEvent::StatusChanged);
        cx.emit(CaptureEvent::NeedPull {
            serial: record.serial,
            remote: record.remote,
            local_name: record.local_name,
        });
    }

    /// 页面在 TransferCenter 任务终态后回调：成功记录结果，失败/取消给出提示；
    /// 无论成败都删除设备端临时文件（拉取失败时残留无保留价值）。
    pub fn pull_finished(&mut self, succeeded: bool, local_path: PathBuf, cx: &mut Context<Self>) {
        let Some(record) = self.record.take() else {
            return;
        };
        if record.phase != RecordPhase::Pulling {
            self.record = Some(record);
            return;
        }
        let elapsed = record.started_at.elapsed();
        self.spawn_remote_cleanup(record.serial.clone(), record.remote.clone(), cx);
        if succeeded {
            // 完整性初检：moov 原子存在才可能可播放（验收标准自动化断言）
            let integrity = std::fs::read(&local_path)
                .map(|bytes| mp4_has_moov(&bytes))
                .unwrap_or(false);
            let size_text = std::fs::metadata(&local_path)
                .map(|m| crate::domain::file::human_size(m.len()))
                .unwrap_or_else(|_| "未知大小".to_string());
            self.last_result = Some(RecordResult {
                local_path: local_path.clone(),
                duration: elapsed,
            });
            if integrity {
                self.set_status(
                    format!("录屏已保存：{}（{size_text}）", local_path.display()),
                    false,
                );
            } else {
                // moov 缺失：文件不可播放，如实报告（不冒充成功）
                self.set_status(
                    format!(
                        "录屏文件已拉取但缺少 moov 原子，可能无法播放：{}",
                        local_path.display()
                    ),
                    true,
                );
            }
            tracing::info!(
                "录屏保存完成：{}（{size_text}，moov 完整性 {integrity}）",
                local_path.display()
            );
        } else {
            self.set_status(
                format!(
                    "录屏文件拉取未完成（失败或取消），设备端临时文件已提交清理：{}",
                    record.remote
                ),
                true,
            );
        }
        self.apply_pending_serial(cx);
        cx.emit(CaptureEvent::StatusChanged);
    }

    /// 异步删除设备端录屏临时文件（尽力而为：设备断开时失败仅记日志）。
    fn spawn_remote_cleanup(&mut self, serial: String, remote: String, cx: &mut Context<Self>) {
        let adb = self.adb.clone();
        cx.spawn(async move |_this, _cx| {
            let command = format!("rm -f {}", quote_device_arg(&remote));
            match adb.run_for_device(&serial, &["shell", &command]).await {
                Ok(_) => tracing::info!("设备端录屏临时文件已清理：{remote}"),
                Err(err) => tracing::warn!("清理设备端录屏临时文件失败：{remote}（{err}）"),
            }
        })
        .detach();
    }

    fn set_status(&mut self, message: impl Into<SharedString>, is_error: bool) {
        self.status_message = Some(message.into());
        self.status_is_error = is_error;
    }
}

impl Drop for ScreenCaptureService {
    fn drop(&mut self) {
        // 应用退出时终止本地 adb 进程（adbd 随之终止设备端 screenrecord；
        // 约束 3.4-5，正常关窗零残留）
        if let Some(handle) = self.handle.take() {
            handle.kill();
        }
    }
}

/// 当前 UNIX 时间戳（秒）。
fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 在系统文件管理器中定位文件（Windows explorer /select、macOS open -R、
/// Linux xdg-open 打开所在目录）。
/// 参数数组直传（约束 3.1-5：不经 Shell 拼接）；explorer 退出码不可靠，忽略结果。
pub fn reveal_in_file_manager(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    // Linux（返工 R6 补齐：原为空实现，「打开所在目录」静默无效）：
    // 用 xdg-open 打开文件所在目录。xdg-open 无「选中单个文件」语义
    // （freedesktop FileManager1.ShowItems 可精确选中，但 dbus-send 等回复
    // 默认超时可达 25 秒，会阻塞 UI 线程违反约束 3.4-1，故不采用）。
    // 打开父目录非阻塞、各主流桌面通用，用户能看到目标文件。
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn();
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
    }
}
