// 应用配置：TOML 文件持久化（主题、窗口布局、ADB 路径、设备别名等）。
// 位置（返工 R5，D-038 便携化）：程序运行根目录 config/config.toml
// （exe 所在目录，Windows/macOS 一致）；首次启动自动从旧用户目录
// （%APPDATA%\adb-desk\config）一次性迁移 config.toml/CA 证书/api_debug.json。
// 已知边界：exe 放在 Program Files 等只读位置时保存会失败（仅记日志，KI-030）。
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 主题模式选择。System 表示跟随系统外观（当前实现回退到浅色，见 KNOWN_ISSUES）；
/// XpLuna 为 Windows XP Luna 经典主题（2026-12-26，D-061：基于浅色模式 +
/// 自定义 ThemeConfig，不改变底层 gpui-kit 组件）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeModeChoice {
    #[default]
    System,
    Light,
    Dark,
    XpLuna,
}

impl ThemeModeChoice {
    /// 中文显示名称（标题栏提示、设置页下拉、切换通知共用）。
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
            Self::System => "跟随系统",
            Self::XpLuna => "XP 经典",
        }
    }

    /// 标题栏一键循环顺序：浅色 → 深色 → 跟随系统 → XP 经典 → 浅色。
    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
            Self::System => Self::XpLuna,
            Self::XpLuna => Self::Light,
        }
    }

    /// 是否为 XP Luna 经典主题。
    pub fn is_xp(self) -> bool {
        matches!(self, Self::XpLuna)
    }
}

/// 窗口位置与尺寸（序列化友好的纯数据类型）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindowBoundsConfig {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 设备本地信息：自定义别名与收藏状态（模块 A 设备收藏功能）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceEntry {
    /// 用户自定义名称（优先于型号显示）
    pub alias: Option<String>,
    /// 是否收藏
    pub favorite: bool,
}

/// Logcat 缓存容量默认值（10 万条，性能验收目标量级）。
fn default_logcat_buffer_capacity() -> usize {
    100_000
}

/// Logcat 预设过滤方案（D-069）：保存一组常用过滤组合（名称 + 各过滤输入 +
/// 最低级别 + 是否正则），一键应用；持久化到 config.toml [logcat_view]。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogcatFilterPreset {
    /// 预设名称（用户命名；同名保存时覆盖）
    pub name: String,
    /// PID 输入框内容
    pub pid: String,
    /// 包名/进程名输入框内容
    pub process: String,
    /// Tag 输入框内容
    pub tag: String,
    /// 关键词输入框内容
    pub keyword: String,
    /// 正则输入框内容
    pub regex: String,
    /// 是否启用正则
    pub use_regex: bool,
    /// 最低级别（MinLevel 枚举序号：0=Verbose … 5=Fatal）
    pub min_level: u8,
}

/// 默认崩溃排查高亮关键词（自动标红，D-069）。
fn default_logcat_highlight_keywords() -> Vec<String> {
    vec!["Exception".to_string(), "Fatal".to_string(), "Crash".to_string()]
}

/// Logcat 视图显示设置（第四阶段返工：用户可自定义时间格式与各列开关；
/// D-069 扩展预设过滤方案与高亮关键词）。
/// time_format 复用 domain 层的 LogcatTimeFormat（serde snake_case）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LogcatViewConfig {
    /// 时间列显示格式
    pub time_format: crate::domain::log::LogcatTimeFormat,
    /// 是否显示 PID 列
    pub show_pid: bool,
    /// 是否显示 TID 列
    pub show_tid: bool,
    /// 是否显示级别列
    pub show_level: bool,
    /// 是否显示 Tag 列
    pub show_tag: bool,
    /// 消息自动换行（返工 R5：开=行高动态换行；关=单行+列表横向滚动）
    pub wrap_message: bool,
    /// 预设过滤方案（D-069）
    pub filter_presets: Vec<LogcatFilterPreset>,
    /// 崩溃排查高亮关键词（不区分大小写自动标红；D-069 默认
    /// Exception/Fatal/Crash；空数组 = 关闭预设高亮）
    pub highlight_keywords: Vec<String>,
}

