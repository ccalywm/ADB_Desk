// 模块 F：ADB 命令终端（占位页面，第六阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "ADB 终端",
        "第六阶段",
        &[
            "选择目标设备，执行自定义 ADB 命令",
            "实时显示 stdout / stderr 与退出码，支持取消执行",
            "命令历史、收藏命令、常用命令模板",
            "变量支持：${package_name}、${device_serial}、${output_directory}",
            "破坏性命令识别与二次确认",
        ],
    )
}
