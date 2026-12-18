// TransferCenter：文件传输任务中心（长驻实体，跨页面存活）。
//
// 职责：
// - 管理上传(push)/下载(pull)任务列表：排队中/传输中/完成/失败/已取消
// - 进度：adb push/pull 经管道无中间进度输出（实测，300MB 只有完成汇总行），
//   因此采用轮询方案——上传轮询设备端 stat 大小、下载轮询本地文件大小。
//   轮询仅在任务活跃期间以 500ms 间隔进行，任务结束立即停止，
//   不属于约束 3.4-6 禁止的"无意义高频轮询"（见 D-013）。
// - 取消：kill adb 子进程句柄；重试：以原参数重新入队。
// - 底部面板"任务进度"Tab 直接渲染本实体状态。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, SharedString};

use crate::infra::process::{ProcessHandle, StreamChunk};
use crate::services::file_service::FileManagerService;
use crate::services::operation_log::{self, OpLogLevel};

/// 进度轮询间隔。仅任务活跃期间存在，任务结束即停止。
const PROGRESS_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// 传输方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    /// 上传：本地 → 设备（adb push）
    Upload,
    /// 下载：设备 → 本地（adb pull）
    Download,
}

/// 任务状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStatus {
    /// 传输中
    Running,
    /// 成功完成
    Completed,
    /// 失败（message 为中文原因）
    Failed(String),
    /// 用户取消
    Cancelled,
}

/// 单个传输任务。
pub struct TransferTask {
    pub id: u64,
    pub direction: TransferDirection,
    pub serial: String,
    /// 本地路径
    pub local: PathBuf,
    /// 设备路径
    pub remote: String,
    /// 显示名（文件名）
    pub display_name: String,
    /// 是否目录传输（目录用 du/递归统计计算总大小）
    pub is_dir: bool,
    /// 总大小（字节；上传取本地大小，下载开始时通过 stat/du 获取，未知为 None）
    pub total_size: Option<u64>,
    /// 已传输字节
    pub transferred: u64,
    pub status: TransferStatus,
    /// 进程句柄（运行中）
    handle: Option<ProcessHandle>,
    /// 任务开始时刻（第三轮返工 #4：用时显示与操作日志）
    pub started_at: Instant,
    /// 终态时刻与总用时（完成/失败/取消后固定；运行中为 None，
    /// UI 用 started_at 实时算「已用」）
    pub duration: Option<Duration>,
}

/// 用时友好格式化：1 小时内显示 分.秒/秒.毫秒，超过显示 时:分。
pub fn format_duration(d: Duration) -> String {
    let secs = d.as_secs_f64();
    if secs < 1.0 {
        format!("{:.0} 毫秒", secs * 1000.0)
    } else if secs < 60.0 {
        format!("{secs:.1} 秒")
    } else if secs < 3600.0 {
        let m = (secs / 60.0).floor() as u64;
        let s = secs - m as f64 * 60.0;
        format!("{m} 分 {s:.0} 秒")
    } else {
        let h = (secs / 3600.0).floor() as u64;
        let m = ((secs - h as f64 * 3600.0) / 60.0).floor() as u64;
        format!("{h} 小时 {m} 分")
    }
}

impl TransferTask {
    /// 进度比例 0.0~1.0；总大小未知返回 None。
    pub fn progress(&self) -> Option<f32> {
        self.total_size.map(|total| {
            if total == 0 {
                1.0
            } else {
                ((self.transferred as f64 / total as f64) as f32).clamp(0.0, 1.0)
            }
        })
    }

    /// 用时：终态返回记录的总用时，运行中返回至今时长。
    pub fn elapsed(&self) -> Duration {
        self.duration.unwrap_or_else(|| self.started_at.elapsed())
    }

    /// 「来源 → 目标」路径对（任务进度行第二行，第三轮返工 #4）。
    /// 上传 = 本地路径 → [设备]:设备路径；下载 = [设备]:设备路径 → 本地路径。
    pub fn source_target(&self) -> (String, String) {
        let local_text = self.local.display().to_string();
        let remote_text = format!("[{}]:{}", self.serial, self.remote);
        match self.direction {
            TransferDirection::Upload => (local_text, remote_text),
            TransferDirection::Download => (remote_text, local_text),
        }
    }
}

