// APK 与应用管理领域模型（第五阶段）。
//
// 数据来源（全部真机采样确认，Android 11 / 13 两台设备输出形态一致）：
// - 列表：`pm list packages [-3|-s] [-U] [--show-versioncode]`
//   输出行：`package:<名> versionCode:<n> uid:<n>`（后两段可选，按开关出现）
// - 详情：`dumpsys package <名>` 的 key=value 缩进行 +
//   `requested permissions:` / `install permissions:` / `runtime permissions:` 段
// - APK 路径：`pm path <名>`（split 应用输出多行 `package:<路径>`，首行为 base.apk）
// - PID：`ps -A`（USER PID PPID ... NAME，NAME 为最后一列）
//
// 本模块不依赖 gpui（D-004：domain 层保持纯净，可独立单测）。

/// 应用列表条目（一次 `pm list packages -U --show-versioncode` 解析产物）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInfo {
    pub package: String,
    /// --show-versioncode 输出的版本号（部分旧设备无该参数时为 None）
    pub version_code: Option<i64>,
    /// -U 输出的 UID（部分旧设备无该参数时为 None）
    pub uid: Option<u32>,
    /// 是否系统应用（按查询口径：-3 查询全部为 false，-s 查询全部为 true，
    /// 全量查询时由调用方标记；列表默认只查第三方）
    pub is_system: bool,
    /// 运行中 PID（来自一次 ps -A 解析，未运行为 None；按需刷新非轮询）
    pub pid: Option<u32>,
    /// 是否已被停用（来自一次 `pm list packages -d`；第三轮返工 #2）
    pub disabled: bool,
}

/// 应用详情（`dumpsys package` + `pm path` 聚合，选中时懒加载）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppDetail {
    pub package: String,
    pub version_name: Option<String>,
    pub version_code: Option<i64>,
    pub min_sdk: Option<u32>,
    pub target_sdk: Option<u32>,
    /// userId=（应用 UID，dumpsys 字段名为 userId）
    pub uid: Option<u32>,
    pub code_path: Option<String>,
    pub data_dir: Option<String>,
    pub abi: Option<String>,
    pub first_install_time: Option<String>,
    pub last_update_time: Option<String>,
    /// pkgFlags 列表（原文保留，DEBUGGABLE 判定由此派生）
    pub flags: Vec<String>,
    /// APK 路径列表（pm path 输出顺序；len>1 即 split APK，首个为 base）
    pub apk_paths: Vec<String>,
    /// 请求的权限（声明顺序）
    pub requested_permissions: Vec<String>,
    /// 权限授予状态（install + runtime 段合并；键为权限名）
    pub granted: Vec<(String, bool)>,
}

impl AppDetail {
    /// 是否 debuggable 应用（pkgFlags 含 DEBUGGABLE）。
    pub fn is_debuggable(&self) -> bool {
        self.flags.iter().any(|f| f == "DEBUGGABLE")
    }

    /// 是否 split APK 安装（多个 APK 文件）。
    pub fn is_split(&self) -> bool {
        self.apk_paths.len() > 1
    }
}

/// 列表查询口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PackageScope {
    /// 第三方应用（pm list packages -3，默认视图）
    #[default]
    ThirdParty,
    /// 系统应用（pm list packages -s）
    System,
    /// 全部应用（pm list packages）
    All,
}

impl PackageScope {
    /// pm list packages 的口径参数（None = 全部）。
    pub fn pm_arg(&self) -> Option<&'static str> {
        match self {
            Self::ThirdParty => Some("-3"),
            Self::System => Some("-s"),
            Self::All => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::ThirdParty => "第三方应用",
            Self::System => "系统应用",
            Self::All => "全部应用",
        }
    }
}

