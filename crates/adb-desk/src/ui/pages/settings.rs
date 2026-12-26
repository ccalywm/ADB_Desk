// 设置页：主题切换、ADB 路径管理（第二阶段）、scrcpy 路径管理（第八阶段）、
// 默认导出目录（第五阶段）、后台任务演示。
use gpui::{
    AnyElement, App, AppContext as _, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, hsla, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::ui::pages::PageContext;

/// 手动路径输入框的 keyed state（返工 R6 修复「点应用无效」）。
///
/// 除输入框本身外，额外记住 `synced_from`——上次同步进输入框的配置值。
/// 只有当配置真的变化（应用成功写回 / 重新自动检测清空）时才把新值回写
/// 输入框；用户打字产生的每次 notify→重渲染不会触发回写（`synced_from`
/// 不变），从根上消除旧实现「逐键被旧配置值抹掉」的 bug。
struct PathInputState {
    input: Entity<InputState>,
    /// 上次同步进输入框的配置值（None = 配置为空/自动检测）
    synced_from: Option<String>,
}

/// 文件选择器允许的 adb 可执行文件名（跨平台，大小写不敏感精确匹配）。
fn adb_file_names() -> Vec<String> {
    vec!["adb".to_string(), "adb.exe".to_string()]
}

/// 文件选择器允许的 scrcpy 可执行文件名（跨平台）。
fn scrcpy_file_names() -> Vec<String> {
    vec!["scrcpy".to_string(), "scrcpy.exe".to_string()]
}

/// 渲染设置页。
/// 注意：渲染数据来自 ctx.snapshot（Root::render 组装的快照），
/// 禁止在此 read_with Root——渲染期间 Root 已被可变借用，反向读取会 panic（KI-011）。
pub fn render(ctx: &PageContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let adb_info = ctx.snapshot.adb_info.clone();
    let scrcpy_info = ctx.snapshot.scrcpy_info.clone();
    let configured_path = ctx.snapshot.config_adb_path.clone();
    let configured_scrcpy_path = ctx.snapshot.config_scrcpy_path.clone();
    let demo_state = ctx.snapshot.demo_state.to_string();

    let theme_ctx = ctx.clone();
    let theme_base = ctx.snapshot.theme_mode;
    let demo_ctx = ctx.clone();
    let border = cx.theme().border;
    let muted_fg = cx.theme().muted_foreground;

    v_flex()
        .size_full()
        .p_6()
        .gap_4()
        .overflow_y_scrollbar()
        .child(Label::new("设置").text_xl().font_semibold())
        // 外观设置：外观主题下拉选择（D-061：双入口之一，标题栏仍保留 4 态循环）
        .child(section(
            "外观",
            border,
            h_flex()
                .gap_3()
                .items_center()
                .child(Label::new("外观主题：").text_sm())
                .child(
                    Button::new("theme-mode-dropdown")
                        .small()
                        .outline()
                        .icon(IconName::SunMoon)
                        .label(theme_base.label())
                        .dropdown_caret(true)
                        .tooltip("选择界面外观主题（浅色 / 深色 / 跟随系统 / XP 经典）")
                        .dropdown_menu(move |menu: PopupMenu, _, _| {
                            let mut menu = menu.min_w(px(140.));
                            for option in [
                                crate::config::ThemeModeChoice::Light,
                                crate::config::ThemeModeChoice::Dark,
                                crate::config::ThemeModeChoice::System,
                                crate::config::ThemeModeChoice::XpLuna,
                            ] {
                                let is_current = option == theme_base;
                                let item_ctx = theme_ctx.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!(
                                        "{}{}",
                                        if is_current { "✓ " } else { "" },
                                        option.label()
                                    ))
                                    .on_click(move |_, window, cx| {
                                        let _ = item_ctx.root.update(cx, |r, cx| {
                                            r.set_theme_mode(option, window, cx)
                                        });
                                    }),
                                );
                            }
                            menu
                        }),
                ),
        ))
        // ADB 路径管理（第二阶段）
        .child(render_adb_section(
            ctx,
            window,
            cx,
            &adb_info,
            configured_path.as_deref(),
            border,
            muted_fg,
        ))
        // scrcpy 路径管理（第八阶段）
        .child(render_scrcpy_section(
            ctx,
            window,
            cx,
            &scrcpy_info,
            configured_scrcpy_path.as_deref(),
            border,
            muted_fg,
        ))
        // scrcpy 投屏参数（返工 R6 阶段 2：从投屏页移入设置模块）
        .child(render_scrcpy_params_section(ctx, border, muted_fg))
        // 默认导出目录（第五阶段整改：导出 APK / 日志等落地位置）
        .child(render_export_dir_section(ctx, border, muted_fg))
        // 后台任务演示：验证耗时任务不阻塞 UI（第一阶段任务 1.15）
        .child(section(
            "后台任务演示",
            border,
            v_flex()
                .gap_3()
                .child(
                    Label::new("点击下方按钮启动一个 3 秒后台任务。任务运行期间界面保持响应，可继续切换页面、折叠面板。")
                        .text_sm(),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Button::new("run-demo-task")
                                .small()
                                .primary()
                                .icon(IconName::Play)
                                .label("启动后台任务")
                                .on_click(move |_, window, cx| {
                                    let _ = demo_ctx.root.update(cx, |r, cx| {
                                        r.run_demo_task(window, cx)
                                    });
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Label::new("状态：").text_sm())
                                .child(Label::new(demo_state).text_sm().font_medium()),
                        ),
                ),
        ))
        .into_any_element()
}