/// 传输中心事件（UI 刷新触发）。
#[derive(Debug, Clone)]
pub enum TransferEvent {
    /// 列表或进度发生变化
    Changed,
    /// 新任务已创建（Root 订阅：自动展开底部面板并跳到「任务进度」Tab）
    TaskCreated,
    /// 某个任务进入终态（完成/失败/取消）。
    /// 文件浏览器据此刷新对应一侧列表：上传成功 → 刷新设备目录，
    /// 下载成功 → 刷新本地目录（不靠定时器猜测，事件驱动）。
    /// 录屏页据 task_id 识别自己发起的拉取任务（第七阶段）。
    TaskFinished {
        task_id: u64,
        serial: String,
        direction: TransferDirection,
        succeeded: bool,
    },
}

impl EventEmitter<TransferEvent> for TransferCenter {}

/// 任务 ID 计数器（进程内唯一即可）。
static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

/// 文件传输任务中心。由 Root 持有（长驻），页面与底部面板读取渲染。
pub struct TransferCenter {
    /// 任务列表（新的在前）
    tasks: Vec<TransferTask>,
    /// 文件服务（clone 自 Root 的 AdbService）
    file_service: FileManagerService,
}

impl TransferCenter {
    pub fn new(file_service: FileManagerService) -> Self {
        Self {
            tasks: Vec::new(),
            file_service,
        }
    }

    /// 只读任务列表（UI 渲染）。
    pub fn tasks(&self) -> &[TransferTask] {
        &self.tasks
    }


    /// 活跃任务数（底部面板角标）。
    pub fn active_count(&self) -> usize {
        self.tasks
            .iter()
            .filter(|t| matches!(t.status, TransferStatus::Running))
            .count()
    }

    /// 清空已完成/失败/取消的任务记录。
    pub fn clear_finished(&mut self, cx: &mut Context<Self>) {
        self.tasks
            .retain(|t| matches!(t.status, TransferStatus::Running));
        cx.emit(TransferEvent::Changed);
        cx.notify();
    }

    /// 上传文件或目录：local → 设备 remote_dir。
    /// remote_dir 为设备目标目录；条目名取本地文件/目录名。
    /// 目录由 adb push 原生递归传输（真机实测）；总大小用递归统计。
    pub fn upload(&mut self, serial: String, local: PathBuf, remote_dir: String, cx: &mut Context<Self>) {
        let display_name = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| local.display().to_string());
        let is_dir = local.is_dir();
        // 目录：递归统计总大小（本地遍历，毫秒级）；文件：metadata 即可
        let total_size = if is_dir {
            Some(crate::domain::file::local_dir_size(&local))
        } else {
            std::fs::metadata(&local).ok().map(|m| m.len())
        };
        let remote = crate::domain::file::device_path_join(&remote_dir, &display_name);
        // adb push 语义：目录推到「父目录」（已存在同名目录时合并覆盖；
        // 推到完整目标路径会在目标已存在时产生嵌套 name/name）。文件推到完整目标路径。
        let push_target = if is_dir {
            remote_dir.clone()
        } else {
            remote.clone()
        };