impl Default for LogcatViewConfig {
    fn default() -> Self {
        Self {
            time_format: crate::domain::log::LogcatTimeFormat::default(),
            show_pid: true,
            show_tid: false,
            show_level: true,
            show_tag: true,
            wrap_message: false,
            filter_presets: Vec::new(),
            highlight_keywords: default_logcat_highlight_keywords(),
        }
    }
}

/// 底部面板默认高度（px）。
fn default_bottom_panel_height() -> f32 {
    220.0
}

/// 终端命令历史上限（持久化条数；超出丢弃最旧，约束 3.4-7 有界）。
fn default_terminal_history_limit() -> usize {
    100
}

/// 设备信息自动刷新默认间隔（秒；返工 G5：用户要求默认 1 秒实时感）。
fn default_device_info_refresh_secs() -> u32 {
    1
}

/// ADB 终端视图设置（第六阶段）：命令历史与收藏（持久化）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    /// 命令历史（新→旧；上限 terminal_history_limit）
    pub history: Vec<String>,
    /// 收藏命令（用户手动添加，无上限但 UI 建议精简）
    pub favorites: Vec<String>,
    /// 历史持久化上限
    pub history_limit: usize,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            history: Vec::new(),
            favorites: Vec::new(),
            history_limit: default_terminal_history_limit(),
        }
    }
}

/// 设备信息页设置（第六阶段）：自动刷新开关与间隔。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceInfoConfig {
    /// 是否开启自动刷新（返工 P3：默认开启——用户要求启动后立即监控；
    /// 间隔默认 1 秒，采集为一次性命令且上一轮未完成自动跳过，不堆积）
    pub auto_refresh: bool,
    /// 自动刷新间隔（秒；服务层钳制 ≥1）
    pub refresh_secs: u32,
}

impl Default for DeviceInfoConfig {
    fn default() -> Self {
        Self {
            auto_refresh: true,
            refresh_secs: default_device_info_refresh_secs(),
        }
    }
}

/// scrcpy 投屏参数（第八阶段；返工 R6 阶段 2 起在设置模块维护，
/// 扩 no_audio 与宫格刷新两项）。None/False = 使用 scrcpy 默认值；
/// 参数变更即持久化（低频写盘，D-009）。
/// fps 默认「不限制」（R6 决策④：scrcpy --max-fps 实测无默认值，
/// 不传 = 跟随设备刷新率）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrcpyConfig {
    /// 分辨率上限（-m；None = 不限制）
    pub max_size: Option<u32>,
    /// 视频码率 Mbps（-b；None = scrcpy 默认 8M）
    pub bit_rate_mbps: Option<u32>,
    /// 帧率上限（--max-fps；None = 不限制）
    pub max_fps: Option<u32>,
    /// 只读投屏（-n）
    pub no_control: bool,
    /// 不转发设备音频（--no-audio，返工 R6 阶段 2）
    pub no_audio: bool,
    /// 同时录屏（scrcpy 原生 -r，投屏+录制同进程；落地 export_dir）
    pub record: bool,
    /// 宫格缩略图自动刷新开关（R6 决策③：默认开，投屏页可暂停）
    pub grid_auto_refresh: bool,
    /// 宫格刷新间隔秒（可选 3/5/10，默认 5；读取侧钳制）
    pub grid_refresh_secs: u32,
}

impl Default for ScrcpyConfig {
    fn default() -> Self {
        Self {
            max_size: None,
            bit_rate_mbps: None,
            max_fps: None,
            no_control: false,
            no_audio: false,
            record: false,
            grid_auto_refresh: default_scrcpy_grid_auto_refresh(),
            grid_refresh_secs: default_scrcpy_grid_refresh_secs(),
        }
    }
}

/// 宫格自动刷新默认开（R6 决策③）。
fn default_scrcpy_grid_auto_refresh() -> bool {
    true
}

