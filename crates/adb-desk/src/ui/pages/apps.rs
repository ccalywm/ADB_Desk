// 模块 D：APK 与应用管理（第五阶段）。
//
// 形态与文件管理/Logcat 一致（D-014）：实体页面 + ListState 虚拟列表，
// Root 在 set_module 事件上下文懒创建（KI-012：禁止渲染期创建实体）。
//
// 数据来源全部为设备真实查询（禁止模拟数据）：
// - 列表 `pm list packages [-3|-s] -U --show-versioncode` + 一次 `ps -A` 填 PID；
// - 详情 `dumpsys package` + `pm path`（选中时懒加载，不预取全部应用）；
// - 导出 APK 走 TransferCenter.download（统一进度/取消/底部任务面板）。
//
// 危险操作二次确认（约束 3.5-2）：卸载、清除数据均弹 AlertDialog，
// 用户确认后才调用服务；取消路径不产生任何设备副作用。
//
// 渲染纪律（KI-011/012/013/014）：
// - 渲染期只读其他实体（service 不在当前实体链上），禁止 read_with Root；
// - 行数据在 render 中克隆快照传入行闭包；
// - 布局只用 v_flex/h_flex；需要全高子元素的 h_flex 行加 items_stretch；
// - overflow_y_scrollbar 的容器必须 flex_1 + min_h_0（权限列表区）。

use std::path::PathBuf;

