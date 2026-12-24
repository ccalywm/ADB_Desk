// FileManagerService：设备端与本地文件操作封装（第三阶段）。
//
// 约束落实：
// - 设备端命令中的路径一律经 quote_device_arg 引用（约束 3.1-7）；
//   push/pull 的参数由 adb 自身解析（不经设备 shell），走 argv 直传，仅需校验路径合法性；
// - 权限错误分类为中文提示（约束 3.5-3/4，不假设 root）；
// - 危险操作（删除）由 UI 层二次确认后才会调用到这里（约束 3.5-2）。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::domain::file::{
    DeviceFileErrorKind, FileEntry, LocalEntry, classify_device_error, device_path_join,
    device_path_parent, is_valid_local_path, normalize_device_path, parse_ls_output,
};
use crate::infra::process::{quote_device_arg, su_root_cmd, CommandOutput};
use crate::services::adb::{AdbError, AdbService};

/// 文件操作错误（用户可见，中文提示 + 保留原始输出）。
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{explain}（ADB 原始输出：{raw}）")]
    Device {
        explain: String,
        raw: String,
        kind: DeviceFileErrorKind,
    },
    #[error("{0}")]
    Adb(#[from] AdbError),
    #[error("本地文件操作失败：{message}")]
    Local { message: String },
    #[error("路径不合法：{path}")]
    InvalidPath { path: String },
}

impl FileError {
    /// 由设备端命令失败构造：分类 + 中文解释 + 原始输出。
    fn device(stderr: &str, stdout: &str) -> Self {
        let combined = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        let (kind, explain) = classify_device_error(combined);
        FileError::Device {
            explain,
            raw: combined.trim().to_string(),
            kind,
        }
    }

    /// 是否权限类错误（UI 展示样式区分）。
    pub fn is_permission(&self) -> bool {
        matches!(
            self,
            FileError::Device {
                kind: DeviceFileErrorKind::PermissionDenied,
                ..
            }
        )
    }
}

/// 设备端文件操作服务。持有 AdbService，无状态可 Clone
/// （su 可用性探测结果经 Arc 在所有克隆间共享，每台设备只探测一次）。
#[derive(Clone)]
pub struct FileManagerService {
    adb: AdbService,
    /// 每台设备的 root(su) 可用性缓存：首次权限拒绝时探测一次。
    su_state: Arc<Mutex<std::collections::HashMap<String, bool>>>,
}

