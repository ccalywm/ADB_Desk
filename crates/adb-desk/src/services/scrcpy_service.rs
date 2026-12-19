// ScrcpyService：scrcpy 投屏会话管理（第八阶段，Root 长驻实体）。
//
// 职责（仅集成官方可执行程序，禁止重写 scrcpy 协议）：
// - 多设备会话管理：HashMap<serial, 会话>，互不干扰（约束 3.4-3 生命周期明确）；
// - 启动：spawn scrcpy.exe，argv 数组直传（约束 3.1-5，domain::scrcpy::build_args）；
//   环境变量注入 ADB=<项目选定 adb>（D-029：scrcpy 5.x 无 --adb-path，
//   不注入会用自带/PATH 的 adb，版本不一致导致共享 Server 被反复重启，
//   KI-002 红线，约束 3.1-9）；
// - 结束：kill 进程句柄（scrcpy 收到终止自行清理设备端 scrcpy-server，官方行为）；
//   用户直接关投屏窗口 / 设备断开 / 崩溃 → 流消费收到 Exit → 移除会话 +
//   中文状态 + stderr 原文保留（约束 3.3-5）；
// - 录屏：params.record_path 有值时 scrcpy 原生 -r（投屏窗口+录制同进程，
//   用户确认形态）；进程结束（无论何种方式）scrcpy 自行收尾 mp4，
//   会话移除时校验 moov 完整性并记录（domain::capture::mp4_has_moov）；
// - Drop 即 kill 全部会话（约束 3.4-5，WM_CLOSE 零残留）。
//
// 生命周期联动：设备断开由 Root 在 DeviceService observe 回调中调用
// on_device_disconnected 清理对应会话（事件驱动，非轮询）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, SharedString};

use crate::domain::scrcpy::{build_args, params_summary, ScrcpyParams};
use crate::infra::process::{spawn_streaming_env, ProcessHandle, StreamChunk};

/// stderr 尾部保留长度（会话异常退出时展示原始错误，约束 3.3-5）。
const STDERR_TAIL_LIMIT: usize = 4096;

/// 单个投屏会话。
pub struct ScrcpySession {
    /// 启动参数快照（会话列表展示摘要）
    pub params: ScrcpyParams,
    /// 启动时刻（已运行时长展示）
    pub started_at: Instant,
    /// 进程句柄（kill 即终止投屏）
    handle: ProcessHandle,
    /// 会话代际号（防旧消费任务竞态，同 LogcatService 模式）
    generation: u64,
    /// 已请求优雅停止（WM_CLOSE 已投递，等待 Exit；区分「用户停止」与
    /// 「用户直接关窗口」的状态消息）
    stop_requested: bool,
    /// 设备断开清理已处理（DeviceService observe 在设备「离线→移除」时
    /// 会触发多次，kill 幂等但日志/事件只需一次）
    disconnect_handled: bool,
}

/// ScrcpyService 事件（页面订阅刷新）。
#[derive(Debug, Clone)]
pub enum ScrcpyEvent {
    /// 会话列表或状态变化（启动/结束/异常退出），页面刷新
    Changed,
}

impl EventEmitter<ScrcpyEvent> for ScrcpyService {}

/// scrcpy 投屏服务（Root 长驻实体；跨页面切换投屏继续——scrcpy 窗口
/// 独立于应用窗口存在，语义与传输任务一致）。
pub struct ScrcpyService {
    /// scrcpy 可执行文件路径（Root 检测后经 set_scrcpy_path 注入）
    scrcpy_path: Option<PathBuf>,
    /// 项目选定的 adb 路径（启动会话时注入 ADB 环境变量，D-029）
    adb_path: Option<PathBuf>,
    /// 活跃会话：serial → 会话
    sessions: HashMap<String, ScrcpySession>,
    /// 会话代际号计数（每次启动递增；消费任务持代际号，不符即退出）
    generation: u64,
    /// 最近状态消息（中文；异常退出附原始 stderr）
    status_message: Option<SharedString>,
    /// 状态消息是否为错误（页面着色区分）
    status_is_error: bool,
}

impl ScrcpyService {
    pub fn new() -> Self {
        Self {
            scrcpy_path: None,
            adb_path: None,
            sessions: HashMap::new(),
            generation: 0,
            status_message: None,
            status_is_error: false,
        }
    }