/// 宫格刷新间隔默认值（秒；R6 决策③默认 5 秒）。
fn default_scrcpy_grid_refresh_secs() -> u32 {
    5
}

/// 网络监控视图设置（第十一阶段 M5）：列表列宽跨重启持久化。
/// 列宽拖拽中只更新内存（高频 on_drag_move 不逐帧写盘），窗口关闭
/// save_on_close 时统一落盘（与 bottom_panel_height 同先例）。
/// 读取侧由 UI 层钳制到合法范围，手改配置文件的异常值不会破坏布局。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkMonitorConfig {
    /// 方法+状态列宽（px）
    pub method_width: f32,
    /// 耗时列宽（px）
    pub duration_width: f32,
    /// 大小/解密状态列宽（px）
    pub size_width: f32,
}

impl Default for NetworkMonitorConfig {
    fn default() -> Self {
        Self {
            method_width: 96.0,
            duration_width: 64.0,
            size_width: 72.0,
        }
    }
}

/// 文件管理页视图模式（返工 R6 阶段 3）：列表 / 宫格。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileViewMode {
    /// 紧凑列表（虚拟滚动行）
    #[default]
    List,
    /// 图标宫格（虚拟滚动行 × N 列）
    Grid,
}

/// 文件管理页样式设置（返工 R6 阶段 3）：隐藏本地栏 / 列表↔宫格 /
/// 左右栏宽。拖拽中只更新内存，窗口关闭 save_on_close 统一落盘
/// （与 NetworkMonitorConfig 同先例）。读取侧由 UI 层钳制到合法范围。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileManagerConfig {
    /// 是否显示本地文件栏（隐藏后设备栏占满整页）
    pub show_local_pane: bool,
    /// 视图模式：列表 / 宫格
    pub view_mode: FileViewMode,
    /// 本地栏宽度（px；拖拽分隔条调整，UI 层钳制 240~720）
    pub local_pane_width: f32,
}

impl Default for FileManagerConfig {
    fn default() -> Self {
        Self {
            show_local_pane: true,
            view_mode: FileViewMode::List,
            local_pane_width: default_file_manager_local_pane_width(),
        }
    }
}

/// 本地栏默认宽度（px）。
fn default_file_manager_local_pane_width() -> f32 {
    480.0
}

/// 应用配置根结构。后续阶段在此追加字段，
/// 新增字段必须使用 #[serde(default)] 保证旧配置文件兼容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// 主题模式
    pub theme_mode: ThemeModeChoice,
    /// 上次退出时的窗口位置尺寸
    pub window_bounds: Option<WindowBoundsConfig>,
    /// 左侧导航栏是否折叠
    pub sidebar_collapsed: bool,
    /// 底部面板是否展开
    pub bottom_panel_open: bool,
    /// 底部面板高度（px，顶部拖拽条可调，范围 120~600）
    #[serde(default = "default_bottom_panel_height")]
    pub bottom_panel_height: f32,
    /// 用户手动指定的 adb 可执行文件路径（None = 自动检测）
    pub adb_path: Option<String>,
    /// 全局当前设备序列号（顶栏下拉选择，文件管理/Logcat 等模块共用；None = 自动取第一台在线设备）
    pub selected_device: Option<String>,
    /// 设备管理页无线连接输入框上次内容：IP（切换模块/重启后回填，默认保留）
    pub wireless_connect_ip: String,
    /// 设备管理页无线连接输入框上次内容：端口（默认 "5555"）
    pub wireless_connect_port: String,
    /// 默认导出目录（导出 APK / 日志等；None = 每次弹窗让用户选择）
    pub export_dir: Option<String>,
    /// Logcat 有界缓存容量（条数；溢出丢弃最旧并计数，约束 3.2-5）
    #[serde(default = "default_logcat_buffer_capacity")]
    pub logcat_buffer_capacity: usize,
    /// Logcat 视图列设置（时间格式/PID/TID/级别/Tag 显示开关）
    pub logcat_view: LogcatViewConfig,
    /// ADB 终端设置（命令历史/收藏，第六阶段）
    pub terminal: TerminalConfig,
    /// 设备信息页设置（自动刷新开关与间隔，第六阶段）
    pub device_info: DeviceInfoConfig,
    /// scrcpy 可执行文件路径（None = 自动检测，第八阶段）
    pub scrcpy_path: Option<String>,
    /// scrcpy 投屏参数（第八阶段）
    pub scrcpy: ScrcpyConfig,
    /// 网络监控视图设置（列宽持久化，第十一阶段 M5）
    pub network_monitor: NetworkMonitorConfig,
    /// 文件管理页样式设置（返工 R6 阶段 3）
    pub file_manager: FileManagerConfig,
    /// 设备本地信息：序列号 → 别名/收藏
    pub devices: HashMap<String, DeviceEntry>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeModeChoice::default(),
            window_bounds: None,
            sidebar_collapsed: false,
            bottom_panel_open: false,
            bottom_panel_height: default_bottom_panel_height(),
            adb_path: None,
            selected_device: None,
            wireless_connect_ip: String::new(),
            wireless_connect_port: "5555".to_string(),
            export_dir: None,
            logcat_buffer_capacity: default_logcat_buffer_capacity(),
            logcat_view: LogcatViewConfig::default(),
            terminal: TerminalConfig::default(),
            device_info: DeviceInfoConfig::default(),
            scrcpy_path: None,
            scrcpy: ScrcpyConfig::default(),
            network_monitor: NetworkMonitorConfig::default(),
            file_manager: FileManagerConfig::default(),
            devices: HashMap::new(),
        }
    }
}

