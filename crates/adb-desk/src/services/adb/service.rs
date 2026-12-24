// AdbService：所有 ADB 操作的统一出口（约束 3.1-5）。
//
// 职责：
// - 组装 argv（程序路径 + 可选 -s serial + 子命令参数数组），杜绝 Shell 拼接；
// - 在 gpui 后台执行器上运行 infra::process 命令，带超时与取消；
// - 结构化错误：保留 ADB 原始英文输出 + 中文解释（约束 3.3-9/10）。
//
// 红线（约束 3.1-9）：本服务不提供隐式 kill-server；restart_server 仅供
// UI 在用户二次确认后显式调用。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::BackgroundExecutor;

use crate::infra::process::{self, BytesOutput, CommandOutput, ProcessError, ProcessHandle};

// futures::select_biased 需要 FutureExt
use futures::FutureExt as _;

/// 一次性命令默认超时。
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// `adb connect` 超时（秒）。目标不可达时 adb 自身会等待 TCP 超时（局域网
/// ARP 超时可达 75 秒），应用侧到点强制终止并提示目标地址，避免界面长时间无反馈。
pub const CONNECT_TIMEOUT_SECS: u64 = 15;

/// ADB 操作错误。Display 为中文用户提示，internal 保留原始输出。
#[derive(Debug, thiserror::Error)]
pub enum AdbError {
    /// 尚未选定可用的 adb 可执行文件
    #[error("尚未配置 ADB：请先在设置中指定 adb 路径，或安装 Android SDK Platform Tools")]
    NoAdbPath,
    /// 进程无法启动
    #[error("ADB 进程启动失败：{message}")]
    SpawnFailed { message: String },
    /// 命令执行超时（已强制终止）
    #[error("ADB 命令超时（{timeout_ms}ms）：{args}")]
    Timeout { args: String, timeout_ms: u64 },
    /// 命令返回非零退出码或 stderr 含错误。raw 保留原始信息
    #[error("{explain}（ADB 原始输出：{raw}）")]
    CommandFailed { explain: String, raw: String },
}

impl From<ProcessError> for AdbError {
    fn from(err: ProcessError) -> Self {
        match err {
            ProcessError::SpawnFailed { message, .. } => AdbError::SpawnFailed { message },
        }
    }
}

/// 统一的 ADB 命令执行服务。
/// adb 路径用 Arc 共享：所有克隆（DeviceService/FileManagerService/TransferCenter 持有）
/// 自动看到同一路径，ADB 检测完成后无需逐个同步。
#[derive(Clone)]
pub struct AdbService {
    /// 当前使用的 adb 可执行文件路径；None 表示尚未配置
    adb_path: Arc<Mutex<Option<PathBuf>>>,
    /// gpui 后台执行器（跨 await 持有，Clone 安全）
    executor: BackgroundExecutor,
}

impl AdbService {
    pub fn new(executor: BackgroundExecutor) -> Self {
        Self {
            adb_path: Arc::new(Mutex::new(None)),
            executor,
        }
    }

    /// 设置（或更新）adb 路径。传 None 清除。对所有克隆生效。
    pub fn set_adb_path(&self, path: Option<PathBuf>) {
        if let Ok(mut guard) = self.adb_path.lock() {
            *guard = path;
        }
    }

    /// 当前 adb 路径（克隆返回，避免跨锁引用）。
    pub fn adb_path(&self) -> Option<PathBuf> {
        self.adb_path.lock().ok().and_then(|g| g.clone())
    }

    /// 后台执行器（第六阶段 CommandService 流式执行 adb 需要）。
    pub fn executor(&self) -> BackgroundExecutor {
        self.executor.clone()
    }

    /// 组装全局参数：adb [-s serial] args...
    fn build_args(&self, serial: Option<&str>, args: &[&str]) -> Vec<String> {
        let mut argv: Vec<String> = Vec::with_capacity(args.len() + 2);
        if let Some(serial) = serial {
            // 多设备场景必须显式指定序列号（约束 3.1-8）
            argv.push("-s".to_string());
            argv.push(serial.to_string());
        }
        argv.extend(args.iter().map(|s| s.to_string()));
        argv
    }

    /// 执行一次性 ADB 命令（不带设备序列号，如 version / devices / connect）。
    pub async fn run(&self, args: &[&str]) -> Result<CommandOutput, AdbError> {
        self.run_with(None, args, DEFAULT_TIMEOUT).await
    }

