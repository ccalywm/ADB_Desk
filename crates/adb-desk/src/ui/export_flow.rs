// 共享导出流程（返工 R5，统一四处导出对话框）：
// 「已设默认导出目录 → 直接落地」/「未设 → 弹自绘 DirPicker（可勾选记住默认）」。
// 各页面只提供「拿到目录后怎么写文件」的闭包（单文件/双文件/二进制各不同），
// 选目录与记住默认的逻辑统一在此，不再各自调系统 prompt_for_new_path。
//
// 与 apps.rs 导出 APK、logcat.rs 导出 TXT 同模式（整改 #6/#8 先例）。
// 渲染纪律：DirPicker 回调里用 this.update（不带 window）——页面实体非窗口
// 根，update_in 会 with_window 解析失败（KI-029）；通知由各页 do_write 内部
// 经 cx.spawn + update_in（异步上下文窗口有效）弹出。

use std::path::PathBuf;

use gpui::{Context, SharedString, WeakEntity, Window};

use crate::ui::root::Root;

/// 解析导出目录并在拿到目录后执行页面自己的写盘闭包。
///
/// - `export_dir` 已设：直接以该目录调 `on_dir`（同步进入，不弹框）；
/// - 未设：经 Root 打开自绘目录选择器，确认（可选「记住为默认」回写配置）
///   后调 `on_dir`；取消则零副作用。
///
/// `on_dir` 拿到目录后自行决定文件名与写盘（各页面语义不同：诊断双文件 /
/// HAR 单文件 / PNG 二进制），通常内部 `cx.spawn` + `update_in` 弹通知。
///
/// **重入陷阱（返工 R5 真机崩溃修复）：** `view: &mut T` 用于已设目录的
/// **同步直落**分支——此时调用方正处于 `&mut Context<T>`（实体已被框架
/// lease），**绝不能**再走 `this.update(cx, ...)`（对同一实体二次 lease =
/// GPUI 借用冲突 panic，api_debug 导出 HAR 实测闪退）。故直落分支直接用
/// 传入的 `view`；只有「未设目录 → DirPicker」的**延迟回调**分支（调用方
/// 栈已退出、实体已释放）才用 `this: WeakEntity<T>` 重新 update。
pub fn resolve_export_dir<T: 'static>(
    view: &mut T,
    root: WeakEntity<Root>,
    export_dir: Option<String>,
    title: SharedString,
    cx: &mut Context<T>,
    on_dir: impl FnOnce(&mut T, PathBuf, &mut Context<T>) + 'static,
) {
    match export_dir {
        // 已配置默认导出目录：直接落地（同步，用 &mut view，无 weak 重入）
        Some(dir) => {
            on_dir(view, PathBuf::from(dir), cx);
        }
        // 未配置：经 Root 打开自绘目录选择器（取消零副作用）
        None => {
            let this = cx.weak_entity();
            let root_for_cb = root.clone();
            let _ = root.update(cx, |root, cx| {
                root.open_dir_picker(
                    title,
                    Box::new(move |result, _window: &mut Window, cx: &mut gpui::App| {
                        let Some((dir, remember)) = result else {
                            return; // 取消：零副作用
                        };
                        if remember {
                            // 持久化默认目录（Root::set_export_dir 内部同步各页
                            // export_dir；与下方 this.update 顺序执行不嵌套，
                            // 规避实体重入，KI-011 同源）
                            let dir_text = dir.to_string_lossy().to_string();
                            let _ = root_for_cb.update(cx, |root, cx| {
                                root.set_export_dir(Some(dir_text), cx);
                            });
                        }
                        // 延迟回调：调用方栈已退出，用 this.update 重新拿
                        // &mut T（非重入）。回调里不用 update_in——页面实体
                        // 非窗口根，with_window 会失败（KI-029）；写盘通知在
                        // on_dir 内部的 cx.spawn + update_in 弹（异步上下文有效）。
                        let _ = this.update(cx, |view, cx| on_dir(view, dir, cx));
                    }),
                    cx,
                );
            });
        }
    }
}
