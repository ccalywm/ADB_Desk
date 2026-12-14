// ADB 可执行文件定位：搜索系统常见路径、验证可用性、读取版本。
//
// 约束（AGENTS.md 3.1）：
// - 只定位与检测，绝不擅自 kill-server / 替换 / 终止用户的 ADB Server（3.1-9/10）；
// - 检测到多版本不一致只在 UI 提示，由用户选择；
// - Platform Tools 下载必须由用户明确确认后另行执行（本阶段只提示，不实现下载）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 一个 ADB 候选：路径 + 来源说明。
/// 版本探测由调用方（Root）在后台异步执行，不在此结构内缓存。
#[derive(Debug, Clone)]
pub struct AdbCandidate {
    /// adb 可执行文件完整路径
    pub path: PathBuf,
    /// 来源说明（中文，供 UI 展示）
    pub source: &'static str,
}

/// ADB 定位器。仅收集候选路径（纯文件系统查询，无进程执行）；
/// 版本探测与选定由 Root 在后台异步完成。
#[derive(Debug, Default)]
pub struct AdbLocator {
    candidates: Vec<AdbCandidate>,
}

impl AdbLocator {
    /// 同步收集候选路径（仅文件系统查询，无进程执行，可在 UI 线程调用）。
    ///
    /// 顺序即优先级：配置覆盖 > PATH > ANDROID_HOME/ANDROID_SDK_ROOT > 各平台常见安装位置。
    /// Windows 可执行文件名自动补 .exe。
    pub fn collect(configured_path: Option<&str>) -> Self {
        let mut seen = HashMap::new();
        let mut candidates = Vec::new();

        let mut push = |path: PathBuf, source: &'static str| {
            // 规范化去重（大小写不敏感：Windows 路径）
            let key = normalize_key(&path);
            if !path.is_file() || seen.contains_key(&key) {
                return;
            }
            seen.insert(key, ());
            candidates.push(AdbCandidate { path, source });
        };

        // 1. 用户配置的路径优先
        if let Some(configured) = configured_path {
            if !configured.trim().is_empty() {
                push(PathBuf::from(configured.trim()), "用户配置");
            }
        }

        // 2. PATH 环境变量中的全部 adb（可能多个，KI-002）
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                push(adb_in_dir(&dir), "系统 PATH");
            }
        }

        // 3. Android SDK 环境变量
        for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            if let Some(home) = std::env::var_os(var) {
                let mut dir = PathBuf::from(home);
                dir.push("platform-tools");
                push(adb_in_dir(&dir), "SDK 环境变量");
            }
        }

        // 4. 各平台常见安装位置
        for dir in common_sdk_dirs() {
            let mut pt = dir.clone();
            pt.push("platform-tools");
            push(adb_in_dir(&pt), "常见 SDK 位置");
            // 有的用户把 adb.exe 直接放在目录里
            push(adb_in_dir(&dir), "常见 SDK 位置");
        }

        Self { candidates }
    }

    /// 候选列表。
    pub fn candidates(&self) -> &[AdbCandidate] {
        &self.candidates
    }
}

/// 目录下拼接 adb 可执行文件名。
fn adb_in_dir(dir: &Path) -> PathBuf {
    let mut path = dir.to_path_buf();
    if cfg!(windows) {
        path.push("adb.exe");
    } else {
        path.push("adb");
    }
    path
}

/// 路径规范化 key（Windows 忽略大小写与斜杠方向）。
fn normalize_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// 各平台常见 Android SDK 根目录。
fn common_sdk_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        // %LOCALAPPDATA%\Android\Sdk（Android Studio 默认）
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let mut d = PathBuf::from(local);
            d.push("Android");
            d.push("Sdk");
            dirs.push(d);
        }
        // 常见自定义盘符位置
        for p in [r"C:\app\asSdk", r"C:\Android\Sdk", r"D:\Android\Sdk"] {
            dirs.push(PathBuf::from(p));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let mut d = PathBuf::from(home);
            d.push("Library/Android/sdk");
            dirs.push(d);
        }
        dirs.push(PathBuf::from("/usr/local/share/android-sdk"));
        dirs.push(PathBuf::from("/opt/homebrew/share/android-commandlinetools"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let mut d = PathBuf::from(home);
            d.push("Android/Sdk");
            dirs.push(d);
        }
        dirs.push(PathBuf::from("/usr/lib/android-sdk"));
    }
    dirs
}

/// 从 `adb version` 输出解析版本号。
///
/// 输出格式（实测）：
/// ```text
/// Android Debug Bridge version 1.0.41
/// Version 37.0.1-15733141
/// Installed as C:\app\asSdk\platform-tools\adb.exe
/// ```
pub fn parse_adb_version(output: &str) -> Option<String> {
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Version ") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析版本号() {
        let output = "Android Debug Bridge version 1.0.41\n\
                      Version 37.0.1-15733141\n\
                      Installed as C:\\app\\asSdk\\platform-tools\\adb.exe\n";
        assert_eq!(
            parse_adb_version(output),
            Some("37.0.1-15733141".to_string())
        );
        assert_eq!(parse_adb_version("garbage"), None);
    }

    #[test]
    fn 路径key规范化() {
        if cfg!(windows) {
            assert_eq!(
                normalize_key(Path::new(r"C:\App\adb.exe")),
                normalize_key(Path::new(r"c:/app/ADB.EXE"))
            );
        }
    }
}
