// 左侧导航栏：8 个功能模块入口 + 底部设置入口 + 底部应用图标/版本号，支持折叠为图标模式。
// 点击菜单项通过 WeakEntity<Root> 切换当前模块页面。
use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, App, BoxShadow, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    WeakEntity, div, hsla, img, linear_color_stop, linear_gradient, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::label::Label;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::ui::pages::ModulePage;
use crate::ui::root::Root;
use crate::ui::theme;

/// 侧栏「关于」入口与关于页共用的应用图标（根目录 icon.jpg，编译期嵌入；
/// 只构造一次，避免每次渲染重复拷贝/哈希图片字节）。
pub fn app_icon_image() -> &'static Arc<Image> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    ICON.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Jpeg,
            include_bytes!("../../../../icon.jpg").to_vec(),
        ))
    })
}

/// 渲染左侧导航栏。
pub fn render(
    collapsed: bool,
    active: ModulePage,
    root: WeakEntity<Root>,
    cx: &App,
) -> impl IntoElement {
    // XP 经典主题：整体改造为经典任务窗格（Task Pane，D-061 视觉精修）；
    // 其他主题保持组件库 Sidebar 原貌，避免影响默认浅色/深色外观。
    if theme::is_xp_active(cx) {
        return render_xp(collapsed, active, root, cx);
    }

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

    // 底部设置项自绘为与上方导航项一致的整行样式（左对齐图标 + 文字）：
    // 用 Button 会因 flex 拉伸而内容居中，且空白区域不响应点击
    // （用户反馈：文字靠左、整行可点）。配色/尺寸对齐 SidebarMenuItem。
    let theme = cx.theme();
    let hover_bg = theme.sidebar_accent.opacity(0.8);
    let hover_fg = theme.sidebar_accent_foreground;
    let active_bg = theme.tokens.sidebar_accent;
    let active_fg = theme.sidebar_accent_foreground;
    let radius = theme.radius;
    let settings_active = active == ModulePage::Settings;
    let about_active = active == ModulePage::About;
    let version_badge = format!("v{}", env!("CARGO_PKG_VERSION"));

    // 底部：设置入口 + 关于入口（原静态 V1.0.0 标签改为可点击「关于」菜单项，
    // 右侧保留小字号版本号徽标）。
    let settings_item = div()
        .id("sidebar-settings-item")
        .w_full()
        .rounded(radius)
        .text_sm()
        .when(settings_active, |this| {
            this.font_medium().bg(active_bg).text_color(active_fg)
        })
        .when(!settings_active, |this| {
            this.hover(move |this| this.bg(hover_bg).text_color(hover_fg))
        })
        .on_click({
            let footer_root = footer_root.clone();
            move |_, window, cx| {
                let _ = footer_root.update(cx, |r, cx| {
                    r.set_module(ModulePage::Settings, window, cx)
                });
            }
        })
        .child(
            h_flex()
                .w_full()
                .gap_x_2()
                .p_2()
                .when(!collapsed, |this| this.h_7())
                .when(collapsed, |this| this.justify_center())
                .child(Icon::new(IconName::Settings).small())
                // 用纯文本子节点而非 Label：文字颜色随父级 hover/active 继承
                .when(!collapsed, |this| this.child(div().truncate().child("设置"))),
        );

    let about_item = div()
        .id("sidebar-about-item")
        .w_full()
        .rounded(radius)
        .text_sm()
        .when(about_active, |this| {
            this.font_medium().bg(active_bg).text_color(active_fg)
        })
        .when(!about_active, |this| {
            this.hover(move |this| this.bg(hover_bg).text_color(hover_fg))
        })
        .on_click({
            let about_root = footer_root.clone();
            move |_, window, cx| {
                let _ = about_root.update(cx, |r, cx| {
                    r.set_module(ModulePage::About, window, cx)
                });
            }
        })
        .child(
            h_flex()
                .w_full()
                .gap_x_2()
                .p_2()
                .items_center()
                .when(!collapsed, |this| this.h_7())
                .when(collapsed, |this| this.justify_center())
                .child(
                    img(app_icon_image().clone())
                        .size(px(18.))
                        .flex_none()
                        .object_fit(ObjectFit::Contain),
                )
                .when(!collapsed, |this| {
                    this.child(div().truncate().child("关于")).child(div().flex_1()).child(
                        div()
                            .rounded(px(3.))
                            .px(px(5.))
                            .py(px(1.))
                            .bg(if about_active {
                                theme.sidebar_accent_foreground.opacity(0.22)
                            } else {
                                theme.sidebar_accent.opacity(0.18)
                            })
                            .child(
                                Label::new(version_badge.clone())
                                    .text_size(px(10.))
                                    .text_color(if about_active {
                                        theme.sidebar_accent_foreground
                                    } else {
                                        theme.sidebar_foreground.opacity(0.72)
                                    }),
                            ),
                    )
                }),
        );

    // 不使用 SidebarFooter：其自身带 hover 高亮与圆角内边距；改为普通纵向容器。
    Sidebar::new("main-sidebar")
        .collapsible(SidebarCollapsible::Icon)
        .collapsed(collapsed)
        .w(px(220.))
        .child(SidebarGroup::new("功能模块").child(menu))
        .footer(
            v_flex()
                .w_full()
                .gap_2()
                .pt_1()
                .child(settings_item)
                .child(about_item),
        )
        .into_any_element()
}

