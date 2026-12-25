// 构建脚本：
// 1. Windows 下增大主线程栈（默认 1MB 不足以承载 gpui 深递归渲染，KI-012）；
// 2. 自带工具解压（返工 R5，D-039；返工 R6 阶段 4 精简）：只把仓库 tools/
//    下当前宿主平台的 scrcpy 压缩包解压到构建产物旁的 tools/scrcpy/，随 exe
//    一起分发。三平台 scrcpy 包内均已实测自带 adb（Windows adb.exe /
//    Linux ELF adb / macOS universal Mach-O adb，D-039 修订），因此不再单独
//    解压 platform-tools。运行时 locator 把其中的 adb/scrcpy 作为**最后
//    兜底**——系统已装的优先（AGENTS 3.1-2）。解压用构建期依赖
//    zip/tar/flate2，不进产品二进制。压缩包缺失时警告跳过（优雅降级，
//    不阻断构建）。

use std::path::{Path, PathBuf};

fn main() {
    // MSVC 链接器 /STACK 设置：保留 16MB，提交 4MB
    #[cfg(target_os = "windows")]
    println!("cargo:rustc-link-arg=/STACK:16777216,4194304");

    // Windows 图标与版本资源（用户 2026-12-25：用根目录 icon.jpg 生成 app 图标）
    #[cfg(target_os = "windows")]
    embed_windows_resources();

    extract_bundled_tools();
}

/// 把 assets/app.rc（icon.ico + VERSIONINFO）嵌入 Windows 可执行文件。
/// 依赖构建期 crate embed-resource（不进产品二进制）；缺少 rc.exe 等环境时
/// 只警告不阻断构建（与自带工具解压同策略）。
#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if let Err(err) =
        embed_resource::compile("assets/app.rc", embed_resource::NONE).manifest_optional()
    {
        println!("cargo:warning=嵌入 Windows 图标资源失败（跳过）：{err}");
    }
}

/// 构建产物旁的 tools/ 目录：OUT_DIR = <target>/<profile>/build/<pkg>/<hash>/out
/// （cargo 实测形态：pkg 与 hash 各占一级），上溯四级到 <target>/<profile>/
/// ——exe 就在这一级，运行时 exe_dir/tools 即此目录。
fn bundled_tools_dir() -> Option<PathBuf> {
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR")?);
    let profile_dir = out_dir.parent()?.parent()?.parent()?.parent()?;
    Some(profile_dir.join("tools"))
}

/// 解压 tools/ 压缩包到构建产物目录（幂等：目标可执行文件已存在则跳过）。
fn extract_bundled_tools() {
    println!("cargo:rerun-if-changed=../../tools");
    let Some(dest_root) = bundled_tools_dir() else {
        println!("cargo:warning=无法确定构建产物目录，跳过自带工具解压");
        return;
    };
    let Some(tools_src) = repo_tools_dir() else {
        return; // 警告已在函数内输出
    };

    // ---- scrcpy：Windows 是 zip（顶层 scrcpy-win64-vX.Y/）；
    //      macOS/Linux 是 tar.gz（顶层同样带版本目录）→ 统一重命名为 scrcpy/。
    //      包内同时自带 adb（返工 R6 阶段 4 已解包核验三平台均含），
    //      因此无需再单独解压 platform-tools（D-039 修订）。 ----
    let scrcpy_exe = if cfg!(windows) { "scrcpy.exe" } else { "scrcpy" };
    if dest_root.join("scrcpy").join(scrcpy_exe).is_file() {
        // 增量构建：已解压过，跳过
    } else if cfg!(target_os = "windows") {
        match extract_archive_toplevel(&tools_src, "scrcpy-win64", &dest_root, "scrcpy", true) {
            Ok(true) => println!("cargo:warning=已解压自带 scrcpy（win64 zip）"),
            Ok(false) => println!(
                "cargo:warning=tools/ 下未找到 scrcpy-win64*.zip，跳过（运行时无自带 scrcpy 兜底）"
            ),
            Err(err) => println!("cargo:warning=解压 scrcpy win64 失败（跳过）：{err}"),
        }
    } else {
        // 平台专属包名（版本随 tools/ 实际文件前缀匹配，不硬编码完整文件名）
        let prefix = if cfg!(target_os = "macos") {
            if cfg!(target_arch = "aarch64") {
                "scrcpy-macos-aarch64"
            } else {
                "scrcpy-macos-x86_64"
            }
        } else {
            "scrcpy-linux-x86_64"
        };
        match extract_archive_toplevel(&tools_src, prefix, &dest_root, "scrcpy", false) {
            Ok(true) => println!("cargo:warning=已解压自带 scrcpy（{prefix}）"),
            Ok(false) => println!("cargo:warning=tools/ 下未找到 {prefix}*，跳过"),
            Err(err) => println!("cargo:warning=解压 scrcpy 失败（跳过）：{err}"),
        }
    }

    // 兜底提示：scrcpy 包内应同时含 adb（返工 R6 阶段 4 核验三平台均含）
    let adb_exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    if !dest_root.join("scrcpy").join(adb_exe).is_file() {
        println!(
            "cargo:warning=自带 scrcpy 目录内未找到 {adb_exe}（运行时无自带 adb 兜底）"
        );
    }
}

