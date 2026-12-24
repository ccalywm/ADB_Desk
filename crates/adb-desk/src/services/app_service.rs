// ApkManagerService：APK 与应用管理服务（第五阶段）。
//
// 职责（约束 3.1-5：所有 ADB 操作统一经服务封装，UI 不直接执行命令）：
// - 应用列表：一次 `pm list packages [-3|-s] -U --show-versioncode`
//   （真机 Android 11/13 实测均支持组合参数），PID 由一次 `ps -A` 填充；
// - 应用详情：`dumpsys package <名>`（版本/UID/SDK/路径/时间/flags/权限）
//   + `pm path <名>`（APK 路径列表，多行即 split）；
// - 操作：启动（monkey launcher）、强制停止（am force-stop）、
//   清除数据（pm clear，UI 二次确认后才调用）、卸载（adb uninstall，同上）、
//   安装（adb install -r / 多文件 install-multiple -r，覆盖安装保留数据）；
// - 导出 APK：调用方（UI）拿到 pm path 结果后经 TransferCenter.download
//   走统一传输通道（进度/取消/底部任务面板），本服务不重复实现传输。
//
// 全部为一次性命令，无长驻进程、无轮询（约束 3.4-6）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;

use crate::domain::apk::{
    parse_dumpsys_package, parse_foreground_activity, parse_launcher_component,
    parse_pm_list_packages, parse_pm_path, parse_ps_app_pids, AppDetail, ForegroundApp,
    PackageInfo, PackageScope,
};
use crate::services::adb::{AdbError, AdbService};

/// 应用管理操作错误。Display 为中文提示，raw 保留 ADB 原始输出（约束 3.3-5）。
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Adb(#[from] AdbError),
    /// 命令已执行但业务失败（如 Failure [INSTALL_FAILED_*]）
    #[error("{explain}（ADB 原始输出：{raw}）")]
    OperationFailed { explain: String, raw: String },
}

/// 安装命令超时：网络 adb 传输大 APK 较慢，放宽到 10 分钟。
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);
/// 查询类命令超时。
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);

/// APK 与应用管理服务。无状态可 Clone（同 FileManagerService 形态）。
#[derive(Clone)]
pub struct ApkManagerService {
    adb: AdbService,
}

impl ApkManagerService {
    pub fn new(adb: AdbService) -> Self {
        Self { adb }
    }

    // ---- 查询 ----

    /// 应用列表（一次命令带 versionCode/uid；PID 需另调 fill_pids）。
    pub async fn list_packages(
        &self,
        serial: &str,
        scope: PackageScope,
    ) -> Result<Vec<PackageInfo>, AppError> {
        // 组合参数顺序真机实测：-3/-s + -U + --show-versioncode
        let mut args: Vec<&str> = vec!["shell", "pm", "list", "packages"];
        if let Some(flag) = scope.pm_arg() {
            args.push(flag);
        }
        args.extend(["-U", "--show-versioncode"]);
        let output = self
            .adb
            .run_with(Some(serial), &args, QUERY_TIMEOUT)
            .await?;
        let is_system = scope == PackageScope::System;
        let mut packages = parse_pm_list_packages(&output.stdout, is_system);
        // 全量口径时用系统包名单标记（一次 -s 查询，仍为一次性命令）
        if scope == PackageScope::All {
            if let Ok(sys_out) = self
                .adb
                .run_with(Some(serial), &["shell", "pm", "list", "packages", "-s"], QUERY_TIMEOUT)
                .await
            {
                let system_names: std::collections::HashSet<String> =
                    parse_pm_list_packages(&sys_out.stdout, true)
                        .into_iter()
                        .map(|p| p.package)
                        .collect();
                for pkg in &mut packages {
                    pkg.is_system = system_names.contains(&pkg.package);
                }
            }
        }
        packages.sort_by(|a, b| a.package.cmp(&b.package));
        Ok(packages)
    }

