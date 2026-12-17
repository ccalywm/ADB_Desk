// 自绘目录选择器（整改 #6/#8：不用系统对话框、不用两步询问）。
//
// 形态：DirPickerView 是一个 Render 实体，由 Root 长驻持有（Option），
// 需要时 open_dir_picker 创建并以全屏浮层覆盖渲染；确认后回调 on_done
// 并请求 Root 关闭。任何页面（应用管理导出、设置页设默认目录）都复用同一个
// 选择器，回调内容不同：
// - 导出：on_confirm 执行 do_export；
// - 设置页：on_confirm 调 Root::set_export_dir。
//
// 单步完成：浏览目录 / 常用位置快捷入口 / 「记住为默认」勾选 / 取消 / 确认。
// 本地目录读取为毫秒级同步 IO（约束 3.4-1：仅本地元数据，可同步）。
//
// 渲染纪律（KI-011/012/014/019）：勾选为受控组件（on_change 写状态 + notify，
// 每次 render 从状态重建，不依赖 AlertDialog build 闭包）；滚动容器 flex_1+min_h_0。

use std::path::PathBuf;

use gpui::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::services::app_service::{default_local_dir, local_quick_roots};
use crate::ui::root::Root;

/// 目录选择确认回调：返回 (选中目录, 是否记住为默认)；None 表示取消。
pub type DirPickerCallback =
    Box<dyn FnOnce(Option<(PathBuf, bool)>, &mut Window, &mut App) + 'static>;

/// 自绘目录选择器浮层实体。
pub struct DirPickerView {
    /// 待确认回调（确认/取消时 take 出来调用）
    on_done: Option<DirPickerCallback>,
    /// 当前浏览目录
    current: PathBuf,
    /// 当前目录的子目录名（排序后）
    dirs: Vec<String>,
    /// 读取错误（权限拒绝等）
    error: Option<SharedString>,
    /// 「记住为默认导出目录」勾选状态
    remember: bool,
    /// 常用位置快捷入口（构造期一次性收集，渲染期零 IO）
    quick_roots: Vec<(String, PathBuf)>,
    /// 标题（区分用途：导出 / 设默认目录）
    title: SharedString,
    /// Root 弱引用（确认后请求关闭浮层）
    root: WeakEntity<Root>,
}

impl DirPickerView {
    /// 创建选择器。remember_default 为「记住」勾选的初始值（导出场景默认勾选，
    /// 设置页场景通常已明确要设默认，也默认勾选）。
    pub fn new(
        root: WeakEntity<Root>,
        start: Option<PathBuf>,
        remember_default: bool,
        title: SharedString,
        on_done: DirPickerCallback,
    ) -> Self {
        let current = start.unwrap_or_else(default_local_dir);
        let mut view = Self {
            on_done: Some(on_done),
            current,
            dirs: Vec::new(),
            error: None,
            remember: remember_default,
            quick_roots: local_quick_roots(),
            title,
            root,
        };
        view.load_dirs();
        view
    }

    /// 读取当前目录的子目录列表。
    fn load_dirs(&mut self) {
        self.dirs.clear();
        self.error = None;
        match std::fs::read_dir(&self.current) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        if let Some(name) = entry.file_name().to_str() {
                            // 跳过隐藏目录与回收站（对用户无意义）
                            if !name.starts_with('.') && name != "$RECYCLE.BIN" {
                                self.dirs.push(name.to_string());
                            }
                        }
                    }
                }
                self.dirs.sort_by_key(|n| n.to_lowercase());
            }
            Err(err) => {
                self.error = Some(format!("无法读取该目录：{err}").into());
            }
        }
    }

    fn enter(&mut self, name: String, cx: &mut Context<Self>) {
        self.current = self.current.join(&name);
        self.load_dirs();
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.current.parent() {
            self.current = parent.to_path_buf();
            self.load_dirs();
        }
        cx.notify();
    }

    fn goto(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.current = path;
        self.load_dirs();
        cx.notify();
    }

    fn toggle_remember(&mut self, value: bool, cx: &mut Context<Self>) {
        self.remember = value;
        cx.notify();
    }

    /// 确认：回调 (目录, remember) 并请求 Root 关闭。
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_done.take() {
            cb(Some((self.current.clone(), self.remember)), window, cx);
        }
        let root = self.root.clone();
        let _ = root.update(cx, |root, cx| root.close_dir_picker(cx));
    }

    /// 取消：回调 None（零副作用）并请求 Root 关闭。
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_done.take() {
            cb(None, window, cx);
        }
        let root = self.root.clone();
        let _ = root.update(cx, |root, cx| root.close_dir_picker(cx));
    }
}

// gpui App 类型（回调用）

