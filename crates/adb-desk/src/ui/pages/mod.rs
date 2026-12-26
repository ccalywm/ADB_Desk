// 模块页面定义与分发。
// 占位页面明确标注"未实现"；已实现页面（第二阶段起：设备管理、设置）渲染真实功能。
//
// 重要约束（KI-011）：页面渲染发生在 Root::render() 的可变借用期间，
// 页面内**禁止**通过 ctx.root.read_with() 反向读取 Root（实体借用冲突会 panic 闪退）。
// 页面所需的 Root 数据一律由 Root::render 组装进 PageContext 快照传入。
use gpui::{AnyElement, App, Entity, SharedString, WeakEntity, Window};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;

use crate::services::device_service::DeviceService;
use crate::ui::root::{AdbInfo, Root};

pub mod about;
pub mod apps;
pub mod api_debug;
pub mod device_discovery;
pub mod device_info;
pub mod devices;
pub mod file_manager;
pub mod logcat;
pub mod network_monitor;
pub mod placeholder;
pub mod quick_actions;
pub mod scrcpy;
pub mod settings;
pub mod terminal;

/// 页面渲染上下文：Root 弱引用（仅事件回调中修改状态用）+ 渲染数据快照。
#[derive(Clone)]
pub struct PageContext {
    pub root: WeakEntity<Root>,
    pub device_service: Entity<DeviceService>,
    /// 设备管理页无线连接 IP/端口输入框（Root 长驻实体：跨模块切换保留内容，
    /// 回车触发连接；用户反馈修正）
    pub devices_ip_input: Entity<InputState>,
    pub devices_port_input: Entity<InputState>,
    /// Root 渲染数据的只读快照（渲染期间禁止 read_with Root，见 KI-011）
    pub snapshot: RootSnapshot,
}

/// Root 状态快照：页面渲染需要的只读数据。
#[derive(Clone)]
pub struct RootSnapshot {
    /// ADB 检测结果（设置页）
    pub adb_info: AdbInfo,
    /// scrcpy 检测结果（设置页，第八阶段）
    pub scrcpy_info: crate::ui::root::ScrcpyInfo,
    /// 配置中手动指定的 adb 路径（设置页输入框回显）
    pub config_adb_path: Option<String>,
    /// 配置中手动指定的 scrcpy 路径（设置页输入框回显）
    pub config_scrcpy_path: Option<String>,
    /// scrcpy 投屏参数（返工 R6 阶段 2：设置页维护）
    pub scrcpy_params: crate::config::ScrcpyConfig,
    /// 后台任务演示状态（设置页）
    pub demo_state: SharedString,
    /// 全局当前设备序列号（顶栏设备下拉显示）
    pub selected_device: Option<String>,
    /// 默认导出目录（设置页回显；None = 未设置，导出时弹窗询问）
    pub export_dir: Option<String>,
    /// 当前外观主题（设置页下拉显示，D-061）
    pub theme_mode: crate::config::ThemeModeChoice,
}

/// 主内容区的模块页面。前 8 项对应左侧导航，Settings 通过工具栏或侧栏底部进入。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModulePage {
    /// 模块 A：ADB 设备管理（第二阶段实现）
    #[default]
    Devices,
    /// 模块 B：文件管理（第三阶段实现）
    FileManager,
    /// 模块 C：Logcat（第四阶段实现）
    Logcat,
    /// 模块 D：应用管理（第五阶段实现）
    Apps,
    /// 模块 E：设备信息（第六阶段实现）
    DeviceInfo,
    /// 模块 F：ADB 终端（第六阶段实现）
    Terminal,
    /// 模块 I：scrcpy 投屏（第八阶段实现；返工 R6 阶段 2 并入截图录屏）
    Scrcpy,
    /// 模块 J：API 调试（第十阶段实现）
    ApiDebug,
    /// 模块 K：网络监控（第十一阶段实现）
    NetworkMonitor,
    /// 模块 L：快捷操作（返工 R5，D-040：设备控制大按钮面板）
    QuickActions,
    /// 模块 M：设备发现与 UDP 救援（第十三阶段，D-042/D-043：ITC 专用 UDP 协议）
    DeviceDiscovery,
    /// 设置页（主题切换 / ADB 路径管理 / 后台任务演示）
    Settings,
    /// 关于页（环境信息复制 / 开源组件与致谢；由侧栏底部「关于」入口进入）
    About,
}