    // ---- 只读访问（页面渲染用） ----

    pub fn scrcpy_path(&self) -> Option<&Path> {
        self.scrcpy_path.as_deref()
    }

    /// 活跃会话列表（按 serial 排序保证渲染稳定）。
    pub fn sessions(&self) -> Vec<(&str, &ScrcpyParams, Instant)> {
        let mut list: Vec<_> = self
            .sessions
            .iter()
            .map(|(serial, s)| (serial.as_str(), &s.params, s.started_at))
            .collect();
        list.sort_by_key(|(serial, _, _)| *serial);
        list
    }

    pub fn is_mirroring(&self, serial: &str) -> bool {
        self.sessions.contains_key(serial)
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn status_message(&self) -> Option<&SharedString> {
        self.status_message.as_ref()
    }

    pub fn status_is_error(&self) -> bool {
        self.status_is_error
    }

    // ---- 路径注入（Root 检测/设置页回调） ----

    /// 设置 scrcpy 路径（None = 未检测到/清除）。
    pub fn set_scrcpy_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.scrcpy_path = path;
        cx.emit(ScrcpyEvent::Changed);
    }

    /// 同步项目选定的 adb 路径（Root 的 ADB 检测完成后调用；
    /// 每次启动会话时读取，注入 ADB 环境变量，D-029）。
    pub fn set_adb_path(&mut self, path: Option<PathBuf>) {
        self.adb_path = path;
    }

    // ---- 会话控制 ----

    /// 启动投屏会话。同 serial 已在投屏则拒绝（一设备一窗口）。
    /// record_path 有值时走 scrcpy 原生 -r（投屏+录制同进程）。
    pub fn start(
        &mut self,
        serial: String,
        params: ScrcpyParams,
        cx: &mut Context<Self>,
    ) {
        let Some(scrcpy_path) = self.scrcpy_path.clone() else {
            self.set_status(
                "未检测到 scrcpy：请先在设置页指定 scrcpy 可执行文件路径（官方发布页 github.com/Genymobile/scrcpy/releases）",
                true,
            );
            cx.emit(ScrcpyEvent::Changed);
            return;
        };
        if self.sessions.contains_key(&serial) {
            self.set_status(format!("设备 {serial} 已在投屏中"), true);
            cx.emit(ScrcpyEvent::Changed);
            return;
        }

        // 录屏文件落地前确保目录存在（export_dir 可能尚未创建）
        if let Some(record) = &params.record_path {
            if let Some(parent) = Path::new(record).parent() {
                if let Err(err) = std::fs::create_dir_all(parent) {
                    self.set_status(format!("创建录屏目录失败：{err}"), true);
                    cx.emit(ScrcpyEvent::Changed);
                    return;
                }
            }
        }

        let program = scrcpy_path.to_string_lossy().to_string();
        let args = build_args(&serial, &params);
        // ADB 环境变量：与项目 AdbService 同一 adb（D-029，KI-002 红线）
        let adb_env: Vec<(String, String)> = self
            .adb_path
            .as_ref()
            .map(|p| vec![("ADB".to_string(), p.to_string_lossy().to_string())])
            .unwrap_or_default();
        let envs: Vec<(&str, &str)> = adb_env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();

        let executor = cx.background_executor().clone();
        match spawn_streaming_env(&program, &args, &envs, &executor) {
            Ok(streaming) => {
                self.generation += 1;
                let gen = self.generation;
                let summary = params_summary(&params);
                tracing::info!(
                    "scrcpy 投屏启动：设备 {serial}（代际 {gen}，参数：{summary}）"
                );
                self.sessions.insert(
                    serial.clone(),
                    ScrcpySession {
                        params,
                        started_at: Instant::now(),
                        handle: streaming.handle,
                        generation: gen,
                        stop_requested: false,
                        disconnect_handled: false,
                    },
                );
                self.set_status(format!("投屏已启动：{serial}（{summary}）"), false);
                cx.emit(ScrcpyEvent::Changed);
                self.spawn_session_consumer(serial, gen, streaming.receiver, cx);
            }
            Err(err) => {
                tracing::error!("启动 scrcpy 失败：{err}");
                self.set_status(format!("启动 scrcpy 失败：{err}"), true);
                cx.emit(ScrcpyEvent::Changed);
            }
        }
    }

