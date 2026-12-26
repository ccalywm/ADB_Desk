// 模块 B：Android 文件管理器（第三阶段）。
//
// 双栏布局：左侧电脑本地文件系统，右侧 Android 设备文件系统（Android Studio 风格）。
// - 懒创建：Root 首次渲染本页面时才创建 FileBrowser 实体并加载目录（约束 3.4-10）；
// - 列表使用 gpui ListState + list() 虚拟滚动（与 Sidebar 同款），支撑大量条目；
// - 自由导航：设备侧面包屑（每段可点）+ 路径输入框回车跳转；
//   本地侧路径输入框 + 常用位置/盘符下拉；
// - 拖拽：外部文件拖入设备栏上传；本地行拖入设备栏上传；设备行拖入本地栏下载。
//   注意 on_drop 必须挂在带 .id() 的 Stateful div 上，否则不注册 hitbox、监听无效；
// - 文件与目录均可传输（adb push/pull 原生递归，目录总大小用 du -sk / 本地递归统计）；
// - 删除等危险操作 AlertDialog 二次确认（约束 3.5-2）；
// - 权限错误按 domain::file 分类给中文解释（约束 3.5-4/6）；
// - 渲染纪律（KI-011/KI-012）：渲染期禁止创建/update 实体，一律经 WeakEntity 在事件回调中修改。

use std::collections::HashSet;
use std::path::{Component, PathBuf};
use std::sync::Arc;

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, ExternalPaths, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Subscription, Styled as _, WeakEntity, Window,
    div, img, list, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::{FileManagerConfig, FileViewMode};
use crate::domain::file::{
    device_path_breadcrumbs, device_path_file_name, device_path_join, device_path_parent,
    format_unix_time, human_size, normalize_device_path, FileEntry, FileKind, LocalEntry,
};
use crate::services::file_service::{self, FileManagerService};
use crate::services::transfer::{TransferCenter, TransferDirection, TransferEvent};
use crate::ui::theme;

/// 设备端预设快捷路径。
const DEVICE_SHORTCUTS: [&str; 4] = [
    "/sdcard/",
    "/sdcard/Download/",
    "/sdcard/Android/data/",
    "/data/local/tmp/",
];

/// 行高（虚拟列表统一行高）。
const ROW_HEIGHT: f32 = 30.0;

/// 文本预览大小上限。
const MAX_TEXT_PREVIEW: u64 = 1024 * 1024;
/// 图片预览大小上限。
const MAX_IMAGE_PREVIEW: u64 = 8 * 1024 * 1024;

/// 本地栏宽度范围（px，返工 R6 阶段 3 左右栏宽拖拽）。
const MIN_LOCAL_PANE_W: f32 = 240.0;
const MAX_LOCAL_PANE_W: f32 = 720.0;
/// 设备栏最小宽度（px，保证拖拽不把设备栏挤没）。
const MIN_DEVICE_PANE_W: f32 = 280.0;
/// 左右栏分隔条宽度（px）。
const DIVIDER_WIDTH: f32 = 6.0;
/// 页面左右内边距合计（p_4 两侧各 16px）。
const PAGE_PADDING_X: f32 = 32.0;
/// 左侧导航栏展开/折叠宽度（与 sidebar.rs / gpui-component 常量一致）。
const SIDEBAR_EXPANDED_W: f32 = 220.0;
const SIDEBAR_COLLAPSED_W: f32 = 48.0;
/// 宫格视图：单格最小宽度 / 单格高度 / 行列间距（px）。
const GRID_MIN_TILE_W: f32 = 96.0;
const GRID_TILE_HEIGHT: f32 = 92.0;
const GRID_GAP: f32 = 8.0;

/// 排序字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SortField {
    #[default]
    Name,
    Size,
    Modified,
}

impl SortField {
    fn label(&self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Size => "大小",
            Self::Modified => "修改时间",
        }
    }
}

/// 文本编辑保存目标（返工 R6 阶段 3）。
#[derive(Debug, Clone)]
enum EditTarget {
    Local(PathBuf),
    Device { serial: String, remote: String },
}

impl EditTarget {
    fn display(&self) -> String {
        match self {
            EditTarget::Local(path) => path.display().to_string(),
            EditTarget::Device { serial, remote } => format!("[{serial}]:{remote}"),
        }
    }
}

/// 文本预览编辑状态（返工 R6 阶段 3）：txt 等文本文件可编辑、搜索、
/// 保存回写（设备端覆盖前二次确认）。
struct TextEditor {
    name: String,
    target: EditTarget,
    /// 多行编辑状态（searchable(true) 启用内建搜索面板 Ctrl+F/Cmd+F）
    state: Entity<TextareaState>,
    /// 加载时的原始内容（保存成功后更新）
    original: String,
    /// 是否有未保存修改（订阅 Change 事件置位，避免每帧比对全文）
    dirty: bool,
    /// 正在保存（防重复提交）
    saving: bool,
    _sub: Subscription,
}

/// 文件预览状态（浮层展示）。
enum Preview {
    None,
    Loading(String),
    /// 只读文本结果（如 SHA-256 校验值）
    Text { name: String, content: SharedString },
    /// 文本预览编辑（txt 等文本文件）
    Editor(TextEditor),
    Image { name: String, image: Arc<Image> },
    Error { message: SharedString },
}

/// 左右栏宽拖拽进行中的状态：拖拽中只更新内存，save_on_close 统一落盘。
/// 注意 gpui 的 on_drag 构造回调第二参是「光标相对元素原点的偏移」而非
/// 窗口绝对坐标（实测踩坑）：绝对起点 = 首次 on_drag_move 时 handle 的
/// bounds.origin.x（此时宽度尚未变化，bounds 仍是初始值）+ 该偏移。
#[derive(Debug, Clone, Copy)]
struct PaneResizeDragState {
    /// 窗口绝对起点 x（首次 on_drag_move 补算）
    start_x: Option<f32>,
    /// 拖拽起始本地栏宽
    start_w: f32,
    /// on_drag 构造回调给出的光标在分隔条内的偏移
    cursor_offset_x: f32,
}

/// 左右栏宽拖拽负载（on_drag 类型标记）。
#[derive(Clone, Copy)]
struct PaneResizeDrag;

/// 栏宽拖拽 ghost（gpui on_drag 要求 Render 实体；画一条主题色竖线）。
struct PaneResizeGhost;

impl Render for PaneResizeGhost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(2.))
            .h(px(48.))
            .bg(cx.theme().primary)
    }
}

/// 拖拽负载：设备端条目（拖到本地栏 → 下载）。
#[derive(Clone)]
pub struct DeviceDragPayload {
    /// 设备端完整路径列表
    pub remote_paths: Vec<String>,
    /// 各项是否为目录
    pub is_dirs: Vec<bool>,
}

impl Render for DeviceDragPayload {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.remote_paths.len();
        let text = if count == 1 {
            device_path_file_name(&self.remote_paths[0]).to_string()
        } else {
            format!("{count} 个设备条目")
        };
        h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .bg(gpui::hsla(0.58, 0.7, 0.5, 0.9))
            .child(Icon::new(IconName::Smartphone).small())
            .child(Label::new(text).text_xs())
    }
}

/// 拖拽负载：本地条目（拖到设备栏 → 上传）。
#[derive(Clone)]
pub struct LocalDragPayload {
    pub local_paths: Vec<PathBuf>,
}

impl Render for LocalDragPayload {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.local_paths.len();
        let text = if count == 1 {
            self.local_paths[0]
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!("{count} 个本地条目")
        };
        h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .bg(gpui::hsla(0.35, 0.7, 0.45, 0.9))
            .child(Icon::new(IconName::HardDrive).small())
            .child(Label::new(text).text_xs())
    }
}

/// 文件管理器页面实体。
pub struct FileBrowser {
    file_service: FileManagerService,
    transfers: Entity<TransferCenter>,

    // ---- 设备侧 ----
    serial: Option<String>,
    device_path: String,
    device_entries: Vec<FileEntry>,
    device_loading: bool,
    device_error: Option<SharedString>,
    device_selected: HashSet<String>,
    device_list: ListState,
    device_filter: Entity<InputState>,
    /// 设备路径输入框（回车跳转）
    device_path_input: Entity<InputState>,

    // ---- 本地侧 ----
    local_path: PathBuf,
    local_entries: Vec<LocalEntry>,
    local_error: Option<SharedString>,
    local_selected: HashSet<String>,
    local_list: ListState,
    local_filter: Entity<InputState>,
    /// 本地路径输入框（回车跳转）
    local_path_input: Entity<InputState>,
    /// 本地常用位置（桌面/文档/下载/主目录 + 盘符），构造时算好避免渲染期 IO
    local_roots: Vec<(String, PathBuf)>,

    // ---- 视图选项 ----
    show_hidden: bool,
    sort_field: SortField,
    dirs_first: bool,

    // ---- 样式（返工 R6 阶段 3；save_on_close 统一落盘） ----
    /// 是否显示本地文件栏
    show_local_pane: bool,
    /// 列表 / 宫格视图
    view_mode: FileViewMode,
    /// 本地栏宽度（px）
    local_pane_width: f32,
    /// 侧栏是否折叠（估算设备栏宽度 → 宫格列数）
    sidebar_collapsed: bool,
    /// 左右栏宽拖拽进行中状态
    pane_resize: Option<PaneResizeDragState>,
    /// 虚拟列表布局键（是否宫格 / 列数 / 行数），变化时重置 ListState
    device_list_key: (bool, usize, usize),
    local_list_key: (bool, usize, usize),

    /// 预览浮层
    preview: Preview,

    _subs: Vec<Subscription>,
}

