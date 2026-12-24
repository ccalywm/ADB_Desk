// 左侧导航栏：8 个功能模块入口 + 底部设置入口，支持折叠为图标模式。
// 点击菜单项通过 WeakEntity<Root> 切换当前模块页面。
use gpui::{
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu,
    SidebarMenuItem,
};
use gpui_kit::component::{Collapsible as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;

use crate::ui::pages::ModulePage;
use crate::ui::root::Root;

/// 渲染左侧导航栏。
pub fn render(collapsed: bool, active: ModulePage, root: WeakEntity<Root>) -> impl IntoElement {
    // 8 个模块入口组成一个分组菜单。
    let menu = SidebarMenu::new().children(
        ModulePage::nav_items().into_iter().map(|module| {
            let root = root.clone();
            // 彩色导航图标（返工 G3：参考现代 IDE 侧栏，固定色相在深浅主题下
            // 均清晰可辨；SidebarMenuItem 直接渲染 Icon 子元素，配色得以保留）
            let colored_icon = Icon::new(module.icon()).text_color(module.icon_color());
            SidebarMenuItem::new(module.title())
                .icon(colored_icon)
                .active(module == active)
                .on_click(move |_, window, cx| {
                    // on_click 回调自带 window 参数，直接传入；
                    // 不用 update_in（其内部查窗口映射，失败时静默吞掉更新）
                    let _ = root.update(cx, |r, cx| r.set_module(module, window, cx));
                })
        }),
    );

    let footer_root = root;

    Sidebar::new("main-sidebar")
        .collapsible(SidebarCollapsible::Icon)
        .collapsed(collapsed)
        .w(px(220.))
        .header(
            SidebarHeader::new()
                .collapsed(collapsed)
                .child(Icon::new(IconName::Blocks).small())
                .when(!collapsed, |this| {
                    this.child(Label::new("ADB Desk").font_semibold())
                }),
        )
        .child(SidebarGroup::new("功能模块").child(menu))
        .footer(
            SidebarFooter::new()
                .collapsed(collapsed)
                .child(
                    // 整行可点击：外层 div 铺满侧栏宽度并绑定点击，
                    // 内层按钮同样 w_full 并保留悬停/提示（用户反馈：点空白处无效）。
                    div()
                        .id("sidebar-settings-item")
                        .w_full()
                        .on_click({
                            let footer_root = footer_root.clone();
                            move |_, window, cx| {
                                let _ = footer_root.update(cx, |r, cx| {
                                    r.set_module(ModulePage::Settings, window, cx)
                                });
                            }
                        })
                        .child(
                            Button::new("open-settings-from-sidebar")
                                .ghost()
                                .small()
                                .icon(IconName::Settings)
                                .when(!collapsed, |this| this.label("设置"))
                                .tooltip("设置")
                                .on_click(move |_, window, cx| {
                                    let _ = footer_root.update(cx, |r, cx| {
                                        r.set_module(ModulePage::Settings, window, cx)
                                    });
                                }),
                        ),
                ),
        )
}