    /// 停止指定设备的投屏。
    ///
    /// 优雅退出优先（D-030）：向 scrcpy 窗口投递 WM_CLOSE——等同用户点关闭
    /// 按钮，scrcpy 走完整退出流程（录制中的 mp4 由 muxer 正常收尾，moov
    /// 完整可播放，实测退出码 0）。进程真正退出后由流消费 Exit 分支统一
    /// 移除会话并校验录屏文件（保证与实际终止一致，同 TransferCenter 模式）。
    /// WM_CLOSE 失败（窗口找不到等）回退 kill，并如实提示录屏可能不完整。
    pub fn stop(&mut self, serial: &str, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.get(serial) else {
            return;
        };
        let title = crate::domain::scrcpy::window_title(serial);
        if crate::infra::process::request_graceful_exit(&session.handle, &title) {
            // 优雅退出已请求；会话保留，等待 Exit 分支移除（防重复点击：
            // 会话仍在时 is_mirroring=true，页面「开始投屏」保持禁用）
            if let Some(session) = self.sessions.get_mut(serial) {
                session.stop_requested = true;
            }
            tracing::info!("scrcpy 优雅退出已请求：设备 {serial}（窗口「{title}」）");
            self.set_status(format!("正在停止投屏：{serial}…"), false);
            cx.emit(ScrcpyEvent::Changed);
            return;
        }
        // 回退：强制终止（录屏场景 muxer 未收尾，如实提示）
        let session = self.sessions.remove(serial).expect("session checked above");
        session.handle.kill();
        if let Some(record) = &session.params.record_path {
            check_record_integrity(record);
            self.set_status(
                format!(
                    "投屏已强制停止：{serial}（优雅退出失败，录屏文件可能不完整：{record}）"
                ),
                true,
            );
            cx.emit(ScrcpyEvent::Changed);
            return;
        }
        tracing::info!("scrcpy 投屏已强制停止：设备 {serial}");
        self.set_status(format!("投屏已停止：{serial}"), false);
        cx.emit(ScrcpyEvent::Changed);
    }

    /// 设备断开联动清理（Root 在 DeviceService observe 回调中调用；
    /// scrcpy 进程通常随设备断开自行退出，此处兜底 kill 防孤儿）。
    /// 会话移除统一由流消费的 Exit 分支处理（保证与实际进程终止一致，
    /// 录屏文件完整性校验也在该路径执行）。
    /// 设备断开联动清理（Root 在 DeviceService observe 回调中调用；
    /// scrcpy 进程通常随设备断开自行退出，此处兜底 kill 防孤儿）。
    /// 会话移除统一由流消费的 Exit 分支处理（保证与实际进程终止一致，
    /// 录屏文件完整性校验也在该路径执行）。
    ///
    /// DeviceService 在设备「离线→移除」时会多次触发 observe，故用
    /// disconnect_handled 标记保证 kill/日志/事件只做一次（kill 本身幂等，
    /// 但避免重复日志与事件）。
    pub fn on_device_disconnected(&mut self, serial: &str, cx: &mut Context<Self>) {
        let Some(session) = self.sessions.get_mut(serial) else {
            return;
        };
        if session.disconnect_handled {
            return;
        }
        session.disconnect_handled = true;
        session.handle.kill();
        tracing::info!("设备断开，scrcpy 会话已终止：{serial}");
        cx.emit(ScrcpyEvent::Changed);
    }