impl FileManagerService {
    pub fn new(adb: AdbService) -> Self {
        Self {
            adb,
            su_state: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
    }

    /// 探测设备 root（su）是否可用。Android 11+ 限制 shell 用户访问
    /// /sdcard/Android/data 等目录（真机实测 permission denied），
    /// 已 root 设备可用 su 绕过。结果按设备缓存。
    /// 用 `su 0 sh -c` 通吃 Magisk/AOSP su（D-036，返工 R4）。
    async fn su_available(&self, serial: &str) -> bool {
        if let Some(available) = self.su_state.lock().unwrap().get(serial).copied() {
            return available;
        }
        let probe = self
            .adb
            .run_with(Some(serial), &["shell", &su_root_cmd("id")], Duration::from_secs(10))
            .await;
        let available = matches!(&probe, Ok(out) if out.stdout.contains("uid=0"));
        tracing::info!("设备 {serial} root(su) 可用性探测：{available}");
        self.su_state
            .lock()
            .unwrap()
            .insert(serial.to_string(), available);
        available
    }

    /// 执行设备 shell 命令；权限拒绝且设备可用 root 时自动用
    /// `su 0 sh -c` 重试一次（D-036，通吃 Magisk/AOSP su）。
    async fn run_shell(
        &self,
        serial: &str,
        command: &str,
        timeout: Duration,
    ) -> Result<CommandOutput, FileError> {
        let first = self
            .adb
            .run_with(Some(serial), &["shell", command], timeout)
            .await;
        match first {
            Ok(out) => Ok(out),
            Err(AdbError::CommandFailed { raw, .. })
                if raw.to_lowercase().contains("permission denied") =>
            {
                if self.su_available(serial).await {
                    let su_command = su_root_cmd(command);
                    let out = self
                        .adb
                        .run_with(Some(serial), &["shell", &su_command], timeout)
                        .await?;
                    tracing::info!("已通过 root(su) 回退访问设备路径：{command}");
                    return Ok(out);
                }
                Err(FileError::device(&raw, ""))
            }
            Err(AdbError::CommandFailed { raw, .. }) => Err(FileError::device(&raw, "")),
            Err(e) => Err(FileError::Adb(e)),
        }
    }


    /// 列出设备目录内容。
    ///
    /// 使用 `ls -la`（含隐藏文件，UI 层控制显示）；路径经设备端引用。
    /// 返回条目按名称升序（目录优先由 UI 层排序策略决定，此处保持 adb 原序）。
    pub async fn list_dir(&self, serial: &str, path: &str) -> Result<Vec<FileEntry>, FileError> {
        let path = normalize_device_path(path);
        // shell 命令整体作为一个 argv 传给 adb，内部路径用单引号保护
        // ls 目标必须带尾斜杠：`ls -la /sdcard`（无斜杠）对符号链接目录只输出链接
        // 自身一行，加斜杠才列出目录内容（真机实测行为）
        let ls_target = if path.ends_with('/') {
            path.clone()
        } else {
            format!("{path}/")
        };
        let command = format!("ls -la {}", quote_device_arg(&ls_target));
        // Android 11+ 限制 shell 用户读取 /sdcard/Android/data 等目录，
        // run_shell 在权限拒绝时自动以 su 0 sh -c 回退（设备已 root 才生效，D-036）
        let output = self
            .run_shell(serial, &command, Duration::from_secs(15))
            .await?;
        Ok(parse_ls_output(&output.stdout))
    }

    /// 创建设备目录（mkdir -p，父目录一并创建）。
    pub async fn create_dir(&self, serial: &str, path: &str) -> Result<(), FileError> {
        let path = normalize_device_path(path);
        let command = format!("mkdir -p {}", quote_device_arg(&path));
        self.run_shell(serial, &command, Duration::from_secs(15))
            .await?;
        Ok(())
    }

    /// 删除设备文件/目录（rm -rf；UI 层必须先二次确认——约束 3.5-2）。
    /// 只允许删除根目录以下的真实路径，防止误删 "/"。
    pub async fn delete(&self, serial: &str, path: &str) -> Result<(), FileError> {
        let path = normalize_device_path(path);
        if path == "/" || path.is_empty() {
            return Err(FileError::InvalidPath { path });
        }
        let command = format!("rm -rf {}", quote_device_arg(&path));
        self.run_shell(serial, &command, Duration::from_secs(15))
            .await?;
        Ok(())
    }

    /// 重命名（同目录 mv）。
    pub async fn rename(
        &self,
        serial: &str,
        path: &str,
        new_name: &str,
    ) -> Result<(), FileError> {
        let path = normalize_device_path(path);
        if new_name.is_empty() || new_name.contains('/') {
            return Err(FileError::InvalidPath {
                path: new_name.to_string(),
            });
        }
        let parent = device_path_parent(&path).to_string();
        let target = device_path_join(&parent, new_name);
        self.move_path(serial, &path, &target).await
    }

    /// 移动/复制到新路径（mv）。
    pub async fn move_path(
        &self,
        serial: &str,
        from: &str,
        to: &str,
    ) -> Result<(), FileError> {
        let from = normalize_device_path(from);
        let to = normalize_device_path(to);
        if from == "/" || to == "/" {
            return Err(FileError::InvalidPath { path: from });
        }
        let command = format!(
            "mv {} {}",
            quote_device_arg(&from),
            quote_device_arg(&to)
        );
        self.run_shell(serial, &command, Duration::from_secs(15))
            .await?;
        Ok(())
    }

    /// 查询设备端文件大小（传输进度轮询用，单次 stat 开销极小）。
    pub async fn remote_file_size(&self, serial: &str, path: &str) -> Option<u64> {
        let command = format!("stat -c {} {}", quote_device_arg("%s"), quote_device_arg(path));
        let output = self
            .run_shell(serial, &command, Duration::from_secs(15))
            .await
            .ok()?;
        output.stdout.trim().parse::<u64>().ok()
    }

    /// 查询设备端目录递归总字节数（`du -sk`，KB × 1024）。
    /// 目录传输启动时调用一次以计算总大小；大目录耗时较长，超时放宽到 60s。
    pub async fn remote_dir_size(&self, serial: &str, path: &str) -> Option<u64> {
        let path = normalize_device_path(path);
        let command = format!("du -sk {}", quote_device_arg(&path));
        let output = self
            .run_shell(serial, &command, Duration::from_secs(60))
            .await
            .ok()?;
        crate::domain::file::parse_du_sk_bytes(&output.stdout)
    }

    /// 读取设备端文本文件内容（预览用，`adb shell cat`）。
    /// 仅用于文本类文件；调用方需自行限制大小。
    pub async fn read_remote_text(&self, serial: &str, path: &str) -> Result<String, FileError> {
        let path = normalize_device_path(path);
        let command = format!("cat {}", quote_device_arg(&path));
        let output = self
            .run_shell(serial, &command, Duration::from_secs(15))
            .await?;
        Ok(output.stdout)
    }

    /// 一次性拉取设备文件到本地（预览图片等小文件用，60s 超时）。
    pub async fn pull_oneshot(
        &self,
        serial: &str,
        remote: &str,
        local: &std::path::Path,
    ) -> Result<(), FileError> {
        let remote = normalize_device_path(remote);
        let local_str = local.to_string_lossy().to_string();
        let output = self
            .adb
            .run_with(
                Some(serial),
                &["pull", &remote, &local_str],
                std::time::Duration::from_secs(60),
            )
            .await?;
        if !output.success() {
            return Err(FileError::device(&output.stderr, &output.stdout));
        }
        Ok(())
    }

    /// 一次性推送本地文件到设备（返工 R6 阶段 3：文本编辑保存回写等
    /// 小文件用，60s 超时，仿 pull_oneshot）。
    /// 路径参数由 adb 自身解析（不经设备 shell），argv 直传。
    pub async fn push_oneshot(
        &self,
        serial: &str,
        local: &std::path::Path,
        remote: &str,
    ) -> Result<(), FileError> {
        let remote = normalize_device_path(remote);
        let local_str = local.to_string_lossy().to_string();
        let output = self
            .adb
            .run_with(
                Some(serial),
                &["push", &local_str, &remote],
                std::time::Duration::from_secs(60),
            )
            .await?;
        if !output.success() {
            return Err(FileError::device(&output.stderr, &output.stdout));
        }
        Ok(())
    }

    /// 计算设备端文件 SHA-256（`sha256sum`，实测 toybox 自带）。
    pub async fn remote_sha256(&self, serial: &str, path: &str) -> Result<String, FileError> {
        let path = normalize_device_path(path);
        let command = format!("sha256sum {}", quote_device_arg(&path));
        let output = self
            .run_shell(serial, &command, Duration::from_secs(60))
            .await?;
        // 输出格式：<hash>  <path>
        output
            .stdout
            .split_whitespace()
            .next()
            .map(|s| s.to_string())
            .ok_or_else(|| FileError::device("sha256sum 无输出", ""))
    }

    /// 启动上传（adb push，流式：调用方持有句柄做取消，进度靠轮询 remote_file_size）。
    /// push/pull 的路径参数由 adb 自身解析（不经设备 shell），argv 直传即可。
    pub fn start_push(
        &self,
        serial: &str,
        local: &std::path::Path,
        remote: &str,
    ) -> Result<
        (
            crate::infra::process::ProcessHandle,
            futures::channel::mpsc::UnboundedReceiver<crate::infra::process::StreamChunk>,
        ),
        FileError,
    > {
        if !is_valid_local_path(local) || !local.exists() {
            return Err(FileError::InvalidPath {
                path: local.display().to_string(),
            });
        }
        let remote = normalize_device_path(remote);
        let local_str = local.to_string_lossy().into_owned();
        self.adb
            .spawn_streaming(&["-s", serial, "push", &local_str, &remote])
            .map_err(FileError::from)
    }

    /// 启动下载（adb pull，流式；进度靠轮询本地文件大小）。
    pub fn start_pull(
        &self,
        serial: &str,
        remote: &str,
        local: &std::path::Path,
    ) -> Result<
        (
            crate::infra::process::ProcessHandle,
            futures::channel::mpsc::UnboundedReceiver<crate::infra::process::StreamChunk>,
        ),
        FileError,
    > {
        let remote = normalize_device_path(remote);
        let local_str = local.to_string_lossy().into_owned();
        self.adb
            .spawn_streaming(&["-s", serial, "pull", &remote, &local_str])
            .map_err(FileError::from)
    }
}

/// 本地文件浏览（双栏左侧）。纯 std，无 gpui 依赖。
pub fn list_local_dir(path: &std::path::Path) -> Result<Vec<LocalEntry>, FileError> {
    if !is_valid_local_path(path) {
        return Err(FileError::InvalidPath {
            path: path.display().to_string(),
        });
    }
    let read = std::fs::read_dir(path).map_err(|err| FileError::Local {
        message: format!("无法读取目录 {}：{err}", path.display()),
    })?;

    let mut entries = Vec::new();
    for item in read {
        let Ok(item) = item else { continue };
        let Ok(meta) = item.metadata() else { continue };
        let kind = if meta.is_dir() {
            crate::domain::file::FileKind::Dir
        } else if meta.is_symlink() {
            crate::domain::file::FileKind::Symlink
        } else {
            crate::domain::file::FileKind::File
        };
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push(LocalEntry {
            name: item.file_name().to_string_lossy().into_owned(),
            kind,
            size: meta.len(),
            modified_unix,
            path: item.path(),
        });
    }
    Ok(entries)
}

/// 本地删除（文件或直接空目录）。UI 层二次确认后调用。
pub fn delete_local(path: &std::path::Path) -> Result<(), FileError> {
    if !is_valid_local_path(path) || !path.exists() {
        return Err(FileError::InvalidPath {
            path: path.display().to_string(),
        });
    }
    let result = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(|err| FileError::Local {
        message: format!("删除失败：{err}"),
    })
}

/// 本地新建目录。
pub fn create_local_dir(path: &std::path::Path) -> Result<(), FileError> {
    std::fs::create_dir_all(path).map_err(|err| FileError::Local {
        message: format!("创建目录失败：{err}"),
    })
}

/// 本地重命名（本地面板重命名按钮后续接入，先保留接口）。
#[allow(dead_code)]
pub fn rename_local(from: &std::path::Path, new_name: &str) -> Result<PathBuf, FileError> {
    if new_name.is_empty() {
        return Err(FileError::InvalidPath {
            path: new_name.to_string(),
        });
    }
    let target = from
        .parent()
        .ok_or_else(|| FileError::InvalidPath {
            path: from.display().to_string(),
        })?
        .join(new_name);
    std::fs::rename(from, &target).map_err(|err| FileError::Local {
        message: format!("重命名失败：{err}"),
    })?;
    Ok(target)
}

/// 计算文件 SHA-256（校验功能；流式读取，不整文件载入内存）。
/// 同步阻塞 IO——调用方必须在后台任务中调用（TransferCenter 的校验任务满足）。
pub fn sha256_file(path: &std::path::Path) -> Result<String, FileError> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|err| FileError::Local {
        message: format!("打开文件失败：{err}"),
    })?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(|err| FileError::Local {
            message: format!("读取文件失败：{err}"),
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
