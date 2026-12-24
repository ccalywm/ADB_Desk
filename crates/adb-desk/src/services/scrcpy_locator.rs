// scrcpy 可执行文件定位（第八阶段）：搜索常见路径、收集候选。
// 仿 AdbLocator 形态：仅收集候选路径（纯文件系统查询，无进程执行），
// 版本探测由 Root 在后台异步完成。
//
// 约束：只集成官方可执行程序（AGENTS.md 第八阶段），不下载、不替换；
// 未检测到时给出中文引导（scrcpy 官方发布页）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 一个 scrcpy 候选：路径 + 来源说明。
#[derive(Debug, Clone)]
pub struct ScrcpyCandidate {
    /// scrcpy 可执行文件完整路径
    pub path: PathBuf,
    /// 来源说明（中文，供 UI 展示）
    pub source: &'static str,
}

/// scrcpy 定位器。
#[derive(Debug, Default)]
pub struct ScrcpyLocator {
    candidates: Vec<ScrcpyCandidate>,
}

impl ScrcpyLocator {
    /// 同步收集候选路径。顺序即优先级：
    /// 用户配置 > PATH > 各平台常见安装位置 > 程序自带兜底（返工 R5，D-039：
    /// 系统已装的优先，自带仅在全部缺失时启用）。
    pub fn collect(configured_path: Option<&str>) -> Self {
        let mut seen = HashMap::new();
        let mut candidates = Vec::new();

        let mut push = |path: PathBuf, source: &'static str| {
            let key = normalize_key(&path);
            if !path.is_file() || seen.contains_key(&key) {
                return;
            }
            seen.insert(key, ());
            candidates.push(ScrcpyCandidate { path, source });
        };

        // 1. 用户配置的路径优先
        if let Some(configured) = configured_path {
            if !configured.trim().is_empty() {
                push(PathBuf::from(configured.trim()), "用户配置");
            }
        }

        // 2. PATH 环境变量
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                push(scrcpy_in_dir(&dir), "系统 PATH");
            }
        }

        // 3. 各平台常见安装位置
        for dir in common_scrcpy_dirs() {
            push(scrcpy_in_dir(&dir), "常见安装位置");
        }

        // 4. 程序自带 scrcpy（返工 R5，D-039）：构建时解压到 exe 旁
        //    tools/scrcpy/。最后兜底，官方发行包原样分发（Apache-2.0，
        //    含 LICENSE.txt，不修改二进制）
        if let Some(dir) = crate::services::adb::locator::bundled_scrcpy_dir() {
            push(scrcpy_in_dir(&dir), "程序自带");
        }

        Self { candidates }
    }

    /// 候选列表。
    pub fn candidates(&self) -> &[ScrcpyCandidate] {
        &self.candidates
    }
}

/// 目录下拼接 scrcpy 可执行文件名。
fn scrcpy_in_dir(dir: &Path) -> PathBuf {
    let mut path = dir.to_path_buf();
    if cfg!(windows) {
        path.push("scrcpy.exe");
    } else {
        path.push("scrcpy");
    }
    path
}

/// 路径规范化 key（Windows 忽略大小写与斜杠方向，同 AdbLocator）。
fn normalize_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// 各平台常见 scrcpy 安装目录。
fn common_scrcpy_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        // 本机已知路径（交接文档记录）；其余为常见解压位置
        for p in [
            r"D:\app\scrcpy-win64-v3.2",
            r"C:\app\scrcpy-win64-v3.2",
            r"D:\app\scrcpy",
            r"C:\scrcpy",
        ] {
            dirs.push(PathBuf::from(p));
        }
        // %LOCALAPPDATA%\Programs\scrcpy（scoop/手动安装常见位置）
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let mut d = PathBuf::from(local);
            d.push("Programs");
            d.push("scrcpy");
            dirs.push(d);
        }
    }
    #[cfg(target_os = "macos")]
    {
        // Homebrew（Intel /opt/homebrew 与老款 /usr/local 两形态）
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        // snap 安装的 scrcpy（返工 R6 补 Linux 覆盖面）
        dirs.push(PathBuf::from("/snap/bin"));
        // flatpak 安装的 scrcpy（导出到宿主的 bin 目录）
        if let Some(home) = std::env::var_os("HOME") {
            let mut d = PathBuf::from(home);
            d.push(".local/share/flatpak/exports/bin");
            dirs.push(d);
        }
        dirs.push(PathBuf::from("/var/lib/flatpak/exports/bin"));
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 路径key规范化() {
        if cfg!(windows) {
            assert_eq!(
                normalize_key(Path::new(r"D:\App\scrcpy-win64-v3.2\scrcpy.exe")),
                normalize_key(Path::new(r"d:/app/scrcpy-win64-v3.2/scrcpy.EXE"))
            );
        }
    }

    #[test]
    fn 可执行文件名按平台() {
        let p = scrcpy_in_dir(Path::new("/tmp/x"));
        if cfg!(windows) {
            assert!(p.to_string_lossy().ends_with("scrcpy.exe"));
        } else {
            assert!(p.to_string_lossy().ends_with("/scrcpy"));
        }
    }
}