use gpui::{
    App, AppContext as _, ClipboardItem, Context, Entity, ExternalPaths, Hsla, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, ObjectFit, ParentElement as _,
    PathPromptOptions, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, WeakEntity, Window, div, img, list, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::apk::{humanize_apk_path, AppDetail, ForegroundApp, PackageInfo, PackageScope};
use crate::domain::apk_icon::IconFormat;
use crate::services::app_service::{is_apk_file, ApkManagerService};
use crate::services::transfer::TransferCenter;
use crate::ui::root::Root;

/// 行高（虚拟列表统一行高，与文件管理器一致）。
const ROW_HEIGHT: f32 = 30.0;

/// 详情面板宽度。
const DETAIL_WIDTH: f32 = 420.0;

/// 页面实体：APK 与应用管理。
pub struct AppsView {
    service: ApkManagerService,
    transfers: Entity<TransferCenter>,
    /// Root 弱引用（导出目录持久化；仅事件回调/异步任务中 update，KI-011）
    root: WeakEntity<Root>,

    /// 目标设备（跟随全局选择，D-015）
    serial: Option<String>,
    /// 列表查询口径（第三方/系统/全部）
    scope: PackageScope,
    /// 全部条目（当前口径，真实设备数据）
    packages: Vec<PackageInfo>,
    /// 加载状态与错误（中文）
    loading: bool,
    error: Option<SharedString>,
    /// 列表虚拟滚动状态
    list_state: ListState,
    /// 搜索框（包名子串过滤，渲染时应用，不重新查询设备）
    search: Entity<InputState>,

    /// 当前前台 Activity（返工 R5：工具栏下方横幅展示；进页/刷新/切设备更新）
    foreground: Option<ForegroundApp>,

    /// 选中包名
    selected: Option<String>,
    /// 勾选的包名集合（批量卸载用，第三轮返工 #2）
    checked: std::collections::HashSet<String>,
    /// 选中应用的详情（懒加载：dumpsys + pm path）
    detail: Option<AppDetail>,
    detail_loading: bool,
    detail_error: Option<SharedString>,

    /// 默认导出目录（来自配置；None = 导出时打开自绘目录选择器）
    export_dir: Option<String>,

    /// 进行中的操作描述（状态栏显示，如"正在安装…"）
    busy_text: Option<SharedString>,

    /// 真实应用图标缓存（包名 → 预解码 RenderImage，用户 2026-12-25）。
    /// 提取失败或无光栅图标（自适应 XML 等）不进此表，UI 继续用兜底图标。
    icons: std::collections::HashMap<String, std::sync::Arc<RenderImage>>,
    /// 已尝试提取但失败/无可用图标的包名（避免重复请求设备）
    icon_failed: std::collections::HashSet<String>,
    /// 图标加载代际号：刷新/切设备时递增，过期任务结果丢弃并释放纹理
    icon_generation: u64,

    _subs: Vec<Subscription>,
}

/// 图标提取并发工作线程数（每个线程顺序请求设备，避免并发过多 adb 进程）。
const ICON_WORKERS: usize = 3;

impl AppsView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    pub fn new(
        service: ApkManagerService,
        transfers: Entity<TransferCenter>,
        root: WeakEntity<Root>,
        serial: Option<String>,
        export_dir: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("应用管理页创建：目标设备={serial:?}，导出目录={export_dir:?}");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索包名…"));

        let mut view = Self {
            service,
            transfers,
            root,
            serial,
            scope: PackageScope::ThirdParty,
            packages: Vec::new(),
            loading: false,
            error: None,
            list_state: ListState::new(0, ListAlignment::Top, px(600.)),
            search: search.clone(),
            foreground: None,
            selected: None,
            checked: std::collections::HashSet::new(),
            detail: None,
            detail_loading: false,
            detail_error: None,
            export_dir,
            busy_text: None,
            icons: std::collections::HashMap::new(),
            icon_failed: std::collections::HashSet::new(),
            icon_generation: 0,
            _subs: Vec::new(),
        };

        // 搜索输入 → 重渲染（过滤在渲染时应用，不重新请求设备）
        view._subs.push(cx.subscribe_in(
            &search,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        view.reload(cx);
        view
    }

    /// 同步默认导出目录（设置页修改后由 Root 调用，非渲染期）。
    pub fn sync_export_dir(&mut self, export_dir: Option<String>) {
        self.export_dir = export_dir;
    }

    /// 同步目标设备（Root 的 observe/select_device 回调调用，非渲染期）。
    pub fn sync(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial != serial {
            self.serial = serial;
            self.selected = None;
            self.detail = None;
            // 切设备：旧设备图标全部释放并作废旧任务（纹理由 gpui 帧边界自动回收）
            self.clear_icons(cx);
            self.reload(cx);
        }
    }

    /// 释放全部图标缓存（切设备/无设备时调用）。Arc 释放后由 gpui 图集在帧
    /// 边界自动回收纹理（不主动 drop_image）。
    fn clear_icons(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
        self.icon_generation = self.icon_generation.wrapping_add(1);
        self.icons.clear();
        self.icon_failed.clear();
    }

    /// 为当前列表缺失的包并发提取真实图标（每条 adb 命令只读少量字节，
    /// 不整包下载 APK；结果按代际号校验，过期即丢弃并释放纹理）。
    fn start_icon_loading(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else { return };
        let generation = self.icon_generation;
        let service = self.service.clone();
        let svg_renderer = cx.svg_renderer();
        let pending: Vec<String> = self
            .packages
            .iter()
            .filter(|p| !self.icons.contains_key(&p.package) && !self.icon_failed.contains(&p.package))
            .map(|p| p.package.clone())
            .collect();
        if pending.is_empty() {
            return;
        }
        let workers = ICON_WORKERS.min(pending.len());
        for worker in 0..workers {
            let pkgs: Vec<String> = pending
                .iter()
                .skip(worker)
                .step_by(ICON_WORKERS)
                .cloned()
                .collect();
            let service = service.clone();
            let serial = serial.clone();
            let renderer = svg_renderer.clone();
            cx.spawn(async move |this, cx| {
                for pkg in pkgs {
                    // 代际/设备已变或页面已释放 → 停止后续请求
                    let alive = this
                        .update(cx, |view, _cx| {
                            view.icon_generation == generation
                                && view.serial.as_deref() == Some(serial.as_str())
                        })
                        .unwrap_or(false);
                    if !alive {
                        break;
                    }
                    let icon = match service.app_icon(&serial, &pkg).await {
                        Ok(Some(icon)) => {
                            let renderer = renderer.clone();
                            let decoded = cx
                                .background_executor()
                                .spawn(async move {
                                    let format = match icon.format {
                                        IconFormat::Png => ImageFormat::Png,
                                        IconFormat::Webp => ImageFormat::Webp,
                                        IconFormat::Jpeg => ImageFormat::Jpeg,
                                    };
                                    Image::from_bytes(format, icon.bytes)
                                        .to_image_data(renderer)
                                        .map_err(|err| format!("图标解码失败：{err}"))
                                })
                                .await;
                            match decoded {
                                Ok(render) => Some(render),
                                Err(err) => {
                                    tracing::debug!("应用图标解码失败（{pkg}）：{err}");
                                    None
                                }
                            }
                        }
                        Ok(None) => None,
                        Err(err) => {
                            tracing::debug!("提取应用图标失败（{pkg}）：{err}");
                            None
                        }
                    };
                    let _ = this.update(cx, |view, cx| {
                        let stale = view.icon_generation != generation
                            || view.serial.as_deref() != Some(serial.as_str());
                        if stale {
                            // 过期结果：icon 随闭包结束释放（从未绘制，无纹理驻留）
                            return;
                        }
                        match icon {
                            Some(render) => {
                                view.icons.insert(pkg.clone(), render);
                            }
                            None => {
                                view.icon_failed.insert(pkg.clone());
                            }
                        }
                        cx.notify();
                    });
                    // 代际已变时下一轮顶部检查会 break
                }
            })
            .detach();
        }
    }

    // ---- 数据加载 ----

    /// 重新加载应用列表（一次 pm list + 一次 ps -A 填 PID；按需加载不轮询）。
    fn reload(&mut self, cx: &mut Context<Self>) {
        // 作废旧图标任务（同设备刷新保留已成功图标，仅补缺失项）
        self.icon_generation = self.icon_generation.wrapping_add(1);
        let Some(serial) = self.serial.clone() else {
            self.error = Some("没有可用的在线设备，请先在设备管理页连接设备。".into());
            self.packages.clear();
            self.foreground = None;
            self.clear_icons(cx);
            self.sync_list_count(cx);
            return;
        };
        let scope = self.scope;
        let service = self.service.clone();
        self.loading = true;
        self.error = None;
        cx.notify();

        // 前台 Activity 与列表并行独立加载（互不阻塞；返工 R5）
        self.load_foreground(cx);

        cx.spawn(async move |this, cx| {
            let mut packages = match service.list_packages(&serial, scope).await {
                Ok(list) => list,
                Err(err) => {
                    let _ = this.update_in(cx, |view, window, cx| {
                        view.loading = false;
                        view.packages.clear();
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("加载应用列表失败：{err}"),
                        );
                        view.sync_list_count(cx);
                    });
                    return;
                }
            };
            // PID 填充失败不阻塞列表展示（ps 可能因设备繁忙失败）
            if let Err(err) = service.fill_pids(&serial, &mut packages).await {
                tracing::warn!("填充应用 PID 失败（列表仍显示）：{err}");
            }
            // 停用状态（一次 pm list packages -d；失败仅缺标记不阻塞，第三轮返工 #2）
            match service.disabled_packages(&serial).await {
                Ok(disabled) => {
                    for pkg in &mut packages {
                        pkg.disabled = disabled.contains(&pkg.package);
                    }
                }
                Err(err) => tracing::warn!("查询停用应用名单失败（列表仍显示）：{err}"),
            }
            let count = packages.len();
            let _ = this.update(cx, |view, cx| {
                view.loading = false;
                view.packages = packages;
                tracing::info!("应用列表加载成功：{count} 个（{}）", scope.label());
                // 选中项可能已不在新列表（卸载后）
                if let Some(selected) = &view.selected {
                    if !view.packages.iter().any(|p| &p.package == selected) {
                        view.selected = None;
                        view.detail = None;
                    }
                }
                // 勾选项同步清理（卸载/刷新后不存在的包名移除）
                view.checked
                    .retain(|name| view.packages.iter().any(|p| &p.package == name));
                // 已卸载应用的图标纹理回收（不再驻留）
                let keep: std::collections::HashSet<String> = view
                    .packages
                    .iter()
                    .map(|p| p.package.clone())
                    .collect();
                let removed: Vec<String> = view
                    .icons
                    .keys()
                    .filter(|name| !keep.contains(*name))
                    .cloned()
                    .collect();
                for name in removed {
                    view.icons.remove(&name);
                }
                view.icon_failed.retain(|name| keep.contains(name));
                view.sync_list_count(cx);
                // 列表就绪后并发提取真实图标（缺失/未失败项）
                view.start_icon_loading(cx);
            });
        })
        .detach();
    }

    /// 加载当前前台 Activity（返工 R5）。与列表加载并行、互不阻塞；
    /// 失败仅清空展示不弹错误（前台信息是辅助展示，非关键路径）。
    /// 按需加载不轮询：进页/点刷新/切设备时更新。
    fn load_foreground(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.foreground = None;
            return;
        };
        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let fg = service.foreground_activity(&serial).await;
            let _ = this.update(cx, |view, cx| {
                view.foreground = fg;
                cx.notify();
            });
        })
        .detach();
    }

    /// 同步行数（搜索过滤后的数量）并刷新。
    fn sync_list_count(&mut self, cx: &mut Context<Self>) {
        let count = self.filtered_packages(cx).len();
        if self.list_state.item_count() != count {
            self.list_state
                .reset_with_uniform_height(count, px(ROW_HEIGHT));
        }
        cx.notify();
    }

    /// 搜索过滤后的条目（渲染与行闭包共用；子串匹配不区分大小写）。
    fn filtered_packages(&self, cx: &App) -> Vec<PackageInfo> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut list: Vec<PackageInfo> = if query.is_empty() {
            self.packages.clone()
        } else {
            self.packages
                .iter()
                .filter(|p| p.package.to_lowercase().contains(&query))
                .cloned()
                .collect()
        };
        list.sort_by(|a, b| a.package.cmp(&b.package));
        list
    }

    /// 加载选中应用详情（dumpsys + pm path，懒加载；结果过期即丢弃）。
    fn load_detail(&mut self, package: String, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let service = self.service.clone();
        self.detail_loading = true;
        self.detail_error = None;
        self.detail = None;
        cx.notify();

        let wanted = package.clone();
        cx.spawn(async move |this, cx| {
            let result = service.app_detail(&serial, &package).await;
            let _ = this.update(cx, |view, cx| {
                view.detail_loading = false;
                // 选中项已切换则丢弃过期结果（防止旧查询覆盖新选择）
                if view.selected.as_deref() != Some(wanted.as_str()) {
                    return;
                }
                match result {
                    Ok(detail) => view.detail = Some(detail),
                    Err(err) => view.detail_error = Some(err.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- 列表交互 ----

    fn select_package(&mut self, package: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(package.as_str()) {
            return;
        }
        self.selected = Some(package.clone());
        self.load_detail(package, cx);
        cx.notify();
    }

    fn set_scope(&mut self, scope: PackageScope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.selected = None;
        self.detail = None;
        self.reload(cx);
    }

    // ---- 操作（全部异步；危险操作由二次确认对话框进入） ----

    /// 启动应用。
    fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        let service = self.service.clone();
        self.busy_text = Some(format!("正在启动 {package}…").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.launch(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        tracing::info!("已启动应用：{package}");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已启动应用：{package}"),
                        );
                        view.refresh_pid(true, cx);
                    }
                    Err(err) => {
                        // 失败原因（含 ADB 原始输出全文）同时进状态栏与右上角通知（整改 #4）
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("启动 {package} 失败：{err}"),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 强制停止应用。
    fn force_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        let service = self.service.clone();
        self.busy_text = Some(format!("正在停止 {package}…").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.force_stop(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        tracing::info!("已强制停止：{package}");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已强制停止：{package}"),
                        );
                        view.refresh_pid(false, cx);
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("停止 {package} 失败：{err}"),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 清除应用数据（AlertDialog 确认后调用，约束 3.5-2）。
    fn clear_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        let service = self.service.clone();
        self.busy_text = Some(format!("正在清除 {package} 数据…").into());
        cx.notify();
        // 回调里需要 window 弹通知：用 update_in（禁止捕获方法参数 &mut Window）
        cx.spawn(async move |this, cx| {
            let result = service.clear_data(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        tracing::info!("已清除应用数据：{package}");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已清除 {package} 的数据"),
                        );
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("清除 {package} 数据失败：{err}"),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 卸载应用（AlertDialog 确认后调用，约束 3.5-2）。
    fn uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        let service = self.service.clone();
        self.busy_text = Some(format!("正在卸载 {package}…").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.uninstall(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        tracing::info!("已卸载应用：{package}");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已卸载 {package}（设备 {serial}）"),
                        );
                        view.selected = None;
                        view.detail = None;
                        view.reload(cx);
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("卸载 {package} 失败：{err}"),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 停用应用（pm disable-user；AlertDialog 确认后调用，第三轮返工 #2）。
    /// 停用不删数据、可用「启用」恢复，但属改变应用可用性的操作，同样二次确认。
    fn set_enabled(&mut self, enable: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        let service = self.service.clone();
        let action = if enable { "启用" } else { "停用" };
        self.busy_text = Some(format!("正在{action} {package}…").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = service.set_enabled(&serial, &package, enable).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        tracing::info!("已{action}应用：{package}");
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!("已{action} {package}（设备 {serial}）"),
                        );
                        // 列表内该包状态即时翻转，无需整表重查
                        if let Some(pkg) =
                            view.packages.iter_mut().find(|p| p.package == package)
                        {
                            pkg.disabled = !enable;
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("{action} {package} 失败：{err}"),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 批量卸载确认对话框（第三轮返工 #2；约束 3.5-2：列出全部包名二次确认）。
    fn confirm_uninstall_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checked.is_empty() {
            self.notify_warn(window, "请先勾选要卸载的应用", cx);
            return;
        }
        // 稳定顺序（按包名排序），与列表展示一致
        let mut packages: Vec<String> = self.checked.iter().cloned().collect();
        packages.sort();
        let count = packages.len();
        let list_text = packages.join("\n");
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            // build 闭包是 Fn（可能多次调用）：每次调用时克隆出新所有权
            // 交给 on_ok（move 语义），与 packages 捕获不冲突
            let this = this.clone();
            let packages = packages.clone();
            alert
                .title(format!("批量卸载 {count} 个应用？"))
                .width(px(520.))
                .description(format!(
                    "以下应用将被卸载，数据一并删除，此操作不可撤销：\n{list_text}"
                ))
                .show_cancel(true)
                .ok_text("全部卸载")
                .on_ok(move |_, window, cx| {
                    // on_ok 也是 Fn：克隆出新所有权再传入执行函数
                    let packages = packages.clone();
                    let _ = this.update(cx, |view, cx| {
                        view.uninstall_checked(packages, window, cx)
                    });
                    true
                })
        });
    }

    /// 批量卸载执行：逐个 adb uninstall（顺序执行，busy 显示进度 i/N），
    /// 完成后汇总通知（成功数/失败清单）并刷新列表。
    fn uninstall_checked(
        &mut self,
        packages: Vec<String>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let service = self.service.clone();
        let total = packages.len();
        self.checked.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut succeeded: Vec<String> = Vec::new();
            let mut failed: Vec<(String, String)> = Vec::new();
            for (ix, package) in packages.iter().enumerate() {
                let _ = this.update(cx, |view, cx| {
                    view.busy_text = Some(
                        format!("正在卸载（{}/{}）：{package}…", ix + 1, total).into(),
                    );
                    cx.notify();
                });
                match service.uninstall(&serial, package).await {
                    Ok(()) => {
                        tracing::info!("批量卸载成功：{package}");
                        succeeded.push(package.clone());
                    }
                    Err(err) => {
                        tracing::warn!("批量卸载失败：{package}：{err}");
                        failed.push((package.clone(), err.to_string()));
                    }
                }
            }
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                let ok_count = succeeded.len();
                let fail_count = failed.len();
                if fail_count == 0 {
                    crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!(
                            "批量卸载完成：成功 {ok_count} 个（{}）",
                            succeeded.join("、")
                        ),
                    );
                } else {
                    // 失败逐个记录完整原文（错误进右上角，整改 #4 口径）
                    for (package, err) in &failed {
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("卸载 {package} 失败：{err}"),
                        );
                    }
                    if ok_count > 0 {
                        crate::services::operation_log::record(
                            cx,
                            crate::services::operation_log::OpLogLevel::Warning,
                            format!("批量卸载部分成功：成功 {ok_count} 个、失败 {fail_count} 个"),
                        );
                    }
                    view.error = Some(format!("批量卸载有 {fail_count} 个失败").into());
                }
                view.selected = None;
                view.detail = None;
                view.reload(cx);
            });
        })
        .detach();
    }

    /// 勾选/取消勾选一个包（批量卸载多选，第三轮返工 #2）。
    fn toggle_check(&mut self, package: String, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.checked.insert(package);
        } else {
            self.checked.remove(&package);
        }
        cx.notify();
    }

    /// 全选/清空当前过滤视图（工具栏批量操作）。
    fn set_checked_all(&mut self, rows: &[PackageInfo], select_all: bool, cx: &mut Context<Self>) {
        if select_all {
            for pkg in rows {
                self.checked.insert(pkg.package.clone());
            }
        } else {
            self.checked.clear();
        }
        cx.notify();
    }

    /// 刷新选中应用的 PID（启动/停止后更新运行状态显示）。
    ///
    /// 返工 G4（用户反馈：启动后进程列仍显示「未运行」）：`am start` 返回时
    /// 应用进程往往还没完成 fork（pidof 为空），立即查询必然扑空。
    /// expect_running=true（启动后）时以 500ms 间隔重试至多 6 次（3 秒短窗口，
    /// 用户操作触发的一次性有界等待，非常驻轮询）；查到即停。
    /// expect_running=false（停止后）单次查询即可。
    fn refresh_pid(&mut self, expect_running: bool, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            return;
        };
        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let attempts = if expect_running { 6 } else { 1 };
            let mut pid = None;
            for i in 0..attempts {
                if i > 0 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                }
                pid = service.pid_of(&serial, &package).await;
                if pid.is_some() || !expect_running {
                    break;
                }
            }
            let _ = this.update(cx, |view, cx| {
                if let Some(pkg) = view.packages.iter_mut().find(|p| p.package == package) {
                    pkg.pid = pid;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 导出选中应用的 APK（split 应用逐个入传输队列，进度见底部任务面板）。
    ///
    /// 目标目录（整改 #1/#6/#8）：已配置默认导出目录则直接导出；否则经 Root
    /// 打开**自绘目录选择器**（不用系统对话框、不用两步询问）——浏览/快捷位置/
    /// 勾选「记住为默认」/确认一步完成。
    /// 落地文件名（整改 #2）：`包名.apk`（split 的附加 APK 为 `包名_splitN.apk`），
    /// 不再沿用设备端的 base.apk/split_config.*.apk 名称。
    fn export_apk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((serial, package)) = self.target() else {
            self.notify_warn(window, "请先选择一个应用", cx);
            return;
        };
        match self.export_dir.clone() {
            // 已配置默认导出目录：直接导出
            Some(dir) => self.do_export(serial, package, PathBuf::from(dir), cx),
            // 未配置：打开 Root 级共享的自绘目录选择器
            None => self.open_export_dir_picker(serial, package, cx),
        }
    }

    /// 经 Root 打开自绘目录选择器（确认后回调里执行导出，取消零副作用）。
    fn open_export_dir_picker(
        &mut self,
        serial: String,
        package: String,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        let this = cx.weak_entity();
        let root_for_cb = self.root.clone();
        let _ = root.update(cx, |root, cx| {
            root.open_dir_picker(
                "选择 APK 导出目录".into(),
                Box::new(move |result, window, cx| {
                    // 取消：零副作用
                    let Some((dir, remember)) = result else {
                        return;
                    };
                    if remember {
                        // 持久化默认目录（Root::set_export_dir 内部会同步
                        // apps_view.export_dir；与下方 update_in 顺序执行不嵌套，
                        // 规避实体重入，KI-011 同源教训）
                        let dir_text = dir.to_string_lossy().to_string();
                        let _ = root_for_cb.update(cx, |root, cx| {
                            root.set_export_dir(Some(dir_text), cx);
                        });
                    }
                    // 注意：回调里不得用 this.update_in——AppsView 此时不是
                    // "当前渲染窗口实体"，with_window 解析失败（KI-019 同源）。
                    // 通知用回调自带的 window；do_export 本身不需要 window。
                    crate::services::operation_log::notify_info(
                        window,
                        cx,
                        format!(
                            "导出 {package} 的 APK 到：{}{}",
                            dir.display(),
                            if remember { "（已记住为默认目录）" } else { "" }
                        ),
                    );
                    let _ = this.update(cx, |view, cx| {
                        view.do_export(serial.clone(), package.clone(), dir.clone(), cx);
                    });
                }),
                cx,
            );
        });
        cx.notify();
    }

    /// 执行导出：查询 APK 路径 → 重命名为 包名.apk → TransferCenter 入队。
    fn do_export(
        &mut self,
        serial: String,
        package: String,
        target_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let service = self.service.clone();
        let transfers = self.transfers.clone();
        self.busy_text = Some(format!("正在查询 {package} 的 APK 路径…").into());
        cx.notify();

        let pkg_for_name = package.clone();
        cx.spawn(async move |this, cx| {
            let result = service.apk_paths(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                let paths = match result {
                    Ok(paths) => paths,
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!("查询 {package} 的 APK 路径失败：{err}"),
                        );
                        cx.notify();
                        return;
                    }
                };
                if let Err(err) = std::fs::create_dir_all(&target_dir) {
                    view.error = Some(format!("创建导出目录失败：{err}").into());
                    crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("创建导出目录失败：{}（目录：{}）", err, target_dir.display()),
                    );
                    cx.notify();
                    return;
                }
                let count = paths.len();
                // 落地名：单个 APK → 包名.apk；split → base 为 包名.apk，
                // 其余按 包名_splitN.原扩展名（保留设备端顺序）
                for (ix, remote) in paths.into_iter().enumerate() {
                    let local_name = if count == 1 || ix == 0 {
                        format!("{pkg_for_name}.apk")
                    } else {
                        let ext = std::path::Path::new(&remote)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("apk");
                        format!("{pkg_for_name}_split{ix}.{ext}")
                    };
                    transfers.update(cx, |center, cx| {
                        center.download(
                            serial.clone(),
                            remote,
                            target_dir.clone(),
                            Some(local_name),
                            false,
                            cx,
                        );
                    });
                }
                tracing::info!(
                    "导出 APK：{package}（{count} 个文件 → {}，命名 {pkg_for_name}.apk）",
                    target_dir.display()
                );
                // 入队消息详细化（第三轮返工 #3）：内容 + 设备来源 → 本地目标；
                // 大小/用时由 TransferCenter 落终态时写入操作日志
                let split_text = if count > 1 {
                    format!("（split ×{count}：{pkg_for_name}.apk + {} 个附加 APK）", count - 1)
                } else {
                    format!("（{pkg_for_name}.apk）")
                };
                crate::services::operation_log::notify_info(
                    window,
                    cx,
                    format!(
                        "导出 {package} 的 APK{split_text}：[{serial}] → {}，进度见底部「任务进度」",
                        target_dir.display()
                    ),
                );
                cx.notify();
            });
        })
        .detach();
    }

    /// 安装 APK：系统文件选择框（可多选；多选即 split 安装，-r 覆盖安装保留数据）。
    fn pick_and_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.serial.is_none() {
            self.notify_warn(window, "没有可用的在线设备，无法安装", cx);
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("选择要安装的 APK（可多选，多选按 Split APK 安装）".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return, // 用户取消或对话框失败：无任何副作用
            };
            let _ = this.update_in(cx, |view, window, cx| {
                view.install_paths(picked, window, cx)
            });
        })
        .detach();
    }

    /// 安装一组本地 APK 路径（文件选择框与拖拽安装共用入口）。
    /// 非 .apk 文件拒绝并提示；多文件按 split 安装（install-multiple -r）。
    fn install_paths(
        &mut self,
        picked: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if picked.is_empty() {
            return;
        }
        let Some(serial) = self.serial.clone() else {
            self.notify_warn(window, "没有可用的在线设备，无法安装", cx);
            return;
        };
        // 校验全部为 .apk 文件（本地路径经 argv 直传 adb，不经 shell）
        let invalid: Vec<String> = picked
            .iter()
            .filter(|p| !is_apk_file(p))
            .map(|p| p.display().to_string())
            .collect();
        if !invalid.is_empty() {
            self.error = Some(
                format!("以下文件不是 APK，已取消安装：{}", invalid.join("、")).into(),
            );
            cx.notify();
            return;
        }
        let names: Vec<String> = picked
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .collect();
        let label = names.join(", ");
        // 完整来源路径与总大小（成功消息用，第三轮返工 #3）
        let source_paths: Vec<String> =
            picked.iter().map(|p| p.display().to_string()).collect();
        let total_size: u64 = picked
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let size_text = crate::domain::file::human_size(total_size);
        let service = self.service.clone();
        self.busy_text = Some(format!("正在安装 {label}…").into());
        self.error = None;
        cx.notify();
        let install_serial = serial.clone();
        cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let result = service.install(&serial, &picked).await;
            let elapsed_text =
                crate::services::transfer::format_duration(started.elapsed());
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy_text = None;
                match result {
                    Ok(()) => {
                        crate::services::operation_log::notify_success(
                            window,
                            cx,
                            format!(
                                "安装成功：{label}（{}，来源 {} → 设备 [{install_serial}]，用时 {elapsed_text}）",
                                size_text,
                                source_paths.join("、")
                            ),
                        );
                        view.reload(cx);
                    }
                    Err(err) => {
                        view.error = Some(err.to_string().into());
                        // 安装失败完整原文进右上角通知（整改 #4：
                        // INSTALL_FAILED_* 错误码不再只显示在状态栏被截断）
                        crate::services::operation_log::notify_error(
                            window,
                            cx,
                            format!(
                                "安装失败：{label}（来源 {} → 设备 [{install_serial}]，用时 {elapsed_text}）：{err}",
                                source_paths.join("、")
                            ),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 拖放安装（整改⑤）：从 PC 资源管理器拖 .apk 到应用管理页直接安装。
    /// 拖入的非 APK 文件静默跳过（与文件管理页拖放语义一致：混合内容取可用部分）。
    fn drop_install(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let apks: Vec<PathBuf> = paths
            .0
            .iter()
            .filter(|p| is_apk_file(p))
            .cloned()
            .collect();
        let dropped_total = paths.0.len();
        if apks.is_empty() {
            self.notify_warn(window, "拖入的文件中没有 APK，未执行安装", cx);
            return;
        }
        if apks.len() < dropped_total {
            tracing::info!(
                "拖入 {dropped_total} 个文件，其中 {} 个为 APK，仅安装 APK",
                apks.len()
            );
        }
        self.install_paths(apks, window, cx);
    }

    // ---- 二次确认对话框（约束 3.5-2） ----

    /// 卸载确认对话框。
    fn confirm_uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(package) = self.selected.clone() else {
            self.notify_warn(window, "请先选择要卸载的应用", cx);
            return;
        };
        // 系统分区应用给出额外风险提示（真实数据判断，不假设可卸载）
        let system_warning = self
            .detail
            .as_ref()
            .and_then(|d| d.code_path.clone())
            .filter(|path| path.starts_with("/system") || path.starts_with("/vendor")
                || path.starts_with("/product") || path.starts_with("/odm"))
            .map(|_| "该应用位于系统分区，卸载可能失败或影响系统功能。");
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            let package = package.clone();
            alert
                .title(format!("卸载应用：{package}？"))
                .width(px(460.))
                .when_some(system_warning, |a, text| {
                    a.description(text.to_string())
                })
                .description("卸载将删除该应用及其全部数据，此操作不可撤销。")
                .show_cancel(true)
                .ok_text("卸载")
                .on_ok(move |_, window, cx| {
                    let _ = this.update(cx, |view, cx| view.uninstall(window, cx));
                    true
                })
        });
    }

    /// 清除数据确认对话框。
    fn confirm_clear_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(package) = self.selected.clone() else {
            self.notify_warn(window, "请先选择要清除数据的应用", cx);
            return;
        };
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            let package = package.clone();
            alert
                .title(format!("清除应用数据：{package}？"))
                .width(px(460.))
                .description("将删除该应用的全部本地数据、缓存与登录状态，等同首次安装，此操作不可撤销。")
                .show_cancel(true)
                .ok_text("清除数据")
                .on_ok(move |_, window, cx| {
                    let _ = this.update(cx, |view, cx| view.clear_data(window, cx));
                    true
                })
        });
    }

    /// 停用确认对话框（第三轮返工 #2；启用是恢复性操作不需确认）。
    fn confirm_disable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(package) = self.selected.clone() else {
            self.notify_warn(window, "请先选择要停用的应用", cx);
            return;
        };
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let this = this.clone();
            alert
                .title(format!("停用应用：{package}？"))
                .width(px(460.))
                .description(
                    "停用后该应用不可运行、桌面入口消失（pm disable-user），数据保留，可随时启用恢复。部分系统核心应用停用可能影响系统功能。",
                )
                .show_cancel(true)
                .ok_text("停用")
                .on_ok(move |_, window, cx| {
                    let _ = this.update(cx, |view, cx| view.set_enabled(false, window, cx));
                    true
                })
        });
    }

    // ---- 辅助 ----

    /// 当前操作目标（设备 + 选中包名）。
    fn target(&self) -> Option<(String, String)> {
        Some((self.serial.clone()?, self.selected.clone()?))
    }

    fn notify_warn(&mut self, window: &mut Window, message: &str, cx: &mut Context<Self>) {
        crate::services::operation_log::notify_warn(window, cx, message);
        cx.notify();
    }
}

