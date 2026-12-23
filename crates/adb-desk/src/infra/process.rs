// 外部进程管理：一次性命令执行与长驻流式进程。
//
// 设计约束（AGENTS.md 3.1 / 3.4）：
// - 一律使用参数数组传参（async_process::Command），禁止字符串拼接 Shell；
// - 子进程 IO 为异步（async-process 自带全局回收线程，与 gpui 后台执行器兼容，DECISIONS D-003）；
// - 所有进程持有 kill 句柄，句柄全部释放时自动终止进程，防止孤儿进程（约束 3.4-3/5）；
// - 超时不在本层轮询：调用方用 gpui 执行器 timer 与命令 Future 竞速，超时后调用句柄 kill()。

use std::future::Future;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_process::{Child, Command};
#[cfg(windows)]
use async_process::windows::CommandExt as _;
use futures::channel::mpsc;
use futures_lite::io::AsyncReadExt as _;

/// Windows 下隐藏子进程控制台窗口（GUI 应用要求）。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 一次性命令的执行结果。stdout/stderr 按 UTF-8 有损转换
/// （ADB 输出偶含非法字节，不得因编码问题丢弃原始信息）。
#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    /// 进程退出码；进程被 kill 时为 None
    pub code: Option<i32>,
    /// 是否因超时/取消被强制终止
    pub killed: bool,
}

impl CommandOutput {
    /// 退出码为 0 视为成功。
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// 进程错误。用户可见消息遵循中文提示规范，同时保留原始错误信息。
#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error("进程启动失败：{message}（程序：{program}）")]
    SpawnFailed { program: String, message: String },
}

/// 句柄内部：最后一个 ProcessHandle 克隆释放时终止进程（明确生命周期）。
struct HandleInner {
    child: Mutex<Option<Child>>,
    killed: AtomicBool,
}

impl Drop for HandleInner {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.lock().ok().and_then(|mut g| g.take()) {
            let _ = child.kill();
        }
    }
}

/// 进程终止句柄。可跨线程克隆；kill 幂等。
#[derive(Clone)]
pub struct ProcessHandle {
    inner: Arc<HandleInner>,
}

impl ProcessHandle {
    fn new(child: Child) -> Self {
        Self {
            inner: Arc::new(HandleInner {
                child: Mutex::new(Some(child)),
                killed: AtomicBool::new(false),
            }),
        }
    }

    /// 强制终止进程（Windows 为 TerminateProcess）。幂等；进程已退出时无副作用。
    pub fn kill(&self) {
        self.inner.killed.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.inner.child.lock() {
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        }
    }

    /// 是否已请求终止（供结果标记 killed）。
    pub fn is_kill_requested(&self) -> bool {
        self.inner.killed.load(Ordering::SeqCst)
    }

    /// 子进程 PID（unix 平台 SIGINT 优雅退出用；Windows 走窗口标题查找，
    /// 不需要 PID，故仅 unix 编译，避免未使用告警）。
    #[cfg(unix)]
    pub fn id(&self) -> Option<u32> {
        self.inner
            .child
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|child| child.id()))
    }
}

/// 请求子进程优雅退出（第八阶段：scrcpy 录屏会话收尾，同 D-027 语义——
/// 直接 kill 会让 mp4 muxer 缺 moov 原子不可播放；scrcpy 走正常退出路径
/// 才执行 "Recording complete" 收尾）。
///
/// Windows：向目标进程的主窗口投递 WM_CLOSE（等同用户点窗口关闭按钮；
/// scrcpy 的 SDL 窗口收到后走完整退出流程，实测退出码 0 且录制收尾）。
/// 不用 GenerateConsoleCtrlEvent——本应用是无控制台的 GUI 进程，无法向
/// 子进程的控制台投递 Ctrl+C（API 要求共享控制台，必然失败）。
/// 窗口经标题查找（scrcpy 启动时 --window-title 指定了唯一标题）。
/// unix：libc::kill(pid, SIGINT)（scrcpy 注册了 SIGINT 处理，extern
/// 自声明不新增 crate 依赖，同 operation_log 模式）。
///
/// 返回 false 表示优雅退出请求失败（调用方应回退 kill 并如实报告风险）。
#[cfg(windows)]
pub fn request_graceful_exit(_handle: &ProcessHandle, window_title: &str) -> bool {
    use std::os::windows::ffi::OsStrExt as _;
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }
    const WM_CLOSE: u32 = 0x0010;
    let wide: Vec<u16> = std::ffi::OsStr::new(window_title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
    if hwnd == 0 {
        tracing::warn!("未找到标题为「{window_title}」的窗口，无法请求优雅退出");
        return false;
    }
    let ok = unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0;
    if ok {
        tracing::info!("已向窗口「{window_title}」投递 WM_CLOSE（优雅退出）");
    } else {
        tracing::warn!("WM_CLOSE 投递失败：窗口「{window_title}」");
    }
    ok
}

