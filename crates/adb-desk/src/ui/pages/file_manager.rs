// 模块 B：Android 文件管理器（第三阶段）。
//
// 双栏布局：左侧电脑本地文件系统，右侧 Android 设备文件系统。
// - 懒创建：Root 首次渲染本页面时才创建 FileBrowser 实体并加载目录（约束 3.4-10）；
// - 列表使用 gpui ListState + list() 虚拟滚动（与 Sidebar 同款），支撑大量条目；
// - 设备操作全部经 FileManagerService → AdbService（argv 数组 + quote_device_arg）；
// - 删除等危险操作 AlertDialog 二次确认（约束 3.5-2）；
// - 权限错误按 domain::file 分类给中文解释（约束 3.5-4/6）；
// - 渲染纪律（KI-011）：本实体自渲染，事件回调经 WeakEntity 更新自身，无跨实体反向读取。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, ExternalPaths, Image,
    ImageFormat, IntoElement, ListAlignment, ListState, ParentElement as _, Render,
    InteractiveElement as _, SharedString, StatefulInteractiveElement as _, Subscription,
    Styled as _, Window, div, img, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::file::{
    device_path_join, device_path_parent, format_unix_time, human_size, normalize_device_path,
    FileEntry, FileKind, LocalEntry,
};
use crate::services::file_service::{self, FileManagerService};
use crate::services::transfer::TransferCenter;

/// 设备端预设快捷路径。
const DEVICE_SHORTCUTS: [&str; 4] = [
    "/sdcard/",
    "/sdcard/Download/",
    "/sdcard/Android/data/",
    "/data/local/tmp/",
];

/// 行高（虚拟列表统一行高）。
const ROW_HEIGHT: f32 = 30.0;

/// 文本预览大小上限（1MB，与设备端 cat 输出缓冲匹配）。
const MAX_TEXT_PREVIEW: u64 = 1024 * 1024;
/// 图片预览大小上限（8MB）。
const MAX_IMAGE_PREVIEW: u64 = 8 * 1024 * 1024;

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

/// 文件预览状态（浮层展示）。
enum Preview {
    None,
    Loading(String),
    Text { name: String, content: SharedString },
    Image { name: String, image: Arc<Image> },
    Error { message: SharedString },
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

    // ---- 本地侧 ----
    local_path: PathBuf,
    local_entries: Vec<LocalEntry>,
    local_error: Option<SharedString>,
    local_selected: HashSet<String>,
    local_list: ListState,
    local_filter: Entity<InputState>,

    // ---- 视图选项 ----
    show_hidden: bool,
    sort_field: SortField,
    dirs_first: bool,

    /// 预览浮层
    preview: Preview,

    _subs: Vec<Subscription>,
}

impl FileBrowser {
    /// 创建文件浏览器（Root 在首次渲染文件管理页时懒调用；KI-011：所需 Root 数据以参数传入）。
    pub fn new(
        file_service: FileManagerService,
        transfers: Entity<TransferCenter>,
        serial: Option<String>,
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
            local_path,
            local_entries: Vec::new(),
            local_error: None,
            local_selected: HashSet::new(),
            local_list: ListState::new(0, ListAlignment::Top, px(600.)),
            local_filter: local_filter.clone(),
            show_hidden: false,
            sort_field: SortField::Name,
            dirs_first: true,
            preview: Preview::None,
            _subs: Vec::new(),
        };

        // 搜索框输入 → 重渲染（过滤在 render 时应用）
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
        // 传输任务变化 → 刷新状态显示
        let transfers_for_observe = browser.transfers.clone();
        browser._subs.push(cx.observe(&transfers_for_observe, |_, _, cx| cx.notify()));