impl Render for AppsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let accent_fg = cx.theme().accent_foreground;
        let success = cx.theme().success;
        let warning = cx.theme().warning;
        let danger = cx.theme().danger;
        let fg = cx.theme().foreground;

        let rows = self.filtered_packages(cx);
        if self.list_state.item_count() != rows.len() {
            self.list_state
                .reset_with_uniform_height(rows.len(), px(ROW_HEIGHT));
        }

        let weak = cx.weak_entity();
        let selected = self.selected.clone();
        let scope = self.scope;
        let serial_text = self.serial.clone().unwrap_or_else(|| "无设备".to_string());
        let loading = self.loading;
        let error = self.error.clone();
        let busy = self.busy_text.clone();
        let total = self.packages.len();
        let shown = rows.len();
        let empty = !loading && self.packages.is_empty();
        let no_device = self.serial.is_none();
        // 批量操作所需快照（rows 随后被列表闭包 move，先在此算好——KI-011：渲染期只读）
        let checked_count = self.checked.len();
        let rows_snapshot = rows.clone();
        let all_checked = !rows.is_empty() && rows.iter().all(|p| self.checked.contains(&p.package));

        // ---------- 左侧：应用列表 ----------
        let list_pane = {
            let weak_rows = weak.clone();
            let checked = self.checked.clone();
            // 真实图标快照（渲染期只读；Arc 克隆廉价）
            let icons_snapshot = self.icons.clone();
            let app_list = list(self.list_state.clone(), move |ix, _window, _cx| {
                let Some(pkg) = rows.get(ix) else {
                    return div().into_any_element();
                };
                let name = pkg.package.clone();
                let icon = icons_snapshot.get(&name).cloned();
                let is_selected = selected.as_deref() == Some(name.as_str());
                let is_checked = checked.contains(&name);
                let click_weak = weak_rows.clone();
                let click_name = name.clone();
                let check_weak = weak_rows.clone();
                let check_name = name.clone();

                let version = pkg
                    .version_code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "—".to_string());
                let uid_text = pkg
                    .uid
                    .map(|u| format!("{u}"))
                    .unwrap_or_else(|| "—".to_string());
                let running = pkg.pid.is_some();
                // 已停用应用：PID 列显示「已停用」（第三轮返工 #2）
                let (pid_text, pid_color) = if pkg.disabled {
                    ("已停用".to_string(), warning)
                } else if running {
                    (pkg.pid.map(|p| p.to_string()).unwrap_or_default(), success)
                } else {
                    ("未运行".to_string(), muted_fg)
                };
                // XP 主题选中行为经典蓝底白字；默认主题 accent_foreground 与 accent 对比色一致
                let name_color = if is_selected {
                    accent_fg
                } else if pkg.disabled {
                    muted_fg
                } else {
                    fg
                };
                let sub_color = if is_selected { accent_fg } else { muted_fg };
                let pid_text_color = if is_selected { accent_fg } else { pid_color };

                h_flex()
                    .id(SharedString::from(format!("app-row-{name}")))
                    .h(px(ROW_HEIGHT))
                    .w_full()
                    .px_2()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .when(is_selected, |this| this.bg(accent))
                    .on_click(move |_, _, cx| {
                        let _ = click_weak.update(cx, |view, cx| {
                            view.select_package(click_name.clone(), cx)
                        });
                    })
                    // 批量卸载勾选框（点击勾选也会经行 on_click 选中该行，无副作用）
                    .child(
                        Checkbox::new(SharedString::from(format!("app-check-{name}")))
                            .small()
                            .checked(is_checked)
                            .on_change(move |value, _, cx| {
                                let _ = check_weak.update(cx, |view, cx| {
                                    view.toggle_check(check_name.clone(), *value, cx)
                                });
                            }),
                    )
                    .child(
                        div()
                            .size(px(18.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(match icon {
                                // 真实图标（后台提取并预解码，失败/自适应 XML 时走兜底）
                                Some(render) => img(render)
                                    .size(px(18.))
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element(),
                                None => Icon::new(if pkg.disabled {
                                    IconName::Ban
                                } else if pkg.is_system {
                                    IconName::Shield
                                } else {
                                    IconName::AppWindow
                                })
                                .small()
                                .text_color(if pkg.disabled || pkg.is_system {
                                    muted_fg
                                } else {
                                    success
                                })
                                .into_any_element(),
                            }),
                    )
                    .child(
                        Label::new(name)
                            .text_sm()
                            .text_color(name_color)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Label::new(version)
                            .text_xs()
                            .text_color(sub_color)
                            .w(px(120.))
                            .flex_none(),
                    )
                    .child(
                        Label::new(uid_text)
                            .text_xs()
                            .text_color(sub_color)
                            .w(px(60.))
                            .flex_none(),
                    )
                    .child(
                        Label::new(pid_text)
                            .text_xs()
                            .text_color(pid_text_color)
                            .w(px(70.))
                            .flex_none(),
                    )
                    .into_any_element()
            });

            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .bg(theme_bg)
                // 列标题行
                .child(
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px_2()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        // 勾选列占位（与行内 Checkbox 宽度对齐）
                        .child(div().w(px(16.)).flex_none())
                        .child(Icon::new(IconName::AppWindow).small().text_color(muted_fg))
                        .child(
                            Label::new("包名")
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(Label::new("版本").text_xs().text_color(muted_fg).w(px(120.)).flex_none())
                        .child(Label::new("UID").text_xs().text_color(muted_fg).w(px(60.)).flex_none())
                        .child(Label::new("进程").text_xs().text_color(muted_fg).w(px(70.)).flex_none()),
                )
                // 列表区（空态时显示居中提示）
                // 拖放目标容器必须带 .id() 否则 hitbox 不注册、on_drop 静默失效（KI-015）。
                // 从 PC 拖 .apk 进来直接安装（整改⑤）。
                .child({
                    let weak_drop = weak.clone();
                    div()
                        .id("apps-list-drop-area")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        .child(app_list.size_full())
                        // 虚拟列表纵向滚动条（ListState 实现 ScrollbarHandle；
                        // Always 常驻显示——用户反馈自动隐藏时看不到滚动条）。
                        // 必须包一层 absolute + inset_0：Scrollbar 自身是 absolute
                        // 宽高 100% 且无 inset，裸 div 父容器为 block 布局时静态位置
                        // 会落在前一个占满高度的列表之后（右下角），只剩角落一小截。
                        .child(
                            div().absolute().inset_0().child(
                                Scrollbar::vertical(&self.list_state)
                                    .id("apps-vscroll")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                        )
                        .on_drop(move |paths: &ExternalPaths, window, cx| {
                            let _ = weak_drop.update(cx, |view, cx| {
                                view.drop_install(paths, window, cx)
                            });
                        })
                        .when(empty, |this| {
                            this.child(
                                v_flex()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .items_center()
                                    .justify_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(IconName::AppWindow)
                                            .large()
                                            .text_color(muted_fg),
                                    )
                                    .child(
                                        Label::new(if no_device {
                                            "没有可用的在线设备，请先连接设备"
                                        } else {
                                            "当前口径下没有应用，可切换口径或点击刷新"
                                        })
                                        .text_sm()
                                        .text_color(muted_fg),
                                    ),
                            )
                        })
                })
        };

        // ---------- 右侧：详情面板 ----------
        let detail_pane = self.render_detail(&weak, cx);

        // ---------- 工具栏 ----------
        let weak_refresh = weak.clone();
        let weak_scope = weak.clone();
        let weak_install = weak.clone();
        let weak_check_all = weak.clone();
        let weak_check_clear = weak.clone();
        let weak_batch_uninstall = weak.clone();
        let scope_label = scope.label();

        let toolbar = h_flex()
            .w_full()
            .h(px(34.))
            .px_2()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("apps-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label("刷新")
                    .disabled(loading)
                    .on_click(move |_, _, cx| {
                        let _ = weak_refresh.update(cx, |view, cx| view.reload(cx));
                    }),
            )
            .child(
                Button::new("apps-scope")
                    .ghost()
                    .small()
                    .icon(IconName::Funnel)
                    .label(scope_label)
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu: PopupMenu, _, _| {
                        let mut menu = menu.min_w(px(180.));
                        for option in [
                            PackageScope::ThirdParty,
                            PackageScope::System,
                            PackageScope::All,
                        ] {
                            let weak = weak_scope.clone();
                            let is_current = option == scope;
                            menu = menu.item(
                                PopupMenuItem::new(format!(
                                    "{}{}",
                                    if is_current { "✓ " } else { "" },
                                    option.label()
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| view.set_scope(option, cx));
                                }),
                            );
                        }
                        menu
                    }),
            )
            .child(
                div()
                    .w(px(200.))
                    .child(crate::ui::theme::xp_input(Input::new(&self.search), cx).small().cleanable(true)),
            )
            .when(checked_count > 0, |this| {
                this.child(div().w(px(8.)))
                    .child(
                        Button::new("apps-check-all")
                            .ghost()
                            .small()
                            .icon(if all_checked {
                                IconName::SquareCheck
                            } else {
                                IconName::Square
                            })
                            .label(if all_checked { "取消全选" } else { "全选本页" })
                            .on_click(move |_, _, cx| {
                                let select = !all_checked;
                                let rows = rows_snapshot.clone();
                                let _ = weak_check_all.update(cx, |view, cx| {
                                    view.set_checked_all(&rows, select, cx)
                                });
                            }),
                    )
                    .child(
                        Label::new(format!("已选 {checked_count}"))
                            .text_xs()
                            .text_color(fg),
                    )
                    .child(
                        Button::new("apps-check-clear")
                            .ghost()
                            .small()
                            .label("清空勾选")
                            .on_click(move |_, _, cx| {
                                let _ = weak_check_clear.update(cx, |view, cx| {
                                    view.set_checked_all(&[], false, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("apps-batch-uninstall")
                            .danger()
                            .small()
                            .icon(IconName::Trash)
                            .label(format!("卸载选中（{checked_count}）"))
                            .tooltip("批量卸载勾选的应用（二次确认后逐个执行）")
                            .on_click(move |_, window, cx| {
                                let _ = weak_batch_uninstall.update(cx, |view, cx| {
                                    view.confirm_uninstall_checked(window, cx)
                                });
                            }),
                    )
            })
            .child(div().flex_1())
            .child(
                Button::new("apps-install")
                    .primary()
                    .small()
                    .icon(IconName::Upload)
                    .label("安装 APK")
                    .tooltip("选择一个或多个 APK 安装（多选按 Split APK 处理，覆盖安装保留数据）")
                    .on_click(move |_, window, cx| {
                        let _ =
                            weak_install.update(cx, |view, cx| view.pick_and_install(window, cx));
                    }),
            );

        // ---------- 状态栏 ----------
        let status_text = if loading {
            format!("正在加载应用列表（{serial_text}）…")
        } else {
            format!("设备 {serial_text} ｜ {scope_label} {total} 个 ｜ 当前显示 {shown} 个")
        };
        let status_bar = h_flex()
            .w_full()
            .h(px(24.))
            .px_2()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(border)
            .child(
                Label::new(status_text)
                    .text_xs()
                    .text_color(muted_fg)
                    .flex_none(),
            )
            .when_some(busy, |this, text| {
                this.child(
                    Label::new(text.to_string())
                        .text_xs()
                        .text_color(warning)
                        .flex_none(),
                )
            })
            .when_some(error, |this, err| {
                this.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .items_center()
                        .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                        .child(
                            Label::new(err.to_string())
                                .text_xs()
                                .text_color(danger)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
            });

        // ---------- 主体 ----------
        // 前台应用横幅（返工 R5）：展示当前前台 Activity 的包名/类名，
        // 并提供「选中此应用」快捷入口（若在当前列表中）。渲染期只读自身字段。
        let fg_snapshot = self.foreground.clone();
        let fg_in_list = fg_snapshot
            .as_ref()
            .map(|f| self.packages.iter().any(|p| p.package == f.package))
            .unwrap_or(false);
        let weak_fg = weak.clone();
        let foreground_bar = fg_snapshot.map(|f| {
            let pkg = f.package.clone();
            let weak_sel = weak_fg.clone();
            let in_list = fg_in_list;
            h_flex()
                .w_full()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .bg(gpui::hsla(0.58, 0.5, 0.5, 0.10))
                .child(
                    Icon::new(IconName::AppWindow)
                        .small()
                        .text_color(success)
                        .flex_none(),
                )
                .child(Label::new("前台应用").text_xs().text_color(muted_fg).flex_none())
                .child(
                    Label::new(f.package.clone())
                        .text_xs()
                        .text_color(fg)
                        .font_semibold()
                        .flex_none(),
                )
                .child(
                    Label::new(format!("· {}", f.activity))
                        .text_xs()
                        .text_color(muted_fg)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                // 在当前列表中时可一键选中查看详情
                .when(in_list, |this| {
                    this.child(
                        Button::new("apps-fg-select")
                            .ghost()
                            .xsmall()
                            .label("查看此应用")
                            .on_click(move |_, _, cx| {
                                let pkg = pkg.clone();
                                let _ = weak_sel.update(cx, |view, cx| {
                                    view.select_package(pkg, cx);
                                });
                            }),
                    )
                })
        });

        // 目录选择器浮层由 Root 层渲染（共享 DirPickerView，整改 #6/#8）
        v_flex()
            .size_full()
            .bg(theme_bg)
            .child(toolbar)
            .when_some(foreground_bar, |this, bar| this.child(bar))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_stretch()
                    .child(list_pane)
                    .child(detail_pane),
            )
            .child(status_bar)
    }
}

impl AppsView {

    /// 右侧详情面板（无选中时显示提示；选中时懒加载 dumpsys 结果）。
    fn render_detail(&self, weak: &WeakEntity<Self>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme_bg = cx.theme().background;
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let success = cx.theme().success;
        let warning = cx.theme().warning;
        let danger = cx.theme().danger;

        let Some(package) = self.selected.clone() else {
            return v_flex()
                .w(px(DETAIL_WIDTH))
                .h_full()
                .border_1()
                .border_color(border)
                .rounded_lg()
                .overflow_hidden()
                .bg(theme_bg)
                .items_center()
                .justify_center()
                .gap_1()
                .child(Icon::new(IconName::Info).large().text_color(muted_fg))
                .child(
                    Label::new("选择左侧应用查看详情")
                        .text_sm()
                        .text_color(muted_fg),
                )
                .into_any_element();
        };

        // 运行状态取列表中的 PID（启动/停止后已刷新）
        let running_pid = self
            .packages
            .iter()
            .find(|p| p.package == package)
            .and_then(|p| p.pid);
        let is_system = self
            .packages
            .iter()
            .find(|p| p.package == package)
            .map(|p| p.is_system)
            .unwrap_or(false);
        let is_disabled = self
            .packages
            .iter()
            .find(|p| p.package == package)
            .map(|p| p.disabled)
            .unwrap_or(false);

        let weak_launch = weak.clone();
        let weak_stop = weak.clone();
        let weak_clear = weak.clone();
        let weak_uninstall = weak.clone();
        let weak_export = weak.clone();
        let weak_toggle_enabled = weak.clone();

        // 操作按钮行（卸载/清数据/停用走二次确认对话框，约束 3.5-2）
        let actions = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("app-launch")
                    .ghost()
                    .small()
                    .icon(IconName::Play)
                    .label("启动")
                    .disabled(is_disabled)
                    .on_click(move |_, window, cx| {
                        let _ = weak_launch.update(cx, |view, cx| view.launch(window, cx));
                    }),
            )
            .child(
                Button::new("app-stop")
                    .ghost()
                    .small()
                    .icon(IconName::Square)
                    .label("停止")
                    .tooltip("am force-stop 强制停止应用进程")
                    .disabled(is_disabled)
                    .on_click(move |_, window, cx| {
                        let _ = weak_stop.update(cx, |view, cx| view.force_stop(window, cx));
                    }),
            )
            .child(
                Button::new("app-export")
                    .ghost()
                    .small()
                    .icon(IconName::Download)
                    .label("导出")
                    .tooltip("导出 APK 到本地下载目录（split 应用逐个导出，进度见底部任务面板）")
                    .on_click(move |_, window, cx| {
                        let _ = weak_export.update(cx, |view, cx| view.export_apk(window, cx));
                    }),
            )
            // 停用/启用（第三轮返工 #2）：按当前状态二选一；停用二次确认
            .child(if is_disabled {
                Button::new("app-enable")
                    .ghost()
                    .small()
                    .icon(IconName::CirclePower)
                    .label("启用")
                    .tooltip("pm enable 恢复应用（数据保留）")
                    .on_click(move |_, window, cx| {
                        let _ = weak_toggle_enabled.update(cx, |view, cx| {
                            view.set_enabled(true, window, cx)
                        });
                    })
            } else {
                Button::new("app-disable")
                    .ghost()
                    .small()
                    .icon(IconName::Ban)
                    .label("停用")
                    .tooltip("pm disable-user 停用应用（数据保留，可启用恢复）：需二次确认")
                    .on_click(move |_, window, cx| {
                        let _ = weak_toggle_enabled.update(cx, |view, cx| {
                            view.confirm_disable(window, cx)
                        });
                    })
            })
            .child(
                Button::new("app-clear")
                    .ghost()
                    .small()
                    .icon(IconName::Eraser)
                    .label("清数据")
                    .tooltip("危险操作：需二次确认")
                    .on_click(move |_, window, cx| {
                        let _ =
                            weak_clear.update(cx, |view, cx| view.confirm_clear_data(window, cx));
                    }),
            )
            .child(
                Button::new("app-uninstall")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .label("卸载")
                    .tooltip("危险操作：需二次确认")
                    .on_click(move |_, window, cx| {
                        let _ =
                            weak_uninstall.update(cx, |view, cx| view.confirm_uninstall(window, cx));
                    }),
            );

        // 徽标行：系统应用 / 已停用 / debuggable / split / 运行中
        let badges = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .flex_wrap()
            .when(is_system, |this| this.child(badge("系统应用", muted_fg)))
            .when(is_disabled, |this| this.child(badge("已停用", warning)))
            .when(
                self.detail.as_ref().map(|d| d.is_debuggable()).unwrap_or(false),
                |this| this.child(badge("DEBUGGABLE", warning)),
            )
            .when(
                self.detail.as_ref().map(|d| d.is_split()).unwrap_or(false),
                |this| {
                    this.child(badge(
                        &format!(
                            "SPLIT ×{}",
                            self.detail.as_ref().map(|d| d.apk_paths.len()).unwrap_or(0)
                        ),
                        success,
                    ))
                },
            )
            .when_some(running_pid, |this, pid| {
                this.child(badge(&format!("运行中 PID {pid}"), success))
            });

        // 详情内容（加载中/错误/成功三态）
        let body: gpui::AnyElement = if self.detail_loading {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_3()
                .gap_1()
                .items_center()
                .justify_center()
                .child(Icon::new(IconName::RefreshCw).large().text_color(muted_fg))
                .child(Label::new("正在查询应用信息…").text_xs().text_color(muted_fg))
                .into_any_element()
        } else if let Some(err) = &self.detail_error {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_3()
                .gap_1()
                .items_start()
                .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                .child(
                    Label::new(err.to_string())
                        .text_xs()
                        .text_color(danger)
                        .w_full(),
                )
                .into_any_element()
        } else if let Some(detail) = &self.detail {
            self.render_detail_body(detail, running_pid, cx)
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_3()
                .items_center()
                .justify_center()
                .child(Label::new("暂无详情").text_xs().text_color(muted_fg))
                .into_any_element()
        };

        v_flex()
            .w(px(DETAIL_WIDTH))
            .h_full()
            .border_1()
            .border_color(border)
            .rounded_lg()
            .overflow_hidden()
            .bg(theme_bg)
            // 标题
            .child(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Package).small().text_color(muted_fg))
                    .child(
                        Label::new(package)
                            .text_sm()
                            .font_semibold()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    ),
            )
            .child(badges)
            .child(actions)
            .child(body)
            .into_any_element()
    }

    /// 详情主体：信息表 + APK 路径 + 权限列表（权限区可滚动）。
    fn render_detail_body(
        &self,
        detail: &AppDetail,
        running_pid: Option<u32>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let success = cx.theme().success;
        let warning = cx.theme().warning;
        let muted_bg = cx.theme().muted;
        let border = cx.theme().border;
        let mono_font = cx.theme().mono_font_family.clone();

        let rows: Vec<(&str, String)> = vec![
            (
                "版本",
                match (detail.version_name.as_deref(), detail.version_code) {
                    (Some(name), Some(code)) => format!("{name}（code {code}）"),
                    (Some(name), None) => name.to_string(),
                    (None, Some(code)) => format!("versionCode {code}"),
                    (None, None) => "—".to_string(),
                },
            ),
            (
                "UID",
                detail.uid.map(|u| u.to_string()).unwrap_or_else(|| "—".into()),
            ),
            (
                "PID",
                running_pid
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "未运行".into()),
            ),
            (
                "SDK",
                match (detail.min_sdk, detail.target_sdk) {
                    (Some(min), Some(target)) => format!("min {min} / target {target}"),
                    _ => "—".to_string(),
                },
            ),
            (
                "ABI",
                detail.abi.clone().unwrap_or_else(|| "无原生库".into()),
            ),
            (
                "首次安装",
                detail.first_install_time.clone().unwrap_or_else(|| "—".into()),
            ),
            (
                "最后更新",
                detail.last_update_time.clone().unwrap_or_else(|| "—".into()),
            ),
            // 安装路径显示缩短 base64 随机段（整改 #5：~~xxxx==… 太长像乱码）；
            // 复制按钮复制的是原始完整路径（不修改原始数据，约束 3.3-4）
            (
                "安装路径",
                detail
                    .code_path
                    .as_deref()
                    .map(humanize_apk_path)
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "数据目录",
                detail.data_dir.clone().unwrap_or_else(|| "—".into()),
            ),
        ];

        // 每行可复制的原始值（gpui Label 不支持文本选中，用复制按钮替代——整改 #5）
        let raw_values: Vec<String> = vec![
            match (detail.version_name.as_deref(), detail.version_code) {
                (Some(name), Some(code)) => format!("{name} (code {code})"),
                (Some(name), None) => name.to_string(),
                (None, Some(code)) => code.to_string(),
                (None, None) => String::new(),
            },
            detail.uid.map(|u| u.to_string()).unwrap_or_default(),
            running_pid.map(|p| p.to_string()).unwrap_or_default(),
            match (detail.min_sdk, detail.target_sdk) {
                (Some(min), Some(target)) => format!("{min}/{target}"),
                _ => String::new(),
            },
            detail.abi.clone().unwrap_or_default(),
            detail.first_install_time.clone().unwrap_or_default(),
            detail.last_update_time.clone().unwrap_or_default(),
            detail.code_path.clone().unwrap_or_default(), // 原始完整路径
            detail.data_dir.clone().unwrap_or_default(),
        ];

        let weak_copy = cx.weak_entity();
        let info_table = v_flex()
            .w_full()
            .gap_0p5()
            .children(rows.into_iter().zip(raw_values).enumerate().map(
                |(ix, ((label, value), raw))| {
                    let weak = weak_copy.clone();
                    let copy_value = raw.clone();
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_start()
                        .child(
                            Label::new(label)
                                .text_xs()
                                .text_color(muted_fg)
                                .w(px(64.))
                                .flex_none(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Label::new(value)
                                        .text_xs()
                                        .font_family(mono_font.clone())
                                        .w_full(),
                                ),
                        )
                        .when(!copy_value.is_empty(), |this| {
                            this.child(
                                Button::new(SharedString::from(format!("copy-field-{ix}")))
                                    .ghost()
                                    .small()
                                    .icon(IconName::Copy)
                                    .tooltip("复制原始值")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak.update(cx, |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_value.clone(),
                                            ));
                                            crate::services::operation_log::notify_info(
                                                window,
                                                cx,
                                                "已复制到剪贴板",
                                            );
                                        });
                                    }),
                            )
                        })
                },
            ));

        // APK 路径列表（split 应用多条）。显示用缩短后的路径，复制按钮给原始路径。
        let apk_section = if detail.apk_paths.is_empty() {
            None
        } else {
            let weak_apk = cx.weak_entity();
            Some(
                v_flex()
                    .w_full()
                    .gap_0p5()
                    .child(
                        Label::new(format!("APK 文件（{} 个）", detail.apk_paths.len()))
                            .text_xs()
                            .text_color(muted_fg)
                            .font_semibold(),
                    )
                    .children(detail.apk_paths.iter().enumerate().map(|(ix, path)| {
                        let weak = weak_apk.clone();
                        let raw = path.clone();
                        h_flex()
                            .w_full()
                            .px_1()
                            .py_0p5()
                            .gap_1()
                            .items_center()
                            .rounded_sm()
                            .bg(muted_bg)
                            .child(
                                Label::new(humanize_apk_path(path))
                                    .text_xs()
                                    .font_family(mono_font.clone())
                                    .truncate()
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                Button::new(SharedString::from(format!("copy-apk-path-{ix}")))
                                    .ghost()
                                    .small()
                                    .icon(IconName::Copy)
                                    .tooltip("复制设备端原始路径")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak.update(cx, |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                raw.clone(),
                                            ));
                                            crate::services::operation_log::notify_info(
                                                window,
                                                cx,
                                                format!("已复制 APK 路径：{raw}"),
                                            );
                                        });
                                    }),
                            )
                    })),
            )
        };

        // 权限列表（granted 状态着色）
        let granted_map: std::collections::HashMap<&str, bool> = detail
            .granted
            .iter()
            .map(|(name, granted)| (name.as_str(), *granted))
            .collect();
        let granted_count = detail.granted.iter().filter(|(_, g)| *g).count();

        let permission_rows = detail
            .requested_permissions
            .iter()
            .map(|name| {
                let state = granted_map.get(name.as_str()).copied();
                let (icon, color, state_text) = match state {
                    Some(true) => (IconName::ShieldCheck, success, "已授予"),
                    Some(false) => (IconName::Shield, muted_fg, "未授予"),
                    None => (IconName::Shield, warning, "未记录"),
                };
                h_flex()
                    .w_full()
                    .gap_1()
                    .items_center()
                    .child(Icon::new(icon).small().text_color(color))
                    .child(
                        Label::new(name.clone())
                            .text_xs()
                            .font_family(mono_font.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(Label::new(state_text).text_xs().text_color(color).flex_none())
            })
            .collect::<Vec<_>>();

        // 「复制全部权限」：把 权限名=granted/未授予 列表复制到剪贴板
        // （gpui Label 不支持文本选中，统一用复制按钮，整改 #5）
        let weak_perm = cx.weak_entity();
        let perm_dump: String = detail
            .requested_permissions
            .iter()
            .map(|name| {
                format!(
                    "{} = {}",
                    name,
                    match granted_map.get(name.as_str()).copied() {
                        Some(true) => "granted",
                        Some(false) => "denied",
                        None => "unknown",
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let has_perms = !detail.requested_permissions.is_empty();

        let permission_section = v_flex()
            .w_full()
            .gap_0p5()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        Label::new(format!(
                            "请求权限（{} 项，已授予 {} 项）",
                            detail.requested_permissions.len(),
                            granted_count
                        ))
                        .text_xs()
                        .text_color(muted_fg)
                        .font_semibold()
                        .flex_1()
                        .min_w_0(),
                    )
                    .when(has_perms, |this| {
                        this.child(
                            Button::new("copy-all-permissions")
                                .ghost()
                                .small()
                                .icon(IconName::Copy)
                                .label("复制全部")
                                .tooltip("复制权限名与授予状态列表")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_perm.update(cx, |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            perm_dump.clone(),
                                        ));
                                        crate::services::operation_log::notify_info(
                                            window,
                                            cx,
                                            "已复制全部权限列表",
                                        );
                                    });
                                }),
                        )
                    }),
            )
            .when(permission_rows.is_empty(), |this| {
                this.child(Label::new("无请求权限").text_xs().text_color(muted_fg))
            })
            .children(permission_rows);

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            // 信息表 + APK 路径（内容有限，随权限区一起滚动更稳妥：整体放入滚动容器）
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2()
                            .p_2()
                            .child(info_table)
                            .when_some(apk_section, |this, section| this.child(section))
                            .child(
                                div()
                                    .w_full()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(border)
                                    .child(permission_section),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// 小徽标（详情面板状态标识）。
fn badge(text: &str, color: Hsla) -> gpui::AnyElement {
    h_flex()
        .px_1()
        .py_0p5()
        .rounded_sm()
        .border_1()
        .border_color(color)
        .child(Label::new(text.to_string()).text_xs().text_color(color))
        .into_any_element()
}