/// 仓库 tools/ 目录（CARGO_MANIFEST_DIR = crates/adb-desk，上溯两级）。
fn repo_tools_dir() -> Option<PathBuf> {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR")?);
    let dir = manifest.parent()?.parent()?.join("tools");
    if !dir.is_dir() {
        println!("cargo:warning=仓库 tools/ 目录不存在，跳过自带工具解压");
        return None;
    }
    Some(dir)
}

/// 解压 zip 到 dest_root（保留包内目录结构，如 scrcpy-win64-vX.Y/）。
/// 返回 Ok(true) = 实际解压；Ok(false) = 压缩包不存在（跳过）。
fn extract_zip(archive: &Path, dest_root: &Path) -> Result<bool, String> {
    if !archive.is_file() {
        return Ok(false);
    }
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest_root).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        // zip-slip 防护：enclosed_name 拒绝越出目标根的条目（../ 或绝对路径）
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_root.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        apply_unix_mode(entry.unix_mode(), &out_path);
    }
    Ok(true)
}

/// 解压压缩包（is_zip=true 为 zip，否则 tar.gz）并把包内唯一顶层目录
/// 重命名为 dest_name（scrcpy-win64-v5.2/ → scrcpy/）。
/// 压缩包按「文件名前缀 + 扩展名」匹配，版本号变化不需要改构建脚本。
fn extract_archive_toplevel(
    tools_src: &Path,
    prefix: &str,
    dest_root: &Path,
    dest_name: &str,
    is_zip: bool,
) -> Result<bool, String> {
    let ext = if is_zip { ".zip" } else { ".tar.gz" };
    let Some(archive) = find_by_prefix(tools_src, prefix, ext) else {
        return Ok(false);
    };
    std::fs::create_dir_all(dest_root).map_err(|e| e.to_string())?;
    // 先解压到临时目录再改名：避免包内顶层目录名与 dest_name 冲突时半残
    let staging = dest_root.join(format!(".staging-{dest_name}"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    if is_zip {
        extract_zip(&archive, &staging)?;
    } else {
        let file = std::fs::File::open(&archive).map_err(|e| e.to_string())?;
        let gz = flate2::read::GzDecoder::new(file);
        let mut tar = tar::Archive::new(gz);
        // tar  crate 自带路径穿越防护（unpack 拒绝 .. 与绝对路径）
        tar.unpack(&staging).map_err(|e| e.to_string())?;
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(&staging)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    let top = if entries.len() == 1 && entries[0].is_dir() {
        entries[0].clone()
    } else {
        staging.clone()
    };
    let final_dest = dest_root.join(dest_name);
    let _ = std::fs::remove_dir_all(&final_dest);
    std::fs::rename(&top, &final_dest).map_err(|e| e.to_string())?;
    if top != final_dest {
        let _ = std::fs::remove_dir_all(&staging);
    }
    Ok(true)
}

/// 按「文件名前缀 + 扩展名」在目录中找压缩包（版本无关）。
fn find_by_prefix(dir: &Path, prefix: &str, ext: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(prefix) && n.ends_with(ext))
                .unwrap_or(false)
        })
}

/// Unix 下按 zip 条目 mode 设置可执行位（adb/scrcpy 必须可执行）。
/// 只接收 unix_mode() 结果（Option<u32>）而非 ZipFile 引用——避免依赖
/// zip 的泛型类型签名（macOS 编译曾因此漏泛型参数报错 E0107，R5 返工修复）。
#[cfg(unix)]
fn apply_unix_mode(mode: Option<u32>, out_path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(mode) = mode {
        let _ = std::fs::set_permissions(out_path, std::fs::Permissions::from_mode(mode));
    } else if out_path.extension().is_none() {
        // zip 无 mode 信息且文件无扩展名（Unix 可执行文件常态）：补 0o755
        let _ = std::fs::set_permissions(out_path, std::fs::Permissions::from_mode(0o755));
    }
}