/// 解析 `pm list packages [-U] [--show-versioncode]` 输出。
///
/// 行格式：`package:<名> [versionCode:<n>] [uid:<n>]`
/// （可选段顺序固定为 versionCode 在 uid 前，两台真机实测一致；\r 已去除）。
pub fn parse_pm_list_packages(output: &str, is_system: bool) -> Vec<PackageInfo> {
    let mut packages = Vec::new();
    for line in output.lines() {
        let line = line.trim_end_matches('\r');
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let mut iter = rest.split_whitespace();
        let Some(package) = iter.next() else { continue };
        if package.is_empty() {
            continue;
        }
        let mut version_code = None;
        let mut uid = None;
        for token in iter {
            if let Some(v) = token.strip_prefix("versionCode:") {
                version_code = v.parse().ok();
            } else if let Some(u) = token.strip_prefix("uid:") {
                uid = u.parse().ok();
            }
        }
        packages.push(PackageInfo {
            package: package.to_string(),
            version_code,
            uid,
            is_system,
            pid: None,
            disabled: false,
        });
    }
    packages
}

/// 解析 `ps -A` 输出为 进程名 → PID 表（一次命令供全列表填充 PID，按需非轮询）。
/// 列格式：USER PID PPID VSZ RSS WCHAN ADDR S NAME（NAME 为最后一列，可含 ':' 子进程名）。
pub fn parse_ps_app_pids(ps_output: &str) -> std::collections::HashMap<String, u32> {
    let mut map = std::collections::HashMap::new();
    for line in ps_output.lines() {
        let mut cols = line.split_whitespace();
        let _user = cols.next();
        let Some(pid_text) = cols.next() else { continue };
        if pid_text == "PID" {
            continue; // 表头
        }
        let Ok(pid) = pid_text.parse::<u32>() else {
            continue;
        };
        if let Some(name) = cols.last() {
            // 同名多进程（:push 等子进程各自独立名）不会冲突；主进程名唯一
            map.entry(name.to_string()).or_insert(pid);
        }
    }
    map
}

