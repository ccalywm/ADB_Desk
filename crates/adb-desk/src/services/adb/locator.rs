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
    /// 顺序即优先级：配置覆盖 > PATH > ANDROID_HOME/ANDROID_SDK_ROOT >
    /// 各平台常见安装位置 > 程序自带兜底（返工 R5，D-039；返工 R6 阶段 4
    /// 精简为「自带 scrcpy 包内 adb」，三平台 scrcpy 包均已实测含 adb：
    /// 系统已装优先）。Windows 可执行文件名自动补 .exe。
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

        // 5. 程序自带 scrcpy 包内 adb（返工 R5，D-039；返工 R6 阶段 4 精简）：
        //    构建时从 tools/ 解压到 exe 旁 tools/scrcpy/，三平台 scrcpy 包内
        //    均已实测含 adb，故不再单独自带 platform-tools。**最后兜底**——
        //    系统已装的优先（AGENTS 3.1-2），仅当上述全部缺失时启用。
        if let Some(dir) = bundled_scrcpy_dir() {
            push(adb_in_dir(&dir), "程序自带");
        }

        Self { candidates }
    }

    /// 候选列表。
    pub fn candidates(&self) -> &[AdbCandidate] {
        &self.candidates
    }
}

/// 程序自带的 scrcpy 目录（exe 旁 tools/scrcpy/）。adb 与 scrcpy 两个
/// locator 共用：包内同时含 scrcpy 与 adb（返工 R6 阶段 4 核验）。
pub fn bundled_scrcpy_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    scrcpy_dir_beside(&exe)
}

/// 给定可执行文件路径，返回同级 tools/scrcpy/ 目录（存在才返回）。
/// 抽成纯函数便于单测（不依赖 current_exe）。
///
/// macOS `.app` 应用包内为 `Contents/MacOS/adb-desk`，打包时 tools 放在
/// `Contents/Resources/tools/`（避免 JAR 等非 Mach-O 文件处于可执行目录导致
/// codesign 报 "In subcomponent ... code object is not signed at all"）。
/// 故先查 exe 同级 tools/（Windows/Linux 与开发态），再查 `../Resources/tools/`。
fn scrcpy_dir_beside(exe: &Path) -> Option<PathBuf> {
    let base = exe.parent()?;
    let direct = base.join("tools").join("scrcpy");
    if direct.is_dir() {
        return Some(direct);
    }
    if base.file_name().and_then(|n| n.to_str()) == Some("MacOS") {
        if let Some(contents) = base.parent() {
            let resources = contents.join("Resources").join("tools").join("scrcpy");
            if resources.is_dir() {
                return Some(resources);
            }
        }
    }
    None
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
            let home = PathBuf::from(home);
            // Android Studio 默认 SDK 位置
            let mut d = home.clone();
            d.push("Android/Sdk");
            dirs.push(d);
            // 老式命令行工具位置
            let mut d = home.clone();
            d.push("android-sdk");
            dirs.push(d);
        }
        // 发行版包管理器安装位置
        dirs.push(PathBuf::from("/usr/lib/android-sdk"));
        dirs.push(PathBuf::from("/opt/android-sdk"));
        dirs.push(PathBuf::from("/usr/local/lib/android-sdk"));
        // snap 安装的 Android Studio（SDK 在 snap 数据目录下）
        dirs.push(PathBuf::from("/snap/android-studio/current/sdk"));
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

    #[test]
    fn 用户配置候选排首位() {
        // 建临时假 adb 文件验证优先级第一位是「用户配置」
        let dir = std::env::temp_dir().join(format!("adbdesk_loc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join(if cfg!(windows) { "adb.exe" } else { "adb" });
        std::fs::write(&fake, b"fake").unwrap();
        let locator = AdbLocator::collect(Some(fake.to_str().unwrap()));
        let cands = locator.candidates();
        assert!(!cands.is_empty());
        assert_eq!(cands[0].source, "用户配置");
        assert_eq!(normalize_key(&cands[0].path), normalize_key(&fake));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 自带兜底在全部系统候选之后() {
        // 若「程序自带」候选存在（构建产物 tools/ 就位），它必须排在所有
        // 系统来源（PATH/SDK/常见位置）之后——系统已装优先（AGENTS 3.1-2）
        let locator = AdbLocator::collect(None);
        let cands = locator.candidates();
        let bundled_ix = cands.iter().position(|c| c.source == "程序自带");
        if let Some(bix) = bundled_ix {
            assert!(cands[..bix].iter().all(|c| c.source != "程序自带"));
            assert_eq!(bix, cands.len() - 1, "自带候选必须是最后一个");
        }
        // 不存在（cargo test 的 exe 在 deps/ 下无 tools/）也合法：跳过断言
    }

    #[test]
    fn 自带_scrcpy_目录解析含_adb_路径() {
        // 返工 R6 阶段 4：自带兜底改为「exe 旁 tools/scrcpy/ 内 adb」
        let root = std::env::temp_dir().join(format!("adbdesk_scrcpy_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let scrcpy_dir = root.join("tools").join("scrcpy");
        std::fs::create_dir_all(&scrcpy_dir).unwrap();
        let exe = root.join(if cfg!(windows) { "adb-desk.exe" } else { "adb-desk" });
        let found = scrcpy_dir_beside(&exe).expect("应找到 tools/scrcpy 目录");
        assert_eq!(normalize_key(&found), normalize_key(&scrcpy_dir));
        let adb = adb_in_dir(&found);
        let expected = if cfg!(windows) { "adb.exe" } else { "adb" };
        assert_eq!(adb.file_name().and_then(|n| n.to_str()), Some(expected));
        // 目录不存在时返回 None
        assert!(scrcpy_dir_beside(&root.join("missing").join("adb-desk")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[allow(non_snake_case)]
    fn macOS应用包从Resources目录查找自带tools() {
        let root = std::env::temp_dir().join(format!(
            "adbdesk_mac_bundle_dir_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("ADB Desk.app");
        let macos = app.join("Contents").join("MacOS");
        let scrcpy_dir = app
            .join("Contents")
            .join("Resources")
            .join("tools")
            .join("scrcpy");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::create_dir_all(&scrcpy_dir).unwrap();
        let exe = macos.join("adb-desk");
        let found = scrcpy_dir_beside(&exe).expect("应回退到 Contents/Resources/tools/scrcpy");
        assert_eq!(normalize_key(&found), normalize_key(&scrcpy_dir));
        let _ = std::fs::remove_dir_all(&root);
    }
}
