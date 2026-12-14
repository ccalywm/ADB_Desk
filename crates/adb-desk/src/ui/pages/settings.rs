// 设置页：主题切换、ADB 路径管理（第二阶段）、后台任务演示。
// 后续阶段将扩展 Logcat 缓存容量等配置项。
use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, hsla};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::ui::pages::PageContext;

/// 渲染设置页。
pub fn render(ctx: &PageContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let root_info = ctx.root.read_with(cx, |root, _| {
        (
            root.adb_info().clone(),
            root.config_adb_path(),
            root.demo_state().to_string(),
        )
    });
    // Root 实体在窗口存续期间必然存活；读取失败时页面无法渲染，直接兜底空值
    let Ok((adb_info, configured_path, demo_state)) = root_info else {
        return Label::new("页面状态异常").text_sm().into_any_element();
    };

    let theme_ctx = ctx.clone();
    let demo_ctx = ctx.clone();
    let border = cx.theme().border;
    let muted_fg = cx.theme().muted_foreground;

    v_flex()
        .size_full()
        .p_6()
        .gap_4()
        .overflow_y_scrollbar()
        .child(Label::new("设置").text_xl().font_semibold())
        // 外观设置：主题循环切换
        .child(section(
            "外观",
            border,
            h_flex()
                .gap_3()
                .items_center()
                .child(Label::new("主题模式：").text_sm())
                .child(
                    Button::new("cycle-theme")
                        .small()
                        .outline()
                        .icon(IconName::SunMoon)
                        .label("切换主题")
                        .tooltip("浅色 → 深色 → 跟随系统 循环切换")
                        .on_click(move |_, window, cx| {
                            let _ = theme_ctx.root.update(cx, |r, cx| r.cycle_theme(window, cx));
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
    let warning_bg = hsla(0.09, 0.85, 0.5, 0.15);
    let danger = cx.theme().danger;

    // 手动路径输入框（keyed state：跨渲染保留输入内容；首次创建时回填配置值）
    let initial_value = configured_path.unwrap_or("").to_string();
    let input_state = window.use_keyed_state("adb-path-input", cx, move |window, cx| {
        InputState::new(window, cx)
            .placeholder(r"例如 C:\Android\Sdk\platform-tools\adb.exe（留空则自动检测）")
            .default_value(initial_value)
    });
    if let Some(path) = configured_path {
        // 配置值变化时同步输入框（仅当内容不同，避免打断用户输入）
        let current = input_state.read(cx).value().to_string();
        if current != path {
            input_state.update(cx, |state, cx| {
                state.set_value(path.to_string(), window, cx);
            });
        }
    }

    // 候选列表
    let candidate_list = v_flex().gap_1().children(adb_info.candidates.iter().map(|c| {
        let version_text = c
            .version
            .as_ref()
            .map(|v| format!("版本 {v}"))
            .unwrap_or_else(|| "无法执行（版本未知）".to_string());
        let is_chosen = adb_info.path.as_deref() == Some(c.path.as_str());
        h_flex()
            .gap_2()
            .items_center()
            .px_2()
            .py_1()
            .rounded_md()
            .when(is_chosen, |this| this.bg(cx.theme().muted))
            .child(
                Icon::new(if is_chosen {
                    IconName::CircleCheck
                } else {
                    IconName::Circle
                })
                .xsmall()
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
    }));

    let apply_ctx = ctx.clone();
    let redetect_ctx = ctx.clone();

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
            .when_some(adb_info.conflict.clone(), |this, (v1, v2)| {
                this.child(
                    h_flex()
                        .gap_2()
                        .items_start()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(warning_bg)
                        .child(Icon::new(IconName::TriangleAlert).small().flex_shrink_0())
                        .child(
                            Label::new(format!(
                                "检测到多个 ADB 版本不一致（{v1} 与 {v2}）。混用可能导致 ADB Server 被反复重启，影响 Android Studio 等其他工具。建议统一为同一版本（本工具不会自动替换或终止你的 ADB Server）。"
                            ))
                            .text_xs(),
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
                                    .child(Input::new(&input_state).cleanable(true)),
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
