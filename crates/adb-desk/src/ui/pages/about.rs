// 「关于」页面：应用信息、环境信息一键复制、核心开源组件与致谢。
//
// 设计约束：
// - 静态页面，不读取设备/ADB，不启动任何后台任务（约束 3.4-9）；
// - 不反向读取 Root（KI-011），复制环境信息直接写入系统剪贴板并弹通知；
// - 配色全部取自当前主题（浅色/深色/XP 经典均可用），不新增依赖。
use gpui::{
    AnyElement, App, ClipboardItem, IntoElement, ObjectFit, ParentElement as _, Styled as _,
    StyledImage as _, Window, div, img, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};

use crate::ui::pages::PageContext;
use crate::ui::sidebar::app_icon_image;

/// 操作系统展示名（编译目标平台，非运行时 emoji/图标）。
fn os_display() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

/// CPU 架构展示名。
fn arch_display() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64 (ARM64)",
        other => other,
    }
}

/// 拼装一键复制的环境信息（版本号、操作系统、架构及构建配置）。
fn environment_info() -> String {
    let build_mode = if cfg!(debug_assertions) {
        "Debug"
    } else {
        "Release"
    };
    format!(
        "ADB Desk\n版本：v{}\n操作系统：{}\n架构：{}\n构建配置：{}",
        env!("CARGO_PKG_VERSION"),
        os_display(),
        arch_display(),
        build_mode
    )
}

/// 核心开源组件与致谢清单：(组件名, 说明与许可)。
const CREDITS: [(&str, &str); 7] = [
    (
        "GPUI / gpui-component / gpui-kit",
        "桌面界面渲染与组件库 —— Zed Industries、Longbridge 开源社区（Apache-2.0）",
    ),
    (
        "Rust",
        "编程语言与标准库 —— Rust Foundation（MIT / Apache-2.0）",
    ),
    (
        "scrcpy",
        "Android 投屏与设备控制 —— Genymobile（Apache-2.0，随程序自带二进制包）",
    ),
    (
        "Android SDK Platform-Tools (ADB)",
        "ADB 设备调试桥接 —— Google Android 开源项目（Apache-2.0）",
    ),
    (
        "serde / toml / serde_json",
        "配置与数据序列化 —— serde 社区、TOML 工作组（MIT / Apache-2.0）",
    ),
    (
        "ureq / rustls / rcgen",
        "API 调试与网络监控的 HTTP/TLS 能力 —— ureq、rustls、rcgen 社区（MIT / Apache-2.0）",
    ),
    (
        "Lucide Icons",
        "界面图标集 —— Lucide Contributors（ISC License）",
    ),
];

/// 页面内分组卡片（与设置页 section 风格保持一致）。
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

/// 渲染「关于」页面。
pub fn render(_ctx: &PageContext, _window: &mut Window, cx: &mut App) -> AnyElement {
    let border = cx.theme().border;
    let muted_fg = cx.theme().muted_foreground;
    let version = env!("CARGO_PKG_VERSION");
    let env_text = environment_info();

    let header = section(
        "ADB Desk",
        border,
        h_flex()
            .w_full()
            .gap_4()
            .items_center()
            .child(
                img(app_icon_image().clone())
                    .size(px(56.))
                    .flex_none()
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("ADB Desk").text_xl().font_semibold())
                            .child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(border)
                                    .child(
                                        Label::new(format!("v{version}"))
                                            .text_xs()
                                            .text_color(muted_fg),
                                    ),
                            ),
                    )
                    .child(
                        Label::new(
                            "轻量级跨平台 Android 开发辅助桌面工具：ADB 设备管理、文件管理、Logcat 实时日志、APK 管理、设备信息监控、快捷操作、scrcpy 投屏与网络监控。",
                        )
                        .text_sm()
                        .text_color(muted_fg)
                        .whitespace_normal(),
                    ),
            ),
    );

    let copy_env_text = env_text.clone();
    let env_content = v_flex()
        .w_full()
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(
                    Label::new("复制当前版本号、操作系统与 CPU 架构，方便反馈 Issue 时直接粘贴。")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .child(div().flex_1())
                .child(
                    Button::new("about-copy-env")
                        .small()
                        .outline()
                        .icon(IconName::Copy)
                        .label("复制环境信息")
                        .tooltip("复制版本号、操作系统及架构信息到剪贴板")
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                copy_env_text.clone(),
                            ));
                            crate::services::operation_log::notify_info(
                                window,
                                cx,
                                "已复制环境信息到剪贴板",
                            );
                        }),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .gap_1()
                .p_3()
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(Label::new("应用版本：").text_sm().text_color(muted_fg))
                        .child(Label::new(format!("v{version}")).text_sm().font_medium()),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(Label::new("操作系统：").text_sm().text_color(muted_fg))
                        .child(Label::new(os_display()).text_sm().font_medium()),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(Label::new("CPU 架构：").text_sm().text_color(muted_fg))
                        .child(Label::new(arch_display()).text_sm().font_medium()),
                ),
        );
    let env_section = section("环境信息", border, env_content);

    let credits_content = v_flex()
        .w_full()
        .gap_3()
        .children(CREDITS.iter().map(|(name, desc)| {
            h_flex()
                .w_full()
                .gap_2()
                .items_start()
                .child(
                    Label::new("•")
                        .text_sm()
                        .text_color(muted_fg)
                        .flex_none(),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(Label::new(*name).text_sm().font_medium())
                        .child(
                            Label::new(*desc)
                                .text_xs()
                                .text_color(muted_fg)
                                .whitespace_normal(),
                        ),
                )
        }))
        .child(
            Label::new(
                "特别感谢所有开源组件作者与维护者，以及 Cargo.lock 中列出的全部依赖社区。",
            )
            .text_xs()
            .text_color(muted_fg)
            .whitespace_normal(),
        );
    let credits_section = section("核心开源组件与致谢", border, credits_content);

    v_flex()
        .size_full()
        .p_6()
        .gap_4()
        .overflow_y_scrollbar()
        .child(Label::new("关于").text_xl().font_semibold())
        .child(header)
        .child(env_section)
        .child(credits_section)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn 环境信息包含版本系统与架构() {
        let text = environment_info();
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains("操作系统："));
        assert!(text.contains("架构："));
        assert!(!os_display().is_empty());
        assert!(!arch_display().is_empty());
    }
}