        browser.reload_local();
        browser.reload_device(cx);
        browser
    }

    /// 同步外部状态（每次页面渲染时由 Root 调用）：目标设备序列号变化。
    /// ADB 路径经 AdbService 内部 Arc 共享，检测完成后自动生效，无需同步。
    pub fn sync(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial != serial {
            self.serial = serial;
            self.reload_device(cx);
        }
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
                        tracing::warn!("设备目录 {path} 加载失败：{err}");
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

    // ---- 过滤/排序（视图状态应用） ----

    fn device_filter_text(&self, cx: &App) -> String {
        self.device_filter.read(cx).value().trim().to_lowercase()
    }

    fn local_filter_text(&self, cx: &App) -> String {
        self.local_filter.read(cx).value().trim().to_lowercase()
    }

    /// 应用隐藏文件过滤与排序（设备侧）。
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

    // ---- 导航 ----

    fn device_enter(&mut self, name: &str, cx: &mut Context<Self>) {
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
        self.device_path = normalize_device_path(&target);
        self.reload_device(cx);
    }

    fn device_up(&mut self, cx: &mut Context<Self>) {
        if self.device_path != "/" {
            self.device_path = device_path_parent(&self.device_path).to_string();
            self.reload_device(cx);
        }
    }

    fn device_goto(&mut self, path: &str, cx: &mut Context<Self>) {
        self.device_path = normalize_device_path(path);
        self.reload_device(cx);
    }

    fn local_enter(&mut self, name: &str, cx: &mut Context<Self>) {
        self.local_path = self.local_path.join(name);
        self.reload_local();
        cx.notify();
    }

    fn local_up(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.local_path.parent() {
            self.local_path = parent.to_path_buf();
            self.reload_local();
            cx.notify();
        }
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

    fn device_click(&mut self, name: String, event: &ClickEvent, cx: &mut Context<Self>) {
        tracing::debug!("设备行点击：{name}");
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
                    FileKind::Dir | FileKind::Symlink => self.device_enter(&name, cx),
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

    fn local_click(&mut self, name: String, event: &ClickEvent, cx: &mut Context<Self>) {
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
                        self.local_enter(&name, cx);
                        return;
                    }
                    _ => {
                        let entry = entry.clone();
                        self.open_local_preview(entry, cx);
                    }
                }
                return;
            }
        }
        cx.notify();
    }

    // ---- 传输 ----

    fn upload_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法上传", cx);
            return;
        };
        if self.local_selected.is_empty() {
            self.notify_warn(window, "请先在左侧选择要上传的文件", cx);
            return;
        }
        let remote_dir = self.device_path.clone();
        let mut count = 0usize;
        let mut skipped_dirs = 0usize;
        for name in self.local_selected.clone() {
            let Some(entry) = self.local_entries.iter().find(|e| e.name == name) else {
                continue;
            };
            if entry.kind != FileKind::File {
                skipped_dirs += 1;
                continue; // 目录上传后续阶段支持
            }
            let path = entry.path.clone();
            self.transfers.update(cx, |center, cx| {
                center.upload(serial.clone(), path, remote_dir.clone(), cx);
            });
            count += 1;
        }
        if count == 0 && skipped_dirs > 0 {
            self.notify_warn(window, "暂不支持目录上传，请选择文件", cx);
        } else if count > 0 {
            window.push_notification(
                Notification::info(format!("已加入 {count} 个上传任务，进度见底部「任务进度」")),
                cx,
            );
        }
        cx.notify();
    }

    fn download_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("点击下载：选中 {} 项", self.device_selected.len());
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法下载", cx);
            return;
        };
        if self.device_selected.is_empty() {
            self.notify_warn(window, "请先在右侧选择要下载的文件", cx);
            return;
        }
        let local_dir = self.local_path.clone();
        let mut count = 0usize;
        for name in self.device_selected.clone() {
            let Some(entry) = self.device_entries.iter().find(|e| e.name == name) else {
                continue;
            };
            if entry.kind != FileKind::File {
                continue; // 目录下载后续阶段支持
            }
            let remote = device_path_join(&self.device_path, &entry.name);
            self.transfers.update(cx, |center, cx| {
                center.download(serial.clone(), remote, local_dir.clone(), cx);
            });
            count += 1;
        }
        if count == 0 {
            self.notify_warn(window, "选中项中没有可下载的文件（暂不支持目录下载）", cx);
        } else {
            window.push_notification(
                Notification::info(format!("已加入 {count} 个下载任务，进度见底部「任务进度」")),
                cx,
            );
        }
        cx.notify();
    }

    /// 拖放上传：本地文件拖入设备面板即上传到当前设备目录。
    fn drop_upload(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法上传", cx);
            return;
        };
        let remote_dir = self.device_path.clone();
        let mut count = 0usize;
        for path in paths.0.iter() {
            if !path.is_file() {
                continue;
            }
            let path = path.clone();
            self.transfers.update(cx, |center, cx| {
                center.upload(serial.clone(), path, remote_dir.clone(), cx);
            });
            count += 1;
        }
        if count > 0 {
            window.push_notification(
                Notification::info(format!("拖放上传：已加入 {count} 个任务")),
                cx,
            );
        }
        cx.notify();
    }

    fn notify_warn(&mut self, window: &mut Window, message: &str, _cx: &mut Context<Self>) {
        window.push_notification(Notification::warning(message.to_string()), _cx);
    }

    // ---- 设备端操作（新建/重命名/删除） ----

    fn open_new_device_dir_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.serial.is_none() {
            self.notify_warn(window, "没有可用的在线设备", cx);
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("新文件夹名称"));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            alert
                .title("在设备上新建文件夹")
                .width(px(420.))
                .child(Input::new(&input).cleanable(true))
                .description("将创建于当前设备目录内")
                .show_cancel(true)
                .ok_text("创建")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() || name.contains('/') {
                        window.push_notification(
                            Notification::warning("名称不能为空且不能包含 /"),
                            cx,
                        );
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
        let Some(serial) = self.serial.clone() else { return };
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
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            let name = name.clone();
            alert
                .title(format!("重命名：{name}"))
                .width(px(420.))
                .child(Input::new(&input).cleanable(true))
                .show_cancel(true)
                .ok_text("重命名")
                .on_ok(move |_, window, cx| {
                    let new_name = input.read(cx).value().trim().to_string();
                    if new_name.is_empty() || new_name.contains('/') {
                        window.push_notification(
                            Notification::warning("名称不能为空且不能包含 /"),
                            cx,
                        );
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
        let Some(serial) = self.serial.clone() else { return };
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
    fn confirm_delete_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.device_selected.is_empty() {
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
            let summary = if names.len() <= 3 {
                names.join("、")
            } else {
                format!("{}、{} 等 {} 项", names[0], names[1], names.len())
            };
            alert
                .title("删除设备文件？")
                .width(px(460.))
                .child(
                    Label::new(format!("将永久删除 {dir_path} 下的：{summary}"))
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
        let Some(serial) = self.serial.clone() else { return };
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
                    browser.reload_device(cx);
                } else {
                    browser.device_error =
                        Some(format!("部分删除失败：{}", errors.join("；")).into());
                    browser.reload_device(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 本地操作（新建/重命名/删除，同样二次确认删除） ----

    fn open_new_local_dir_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("新文件夹名称"));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let input = input.clone();
            let this = this.clone();
            alert
                .title("在本地新建文件夹")
                .width(px(420.))
                .child(Input::new(&input).cleanable(true))
                .show_cancel(true)
                .ok_text("创建")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() || name.contains('/') || name.contains('\\') {
                        window.push_notification(
                            Notification::warning("名称不能为空且不能包含路径分隔符"),
                            cx,
                        );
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
            let summary = if names.len() <= 3 {
                names.join("、")
            } else {
                format!("{}、{} 等 {} 项", names[0], names[1], names.len())
            };
            alert
                .title("删除本地文件？")
                .width(px(460.))
                .child(
                    Label::new(format!("将永久删除 {dir_path} 下的：{summary}"))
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
        let Some(serial) = self.serial.clone() else { return };
        let path = device_path_join(&self.device_path, &name);
        let service = self.file_service.clone();
        window.push_notification(Notification::info(format!("正在计算 {name} 的 SHA-256…")), cx);
        cx.spawn(async move |this, cx| {
            let result = service.remote_sha256(&serial, &path).await;
            let _ = this.update(cx, |browser, cx| {
                match result {
                    Ok(hash) => {
                        tracing::info!("设备文件 {name} SHA-256：{hash}");
                        browser.preview = Preview::Text {
                            name: format!("{name}（设备端 SHA-256）"),
                            content: hash.into(),
                        };
                    }
                    Err(err) => {
                        browser.preview = Preview::Error {
                            message: err.to_string().into(),
                        };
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
            self.notify_warn(window, "只能校验文件", cx);
            return;
        }
        let path = entry.path.clone();
        let display_path = path.display().to_string();
        window.push_notification(Notification::info(format!("正在计算 {name} 的 SHA-256…")), cx);
        cx.spawn(async move |this, cx| {
            // 本地哈希在后台执行器计算，避免大文件阻塞 UI
            let hash = cx
                .background_executor()
                .spawn(async move { file_service::sha256_file(&path) })
                .await;
            let _ = this.update(cx, |browser, cx| {
                match hash {
                    Ok(h) => {
                        tracing::info!("本地文件 {display_path} SHA-256：{h}");
                        browser.preview = Preview::Text {
                            name: format!("{display_path}（本地 SHA-256）"),
                            content: h.into(),
                        };
                    }
                    Err(err) => {
                        browser.preview = Preview::Error {
                            message: err.to_string().into(),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 预览 ----

    fn open_device_preview(&mut self, entry: FileEntry, cx: &mut Context<Self>) {
        if is_image_name(&entry.name) && entry.size <= MAX_IMAGE_PREVIEW {
            self.preview = Preview::Loading(entry.name.clone());
            cx.notify();
            let Some(serial) = self.serial.clone() else { return };
            let remote = device_path_join(&self.device_path, &entry.name);
            let service = self.file_service.clone();
            let name = entry.name.clone();
            cx.spawn(async move |this, cx| {
                // 图片：pull 到临时文件后解码
                let tmp = std::env::temp_dir().join(format!("adbdesk_preview_{name}"));
                let result = service.pull_oneshot(&serial, &remote, &tmp).await;
                let loaded = result.and_then(|()| {
                    std::fs::read(&tmp)
                        .map_err(|err| crate::services::file_service::FileError::Local {
                            message: format!("读取临时预览文件失败：{err}"),
                        })
                });
                let _ = std::fs::remove_file(&tmp);
                let _ = this.update(cx, |browser, cx| {
                    browser.set_image_preview(&name, loaded);
                    cx.notify();
                });
            })
            .detach();
        } else if entry.size <= MAX_TEXT_PREVIEW {
            self.preview = Preview::Loading(entry.name.clone());
            cx.notify();
            let Some(serial) = self.serial.clone() else { return };
            let remote = device_path_join(&self.device_path, &entry.name);
            let service = self.file_service.clone();
            let name = entry.name.clone();
            cx.spawn(async move |this, cx| {
                let result = service.read_remote_text(&serial, &remote).await;
                let _ = this.update(cx, |browser, cx| {
                    match result {
                        Ok(text) => browser.preview = Preview::Text {
                            name,
                            content: truncate_preview(&text).into(),
                        },
                        Err(err) => browser.preview = Preview::Error {
                            message: err.to_string().into(),
                        },
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.preview = Preview::Error {
                message: format!(
                    "文件过大（{}），超出预览上限（文本 {} / 图片 {}）",
                    human_size(entry.size),
                    human_size(MAX_TEXT_PREVIEW),
                    human_size(MAX_IMAGE_PREVIEW)
                )
                .into(),
            };
            cx.notify();
        }
    }

    fn open_local_preview(&mut self, entry: LocalEntry, cx: &mut Context<Self>) {
        let path = entry.path.clone();
        let name = entry.name.clone();
        let size = entry.size;
        if is_image_name(&name) && size <= MAX_IMAGE_PREVIEW {
            self.preview = Preview::Loading(name.clone());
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
                    browser.set_image_preview(&name, loaded);
                    cx.notify();
                });
            })
            .detach();
        } else if size <= MAX_TEXT_PREVIEW {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    self.preview = Preview::Text {
                        name,
                        content: truncate_preview(&text).into(),
                    };
                }
                Err(err) => {
                    self.preview = Preview::Error {
                        message: format!("无法按文本读取（可能是二进制文件）：{err}").into(),
                    };
                }
            }
            cx.notify();
        } else {
            self.preview = Preview::Error {
                message: format!("文件过大（{}），超出文本预览上限", human_size(size)).into(),
            };
            cx.notify();
        }
    }

    fn set_image_preview(
        &mut self,
        name: &str,
        loaded: Result<Vec<u8>, crate::services::file_service::FileError>,
    ) {
        match loaded {
            Ok(bytes) => {
                let format = image_format_from_name(name);
                match format {
                    Some(format) => {
                        let image = Image::from_bytes(format, bytes);
                        self.preview = Preview::Image {
                            name: name.to_string(),
                            image: Arc::new(image),
                        };
                    }
                    None => {
                        self.preview = Preview::Error {
                            message: "不支持的图片格式".into(),
                        };
                    }
                }
            }
            Err(err) => {
                self.preview = Preview::Error {
                    message: err.to_string().into(),
                };
            }
        }
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = Preview::None;
        cx.notify();
    }

    // ---- 渲染 ----

    /// 过滤后的设备条目（render 用）。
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let danger = cx.theme().danger;
        let radius = cx.theme().radius;

        let device_entries = self.visible_device_entries(cx);
        let local_entries = self.visible_local_entries(cx);

        // 同步行数（虚拟列表）
        if self.device_list.item_count() != device_entries.len() {
            self.device_list
                .reset_with_uniform_height(device_entries.len(), px(ROW_HEIGHT));
        }
        if self.local_list.item_count() != local_entries.len() {
            self.local_list
                .reset_with_uniform_height(local_entries.len(), px(ROW_HEIGHT));
        }

        let weak = cx.weak_entity();

        // ---- 设备面板 ----
        let device_pane = {
            let weak_nav = weak.clone();
            let weak_refresh = weak.clone();
            let weak_shortcut = weak.clone();
            let weak_actions = weak.clone();
            let weak_drop = weak.clone();
            let device_path = self.device_path.clone();
            let loading = self.device_loading;
            let error = self.device_error.clone();

            // 行渲染闭包：按值捕获数据（渲染期不回读实体，KI-011 纪律）
            let row_entries = device_entries.clone();
            let row_selected = self.device_selected.clone();
            let weak_rows = weak.clone();
            let device_list = list(self.device_list.clone(), move |ix, _window, _cx| {
                let Some(entry) = row_entries.get(ix) else {
                    return div().into_any_element();
                };
                let name = entry.name.clone();
                let selected = row_selected.contains(&name);
                let weak_row = weak_rows.clone();
                let click_name = name.clone();
                let is_dir = entry.kind == FileKind::Dir;
                let size_text = if is_dir {
                    String::new()
                } else {
                    human_size(entry.size)
                };
                let modified = entry.modified.clone();
                let icon_color = if is_dir {
                    gpui::hsla(0.58, 0.65, 0.55, 1.0)
                } else {
                    muted_fg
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
                    .on_click(move |event, _window, cx| {
                        let _ = weak_row.update(cx, |browser, cx| {
                            browser.device_click(click_name.clone(), event, cx)
                        });
                    })
                    .child(Icon::new(kind_icon(entry.kind)).xsmall().text_color(icon_color))
                    .child(
                        Label::new(name.clone())
                            .text_sm()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(Label::new(size_text).text_xs().text_color(muted_fg))
                    .child(
                        Label::new(modified)
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(120.)),
                    )
                    .into_any_element()
            })
            .size_full();

            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .bg(theme_bg)
                // 面板头：路径 + 导航
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            Button::new("device-up")
                                .ghost()
                                .xsmall()
                                .icon(IconName::ArrowLeft)
                                .tooltip("返回上级")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_nav.update(cx, |b, cx| b.device_up(cx));
                                }),
                        )
                        .child(
                            Label::new(device_path)
                                .text_sm()
                                .font_medium()
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            Button::new("device-refresh")
                                .ghost()
                                .xsmall()
                                .icon(IconName::RefreshCw)
                                .tooltip("刷新")
                                .disabled(loading)
                                .on_click(move |_, _, cx| {
                                    let _ = weak_refresh.update(cx, |b, cx| b.reload_device(cx));
                                }),
                        ),
                )
                // 快捷路径
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .children(DEVICE_SHORTCUTS.iter().map(|path| {
                            let weak = weak_shortcut.clone();
                            let path = path.to_string();
                            Button::new(SharedString::from(format!("shortcut-{path}")))
                                .ghost()
                                .xsmall()
                                .label(path.clone())
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |b, cx| b.device_goto(&path, cx));
                                })
                        })),
                )
                // 操作按钮行：次要操作为纯图标（避免长文字挤压主按钮），主按钮禁止压缩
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
                            Button::new("device-new-dir")
                                .ghost()
                                .xsmall()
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
                                .xsmall()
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
                                .xsmall()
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
                                .xsmall()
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
                            Button::new("download-selected")
                                .small()
                                .outline()
                                .flex_shrink_0()
                                .icon(IconName::ArrowDownToLine)
                                .tooltip("下载选中文件到左侧当前目录")
                                .on_click(move |_, window, cx| {
                                    let _ = w5.update(cx, |b, cx| {
                                        b.download_selected(window, cx)
                                    });
                                }),
                        )
                })
                // 错误提示
                .when_some(error, |this, err| {
                    this.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_start()
                            .child(Icon::new(IconName::CircleAlert).xsmall().text_color(danger).mt(px(2.)))
                            .child(
                                Label::new(err.to_string())
                                    .text_xs()
                                    .text_color(danger)
                                    .flex_1()
                                    .min_w_0(),
                            ),
                    )
                })
                // 文件列表（虚拟滚动）
                .child(div().flex_1().min_h_0().w_full().child(device_list))
                // 拖放上传目标提示 + 状态栏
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
                            Label::new(format!(
                                "{} 项{}",
                                device_entries.len(),
                                if loading { " · 加载中…" } else { "" }
                            ))
                            .text_xs()
                            .text_color(muted_fg),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new("可将本地文件拖入此面板上传")
                                .text_xs()
                                .text_color(muted_fg),
                        ),
                )
                // 拖放上传
                .on_drop({
                    let weak = weak_drop;
                    move |paths: &ExternalPaths, window: &mut Window, cx: &mut App| {
                        let _ = weak.update(cx, |b, cx| b.drop_upload(paths, window, cx));
                    }
                })
        };

        // ---- 本地面板 ----
        let local_pane = {
            let weak_nav = weak.clone();
            let weak_refresh = weak.clone();
            let weak_actions = weak.clone();
            let weak_rows = weak.clone();
            let local_path_text = self.local_path.display().to_string();

            let row_entries = local_entries.clone();
            let row_selected = self.local_selected.clone();
            let local_list = list(self.local_list.clone(), move |ix, _window, _cx| {
                let Some(entry) = row_entries.get(ix) else {
                    return div().into_any_element();
                };
                let name = entry.name.clone();
                let selected = row_selected.contains(&name);
                let weak_row = weak_rows.clone();
                let click_name = name.clone();
                let is_dir = entry.kind == FileKind::Dir;
                let size_text = if is_dir {
                    String::new()
                } else {
                    human_size(entry.size)
                };
                let modified = format_unix_time(entry.modified_unix);
                let icon_color = if is_dir {
                    gpui::hsla(0.58, 0.65, 0.55, 1.0)
                } else {
                    muted_fg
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
                    .on_click(move |event, _window, cx| {
                        let _ = weak_row.update(cx, |browser, cx| {
                            browser.local_click(click_name.clone(), event, cx)
                        });
                    })
                    .child(Icon::new(kind_icon(entry.kind)).xsmall().text_color(icon_color))
                    .child(
                        Label::new(name.clone())
                            .text_sm()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(Label::new(size_text).text_xs().text_color(muted_fg))
                    .child(
                        Label::new(modified)
                            .text_xs()
                            .text_color(muted_fg)
                            .w(px(120.)),
                    )
                    .into_any_element()
            })
            .size_full();

            v_flex()
                .flex_1()
                .min_w_0()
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
                        .gap_1()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            Button::new("local-up")
                                .ghost()
                                .xsmall()
                                .icon(IconName::ArrowLeft)
                                .tooltip("返回上级")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_nav.update(cx, |b, cx| b.local_up(cx));
                                }),
                        )
                        .child(
                            Label::new(local_path_text)
                                .text_sm()
                                .font_medium()
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            Button::new("local-refresh")
                                .ghost()
                                .xsmall()
                                .icon(IconName::RefreshCw)
                                .tooltip("刷新")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_refresh.update(cx, |b, cx| {
                                        b.reload_local();
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child({
                    let w1 = weak_actions.clone();
                    let w2 = weak_actions.clone();
                    let w3 = weak_actions.clone();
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
                                .xsmall()
                                .icon(IconName::Plus)
                                .tooltip("新建文件夹")
                                .on_click(move |_, window, cx| {
                                    let _ = w1.update(cx, |b, cx| {
                                        b.open_new_local_dir_dialog(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("local-delete")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Trash)
                                .tooltip("删除（二次确认）")
                                .on_click(move |_, window, cx| {
                                    let _ = w2.update(cx, |b, cx| {
                                        b.confirm_delete_local(window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("local-sha256")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Hash)
                                .tooltip("计算选中文件的 SHA-256")
                                .on_click(move |_, window, cx| {
                                    let _ = w3.update(cx, |b, cx| {
                                        b.sha256_local_selected(window, cx)
                                    });
                                }),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("upload-selected")
                                .small()
                                .outline()
                                .flex_shrink_0()
                                .icon(IconName::ArrowUpFromLine)
                                .tooltip("上传选中文件到右侧当前目录")
                                .on_click(move |_, window, cx| {
                                    let _ = w5.update(cx, |b, cx| {
                                        b.upload_selected(window, cx)
                                    });
                                }),
                        )
                })
                .when_some(self.local_error.clone(), |this, err| {
                    this.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .child(Icon::new(IconName::CircleAlert).xsmall().text_color(danger))
                            .child(Label::new(err.to_string()).text_xs().text_color(danger)),
                    )
                })
                .child(div().flex_1().min_h_0().w_full().child(local_list))
                .child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .items_center()
                        .border_t_1()
                        .border_color(border)
                        .child(
                            Label::new(format!("{} 项", local_entries.len()))
                                .text_xs()
                                .text_color(muted_fg),
                        ),
                )
        };

        // ---- 顶部公共工具条：搜索 / 隐藏文件 / 排序 ----
        let top_bar = {
            let weak_hidden = weak.clone();
            let weak_sort = weak.clone();
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(Label::new("文件管理").text_xl().font_semibold())
                .child(div().flex_1())
                .child(div().w(px(180.)).child(Input::new(&self.local_filter).cleanable(true).small()))
                .child(div().w(px(180.)).child(Input::new(&self.device_filter).cleanable(true).small()))
                .child(
                    Button::new("toggle-hidden")
                        .small()
                        .ghost()
                        .icon(if self.show_hidden {
                            IconName::Eye
                        } else {
                            IconName::EyeOff
                        })
                        .label(if self.show_hidden {
                            "隐藏点文件"
                        } else {
                            "显示点文件"
                        })
                        .on_click(move |_, _, cx| {
                            let _ = weak_hidden.update(cx, |b, cx| b.toggle_hidden(cx));
                        }),
                )
                .child(
                    Button::new("cycle-sort")
                        .small()
                        .ghost()
                        .icon(IconName::SortAscending)
                        .label(format!("排序：{}", self.sort_field.label()))
                        .on_click(move |_, _, cx| {
                            let _ = weak_sort.update(cx, |b, cx| b.cycle_sort(cx));
                        }),
                )
        };

        let no_serial = self.serial.is_none();

        // ---- 预览浮层 ----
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
                                .child(Label::new(name.clone()).font_semibold().flex_1().min_w_0().truncate())
                                .child(
                                    Button::new("close-preview")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ = weak_close.update(cx, |b, cx| b.close_preview(cx));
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
                                .bg(cx.theme().muted)
                                .overflow_y_scrollbar()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .child(content.clone()),
                                ),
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
                                .child(Label::new(name.clone()).font_semibold().flex_1().min_w_0().truncate())
                                .child(
                                    Button::new("close-preview-img")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ = weak_close.update(cx, |b, cx| b.close_preview(cx));
                                        }),
                                ),
                        )
                        .child(
                            img(image.clone())
                                .max_w(px(680.))
                                .max_h(px(520.)),
                        )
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
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .on_click(move |_, _, cx| {
                                            let _ = weak_close.update(cx, |b, cx| b.close_preview(cx));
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
                        .bg(gpui::hsla(0.09, 0.85, 0.5, 0.15))
                        .child(Icon::new(IconName::TriangleAlert).small())
                        .child(
                            Label::new("当前没有在线设备：设备侧功能不可用，请先在「设备管理」连接设备。")
                                .text_sm(),
                        ),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .gap_3()
                    .items_stretch()
                    .child(local_pane)
                    .child(device_pane),
            );

        // 预览浮层：绝对定位覆盖整页
        match preview_overlay {
            Some(overlay) => {
                let backdrop = cx.theme().overlay;
                div()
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
                            .bg(backdrop)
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
                    )
            }
            None => div().size_full().child(page),
        }
    }
}

// Input::small 需要 Sizable：Input 实现了 Sizable（component 内部用法确认）
// Progress 未在本文件使用（任务进度在底部面板渲染）
const _: Option<fn()> = None;