impl ModulePage {
    /// 页面标题（同时用于导航项文字）。
    pub fn title(&self) -> &'static str {
        match self {
            Self::Devices => "设备管理",
            Self::FileManager => "文件管理",
            Self::Logcat => "Logcat",
            Self::Apps => "应用管理",
            Self::DeviceInfo => "设备信息",
            Self::Terminal => "ADB 终端",
            Self::Scrcpy => "scrcpy 投屏",
            Self::ApiDebug => "API 调试",
            Self::NetworkMonitor => "网络监控",
            Self::QuickActions => "快捷操作",
            Self::DeviceDiscovery => "设备发现",
            Self::Settings => "设置",
            Self::About => "关于",
        }
    }

    /// 页面图标。
    pub fn icon(&self) -> IconName {
        match self {
            Self::Devices => IconName::Smartphone,
            Self::FileManager => IconName::Folder,
            Self::Logcat => IconName::ScrollText,
            Self::Apps => IconName::AppWindow,
            Self::DeviceInfo => IconName::Cpu,
            Self::Terminal => IconName::Terminal,
            Self::Scrcpy => IconName::Cast,
            Self::ApiDebug => IconName::Braces,
            Self::NetworkMonitor => IconName::Network,
            Self::QuickActions => IconName::Zap,
            Self::DeviceDiscovery => IconName::Radar,
            Self::Settings => IconName::Settings,
            Self::About => IconName::Info,
        }
    }

    /// 页面图标配色（返工 G3：侧栏彩色图标，参考现代 IDE 导航风格；
    /// 固定 HSL 色相在深浅主题下均清晰可辨，不引入第三方图标/主题库）。
    pub fn icon_color(&self) -> gpui::Hsla {
        use gpui::hsla;
        match self {
            // 蓝：设备
            Self::Devices => hsla(0.58, 0.72, 0.55, 1.0),
            // 琥珀：文件
            Self::FileManager => hsla(0.1, 0.8, 0.55, 1.0),
            // 绿：日志
            Self::Logcat => hsla(0.35, 0.65, 0.48, 1.0),
            // 紫：应用
            Self::Apps => hsla(0.75, 0.6, 0.6, 1.0),
            // 青：信息
            Self::DeviceInfo => hsla(0.5, 0.7, 0.5, 1.0),
            // 橙红：终端
            Self::Terminal => hsla(0.05, 0.75, 0.55, 1.0),
            // 靛：投屏
            Self::Scrcpy => hsla(0.65, 0.65, 0.58, 1.0),
            // 青绿：API 调试（与设备信息青色系错开）
            Self::ApiDebug => hsla(0.45, 0.65, 0.45, 1.0),
            // 天蓝：网络监控（流量/雷达语义）
            Self::NetworkMonitor => hsla(0.55, 0.7, 0.52, 1.0),
            // 金黄：快捷操作（闪电/快捷语义）
            Self::QuickActions => hsla(0.13, 0.85, 0.55, 1.0),
            // 玫红：设备发现（雷达探测语义，与其它模块色相错开）
            Self::DeviceDiscovery => hsla(0.88, 0.62, 0.58, 1.0),
            // 灰：设置
            Self::Settings => hsla(0.6, 0.05, 0.55, 1.0),
            // 灰蓝：关于
            Self::About => hsla(0.58, 0.22, 0.56, 1.0),
        }
    }

    /// 左侧导航展示的模块（不含设置页）。
    /// 返工 R6 阶段 2：截图与录屏并入 scrcpy 投屏页，导航项 11→10；
    /// 第十三阶段（D-042）：新增模块 M「设备发现」，导航项 10→11。
    pub fn nav_items() -> [ModulePage; 11] {
        [
            Self::Devices,
            Self::DeviceDiscovery,
            Self::FileManager,
            Self::Logcat,
            Self::Apps,
            Self::DeviceInfo,
            Self::Terminal,
            Self::Scrcpy,
            Self::ApiDebug,
            Self::NetworkMonitor,
            Self::QuickActions,
        ]
    }
}

/// 渲染当前激活的模块页面。
/// 只渲染当前页面：未激活模块不创建视图、不启动任何后台任务（约束 3.4-9）。
pub fn render(
    active: ModulePage,
    ctx: &PageContext,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match active {
        ModulePage::Devices => devices::render(ctx, window, cx),
        // FileManager/Logcat/Apps 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::FileManager => placeholder::placeholder(
            "文件管理",
            "第三阶段",
            &["双栏文件管理器加载中……"],
        ),
        ModulePage::Logcat => placeholder::placeholder(
            "Logcat",
            "第四阶段",
            &["日志查看器加载中……"],
        ),
        ModulePage::Apps => placeholder::placeholder(
            "应用管理",
            "第五阶段",
            &["应用管理页加载中……"],
        ),
        // DeviceInfo/Terminal 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::DeviceInfo => placeholder::placeholder(
            "设备信息",
            "第六阶段",
            &["设备信息页加载中……"],
        ),
        ModulePage::Terminal => placeholder::placeholder(
            "ADB 终端",
            "第六阶段",
            &["终端页加载中……"],
        ),
        // Scrcpy 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）；
        // 返工 R6 阶段 2 起含截图录屏能力
        ModulePage::Scrcpy => placeholder::placeholder(
            "scrcpy 投屏",
            "第八阶段",
            &["scrcpy 投屏页加载中……"],
        ),
        // ApiDebug 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::ApiDebug => placeholder::placeholder(
            "API 调试",
            "第十阶段",
            &["API 调试页加载中……"],
        ),
        // NetworkMonitor 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::NetworkMonitor => placeholder::placeholder(
            "网络监控",
            "第十一阶段",
            &["网络监控页加载中……"],
        ),
        // QuickActions 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::QuickActions => placeholder::placeholder(
            "快捷操作",
            "返工 R5",
            &["快捷操作页加载中……"],
        ),
        // DeviceDiscovery 由 Root::render 懒创建实体后直接渲染（不经过此分发，D-014）
        ModulePage::DeviceDiscovery => placeholder::placeholder(
            "设备发现",
            "第十三阶段",
            &["设备发现页加载中……"],
        ),
        ModulePage::Settings => settings::render(ctx, window, cx),
        ModulePage::About => about::render(ctx, window, cx),
    }
}
