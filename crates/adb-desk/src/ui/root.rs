// 根视图：持有全局应用状态，组合顶部工具栏、左侧导航、中间内容区与底部面板。
use std::time::Duration;

use gpui::{
    AnyWindowHandle, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div,
};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::config::{AppConfig, ThemeModeChoice, WindowBoundsConfig};
use crate::ui::pages::{self, ModulePage};
use crate::ui::{bottom_panel, sidebar, theme, title_bar};

/// 应用根状态。UI 状态集中于此，避免各页面互相持有。
pub struct Root {
    /// 应用配置（退出时持久化窗口位置等）。
    config: AppConfig,
    /// 当前激活的模块页面。
    active_module: ModulePage,
    /// 左侧导航栏是否折叠（仅图标模式）。
    sidebar_collapsed: bool,
    /// 底部面板是否展开。
    bottom_panel_open: bool,
    /// 底部面板当前选中的标签页索引。
    bottom_panel_tab: usize,
    /// 后台任务演示状态（验证 UI 不被耗时任务阻塞）。
    demo_state: SharedString,
    /// 持有窗口句柄，用于退出时保存窗口位置。
    window_handle: Option<AnyWindowHandle>,
}

impl Root {
    /// 创建根视图。config 由 main 在打开窗口前加载。
    pub fn new(config: AppConfig) -> Self {
        Self {
            sidebar_collapsed: config.sidebar_collapsed,
            bottom_panel_open: config.bottom_panel_open,
            config,
            active_module: ModulePage::default(),
            bottom_panel_tab: 0,
            demo_state: "空闲".into(),
            window_handle: None,
        }
    }

    /// 窗口即将关闭时同步保存窗口位置与布局状态。
    /// 说明：不能用 on_app_quit——窗口关闭会先释放 Root 实体，
    /// 届时 WeakEntity 更新静默失败，回调永远不会执行（已实测验证）。
    pub fn save_on_close(&mut self, window: &Window) {
        if let gpui::WindowBounds::Windowed(bounds) = window.window_bounds() {
            self.config.window_bounds = Some(WindowBoundsConfig {
                x: bounds.origin.x.into(),
                y: bounds.origin.y.into(),
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
            });
        }
        self.config.save();
    }

    /// 首次 render 时记录窗口句柄（构造时尚无窗口）。
    fn ensure_window_handle(&mut self, window: &Window) {
        if self.window_handle.is_none() {
            self.window_handle = Some(window.window_handle());
        }
    }

    /// 切换当前模块页面。
    pub fn set_module(&mut self, module: ModulePage, cx: &mut Context<Self>) {
        if self.active_module != module {
            self.active_module = module;
            cx.notify();
        }
    }

    /// 切换左侧导航栏折叠状态。状态变化即时持久化（点击频率低，无需防抖）。
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.config.sidebar_collapsed = self.sidebar_collapsed;
        self.config.save();
        cx.notify();
    }

    /// 切换底部面板展开状态。状态变化即时持久化。
    pub fn toggle_bottom_panel(&mut self, cx: &mut Context<Self>) {
        self.bottom_panel_open = !self.bottom_panel_open;
        self.config.bottom_panel_open = self.bottom_panel_open;
        self.config.save();
        cx.notify();
    }

    /// 设置底部面板标签页。
    pub fn set_bottom_panel_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.bottom_panel_tab = index;
        cx.notify();
    }

    /// 循环切换主题：浅色 → 深色 → 跟随系统 → 浅色，并持久化到配置文件。
    pub fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme_mode = match self.config.theme_mode {
            ThemeModeChoice::Light => ThemeModeChoice::Dark,
            ThemeModeChoice::Dark => ThemeModeChoice::System,
            ThemeModeChoice::System => ThemeModeChoice::Light,
        };
        theme::apply_theme(self.config.theme_mode, Some(window), cx);
        self.config.save();
        let name = match self.config.theme_mode {
            ThemeModeChoice::Light => "浅色",
            ThemeModeChoice::Dark => "深色",
            ThemeModeChoice::System => "跟随系统",
        };
        window.push_notification(Notification::info(format!("主题已切换为：{name}")), cx);
        cx.notify();
    }

    /// 演示后台任务：后台执行器上等待 3 秒后回投 UI 更新状态。
    /// 用于验证耗时任务不会阻塞界面（AGENTS.md 约束 3.4-1）。
    pub fn run_demo_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.demo_state = "后台任务运行中……".into();
        cx.notify();

        // cx.spawn 提供 (WeakEntity<Self>, AsyncApp)：等待放在后台执行器，
        // 完成后回到主线程更新状态。整个过程 UI 保持响应。
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |root, cx| {
                root.demo_state = "后台任务已完成（3 秒耗时未阻塞界面）".into();
                cx.notify();
            });
        })
        .detach();

        window.push_notification(
            Notification::info("已启动 3 秒后台任务，期间界面可正常操作"),
            cx,
        );
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_window_handle(window);

        let weak_root = cx.weak_entity();
        let theme_mode = self.config.theme_mode;
        let demo_state = self.demo_state.clone();

        // 顶部工具栏。
        let title_bar = title_bar::render(
            weak_root.clone(),
            theme_mode,
            self.sidebar_collapsed,
            self.bottom_panel_open,
            cx,
        );

        // 左侧导航栏。
        let nav = sidebar::render(self.sidebar_collapsed, self.active_module, weak_root.clone());

        // 中间内容区：仅渲染当前模块页面（未激活模块不创建视图、不启动后台任务）。
        // 注意：必须用 v_flex/h_flex（= display:flex + 方向）；
        // gpui 的 flex_col()/flex_row() 只设方向不设 display，单独使用无效。
        let content = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(pages::render(self.active_module, &weak_root, &demo_state, cx));

        // 内容列：内容区 + 可选的底部面板。
        let main_area = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(content)
            .when(self.bottom_panel_open, |this| {
                this.child(bottom_panel::render(self.bottom_panel_tab, weak_root.clone(), cx))
            });

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(title_bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(nav)
                    .child(main_area),
            )
    }
}