impl Render for DirPickerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let theme_bg = cx.theme().background;
        let muted_bg = cx.theme().muted;
        let overlay_bg = gpui::hsla(0.0, 0.0, 0.0, 0.4);
        let danger = cx.theme().danger;
        let mono_font = cx.theme().mono_font_family.clone();

        let weak = cx.weak_entity();
        let weak_up = weak.clone();
        let weak_close = weak.clone();
        let weak_cancel = weak.clone();
        let weak_confirm = weak.clone();
        let weak_check = weak.clone();

        let current_text = self.current.display().to_string();
        let remember = self.remember;
        let title = self.title.clone();
        let picker_error = self.error.clone();
        let empty_dirs = self.dirs.is_empty() && self.error.is_none();

        // 常用位置快捷按钮（横向可滚动——overflow_x_scroll 需挂在带 id 的 Stateful 元素）
        let quick_row = div()
            .id("picker-quick-roots")
            .w_full()
            .h(px(30.))
            .flex_none()
            .overflow_x_scroll()
            .child(
                h_flex()
                    .h_full()
                    .px_3()
                    .gap_1()
                    .items_center()
                    .children(self.quick_roots.iter().map(|(label, path)| {
                        let weak = weak.clone();
                        let path = path.clone();
                        Button::new(SharedString::from(format!("picker-quick-{}", label)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Folder)
                            .label(label.clone())
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| view.goto(path.clone(), cx));
                            })
                    })),
            );

        // 子目录列表
        let dir_rows: Vec<gpui::AnyElement> = self
            .dirs
            .iter()
            .map(|name| {
                let weak = weak.clone();
                let click_name = name.clone();
                h_flex()
                    .id(SharedString::from(format!("picker-dir-{name}")))
                    .w_full()
                    .h(px(26.))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(muted_bg))
                    .on_click(move |_, _, cx| {
                        let _ =
                            weak.update(cx, |view, cx| view.enter(click_name.clone(), cx));
                    })
                    .child(Icon::new(IconName::Folder).xsmall().text_color(muted_fg))
                    .child(
                        Label::new(name.clone())
                            .text_sm()
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .into_any_element()
            })
            .collect();

        // 全屏模态浮层（点击遮罩不关闭，防误触；用关闭/取消按钮显式退出）
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w(px(560.))
                    .h(px(480.))
                    .border_1()
                    .border_color(border)
                    .rounded_lg()
                    .bg(theme_bg)
                    .overflow_hidden()
                    .shadow_lg()
                    // 标题行
                    .child(
                        h_flex()
                            .w_full()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(border)
                            .child(Icon::new(IconName::FolderOpen).small().text_color(muted_fg))
                            .child(
                                Label::new(title).text_sm().font_semibold().flex_1().min_w_0(),
                            )
                            .child(
                                Button::new("picker-close")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_close.update(cx, |view, cx| {
                                            view.cancel(window, cx)
                                        });
                                    }),
                            ),
                    )
                    // 当前路径 + 上级
                    .child(
                        h_flex()
                            .w_full()
                            .px_3()
                            .py_1()
                            .gap_1()
                            .items_center()
                            .child(
                                Button::new("picker-up")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::ArrowUp)
                                    .tooltip("上级目录")
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_up.update(cx, |view, cx| view.up(cx));
                                    }),
                            )
                            .child(
                                Label::new(current_text)
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .font_family(mono_font.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            ),
                    )
                    .child(quick_row)
                    // 目录列表
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .border_t_1()
                            .border_color(border)
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .when(empty_dirs, |this| {
                                        this.child(
                                            Label::new("（此目录下没有子目录）")
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .mx_3()
                                                .my_1(),
                                        )
                                    })
                                    .children(dir_rows),
                            ),
                    )
                    // 错误提示
                    .when_some(picker_error, |this, err| {
                        this.child(
                            h_flex()
                                .w_full()
                                .px_3()
                                .py_1()
                                .gap_1()
                                .items_center()
                                .child(Icon::new(IconName::CircleAlert).xsmall().text_color(danger))
                                .child(
                                    Label::new(err.to_string())
                                        .text_xs()
                                        .text_color(danger)
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                ),
                        )
                    })
                    // 底部：记住勾选 + 取消/确认
                    .child(
                        h_flex()
                            .w_full()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_t_1()
                            .border_color(border)
                            .child(
                                Checkbox::new("picker-remember")
                                    .checked(remember)
                                    .on_change(move |value, _, cx| {
                                        let _ = weak_check.update(cx, |view, cx| {
                                            view.toggle_remember(*value, cx)
                                        });
                                    }),
                            )
                            .child(
                                Label::new("记住为默认目录（可在设置页更改）")
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                Button::new("picker-cancel")
                                    .outline()
                                    .xsmall()
                                    .label("取消")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_cancel.update(cx, |view, cx| {
                                            view.cancel(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                Button::new("picker-confirm")
                                    .primary()
                                    .xsmall()
                                    .icon(IconName::Check)
                                    .label("选择此目录")
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_confirm.update(cx, |view, cx| {
                                            view.confirm(window, cx)
                                        });
                                    }),
                            ),
                    ),
            )
    }
}
