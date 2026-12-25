// UI 层模块划分。
use std::sync::Arc;

pub mod bottom_panel;
pub mod dir_picker;
pub mod export_flow;
pub mod icon_colors;
pub mod pages;
pub mod root;
pub mod sidebar;
pub mod theme;
pub mod title_bar;

/// 释放旧图片在 gpui 全局资源缓存中的解码结果与纹理（防内存无界增长，KI-035）。
///
/// gpui-pre 的 `img(Arc<Image>)` 走 `Window::use_asset`，以图片字节哈希为键把
/// 解码后的 `RenderImage`（全分辨率 BGRA，1080p 约 8MB）缓存进 App 的
/// `loading_assets`，且**只有显式 `remove_asset` 才会移除**。周期性刷新或
/// 反复替换截图时若不清理，每次都会新增一份永久驻留的位图。替换旧图前调用
/// 本函数，缓存、窗口 sprite atlas（按 `Weak<RenderImage>` 回收）会随之释放。
pub(crate) fn release_image_asset(image: &Arc<gpui::Image>, cx: &mut gpui::App) {
    gpui::ImageSource::Image(image.clone()).remove_asset(cx);
}