    /// 会话流消费：stderr 收集 + Exit 移除会话（代际号防竞态）。
    fn spawn_session_consumer(
        &mut self,
        serial: String,
        gen: u64,
        mut receiver: futures::channel::mpsc::UnboundedReceiver<StreamChunk>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut stderr_tail = String::new();
            while let Some(chunk) = receiver.next().await {
                match chunk {
                    // scrcpy 正常运行时 stdout 无内容，忽略
                    StreamChunk::Stdout(_) => {}
                    StreamChunk::Stderr(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let _ = this.update(cx, |svc, _| {
                            if svc.session_generation(&serial) == Some(gen) {
                                stderr_tail.push_str(&text);
                                if stderr_tail.len() > STDERR_TAIL_LIMIT {
                                    let drain_to = stderr_tail.len() - STDERR_TAIL_LIMIT;
                                    stderr_tail.drain(..drain_to);
                                }
                            }
                        });
                    }
                    StreamChunk::Exit(code) => {
                        let _ = this.update(cx, |svc, cx| {
                            if svc.session_generation(&serial) != Some(gen) {
                                return; // 已被新会话取代/已移除
                            }
                            svc.on_session_exit(&serial, code, &stderr_tail, cx);
                        });
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// 进程退出处理：区分用户停止（会话已移除）与自然退出/异常。
    fn on_session_exit(
        &mut self,
        serial: &str,
        code: Option<i32>,
        stderr: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.sessions.remove(serial) else {
            return; // stop() 已移除并处理
        };
        let elapsed = session.started_at.elapsed();
        // 录屏会话：校验 mp4 moov 完整性（优雅退出时 scrcpy 已收尾，应完整；
        // 异常退出可能不完整，如实报告不冒充成功）
        let record_integrity = session
            .params
            .record_path
            .as_ref()
            .map(|record| check_record_integrity(record));
        let stderr_trimmed = stderr.trim();
        tracing::info!(
            "scrcpy 会话退出：{serial}（code={code:?}，运行 {:.1} 秒，stderr {} 字节）",
            elapsed.as_secs_f32(),
            stderr_trimmed.len()
        );
        // 录屏完整性附注（成功=「录屏已保存」；false/None=中文警示）
        let record_note = match record_integrity {
            Some(Some(true)) => "，录屏已保存（文件完整）".to_string(),
            Some(Some(false)) => "，录屏文件可能不完整（缺 moov）".to_string(),
            Some(None) => "，录屏文件为空或不可读".to_string(),
            None => String::new(),
        };
        if session.stop_requested || code == Some(0) || code == None {
            // 用户点停止（WM_CLOSE 优雅退出）/ 直接关投屏窗口 / 被终止
            let verb = if session.stop_requested {
                "投屏已停止"
            } else {
                "投屏已结束"
            };
            self.set_status(
                format!(
                    "{verb}：{serial}（运行 {:.0} 秒{record_note}）",
                    elapsed.as_secs_f32()
                ),
                false,
            );
        } else {
            // 异常退出（此分支 code 必为 Some(非0)）：中文解释 + 原始 stderr
            // 保留（约束 3.3-5）
            let code_value = code.unwrap_or(-1);
            let mut message = format!(
                "scrcpy 进程异常退出（退出码 {code_value}）：{serial}（运行 {:.0} 秒{record_note}）",
                elapsed.as_secs_f32()
            );
            if !stderr_trimmed.is_empty() {
                message.push_str("（原始输出：");
                // 只取尾部关键行，避免长日志刷屏
                let tail: String = stderr_trimmed
                    .lines()
                    .rev()
                    .take(3)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ");
                message.push_str(&tail);
                message.push('）');
            }
            tracing::warn!("scrcpy 会话异常退出：{message}");
            self.set_status(message, true);
        }
        cx.emit(ScrcpyEvent::Changed);
    }

    fn session_generation(&self, serial: &str) -> Option<u64> {
        self.sessions.get(serial).map(|s| s.generation)
    }

    fn set_status(&mut self, message: impl Into<SharedString>, is_error: bool) {
        self.status_message = Some(message.into());
        self.status_is_error = is_error;
    }
}

impl Drop for ScrcpyService {
    fn drop(&mut self) {
        // 应用退出时终止全部投屏进程（约束 3.4-5，WM_CLOSE 零残留）
        for (_, session) in self.sessions.drain() {
            session.handle.kill();
        }
    }
}

/// 校验录屏文件 moov 完整性，返回 Some(true)=完整 / Some(false)=缺 moov
/// 可能不可播放 / None=文件不可读或为空（scrcpy 被强制终止时 muxer
/// 未收尾的真实结果如实报告，不冒充成功）。
fn check_record_integrity(record: &str) -> Option<bool> {
    let path = Path::new(record);
    match std::fs::read(path) {
        Ok(bytes) if bytes.is_empty() => {
            tracing::warn!("scrcpy 录屏文件为空：{record}");
            None
        }
        Ok(bytes) => {
            let ok = crate::domain::capture::mp4_has_moov(&bytes);
            tracing::info!(
                "scrcpy 录屏文件校验：{record}（{} 字节，moov 完整性 {ok}）",
                bytes.len()
            );
            Some(ok)
        }
        Err(err) => {
            tracing::warn!("scrcpy 录屏文件不可读：{record}（{err}）");
            None
        }
    }
}