/// 解析 `pm path <包名>` 输出为 APK 路径列表（split 应用多行，保持输出顺序）。
pub fn parse_pm_path(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim_end_matches('\r');
            line.strip_prefix("package:").map(|p| p.trim().to_string())
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// 从 dumpsys 文本提取 `key=value` 形式的字段。
///
/// 真机采样存在同行多字段形态（`versionCode=26 minSdk=23 targetSdk=34`），
/// 故按键名在行内搜索而非要求行首；值按空白截断。
/// 为避免 `minSdk` 误匹配 `xxxminSdk=`，要求键名前是行首或空白。
fn dumpsys_field(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let mut search_from = 0;
        while let Some(offset) = trimmed[search_from..].find(key) {
            let start = search_from + offset;
            let end = start + key.len();
            // 键名前必须是行首或空白（防止子串误匹配）
            let boundary_ok = start == 0
                || trimmed.as_bytes()[start - 1] == b' ';
            if boundary_ok && trimmed[end..].starts_with('=') {
                let value = trimmed[end + 1..].split_whitespace().next().unwrap_or("");
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
            search_from = end.max(start + 1);
        }
    }
    None
}

/// 提取含空格的完整值字段（firstInstallTime=2026-12-08 15:13:56），同样支持行内搜索。
fn dumpsys_field_full(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(offset) = trimmed.find(key) else { continue };
        let boundary_ok = offset == 0 || trimmed.as_bytes()[offset - 1] == b' ';
        let end = offset + key.len();
        if boundary_ok && trimmed[end..].starts_with('=') {
            let value = trimmed[end + 1..].trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// 提取 `Package [<名>]` 行的包名（dumpsys package 输出首段标题行）。
fn dumpsys_package_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Package [") {
            if let Some((name, _)) = rest.split_once(']') {
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

/// 解析 `pkgFlags=[ ... ]` / `privateFlags=[ ... ]` 方括号列表。
fn dumpsys_flag_list(text: &str, key: &str) -> Vec<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            // 形如 "=[ A B C ]"：先去掉等号与前导空白，再取方括号内内容
            let rest = rest.trim_start_matches('=').trim_start();
            if let Some(inner) = rest.strip_prefix('[') {
                let inner = inner.strip_suffix(']').unwrap_or(inner);
                return inner.split_whitespace().map(|s| s.to_string()).collect();
            }
        }
    }
    Vec::new()
}

/// 解析权限段。
///
/// dumpsys package 的权限输出分三段（真机采样）：
/// - `requested permissions:` 下每行缩进的权限名；
/// - `install permissions:` / `runtime permissions:` 下每行
///   `权限名: granted=true[, flags=[...]]`。
/// 返回 (requested 列表, granted 状态列表)。granted 合并 install+runtime 两段，
/// 同名权限以后出现者为准（runtime 状态更贴近用户感知）。
pub fn parse_dumpsys_permissions(
    text: &str,
) -> (Vec<String>, Vec<(String, bool)>) {
    #[derive(PartialEq)]
    enum Section {
        None,
        Requested,
        Granted,
    }
    let mut section = Section::None;
    let mut requested = Vec::new();
    let mut granted: Vec<(String, bool)> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim_end_matches('\r');
        let content = trimmed.trim();
        if content.is_empty() {
            continue;
        }
        // 段标题行（以 ':' 结尾且不含空格分隔的 granted=）
        if content == "requested permissions:" {
            section = Section::Requested;
            continue;
        }
        if content == "install permissions:" || content == "runtime permissions:" {
            section = Section::Granted;
            continue;
        }
        match section {
            Section::Requested => {
                // 权限名行：android.permission.XXX（无空格无冒号）
                if !content.contains(' ') && !content.contains(':') && content.contains('.') {
                    requested.push(content.to_string());
                } else {
                    section = Section::None; // 段结束（遇到其他内容行）
                }
            }
            Section::Granted => {
                // 权限名: granted=true|false[, flags=[...]]
                if let Some((name, rest)) = content.split_once(": granted=") {
                    let value = rest.split(',').next().unwrap_or("");
                    let is_granted = value.trim() == "true";
                    if let Some(pos) = granted.iter().position(|(n, _)| n == name) {
                        granted[pos] = (name.to_string(), is_granted);
                    } else {
                        granted.push((name.to_string(), is_granted));
                    }
                } else {
                    section = Section::None;
                }
            }
            Section::None => {}
        }
    }
    (requested, granted)
}

/// 解析 `cmd package resolve-activity --brief -c LAUNCHER <包名>` 输出，
/// 取出 LAUNCHER 入口组件名（形如 `包名/Activity`）。
///
/// --brief 输出真机采样：首行是 `priority=... match=...` 摘要（不含 `/`），
/// 次行才是组件名。取首个含 `/` 的行即为组件；无入口时返回 None。
pub fn parse_launcher_component(output: &str) -> Option<String> {
    output
        .lines()
        .map(|line| line.trim().trim_end_matches('\r'))
        .find(|line| line.contains('/') && line.contains('.'))
        .map(|s| s.to_string())
}

/// 当前前台应用信息（返工 R5：应用管理页展示「当前前台 Activity」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundApp {
    /// 包名（组件名 `/` 前段）
    pub package: String,
    /// 组件全名（`包名/Activity`；Activity 可能是相对类名 `.Xxx`）
    pub component: String,
    /// Activity 类名（相对类名已展开为全名）
    pub activity: String,
}

/// 解析 `dumpsys activity activities`（设备端已 grep 过滤）输出，提取前台 Activity。
///
/// 真机采样（Android 11 rk3568 两台一致）：
/// ```text
/// mResumedActivity: ActivityRecord{3c4f5ae u0 com.itc.medicalcare/com.itc.nurse_auxiliary_terminal.ui.main.AuxMainActivity t2543}
///   mFocusedApp=ActivityRecord{... 同形态}
/// ```
/// 优先取 mResumedActivity（前台可见），缺失时回退 mFocusedApp（窗口焦点）；
/// 组件串在 `ActivityRecord{...}` 内，按空白切分后取含 `/` 的段。
pub fn parse_foreground_activity(output: &str) -> Option<ForegroundApp> {
    let pick = |marker: &str| -> Option<String> {
        output
            .lines()
            .map(|line| line.trim().trim_end_matches('\r'))
            .find(|line| line.contains(marker))?
            .split("ActivityRecord{")
            .nth(1)?
            .split_whitespace()
            .find(|tok| tok.contains('/'))
            .map(|s| s.to_string())
    };
    let component = pick("mResumedActivity").or_else(|| pick("mFocusedApp"))?;
    let (package, activity_rel) = component.split_once('/')?;
    if package.is_empty() {
        return None;
    }
    // 相对类名（.MainActivity / MainActivity）展开为全名
    let activity = if activity_rel.starts_with('.') {
        format!("{package}{activity_rel}")
    } else if !activity_rel.contains('.') {
        format!("{package}.{activity_rel}")
    } else {
        activity_rel.to_string()
    };
    Some(ForegroundApp {
        package: package.to_string(),
        component,
        activity,
    })
}

