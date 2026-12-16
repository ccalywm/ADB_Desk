// 文件条目领域模型与设备端 ls 输出解析。
// 不依赖 gpui，解析逻辑全部可单元测试。
//
// toybox `ls -l` 输出格式（Android 6+ 实测，格式统一）：
// ```text
// total 109
// drwxrwx--x  5 root sdcard_rw  3488 2026-01-20 08:39 Android
// -rw-rw----  1 root sdcard_rw  4180 2026-11-16 16:23 elderlycare.xml
// -rw-rw-rw-  1 shell shell    0 2026-12-15 11:00 name with spaces.txt
// lrw-r--r--  1 root root       21 2018-08-08 00:01 sdcard -> /storage/self/primary
// ```
// 规则：前 7 个空白分隔字段固定（权限/链接数/属主/属组/大小/日期/时间），
// 其余部分整体为文件名（可含空格）；符号链接名后带 " -> 目标"。

use std::path::{Component, Path, PathBuf};

/// 文件类型（来自权限串首字符）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// 普通文件 -
    File,
    /// 目录 d
    Dir,
    /// 符号链接 l
    Symlink,
    /// 块设备 b / 字符设备 c / socket s / 管道 p 等
    Other,
}

/// Android 设备上的文件条目。
#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    /// 文件名（不含路径；符号链接不含 " -> target"）
    pub name: String,
    /// 文件类型
    pub kind: FileKind,
    /// 大小（字节）；目录为 toybox 报告的目录项大小
    pub size: u64,
    /// 修改时间原始文本（YYYY-MM-DD HH:MM，保留 ADB 原始格式）
    pub modified: String,
    /// Unix 权限串（如 rw-rw----）
    pub permissions: String,
    /// 属主
    pub owner: String,
    /// 属组
    pub group: String,
    /// 符号链接目标（仅 Symlink 有值）
    pub link_target: Option<String>,
}

impl FileEntry {
    /// 是否隐藏文件（Unix 惯例：点开头）。
    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.')
    }
}

/// Windows/本地文件条目（双栏左侧）。
#[derive(Debug, Clone, PartialEq)]
pub struct LocalEntry {
    pub name: String,
    pub kind: FileKind,
    pub size: u64,
    /// 修改时间（Unix 秒）；本地用系统时间，格式化在 UI 层
    pub modified_unix: u64,
    pub path: PathBuf,
}

impl LocalEntry {
    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.')
    }
}

/// 设备端文件操作失败的分类（用于中文错误提示，约束 3.5-4）。
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceFileErrorKind {
    /// 权限拒绝：普通 adb shell（shell 用户）无权访问
    PermissionDenied,
    /// 路径不存在
    NotFound,
    /// 其他错误（保留原始输出）
    Other,
}

/// 把设备端命令的 stderr 分类，并生成中文解释（保留原始英文信息，约束 3.3-10）。
pub fn classify_device_error(stderr: &str) -> (DeviceFileErrorKind, String) {
    let lower = stderr.to_lowercase();
    if lower.contains("permission denied") {
        (
            DeviceFileErrorKind::PermissionDenied,
            "没有访问权限。Android 11+ 限制普通 ADB Shell（shell 用户）访问 \
             /sdcard/Android/data 等目录。若设备已 root，本工具会自动尝试 su 提权重试；\
             仍失败说明设备未 root 或 su 被拒绝（部分设备需在 Magisk 中授权 shell）。"
                .to_string(),
        )
    } else if lower.contains("no such file or directory") {
        (
            DeviceFileErrorKind::NotFound,
            "路径不存在，可能已被删除或移动。".to_string(),
        )
    } else {
        (DeviceFileErrorKind::Other, "设备端命令执行失败。".to_string())
    }
}