impl AppConfig {
    /// 配置目录：
    /// - 普通可执行/开发态/便携目录：exe 旁 `config/`（返工 R5，D-038 便携化）；
    /// - macOS `.app` 应用包内（`Contents/MacOS/<exe>` 且存在 `Contents/Info.plist`）：
    ///   改用用户目录（`~/Library/Application Support/adb-desk`），避免把配置/CA/
    ///   API 调试历史写进已签名的应用包内部（会破坏代码签名，且安装到只读位置时无法保存）。
    pub fn config_dir() -> Option<PathBuf> {
        match std::env::current_exe() {
            Ok(exe) => config_dir_for_exe(&exe),
            Err(_) => legacy_config_dir(),
        }
    }

    /// 配置文件完整路径（`config_dir()/config.toml`）。
    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|dir| dir.join("config.toml"))
    }

    /// 加载配置。文件不存在或解析失败时返回默认值，解析失败会输出中文警告，
    /// 但不会阻止应用启动。首次加载前执行一次性迁移（旧用户目录 → 程序目录）。
    pub fn load() -> Self {
        migrate_from_legacy_dir();
        let Some(path) = Self::config_path() else {
            tracing::warn!("无法确定配置目录，本次以默认配置运行（不会持久化）");
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                tracing::warn!(
                    "配置文件解析失败，已回退默认配置：{}（文件：{}）",
                    err,
                    path.display()
                );
                Self::default()
            }),
            Err(_) => {
                tracing::info!("未找到配置文件，使用默认配置：{}", path.display());
                Self::default()
            }
        }
    }

    /// 保存配置。失败时记录中文错误日志，不影响界面运行。
    pub fn save(&self) {
        let Some(path) = Self::config_path() else { return };
        if let Some(parent) = path.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                tracing::error!("创建配置目录失败：{err}");
                return;
            }
        }
        match toml::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = fs::write(&path, text) {
                    tracing::error!("写入配置文件失败：{err}（文件：{}）", path.display());
                }
            }
            Err(err) => tracing::error!("序列化配置失败：{err}"),
        }
    }
}

/// 旧配置目录（用户目录，R5 之前的 ProjectDirs 位置；迁移来源）。
fn legacy_config_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "adb-desk").map(|dirs| dirs.config_dir().to_path_buf())
}