    /// 一次 `ps -A` 为列表填充运行中 PID（按需调用，非轮询）。
    pub async fn fill_pids(
        &self,
        serial: &str,
        packages: &mut [PackageInfo],
    ) -> Result<(), AppError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", "ps", "-A"], QUERY_TIMEOUT)
            .await?;
        let pids = parse_ps_app_pids(&output.stdout);
        for pkg in packages.iter_mut() {
            pkg.pid = pids.get(&pkg.package).copied();
        }
        Ok(())
    }

    /// 应用详情：dumpsys package + pm path 聚合（选中时懒加载）。
    pub async fn app_detail(
        &self,
        serial: &str,
        package: &str,
    ) -> Result<AppDetail, AppError> {
        let dumpsys = self
            .adb
            .run_with(
                Some(serial),
                &["shell", "dumpsys", "package", package],
                QUERY_TIMEOUT,
            )
            .await?;
        // pm path 对已卸载包返回非零，失败按空路径处理（dumpsys 可能仍有缓存段）
        let paths = match self
            .adb
            .run_with(Some(serial), &["shell", "pm", "path", package], QUERY_TIMEOUT)
            .await
        {
            Ok(output) => parse_pm_path(&output.stdout),
            Err(_) => Vec::new(),
        };
        let mut detail = parse_dumpsys_package(&dumpsys.stdout, paths);
        if detail.package.is_empty() {
            detail.package = package.to_string();
        }
        Ok(detail)
    }

    /// 查询单个应用 PID（详情面板刷新用）。
    pub async fn pid_of(&self, serial: &str, package: &str) -> Option<u32> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", "pidof", package], Duration::from_secs(10))
            .await
            .ok()?;
        output
            .stdout
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
    }

    /// 查询当前前台 Activity（返工 R5：应用管理页展示「当前前台应用」）。
    /// `dumpsys activity activities` 设备端 grep 过滤（大输出不上桌面端，
    /// device_info_service SurfaceFlinger 同先例）；解析在 domain::apk。
    /// 查询失败或无前台（如锁屏）返回 None，调用方如实展示。
    pub async fn foreground_activity(&self, serial: &str) -> Option<ForegroundApp> {
        let output = self
            .adb
            .run_with(
                Some(serial),
                &[
                    "shell",
                    "dumpsys activity activities | grep -E 'mResumedActivity|mFocusedApp'",
                ],
                Duration::from_secs(15),
            )
            .await
            .ok()?;
        parse_foreground_activity(&output.stdout)
    }

    // ---- 操作 ----

    /// 启动应用：`cmd package resolve-activity --brief` 解析 LAUNCHER 入口后
    /// `am start -n` 启动。真机实测 monkey 在部分设备（rk3562/Android 13）
    /// 不注入事件也不报错（"SYS_KEYS has no physical keys"），不可靠；
    /// resolve-activity 失败时回退 monkey 再试一次。
    pub async fn launch(&self, serial: &str, package: &str) -> Result<(), AppError> {
        // 1) 解析 LAUNCHER Activity（--brief 最后一行即组件名 pkg/activity）
        let component = match self
            .adb
            .run_with(
                Some(serial),
                &[
                    "shell",
                    "cmd package resolve-activity --brief -c android.intent.category.LAUNCHER",
                    package,
                ],
                QUERY_TIMEOUT,
            )
            .await
        {
            Ok(output) => parse_launcher_component(&output.stdout),
            Err(_) => None,
        };

        if let Some(component) = component {
            // 2) am start -n 组件名（单参数整体传给设备 shell；组件名不含空格，
            //    仍用 quote_device_arg 引用防御异常包名，约束 3.1-7）
            let command = format!(
                "am start -n {}",
                crate::infra::process::quote_device_arg(&component)
            );
            let output = self
                .adb
                .run_with(Some(serial), &["shell", &command], QUERY_TIMEOUT)
                .await?;
            let combined = format!("{}{}", output.stdout, output.stderr);
            if combined.contains("Error") || combined.contains("does not exist") {
                return Err(AppError::OperationFailed {
                    explain: format!("启动 {package} 失败：入口 Activity 无法启动"),
                    raw: combined.trim().to_string(),
                });
            }
            tracing::info!("已启动应用：{package}（组件 {component}）");
            return Ok(());
        }

        // 3) 回退：monkey（无 LAUNCHER 解析结果时；部分设备可用）
        let output = self
            .adb
            .run_with(
                Some(serial),
                &[
                    "shell",
                    "monkey",
                    "-p",
                    package,
                    "-c",
                    "android.intent.category.LAUNCHER",
                    "1",
                ],
                QUERY_TIMEOUT,
            )
            .await?;
        let combined = format!("{}{}", output.stdout, output.stderr);
        if combined.contains("No activities found to run") || combined.contains("monkey aborted") {
            return Err(AppError::OperationFailed {
                explain: format!("应用 {package} 没有可启动的桌面入口（无 LAUNCHER Activity）"),
                raw: combined.trim().to_string(),
            });
        }
        Ok(())
    }

    /// 强制停止应用。
    pub async fn force_stop(&self, serial: &str, package: &str) -> Result<(), AppError> {
        self.adb
            .run_with(
                Some(serial),
                &["shell", "am", "force-stop", package],
                QUERY_TIMEOUT,
            )
            .await?;
        Ok(())
    }

    /// 清除应用数据（`pm clear` 输出 Success/Failed）。
    /// 危险操作：调用前 UI 必须已二次确认（约束 3.5-2）。
    pub async fn clear_data(&self, serial: &str, package: &str) -> Result<(), AppError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", "pm", "clear", package], QUERY_TIMEOUT)
            .await?;
        if output.stdout.trim() != "Success" {
            return Err(AppError::OperationFailed {
                explain: format!("清除 {package} 数据失败（可能是系统受限应用）"),
                raw: output.stdout.trim().to_string(),
            });
        }
        Ok(())
    }

    /// 卸载应用。危险操作：调用前 UI 必须已二次确认（约束 3.5-2）。
    pub async fn uninstall(&self, serial: &str, package: &str) -> Result<(), AppError> {
        let output = self
            .adb
            .run_with(Some(serial), &["uninstall", package], INSTALL_TIMEOUT)
            .await?;
        let combined = format!("{}{}", output.stdout, output.stderr);
        if !combined.contains("Success") {
            let raw = combined.trim().to_string();
            return Err(AppError::OperationFailed {
                explain: explain_uninstall_failure(package, &raw),
                raw,
            });
        }
        Ok(())
    }

    /// 安装 APK：单文件走 `install -r`，多文件走 `install-multiple -r`
    /// （split APK；-r 覆盖安装保留数据，对全新安装无副作用）。
    /// 本地路径经 argv 直传 adb（Windows 原生路径，adb 自身解析）。
    pub async fn install(
        &self,
        serial: &str,
        apk_paths: &[PathBuf],
    ) -> Result<(), AppError> {
        if apk_paths.is_empty() {
            return Err(AppError::OperationFailed {
                explain: "未选择 APK 文件".to_string(),
                raw: String::new(),
            });
        }
        for path in apk_paths {
            if !path.is_file() {
                return Err(AppError::OperationFailed {
                    explain: format!("APK 文件不存在：{}", path.display()),
                    raw: String::new(),
                });
            }
        }
        // -r 覆盖安装保留数据；-t 允许安装 testOnly 包——从设备导出的 debug
        // 应用（pkgFlags 含 TEST_ONLY）重新安装时必需，否则报
        // INSTALL_FAILED_TEST_ONLY（整改①：导出的 APK 要能装回去）。
        // -t 对普通 release 包无副作用。
        let mut args: Vec<&str> = if apk_paths.len() == 1 {
            vec!["install", "-r", "-t"]
        } else {
            vec!["install-multiple", "-r", "-t"]
        };
        let path_strings: Vec<String> = apk_paths
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        for p in &path_strings {
            args.push(p);
        }
        let output = self
            .adb
            .run_with(Some(serial), &args, INSTALL_TIMEOUT)
            .await?;
        let combined = format!("{}{}", output.stdout, output.stderr);
        if !combined.contains("Success") {
            let raw = combined.trim().to_string();
            let name = apk_paths[0]
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            return Err(AppError::OperationFailed {
                explain: explain_install_failure(&name, &raw),
                raw,
            });
        }
        tracing::info!(
            "APK 安装成功：{}（{} 个文件，设备 {serial}）",
            path_strings.join(", "),
            apk_paths.len()
        );
        Ok(())
    }

    /// 查询已停用应用名单（一次 `pm list packages -d`，按需调用非轮询；
    /// 第三轮返工 #2）。查询失败不阻塞列表展示（返回空集，仅缺停用标记）。
    pub async fn disabled_packages(
        &self,
        serial: &str,
    ) -> Result<std::collections::HashSet<String>, AppError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", "pm", "list", "packages", "-d"], QUERY_TIMEOUT)
            .await?;
        Ok(parse_pm_list_packages(&output.stdout, false)
            .into_iter()
            .map(|p| p.package)
            .collect())
    }

    /// 停用/启用应用（第三轮返工 #2）。
    /// 停用 = `pm disable-user --user 0 <包名>`（应用保留但不可运行、
    /// 桌面入口消失，可用「启用」恢复；非卸载，数据保留）。
    /// 启用 = `pm enable <包名>`。两者输出均含 `new state: ...` 表示成功
    /// （真机 Android 11/13 形态确认）。
    /// 停用属改变应用可用性的敏感操作：调用前 UI 必须已二次确认（约束 3.5-2）。
    pub async fn set_enabled(
        &self,
        serial: &str,
        package: &str,
        enable: bool,
    ) -> Result<(), AppError> {
        let args: Vec<&str> = if enable {
            vec!["shell", "pm", "enable", package]
        } else {
            vec!["shell", "pm", "disable-user", "--user", "0", package]
        };
        let output = self.adb.run_with(Some(serial), &args, QUERY_TIMEOUT).await?;
        let combined = format!("{}{}", output.stdout, output.stderr);
        if !combined.contains("new state:") {
            let action = if enable { "启用" } else { "停用" };
            return Err(AppError::OperationFailed {
                explain: format!(
                    "{action} {package} 失败（可能是系统受限应用或权限不足）"
                ),
                raw: combined.trim().to_string(),
            });
        }
        Ok(())
    }

    /// 查询应用的 APK 设备路径列表（导出 APK：调用方经 TransferCenter 拉取）。
    pub async fn apk_paths(&self, serial: &str, package: &str) -> Result<Vec<String>, AppError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", "pm", "path", package], QUERY_TIMEOUT)
            .await?;
        let paths = parse_pm_path(&output.stdout);
        if paths.is_empty() {
            return Err(AppError::OperationFailed {
                explain: format!("未找到 {package} 的 APK 路径（可能已卸载）"),
                raw: output.stdout.trim().to_string(),
            });
        }
        Ok(paths)
    }
}