/// unix 平台：SIGINT（scrcpy 注册了 SIGINT 处理函数做录制收尾）。
#[cfg(unix)]
pub fn request_graceful_exit(handle: &ProcessHandle, _window_title: &str) -> bool {
    let Some(pid) = handle.id() else {
        return false;
    };
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    const SIGINT: i32 = 2;
    let ok = unsafe { kill(pid as i32, SIGINT) } == 0;
    if ok {
        tracing::info!("已向进程 {pid} 发送 SIGINT（优雅退出）");
    } else {
        tracing::warn!("SIGINT 发送失败：进程 {pid}");
    }
    ok
}

#[cfg(not(any(windows, unix)))]
pub fn request_graceful_exit(_handle: &ProcessHandle, _window_title: &str) -> bool {
    false
}

/// 构造统一的 Command：参数数组、管道、无控制台窗口。
fn build_command(program: &str, args: &[String]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    // 不依赖 Drop 自动 kill（句柄统一管理），但防止 async-process 默认行为差异
    command.kill_on_drop(false);
    command
}

/// 在后台执行一次性命令，返回 (终止句柄, 结果 Future)。
///
/// Future 必须在 gpui 后台执行器（background_spawn）上 await。
/// 超时由调用方实现：与 executor timer 竞速，超时后调用 handle.kill()，
/// Future 随即以 killed=true 结束。
pub fn run(
    program: &str,
    args: &[String],
) -> Result<
    (
        ProcessHandle,
        impl Future<Output = Result<CommandOutput, ProcessError>> + Send,
    ),
    ProcessError,
