// 模块 D：APK 与应用管理（占位页面，第五阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "应用管理",
        "第五阶段",
        &[
            "安装 APK（含覆盖安装与 Split APK / install-multiple）",
            "卸载应用（危险操作二次确认）",
            "已安装应用列表：应用名、包名、版本名、版本号、安装时间",
            "启动应用、强制停止、清除数据（二次确认）",
            "查看 PID / UID / debuggable 状态 / 权限",
            "导出设备上的 APK 文件",
        ],
    )
}