/// 卸载失败的中文解释（保留原始错误码）。
fn explain_uninstall_failure(package: &str, raw: &str) -> String {
    if raw.contains("DELETE_FAILED_INTERNAL_ERROR") {
        return format!(
            "卸载 {package} 失败：包不存在，或为不可卸载的系统应用（可尝试「停用」需系统权限）"
        );
    }
    if raw.contains("DELETE_FAILED_DEVICE_POLICY_MANAGER") {
        return format!("卸载 {package} 失败：设备管理策略禁止卸载");
    }
    if raw.contains("DELETE_FAILED_OWNER_BLOCKED") || raw.contains("DELETE_FAILED_USERS") {
        return format!("卸载 {package} 失败：被设备策略或其他用户阻止");
    }
    format!("卸载 {package} 失败")
}

/// 安装失败的中文解释（INSTALL_FAILED_* 常见错误码，外部英文原文保留在 raw）。
fn explain_install_failure(name: &str, raw: &str) -> String {
    if raw.contains("failed to stat") || raw.contains("No such file") {
        return format!("APK 文件无法读取：{name}（请确认文件存在且未被占用）");
    }
    if raw.contains("INSTALL_FAILED_ALREADY_EXISTS") {
        return format!("应用已存在：{name}（本次安装未携带覆盖参数，理论上不应出现）");
    }
    if raw.contains("INSTALL_FAILED_INSUFFICIENT_STORAGE") {
        return "设备存储空间不足，请清理后重试".to_string();
    }
    if raw.contains("INSTALL_FAILED_INVALID_APK") || raw.contains("INSTALL_PARSE_FAILED") {
        return format!("APK 文件无效或已损坏：{name}");
    }
    if raw.contains("INSTALL_FAILED_OLDER_SDK") {
        return format!("APK 要求的系统版本高于设备当前版本：{name}");
    }
    if raw.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE")
        || raw.contains("signatures do not match")
    {
        return format!("签名与设备上已安装版本不一致：{name}（需先卸载旧版本，注意会丢数据）");
    }
    if raw.contains("INSTALL_FAILED_VERSION_CODE_DOWNGRADE") {
        return format!("版本号低于设备已安装版本，禁止降级安装：{name}");
    }
    if raw.contains("INSTALL_FAILED_USER_RESTRICTED") {
        return "设备安装被限制：请在开发者选项中开启「USB 安装」".to_string();
    }
    if raw.contains("INSTALL_FAILED_TEST_ONLY") {
        return format!("{name} 是 test-only 包且带 -t 参数仍被拒绝（检查设备策略或重签名）");
    }
    format!("安装 {name} 失败")
}