    /// 对指定设备执行命令（约束 3.1-8：设备操作必须显式指定序列号）。
    pub async fn run_for_device(
        &self,
        serial: &str,
        args: &[&str],
    ) -> Result<CommandOutput, AdbError> {
        self.run_with(Some(serial), args, DEFAULT_TIMEOUT).await
    }

    /// 带自定义超时的执行入口。超时后 kill 进程并返回 Timeout 错误。
    pub async fn run_with(
        &self,
        serial: Option<&str>,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput, AdbError> {
        let Some(adb_path) = self.adb_path() else {
            return Err(AdbError::NoAdbPath);
        };
        let argv = self.build_args(serial, args);
        let program = adb_path.to_string_lossy().to_string();

        let (handle, future) = process::run(&program, &argv)?;

        // 超时竞速：timer 先到则 kill 进程，命令 Future 随即结束
        let timeout_ms = timeout.as_millis() as u64;
        let kill_handle = handle.clone();
        let command_future = std::pin::pin!(future);
        let timer_future = self.executor.timer(timeout);
        let result = futures::select_biased! {
            output = command_future.fuse() => output?,
            _ = timer_future.fuse() => {
                kill_handle.kill();
                return Err(AdbError::Timeout {
                    args: argv.join(" "),
                    timeout_ms,
                });
            }
        };

        // 非零退出码 → 结构化错误（保留原始输出）
        if !result.success() && !result.killed {
            let raw = if !result.stderr.trim().is_empty() {
                result.stderr.trim().to_string()
            } else {
                result.stdout.trim().to_string()
            };
            return Err(AdbError::CommandFailed {
                explain: explain_failure(args, &raw),
                raw,
            });
        }
        Ok(result)
    }

    /// 二进制安全的一次性执行（第七阶段：`exec-out screencap -p` 输出 PNG 字节流）。
    /// stdout 保留原始字节，不做 UTF-8 有损转换；超时/取消/错误处理与 run_with 同构。
    pub async fn run_bytes_for_device(
        &self,
        serial: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<BytesOutput, AdbError> {
        let Some(adb_path) = self.adb_path() else {
            return Err(AdbError::NoAdbPath);
        };
        let argv = self.build_args(Some(serial), args);
        let program = adb_path.to_string_lossy().to_string();

        let (handle, future) = process::run_bytes(&program, &argv)?;

        let timeout_ms = timeout.as_millis() as u64;
        let kill_handle = handle.clone();
        let command_future = std::pin::pin!(future);
        let timer_future = self.executor.timer(timeout);
        let result = futures::select_biased! {
            output = command_future.fuse() => output?,
            _ = timer_future.fuse() => {
                kill_handle.kill();
                return Err(AdbError::Timeout {
                    args: argv.join(" "),
                    timeout_ms,
                });
            }
        };

        if !result.success() && !result.killed {
            let raw = result.stderr.trim().to_string();
            return Err(AdbError::CommandFailed {
                explain: explain_failure(args, &raw),
                raw,
            });
        }
        Ok(result)
    }

    /// 启动长驻流式进程（track-devices / logcat 等）。
    /// 返回句柄供调用方管理生命周期（设备断开/页面关闭时 kill）。
    pub fn spawn_streaming(
        &self,
        args: &[&str],
    ) -> Result<(ProcessHandle, futures::channel::mpsc::UnboundedReceiver<process::StreamChunk>), AdbError>
    {
        let Some(adb_path) = self.adb_path() else {
            return Err(AdbError::NoAdbPath);
        };
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let program = adb_path.to_string_lossy().to_string();
        let streaming = process::spawn_streaming(&program, &argv, &self.executor)?;
        Ok((streaming.handle, streaming.receiver))
    }

    // ---- 常用命令封装（阶段二用到的子集，其余随阶段增加） ----

    /// `adb version`：探测版本号。
    pub async fn version(&self) -> Result<CommandOutput, AdbError> {
        self.run(&["version"]).await
    }

    /// `adb devices -l`：一次性设备列表。
    pub async fn devices(&self) -> Result<CommandOutput, AdbError> {
        self.run(&["devices", "-l"]).await
    }

    /// `adb track-devices`：长驻设备事件流。
    pub fn track_devices(
        &self,
    ) -> Result<(ProcessHandle, futures::channel::mpsc::UnboundedReceiver<process::StreamChunk>), AdbError>
    {
        self.spawn_streaming(&["track-devices"])
    }

    /// `adb -s SERIAL shell getprop`：读取设备属性（解析为键值表）。
    pub async fn getprops(&self, serial: &str) -> Result<std::collections::HashMap<String, String>, AdbError> {
        let output = self.run_for_device(serial, &["shell", "getprop"]).await?;
        Ok(parse_getprop_output(&output.stdout))
    }

    /// `adb connect HOST:PORT`：无线连接。
    pub async fn connect(&self, host_port: &str) -> Result<CommandOutput, AdbError> {
        self.run_with(
            None,
            &["connect", host_port],
            Duration::from_secs(CONNECT_TIMEOUT_SECS),
        )
        .await
    }

    /// `adb pair HOST:PORT CODE`：Android 11+ 无线调试配对。
    /// 配对码走 argv 第三参数（进程 stdin 已置 null，交互式输入不可用）。
    /// 注意：pair 命令在部分 adb 版本上以非零码退出但实际成功（输出含
    /// "Successfully paired"），调用方需按输出内容判断。
    pub async fn pair(
        &self,
        host_port: &str,
        pairing_code: &str,
    ) -> Result<CommandOutput, AdbError> {
        // pair 命令失败信息常走 stdout，超时放宽到 30 秒（等待用户在设备上确认）
        self.run_with(None, &["pair", host_port, pairing_code], Duration::from_secs(30))
            .await
    }

    /// `adb disconnect [HOST:PORT]`：断开无线连接（返工 R5 接入设备页「断开」按钮）。
    pub async fn disconnect(&self, host_port: Option<&str>) -> Result<CommandOutput, AdbError> {
        match host_port {
            Some(hp) => self.run(&["disconnect", hp]).await,
            None => self.run(&["disconnect"]).await,
        }
    }

    /// `adb kill-server` + `adb start-server`：重启 ADB Server。
    ///
    /// 危险操作：会影响 Android Studio 等共享 Server 的工具（约束 3.1-9）。
    /// 只允许 UI 在用户明确二次确认后调用；本函数自身不做确认。
    pub async fn restart_server(&self) -> Result<(), AdbError> {
        self.run(&["kill-server"]).await?;
        self.run(&["start-server"]).await?;
        Ok(())
    }
}

/// 判断 `adb connect` 输出是否表示失败，命中时返回中文解释。
///
/// `adb connect` 失败时退出码通常仍为 0（如 "failed to connect to '1.2.3.4:5555':
/// Connection refused"），不能只看退出码；成功输出（"connected to ..." /
/// "already connected to ..."）返回 None。
pub fn connect_failure_explain(raw: &str) -> Option<String> {
    let lower = raw.to_lowercase();
    if lower.contains("timed out") || lower.contains("no route to host") {
        return Some(
            "无法连接到设备：连接超时。请检查 IP 与端口是否正确、设备是否开启无线调试且与电脑在同一局域网"
                .to_string(),
        );
    }
    if lower.contains("connection refused") {
        return Some(
            "无法连接到设备：目标拒绝连接。请确认端口正确（无线调试端口可能已变化，请查看设备上的无线调试页面）"
                .to_string(),
        );
    }
    if lower.contains("failed to authenticate") || lower.contains("unauthorized") {
        return Some("无法连接到设备：认证失败，请在设备上重新确认无线调试配对".to_string());
    }
    if lower.contains("failed to connect")
        || lower.contains("unable to connect")
        || lower.contains("cannot connect")
    {
        return Some(explain_failure(&["connect"], raw));
    }
    None
}

/// 根据命令与原始输出给出中文解释（外部英文错误保留原文，附加中文说明，约束 3.3-10）。
fn explain_failure(args: &[&str], raw: &str) -> String {
    let cmd = args.first().copied().unwrap_or("");
    let lower = raw.to_lowercase();
    if lower.contains("device offline") {
        return "设备离线：请检查 USB 连接，或在设备上重新授权".to_string();
    }
    if lower.contains("device unauthorized") || lower.contains("unauthorized") {
        return "设备未授权：请在设备屏幕上确认 USB 调试授权弹窗".to_string();
    }
    if lower.contains("device not found") || lower.contains("no devices") {
        return "未找到设备：请确认设备已连接且已开启 USB 调试".to_string();
    }
    if lower.contains("cannot connect") || lower.contains("failed to connect") {
        return "无法连接到设备：请检查地址与端口是否正确、设备是否开启无线调试".to_string();
    }
    if lower.contains("protocol fault") || lower.contains("server out of date") || lower.contains("adb server version") {
        return "ADB Server 版本冲突：系统中可能存在多个版本的 adb（详见设备管理页提示）".to_string();
    }
    match cmd {
        "connect" => "无线连接失败".to_string(),
        "kill-server" | "start-server" => "重启 ADB Server 失败".to_string(),
        "devices" | "track-devices" => "获取设备列表失败".to_string(),
        "version" => "获取 ADB 版本失败".to_string(),
        "shell" => "设备 Shell 命令执行失败".to_string(),
        _ => "ADB 命令执行失败".to_string(),
    }
}

/// 解析 `getprop` 输出：`[key]: [value]` 行格式。
/// 多行 value（如 ro.build.fingerprint 不含换行，但部分属性含）按行首 `[` 判断新键开始。
pub fn parse_getprop_output(output: &str) -> std::collections::HashMap<String, String> {
    let mut props = HashMap::new();
    let mut current_key: Option<String> = None;
    let mut current_value = String::new();

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix('[') {
            // 新属性行：[key]: [value]
            if let Some((key, value_part)) = rest.split_once("]: [") {
                if let Some(key) = current_key.take() {
                    props.insert(key, current_value.clone());
                }
                current_key = Some(key.to_string());
                current_value.clear();
                current_value.push_str(value_part);
                // 单行完整值以 "]\r?" 结束
                if let Some(v) = current_value.strip_suffix(']') {
                    current_value = v.to_string();
                    if let Some(key) = current_key.take() {
                        props.insert(key, current_value.clone());
                        current_value.clear();
                    }
                }
            }
        } else if current_key.is_some() {
            // 多行值的续行
            current_value.push('\n');
            current_value.push_str(line);
            if let Some(v) = current_value.strip_suffix(']') {
                current_value = v.to_string();
                if let Some(key) = current_key.take() {
                    props.insert(key, current_value.clone());
                    current_value.clear();
                }
            }
        }
    }
    if let Some(key) = current_key.take() {
        props.insert(key, current_value);
    }
    props
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析getprop输出() {
        let output = "[ro.build.version.release]: [14]\n\
                      [ro.build.version.sdk]: [34]\n\
                      [ro.product.model]: [AQM-AL10]\n";
        let props = parse_getprop_output(output);
        assert_eq!(props.get("ro.build.version.release").map(|s| s.as_str()), Some("14"));
        assert_eq!(props.get("ro.build.version.sdk").map(|s| s.as_str()), Some("34"));
        assert_eq!(props.get("ro.product.model").map(|s| s.as_str()), Some("AQM-AL10"));
    }

    #[test]
    fn 解析getprop多行值() {
        let output = "[ro.build.fingerprint]: [HUAWEI/AQM-AL10/HWAQM-H:12/line1\nline2]\n[ro.other]: [x]\n";
        let props = parse_getprop_output(output);
        assert_eq!(
            props.get("ro.build.fingerprint").map(|s| s.as_str()),
            Some("HUAWEI/AQM-AL10/HWAQM-H:12/line1\nline2")
        );
        assert_eq!(props.get("ro.other").map(|s| s.as_str()), Some("x"));
    }

    #[test]
    fn 错误解释中文化() {
        let explain = explain_failure(&["shell"], "error: device offline");
        assert!(explain.contains("离线"));
        // "cannot connect" 命中通用连接失败解释（优先于按命令名的兜底）
        let explain2 = explain_failure(&["connect"], "cannot connect to 1.2.3.4:5555");
        assert!(explain2.contains("无法连接到设备"));
        // 无特征输出时按命令名兜底
        let explain3 = explain_failure(&["connect"], "some unknown output");
        assert!(explain3.contains("无线连接失败"));
    }

    #[test]
    fn 连接失败输出判定() {
        // 退出码为 0 但输出失败信息（adb connect 的常见行为）
        let refused = connect_failure_explain(
            "failed to connect to '192.168.1.110:5555': Connection refused",
        );
        assert!(refused.is_some_and(|s| s.contains("拒绝连接")));
        let timed_out = connect_failure_explain(
            "failed to connect to '192.168.1.100:5555': Operation timed out",
        );
        assert!(timed_out.is_some_and(|s| s.contains("连接超时")));
        let generic = connect_failure_explain("failed to connect to 1.2.3.4:5555");
        assert!(generic.is_some_and(|s| s.contains("无法连接到设备")));
        // 成功输出不应误判为失败
        assert!(connect_failure_explain("connected to 192.168.1.110:5555").is_none());
        assert!(connect_failure_explain("already connected to 192.168.1.110:5555").is_none());
    }
}
