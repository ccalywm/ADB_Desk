// 应用配置：TOML 文件持久化（主题、窗口布局、ADB 路径、设备别名等）。
// 位置：Windows %APPDATA%\adb-desk\config\config.toml；
// macOS ~/Library/Application Support/adb-desk/config/config.toml。
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 主题模式选择。System 表示跟随系统外观（当前实现回退到浅色，见 KNOWN_ISSUES）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeModeChoice {
    #[default]
    System,
    Light,
    Dark,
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

/// Logcat 视图列显示设置（第四阶段返工：用户可自定义时间格式与各列开关）。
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
}

impl Default for LogcatViewConfig {
    fn default() -> Self {
        Self {
            time_format: crate::domain::log::LogcatTimeFormat::default(),
            show_pid: true,
            show_tid: false,
            show_level: true,
            show_tag: true,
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

/// scrcpy 投屏参数（第八阶段）：分辨率/码率/帧率/只读/同时录屏。
/// None/False = 使用 scrcpy 默认值；参数变更即持久化（低频写盘，D-009）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    /// 同时录屏（scrcpy 原生 -r，投屏+录制同进程；落地 export_dir）
    pub record: bool,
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
            export_dir: None,
            logcat_buffer_capacity: default_logcat_buffer_capacity(),
            logcat_view: LogcatViewConfig::default(),
            terminal: TerminalConfig::default(),
            device_info: DeviceInfoConfig::default(),
            scrcpy_path: None,
            scrcpy: ScrcpyConfig::default(),
            network_monitor: NetworkMonitorConfig::default(),
            devices: HashMap::new(),
        }
    }
}

impl AppConfig {
    /// 配置文件完整路径；无法确定用户目录时返回 None（此时仅内存态运行）。
    pub fn config_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "adb-desk")
            .map(|dirs| dirs.config_dir().join("config.toml"))
    }

    /// 加载配置。文件不存在或解析失败时返回默认值，解析失败会输出中文警告，
    /// 但不会阻止应用启动。
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            tracing::warn!("无法确定用户配置目录，本次以默认配置运行（不会持久化）");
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