/// 解析 toybox `ls -la` 输出。跳过 total 行与无法解析的行（保留容错，不 panic）。
pub fn parse_ls_output(output: &str) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with("total ") {
            continue;
        }
        if let Some(entry) = parse_ls_line(line) {
            entries.push(entry);
        } else {
            // 无法解析的行（如 ls 混入的警告），记日志但不中断
            tracing::debug!("跳过无法解析的 ls 输出行：{line}");
        }
    }
    entries
}

/// 跳过 `count` 个空白分隔字段，返回剩余部分的切片。
/// 正确处理连续空白（列对齐用的多空格）；越界返回 None。
/// 返回位置总是落在非空白字符（ASCII）边界上，因此切片是合法 UTF-8。
fn skip_fields(line: &str, count: usize) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    for _ in 0..count {
        while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
    }
    if idx >= bytes.len() {
        return None;
    }
    Some(&line[idx..])
}

/// 解析单行 ls -l 输出：按空白切分前 7 列，剩余原始部分为文件名（保留内部空格）。
fn parse_ls_line(line: &str) -> Option<FileEntry> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 8 {
        return None;
    }
    let perms = tokens[0];
    if perms.len() < 10 {
        return None;
    }
    let kind = match perms.as_bytes()[0] {
        b'd' => FileKind::Dir,
        b'l' => FileKind::Symlink,
        b'-' => FileKind::File,
        _ => FileKind::Other,
    };
    let owner = tokens[2];
    let group = tokens[3];
    let size: u64 = tokens[4].parse().unwrap_or(0);
    let modified = format!("{} {}", tokens[5], tokens[6]);

    // 文件名 = 跳过前 7 个字段后的原始剩余部分（保留文件名内部空格）。
    // 注意：toybox 用多个空格对齐数字列（如 `shell    0`），
    // 不能用"第 7 个空白字符"定位，必须逐字段跳过。
    let mut name = skip_fields(line, 7)?.trim().to_string();
    if name.is_empty() {
        return None;
    }

    // 符号链接：去掉 " -> target" 后缀
    let mut link_target = None;
    if kind == FileKind::Symlink {
        if let Some(pos) = name.find(" -> ") {
            link_target = Some(name[pos + 4..].to_string());
            name.truncate(pos);
        }
    }

    Some(FileEntry {
        name,
        kind,
        size,
        modified,
        permissions: perms[1..].to_string(),
        owner: owner.to_string(),
        group: group.to_string(),
        link_target,
    })
}

/// 设备端路径拼接：保证单个 '/' 分隔，杜绝出现 "//"（根路径除外）。
pub fn device_path_join(parent: &str, child: &str) -> String {
    if parent.ends_with('/') {
        format!("{parent}{child}")
    } else {
        format!("{parent}/{child}")
    }
}

/// 设备端父目录（"/a/b/c" → "/a/b"；根目录的父级仍是根）。
pub fn device_path_parent(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    match trimmed.rfind('/') {
        Some(0) => "/",
        Some(i) => &trimmed[..i],
        None => "/",
    }
}

/// 规范化设备路径：折叠重复斜杠、解析 "." 与 ".."（纯字符串处理，不访问设备）。
/// 越出根目录的 ".." 停在 "/"。
pub fn normalize_device_path(path: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            p => stack.push(p),
        }
    }
    if stack.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", stack.join("/"))
    }
}

/// 校验本地路径合法性（防止 UI 层传入空路径等）。
pub fn is_valid_local_path(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().any(|c| matches!(c, Component::RootDir | Component::Prefix(_)))
}

