// 模块 A：ADB 设备管理（占位页面，第二阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "设备管理",
        "第二阶段",
        &[
            "自动检测系统 ADB 路径，支持手动指定 adb 可执行文件",
            "显示设备序列号、型号、Android 版本、SDK 版本与连接状态（device / offline / unauthorized）",
            "USB 与无线 ADB 连接，Android 11+ 无线调试配对",
            "设备收藏与自定义名称",
            "重启 ADB Server（需用户明确二次确认，避免影响 Android Studio 等共享工具）",
        ],
    )
}
