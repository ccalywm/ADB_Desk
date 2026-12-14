// 模块 C：Logcat 日志查看器（占位页面，第四阶段实现）。
// 届时必须遵守 AGENTS.md 3.2 节：真实流式读取，禁止定时轮询。
use gpui::AnyElement;

use crate::ui::pages::placeholder::placeholder;

pub fn render() -> AnyElement {
    placeholder(
        "Logcat",
        "第四阶段",
        &[
            "持续流式读取 adb logcat（数据到达驱动，非定时刷新）",
            "级别 / PID / 进程名 / 包名 / Tag / 关键词 / 正则过滤，关键字高亮",
            "暂停、继续、清空、自动滚动，有界缓存防止内存无限增长",
            "FATAL EXCEPTION 与 Caused by 自动识别，异常堆栈折叠",
            "重复日志折叠、系统噪声过滤、虚拟列表支撑海量日志",
            "导出 TXT、复制堆栈、多设备标签页、本地日志回放",
        ],
    )
}