/// 校验本地路径是 APK 文件（安装入口防御）。
pub fn is_apk_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("apk"))
            .unwrap_or(false)
}

/// 本地常用位置（自绘目录选择器与文件管理器「常用位置」共用；构造期一次性收集）。
pub fn local_quick_roots() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    // 程序所在目录（第三轮返工 #1）：当前 exe 所在文件夹，
    // 取安装包/导出物最顺手的位置，放在首位
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.is_dir() {
                roots.push(("程序目录".to_string(), dir.to_path_buf()));
            }
        }
    }
    if let Some(dirs) = directories::UserDirs::new() {
        // directories v6：desktop_dir/document_dir/download_dir 均返回 Option
        if let Some(desktop) = dirs.desktop_dir() {
            roots.push(("桌面".to_string(), desktop.to_path_buf()));
        }
        if let Some(document) = dirs.document_dir() {
            roots.push(("文档".to_string(), document.to_path_buf()));
        }
        if let Some(download) = dirs.download_dir() {
            roots.push(("下载".to_string(), download.to_path_buf()));
        }
        roots.push(("主目录".to_string(), dirs.home_dir().to_path_buf()));
    }
    // Windows 盘符（仅收集存在的）
    #[cfg(windows)]
    for letter in b'C'..=b'Z' {
        let drive = PathBuf::from(format!("{}:\\", letter as char));
        if drive.exists() {
            roots.push((format!("{}: 盘", letter as char), drive));
        }
    }
    // Linux 挂载点根（返工 R6 补 Linux 覆盖面）：U 盘/移动硬盘/网络挂载通常
    // 挂在这些目录下，等价于 Windows 的盘符快捷入口。只列存在的根目录本身
    // （不递归枚举子项，避免渲染期大量 IO）。
    #[cfg(target_os = "linux")]
    for mount in ["/media", "/mnt", "/run/media"] {
        let path = PathBuf::from(mount);
        if path.is_dir() {
            roots.push((mount.to_string(), path));
        }
    }
    roots
}

