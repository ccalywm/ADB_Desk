// 模块 E：设备信息与监控（占位页面，第六阶段实现）。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "设备信息",
        "第六阶段",
        &[
            "型号、Android 版本、SDK 版本、CPU 型号与核心数",
            "内存、存储总量与剩余空间",
            "电池电量、温度、充电状态",
            "屏幕分辨率、DPI、刷新率",
            "Wi-Fi 信息、IP 地址、进程列表、网络流量",
            "按需采集 + 合理缓存 + 手动刷新，监控频率可配置（不频繁执行 dumpsys）",
        ],
    )
}