        let started = self.file_service.start_push(&serial, &local, &push_target);
        let task_id = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        match started {
            Ok((handle, receiver)) => {
                self.tasks.insert(
                    0,
                    TransferTask {
                        id: task_id,
                        direction: TransferDirection::Upload,
                        serial: serial.clone(),
                        local: local.clone(),
                        remote: remote.clone(),
                        display_name,
                        is_dir,
                        total_size,
                        transferred: 0,
                        status: TransferStatus::Running,
                        handle: Some(handle.clone()),
                        started_at: now,
                        duration: None,
                    },
                );
                cx.emit(TransferEvent::TaskCreated);
                cx.emit(TransferEvent::Changed);
                cx.notify();
                self.spawn_progress_polling(task_id, cx);
                self.spawn_stream_watcher(task_id, handle, receiver, cx);
            }
            Err(err) => {
                // 启动失败也记录任务（失败状态），用户可见可重试
                self.tasks.insert(
                    0,
                    TransferTask {
                        id: task_id,
                        direction: TransferDirection::Upload,
                        serial,
                        local,
                        display_name,
                        remote,
                        is_dir,
                        total_size,
                        transferred: 0,
                        status: TransferStatus::Failed(err.to_string()),
                        handle: None,
                        started_at: now,
                        duration: Some(Duration::ZERO),
                    },
                );
                cx.emit(TransferEvent::TaskCreated);
                cx.emit(TransferEvent::Changed);
                cx.notify();
            }
        }
    }

    /// 下载文件或目录：设备 remote_path → 本地 local_dir。
    /// 目录由 adb pull 原生递归传输（实测生成 local_dir/name/）；
    /// is_dir 由调用方传入（UI 已知条目类型），设备端总大小由轮询任务经 du -sk 补查。
    /// local_name 指定本地落地文件名/目录名（None = 用设备端末段名；
    /// 应用管理导出 APK 时传"包名.apk"，避免全部叫 base.apk）。
    /// 返回任务 ID（第七阶段录屏页据 TaskFinished 事件识别自己发起的拉取）。
    pub fn download(
        &mut self,
        serial: String,
        remote_path: String,
        local_dir: PathBuf,
        local_name: Option<String>,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) -> u64 {
        let display_name = local_name.unwrap_or_else(|| {
            crate::domain::file::device_path_file_name(&remote_path).to_string()
        });
        let local = local_dir.join(&display_name);
        let task_id = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();

        let started = self.file_service.start_pull(&serial, &remote_path, &local);
        match started {
            Ok((handle, receiver)) => {
                self.tasks.insert(
                    0,
                    TransferTask {
                        id: task_id,
                        direction: TransferDirection::Download,
                        serial: serial.clone(),
                        local: local.clone(),
                        remote: remote_path.clone(),
                        display_name,
                        is_dir,
                        total_size: None, // 稍后由轮询任务补查设备端大小（文件 stat / 目录 du -sk）
                        transferred: 0,
                        status: TransferStatus::Running,
                        handle: Some(handle.clone()),
                        started_at: now,
                        duration: None,
                    },
                );
                cx.emit(TransferEvent::TaskCreated);
                cx.emit(TransferEvent::Changed);
                cx.notify();
                self.spawn_progress_polling(task_id, cx);
                self.spawn_stream_watcher(task_id, handle, receiver, cx);
                task_id
            }
            Err(err) => {
                self.tasks.insert(
                    0,
                    TransferTask {
                        id: task_id,
                        direction: TransferDirection::Download,
                        serial,
                        local,
                        remote: remote_path,
                        display_name,
                        is_dir,
                        total_size: None,
                        transferred: 0,
                        status: TransferStatus::Failed(err.to_string()),
                        handle: None,
                        started_at: now,
                        duration: Some(Duration::ZERO),
                    },
                );
                cx.emit(TransferEvent::TaskCreated);
                cx.emit(TransferEvent::Changed);
                cx.notify();
                task_id
            }
        }
    }

    /// 取消任务：kill adb 进程（流监视任务随后收到 Exit 并标记 Cancelled）。
    pub fn cancel(&mut self, task_id: u64, cx: &mut Context<Self>) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            if matches!(task.status, TransferStatus::Running) {
                if let Some(handle) = task.handle.take() {
                    handle.kill();
                }
                // 状态由流监视的 Exit 分支统一标记，保证与实际进程终止一致
            }
        }
        cx.notify();
    }

    /// 重试失败/取消的任务（按原参数重新发起）。
    pub fn retry(&mut self, task_id: u64, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.iter().find(|t| t.id == task_id) else {
            return;
        };
        if matches!(task.status, TransferStatus::Running) {
            return;
        }
        let (direction, serial, local, remote, is_dir) = (
            task.direction,
            task.serial.clone(),
            task.local.clone(),
            task.remote.clone(),
            task.is_dir,
        );
        match direction {
            TransferDirection::Upload => {
                // remote 是完整目标路径；upload 需要目录 + 文件名
                let dir = crate::domain::file::device_path_parent(&remote).to_string();
                self.upload(serial, local, dir, cx);
            }
            TransferDirection::Download => {
                let dir = local
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                // 保留原任务的本地名（可能是"包名.apk"这类自定义名）
                let name = local
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string());
                self.download(serial, remote, dir, name, is_dir, cx);
            }
        }
        // 移除旧的失败记录（新任务已插入队首）
        self.tasks.retain(|t| t.id != task_id);
        cx.emit(TransferEvent::Changed);
        cx.notify();
    }

    /// 进度轮询任务：上传查设备端大小（文件 stat / 目录 du -sk），
    /// 下载查本地大小（文件 metadata / 目录递归统计）。
    /// 仅在任务处于 Running 状态时持续；任务结束（状态变化）后自动退出。
    /// 轮询频率按开销分级：文件 500ms；目录下载（本地扫描）1s；目录上传（设备 du）2s。
    fn spawn_progress_polling(&self, task_id: u64, cx: &mut Context<Self>) {
        let file_service = self.file_service.clone();
        cx.spawn(async move |this, cx| {
            let mut tick = 0usize;
            let mut total_known = false;
            loop {
                cx.background_executor().timer(PROGRESS_POLL_INTERVAL).await;
                tick += 1;

                // 读取任务快照；任务消失或已结束则退出
                let snapshot = this
                    .update(cx, |center, _| {
                        center.tasks.iter().find(|t| t.id == task_id).map(|t| {
                            (
                                matches!(t.status, TransferStatus::Running),
                                t.direction == TransferDirection::Upload,
                                t.is_dir,
                                t.serial.clone(),
                                t.local.clone(),
                                t.remote.clone(),
                                t.total_size,
                            )
                        })
                    })
                    .ok()
                    .flatten();
                let Some((running, is_upload, is_dir, serial, local_path, remote_path, total_size)) =
                    snapshot
                else {
                    return;
                };
                if !running {
                    return;
                }

                // 按任务类型决定采样频率（tick 数）
                let interval_ticks = match (is_upload, is_dir) {
                    (_, false) => 1,
                    (false, true) => 2,
                    (true, true) => 4,
                };
                if tick % interval_ticks != 0 {
                    continue;
                }

                // 采样已传输字节：目标端当前大小
                let transferred = if is_upload {
                    if is_dir {
                        file_service.remote_dir_size(&serial, &remote_path).await
                    } else {
                        file_service.remote_file_size(&serial, &remote_path).await
                    }
                } else if is_dir {
                    Some(crate::domain::file::local_dir_size(&local_path))
                } else {
                    std::fs::metadata(&local_path).ok().map(|m| m.len())
                };

                // 下载任务的总大小查一次源端（成功前每轮重试，成功后不再查）
                let total = if total_size.is_none() && !is_upload && !total_known {
                    let queried = if is_dir {
                        file_service.remote_dir_size(&serial, &remote_path).await
                    } else {
                        file_service.remote_file_size(&serial, &remote_path).await
                    };
                    if queried.is_some() {
                        total_known = true;
                    }
                    queried
                } else {
                    total_size
                };

                let Some(transferred) = transferred else {
                    continue; // 目标尚未创建或查询失败，下轮再试
                };

                let _ = this.update(cx, |center, cx| {
                    if let Some(task) = center.tasks.iter_mut().find(|t| t.id == task_id) {
                        if matches!(task.status, TransferStatus::Running) {
                            task.transferred = transferred;
                            if task.total_size.is_none() {
                                task.total_size = total;
                            }
                            cx.emit(TransferEvent::Changed);
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// 输出流监视：等待 adb push/pull 进程退出，解析结果并落终态。
    fn spawn_stream_watcher(
        &self,
        task_id: u64,
        handle: ProcessHandle,
        mut receiver: futures::channel::mpsc::UnboundedReceiver<StreamChunk>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut stderr_tail = String::new();
            let mut stdout_tail = String::new();
            let mut exit_code: Option<i32> = None;
            while let Some(chunk) = receiver.next().await {
                match chunk {
                    StreamChunk::Stdout(bytes) => {
                        stdout_tail.push_str(&String::from_utf8_lossy(&bytes));
                        // 只保留尾部（完成汇总行在最后）
                        if stdout_tail.len() > 4096 {
                            let start = stdout_tail.len() - 2048;
                            stdout_tail = stdout_tail[start..].to_string();
                        }
                    }
                    StreamChunk::Stderr(bytes) => {
                        stderr_tail.push_str(&String::from_utf8_lossy(&bytes));
                        if stderr_tail.len() > 4096 {
                            let start = stderr_tail.len() - 2048;
                            stderr_tail = stderr_tail[start..].to_string();
                        }
                    }
                    StreamChunk::Exit(code) => {
                        exit_code = code;
                        break;
                    }
                }
            }

            let killed = handle.is_kill_requested();
            let _ = this.update(cx, |center, cx| {
                if let Some(task) = center.tasks.iter_mut().find(|t| t.id == task_id) {
                    if !matches!(task.status, TransferStatus::Running) {
                        return; // 已被取消等操作置为终态
                    }
                    task.handle = None;
                    // 落终态即固化用时（第三轮返工 #4）
                    let elapsed = task.started_at.elapsed();
                    task.duration = Some(elapsed);
                    task.status = if killed {
                        TransferStatus::Cancelled
                    } else if exit_code == Some(0) {
                        // 完成：进度置满
                        if let Some(total) = task.total_size {
                            task.transferred = total;
                        }
                        TransferStatus::Completed
                    } else {
                        let raw = if stderr_tail.trim().is_empty() {
                            stdout_tail.trim()
                        } else {
                            stderr_tail.trim()
                        };
                        let explain = match exit_code {
                            None => "传输进程被终止".to_string(),
                            Some(code) => format!("传输失败（adb 退出码 {code}）"),
                        };
                        TransferStatus::Failed(format!("{explain}：{raw}"))
                    };
                    let status_desc = match &task.status {
                        TransferStatus::Completed => format!("完成：{}", task.display_name),
                        TransferStatus::Failed(msg) => format!("失败：{msg}"),
                        TransferStatus::Cancelled => format!("已取消：{}", task.display_name),
                        TransferStatus::Running => unreachable!(),
                    };
                    tracing::info!("传输任务#{task_id} {status_desc}");
                    // 写操作日志（不弹通知）：方向/内容/来源→目标/大小/用时
                    // 完整记录（第三轮返工 #3；「操作事件」Tab 可回溯）
                    let (source, target) = task.source_target();
                    let kind = match task.direction {
                        TransferDirection::Upload => "上传",
                        TransferDirection::Download => "下载",
                    };
                    let name_suffix = if task.is_dir { "（目录）" } else { "" };
                    let size_text = task
                        .total_size
                        .map(|total| format!("{}，", crate::domain::file::human_size(total)))
                        .unwrap_or_default();
                    let duration_text = format_duration(elapsed);
                    let (level, message) = match &task.status {
                        TransferStatus::Completed => (
                            OpLogLevel::Success,
                            format!(
                                "{kind}完成：{}{name_suffix}（{source} → {target}，{size_text}用时 {duration_text}）",
                                task.display_name
                            ),
                        ),
                        TransferStatus::Failed(msg) => (
                            OpLogLevel::Error,
                            format!(
                                "{kind}失败：{}{name_suffix}（{source} → {target}，已传 {}，用时 {duration_text}）：{msg}",
                                task.display_name,
                                crate::domain::file::human_size(task.transferred)
                            ),
                        ),
                        TransferStatus::Cancelled => (
                            OpLogLevel::Warning,
                            format!(
                                "{kind}已取消：{}{name_suffix}（{source} → {target}，已传 {}，用时 {duration_text}）",
                                task.display_name,
                                crate::domain::file::human_size(task.transferred)
                            ),
                        ),
                        TransferStatus::Running => unreachable!(),
                    };
                    operation_log::record(cx, level, message);
                    // 终态事件：文件浏览器按方向刷新对应列表（成功才刷新）
                    cx.emit(TransferEvent::TaskFinished {
                        task_id,
                        serial: task.serial.clone(),
                        direction: task.direction,
                        succeeded: matches!(task.status, TransferStatus::Completed),
                    });
                    cx.emit(TransferEvent::Changed);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Drop for TransferCenter {
    fn drop(&mut self) {
        // 应用退出时终止全部进行中的传输进程（约束 3.4-5）
        for task in &mut self.tasks {
            if let Some(handle) = task.handle.take() {
                handle.kill();
            }
        }
    }
}

/// 供 UI 显示的状态文本。
pub fn status_label(status: &TransferStatus) -> SharedString {
    match status {
        TransferStatus::Running => "传输中".into(),
        TransferStatus::Completed => "已完成".into(),
        TransferStatus::Failed(_) => "失败".into(),
        TransferStatus::Cancelled => "已取消".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 用时格式化分级() {
        assert_eq!(format_duration(Duration::from_millis(350)), "350 毫秒");
        assert_eq!(format_duration(Duration::from_millis(3200)), "3.2 秒");
        assert_eq!(format_duration(Duration::from_secs(59)), "59.0 秒");
        assert_eq!(format_duration(Duration::from_secs(90)), "1 分 30 秒");
        assert_eq!(format_duration(Duration::from_secs(3600)), "1 小时 0 分");
    }
}