/// 解析 `dumpsys package <名>` + `pm path` 输出为 AppDetail。
pub fn parse_dumpsys_package(dumpsys_text: &str, apk_paths: Vec<String>) -> AppDetail {
    let (requested_permissions, granted) = parse_dumpsys_permissions(dumpsys_text);

    let version_code = dumpsys_field(dumpsys_text, "versionCode").and_then(|v| v.parse().ok());
    let uid = dumpsys_field(dumpsys_text, "userId").and_then(|v| v.parse().ok());
    let min_sdk = dumpsys_field(dumpsys_text, "minSdk").and_then(|v| v.parse().ok());
    let target_sdk = dumpsys_field(dumpsys_text, "targetSdk").and_then(|v| v.parse().ok());

    AppDetail {
        package: dumpsys_package_name(dumpsys_text).unwrap_or_default(),
        version_name: dumpsys_field(dumpsys_text, "versionName"),
        version_code,
        min_sdk,
        target_sdk,
        uid,
        code_path: dumpsys_field(dumpsys_text, "codePath"),
        data_dir: dumpsys_field(dumpsys_text, "dataDir"),
        // primaryCpuAbi=null（无原生库应用，真机实测存在）归一为 None
        abi: dumpsys_field(dumpsys_text, "primaryCpuAbi").filter(|v| v != "null"),
        // 时间值含空格（"2026-12-08 15:13:56"），必须整行取值
        first_install_time: dumpsys_field_full(dumpsys_text, "firstInstallTime"),
        last_update_time: dumpsys_field_full(dumpsys_text, "lastUpdateTime"),
        flags: dumpsys_flag_list(dumpsys_text, "pkgFlags"),
        apk_paths,
        requested_permissions,
        granted,
    }
}