> {
    let mut child = build_command(program, args).spawn().map_err(|err| {
        ProcessError::SpawnFailed {
            program: program.to_string(),
            message: err.to_string(),
        }
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    // status() 返回不借用 self 的 Future（内部克隆 Arc），可先取出再移交句柄
    let status_future = child.status();
    let handle = ProcessHandle::new(child);
    let killed_flag = handle.clone();

    let future = async move {
        // stdout / stderr / 退出状态并行等待，避免管道写满导致子进程阻塞
        let (stdout_bytes, stderr_bytes, status_result) = futures::join!(
            read_pipe_to_end(stdout),
            read_pipe_to_end(stderr),
            status_future
        );

        let code = status_result.ok().and_then(|status| status.code());
        Ok(CommandOutput {
            stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
            code,
            killed: killed_flag.is_kill_requested(),
        })
    };
    Ok((handle, future))
}

/// 把异步管道读尽为字节；None 或读取错误时返回已读部分。
async fn read_pipe_to_end<R: futures_lite::io::AsyncRead + Unpin + Send>(
    mut pipe: Option<R>,
) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(pipe) = pipe.as_mut() {
        let _ = pipe.read_to_end(&mut buf).await;
    }
    buf
}

/// 二进制安全的一次性执行结果（第七阶段：截图 PNG 字节流）。
/// stdout 保留原始字节（有损 UTF-8 转换会破坏二进制数据）；
/// stderr 仍转字符串（只用于报错展示）。
#[derive(Debug, Clone)]
pub struct BytesOutput {
    pub stdout: Vec<u8>,
    pub stderr: String,
    /// 进程退出码；进程被 kill 时为 None
    pub code: Option<i32>,
    /// 是否因超时/取消被强制终止
    pub killed: bool,
}

impl BytesOutput {
    /// 退出码为 0 视为成功。
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// 在后台执行一次性命令，stdout 以原始字节返回（exec-out screencap 等
/// 二进制流场景；与 `run` 同构，仅 stdout 类型不同）。
pub fn run_bytes(
    program: &str,
    args: &[String],
) -> Result<
    (
        ProcessHandle,
        impl Future<Output = Result<BytesOutput, ProcessError>> + Send,
    ),
    ProcessError,
> {
    let mut child = build_command(program, args).spawn().map_err(|err| {
        ProcessError::SpawnFailed {
            program: program.to_string(),
            message: err.to_string(),
        }
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let status_future = child.status();
    let handle = ProcessHandle::new(child);
    let killed_flag = handle.clone();

    let future = async move {
        let (stdout_bytes, stderr_bytes, status_result) = futures::join!(
            read_pipe_to_end(stdout),
            read_pipe_to_end(stderr),
            status_future
        );

        let code = status_result.ok().and_then(|status| status.code());
        Ok(BytesOutput {
            stdout: stdout_bytes,
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
            code,
            killed: killed_flag.is_kill_requested(),
        })
    };
    Ok((handle, future))
}

/// 流式输出块（长驻进程）。字节级透传，由上层按协议分帧
/// （track-devices 是 4 位十六进制长度前缀帧，不能按行切分）。
#[derive(Debug, Clone)]
pub enum StreamChunk {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    /// 进程已退出（被 kill 时退出码为 None）
    Exit(Option<i32>),
}

/// 长驻流式进程：输出通过 channel 推给消费方（gpui 异步任务）。
pub struct StreamingProcess {
    /// 输出流接收端
    pub receiver: mpsc::UnboundedReceiver<StreamChunk>,
    /// 终止句柄
    pub handle: ProcessHandle,
}

/// 启动长驻流式进程，并在给定后台执行器上挂读取任务。
///
/// stdout/stderr 各一个读取任务持续推送字节块；进程退出后推送 Exit。
/// 句柄释放或显式 kill 时进程被终止，读取任务随管道 EOF 自然结束（约束 3.4-5）。
pub fn spawn_streaming(
    program: &str,
    args: &[String],
    executor: &gpui_kit::BackgroundExecutor,
) -> Result<StreamingProcess, ProcessError> {
    spawn_streaming_env(program, args, &[], executor)
}

/// 启动长驻流式进程（附加环境变量）。
/// 第八阶段 scrcpy 用：注入 ADB=<项目选定 adb> 环境变量——scrcpy 5.x 没有
/// --adb-path 参数（--help 实测核对），官方指定 adb 的唯一途径是 ADB 环境变量；
/// 不注入时 scrcpy 会用 PATH 或自带 adb.exe，与项目 AdbService 的 adb 版本
/// 不一致会导致共享的 ADB Server 被反复重启（KI-002，约束 3.1-9）。
pub fn spawn_streaming_env(
    program: &str,
    args: &[String],
    envs: &[(&str, &str)],
    executor: &gpui_kit::BackgroundExecutor,
) -> Result<StreamingProcess, ProcessError> {
    let mut command = build_command(program, args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(|err| {
        ProcessError::SpawnFailed {
            program: program.to_string(),
            message: err.to_string(),
        }
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let status_future = child.status();
    let handle = ProcessHandle::new(child);

    let (tx, receiver) = mpsc::unbounded::<StreamChunk>();

    // stdout 读取任务
    if let Some(mut stdout) = stdout {
        let tx_out = tx.clone();
        executor
            .spawn(async move {
                let mut buf = [0u8; 4096];
                loop {
                    match stdout.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx_out
                                .unbounded_send(StreamChunk::Stdout(buf[..n].to_vec()))
                                .is_err()
                            {
                                break; // 接收端已释放
                            }
                        }
                    }
                }
            })
            .detach();
    }
    // stderr 读取任务
    if let Some(mut stderr) = stderr {
        let tx_err = tx.clone();
        executor
            .spawn(async move {
                let mut buf = [0u8; 4096];
                loop {
                    match stderr.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx_err
                                .unbounded_send(StreamChunk::Stderr(buf[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            })
            .detach();
    }
    // 退出通知任务
    let tx_exit = tx;
    executor
        .spawn(async move {
            let status = status_future.await.ok();
            let _ = tx_exit.unbounded_send(StreamChunk::Exit(
                status.as_ref().and_then(|s| s.code()),
            ));
        })
        .detach();

    Ok(StreamingProcess { receiver, handle })
}

/// 对 Android 远程 Shell 参数做安全引用（约束 3.1-7：本地 argv 与设备端转义明确区分）。
///
/// 使用场景：把用户提供的值嵌入 `adb shell "<设备端命令>"` 时。
/// 规则：单引号包裹，内部单引号替换为 `'\''`。本地参数一律走 argv 数组，不经此函数。
/// 第三阶段（文件管理）起在设备端命令拼接中使用。
#[allow(dead_code)]
pub fn quote_device_arg(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// 构造设备端 root 命令（`su 0 sh -c '<cmd>'`）。
///
/// **为什么不用 Magisk 的 `su -c`（返工 R4，D-036）**：AOSP 简单 su
/// （/system/xbin/su，setuid root）把 `-c` 当成目标 uid 解析，报
/// `su: invalid uid/gid '-c'`——真机 172.16.14.18 即此类，导致 root
/// 探测/提权全失败。`su 0 sh -c` 显式指定目标 uid=0 + 内层 sh 执行，
/// 真机双验证 Magisk 与 AOSP su 都返回 uid=0，一套语法通吃。
/// 内层命令经 quote_device_arg 单引号引用（约束 3.1-7）。
pub fn su_root_cmd(cmd: &str) -> String {
    format!("su 0 sh -c {}", quote_device_arg(cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 设备端参数引用() {
        assert_eq!(quote_device_arg("hello"), "'hello'");
        assert_eq!(quote_device_arg("a'b"), "'a'\\''b'");
        assert_eq!(quote_device_arg(""), "''");
        // 注入尝试被引号包裹隔离
        assert_eq!(
            quote_device_arg("x; rm -rf /"),
            "'x; rm -rf /'"
        );
    }

    #[test]
    fn root命令统一su形态() {
        // D-036：su 0 sh -c 通吃 Magisk/AOSP，内层命令单引号引用
        assert_eq!(su_root_cmd("id"), "su 0 sh -c 'id'");
        assert_eq!(su_root_cmd("which tcpdump"), "su 0 sh -c 'which tcpdump'");
        // 内层含单引号时正确转义
        assert_eq!(su_root_cmd("echo a'b"), "su 0 sh -c 'echo a'\\''b'");
        // 复合命令（管道/重定向）整体被单引号包裹，由内层 sh 执行
        assert_eq!(
            su_root_cmd("echo $$ > /x.pid; exec tcpdump"),
            "su 0 sh -c 'echo $$ > /x.pid; exec tcpdump'"
        );
    }
}