/// ADB 区块：当前路径与版本、候选列表、冲突警告、手动指定输入框。
fn render_adb_section(
    ctx: &PageContext,
    window: &mut Window,
    cx: &mut App,
    adb_info: &crate::ui::root::AdbInfo,
    configured_path: Option<&str>,
    border: gpui::Hsla,
    muted_fg: gpui::Hsla,
) -> impl IntoElement {
    let warning_bg = hsla(0.09, 0.85, 0.5, 0.12);
    let warning_color = cx.theme().warning;
    let danger = cx.theme().danger;

    // 手动路径输入框（返工 R6 修复「点应用无效」）：
    // 旧实现在**每次渲染**都把配置值回写进输入框——而 gpui 的 use_keyed_state
    // 会把 InputState 的 notify（每次按键都发）转发给当前视图触发重渲染，
    // 于是用户每敲一个字符就被配置旧值抹掉，点「应用」提交的始终是旧值。
    // 现在用 PathInputState 记住「上次同步的配置值」，只在配置**真的变化**
    // （应用成功 / 重新自动检测清空）时回写一次，打字过程零干扰。
    let cfg_now = configured_path.map(|s| s.to_string());
    let initial = cfg_now.clone().unwrap_or_default();
    let path_state = window.use_keyed_state("adb-path-input", cx, |window, cx| PathInputState {
        input: cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(r"例如 C:\Android\Sdk\platform-tools\adb.exe（留空则自动检测）")
                .default_value(initial)
        }),
        synced_from: cfg_now.clone(),
    });
    if path_state.read(cx).synced_from != cfg_now {
        let target = cfg_now.clone().unwrap_or_default();
        path_state.update(cx, |st, cx| {
            st.input.update(cx, |input, cx| {
                input.set_value(target, window, cx);
            });
            st.synced_from = cfg_now.clone();
        });
    }
    let input_state = path_state.read(cx).input.clone();

    // 候选列表（用户 2026-12-25：多个候选可点击直接选用，不再只是展示）
    let muted_bg = cx.theme().muted;
    let hover_bg = muted_bg.opacity(0.6);
    let candidate_list = v_flex().gap_1().children(
        adb_info
            .candidates
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let version_text = c
                    .version
                    .as_ref()
                    .map(|v| format!("版本 {v}"))
                    .unwrap_or_else(|| "无法执行（版本未知）".to_string());
                let is_chosen = adb_info.path.as_deref() == Some(c.path.as_str());
                let selectable = c.version.is_some() && !is_chosen;
                let root = ctx.root.clone();
                let path = c.path.clone();
                h_flex()
                    .id(("adb-candidate", ix))
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(is_chosen, |this| this.bg(muted_bg))
                    .when(selectable, |this| {
                        this.cursor_pointer()
                            .hover(move |this| this.bg(hover_bg))
                            .on_click(move |_, _, cx| {
                                let path = path.clone();
                                let _ = root.update(cx, |root, cx| {
                                    root.apply_manual_adb_path(path, cx)
                                });
                            })
                    })
                    .child(
                        Icon::new(if is_chosen {
                            IconName::CircleCheck
                        } else {
                            IconName::Circle
                        })
                        .small()
                        .text_color(if is_chosen {
                            hsla(0.38, 0.72, 0.45, 1.0)
                        } else {
                            muted_fg
                        }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(Label::new(c.path.clone()).text_sm().truncate())
                            .child(
                                Label::new(format!("{} · {}", c.source, version_text))
                                    .text_xs()
                                    .text_color(muted_fg),
                            ),
                    )
            }),
    );

    let apply_ctx = ctx.clone();
    let redetect_ctx = ctx.clone();
    let browse_ctx = ctx.clone();
    // 浏览回调里「选中即应用」需独立的 ctx 克隆（apply_ctx 要留给「应用」按钮，
    // 否则被浏览按钮的 move 闭包捕获后无法再用，E0382）
    let browse_apply_ctx = ctx.clone();
    // 浏览起始目录：当前配置路径的父目录（顺手定位），否则 None 用默认目录
    let browse_start = configured_path
        .map(std::path::Path::new)
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    section(
        "ADB",
        border,
        v_flex()
            .gap_3()
            // 当前状态
            .child(match (&adb_info.path, &adb_info.version) {
                (Some(path), Some(version)) => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleCheck).small().text_color(hsla(0.38, 0.72, 0.45, 1.0)))
                    .child(Label::new(format!("当前：{path}（版本 {version}）")).text_sm())
                    .into_any_element(),
                (Some(path), None) => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                    .child(Label::new(format!("当前：{path}（无法获取版本）")).text_sm())
                    .into_any_element(),
                _ => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                    .child(
                        Label::new("未检测到可用的 ADB。请安装 Android SDK Platform Tools，或在下方手动指定 adb 路径。")
                            .text_sm(),
                    )
                    .into_any_element(),
            })
            // 版本冲突警告（KI-002：只提示不处理，约束 3.1-10）
            // 布局对齐设备发现页顶部提示栏：v_flex(w_full) 分标题行 + 说明行，
            // 说明行由父容器约束宽度自动换行，避免 h_flex 内 Label 不换行溢出
            .when_some(adb_info.conflict.clone(), |this, (v1, v2)| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(warning_bg)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .small()
                                        .text_color(warning_color)
                                        .flex_none(),
                                )
                                .child(
                                    Label::new(format!(
                                        "检测到多个 ADB 版本不一致（{v1} 与 {v2}）"
                                    ))
                                    .text_xs()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal(),
                                ),
                        )
                        .child(
                            Label::new(
                                "混用可能导致 ADB Server 被反复重启，影响 Android Studio 等其他工具。建议统一为同一版本（本工具不会自动替换或终止你的 ADB Server）。",
                            )
                            .text_xs()
                            .text_color(muted_fg)
                            .w_full()
                            .whitespace_normal(),
                        ),
                )
            })
            // 手动指定路径被拒（返工 R6：原来静默回退，用户点「应用」无反馈）
            .when_some(adb_info.manual_rejected.clone(), |this, rejected| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(hsla(0.0, 0.75, 0.5, 0.14))
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(IconName::CircleAlert)
                                        .small()
                                        .text_color(danger)
                                        .flex_none(),
                                )
                                .child(
                                    Label::new("手动指定的 ADB 路径不可用，已回退自动检测")
                                        .text_xs()
                                        .text_color(danger)
                                        .flex_1()
                                        .min_w_0()
                                        .whitespace_normal(),
                                ),
                        )
                        .child(
                            Label::new(rejected)
                                .text_xs()
                                .text_color(danger)
                                .w_full()
                                .whitespace_normal(),
                        ),
                )
            })
            // 检测到的候选
            .when(!adb_info.candidates.is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .child(Label::new("检测到的 ADB：").text_sm())
                        .child(candidate_list),
                )
            })
            // 手动指定
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new("手动指定 adb 路径：").text_sm())
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(crate::ui::theme::xp_input(Input::new(&input_state), cx).cleanable(true)),
                            )
                            .child(
                                Button::new("browse-adb-path")
                                    .small()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label("浏览…")
                                    .tooltip("用自绘文件选择器定位 adb 可执行文件")
                                    .on_click(move |_, _, cx| {
                                        let root = browse_ctx.root.clone();
                                        let path_state = path_state.clone();
                                        let apply_ctx = browse_apply_ctx.clone();
                                        let _ = root.update(cx, |root, cx| {
                                            root.open_file_picker(
                                                "选择 adb 可执行文件".into(),
                                                browse_start.clone(),
                                                adb_file_names(),
                                                Box::new(move |result, window, cx| {
                                                    let Some((file, _)) = result else {
                                                        return; // 取消：零副作用
                                                    };
                                                    let text = file.to_string_lossy().to_string();
                                                    // 写回输入框（synced_from 同步更新，防下次渲染被抹回）
                                                    let value = text.clone();
                                                    path_state.update(cx, |st, cx| {
                                                        st.input.update(cx, |input, cx| {
                                                            input.set_value(value, window, cx);
                                                        });
                                                        st.synced_from = Some(text.clone());
                                                    });
                                                    crate::services::operation_log::notify_info(
                                                        window,
                                                        cx,
                                                        format!("已选择 adb：{text}，正在应用…"),
                                                    );
                                                    // 直接应用（省去再点「应用」）
                                                    let _ = apply_ctx.root.update(cx, |root, cx| {
                                                        root.apply_manual_adb_path(text, cx)
                                                    });
                                                }),
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("apply-adb-path")
                                    .small()
                                    .primary()
                                    .label("应用")
                                    .on_click(move |_, _, cx| {
                                        let path = input_state.read(cx).value().to_string();
                                        let _ = apply_ctx.root.update(cx, |root, cx| {
                                            root.apply_manual_adb_path(path, cx)
                                        });
                                    }),
                            ),
                    )
                    .child(
                        Button::new("redetect-adb")
                            .small()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .label("重新自动检测")
                            .on_click(move |_, _, cx| {
                                let _ = redetect_ctx.root.update(cx, |root, cx| {
                                    root.apply_manual_adb_path(String::new(), cx)
                                });
                            }),
                    ),
            ),
    )
}

/// scrcpy 区块（第八阶段）：当前路径与版本、候选列表、手动指定输入框、
/// Apache-2.0 许可声明（仅集成官方可执行程序，不修改不分发其代码）。
fn render_scrcpy_section(
    ctx: &PageContext,
    window: &mut Window,
    cx: &mut App,
    scrcpy_info: &crate::ui::root::ScrcpyInfo,
    configured_path: Option<&str>,
    border: gpui::Hsla,
    muted_fg: gpui::Hsla,
) -> impl IntoElement {
    let danger = cx.theme().danger;

    // 手动路径输入框（返工 R6 修复，同 ADB 区块：synced_from 守卫防逐键回写）
    let cfg_now = configured_path.map(|s| s.to_string());
    let initial = cfg_now.clone().unwrap_or_default();
    let path_state = window.use_keyed_state("scrcpy-path-input", cx, |window, cx| PathInputState {
        input: cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(r"例如 D:\app\scrcpy-win64\scrcpy.exe（留空则自动检测）")
                .default_value(initial)
        }),
        synced_from: cfg_now.clone(),
    });
    if path_state.read(cx).synced_from != cfg_now {
        let target = cfg_now.clone().unwrap_or_default();
        path_state.update(cx, |st, cx| {
            st.input.update(cx, |input, cx| {
                input.set_value(target, window, cx);
            });
            st.synced_from = cfg_now.clone();
        });
    }
    let input_state = path_state.read(cx).input.clone();

    // 候选列表（用户 2026-12-25：多个候选可点击直接选用，不再只是展示）
    let muted_bg = cx.theme().muted;
    let hover_bg = muted_bg.opacity(0.6);
    let candidate_list = v_flex().gap_1().children(
        scrcpy_info
            .candidates
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let version_text = c
                    .version
                    .as_ref()
                    .map(|v| format!("版本 {v}"))
                    .unwrap_or_else(|| "无法执行（版本未知）".to_string());
                let is_chosen = scrcpy_info.path.as_deref() == Some(c.path.as_str());
                let selectable = c.version.is_some() && !is_chosen;
                let root = ctx.root.clone();
                let path = c.path.clone();
                h_flex()
                    .id(("scrcpy-candidate", ix))
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(is_chosen, |this| this.bg(muted_bg))
                    .when(selectable, |this| {
                        this.cursor_pointer()
                            .hover(move |this| this.bg(hover_bg))
                            .on_click(move |_, _, cx| {
                                let path = path.clone();
                                let _ = root.update(cx, |root, cx| {
                                    root.apply_manual_scrcpy_path(path, cx)
                                });
                            })
                    })
                    .child(
                        Icon::new(if is_chosen {
                            IconName::CircleCheck
                        } else {
                            IconName::Circle
                        })
                        .small()
                        .text_color(if is_chosen {
                            hsla(0.38, 0.72, 0.45, 1.0)
                        } else {
                            muted_fg
                        }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(Label::new(c.path.clone()).text_sm().truncate())
                            .child(
                                Label::new(format!("{} · {}", c.source, version_text))
                                    .text_xs()
                                    .text_color(muted_fg),
                            ),
                    )
            }),
    );

    let apply_ctx = ctx.clone();
    let redetect_ctx = ctx.clone();
    let browse_ctx = ctx.clone();
    // 浏览回调「选中即应用」用独立克隆（apply_ctx 留给「应用」按钮）
    let browse_apply_ctx = ctx.clone();
    // 浏览起始目录：当前配置路径的父目录（顺手定位），否则 None 用默认目录
    let browse_start = configured_path
        .map(std::path::Path::new)
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    section(
        "scrcpy 投屏",
        border,
        v_flex()
            .gap_3()
            // 当前状态
            .child(match (&scrcpy_info.path, &scrcpy_info.version) {
                (Some(path), Some(version)) => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleCheck).small().text_color(hsla(0.38, 0.72, 0.45, 1.0)))
                    .child(Label::new(format!("当前：{path}（版本 {version}）")).text_sm())
                    .into_any_element(),
                (Some(path), None) => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                    .child(Label::new(format!("当前：{path}（无法获取版本）")).text_sm())
                    .into_any_element(),
                _ => h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::CircleAlert).small().text_color(danger))
                    .child(
                        Label::new(
                            "未检测到 scrcpy。请从官方发布页（github.com/Genymobile/scrcpy/releases）下载解压后，在下方指定 scrcpy 可执行文件路径。",
                        )
                        .text_sm(),
                    )
                    .into_any_element(),
            })
            // 许可与集成方式声明（约束：遵守 Apache-2.0 许可与版权声明）
            .child(
                Label::new(
                    "本工具仅调用官方 scrcpy 可执行程序（Apache-2.0 许可，© Genymobile），不修改、不重新分发其代码，不重写其协议。",
                )
                .text_xs()
                .text_color(muted_fg),
            )
            // 手动指定路径被拒（返工 R6，同 ADB 区块；布局同样改为可换行提示栏）
            .when_some(scrcpy_info.manual_rejected.clone(), |this, rejected| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(hsla(0.0, 0.75, 0.5, 0.14))
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(IconName::CircleAlert)
                                        .small()
                                        .text_color(danger)
                                        .flex_none(),
                                )
                                .child(
                                    Label::new("手动指定的 scrcpy 路径不可用，已回退自动检测")
                                        .text_xs()
                                        .text_color(danger)
                                        .flex_1()
                                        .min_w_0()
                                        .whitespace_normal(),
                                ),
                        )
                        .child(
                            Label::new(rejected)
                                .text_xs()
                                .text_color(danger)
                                .w_full()
                                .whitespace_normal(),
                        ),
                )
            })
            // 检测到的候选
            .when(!scrcpy_info.candidates.is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .child(Label::new("检测到的 scrcpy：").text_sm())
                        .child(candidate_list),
                )
            })
            // 手动指定
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new("手动指定 scrcpy 路径：").text_sm())
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(crate::ui::theme::xp_input(Input::new(&input_state), cx).cleanable(true)),
                            )
                            .child(
                                Button::new("browse-scrcpy-path")
                                    .small()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label("浏览…")
                                    .tooltip("用自绘文件选择器定位 scrcpy 可执行文件")
                                    .on_click(move |_, _, cx| {
                                        let root = browse_ctx.root.clone();
                                        let path_state = path_state.clone();
                                        let apply_ctx = browse_apply_ctx.clone();
                                        let _ = root.update(cx, |root, cx| {
                                            root.open_file_picker(
                                                "选择 scrcpy 可执行文件".into(),
                                                browse_start.clone(),
                                                scrcpy_file_names(),
                                                Box::new(move |result, window, cx| {
                                                    let Some((file, _)) = result else {
                                                        return; // 取消：零副作用
                                                    };
                                                    let text = file.to_string_lossy().to_string();
                                                    let value = text.clone();
                                                    path_state.update(cx, |st, cx| {
                                                        st.input.update(cx, |input, cx| {
                                                            input.set_value(value, window, cx);
                                                        });
                                                        st.synced_from = Some(text.clone());
                                                    });
                                                    crate::services::operation_log::notify_info(
                                                        window,
                                                        cx,
                                                        format!("已选择 scrcpy：{text}，正在应用…"),
                                                    );
                                                    let _ = apply_ctx.root.update(cx, |root, cx| {
                                                        root.apply_manual_scrcpy_path(text, cx)
                                                    });
                                                }),
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("apply-scrcpy-path")
                                    .small()
                                    .primary()
                                    .label("应用")
                                    .on_click(move |_, _, cx| {
                                        let path = input_state.read(cx).value().to_string();
                                        let _ = apply_ctx.root.update(cx, |root, cx| {
                                            root.apply_manual_scrcpy_path(path, cx)
                                        });
                                    }),
                            ),
                    )
                    .child(
                        Button::new("redetect-scrcpy")
                            .small()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .label("重新自动检测")
                            .on_click(move |_, _, cx| {
                                let _ = redetect_ctx.root.update(cx, |root, cx| {
                                    root.apply_manual_scrcpy_path(String::new(), cx)
                                });
                            }),
                    ),
            ),
    )
}

/// 默认导出目录区块：显示当前目录、选择新目录、清除。
/// 导出 APK/日志等未设置目录时每次弹窗询问（可选「设为默认」），
/// 设置后直接落地到该目录（第五阶段整改①）。
fn render_export_dir_section(
    ctx: &PageContext,
    border: gpui::Hsla,
    muted_fg: gpui::Hsla,
) -> impl IntoElement {
    let current = ctx.snapshot.export_dir.clone();
    let pick_ctx = ctx.clone();
    let pick_ctx2 = ctx.clone();
    let clear_ctx = ctx.clone();

    let has_dir = current.is_some();
    let display = current
        .unwrap_or_else(|| "未设置（导出时将打开目录选择器询问）".to_string());

    // 选择目录走自绘目录选择器（整改 #8：不用系统对话框）。
    // 设置页场景语义就是"设默认目录"，故回调忽略 remember 勾选直接持久化。
    let choose_button = Button::new("choose-export-dir")
        .small()
        .outline()
        .icon(IconName::FolderOpen)
        .label(if has_dir { "更改…" } else { "选择目录…" })
        .on_click(move |_, _, cx| {
            let root = pick_ctx.root.clone();
            let pick_ctx2 = pick_ctx2.clone();
            let _ = root.update(cx, |root, cx| {
                root.open_dir_picker(
                    "选择默认导出目录".into(),
                    Box::new(move |result, window, cx| {
                        let Some((dir, _remember)) = result else {
                            return; // 取消：零副作用
                        };
                        let root2 = pick_ctx2.root.clone();
                        let dir_text = dir.to_string_lossy().to_string();
                        crate::services::operation_log::notify_info(
                            window,
                            cx,
                            format!("默认导出目录已设置为：{dir_text}"),
                        );
                        let _ = root2.update(cx, |root, cx| {
                            root.set_export_dir(Some(dir_text), cx);
                        });
                    }),
                    cx,
                );
            });
        });

    section(
        "导出",
        border,
        v_flex()
            .gap_2()
            .child(
                Label::new(
                    "默认导出目录：导出 APK、Logcat 日志等文件的落地位置。未设置时每次导出会弹窗询问，并可在弹窗中勾选设为默认。",
                )
                .text_xs()
                .text_color(muted_fg),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(if has_dir {
                            IconName::FolderCheck
                        } else {
                            IconName::FolderOpen
                        })
                        .small()
                        .text_color(if has_dir {
                            hsla(0.38, 0.72, 0.45, 1.0)
                        } else {
                            muted_fg
                        }),
                    )
                    .child(
                        Label::new(display)
                            .text_sm()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(choose_button)
                    .when(has_dir, |this| {
                        this.child(
                            Button::new("clear-export-dir")
                                .small()
                                .ghost()
                                .label("清除")
                                .tooltip("清除后每次导出都会弹窗询问目录")
                                .on_click(move |_, _, cx| {
                                    let _ = clear_ctx
                                        .root
                                        .update(cx, |root, cx| root.set_export_dir(None, cx));
                                }),
                        )
                    }),
            ),
    )
}

/// 设置分组卡片：标题 + 内容。
fn section(title: &str, border: gpui::Hsla, content: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_3()
        .p_4()
        .w_full()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .child(Label::new(title).font_semibold())
        .child(content)
}

// ---- scrcpy 投屏参数（返工 R6 阶段 2：从投屏页移入设置模块）----

/// 分辨率上限可选项（-m；None = 不限制）。
const MAX_SIZE_OPTIONS: [Option<u32>; 5] = [None, Some(1920), Some(1280), Some(1024), Some(720)];
/// 码率可选项（-b Mbps；None = scrcpy 默认 8M）。
const BIT_RATE_OPTIONS: [Option<u32>; 4] = [None, Some(16), Some(4), Some(2)];
/// 帧率可选项（--max-fps；None = 不限制，R6 决策④默认：跟随设备刷新率）。
const FPS_OPTIONS: [Option<u32>; 5] = [None, Some(60), Some(30), Some(20), Some(15)];
/// 宫格刷新间隔可选项（秒，R6 决策③）。
const GRID_INTERVAL_OPTIONS: [u32; 3] = [3, 5, 10];

/// scrcpy 投屏参数区块：分辨率/码率/帧率/只读/静音/同时录屏/宫格刷新。
/// 变更即持久化（Root::set_scrcpy_params，低频写盘 D-009），并推给已存在
/// 的投屏页实时生效。
fn render_scrcpy_params_section(
    ctx: &PageContext,
    border: gpui::Hsla,
    muted_fg: gpui::Hsla,
) -> impl IntoElement {
    let params = ctx.snapshot.scrcpy_params.clone();

    /// 参数变更统一出口：改字段 → Root 持久化 + 推投屏页。
    fn mutate(
        ctx: &PageContext,
        params: crate::config::ScrcpyConfig,
        cx: &mut gpui::App,
    ) {
        let _ = ctx.root.update(cx, |root, cx| root.set_scrcpy_params(params, cx));
    }

    // 下拉/开关回调都是 Fn（非 FnMut）：捕获不可变 base，闭包体内 clone 出
    // 局部 p 再改字段（禁止 mutate/move 捕获的 config，否则 E0594/E0507）。

    // 分辨率下拉
    let size_ctx = ctx.clone();
    let size_base = params.clone();
    let size_dropdown = Button::new("cfg-scrcpy-max-size")
        .outline()
        .small()
        .label(match params.max_size {
            Some(v) => format!("≤{v}px"),
            None => "不限制".to_string(),
        })
        .dropdown_caret(true)
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(110.));
            for option in MAX_SIZE_OPTIONS {
                let is_current = option == size_base.max_size;
                let label = match option {
                    Some(v) => format!("≤{v}px"),
                    None => "不限制".to_string(),
                };
                let item_ctx = size_ctx.clone();
                let item_base = size_base.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!("{}{label}", if is_current { "✓ " } else { "" }))
                        .on_click(move |_, _, cx| {
                            let mut p = item_base.clone();
                            p.max_size = option;
                            mutate(&item_ctx, p, cx);
                        }),
                );
            }
            menu
        });

    // 码率下拉
    let rate_ctx = ctx.clone();
    let rate_base = params.clone();
    let rate_dropdown = Button::new("cfg-scrcpy-bit-rate")
        .outline()
        .small()
        .label(match params.bit_rate_mbps {
            Some(v) => format!("{v}Mbps"),
            None => "默认 8M".to_string(),
        })
        .dropdown_caret(true)
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(110.));
            for option in BIT_RATE_OPTIONS {
                let is_current = option == rate_base.bit_rate_mbps;
                let label = match option {
                    Some(v) => format!("{v}Mbps"),
                    None => "默认 8M".to_string(),
                };
                let item_ctx = rate_ctx.clone();
                let item_base = rate_base.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!("{}{label}", if is_current { "✓ " } else { "" }))
                        .on_click(move |_, _, cx| {
                            let mut p = item_base.clone();
                            p.bit_rate_mbps = option;
                            mutate(&item_ctx, p, cx);
                        }),
                );
            }
            menu
        });

    // 帧率下拉（R6 决策④：默认「不限制」+ 60/30/20/15 档）
    let fps_ctx = ctx.clone();
    let fps_base = params.clone();
    let fps_dropdown = Button::new("cfg-scrcpy-max-fps")
        .outline()
        .small()
        .label(match params.max_fps {
            Some(v) => format!("{v}fps"),
            None => "不限制".to_string(),
        })
        .dropdown_caret(true)
        .tooltip("不限制 = 不传 --max-fps，跟随设备刷新率（scrcpy 无默认值，实测）")
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(110.));
            for option in FPS_OPTIONS {
                let is_current = option == fps_base.max_fps;
                let label = match option {
                    Some(v) => format!("{v}fps"),
                    None => "不限制".to_string(),
                };
                let item_ctx = fps_ctx.clone();
                let item_base = fps_base.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!("{}{label}", if is_current { "✓ " } else { "" }))
                        .on_click(move |_, _, cx| {
                            let mut p = item_base.clone();
                            p.max_fps = option;
                            mutate(&item_ctx, p, cx);
                        }),
                );
            }
            menu
        });

    // 宫格刷新间隔下拉（R6 决策③）
    let grid_ctx = ctx.clone();
    let grid_base = params.clone();
    let grid_dropdown = Button::new("cfg-scrcpy-grid-interval")
        .outline()
        .small()
        .label(format!("{} 秒", params.grid_refresh_secs))
        .dropdown_caret(true)
        .tooltip("投屏页设备宫格缩略图的自动刷新间隔")
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.min_w(px(90.));
            for option in GRID_INTERVAL_OPTIONS {
                let is_current = option == grid_base.grid_refresh_secs;
                let item_ctx = grid_ctx.clone();
                let item_base = grid_base.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!(
                        "{}{option} 秒",
                        if is_current { "✓ " } else { "" }
                    ))
                    .on_click(move |_, _, cx| {
                        let mut p = item_base.clone();
                        p.grid_refresh_secs = option;
                        mutate(&item_ctx, p, cx);
                    }),
                );
            }
            menu
        });

    // 开关项：只读/静音/同时录屏/宫格自动刷新（各捕获独立不可变 base）
    let ctrl_ctx = ctx.clone();
    let ctrl_base = params.clone();
    let audio_ctx = ctx.clone();
    let audio_base = params.clone();
    let rec_ctx = ctx.clone();
    let rec_base = params.clone();
    let gauto_ctx = ctx.clone();
    let gauto_base = params.clone();

    section(
        "scrcpy 投屏参数",
        border,
        v_flex()
            .gap_3()
            .child(
                Label::new("投屏启动参数（对新启动的会话生效；投屏页设备宫格的刷新设置也在此维护）")
                    .text_xs()
                    .text_color(muted_fg),
            )
            .child(
                h_flex()
                    .gap_6()
                    .items_center()
                    .flex_wrap()
                    .child(param_row("分辨率上限", size_dropdown))
                    .child(param_row("码率", rate_dropdown))
                    .child(param_row("帧率", fps_dropdown)),
            )
            .child(
                h_flex()
                    .gap_6()
                    .items_center()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("只读投屏").text_sm())
                            .child(
                                Switch::new("cfg-scrcpy-no-control")
                                    .small()
                                    .checked(params.no_control)
                                    .tooltip("禁用设备控制（-n：仅镜像画面，键鼠不生效）")
                                    .on_change(move |checked, _, cx| {
                                        let mut p = ctrl_base.clone();
                                        p.no_control = *checked;
                                        mutate(&ctrl_ctx, p, cx);
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("静音投屏").text_sm())
                            .child(
                                Switch::new("cfg-scrcpy-no-audio")
                                    .small()
                                    .checked(params.no_audio)
                                    .tooltip("不转发设备音频（--no-audio：投屏窗口静音）")
                                    .on_change(move |checked, _, cx| {
                                        let mut p = audio_base.clone();
                                        p.no_audio = *checked;
                                        mutate(&audio_ctx, p, cx);
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("同时录屏").text_sm())
                            .child(
                                Switch::new("cfg-scrcpy-record")
                                    .small()
                                    .checked(params.record)
                                    .tooltip("投屏同时录制到本地 mp4（scrcpy 原生 -r，落地默认导出目录）")
                                    .on_change(move |checked, _, cx| {
                                        let mut p = rec_base.clone();
                                        p.record = *checked;
                                        mutate(&rec_ctx, p, cx);
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_6()
                    .items_center()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("宫格自动刷新").text_sm())
                            .child(
                                Switch::new("cfg-scrcpy-grid-auto")
                                    .small()
                                    .checked(params.grid_auto_refresh)
                                    .tooltip("投屏页设备宫格定时刷新缩略图（投屏页内也可临时暂停）")
                                    .on_change(move |checked, _, cx| {
                                        let mut p = gauto_base.clone();
                                        p.grid_auto_refresh = *checked;
                                        mutate(&gauto_ctx, p, cx);
                                    }),
                            ),
                    )
                    .child(param_row("宫格刷新间隔", grid_dropdown)),
            ),
    )
}

/// 参数行：标签 + 控件（下拉/开关通用排版）。
fn param_row(label: &str, control: impl IntoElement) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .child(Label::new(label).text_sm())
        .child(control)
}