/// 缩短 Android 应用路径中的 base64 随机段以便阅读（整改 #5）。
///
/// Android 11+ 的安装路径形如
/// `/data/app/~~XRJQeeV6oRXk07LXVeby2w==/com.x-cXpB2zG35fTcLh_O1DXaNg==`，
/// 其中 `~~…==` 与 `包名-…==` 的随机段对用户无信息量且很长。
/// 本函数把超过 12 字符的 base64 风格随机段缩为「前4…后4」，
/// 只用于**显示**；复制/导出仍用原始值（不修改原始数据，约束 3.3-4）。
pub fn humanize_apk_path(path: &str) -> String {
    path.split('/')
        .map(shorten_base64_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// 段内缩短：识别 base64 随机串并缩为「前4…后4」。
///
/// Android 11+ 路径段的两种随机串形态（真机采样）：
/// 1. `~~XRJQeeV6oRXk07LXVeby2w==`（`~~` 前缀 + 随机串，目录段）；
/// 2. `com.itc.visitationsystem-cXpB2zG35fTcLh_O1DXaNg==`（包名-随机串，APK 目录段）。
///
/// 注意 base64 用 URL-safe 字符集（`A-Za-z0-9_-`），随机串**内部**可能含
/// `-`/`_`，不能用 rfind('-') 定位分隔符。改用结构性特征：
/// - 随机串以 `=` padding 结尾；包名段含 `.`，随机串不含 `.`；
/// - 形态 1 用 `~~` 前缀识别；形态 2 从最后一个 `.` 之后找第一个 `-`
///   作为包名与随机串的分隔（包名各段不含 `-`，安全）。
fn shorten_base64_segment(segment: &str) -> String {
    // 仅处理以 base64 padding '=' 结尾的段（随机串特征）
    if !segment.ends_with('=') {
        return segment.to_string();
    }
    // 形态 1：~~<随机串>==
    if let Some(rest) = segment.strip_prefix("~~") {
        return format!("~~{}", shorten_random(rest));
    }
    // 形态 2：<包名>-<随机串>==（包名含 '.'）
    if let Some(last_dot) = segment.rfind('.') {
        if let Some(sep_off) = segment[last_dot..].find('-') {
            let sep_idx = last_dot + sep_off;
            let (pkg_part, dash_and_random) = segment.split_at(sep_idx);
            let random = &dash_and_random[1..]; // 去掉分隔 '-'
            return format!("{pkg_part}-{}", shorten_random(random));
        }
    }
    // 兜底：整段当随机串处理
    shorten_random(segment)
}

/// 把 base64 随机串缩为「前4…后4」（长度 <= 12 时原样返回，避免过度截断）。
fn shorten_random(random: &str) -> String {
    let chars: Vec<char> = random.chars().collect();
    if chars.len() <= 12 {
        return random.to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PM_LIST_SAMPLE: &str = "package:com.google.android.gms versionCode:19530042 uid:10088\r\n\
         package:com.itc.visitationsystem versionCode:26 uid:1000\r\n\
         package:li.songe.gkd versionCode:102 uid:10089\r\n";

    #[test]
    fn 解析包列表含版本与uid() {
        let packages = parse_pm_list_packages(PM_LIST_SAMPLE, false);
        assert_eq!(packages.len(), 3);
        assert_eq!(packages[0].package, "com.google.android.gms");
        assert_eq!(packages[0].version_code, Some(19530042));
        assert_eq!(packages[0].uid, Some(10088));
        assert!(!packages[0].is_system);
        assert_eq!(packages[1].package, "com.itc.visitationsystem");
        assert_eq!(packages[2].uid, Some(10089));
    }

    #[test]
    fn 解析包列表无可选段() {
        let packages = parse_pm_list_packages("package:com.a\r\npackage:com.b\n", true);
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].version_code, None);
        assert_eq!(packages[0].uid, None);
        assert!(packages[0].is_system);
    }

    #[test]
    fn 解析包列表跳过非法行() {
        let packages = parse_pm_list_packages("garbage\npackage:\npackage:com.ok uid:5\n", false);
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].package, "com.ok");
    }

    #[test]
    fn 解析ps应用pid表() {
        let ps = "USER           PID  PPID     VSZ    RSS WCHAN            ADDR S NAME\n\
                  root             1     0   12345   1234 0                   0 S init\n\
                  system        6890   260 32464672 105060 do_epoll_wait      0 S com.itc.visitationsystem.debug\n\
                  system       29662   260 33121772 311211 do_epoll_wait      0 S com.itc.visitationsystem\n";
        let map = parse_ps_app_pids(ps);
        assert_eq!(map.get("com.itc.visitationsystem.debug"), Some(&6890));
        assert_eq!(map.get("com.itc.visitationsystem"), Some(&29662));
        assert_eq!(map.get("init"), Some(&1));
    }

    #[test]
    fn 解析pm路径含split() {
        let single = "package:/data/app/~~abc==/com.x-def==/base.apk\r\n";
        assert_eq!(parse_pm_path(single), vec!["/data/app/~~abc==/com.x-def==/base.apk"]);
        let split = "package:/data/app/x/base.apk\npackage:/data/app/x/split_config.arm64_v8a.apk\npackage:/data/app/x/split_config.zh.apk\n";
        let paths = parse_pm_path(split);
        assert_eq!(paths.len(), 3);
        assert!(paths[1].contains("split_config"));
    }

    const DUMPSYS_SAMPLE: &str = "\
Packages:
  Package [com.itc.visitationsystem] (a1b2c3):
    userId=1000
    codePath=/data/app/~~XRJ==/com.itc.visitationsystem-cXp==
    primaryCpuAbi=arm64-v8a
    versionCode=26 minSdk=23 targetSdk=34
    versionName=3.0.4
    dataDir=/data/user/0/com.itc.visitationsystem
    firstInstallTime=2026-12-08 15:13:56
    lastUpdateTime=2026-12-14 10:51:17
    pkgFlags=[ DEBUGGABLE HAS_CODE ALLOW_CLEAR_USER_DATA TEST_ONLY ALLOW_BACKUP LARGE_HEAP ]
    requested permissions:
      android.permission.SYSTEM_ALERT_WINDOW
      android.permission.INTERNET
    install permissions:
      android.permission.WRITE_SETTINGS: granted=true
      android.permission.FOREGROUND_SERVICE: granted=true
    runtime permissions:
      android.permission.POST_NOTIFICATIONS: granted=true, flags=[ SYSTEM_FIXED|GRANTED_BY_DEFAULT]
      android.permission.ACCESS_FINE_LOCATION: granted=false, flags=[ RESTRICTION_SYSTEM_EXEMPT]