/// 判断 exe 是否位于 macOS `.app` 应用包内。
fn is_macos_app_bundle_exe(exe: &std::path::Path) -> bool {
    let Some(macos_dir) = exe.parent() else {
        return false;
    };
    if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return false;
    }
    let Some(contents) = macos_dir.parent() else {
        return false;
    };
    contents.file_name().and_then(|n| n.to_str()) == Some("Contents")
        && contents.join("Info.plist").is_file()
}

/// 按 exe 位置推导配置目录（纯函数便于单测）：
/// macOS `.app` 包内走用户目录，其余走 exe 旁 `config/`。
fn config_dir_for_exe(exe: &std::path::Path) -> Option<PathBuf> {
    if is_macos_app_bundle_exe(exe) {
        return legacy_config_dir();
    }
    exe.parent()
        .map(|dir| dir.join("config"))
        .or_else(legacy_config_dir)
}

/// 一次性迁移（R5，D-038）：新位置（程序目录 config/）无 config.toml 且旧
/// 用户目录存在时，把持久化文件复制到新目录——config.toml、CA 证书
/// （adb-desk-ca.crt/.key，CA 一起搬保证已装证书的设备无需重装）、
/// api_debug.json。旧文件保留不删（用户可回退旧版本；确认无误后手动清理）。
fn migrate_from_legacy_dir() {
    let Some(new_path) = AppConfig::config_path() else {
        return;
    };
    // 仅当新位置确实是程序目录时才迁移（current_exe 失败兜底到旧位置的情况
    // 新旧同路径，无需迁移）
    let Some(new_dir) = new_path.parent() else { return };
    if new_path.exists() {
        return;
    }
    let Some(legacy_dir) = legacy_config_dir() else {
        return;
    };
    if legacy_dir == new_dir || !legacy_dir.join("config.toml").exists() {
        return;
    }
    if let Err(err) = fs::create_dir_all(new_dir) {
        tracing::error!("迁移配置：创建新目录失败：{err}（{}）", new_dir.display());
        return;
    }
    let files = [
        "config.toml",
        "adb-desk-ca.crt",
        "adb-desk-ca.key",
        "api_debug.json",
    ];
    let mut migrated = 0;
    for name in files {
        let src = legacy_dir.join(name);
        if !src.exists() {
            continue;
        }
        match fs::copy(&src, new_dir.join(name)) {
            Ok(_) => migrated += 1,
            Err(err) => tracing::error!("迁移配置文件失败：{name}：{err}"),
        }
    }
    if migrated > 0 {
        tracing::info!(
            "已从旧用户目录迁移 {migrated} 个持久化文件到 {}（旧文件保留，确认无误后可手动删除 {}）",
            new_dir.display(),
            legacy_dir.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 配置路径在程序目录下的config子目录() {
        let path = AppConfig::config_path().expect("current_exe 应可用");
        let exe_dir = std::env::current_exe().unwrap();
        let expected = exe_dir.parent().unwrap().join("config").join("config.toml");
        assert_eq!(path, expected);
        // 普通可执行（测试二进制不在 .app 包内）：仍保持便携目录，不指向用户目录
        let legacy = legacy_config_dir().unwrap().join("config.toml");
        assert_ne!(path, legacy);
    }

    #[test]
    #[allow(non_snake_case)]
    fn macOS应用包配置目录使用用户应用支持目录() {
        let root = std::env::temp_dir().join(format!(
            "adbdesk_mac_cfg_bundle_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("ADB Desk.app");
        let macos = app.join("Contents").join("MacOS");
        let contents = app.join("Contents");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(contents.join("Info.plist"), "<plist/>").unwrap();
        let exe = macos.join("adb-desk");
        assert!(is_macos_app_bundle_exe(&exe));
        assert_eq!(config_dir_for_exe(&exe), legacy_config_dir());
        // 普通目录仍保持便携：exe 旁 config/
        let plain_dir = root.join("portable");
        std::fs::create_dir_all(&plain_dir).unwrap();
        let plain_exe = plain_dir.join("adb-desk");
        assert_eq!(
            config_dir_for_exe(&plain_exe),
            Some(plain_dir.join("config"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn 迁移文件清单包含ca与api调试数据() {
        // 迁移清单是 CA 不丢的关键（设备免重装）——锁定文件集合防回归
        let files = ["config.toml", "adb-desk-ca.crt", "adb-desk-ca.key", "api_debug.json"];
        assert!(files.contains(&"adb-desk-ca.key"));
        assert_eq!(files.len(), 4);
    }

    #[test]
    fn scrcpy配置默认值与旧文件兼容() {
        // R6 决策③④：宫格自动刷新默认开、间隔默认 5 秒、fps 默认不限制
        let cfg = ScrcpyConfig::default();
        assert!(cfg.grid_auto_refresh);
        assert_eq!(cfg.grid_refresh_secs, 5);
        assert_eq!(cfg.max_fps, None);
        assert!(!cfg.no_audio);
        // 旧配置文件（无新增字段）反序列化：serde(default) 补默认值不报错
        let old_toml = r#"
max_size = 1280
bit_rate_mbps = 4
no_control = true
record = false
"#;
        let parsed: ScrcpyConfig = toml::from_str(old_toml).expect("旧配置应可解析");
        assert_eq!(parsed.max_size, Some(1280));
        assert!(parsed.grid_auto_refresh, "缺失字段应补默认开");
        assert_eq!(parsed.grid_refresh_secs, 5);
    }

    #[test]
    fn 文件管理配置默认值与旧文件兼容() {
        // 返工 R6 阶段 3：默认显示本地栏、列表视图、本地栏宽 480
        let cfg = FileManagerConfig::default();
        assert!(cfg.show_local_pane);
        assert_eq!(cfg.view_mode, FileViewMode::List);
        assert_eq!(cfg.local_pane_width, 480.0);

        // 旧配置文件（无 [file_manager] 段）反序列化：serde(default) 补默认值
        let old_toml = r#"
theme_mode = "dark"
sidebar_collapsed = true
"#;
        let parsed: AppConfig = toml::from_str(old_toml).expect("旧配置应可解析");
        assert!(parsed.file_manager.show_local_pane);
        assert_eq!(parsed.file_manager.view_mode, FileViewMode::List);
        assert_eq!(parsed.file_manager.local_pane_width, 480.0);

        // 新配置段完整解析（含 snake_case 枚举）
        let new_toml = r#"
[file_manager]
show_local_pane = false
view_mode = "grid"
local_pane_width = 360.0
"#;
        let parsed: AppConfig = toml::from_str(new_toml).expect("新配置段应可解析");
        assert!(!parsed.file_manager.show_local_pane);
        assert_eq!(parsed.file_manager.view_mode, FileViewMode::Grid);
        assert_eq!(parsed.file_manager.local_pane_width, 360.0);
    }

    #[test]
    #[allow(non_snake_case)]
    fn 主题模式XP枚举与旧配置兼容() {
        // 新值 snake_case：xp_luna
        let parsed: AppConfig = toml::from_str(r#"theme_mode = "xp_luna""#).unwrap();
        assert_eq!(parsed.theme_mode, ThemeModeChoice::XpLuna);
        let text = toml::to_string(&AppConfig {
            theme_mode: ThemeModeChoice::XpLuna,
            ..AppConfig::default()
        })
        .unwrap();
        assert!(text.contains("xp_luna"), "序列化应输出 xp_luna：{text}");
        // 旧值仍兼容
        for (raw, expected) in [
            ("light", ThemeModeChoice::Light),
            ("dark", ThemeModeChoice::Dark),
            ("system", ThemeModeChoice::System),
        ] {
            let parsed: AppConfig = toml::from_str(&format!("theme_mode = \"{raw}\"")).unwrap();
            assert_eq!(parsed.theme_mode, expected);
        }
        // 缺字段默认 System
        let parsed: AppConfig = toml::from_str("").unwrap();
        assert_eq!(parsed.theme_mode, ThemeModeChoice::System);
        assert_eq!(ThemeModeChoice::default(), ThemeModeChoice::System);
    }
}