/// XP 经典主题左侧任务窗格（Task Pane）：整栏天蓝渐变底 + 白边分组卡片。
fn render_xp(
    collapsed: bool,
    active: ModulePage,
    root: WeakEntity<Root>,
    _cx: &App,
) -> AnyElement {
    let width = if collapsed { px(48.) } else { px(220.) };
    let settings_active = active == ModulePage::Settings;
    let about_active = active == ModulePage::About;
    let version_badge = format!("v{}", env!("CARGO_PKG_VERSION"));

    // 功能模块分组卡片：白边分组框，标题条改用更饱满的左深右亮横向渐变
    // （#0046C7 → #3A86FF），顶角 5px，底部 1px 亮蓝高光分隔线 #73ADFF。
    let nav_items = ModulePage::nav_items()
        .into_iter()
        .enumerate()
        .map(|(idx, module)| {
            let item_root = root.clone();
            let is_active = module == active;
            div()
                .id(("xp-nav-item", idx))
                .w_full()
                .rounded(px(3.))
                .border_1()
                .border_color(if is_active {
                    rgb(0x174596).into()
                } else {
                    hsla(0.0, 0.0, 1.0, 0.0)
                })
                // 选中态：垂直立体微渐变 + 1px 深蓝描边 + 顶部 1px 亮蓝高光。
                .when(is_active, |this| {
                    this.bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgb(0x3C81F0), 0.0),
                        linear_color_stop(rgb(0x2259B8), 1.0),
                    ))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), rgb(0x6AA5FF).into()).inset(),
                    ])
                })
                // 未选中 hover：透明白高亮 + 1px 浅蓝边框，文字保持深蓝高亮。
                .when(!is_active, |this| {
                    this.hover(|s| {
                        s.bg(hsla(0.0, 0.0, 1.0, 0.55))
                            .border_color(rgb(0x7DA2CE))
                    })
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let _ = item_root.update(cx, |r, cx| r.set_module(module, window, cx));
                })
                .child(
                    h_flex()
                        .w_full()
                        .h(px(30.))
                        .px(px(8.))
                        .gap_2()
                        .items_center()
                        .when(collapsed, |this| this.justify_center())
                        .child(
                            // 恢复各模块经典彩色图标（未选中）；选中统一反白。
                            Icon::new(module.icon())
                                .small()
                                .flex_none()
                                .text_color(if is_active {
                                    rgb(0xFFFFFF).into()
                                } else {
                                    module.icon_color()
                                }),
                        )
                        .when(!collapsed, |this| {
                            this.child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .when(is_active, |d| {
                                        d.font_semibold().text_color(rgb(0xFFFFFF))
                                    })
                                    .when(!is_active, |d| d.text_color(rgb(0x0B3385)))
                                    .child(module.title()),
                            )
                        }),
                )
        });

    let nav_card = v_flex()
        .w_full()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(0xFFFFFF))
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(px(26.))
                .px(px(6.))
                .items_center()
                .when(collapsed, |this| this.justify_center())
                .rounded_tl(px(5.))
                .rounded_tr(px(5.))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgb(0x0046C7), 0.0),
                    linear_color_stop(rgb(0x3A86FF), 1.0),
                ))
                .border_b_1()
                .border_color(rgb(0x73ADFF))
                .child(
                    Label::new(if collapsed { "模块" } else { "功能模块" })
                        .font_semibold()
                        .text_size(px(13.))
                        .text_color(rgb(0xFFFFFF)),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .bg(rgb(0xD6DFF7))
                .p(px(4.))
                .gap(px(4.))
                .children(nav_items),
        );

    // 底部设置项（与菜单项同款 XP 任务窗格行样式）。
    let settings_item = div()
        .id("sidebar-settings-item")
        .w_full()
        .rounded(px(3.))
        .border_1()
        .border_color(if settings_active {
            rgb(0x174596).into()
        } else {
            hsla(0.0, 0.0, 1.0, 0.0)
        })
        .when(settings_active, |this| {
            this.bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0x3C81F0), 0.0),
                linear_color_stop(rgb(0x2259B8), 1.0),
            ))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), rgb(0x6AA5FF).into()).inset(),
            ])
        })
        .when(!settings_active, |this| {
            this.hover(|s| {
                s.bg(hsla(0.0, 0.0, 1.0, 0.55))
                    .border_color(rgb(0x7DA2CE))
            })
        })
        .cursor_pointer()
        .on_click({
            let settings_root = root.clone();
            move |_, window, cx| {
                let _ = settings_root.update(cx, |r, cx| {
                    r.set_module(ModulePage::Settings, window, cx)
                });
            }
        })
        .child(
            h_flex()
                .w_full()
                .h(px(30.))
                .px(px(8.))
                .gap_2()
                .items_center()
                .when(collapsed, |this| this.justify_center())
                .child(
                    Icon::new(IconName::Settings)
                        .small()
                        .flex_none()
                        .text_color(if settings_active {
                            rgb(0xFFFFFF)
                        } else {
                            rgb(0x0B3385)
                        }),
                )
                .when(!collapsed, |this| {
                    this.child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .when(settings_active, |d| {
                                d.font_semibold().text_color(rgb(0xFFFFFF))
                            })
                            .when(!settings_active, |d| d.text_color(rgb(0x0B3385)))
                            .child("设置"),
                    )
                }),
        );

    // 底部「关于」入口：原静态版本号品牌行改造为可点击菜单项，左侧应用图标 +
    // 「关于」，右侧小字号版本号徽标；折叠态仅显示应用图标。
    let about_item = div()
        .id("sidebar-about-item")
        .w_full()
        .rounded(px(3.))
        .border_1()
        .border_color(if about_active {
            rgb(0x174596).into()
        } else {
            hsla(0.0, 0.0, 1.0, 0.0)
        })
        .when(about_active, |this| {
            this.bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0x3C81F0), 0.0),
                linear_color_stop(rgb(0x2259B8), 1.0),
            ))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), rgb(0x6AA5FF).into()).inset(),
            ])
        })
        .when(!about_active, |this| {
            this.hover(|s| {
                s.bg(hsla(0.0, 0.0, 1.0, 0.55))
                    .border_color(rgb(0x7DA2CE))
            })
        })
        .cursor_pointer()
        .on_click({
            let about_root = root.clone();
            move |_, window, cx| {
                let _ = about_root.update(cx, |r, cx| {
                    r.set_module(ModulePage::About, window, cx)
                });
            }
        })
        .child(
            h_flex()
                .w_full()
                .h(px(30.))
                .px(px(8.))
                .gap_2()
                .items_center()
                .when(collapsed, |this| this.justify_center())
                .child(
                    img(app_icon_image().clone())
                        .size(px(18.))
                        .flex_none()
                        .object_fit(ObjectFit::Contain),
                )
                .when(!collapsed, |this| {
                    this.child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .when(about_active, |d| {
                                d.font_semibold().text_color(rgb(0xFFFFFF))
                            })
                            .when(!about_active, |d| d.text_color(rgb(0x0B3385)))
                            .child("关于"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .rounded(px(3.))
                            .px(px(5.))
                            .py(px(1.))
                            .border_1()
                            .border_color(if about_active {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(0x8FA8DD)
                            })
                            .child(
                                Label::new(version_badge.clone())
                                    .text_size(px(10.))
                                    .text_color(if about_active {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(0x0B3385)
                                    }),
                            ),
                    )
                }),
        );

    let bottom_card = v_flex()
        .w_full()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(0xFFFFFF))
        .overflow_hidden()
        .child(
            v_flex()
                .w_full()
                .bg(rgb(0xD6DFF7))
                .p(px(4.))
                .gap(px(4.))
                .child(settings_item)
                .child(about_item),
        );

    v_flex()
        .id("main-sidebar")
        .flex_none()
        .h_full()
        .w(width)
        .p(px(4.))
        .gap(px(6.))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0x7BA2E7), 0.0),
            linear_color_stop(rgb(0x6375D6), 1.0),
        ))
        .child(nav_card)
        .child(div().flex_1())
        .child(bottom_card)
        .into_any_element()
}