/// 人类可读的文件大小（B/KB/MB/GB，二进制单位）。
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// 解析设备端 `du -sk <path>` 输出，返回递归总字节数。
/// 输出格式（实测）：`2350822\t/sdcard/Download`（单位 KB）。
pub fn parse_du_sk_bytes(output: &str) -> Option<u64> {
    let first_field = output.trim().split_whitespace().next()?;
    first_field.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// 递归统计本地目录总字节数（目录传输的总量/进度计算）。
/// 传入文件路径时返回该文件大小；遍历失败的路径跳过（权限受限目录不应阻断整体统计）。
pub fn local_dir_size(path: &Path) -> u64 {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.is_file() {
            return meta.len();
        }
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// 路径的末段名称（设备路径用，不依赖本地平台分隔符）。
pub fn device_path_file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

/// 把设备路径拆成面包屑段：("/a/b", ) → [("/", "/"), ("a", "/a"), ("b", "/a/b")]
pub fn device_path_breadcrumbs(path: &str) -> Vec<(String, String)> {
    let normalized = normalize_device_path(path);
    let mut crumbs = vec![("/".to_string(), "/".to_string())];
    let mut acc = String::new();
    for part in normalized.split('/').filter(|p| !p.is_empty()) {
        acc.push('/');
        acc.push_str(part);
        crumbs.push((part.to_string(), acc.clone()));
    }
    crumbs
}

/// Unix 秒 → "YYYY-MM-DD HH:MM"（本地时区近似：按 UTC 显示，
/// 与设备 ls 输出同为墙钟时间；不引入 chrono 依赖）。
pub fn format_unix_time(secs: u64) -> String {
    // Howard Hinnant civil_from_days 算法
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, min) = (rem / 3600, (rem % 3600) / 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析_ls_la_真机输出() {
        let output = "total 109\n\
            drwxrwx--x  5 root sdcard_rw  3488 2026-01-20 08:39 Android\n\
            -rw-rw----  1 root sdcard_rw  4180 2026-11-16 16:23 elderlycare-kuikly-after-login.xml\n\
            -rw-rw-rw-  1 shell shell    0 2026-12-15 11:00 name with spaces.txt\n\
            lrw-r--r--  1 root root       21 2018-08-08 00:01 sdcard -> /storage/self/primary\n\
            drwxrws--- 2 u0_a79   media_rw 4096 2026-12-07 11:35 Alarms\n";
        let entries = parse_ls_output(output);
        assert_eq!(entries.len(), 5);

        assert_eq!(entries[0].name, "Android");
        assert_eq!(entries[0].kind, FileKind::Dir);
        assert_eq!(entries[0].size, 3488);
        assert_eq!(entries[0].modified, "2026-01-20 08:39");
        assert_eq!(entries[0].owner, "root");
        assert_eq!(entries[0].permissions, "rwxrwx--x");

        assert_eq!(entries[1].name, "elderlycare-kuikly-after-login.xml");
        assert_eq!(entries[1].kind, FileKind::File);

        // 文件名含空格
        assert_eq!(entries[2].name, "name with spaces.txt");
        assert_eq!(entries[2].size, 0);

        // 符号链接：名称与目标分离
        assert_eq!(entries[3].name, "sdcard");
        assert_eq!(entries[3].kind, FileKind::Symlink);
        assert_eq!(
            entries[3].link_target.as_deref(),
            Some("/storage/self/primary")
        );

        // 多空格对齐的数字列
        assert_eq!(entries[4].name, "Alarms");
        assert_eq!(entries[4].group, "media_rw");
    }

    #[test]
    fn 解析空目录与垃圾行() {
        assert!(parse_ls_output("total 0\n").is_empty());
        assert!(parse_ls_output("").is_empty());
        // 混入警告行不 panic、被跳过
        let entries = parse_ls_output("ls: foo: Permission denied\ntotal 0\n");
        assert!(entries.is_empty());
    }

    #[test]
    fn 隐藏文件判定() {
        let e = FileEntry {
            name: ".nomedia".into(),
            kind: FileKind::File,
            size: 0,
            modified: String::new(),
            permissions: String::new(),
            owner: String::new(),
            group: String::new(),
            link_target: None,
        };
        assert!(e.is_hidden());
    }

    #[test]
    fn 权限错误分类() {
        let (kind, msg) = classify_device_error("ls: /data/data: Permission denied");
        assert_eq!(kind, DeviceFileErrorKind::PermissionDenied);
        assert!(msg.contains("su"));

        let (kind2, msg2) = classify_device_error("ls: /nonexistent: No such file or directory");
        assert_eq!(kind2, DeviceFileErrorKind::NotFound);
        assert!(msg2.contains("不存在"));

        let (kind3, _) = classify_device_error("some weird error");
        assert_eq!(kind3, DeviceFileErrorKind::Other);
    }

    #[test]
    fn 设备路径拼接与父目录() {
        assert_eq!(device_path_join("/sdcard", "Download"), "/sdcard/Download");
        assert_eq!(device_path_join("/sdcard/", "Download"), "/sdcard/Download");
        assert_eq!(device_path_join("/", "sdcard"), "/sdcard");

        assert_eq!(device_path_parent("/sdcard/Download"), "/sdcard");
        assert_eq!(device_path_parent("/sdcard"), "/");
        assert_eq!(device_path_parent("/"), "/");
        assert_eq!(device_path_parent("/sdcard/Download/"), "/sdcard");
    }

    #[test]
    fn 设备路径规范化() {
        assert_eq!(normalize_device_path("/sdcard/./Download"), "/sdcard/Download");
        assert_eq!(normalize_device_path("/sdcard/Download/.."), "/sdcard");
        assert_eq!(normalize_device_path("/sdcard//Download/"), "/sdcard/Download");
        assert_eq!(normalize_device_path("/../.."), "/");
        assert_eq!(normalize_device_path("/"), "/");
    }

    #[test]
    fn 文件大小格式化() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(4180), "4.1 KB");
        assert_eq!(human_size(221025603), "210.8 MB");
        assert_eq!(human_size(314572800), "300.0 MB");
    }

    #[test]
    fn Unix时间格式化() {
        // 1700000000 = 2023-11-14 22:13:20 UTC；分钟独立于月份（回归：分钟变量遮蔽 bug）
        assert_eq!(format_unix_time(1700000000), "2023-11-14 22:13");
        // 纪元起点
        assert_eq!(format_unix_time(0), "1970-01-01 00:00");
        // 2026-12-16 15:56:00 UTC = 1797436560（手工核算：2026-12-15 00:00 UTC = 1797292800）
        assert_eq!(format_unix_time(1797436560), "2026-12-16 15:56");
    }

    #[test]
    fn 解析du输出() {
        // 真机实测输出：KB 值 + tab + 路径
        assert_eq!(
            parse_du_sk_bytes("2350822\t/sdcard/Download"),
            Some(2350822 * 1024)
        );
        assert_eq!(parse_du_sk_bytes("0\t/empty"), Some(0));
        assert_eq!(parse_du_sk_bytes("garbage"), None);
        assert_eq!(parse_du_sk_bytes(""), None);
    }

    #[test]
    fn 设备路径末段() {
        assert_eq!(device_path_file_name("/sdcard/Download/a.txt"), "a.txt");
        assert_eq!(device_path_file_name("/sdcard/Download/"), "Download");
        assert_eq!(device_path_file_name("/"), "/");
    }

    #[test]
    fn 设备路径面包屑() {
        let crumbs = device_path_breadcrumbs("/sdcard/Download/");
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[0], ("/".to_string(), "/".to_string()));
        assert_eq!(crumbs[1], ("sdcard".to_string(), "/sdcard".to_string()));
        assert_eq!(
            crumbs[2],
            ("Download".to_string(), "/sdcard/Download".to_string())
        );
        // 根路径只有根一段
        assert_eq!(device_path_breadcrumbs("/").len(), 1);
    }

    #[test]
    fn 本地目录递归大小() {
        // 建临时目录树：a.txt(7B) + sub/b.txt(5B) = 12B
        let dir = std::env::temp_dir().join("adbdesk_size_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "1234567").unwrap();
        std::fs::write(dir.join("sub").join("b.txt"), "12345").unwrap();
        assert_eq!(local_dir_size(&dir), 12);
        // 文件路径也能统计（作为单文件）
        assert_eq!(local_dir_size(&dir.join("a.txt")), 7);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