impl FileBrowser {
    /// 创建文件浏览器（Root 在切换页面的事件上下文中懒创建，见 KI-012）。
    pub fn new(
        file_service: FileManagerService,
        transfers: Entity<TransferCenter>,
        serial: Option<String>,
        style: FileManagerConfig,
        sidebar_collapsed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 本地初始目录：下载 → 文档 → 主目录
        let local_path = directories::UserDirs::new()
            .and_then(|dirs| {
                dirs.download_dir()
                    .or_else(|| dirs.document_dir())
                    .map(|p| p.to_path_buf())
                    .or_else(|| Some(dirs.home_dir().to_path_buf()))
            })
            .unwrap_or_else(|| PathBuf::from("/"));

        tracing::info!("文件管理器创建：目标设备={serial:?}");
        let device_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索设备文件…"));
        let local_filter = cx.new(|cx| InputState::new(window, cx).placeholder("搜索本地文件…"));
        let device_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/sdcard/Download")
                .default_value("/sdcard/")
        });
        let local_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("本地路径，回车跳转")
                .default_value(local_path.display().to_string())
        });

        let mut browser = Self {
            file_service,
            transfers,
            serial,
            device_path: "/sdcard/".to_string(),
            device_entries: Vec::new(),
            device_loading: false,
            device_error: None,
            device_selected: HashSet::new(),
            device_list: ListState::new(0, ListAlignment::Top, px(600.)),
            device_filter: device_filter.clone(),
            device_path_input: device_path_input.clone(),
            local_path,
            local_entries: Vec::new(),
            local_error: None,
            local_selected: HashSet::new(),
            local_list: ListState::new(0, ListAlignment::Top, px(600.)),
            local_filter: local_filter.clone(),
            local_path_input: local_path_input.clone(),
            local_roots: collect_local_roots(),
            show_hidden: false,
            sort_field: SortField::Name,
            dirs_first: true,
            show_local_pane: style.show_local_pane,
            view_mode: style.view_mode,
            local_pane_width: clamp_local_pane_width(style.local_pane_width),
            sidebar_collapsed,
            pane_resize: None,
            device_list_key: (false, 0, 0),
            local_list_key: (false, 0, 0),
            preview: Preview::None,
            _subs: Vec::new(),
        };

        // 搜索框输入 → 重渲染（过滤在渲染时应用）
        browser._subs.push(cx.subscribe_in(
            &device_filter,
            window,
            |_, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        browser._subs.push(cx.subscribe_in(
            &local_filter,
            window,
            |_, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        // 路径输入框回车 → 跳转
        browser._subs.push(cx.subscribe_in(
            &device_path_input,
            window,
            |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    let path = input.read(cx).value().trim().to_string();
                    if !path.is_empty() {
                        this.device_goto(&path, window, cx);
                    }
                }
            },
        ));
        browser._subs.push(cx.subscribe_in(
            &local_path_input,
            window,
            |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    let path = input.read(cx).value().trim().to_string();
                    if !path.is_empty() {
                        this.local_goto(&path, window, cx);
                    }
                }
            },
        ));
        // 传输任务变化 → 刷新状态显示；任务成功结束 → 刷新对应一侧列表
        // （上传成功刷新设备目录、下载成功刷新本地目录，事件驱动不靠定时器）
        let transfers_for_sub = browser.transfers.clone();
        browser._subs.push(cx.subscribe_in(
            &transfers_for_sub,
            window,
            |this, _, ev: &TransferEvent, _, cx| {
                match ev {
                    TransferEvent::Changed => cx.notify(),
                    // 新任务创建：Root 订阅后自动展开底部面板并跳任务 Tab，页面自身无需处理
                    TransferEvent::TaskCreated => {}
                    TransferEvent::TaskFinished {
                        serial,
                        direction,
                        succeeded,
                        ..
                    } => {
                        if *succeeded && this.serial.as_deref() == Some(serial.as_str()) {
                            match direction {
                                TransferDirection::Upload => this.reload_device(cx),
                                TransferDirection::Download => this.reload_local(),
                            }
                            cx.notify();
                        }
                    }
                }
            },
        ));

        browser.reload_local();
        browser.reload_device(cx);
        browser
    }

    /// 同步外部状态（设备切换时由 Root 的 observe 回调调用，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial != serial {
            self.serial = serial;
            self.reload_device(cx);
        }
    }

    /// 同步侧栏折叠状态（Root::toggle_sidebar 调用；仅影响宫格列数估算）。
    pub fn set_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.sidebar_collapsed != collapsed {
            self.sidebar_collapsed = collapsed;
            cx.notify();
        }
    }

    /// 当前样式快照（Root::save_on_close 读取后写入 [file_manager] 配置）。
    pub fn style(&self) -> FileManagerConfig {
        FileManagerConfig {
            show_local_pane: self.show_local_pane,
            view_mode: self.view_mode,
            local_pane_width: self.local_pane_width,
        }
    }

    /// 切换显示/隐藏本地文件栏（拖拽/切换只改内存，save_on_close 统一落盘）。
    fn toggle_local_pane(&mut self, cx: &mut Context<Self>) {
        self.show_local_pane = !self.show_local_pane;
        cx.notify();
    }

    /// 列表 ↔ 宫格视图切换（设备栏与本地栏同时生效）。
    fn toggle_view_mode(&mut self, cx: &mut Context<Self>) {
        self.view_mode = match self.view_mode {
            FileViewMode::List => FileViewMode::Grid,
            FileViewMode::Grid => FileViewMode::List,
        };
        cx.notify();
    }

    // ---- 数据加载 ----

    /// 重新加载本地目录（本地元数据读取为毫秒级，允许同步）。
    fn reload_local(&mut self) {
        match file_service::list_local_dir(&self.local_path) {
            Ok(entries) => {
                self.local_entries = entries;
                self.local_error = None;
                self.local_selected.clear();
            }
            Err(err) => {
                self.local_error = Some(err.to_string().into());
                self.local_entries.clear();
            }
        }
        self.apply_local_view();
    }

    /// 重新加载设备目录（异步，数据到达驱动刷新）。
    fn reload_device(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.device_error = Some("没有可用的在线设备，请先在设备管理页连接设备。".into());
            self.device_entries.clear();
            cx.notify();
            return;
        };
        let path = self.device_path.clone();
        let service = self.file_service.clone();
        self.device_loading = true;
        self.device_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = service.list_dir(&serial, &path).await;
            let _ = this.update(cx, |browser, cx| {
                browser.device_loading = false;
                match result {
                    Ok(entries) => {
                        tracing::info!("设备目录 {path} 加载成功：{} 个条目", entries.len());
                        browser.device_entries = entries;
                        browser.device_error = None;
                        browser.device_selected.clear();
                        browser.apply_device_view();
                    }
                    Err(err) => {
                        if err.is_permission() {
                            tracing::warn!("设备目录无权访问：{}", browser.device_path);
                        }
                        browser.device_entries.clear();
                        browser.device_error = Some(err.to_string().into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 过滤/排序 ----

    fn device_filter_text(&self, cx: &App) -> String {
        self.device_filter.read(cx).value().trim().to_lowercase()
    }

    fn local_filter_text(&self, cx: &App) -> String {
        self.local_filter.read(cx).value().trim().to_lowercase()
    }

    fn apply_device_view(&mut self) {
        let show_hidden = self.show_hidden;
        let field = self.sort_field;
        let dirs_first = self.dirs_first;
        self.device_entries.retain(|e| show_hidden || !e.is_hidden());
        self.device_entries
            .sort_by(|a, b| sort_cmp_device(a, b, field, dirs_first));
    }

    fn apply_local_view(&mut self) {
        let show_hidden = self.show_hidden;
        let field = self.sort_field;
        let dirs_first = self.dirs_first;
        self.local_entries.retain(|e| show_hidden || !e.is_hidden());
        self.local_entries
            .sort_by(|a, b| sort_cmp_local(a, b, field, dirs_first));
    }

    fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.show_hidden = !self.show_hidden;
        self.reload_local();
        self.reload_device(cx);
    }

    fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort_field = match self.sort_field {
            SortField::Name => SortField::Size,
            SortField::Size => SortField::Modified,
            SortField::Modified => SortField::Name,
        };
        self.apply_local_view();
        self.apply_device_view();
        cx.notify();
    }

    // ---- 设备侧导航 ----

    fn device_enter(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        // 符号链接以目标路径进入
        let target = if let Some(entry) = self.device_entries.iter().find(|e| e.name == name) {
            if entry.kind == FileKind::Symlink {
                entry
                    .link_target
                    .clone()
                    .unwrap_or_else(|| device_path_join(&self.device_path, name))
            } else {
                device_path_join(&self.device_path, name)
            }
        } else {
            device_path_join(&self.device_path, name)
        };
        self.device_goto(&target, window, cx);
    }

    fn device_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.device_path != "/" {
            let parent = device_path_parent(&self.device_path).to_string();
            self.device_goto(&parent, window, cx);
        }
    }

    /// 跳转到设备路径并同步路径输入框。
    fn device_goto(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.device_path = normalize_device_path(path);
        let shown = self.device_path.clone();
        let input = self.device_path_input.clone();
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
        self.reload_device(cx);
    }

    // ---- 本地侧导航 ----

    fn local_enter(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.local_path.join(name);
        self.local_goto_path(target, window, cx);
    }

    fn local_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.local_path.parent() {
            self.local_goto_path(parent.to_path_buf(), window, cx);
        }
    }

    /// 从路径输入框文本跳转。
    fn local_goto(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.local_goto_path(PathBuf::from(text), window, cx);
    }

    /// 跳转到本地路径并同步输入框；目录不存在时显示中文错误。
    fn local_goto_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.local_error = Some(format!("目录不存在：{}", path.display()).into());
            cx.notify();
            return;
        }
        self.local_error = None;
        self.local_path = path;
        let shown = self.local_path.display().to_string();
        let input = self.local_path_input.clone();
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
        self.reload_local();
        cx.notify();
    }

    // ---- 选择与点击 ----

    fn is_multi_select(event: &ClickEvent, cx: &App) -> bool {
        match event {
            ClickEvent::Mouse(mouse) => mouse.down.modifiers.secondary(cx),
            _ => false,
        }
    }

    fn is_double_click(event: &ClickEvent) -> bool {
        match event {
            ClickEvent::Mouse(mouse) => mouse.up.click_count >= 2,
            _ => false,
        }
    }

    fn device_click(
        &mut self,
        name: String,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Self::is_multi_select(event, cx) {
            if !self.device_selected.remove(&name) {
                self.device_selected.insert(name.clone());
            }
        } else {
            self.device_selected.clear();
            self.device_selected.insert(name.clone());
        }
        if Self::is_double_click(event) {
            if let Some(entry) = self.device_entries.iter().find(|e| e.name == name) {
                match entry.kind {
                    FileKind::Dir | FileKind::Symlink => self.device_enter(&name, window, cx),
                    _ => {
                        let entry = entry.clone();
                        self.open_device_preview(entry, cx);
                    }
                }
                return;
            }
        }
        cx.notify();
    }

    fn local_click(
        &mut self,
        name: String,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Self::is_multi_select(event, cx) {
            if !self.local_selected.remove(&name) {
                self.local_selected.insert(name.clone());
            }
        } else {
            self.local_selected.clear();
            self.local_selected.insert(name.clone());
        }
        if Self::is_double_click(event) {
            if let Some(entry) = self.local_entries.iter().find(|e| e.name == name) {
                match entry.kind {
                    FileKind::Dir => {
                        self.local_enter(&name, window, cx);
                        return;
                    }
                    _ => {
                        let entry = entry.clone();
                        self.open_local_preview(entry, window, cx);
                    }
                }
                return;
            }
        }
        cx.notify();
    }

    // ---- 传输 ----

    /// 上传选中的本地条目（文件或目录）到设备当前目录。
    fn upload_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法上传", cx);
            return;
        };
        if self.local_selected.is_empty() {
            self.notify_warn(window, "请先在左侧选择要上传的文件或文件夹", cx);
            return;
        }
        let remote_dir = self.device_path.clone();
        let mut items: Vec<(String, bool)> = Vec::new();
        for name in self.local_selected.clone() {
            let Some(entry) = self.local_entries.iter().find(|e| e.name == name) else {
                continue;
            };
            let path = entry.path.clone();
            let is_dir = matches!(entry.kind, FileKind::Dir);
            items.push((entry.name.clone(), is_dir));
            self.transfers.update(cx, |center, cx| {
                center.upload(serial.clone(), path, remote_dir.clone(), cx);
            });
        }
        self.report_transfer_started(
            window,
            "上传",
            &items,
            self.local_path.display().to_string(),
            remote_dir,
            cx,
        );
    }

    /// 下载选中的设备条目（文件或目录）到本地当前目录。
    fn download_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("点击下载：选中 {} 项", self.device_selected.len());
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法下载", cx);
            return;
        };
        if self.device_selected.is_empty() {
            self.notify_warn(window, "请先在右侧选择要下载的文件或文件夹", cx);
            return;
        }
        let local_dir = self.local_path.clone();
        let device_dir = self.device_path.clone();
        let mut items: Vec<(String, bool)> = Vec::new();
        for name in self.device_selected.clone() {
            let Some(entry) = self.device_entries.iter().find(|e| e.name == name) else {
                continue;
            };
            let is_dir = matches!(entry.kind, FileKind::Dir);
            let remote = device_path_join(&self.device_path, &entry.name);
            items.push((entry.name.clone(), is_dir));
            self.transfers.update(cx, |center, cx| {
                center.download(serial.clone(), remote, local_dir.clone(), None, is_dir, cx);
            });
        }
        self.report_transfer_started(
            window,
            "下载",
            &items,
            device_dir,
            local_dir.display().to_string(),
            cx,
        );
    }

    /// 入队通知（第三轮返工 #3：详细化——内容清单 + 来源 → 目标）。
    /// source/target 为两端目录的显示文本（上传=本地→设备，下载=设备→本地）。
    fn report_transfer_started(
        &mut self,
        window: &mut Window,
        kind: &str,
        items: &[(String, bool)],
        source_dir: String,
        target_dir: String,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            self.notify_warn(window, "选中项无法传输", cx);
        } else {
            let serial_text = self.serial.clone().unwrap_or_default();
            // 设备端目录带 [序列号] 前缀区分本地与设备（约束 3.5-3）
            let (source_text, target_text) = if kind.contains("上传") {
                (source_dir, format!("[{serial_text}]:{target_dir}"))
            } else {
                (format!("[{serial_text}]:{source_dir}"), target_dir)
            };
            let message = transfer_queue_message(kind, items, &source_text, &target_text);
            crate::services::operation_log::notify_info(window, cx, message);
        }
        cx.notify();
    }

    /// 拖放上传：外部文件（资源管理器等）拖入设备面板。
    fn drop_upload_external(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法上传", cx);
            return;
        };
        let remote_dir = self.device_path.clone();
        let mut items: Vec<(String, bool)> = Vec::new();
        for path in paths.0.iter() {
            if !path.exists() {
                continue;
            }
            let path = path.clone();
            let is_dir = path.is_dir();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            items.push((name, is_dir));
            self.transfers.update(cx, |center, cx| {
                center.upload(serial.clone(), path, remote_dir.clone(), cx);
            });
        }
        if !items.is_empty() {
            let source_text = paths
                .0
                .first()
                .and_then(|p| p.parent())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "PC".to_string());
            let target_text = format!(
                "[{}]:{}",
                serial,
                remote_dir
            );
            let message = transfer_queue_message("拖放上传", &items, &source_text, &target_text);
            crate::services::operation_log::notify_info(window, cx, message);
        }
        cx.notify();
    }

    /// 拖放上传：本地面板的行拖入设备面板。
    fn drop_upload_local(
        &mut self,
        payload: &LocalDragPayload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法上传", cx);
            return;
        };
        let remote_dir = self.device_path.clone();
        let local_dir = self.local_path.clone();
        let mut items: Vec<(String, bool)> = Vec::new();
        for path in &payload.local_paths {
            if !path.exists() {
                continue;
            }
            let path = path.clone();
            let is_dir = path.is_dir();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            items.push((name, is_dir));
            self.transfers.update(cx, |center, cx| {
                center.upload(serial.clone(), path, remote_dir.clone(), cx);
            });
        }
        if !items.is_empty() {
            let source_text = local_dir.display().to_string();
            let target_text = format!("[{serial}]:{remote_dir}");
            let message = transfer_queue_message("拖放上传", &items, &source_text, &target_text);
            crate::services::operation_log::notify_info(window, cx, message);
        }
        cx.notify();
    }

    /// 拖放下载：设备面板的行拖入本地面板。
    fn drop_download_device(
        &mut self,
        payload: &DeviceDragPayload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法下载", cx);
            return;
        };
        let local_dir = self.local_path.clone();
        let device_dir = self.device_path.clone();
        let mut items: Vec<(String, bool)> = Vec::new();
        for (remote, is_dir) in payload
            .remote_paths
            .iter()
            .zip(payload.is_dirs.iter().copied())
        {
            let remote = remote.clone();
            let name = device_path_file_name(&remote).to_string();
            items.push((name, is_dir));
            self.transfers.update(cx, |center, cx| {
                center.download(serial.clone(), remote, local_dir.clone(), None, is_dir, cx);
            });
        }
        if !items.is_empty() {
            let source_text = format!("[{serial}]:{device_dir}");
            let target_text = local_dir.display().to_string();
            let message = transfer_queue_message("拖放下载", &items, &source_text, &target_text);
            crate::services::operation_log::notify_info(window, cx, message);
            // 完成后本地列表由 TransferEvent::TaskFinished 订阅自动刷新
        }
        cx.notify();
    }

    fn notify_warn(&mut self, window: &mut Window, message: &str, cx: &mut Context<Self>) {
        crate::services::operation_log::notify_warn(window, cx, message.to_string());
    }

    // ---- 设备端操作（新建/重命名/删除） ----

    fn open_new_device_dir_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.serial.is_none() {
            self.notify_warn(window, "没有可用的在线设备", cx);
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("新文件夹名称"));
        let this = cx.weak_entity();
        let current = self.device_path.clone();
        let xp_theme = crate::ui::theme::is_xp_active(cx);
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            let current = current.clone();
            alert
                .title("在设备上新建文件夹")
                .width(px(420.))
                .child(crate::ui::theme::xp_input_with(Input::new(&input), xp_theme).cleanable(true))
                .description(format!("将创建于设备目录 {current} 内"))
                .show_cancel(true)
                .ok_text("创建")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() || name.contains('/') {
                        crate::services::operation_log::notify_warn(window, cx, "名称不能为空且不能包含 /");
                        return false;
                    }
                    let _ = this.update(cx, |browser, cx| {
                        browser.create_device_dir(name, cx);
                    });
                    true
                })
        });
    }

    fn create_device_dir(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let path = device_path_join(&self.device_path, &name);
        let service = self.file_service.clone();
        cx.spawn(async move |this, cx| {
            let result = service.create_dir(&serial, &path).await;
            let _ = this.update(cx, |browser, cx| {
                match &result {
                    Ok(()) => {
                        tracing::info!("已在设备创建目录：{path}");
                        browser.reload_device(cx);
                    }
                    Err(err) => browser.device_error = Some(err.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_rename_device_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.device_selected.iter().next().cloned() else {
            self.notify_warn(window, "请先在右侧选择单个文件或文件夹", cx);
            return;
        };
        if self.device_selected.len() != 1 {
            self.notify_warn(window, "重命名仅支持单个条目", cx);
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let this = cx.weak_entity();
        let xp_theme = crate::ui::theme::is_xp_active(cx);
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            let name = name.clone();
            alert
                .title(format!("重命名：{name}"))
                .width(px(420.))
                .child(crate::ui::theme::xp_input_with(Input::new(&input), xp_theme).cleanable(true))
                .show_cancel(true)
                .ok_text("重命名")
                .on_ok(move |_, window, cx| {
                    let new_name = input.read(cx).value().trim().to_string();
                    if new_name.is_empty() || new_name.contains('/') {
                        crate::services::operation_log::notify_warn(window, cx, "名称不能为空且不能包含 /");
                        return false;
                    }
                    if new_name == name {
                        return true;
                    }
                    let _ = this.update(cx, |browser, cx| {
                        browser.rename_device(name.clone(), new_name, cx);
                    });
                    true
                })
        });
    }

    fn rename_device(&mut self, old_name: String, new_name: String, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let from = device_path_join(&self.device_path, &old_name);
        let service = self.file_service.clone();
        cx.spawn(async move |this, cx| {
            let result = service.rename(&serial, &from, &new_name).await;
            let _ = this.update(cx, |browser, cx| {
                match &result {
                    Ok(()) => browser.reload_device(cx),
                    Err(err) => browser.device_error = Some(err.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 删除设备端选中项（AlertDialog 二次确认——约束 3.5-2）。
    fn confirm_delete_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {        if self.device_selected.is_empty() {
            self.notify_warn(window, "请先在右侧选择要删除的条目", cx);
            return;
        }
        let names: Vec<String> = self.device_selected.iter().cloned().collect();
        let this = cx.weak_entity();
        let danger = cx.theme().danger;
        let dir_path = self.device_path.clone();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            let names = names.clone();
            let dir_path = dir_path.clone();
            alert
                .title("删除设备文件？")
                .width(px(460.))
                .child(
                    Label::new(format!(
                        "将永久删除 {dir_path} 下的：{}",
                        summarize_names(&names)
                    ))
                    .text_sm()
                    .text_color(danger),
                )
                .description("删除操作不可恢复，请确认。")
                .show_cancel(true)
                .ok_text("确认删除")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |browser, cx| {
                        browser.delete_device(names.clone(), cx);
                    });
                    true
                })
        });
    }

    fn delete_device(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let dir = self.device_path.clone();
        let service = self.file_service.clone();
        cx.spawn(async move |this, cx| {
            let mut errors: Vec<String> = Vec::new();
            for name in &names {
                let path = device_path_join(&dir, name);
                if let Err(err) = service.delete(&serial, &path).await {
                    errors.push(format!("{name}：{err}"));
                }
            }
            let _ = this.update(cx, |browser, cx| {
                browser.device_selected.clear();
                if errors.is_empty() {
                    tracing::info!("已删除设备文件 {} 项", names.len());
                } else {
                    browser.device_error =
                        Some(format!("部分删除失败：{}", errors.join("；")).into());
                }
                browser.reload_device(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 本地操作 ----

    fn open_new_local_dir_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("新文件夹名称"));
        let this = cx.weak_entity();
        let current = self.local_path.display().to_string();
        let xp_theme = crate::ui::theme::is_xp_active(cx);
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            let current = current.clone();
            alert
                .title("在本地新建文件夹")
                .width(px(420.))
                .child(crate::ui::theme::xp_input_with(Input::new(&input), xp_theme).cleanable(true))
                .description(format!("将创建于 {current}"))
                .show_cancel(true)
                .ok_text("创建")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() || name.contains('/') || name.contains('\\') {
                        crate::services::operation_log::notify_warn(window, cx, "名称不能为空且不能包含路径分隔符");
                        return false;
                    }
                    let _ = this.update(cx, |browser, cx| {
                        let path = browser.local_path.join(&name);
                        if let Err(err) = file_service::create_local_dir(&path) {
                            browser.local_error = Some(err.to_string().into());
                        }
                        browser.reload_local();
                        cx.notify();
                    });
                    true
                })
        });
    }

    fn confirm_delete_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.local_selected.is_empty() {
            self.notify_warn(window, "请先在左侧选择要删除的条目", cx);
            return;
        }
        let names: Vec<String> = self.local_selected.iter().cloned().collect();
        let this = cx.weak_entity();
        let danger = cx.theme().danger;
        let dir_path = self.local_path.display().to_string();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            let names = names.clone();
            let dir_path = dir_path.clone();
            alert
                .title("删除本地文件？")
                .width(px(460.))
                .child(
                    Label::new(format!(
                        "将永久删除 {dir_path} 下的：{}",
                        summarize_names(&names)
                    ))
                    .text_sm()
                    .text_color(danger),
                )
                .description("删除后不可恢复（不进入回收站），请确认。")
                .show_cancel(true)
                .ok_text("确认删除")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |browser, cx| {
                        let mut errors: Vec<String> = Vec::new();
                        for name in &names {
                            let path = browser.local_path.join(name);
                            if let Err(err) = file_service::delete_local(&path) {
                                errors.push(format!("{name}：{err}"));
                            }
                        }
                        browser.local_selected.clear();
                        if !errors.is_empty() {
                            browser.local_error =
                                Some(format!("部分删除失败：{}", errors.join("；")).into());
                        }
                        browser.reload_local();
                        cx.notify();
                    });
                    true
                })
        });
    }

    /// 本地重命名对话框（返工 G1：与设备端重命名同款交互，仅支持单个条目）。
    fn open_rename_local_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.local_selected.iter().next().cloned() else {
            self.notify_warn(window, "请先在左侧选择单个文件或文件夹", cx);
            return;
        };
        if self.local_selected.len() != 1 {
            self.notify_warn(window, "重命名仅支持单个条目", cx);
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let this = cx.weak_entity();
        let xp_theme = crate::ui::theme::is_xp_active(cx);
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            let name = name.clone();
            alert
                .title(format!("重命名：{name}"))
                .width(px(420.))
                .child(crate::ui::theme::xp_input_with(Input::new(&input), xp_theme).cleanable(true))
                .show_cancel(true)
                .ok_text("重命名")
                .on_ok(move |_, window, cx| {
                    let new_name = input.read(cx).value().trim().to_string();
                    // 本地文件名不允许路径分隔符（Windows 反斜杠 + Unix 斜杠都拦）
                    if new_name.is_empty() || new_name.contains('/') || new_name.contains('\\') {
                        crate::services::operation_log::notify_warn(
                            window,
                            cx,
                            "名称不能为空且不能包含路径分隔符",
                        );
                        return false;
                    }
                    if new_name == name {
                        return true;
                    }
                    let _ = this.update(cx, |browser, cx| {
                        browser.rename_local(name.clone(), new_name, window, cx);
                    });
                    true
                })
        });
    }

    /// 执行本地重命名（同步本地 IO，毫秒级；结果刷新列表）。
    fn rename_local(
        &mut self,
        old_name: String,
        new_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = self.local_path.join(&old_name);
        match file_service::rename_local(&from, &new_name) {
            Ok(target) => {
                crate::services::operation_log::notify_success(
                    window,
                    cx,
                    format!("已重命名：{old_name} → {}（{}）", new_name, target.display()),
                );
                self.local_selected.clear();
                self.local_selected.insert(new_name);
            }
            Err(err) => {
                self.local_error = Some(err.to_string().into());
                crate::services::operation_log::notify_error(
                    window,
                    cx,
                    format!("重命名 {old_name} 失败：{err}"),
                );
            }
        }
        self.reload_local();
        cx.notify();
    }

    // ---- SHA-256 校验 ----

    fn sha256_device_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.device_selected.iter().next().cloned() else {
            self.notify_warn(window, "请先在右侧选择单个文件", cx);
            return;
        };
        if self.device_selected.len() != 1 {
            self.notify_warn(window, "SHA-256 校验仅支持单个文件", cx);
            return;
        }
        let Some(entry) = self.device_entries.iter().find(|e| e.name == name) else {
            return;
        };
        if entry.kind != FileKind::File {
            self.notify_warn(window, "只能校验文件（文件夹不支持）", cx);
            return;
        }
        let Some(serial) = self.serial.clone() else { return };
        let path = device_path_join(&self.device_path, &name);
        let service = self.file_service.clone();
        crate::services::operation_log::notify_info(window, cx, format!("正在计算 {name} 的 SHA-256…"));
        cx.spawn(async move |this, cx| {
            let result = service.remote_sha256(&serial, &path).await;
            let _ = this.update(cx, |browser, cx| {
                match result {
                    Ok(hash) => {
                        tracing::info!("设备文件 {name} SHA-256：{hash}");
                        browser.replace_preview(
                            Preview::Text {
                                name: format!("{name}（设备端 SHA-256）"),
                                content: hash.into(),
                            },
                            cx,
                        );
                    }
                    Err(err) => {
                        browser.replace_preview(
                            Preview::Error {
                                message: err.to_string().into(),
                            },
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sha256_local_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.local_selected.iter().next().cloned() else {
            self.notify_warn(window, "请先在左侧选择单个文件", cx);
            return;
        };
        if self.local_selected.len() != 1 {
            self.notify_warn(window, "SHA-256 校验仅支持单个文件", cx);
            return;
        }
        let Some(entry) = self.local_entries.iter().find(|e| e.name == name) else {
            return;
        };
        if entry.kind != FileKind::File {
            self.notify_warn(window, "只能校验文件（文件夹不支持）", cx);
            return;
        }
        let path = entry.path.clone();
        let display_path = path.display().to_string();
        crate::services::operation_log::notify_info(window, cx, format!("正在计算 {name} 的 SHA-256…"));
        cx.spawn(async move |this, cx| {
            // 本地哈希在后台执行器计算，避免大文件阻塞 UI
            let hash = cx
                .background_executor()
                .spawn(async move { file_service::sha256_file(&path) })
                .await;
            let _ = this.update(cx, |browser, cx| match hash {
                Ok(h) => {
                    tracing::info!("本地文件 {display_path} SHA-256：{h}");
                    browser.replace_preview(
                        Preview::Text {
                            name: format!("{display_path}（本地 SHA-256）"),
                            content: h.into(),
                        },
                        cx,
                    );
                    cx.notify();
                }
                Err(err) => {
                    browser.replace_preview(
                        Preview::Error {
                            message: err.to_string().into(),
                        },
                        cx,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ---- 预览 ----

    fn open_device_preview(&mut self, entry: FileEntry, cx: &mut Context<Self>) {
        if is_image_name(&entry.name) && entry.size <= MAX_IMAGE_PREVIEW {
            self.replace_preview(Preview::Loading(entry.name.clone()), cx);
            cx.notify();
            let Some(serial) = self.serial.clone() else {
                return;
            };
            let remote = device_path_join(&self.device_path, &entry.name);
            let service = self.file_service.clone();
            let name = entry.name.clone();
            cx.spawn(async move |this, cx| {
                // 图片：pull 到临时文件后解码
                let tmp = std::env::temp_dir().join(format!("adbdesk_preview_{name}"));
                let result = service.pull_oneshot(&serial, &remote, &tmp).await;
                let loaded = result.and_then(|()| {
                    std::fs::read(&tmp).map_err(|err| {
                        crate::services::file_service::FileError::Local {
                            message: format!("读取临时预览文件失败：{err}"),
                        }
                    })
                });
                let _ = std::fs::remove_file(&tmp);
                let _ = this.update(cx, |browser, cx| {
                    browser.set_image_preview(&name, loaded, cx);
                    cx.notify();
                });
            })
            .detach();
        } else if entry.size <= MAX_TEXT_PREVIEW {
            self.replace_preview(Preview::Loading(entry.name.clone()), cx);
            cx.notify();
            let Some(serial) = self.serial.clone() else {
                return;
            };
            let remote = device_path_join(&self.device_path, &entry.name);
            let service = self.file_service.clone();
            let name = entry.name.clone();
            let serial_for_edit = serial.clone();
            let remote_for_edit = remote.clone();
            cx.spawn(async move |this, cx| {
                let result = service.read_remote_text(&serial, &remote).await;
                // 异步回调需要 window 创建编辑器状态（KI-029：update_in 仅用于 spawn 内）
                let _ = this.update_in(cx, |browser, window, cx| {
                    match result {
                        Ok(text) => browser.open_text_editor(
                            name,
                            EditTarget::Device {
                                serial: serial_for_edit,
                                remote: remote_for_edit,
                            },
                            text,
                            window,
                            cx,
                        ),
                        Err(err) => browser.replace_preview(
                            Preview::Error {
                                message: err.to_string().into(),
                            },
                            cx,
                        ),
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.replace_preview(
                Preview::Error {
                    message: format!(
                        "文件过大（{}），超出预览上限（文本 {} / 图片 {}）",
                        human_size(entry.size),
                        human_size(MAX_TEXT_PREVIEW),
                        human_size(MAX_IMAGE_PREVIEW)
                    )
                    .into(),
                },
                cx,
            );
            cx.notify();
        }
    }

    fn open_local_preview(&mut self, entry: LocalEntry, window: &mut Window, cx: &mut Context<Self>) {
        let path = entry.path.clone();
        let name = entry.name.clone();
        let size = entry.size;
        if is_image_name(&name) && size <= MAX_IMAGE_PREVIEW {
            self.replace_preview(Preview::Loading(name.clone()), cx);
            cx.notify();
            cx.spawn(async move |this, cx| {
                let loaded = cx
                    .background_executor()
                    .spawn(async move {
                        std::fs::read(&path).map_err(|err| {
                            crate::services::file_service::FileError::Local {
                                message: format!("读取文件失败：{err}"),
                            }
                        })
                    })
                    .await;
                let _ = this.update(cx, |browser, cx| {
                    browser.set_image_preview(&name, loaded, cx);
                    cx.notify();
                });
            })
            .detach();
        } else if size <= MAX_TEXT_PREVIEW {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    self.open_text_editor(
                        name,
                        EditTarget::Local(path),
                        text,
                        window,
                        cx,
                    );
                }
                Err(err) => {
                    self.replace_preview(
                        Preview::Error {
                            message: format!("无法按文本读取（可能是二进制文件）：{err}").into(),
                        },
                        cx,
                    );
                }
            }
            cx.notify();
        } else {
            self.replace_preview(
                Preview::Error {
                    message: format!("文件过大（{}），超出文本预览上限", human_size(size)).into(),
                },
                cx,
            );
            cx.notify();
        }
    }

    /// 打开文本预览编辑（返工 R6 阶段 3）：含 NUL 字节视为二进制，
    /// 回退只读文本展示（避免编辑保存破坏原始字节）。
    fn open_text_editor(
        &mut self,
        name: String,
        target: EditTarget,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.contains('\0') {
            tracing::info!("文本预览回退只读（含 NUL 字节，疑似二进制）：{name}");
            self.replace_preview(
                Preview::Text {
                    name,
                    content: truncate_preview(&text).into(),
                },
                cx,
            );
            return;
        }
        let initial = text.clone();
        let state = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .placeholder("文件内容为空")
                .searchable(true);
            s.set_value(initial, window, cx);
            s
        });
        // 订阅 Change 事件维护 dirty 标志（避免每帧比对全文）
        let sub = cx.subscribe_in(
            &state,
            window,
            |this: &mut Self,
            _input: &Entity<TextareaState>,
            ev: &InputEvent,
            _window,
            cx| {
                if matches!(ev, InputEvent::Change) {
                    if let Preview::Editor(editor) = &mut this.preview {
                        if !editor.dirty {
                            editor.dirty = true;
                            cx.notify();
                        }
                    }
                }
            },
        );
        tracing::info!(
            "打开文本预览编辑：{name}（目标 {}，{} 字符）",
            target.display(),
            text.chars().count()
        );
        self.replace_preview(
            Preview::Editor(TextEditor {
                name,
                target,
                state,
                original: text,
                dirty: false,
                saving: false,
                _sub: sub,
            }),
            cx,
        );
    }

    /// 保存按钮入口：本地直接保存；设备端覆盖前 AlertDialog 二次确认
    /// （覆盖设备文件属破坏性写操作，约束 3.5-2）。
    fn request_save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (target, name, saving) = match &self.preview {
            Preview::Editor(ed) => (ed.target.clone(), ed.name.clone(), ed.saving),
            _ => return,
        };
        if saving {
            return;
        }
        match target {
            EditTarget::Local(_) => self.perform_save_editor(cx),
            EditTarget::Device { remote, .. } => {
                let this = cx.weak_entity();
                let danger = cx.theme().danger;
                window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
                    let this = this.clone();
                    let remote = remote.clone();
                    let name = name.clone();
                    alert
                        .title("保存并覆盖设备文件？")
                        .width(px(480.))
                        .child(
                            Label::new(format!(
                                "将用编辑后的内容覆盖设备端文件：\n{remote}（{name}）"
                            ))
                            .text_sm()
                            .text_color(danger),
                        )
                        .description("覆盖后原内容不可恢复，请确认。")
                        .show_cancel(true)
                        .ok_text("确认覆盖")
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text("取消")
                        .on_ok(move |_, _, cx| {
                            let _ = this.update(cx, |browser, cx| {
                                browser.perform_save_editor(cx);
                            });
                            true
                        })
                });
            }
        }
    }

    /// 执行保存：本地 std::fs::write；设备端写临时文件后 push_oneshot。
    fn perform_save_editor(&mut self, cx: &mut Context<Self>) {
        let (target, content) = match &mut self.preview {
            Preview::Editor(ed) if !ed.saving => {
                ed.saving = true;
                let content = ed.state.read(cx).value().to_string();
                (ed.target.clone(), content)
            }
            _ => return,
        };
        cx.notify();
        let service = self.file_service.clone();
        cx.spawn(async move |this, cx| {
            let result: Result<(), String> = match &target {
                EditTarget::Local(path) => {
                    let path = path.clone();
                    let bytes = content.clone().into_bytes();
                    cx.background_executor()
                        .spawn(async move {
                            std::fs::write(&path, bytes)
                                .map_err(|err| format!("写入本地文件失败：{err}"))
                        })
                        .await
                }
                EditTarget::Device { serial, remote } => {
                    let serial = serial.clone();
                    let remote = remote.clone();
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let tmp = std::env::temp_dir().join(format!(
                        "adbdesk_edit_{}_{stamp}.tmp",
                        std::process::id()
                    ));
                    let tmp_for_write = tmp.clone();
                    let bytes = content.clone().into_bytes();
                    let written = cx
                        .background_executor()
                        .spawn(async move {
                            std::fs::write(&tmp_for_write, bytes)
                                .map_err(|err| format!("写入临时文件失败：{err}"))
                        })
                        .await;
                    let result = match written {
                        Ok(()) => service
                            .push_oneshot(&serial, &tmp, &remote)
                            .await
                            .map_err(|err| err.to_string()),
                        Err(err) => Err(err),
                    };
                    let _ = std::fs::remove_file(&tmp);
                    result
                }
            };
            let target_display = target.display();
            let _ = this.update_in(cx, move |browser, window, cx| {
                match &result {
                    Ok(()) => {
                        tracing::info!("文本编辑保存成功：{target_display}");
                        if let Preview::Editor(ed) = &mut browser.preview {
                            ed.saving = false;
                            ed.dirty = false;
                            ed.original = content;
                        }
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已保存：{target_display}"),
                        );
                        match &target {
                            EditTarget::Local(_) => browser.reload_local(),
                            EditTarget::Device { .. } => browser.reload_device(cx),
                        }
                    }
                    Err(err) => {
                        tracing::warn!("文本编辑保存失败：{target_display}：{err}");
                        if let Preview::Editor(ed) = &mut browser.preview {
                            ed.saving = false;
                        }
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("保存失败：{err}"),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 关闭预览浮层入口：文本编辑有未保存修改时二次确认，其余直接关闭。
    fn request_close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = match &self.preview {
            Preview::Editor(ed) => ed.dirty,
            _ => false,
        };
        if !dirty {
            self.close_preview(cx);
            return;
        }
        let this = cx.weak_entity();
        let danger = cx.theme().danger;
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            alert
                .title("放弃未保存的修改？")
                .width(px(440.))
                .child(
                    Label::new("当前文本有未保存的修改，关闭后修改将丢失。")
                        .text_sm()
                        .text_color(danger),
                )
                .description("如需保留请先点击「保存」。")
                .show_cancel(true)
                .ok_text("放弃修改")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("继续编辑")
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |browser, cx| browser.close_preview(cx));
                    true
                })
        });
    }

    /// 替换预览状态：先释放旧图片在 gpui 资源缓存中的解码结果（KI-035），
    /// 避免反复预览不同图片时缓存无界增长。
    fn replace_preview(&mut self, preview: Preview, cx: &mut Context<Self>) {
        if let Preview::Image { image, .. } = &self.preview {
            crate::ui::release_image_asset(image, cx);
        }
        self.preview = preview;
    }

    fn set_image_preview(
        &mut self,
        name: &str,
        loaded: Result<Vec<u8>, crate::services::file_service::FileError>,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(bytes) => match image_format_from_name(name) {
                Some(format) => {
                    let image = Image::from_bytes(format, bytes);
                    self.replace_preview(
                        Preview::Image {
                            name: name.to_string(),
                            image: Arc::new(image),
                        },
                        cx,
                    );
                }
                None => {
                    self.replace_preview(
                        Preview::Error {
                            message: "不支持的图片格式".into(),
                        },
                        cx,
                    );
                }
            },
            Err(err) => {
                self.replace_preview(
                    Preview::Error {
                        message: err.to_string().into(),
                    },
                    cx,
                );
            }
        }
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.replace_preview(Preview::None, cx);
        cx.notify();
    }

    // ---- 渲染辅助 ----

    fn visible_device_entries(&self, cx: &App) -> Vec<FileEntry> {
        let filter = self.device_filter_text(cx);
        if filter.is_empty() {
            self.device_entries.clone()
        } else {
            self.device_entries
                .iter()
                .filter(|e| e.name.to_lowercase().contains(&filter))
                .cloned()
                .collect()
        }
    }

    fn visible_local_entries(&self, cx: &App) -> Vec<LocalEntry> {
        let filter = self.local_filter_text(cx);
        if filter.is_empty() {
            self.local_entries.clone()
        } else {
            self.local_entries
                .iter()
                .filter(|e| e.name.to_lowercase().contains(&filter))
                .cloned()
                .collect()
        }
    }
}

/// 本地栏宽度钳制（防拖没或拖爆；配置读取侧同样过钳制）。
fn clamp_local_pane_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_LOCAL_PANE_W, MAX_LOCAL_PANE_W)
    } else {
        crate::config::FileManagerConfig::default().local_pane_width
    }
}

/// 宫格视图列数：按栏宽与单格最小宽度计算（减去滚动条/内边距余量）。
fn grid_columns(pane_width: f32) -> usize {
    let usable = (pane_width - 14.0).max(0.0);
    (((usable + GRID_GAP) / (GRID_MIN_TILE_W + GRID_GAP)).floor() as usize).max(1)
}

/// 栏宽拖拽增量公式（纯函数便于单测）：起始宽 + (当前鼠标 x − 起始鼠标 x)，
/// 再钳制到合法范围。
fn pane_width_from_drag(start_w: f32, start_x: f32, mouse_x: f32) -> f32 {
    clamp_local_pane_width(start_w + (mouse_x - start_x))
}

/// 左右栏分隔条（返工 R6 阶段 3：拖拽中只更新内存宽度，save_on_close
/// 统一落盘）。on_drag 构造回调的 point 是相对元素原点的偏移，绝对起点
/// 在首次 on_drag_move 用 handle 的 bounds.origin.x + 偏移补算。
fn pane_resize_handle(
    weak: WeakEntity<FileBrowser>,
    start_w: f32,
    line_color: gpui::Hsla,
) -> gpui::AnyElement {
    let weak_start = weak.clone();
    let weak_move = weak;
    h_flex()
        .id("fm-pane-resize")
        .w(px(DIVIDER_WIDTH))
        .h_full()
        .flex_none()
        .items_stretch()
        .justify_center()
        .cursor_col_resize()
        .on_drag(PaneResizeDrag, move |_value, point, _window, cx| {
            let cursor_offset_x = f32::from(point.x);
            let _ = weak_start.update(cx, |view, _cx| {
                view.pane_resize = Some(PaneResizeDragState {
                    start_x: None,
                    start_w,
                    cursor_offset_x,
                });
            });
            cx.new(|_| PaneResizeGhost)
        })
        .on_drag_move::<PaneResizeDrag>(move |event, _window, cx| {
            let mouse_x = f32::from(event.event.position.x);
            let handle_origin_x = f32::from(event.bounds.origin.x);
            let _ = weak_move.update(cx, |view, cx| {
                let Some(state) = view.pane_resize.as_mut() else {
                    return;
                };
                // 首次 move：宽度尚未改变，handle bounds 仍是初始位置
                let start_x = *state
                    .start_x
                    .get_or_insert(handle_origin_x + state.cursor_offset_x);
                let new_w = pane_width_from_drag(state.start_w, start_x, mouse_x);
                if (new_w - view.local_pane_width).abs() > 0.5 {
                    view.local_pane_width = new_w;
                    cx.notify();
                }
            });
        })
        .child(div().w(px(1.)).h_full().bg(line_color))
        .into_any_element()
}

/// 收集本地常用位置：程序目录 + 用户目录（桌面/文档/下载/主目录）+ Windows 盘符。
/// 与目录选择器共用 app_service::local_quick_roots（第三轮返工 #1：
/// 单一收集逻辑，两处入口自动一致）；构造时一次性计算，避免渲染期做文件系统 IO。
fn collect_local_roots() -> Vec<(String, PathBuf)> {
    crate::services::app_service::local_quick_roots()
}

/// 入队消息组装（第三轮返工 #3）：动作 + 内容清单（目录标注）+ 来源 → 目标。
/// 条目最多列 5 个，超出部分折叠为「等 N 项」；完成详情（大小/用时）由
/// TransferCenter 落终态时写入操作日志，此处只报入队事实。
pub(crate) fn transfer_queue_message(
    kind: &str,
    items: &[(String, bool)],
    source: &str,
    target: &str,
) -> String {
    const MAX_LISTED: usize = 5;
    let mut names: Vec<String> = items
        .iter()
        .take(MAX_LISTED)
        .map(|(name, is_dir)| {
            if *is_dir {
                format!("{name}（目录）")
            } else {
                name.clone()
            }
        })
        .collect();
    if items.len() > MAX_LISTED {
        names.push(format!("…等共 {} 项", items.len()));
    }
    format!("{kind} {}：{source} → {target}", names.join("、"))
}

/// 本地路径面包屑：Windows 保留盘符前缀。
fn local_breadcrumbs(path: &std::path::Path) -> Vec<(String, PathBuf)> {
    let mut crumbs = Vec::new();
    let mut acc = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                acc.push(prefix.as_os_str());
                crumbs.push((
                    prefix.as_os_str().to_string_lossy().into_owned(),
                    acc.clone(),
                ));
            }
            Component::RootDir => {
                acc.push(std::path::MAIN_SEPARATOR_STR);
                // Windows 盘符已含分隔符，避免重复
                let label = if cfg!(windows) {
                    String::new()
                } else {
                    "/".to_string()
                };
                if !label.is_empty() {
                    crumbs.push((label, acc.clone()));
                }
            }
            Component::Normal(name) => {
                acc.push(name);
                crumbs.push((name.to_string_lossy().into_owned(), acc.clone()));
            }
            Component::CurDir => {}
            Component::ParentDir => {
                acc.pop();
            }
        }
    }
    crumbs
}

/// 名称列表摘要（删除确认对话框用）。
fn summarize_names(names: &[String]) -> String {
    if names.len() <= 3 {
        names.join("、")
    } else {
        format!("{}、{} 等 {} 项", names[0], names[1], names.len())
    }
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
}

fn image_format_from_name(name: &str) -> Option<ImageFormat> {
    let lower = name.to_lowercase();
    if lower.ends_with(".png") {
        Some(ImageFormat::Png)
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageFormat::Jpeg)
    } else if lower.ends_with(".webp") {
        Some(ImageFormat::Webp)
    } else if lower.ends_with(".gif") {
        Some(ImageFormat::Gif)
    } else if lower.ends_with(".bmp") {
        Some(ImageFormat::Bmp)
    } else {
        None
    }
}

/// 预览文本截断（避免超大文本拖垮渲染）。
fn truncate_preview(text: &str) -> String {
    const MAX_CHARS: usize = 200_000;
    if text.chars().count() > MAX_CHARS {
        let truncated: String = text.chars().take(MAX_CHARS).collect();
        format!("{truncated}\n\n……（内容过长，仅显示前 {MAX_CHARS} 字符）")
    } else {
        text.to_string()
    }
}

fn kind_icon(kind: FileKind) -> IconName {
    match kind {
        FileKind::Dir => IconName::Folder,
        FileKind::Symlink => IconName::ExternalLink,
        FileKind::File => IconName::File,
        FileKind::Other => IconName::File,
    }
}

/// 设备条目排序比较（目录优先 → 选定字段）。
fn sort_cmp_device(
    a: &FileEntry,
    b: &FileEntry,
    field: SortField,
    dirs_first: bool,
) -> std::cmp::Ordering {
    if dirs_first && (a.kind == FileKind::Dir) != (b.kind == FileKind::Dir) {
        return if a.kind == FileKind::Dir {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        };
    }
    match field {
        SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        SortField::Size => b.size.cmp(&a.size),
        SortField::Modified => b.modified.cmp(&a.modified),
    }
}

/// 本地条目排序比较（目录优先 → 选定字段）。
fn sort_cmp_local(
    a: &LocalEntry,
    b: &LocalEntry,
    field: SortField,
    dirs_first: bool,
) -> std::cmp::Ordering {
    if dirs_first && (a.kind == FileKind::Dir) != (b.kind == FileKind::Dir) {
        return if a.kind == FileKind::Dir {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        };
    }
    match field {
        SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        SortField::Size => b.size.cmp(&a.size),
        SortField::Modified => b.modified_unix.cmp(&a.modified_unix),
    }
}

impl Render for FileBrowser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let fg = cx.theme().foreground;
        // XP 主题选中行为经典蓝底白字；默认主题 accent_foreground 与 accent 对比色一致
        let accent_fg = cx.theme().accent_foreground;
        let danger = cx.theme().danger;
        let radius = cx.theme().radius;
        let mono_font = cx.theme().mono_font_family.clone();
        let muted_bg = cx.theme().muted;
        let overlay_bg = cx.theme().overlay;
        let xp = theme::is_xp_active(cx);
        // XP 主题统一图标色：文件夹暖金黄 #D99B26，普通文件石板蓝灰 #4A6B82，
        // 消除左右两栏粉/紫/蓝/荧光绿混杂；非 XP 保持原彩色扩展名图标（返工 G3）。
        let dir_icon_color: gpui::Hsla = if xp {
            rgb(0xD99B26).into()
        } else {
            crate::ui::icon_colors::FOLDER
        };
        let xp_file_icon_color: gpui::Hsla = rgb(0x4A6B82).into();
        let warn_bg = gpui::hsla(0.09, 0.85, 0.5, 0.15);

        let device_entries = self.visible_device_entries(cx);
        let local_entries = self.visible_local_entries(cx);

        // ---- 布局计算（返工 R6 阶段 3：隐藏本地栏 / 栏宽拖拽 / 宫格列数） ----
        let show_local_pane = self.show_local_pane;
        let is_grid = self.view_mode == FileViewMode::Grid;
        let win_w = f32::from(window.viewport_size().width);
        let sidebar_w = if self.sidebar_collapsed {
            SIDEBAR_COLLAPSED_W
        } else {
            SIDEBAR_EXPANDED_W
        };
        let content_w = (win_w - sidebar_w - PAGE_PADDING_X).max(200.0);
        // 渲染期按可用宽度钳制（持久化值本身不改，窗口恢复后还原）
        let local_pane_w = if show_local_pane {
            let max_by_content = (content_w - MIN_DEVICE_PANE_W - DIVIDER_WIDTH)
                .clamp(MIN_LOCAL_PANE_W, MAX_LOCAL_PANE_W);
            self.local_pane_width
                .clamp(MIN_LOCAL_PANE_W, max_by_content)
        } else {
            0.0
        };
        let device_pane_w = if show_local_pane {
            (content_w - local_pane_w - DIVIDER_WIDTH).max(120.0)
        } else {
            content_w
        };
        let device_cols = if is_grid {
            grid_columns(device_pane_w)
        } else {
            1
        };
        let local_cols = if is_grid {
            grid_columns(local_pane_w)
        } else {
            1
        };
        let device_row_count = if is_grid {
            device_entries.len().div_ceil(device_cols.max(1))
        } else {
            device_entries.len()
        };
        let local_row_count = if is_grid {
            local_entries.len().div_ceil(local_cols.max(1))
        } else {
            local_entries.len()
        };

        // 同步虚拟列表布局（视图模式/列数/行数变化时重置）
        let device_key = (is_grid, device_cols, device_row_count);
        if self.device_list_key != device_key {
            let row_h = if is_grid {
                GRID_TILE_HEIGHT + GRID_GAP
            } else {
                ROW_HEIGHT
            };
            self.device_list
                .reset_with_uniform_height(device_row_count, px(row_h));
            self.device_list_key = device_key;
        }
        let local_key = (is_grid, local_cols, local_row_count);
        if self.local_list_key != local_key {
            let row_h = if is_grid {
                GRID_TILE_HEIGHT + GRID_GAP
            } else {
                ROW_HEIGHT
            };
            self.local_list
                .reset_with_uniform_height(local_row_count, px(row_h));
            self.local_list_key = local_key;
        }

        let weak = cx.weak_entity();
        let device_path = self.device_path.clone();
        let local_path_text = self.local_path.display().to_string();
        let local_path_for_crumb = self.local_path.clone();
        let loading = self.device_loading;
        let device_error = self.device_error.clone();
        let local_error = self.local_error.clone();
        let device_rows = device_entries.clone();
        let local_rows = local_entries.clone();
        let local_roots = self.local_roots.clone();
        let device_base_path = device_path.clone();
        let no_serial = self.serial.is_none();
        let show_hidden = self.show_hidden;
        let sort_label = self.sort_field.label();

        // ---------- 设备面板 ----------
        let device_pane = {
            let weak_up = weak.clone();
            let weak_refresh = weak.clone();
            let weak_crumb = weak.clone();
            let weak_shortcut = weak.clone();
            let weak_actions = weak.clone();
            let weak_rows = weak.clone();
            let weak_drop_ext = weak.clone();
            let weak_drop_local = weak.clone();
            // 选中集快照：list 闭包在 paint 阶段回调，禁止反向读实体（KI-011），
            // 故在 render 主体（可变借用内）先克隆选中集供行渲染判断。
            let device_selected = self.device_selected.clone();

            let device_list = if is_grid {
                let grid_rows = device_rows.clone();
                let grid_selected = device_selected.clone();
                let grid_base = device_base_path.clone();
                let grid_cols = device_cols.max(1);
                let grid_weak = weak_rows.clone();
                list(self.device_list.clone(), move |ix, _window, _cx| {
                    let start = ix.saturating_mul(grid_cols);
                    if start >= grid_rows.len() {
                        return div().into_any_element();
                    }
                    let end = (start + grid_cols).min(grid_rows.len());
                    let mut row = h_flex().w_full().gap_2().items_start().px_2();
                    for entry in &grid_rows[start..end] {
                        let name = entry.name.clone();
                        let selected = grid_selected.contains(&name);
                        let is_dir = entry.kind == FileKind::Dir;
                        let icon_color = if is_dir {
                            dir_icon_color
                        } else if xp {
                            xp_file_icon_color
                        } else {
                            // 按扩展名彩色（返工 G3）；未知扩展回退中性灰
                            std::path::Path::new(&name)
                                .extension()
                                .and_then(|e| e.to_str())
                                .and_then(crate::ui::icon_colors::color_for_extension)
                                .unwrap_or(muted_fg)
                        };
                        let click_weak = grid_weak.clone();
                        let click_name = name.clone();
                        // 多选拖拽（返工 G2）：负载携带全部选中条目
                        let drag_payload =
                            if grid_selected.len() > 1 && grid_selected.contains(&name) {
                                let mut remote_paths = Vec::new();
                                let mut is_dirs = Vec::new();
                                for e in grid_rows.iter().filter(|e| grid_selected.contains(&e.name)) {
                                    remote_paths.push(device_path_join(&grid_base, &e.name));
                                    is_dirs.push(e.kind == FileKind::Dir);
                                }
                                DeviceDragPayload { remote_paths, is_dirs }
                            } else {
                                DeviceDragPayload {
                                    remote_paths: vec![device_path_join(&grid_base, &name)],
                                    is_dirs: vec![is_dir],
                                }
                            };
                        let size_text = if is_dir {
                            String::new()
                        } else {
                            human_size(entry.size)
                        };
                        row = row.child(
                            v_flex()
                                .id(SharedString::from(format!("dev-grid-{name}")))
                                .flex_1()
                                .min_w_0()
                                .h(px(GRID_TILE_HEIGHT))
                                .p_2()
                                .gap_1()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .cursor_pointer()
                                .when(selected, |this| this.bg(accent))
                                .hover(move |style| style.bg(muted_bg))
                                .on_click(move |event, window, cx| {
                                    let _ = click_weak.update(cx, |browser, cx| {
                                        browser.device_click(click_name.clone(), event, window, cx)
                                    });
                                })
                                .on_drag(
                                    drag_payload,
                                    move |payload, _point, _window, cx| cx.new(|_| payload.clone()),
                                )
                                .child(
                                    Icon::new(kind_icon(entry.kind))
                                        .size(px(28.))
                                        .text_color(if selected { accent_fg } else { icon_color }),
                                )
                                .child(
                                    Label::new(name)
                                        .text_xs()
                                        .text_color(if selected { accent_fg } else { fg })
                                        .w_full()
                                        .text_center()
                                        .truncate(),
                                )
                                .child(
                                    Label::new(size_text)
                                        .text_xs()
                                        .text_center()
                                        .text_color(if selected { accent_fg } else { muted_fg }),
                                ),
                        );
                    }
                    // 补齐末行空位，保持各列等宽
                    for _ in end..(start + grid_cols) {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    row.into_any_element()
                })
                .size_full()
            } else {
                list(self.device_list.clone(), move |ix, _window, _cx| {
                    let Some(entry) = device_rows.get(ix) else {
                        return div().into_any_element();
                    };
                    let name = entry.name.clone();
                    let selected = device_selected.contains(&name);
                    let is_dir = entry.kind == FileKind::Dir;
                    let size_text = if is_dir {
                        String::new()
                    } else {
                        human_size(entry.size)
                    };
                    let modified = entry.modified.clone();
                    let icon_color = if is_dir {
                        dir_icon_color
                    } else if xp {
                        xp_file_icon_color
                    } else {
                        // 按扩展名彩色（返工 G3）；未知扩展回退中性灰
                        std::path::Path::new(&name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .and_then(crate::ui::icon_colors::color_for_extension)
                            .unwrap_or(muted_fg)
                    };

                    let click_weak = weak_rows.clone();
                    let click_name = name.clone();
                    // 多选拖拽（返工 G2）：当前行属于多选集时，负载携带**全部**
                    // 选中条目；否则只带当前行。此前恒为单条目导致多选拖拽只传第一个。
                    let drag_payload = if device_selected.len() > 1 && device_selected.contains(&name) {
                        let mut remote_paths = Vec::new();
                        let mut is_dirs = Vec::new();
                        for e in device_rows.iter().filter(|e| device_selected.contains(&e.name)) {
                            remote_paths.push(device_path_join(&device_base_path, &e.name));
                            is_dirs.push(e.kind == FileKind::Dir);
                        }
                        DeviceDragPayload { remote_paths, is_dirs }
                    } else {
                        DeviceDragPayload {
                            remote_paths: vec![device_path_join(&device_base_path, &name)],
                            is_dirs: vec![is_dir],
                        }
                    };

                    h_flex()
                        .id(SharedString::from(format!("dev-row-{name}")))
                        .h(px(ROW_HEIGHT))
                        .w_full()
                        .px_2()
                        .gap_2()
                        .items_center()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(accent))
                        .on_click(move |event, window, cx| {
                            let _ = click_weak.update(cx, |browser, cx| {
                                browser.device_click(click_name.clone(), event, window, cx)
                            });
                        })
                        // 拖拽设备条目 → 可拖到本地栏下载（预览实体直接克隆负载）
                        .on_drag(
                            drag_payload,
                            move |payload, _point, _window, cx| cx.new(|_| payload.clone()),
                        )
                        .child(
                            Icon::new(kind_icon(entry.kind))
                                .small()
                                .text_color(if selected { accent_fg } else { icon_color }),
                        )
                        .child(
                            Label::new(name)
                                .text_sm()
                                .text_color(if selected { accent_fg } else { fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            Label::new(size_text)
                                .text_xs()
                                .text_color(if selected { accent_fg } else { muted_fg }),
                        )
                        .child(
                            Label::new(modified)
                                .text_xs()
                                .text_color(if selected { accent_fg } else { muted_fg })
                                .w(px(120.)),
                        )
                        .into_any_element()
                })
                .size_full()
            };

            v_flex()
                .flex_1()
                .min_w(px(200.))
                .h_full()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .bg(theme_bg)
                // 面板标题
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(Icon::new(IconName::Smartphone).small().text_color(muted_fg))
                        .child(
                            Label::new("Android 设备")
                                .text_sm()
                                .font_semibold()
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            Label::new(format!("{} 项", device_entries.len()))
                                .text_xs()
                                .text_color(muted_fg),
                        ),
                )
                // 导航行：返回上级 + 刷新 + 快捷路径下拉
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            Button::new("device-up")
                                .ghost()
                                .small()
                                .icon(IconName::ArrowLeft)
                                .tooltip("返回上级")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_up.update(cx, |b, cx| b.device_up(window, cx));
                                }),
                        )
                        .child(
                            Button::new("device-refresh")
                                .ghost()
                                .small()
                                .icon(IconName::RefreshCw)
                                .tooltip("刷新")
                                .disabled(loading)
                                .on_click(move |_, _, cx| {
                                    let _ = weak_refresh.update(cx, |b, cx| b.reload_device(cx));
                                }),
                        )
                        .child(
                            Button::new("device-shortcuts")
                                .ghost()
                                .small()
                                .icon(IconName::Star)
                                .label("快捷路径")
                                .dropdown_caret(true)
                                .dropdown_menu(move |menu: PopupMenu, _, _| {
                                    let mut menu = menu.min_w(px(280.));
                                    for path in DEVICE_SHORTCUTS.iter() {
                                        let weak = weak_shortcut.clone();
                                        let path_owned = path.to_string();
                                        menu = menu.item(
                                            PopupMenuItem::new(path_owned.clone()).on_click(
                                                move |_, window, cx| {
                                                    let _ = weak.update(cx, |b, cx| {
                                                        b.device_goto(&path_owned, window, cx)
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }),
                        ),
                )
                // 面包屑（Android Studio 风格，每段可点）
                // KI-014：overflow_x_scrollbar 的 Scrollable 包装根节点是 size_full，
                // 在 v_flex 中会索要 100% 面板高度并把文件列表挤没，必须显式限定行高。
                .child(
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px_2()
                        .py_0p5()
                        .gap_0p5()
                        .items_center()
                        .overflow_x_scrollbar()
                        .children(
                            device_path_breadcrumbs(&device_path)
                                .into_iter()
                                .enumerate()
                                .map(|(ix, (label, full_path))| {
                                    let weak = weak_crumb.clone();
                                    let full_path = full_path.clone();
                                    let is_last =
                                        ix == device_path_breadcrumbs(&device_path).len() - 1;
                                    let crumb_label = if label.is_empty() { "/" } else { &label };
                                    h_flex()
                                        .gap_0p5()
                                        .items_center()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "crumb-{ix}-{full_path}"
                                            )))
                                            .ghost()
                                            .small()
                                            .label(crumb_label.to_string())
                                            .when(is_last, |this| this.font_semibold())
                                            .on_click(move |_, window, cx| {
                                                let _ = weak.update(cx, |b, cx| {
                                                    b.device_goto(&full_path, window, cx)
                                                });
                                            }),
                                        )
                                        .when(!is_last, |this| {
                                            this.child(
                                                Icon::new(IconName::ChevronRight)
                                                    .small()
                                                    .text_color(muted_fg),
                                            )
                                        })
                                }),
                        ),
                )
                // 路径输入框（自由跳转）+ 搜索
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    crate::ui::theme::xp_input(Input::new(&self.device_path_input), cx)
                                        .small()
                                        .cleanable(true),
                                ),
                        )
                        .child(
                            div()
                                .w(px(150.))
                                .child(crate::ui::theme::xp_input(Input::new(&self.device_filter), cx).small().cleanable(true)),
                        ),
                )
                // 操作按钮行
                .child({
                    let w1 = weak_actions.clone();
                    let w2 = weak_actions.clone();
                    let w3 = weak_actions.clone();
                    let w4 = weak_actions;
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            Button::new("device-new-dir")
                                .ghost()
                                .small()
                                .icon(IconName::Plus)
                                .tooltip("新建文件夹")
                                .on_click(move |_, window, cx| {
                                    let _ = w1.update(cx, |b, cx| {
                                        b.open_new_device_dir_dialog(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("device-rename")
                                .ghost()
                                .small()
                                .icon(IconName::Pencil)
                                .tooltip("重命名（选中单个条目）")
                                .on_click(move |_, window, cx| {
                                    let _ = w2.update(cx, |b, cx| {
                                        b.open_rename_device_dialog(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("device-delete")
                                .ghost()
                                .small()
                                .icon(IconName::Trash)
                                .tooltip("删除（二次确认）")
                                .on_click(move |_, window, cx| {
                                    let _ = w3.update(cx, |b, cx| {
                                        b.confirm_delete_device(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("device-sha256")
                                .ghost()
                                .small()
                                .icon(IconName::Hash)
                                .tooltip("计算选中文件的 SHA-256")
                                .on_click(move |_, window, cx| {
                                    let _ = w4.update(cx, |b, cx| {
                                        b.sha256_device_selected(window, cx)
                                    });
                                }),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new("← 可拖入本地文件/文件夹上传")
                                .text_xs()
                                .text_color(muted_fg),
                        )
                })
                // 错误提示
                .when_some(device_error, |this, err| {
                    this.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_start()
                            .bg(warn_bg)
                            .child(
                                Icon::new(IconName::CircleAlert)
                                    .small()
                                    .text_color(danger)
                                    .mt(px(2.)),
                            )
                            .child(
                                Label::new(err.to_string())
                                    .text_xs()
                                    .text_color(danger)
                                    .flex_1()
                                    .min_w_0(),
                            ),
                    )
                })
                // 文件列表（虚拟滚动）；带 id 以注册 hitbox 接收拖放
                .child(
                    div()
                        .id("device-file-list-area")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        .child(device_list)
                        // 虚拟列表滚动条（ListState 实现 ScrollbarHandle，叠加在列表右侧；
                        // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                        // 必须包一层 absolute + inset_0：Scrollbar 元素自身是 absolute
                        // 宽高 100% 且无 inset，裸 div 父容器是 block 布局，静态位置会落
                        // 在前一个占满高度的列表之后（右下角），滚动条只剩角落一小截。
                        .child(
                            div().absolute().inset_0().child(
                                Scrollbar::vertical(&self.device_list)
                                    .id("device-file-vscroll")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                        )
                        // 外部文件拖入 → 上传
                        .on_drop(move |paths: &ExternalPaths, window, cx| {
                            let _ = weak_drop_ext.update(cx, |b, cx| {
                                b.drop_upload_external(paths, window, cx)
                            });
                        })
                        // 本地行拖入 → 上传
                        .on_drop(move |payload: &LocalDragPayload, window, cx| {
                            let _ = weak_drop_local.update(cx, |b, cx| {
                                b.drop_upload_local(payload, window, cx)
                            });
                        }),
                )
                // 状态栏
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_t_1()
                        .border_color(border)
                        .child(
                            Label::new(if loading {
                                "加载中…".to_string()
                            } else {
                                device_path
                            })
                            .text_xs()
                            .text_color(muted_fg)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                        ),
                )
        };

        // ---------- 本地面板 ----------
        let local_pane = {
            let weak_up = weak.clone();
            let weak_refresh = weak.clone();
            let weak_crumb = weak.clone();
            let weak_roots = weak.clone();
            let weak_actions = weak.clone();
            let weak_rows = weak.clone();
            let weak_drop_device = weak.clone();
            // 选中集快照（同设备面板理由，KI-011）
            let local_selected = self.local_selected.clone();

            let local_list = if is_grid {
                let grid_rows = local_rows.clone();
                let grid_selected = local_selected.clone();
                let grid_cols = local_cols.max(1);
                let grid_weak = weak_rows.clone();
                list(self.local_list.clone(), move |ix, _window, _cx| {
                    let start = ix.saturating_mul(grid_cols);
                    if start >= grid_rows.len() {
                        return div().into_any_element();
                    }
                    let end = (start + grid_cols).min(grid_rows.len());
                    let mut row = h_flex().w_full().gap_2().items_start().px_2();
                    for entry in &grid_rows[start..end] {
                        let name = entry.name.clone();
                        let selected = grid_selected.contains(&name);
                        let is_dir = entry.kind == FileKind::Dir;
                        let icon_color = if is_dir {
                            dir_icon_color
                        } else if xp {
                            xp_file_icon_color
                        } else {
                            std::path::Path::new(&name)
                                .extension()
                                .and_then(|e| e.to_str())
                                .and_then(crate::ui::icon_colors::color_for_extension)
                                .unwrap_or(muted_fg)
                        };
                        let click_weak = grid_weak.clone();
                        let click_name = name.clone();
                        let drag_payload =
                            if grid_selected.len() > 1 && grid_selected.contains(&name) {
                                LocalDragPayload {
                                    local_paths: grid_rows
                                        .iter()
                                        .filter(|e| grid_selected.contains(&e.name))
                                        .map(|e| e.path.clone())
                                        .collect(),
                                }
                            } else {
                                LocalDragPayload {
                                    local_paths: vec![entry.path.clone()],
                                }
                            };
                        let size_text = if is_dir {
                            String::new()
                        } else {
                            human_size(entry.size)
                        };
                        row = row.child(
                            v_flex()
                                .id(SharedString::from(format!("loc-grid-{name}")))
                                .flex_1()
                                .min_w_0()
                                .h(px(GRID_TILE_HEIGHT))
                                .p_2()
                                .gap_1()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .cursor_pointer()
                                .when(selected, |this| this.bg(accent))
                                .hover(move |style| style.bg(muted_bg))
                                .on_click(move |event, window, cx| {
                                    let _ = click_weak.update(cx, |browser, cx| {
                                        browser.local_click(click_name.clone(), event, window, cx)
                                    });
                                })
                                .on_drag(
                                    drag_payload,
                                    move |payload, _point, _window, cx| cx.new(|_| payload.clone()),
                                )
                                .child(
                                    Icon::new(kind_icon(entry.kind))
                                        .size(px(28.))
                                        .text_color(if selected { accent_fg } else { icon_color }),
                                )
                                .child(
                                    Label::new(name)
                                        .text_xs()
                                        .text_color(if selected { accent_fg } else { fg })
                                        .w_full()
                                        .text_center()
                                        .truncate(),
                                )
                                .child(
                                    Label::new(size_text)
                                        .text_xs()
                                        .text_center()
                                        .text_color(if selected { accent_fg } else { muted_fg }),
                                ),
                        );
                    }
                    for _ in end..(start + grid_cols) {
                        row = row.child(div().flex_1().min_w_0());
                    }
                    row.into_any_element()
                })
                .size_full()
            } else {
                list(self.local_list.clone(), move |ix, _window, _cx| {
                    let Some(entry) = local_rows.get(ix) else {
                        return div().into_any_element();
                    };
                    let name = entry.name.clone();
                    let selected = local_selected.contains(&name);
                    let is_dir = entry.kind == FileKind::Dir;
                    let size_text = if is_dir {
                        String::new()
                    } else {
                        human_size(entry.size)
                    };
                    let modified = format_unix_time(entry.modified_unix);
                    let icon_color = if is_dir {
                        dir_icon_color
                    } else if xp {
                        xp_file_icon_color
                    } else {
                        // 按扩展名彩色（返工 G3）；未知扩展回退中性灰
                        std::path::Path::new(&name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .and_then(crate::ui::icon_colors::color_for_extension)
                            .unwrap_or(muted_fg)
                    };

                    let click_weak = weak_rows.clone();
                    let click_name = name.clone();
                    // 多选拖拽（返工 G2）：当前行属于多选集时，负载携带全部选中条目
                    let drag_payload = if local_selected.len() > 1 && local_selected.contains(&name) {
                        LocalDragPayload {
                            local_paths: local_rows
                                .iter()
                                .filter(|e| local_selected.contains(&e.name))
                                .map(|e| e.path.clone())
                                .collect(),
                        }
                    } else {
                        LocalDragPayload {
                            local_paths: vec![entry.path.clone()],
                        }
                    };

                    h_flex()
                        .id(SharedString::from(format!("loc-row-{name}")))
                        .h(px(ROW_HEIGHT))
                        .w_full()
                        .px_2()
                        .gap_2()
                        .items_center()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(accent))
                        .on_click(move |event, window, cx| {
                            let _ = click_weak.update(cx, |browser, cx| {
                                browser.local_click(click_name.clone(), event, window, cx)
                            });
                        })
                        // 拖拽本地条目 → 可拖到设备栏上传（预览实体直接克隆负载）
                        .on_drag(
                            drag_payload,
                            move |payload, _point, _window, cx| cx.new(|_| payload.clone()),
                        )
                        .child(
                            Icon::new(kind_icon(entry.kind))
                                .small()
                                .text_color(if selected { accent_fg } else { icon_color }),
                        )
                        .child(
                            Label::new(name)
                                .text_sm()
                                .text_color(if selected { accent_fg } else { fg })
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            Label::new(size_text)
                                .text_xs()
                                .text_color(if selected { accent_fg } else { muted_fg }),
                        )
                        .child(
                            Label::new(modified)
                                .text_xs()
                                .text_color(if selected { accent_fg } else { muted_fg })
                                .w(px(120.)),
                        )
                        .into_any_element()
                })
                .size_full()
            };

            v_flex()
                .w(px(local_pane_w))
                .flex_none()
                .h_full()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .bg(theme_bg)
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(Icon::new(IconName::HardDrive).small().text_color(muted_fg))
                        .child(
                            Label::new("电脑")
                                .text_sm()
                                .font_semibold()
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            Label::new(format!("{} 项", local_entries.len()))
                                .text_xs()
                                .text_color(muted_fg),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            Button::new("local-up")
                                .ghost()
                                .small()
                                .icon(IconName::ArrowLeft)
                                .tooltip("返回上级")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_up.update(cx, |b, cx| b.local_up(window, cx));
                                }),
                        )
                        .child(
                            Button::new("local-refresh")
                                .ghost()
                                .small()
                                .icon(IconName::RefreshCw)
                                .tooltip("刷新")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_refresh.update(cx, |b, cx| {
                                        b.reload_local();
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("local-roots")
                                .ghost()
                                .small()
                                .icon(IconName::FolderOpen)
                                .label("常用位置")
                                .dropdown_caret(true)
                                .dropdown_menu(move |menu: PopupMenu, _, _| {
                                    let mut menu = menu.min_w(px(300.)).max_h(px(400.)).scrollable(true);
                                    for (label, path) in local_roots.iter() {
                                        let weak = weak_roots.clone();
                                        let path = path.clone();
                                        let label = label.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(label).on_click(
                                                move |_, window, cx| {
                                                    let _ = weak.update(cx, |b, cx| {
                                                        b.local_goto_path(path.clone(), window, cx)
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }),
                        ),
                )
                // 面包屑（KI-014：必须限定行高，否则 Scrollable 包装会撑满面板）
                .child(
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px_2()
                        .py_0p5()
                        .gap_0p5()
                        .items_center()
                        .overflow_x_scrollbar()
                        .children({
                            let crumbs = local_breadcrumbs(&local_path_for_crumb);
                            let last_ix = crumbs.len().saturating_sub(1);
                            crumbs.into_iter().enumerate().map(move |(ix, (label, path))| {
                                let weak = weak_crumb.clone();
                                let is_last = ix == last_ix;
                                h_flex()
                                    .gap_0p5()
                                    .items_center()
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "loc-crumb-{ix}-{}",
                                            path.display()
                                        )))
                                        .ghost()
                                        .small()
                                        .label(label)
                                        .when(is_last, |this| this.font_semibold())
                                        .on_click(move |_, window, cx| {
                                            let _ = weak.update(cx, |b, cx| {
                                                b.local_goto_path(path.clone(), window, cx)
                                            });
                                        }),
                                    )
                                    .when(!is_last, |this| {
                                        this.child(
                                            Icon::new(IconName::ChevronRight)
                                                .small()
                                                .text_color(muted_fg),
                                        )
                                    })
                            })
                        }),
                )
                // 路径输入框 + 搜索
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(crate::ui::theme::xp_input(Input::new(&self.local_path_input), cx).small().cleanable(true)),
                        )
                        .child(
                            div()
                                .w(px(150.))
                                .child(crate::ui::theme::xp_input(Input::new(&self.local_filter), cx).small().cleanable(true)),
                        ),
                )
                .child({
                    let w1 = weak_actions.clone();
                    let w2 = weak_actions.clone();
                    let w3 = weak_actions.clone();
                    let w4 = weak_actions.clone();
                    let w5 = weak_actions;
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            Button::new("local-new-dir")
                                .ghost()
                                .small()
                                .icon(IconName::Plus)
                                .tooltip("新建文件夹")
                                .on_click(move |_, window, cx| {
                                    let _ = w1.update(cx, |b, cx| {
                                        b.open_new_local_dir_dialog(window, cx)
                                    });
                                }),
                        )
                        // 本地重命名（返工 G1：与设备端能力对齐）
                        .child(
                            Button::new("local-rename")
                                .ghost()
                                .small()
                                .icon(IconName::Pencil)
                                .tooltip("重命名（选中单个条目）")
                                .on_click(move |_, window, cx| {
                                    let _ = w2.update(cx, |b, cx| {
                                        b.open_rename_local_dialog(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("local-delete")
                                .ghost()
                                .small()
                                .icon(IconName::Trash)
                                .tooltip("删除（二次确认）")
                                .on_click(move |_, window, cx| {
                                    let _ = w3.update(cx, |b, cx| {
                                        b.confirm_delete_local(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("local-sha256")
                                .ghost()
                                .small()
                                .icon(IconName::Hash)
                                .tooltip("计算选中文件的 SHA-256")
                                .on_click(move |_, window, cx| {
                                    let _ = w4.update(cx, |b, cx| {
                                        b.sha256_local_selected(window, cx)
                                    });
                                }),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new("拖到右侧可上传 →")
                                .text_xs()
                                .text_color(muted_fg),
                        )
                        .child(
                            Button::new("upload-selected")
                                .small()
                                .outline()
                                .flex_shrink_0()
                                .icon(IconName::ArrowUpFromLine)
                                .tooltip("上传选中文件/文件夹到右侧当前目录")
                                .on_click(move |_, window, cx| {
                                    let _ = w5.update(cx, |b, cx| b.upload_selected(window, cx));
                                }),
                        )
                })
                .when_some(local_error, |this, err| {
                    this.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_start()
                            .bg(warn_bg)
                            .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                            .child(
                                Label::new(err.to_string())
                                    .text_xs()
                                    .text_color(danger)
                                    .flex_1()
                                    .min_w_0(),
                            ),
                    )
                })
                // 文件列表（虚拟滚动）；带 id 以接收设备条目拖放（下载）
                .child(
                    div()
                        .id("local-file-list-area")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        .child(local_list)
                        // 虚拟列表滚动条（ListState 实现 ScrollbarHandle，叠加在列表右侧；
                        // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                        // 必须包一层 absolute + inset_0（原因同设备栏滚动条）。
                        .child(
                            div().absolute().inset_0().child(
                                Scrollbar::vertical(&self.local_list)
                                    .id("local-file-vscroll")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                        )
                        .on_drop(move |payload: &DeviceDragPayload, window, cx| {
                            let _ = weak_drop_device.update(cx, |b, cx| {
                                b.drop_download_device(payload, window, cx)
                            });
                        }),
                )
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .items_center()
                        .border_t_1()
                        .border_color(border)
                        .child(
                            Label::new(local_path_text)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
        };

        // ---------- 顶部工具条 ----------
        let top_bar = {
            let weak_hidden = weak.clone();
            let weak_sort = weak.clone();
            let weak_download = weak.clone();
            let weak_toggle_local = weak.clone();
            let weak_toggle_view = weak.clone();
            let bar_inner = h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(Label::new("文件管理").text_xl().font_semibold())
                .child(
                    Button::new("download-selected")
                        .small()
                        .outline()
                        .icon(IconName::ArrowDownToLine)
                        .label("下载到本地")
                        .tooltip("下载右侧选中文件/文件夹到左侧当前目录")
                        .on_click(move |_, window, cx| {
                            let _ = weak_download.update(cx, |b, cx| {
                                b.download_selected(window, cx)
                            });
                        }),
                )
                .child(div().flex_1())
                // 返工 R6 阶段 3：显示/隐藏本地文件栏
                .child(
                    Button::new("toggle-local-pane")
                        .small()
                        .ghost()
                        .icon(IconName::PanelLeft)
                        .label(if show_local_pane {
                            "隐藏本地栏"
                        } else {
                            "显示本地栏"
                        })
                        .tooltip("切换本地文件栏显示/隐藏")
                        .on_click(move |_, _, cx| {
                            let _ = weak_toggle_local.update(cx, |b, cx| b.toggle_local_pane(cx));
                        }),
                )
                // 返工 R6 阶段 3：列表 ↔ 宫格视图（设备端与本地同时生效）
                .child(
                    Button::new("toggle-view-mode")
                        .small()
                        .ghost()
                        .icon(if is_grid {
                            IconName::List
                        } else {
                            IconName::LayoutGrid
                        })
                        .label(if is_grid { "列表视图" } else { "宫格视图" })
                        .tooltip("切换列表/宫格视图")
                        .on_click(move |_, _, cx| {
                            let _ = weak_toggle_view.update(cx, |b, cx| b.toggle_view_mode(cx));
                        }),
                )
                .child(
                    Button::new("toggle-hidden")
                        .small()
                        .ghost()
                        .icon(if show_hidden {
                            IconName::Eye
                        } else {
                            IconName::EyeOff
                        })
                        .label(if show_hidden { "隐藏点文件" } else { "显示点文件" })
                        .on_click(move |_, _, cx| {
                            let _ = weak_hidden.update(cx, |b, cx| b.toggle_hidden(cx));
                        }),
                )
                .child(
                    Button::new("cycle-sort")
                        .small()
                        .ghost()
                        .icon(IconName::SortAscending)
                        .label(format!("排序：{sort_label}"))
                        .on_click(move |_, _, cx| {
                            let _ = weak_sort.update(cx, |b, cx| b.cycle_sort(cx));
                        }),
                );
            // XP 主题：顶部操作工具栏统一包裹在浅象牙色容器中，底部 1px 暖灰
            // 分隔线，避免按钮直接裸露在米黄页面底色上与下方双栏面板衔接生硬。
            if xp {
                v_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(0xACA899))
                    .bg(rgb(0xF5F3E6))
                    .child(bar_inner)
                    .into_any_element()
            } else {
                bar_inner.into_any_element()
            }
        };

        // ---------- 预览浮层 ----------
        let preview_overlay = match &self.preview {
            Preview::None => None,
            Preview::Loading(name) => Some(
                v_flex()
                    .gap_2()
                    .items_center()
                    .child(gpui_kit::component::spinner::Spinner::new())
                    .child(Label::new(format!("正在加载预览：{name}")).text_sm())
                    .into_any_element(),
            ),
            Preview::Text { name, content } => {
                let weak_close = weak.clone();
                Some(
                    v_flex()
                        .w(px(720.))
                        .max_h(px(560.))
                        .gap_2()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    Label::new(name.clone())
                                        .font_semibold()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(
                                    Button::new("close-preview")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ =
                                                weak_close.update(cx, |b, cx| b.close_preview(cx));
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .p_3()
                                .rounded_md()
                                .bg(muted_bg)
                                .overflow_y_scrollbar()
                                .child(div().text_xs().font_family(mono_font).child(content.clone())),
                        )
                        .into_any_element(),
                )
            }
            Preview::Editor(ed) => {
                let weak_close = weak.clone();
                let weak_save = weak.clone();
                let state = ed.state.clone();
                let search_state = ed.state.clone();
                let saving = ed.saving;
                let dirty = ed.dirty;
                let title = match &ed.target {
                    EditTarget::Local(_) => format!("{}（本地）", ed.name),
                    EditTarget::Device { serial, .. } => format!("{}（设备 {serial}）", ed.name),
                };
                Some(
                    v_flex()
                        .w(px(860.))
                        .h(px(580.))
                        .gap_2()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    Label::new(title)
                                        .font_semibold()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .when(dirty, |this| {
                                    this.child(Label::new("● 未保存").text_xs().text_color(danger))
                                })
                                .child(
                                    Button::new("editor-search")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Search)
                                        .label("搜索")
                                        .tooltip("在文本中搜索（Ctrl+F / Cmd+F）")
                                        .on_click(move |_, _, cx| {
                                            search_state.update(cx, |state, cx| {
                                                state.open_search(false, cx)
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("editor-save")
                                        .small()
                                        .outline()
                                        .icon(IconName::Save)
                                        .label(if saving { "保存中…" } else { "保存" })
                                        .disabled(saving)
                                        .tooltip("保存回写（设备端文件覆盖前二次确认）")
                                        .on_click(move |_, window, cx| {
                                            let _ = weak_save.update(cx, |b, cx| {
                                                b.request_save_editor(window, cx)
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("close-preview-editor")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .on_click(move |_, window, cx| {
                                            let _ = weak_close.update(cx, |b, cx| {
                                                b.request_close_preview(window, cx)
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .child(Textarea::new(&state).small().h_full()),
                        )
                        .into_any_element(),
                )
            }
            Preview::Image { name, image } => {
                let weak_close = weak.clone();
                Some(
                    v_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    Label::new(name.clone())
                                        .font_semibold()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                )
                                .child(
                                    Button::new("close-preview-img")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ =
                                                weak_close.update(cx, |b, cx| b.close_preview(cx));
                                        }),
                                ),
                        )
                        .child(img(image.clone()).max_w(px(680.)).max_h(px(520.)))
                        .into_any_element(),
                )
            }
            Preview::Error { message } => {
                let weak_close = weak.clone();
                Some(
                    v_flex()
                        .w(px(480.))
                        .gap_2()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .child(Label::new("无法预览").font_semibold().flex_1())
                                .child(
                                    Button::new("close-preview-err")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ =
                                                weak_close.update(cx, |b, cx| b.close_preview(cx));
                                        }),
                                ),
                        )
                        .child(Label::new(message.to_string()).text_sm().text_color(danger))
                        .into_any_element(),
                )
            }
        };

        let page = v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(top_bar)
            .when(no_serial, |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .rounded_md()
                        .bg(warn_bg)
                        .child(Icon::new(IconName::TriangleAlert).small())
                        .child(
                            Label::new(
                                "当前没有在线设备：设备侧功能不可用。可在顶部工具栏切换设备，或在「设备管理」连接设备。",
                            )
                            .text_sm(),
                        ),
                )
            })
            .child({
                let mut panes = h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .gap_0()
                    .items_stretch();
                if show_local_pane {
                    panes = panes
                        .child(local_pane)
                        .child(pane_resize_handle(weak.clone(), local_pane_w, border))
                        .child(device_pane);
                } else {
                    panes = panes.child(device_pane);
                }
                panes
            });

        // 预览浮层：绝对定位覆盖整页
        match preview_overlay {
            Some(overlay) => div()
                .size_full()
                .relative()
                .child(page)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(overlay_bg)
                        .rounded(radius)
                        .child(
                            v_flex()
                                .p_4()
                                .rounded_lg()
                                .border_1()
                                .border_color(border)
                                .bg(theme_bg)
                                .child(overlay),
                        ),
                ),
            None => div().size_full().child(page),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_local_pane_width, grid_columns, pane_width_from_drag, transfer_queue_message,
    };

    #[test]
    fn 本地栏宽度钳制() {
        assert_eq!(clamp_local_pane_width(480.0), 480.0);
        assert_eq!(clamp_local_pane_width(10.0), 240.0);
        assert_eq!(clamp_local_pane_width(9999.0), 720.0);
        // 非有限值回退默认宽度
        assert_eq!(clamp_local_pane_width(f32::NAN), 480.0);
    }

    #[test]
    fn 栏宽拖拽增量与钳制() {
        // 起点 500 起始宽 480：右移 40 → 520；左移 40 → 440（实时跟随）
        assert_eq!(pane_width_from_drag(480.0, 500.0, 540.0), 520.0);
        assert_eq!(pane_width_from_drag(480.0, 500.0, 460.0), 440.0);
        // 越界钳制
        assert_eq!(pane_width_from_drag(480.0, 500.0, 2000.0), 720.0);
        assert_eq!(pane_width_from_drag(480.0, 500.0, 0.0), 240.0);
    }

    #[test]
    fn 宫格列数计算() {
        // 栏宽 1000：(986 + 8) / (96 + 8) = 9.55 → 9 列
        assert_eq!(grid_columns(1000.0), 9);
        // 极窄栏宽至少 1 列
        assert_eq!(grid_columns(40.0), 1);
        // 宽 500：(486 + 8) / 104 = 4.75 → 4 列
        assert_eq!(grid_columns(500.0), 4);
    }

    #[test]
    fn 入队消息组装_常规() {
        let msg = transfer_queue_message(
            "上传",
            &[("gkd.apk".to_string(), false), ("photos".to_string(), true)],
            "D:/app",
            "[172.16.14.7:5555]:/sdcard/Download",
        );
        assert_eq!(
            msg,
            "上传 gkd.apk、photos（目录）：D:/app → [172.16.14.7:5555]:/sdcard/Download"
        );
    }

    #[test]
    fn 入队消息组装_超量折叠() {
        let items: Vec<(String, bool)> =
            (1..=8).map(|i| (format!("f{i}.txt"), false)).collect();
        let msg = transfer_queue_message("下载", &items, "[dev]:/sdcard", "D:/dl");
        assert!(msg.contains("f1.txt"), "{msg}");
        assert!(msg.contains("f5.txt"), "{msg}");
        assert!(!msg.contains("f6.txt"), "超出 5 项应折叠：{msg}");
        assert!(msg.contains("…等共 8 项"), "{msg}");
    }
}
