// 模块 G：截图与录屏（占位页面，第七阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "截图与录屏",
        "第七阶段",
        &[
            "通过 ADB 截图：预览并保存到本地",
            "通过 ADB 录屏：显示录屏状态与进度",
            "录屏结束后自动拉取文件到本地",
        ],
    )
}
