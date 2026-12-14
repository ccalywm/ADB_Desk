// 模块 B：Android 文件管理器（占位页面，第三阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "文件管理",
        "第三阶段",
        &[
            "双栏布局：左侧电脑本地文件，右侧 Android 设备文件",
            "浏览、上传、下载、删除、重命名、复制移动、批量操作",
            "传输进度显示、取消与失败重试",
            "预设快捷路径：/sdcard/、/sdcard/Download/、/sdcard/Android/data/、/data/local/tmp/",
            "正确处理设备权限（普通目录 / run-as / root），失败时给出中文权限解释",
            "文本、JSON、XML、图片预览与 SHA-256 校验",
        ],
    )
}
