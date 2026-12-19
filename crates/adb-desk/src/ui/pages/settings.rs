// 设置页：主题切换、ADB 路径管理（第二阶段）、scrcpy 路径管理（第八阶段）、
// 默认导出目录（第五阶段）、后台任务演示。
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div,
    hsla,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use crate::ui::pages::PageContext;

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

    // 手动路径输入框（keyed state，同 ADB 区块模式）
    let initial_value = configured_path.unwrap_or("").to_string();
    let input_state = window.use_keyed_state("scrcpy-path-input", cx, move |window, cx| {
        InputState::new(window, cx)
            .placeholder(r"例如 D:\app\scrcpy-win64\scrcpy.exe（留空则自动检测）")
            .default_value(initial_value)
    });
    if let Some(path) = configured_path {
        let current = input_state.read(cx).value().to_string();
        if current != path {
            input_state.update(cx, |state, cx| {
                state.set_value(path.to_string(), window, cx);
            });
        }
    }

    // 候选列表
    let candidate_list = v_flex().gap_1().children(scrcpy_info.candidates.iter().map(|c| {
        let version_text = c
            .version
            .as_ref()
            .map(|v| format!("版本 {v}"))
            .unwrap_or_else(|| "无法执行（版本未知）".to_string());
        let is_chosen = scrcpy_info.path.as_deref() == Some(c.path.as_str());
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
    }));

    let apply_ctx = ctx.clone();
    let redetect_ctx = ctx.clone();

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
                                    .child(Input::new(&input_state).cleanable(true)),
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