/// 目录选择器的初始目录：下载 → 文档 → 主目录 → 当前目录。
pub fn default_local_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| {
            dirs.download_dir()
                .or_else(|| dirs.document_dir())
                .map(|p| p.to_path_buf())
                .or_else(|| Some(dirs.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 安装失败错误码中文化() {
        let e = explain_install_failure("a.apk", "Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]");
        assert!(e.contains("存储空间不足"));
        let e = explain_install_failure(
            "a.apk",
            "Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package signatures do not match]",
        );
        assert!(e.contains("签名"));
        let e = explain_install_failure(
            "a.apk",
            "Failure [INSTALL_FAILED_VERSION_CODE_DOWNGRADE]",
        );
        assert!(e.contains("降级"));
        let e = explain_install_failure(
            "a.apk",
            "adb.exe: failed to stat D:\\x\\a.apk: No such file or directory",
        );
        assert!(e.contains("无法读取"));
        let e = explain_install_failure("a.apk", "Failure [INSTALL_FAILED_OLDER_SDK]");
        assert!(e.contains("系统版本高于"));
        let e = explain_install_failure("a.apk", "Failure [SOMETHING_NEW]");
        assert_eq!(e, "安装 a.apk 失败");
    }

    #[test]
    fn 卸载失败错误码中文化() {
        let e = explain_uninstall_failure(
            "com.x",
            "Failure [DELETE_FAILED_INTERNAL_ERROR]",
        );
        assert!(e.contains("系统应用") || e.contains("不存在"));
        let e = explain_uninstall_failure(
            "com.x",
            "Failure [DELETE_FAILED_DEVICE_POLICY_MANAGER]",
        );
        assert!(e.contains("设备管理策略"));
        let e = explain_uninstall_failure("com.x", "Failure [UNKNOWN]");
        assert_eq!(e, "卸载 com.x 失败");
    }

    #[test]
    fn apk文件校验() {
        // 只验证扩展名判断逻辑（文件存在性随环境，不做断言）
        assert!(!is_apk_file(Path::new("x.txt")));
        assert!(!is_apk_file(Path::new("noext")));
        // 用临时文件验证正路径
        let dir = std::env::temp_dir().join("adb_desk_apk_test");
        let _ = std::fs::create_dir_all(&dir);
        let apk = dir.join("test.apk");
        std::fs::write(&apk, b"fake").unwrap();
        assert!(is_apk_file(&apk));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
