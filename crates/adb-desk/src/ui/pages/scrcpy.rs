// 模块 I：scrcpy 投屏（占位页面，第八阶段实现）。
// 仅集成官方 scrcpy 可执行程序，禁止重写 scrcpy 协议。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "scrcpy 投屏",
        "第八阶段",
        &[
            "检测系统 scrcpy 或手动指定路径",
            "选择设备，启动 / 关闭投屏窗口",
            "分辨率、码率、帧率参数设置",
            "投屏进程生命周期管理，支持多设备投屏与录屏",
            "第二阶段再研究窗口内嵌视频流（当前不排期）",
        ],
    )
}