";

    #[test]
    fn 解析dumpsys详情() {
        let detail = parse_dumpsys_package(
            DUMPSYS_SAMPLE,
            vec!["/data/app/x/base.apk".to_string()],
        );
        assert_eq!(detail.package, "com.itc.visitationsystem");
        assert_eq!(detail.version_name.as_deref(), Some("3.0.4"));
        assert_eq!(detail.version_code, Some(26));
        assert_eq!(detail.min_sdk, Some(23));
        assert_eq!(detail.target_sdk, Some(34));
        assert_eq!(detail.uid, Some(1000));
        assert_eq!(detail.abi.as_deref(), Some("arm64-v8a"));
        assert!(detail.code_path.as_deref().unwrap().contains("com.itc.visitationsystem"));
        assert_eq!(
            detail.first_install_time.as_deref(),
            Some("2026-12-08 15:13:56")
        );
        assert_eq!(
            detail.last_update_time.as_deref(),
            Some("2026-12-14 10:51:17")
        );
        assert!(detail.is_debuggable());
        assert!(!detail.is_split());
    }

    #[test]
    fn 解析dumpsys权限三段() {
        let detail = parse_dumpsys_package(DUMPSYS_SAMPLE, vec![]);
        assert_eq!(detail.requested_permissions.len(), 2);
        assert_eq!(
            detail.requested_permissions[0],
            "android.permission.SYSTEM_ALERT_WINDOW"
        );
        // install(2) + runtime(2) 合并
        assert_eq!(detail.granted.len(), 4);
        let find = |name: &str| {
            detail
                .granted
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, g)| *g)
        };
        assert_eq!(
            find("android.permission.WRITE_SETTINGS"),
            Some(true)
        );
        assert_eq!(
            find("android.permission.ACCESS_FINE_LOCATION"),
            Some(false)
        );
    }

    #[test]
    fn dumpsys空输出防御() {
        let detail = parse_dumpsys_package("", vec![]);
        assert_eq!(detail.package, "");
        assert!(detail.version_name.is_none());
        assert!(!detail.is_debuggable());
    }

    #[test]
    fn 解析launcher入口组件() {
        // --brief 真机输出：首行摘要（无 '/'），次行组件名
        let output = "priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false\n\
                      com.itc.visitationsystem/com.itc.basemodelforui.mainPage.BaseMainActivity\n";
        assert_eq!(
            parse_launcher_component(output).as_deref(),
            Some("com.itc.visitationsystem/com.itc.basemodelforui.mainPage.BaseMainActivity")
        );
        // 带 \r\n（Windows adb）
        let crlf = "priority=0 match=0x0\r\ncom.x/com.x.Main\r\n";
        assert_eq!(parse_launcher_component(crlf).as_deref(), Some("com.x/com.x.Main"));
        // 无 LAUNCHER 入口：只有摘要行
        assert_eq!(parse_launcher_component("priority=0 match=0x0\n"), None);
        assert_eq!(parse_launcher_component(""), None);
    }

    #[test]
    fn 解析前台activity_真机形态() {
        // 真机采样（172.16.14.9 / .18，Android 11 rk3568，grep 过滤后形态）
        let output = "mResumedActivity: ActivityRecord{3c4f5ae u0 com.itc.medicalcare/com.itc.nurse_auxiliary_terminal.ui.main.AuxMainActivity t2543}\r\n\
                      \u{20} mFocusedApp=ActivityRecord{3c4f5ae u0 com.itc.medicalcare/com.itc.nurse_auxiliary_terminal.ui.main.AuxMainActivity t2543}\r\n";
        let fg = parse_foreground_activity(output).expect("应解析出前台应用");
        assert_eq!(fg.package, "com.itc.medicalcare");
        assert_eq!(
            fg.component,
            "com.itc.medicalcare/com.itc.nurse_auxiliary_terminal.ui.main.AuxMainActivity"
        );
        assert_eq!(
            fg.activity,
            "com.itc.nurse_auxiliary_terminal.ui.main.AuxMainActivity"
        );
    }

    #[test]
    fn 解析前台activity_回退与相对类名() {
        // 只有 mFocusedApp（无 mResumedActivity）：回退取焦点应用
        let only_focused = "  mFocusedApp=ActivityRecord{91478a9 u0 com.pkg/.Main t3631}";
        let fg = parse_foreground_activity(only_focused).expect("应回退 mFocusedApp");
        assert_eq!(fg.package, "com.pkg");
        // 相对类名 .Main 展开为全名
        assert_eq!(fg.activity, "com.pkg.Main");

        // 裸类名（无点）也展开
        let bare = "mResumedActivity: ActivityRecord{1 u0 com.x/Main t1}";
        let fg2 = parse_foreground_activity(bare).unwrap();
        assert_eq!(fg2.activity, "com.x.Main");

        // 无标记行 / 无组件段 / 空输出 → None
        assert_eq!(parse_foreground_activity("garbage\n"), None);
        assert_eq!(parse_foreground_activity("mResumedActivity: nothing\n"), None);
        assert_eq!(parse_foreground_activity(""), None);
    }

    #[test]
    fn primaryCpuAbi为null时归一() {
        let text = "    primaryCpuAbi=null\n    versionName=1.0\n";
        let detail = parse_dumpsys_package(text, vec![]);
        assert_eq!(detail.abi, None);
        assert_eq!(detail.version_name.as_deref(), Some("1.0"));
    }

    #[test]
    fn 安装路径随机段缩短() {
        // Android 11+ 真实形态（真机采样）
        let path = "/data/app/~~XRJQeeV6oRXk07LXVeby2w==/com.itc.visitationsystem-cXpB2zG35fTcLh_O1DXaNg==";
        let short = humanize_apk_path(path);
        // 随机段被缩短，但保留包名与目录结构
        assert!(short.contains("/data/app/"));
        assert!(short.contains("com.itc.visitationsystem"));
        assert!(short.contains('…'));
        assert!(short.len() < path.len());
        // 随机串内部含 '-'（URL-safe base64 字符集）也要正确缩短——
        // 这是第一版 rfind('-') 实现的 bug 回归用例（真机形态 CQ02zgeIMOT3sGhk9R9-CW==）
        let inner_dash = "/data/app/~~CQ02zgeIMOT3sGhk9R9-CW==/com.itc.visitationsystem-uf22Tu7ayN4vPgCyJCcaCA==";
        let short2 = humanize_apk_path(inner_dash);
        assert_eq!(
            short2,
            "/data/app/~~CQ02…CW==/com.itc.visitationsystem-uf22…CA=="
        );
        // 短随机段（<=12 字符）不缩短
        assert_eq!(
            humanize_apk_path("/system/app/Basic/Basic.apk"),
            "/system/app/Basic/Basic.apk"
        );
        // 无随机段路径原样返回
        assert_eq!(
            humanize_apk_path("/odm/bundled/GoogleShop/GoogleShop.apk"),
            "/odm/bundled/GoogleShop/GoogleShop.apk"
        );
        // 精确验证形态 1：~~ 前缀随机串（前4…后4）
        assert_eq!(
            humanize_apk_path("/data/app/~~XRJQeeV6oRXk07LXVeby2w==/x"),
            "/data/app/~~XRJQ…2w==/x"
        );
    }
}
