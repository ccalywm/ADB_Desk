// OperationLog：用户可见操作日志（第二轮整改 #2/#3/#4）。
//
// 职责：把全部右上角通知（push_notification）同步记录到底部面板「操作事件」Tab，
// 形成可回溯的操作历史（含主题切换、安装失败完整原文等）。
//
// 访问方式：Root 创建实体后注册为 gpui Global（OperationLogGlobal），
// 任意持有 &mut App + &mut Window 的调用点经 notify_info/notify_warn/notify_error
// 三个封装函数"弹通知 + 记日志"一步完成；底部面板直接渲染该实体。
//
// 有界：最多保留 500 条，溢出丢弃最旧（约束 3.4-7：无限制缓存禁止）。

use std::collections::VecDeque;

use gpui::{Context, EventEmitter, Global, SharedString};
use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::WindowExt as _;

/// 日志条目级别（决定图标与着色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpLogLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// 单条操作日志。
#[derive(Debug, Clone)]
pub struct OpLogEntry {
    /// 本地时间戳 "YYYY-MM-DD HH:MM:SS"
    pub time: String,
    pub level: OpLogLevel,
    /// 消息全文（错误类保留 ADB 原始输出，不截断，整改 #4）
    pub message: SharedString,
}

/// 有界操作日志实体（Root 长驻持有 + Global 注册）。
pub struct OperationLog {
    /// 新条目在前
    entries: VecDeque<OpLogEntry>,
}

/// 容量上限。
const MAX_ENTRIES: usize = 500;

impl EventEmitter<()> for OperationLog {}

impl OperationLog {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }

    /// 追加一条日志（有界：超出容量丢弃最旧）。
    pub fn push(&mut self, level: OpLogLevel, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.entries.push_front(OpLogEntry {
            time: local_timestamp(),
            level,
            message: message.into(),
        });
        while self.entries.len() > MAX_ENTRIES {
            self.entries.pop_back();
        }
        cx.emit(());
    }

    /// 只读条目（最新在前）。
    pub fn entries(&self) -> &VecDeque<OpLogEntry> {
        &self.entries
    }

    /// 清空日志。
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        cx.emit(());
    }
}

/// Global 持有者：让任意调用点（不持有 Root 引用）也能写入操作日志。
#[derive(Clone)]
pub struct OperationLogGlobal {
    pub entity: gpui::Entity<OperationLog>,
}

impl Global for OperationLogGlobal {}

/// 本地时间戳 "YYYY-MM-DD HH:MM:SS"。
/// Windows 用 GetLocalTime（kernel32，自带本地时区）；
/// 其他平台用 libc 的 localtime_r（extern 自声明，不新增 crate 依赖）。
pub fn local_timestamp() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTime);
        }
        let mut st = SystemTime::default();
        unsafe { GetLocalTime(&mut st) };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.year, st.month, st.day, st.hour, st.minute, st.second
        )
    }
    #[cfg(not(windows))]
    {
        // 只读取 struct tm 前 9 个 int 字段；但 macOS/Linux 的 struct tm 在
        // isdst 之后还有 tm_gmtoff / tm_zone 等平台字段，localtime_r 会按完整
        // 结构体写入。若缓冲区只按前 9 个 int 分配，会越界覆盖相邻栈变量，
        // 在 release 优化下导致闪退/卡死（2026-12-25 macOS 实测：栈越界破坏
        // App 引用，崩溃于 App::notify）。因此传入对齐的 128 字节零初始化
        // 缓冲区，无论各平台尾部字段如何都不会越界。
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Tm {
            sec: i32,
            min: i32,
            hour: i32,
            mday: i32,
            mon: i32,
            year: i32,
            wday: i32,
            yday: i32,
            isdst: i32,
        }
        #[repr(C, align(8))]
        struct TmBuf {
            bytes: [u8; 128],
        }
        extern "C" {
            fn time(t: *mut i64) -> i64;
            fn localtime_r(time: *const i64, result: *mut u8) -> *mut u8;
        }
        let mut t: i64 = 0;
        let mut buf = TmBuf {
            bytes: [0u8; 128],
        };
        unsafe {
            time(&mut t);
            localtime_r(&t, buf.bytes.as_mut_ptr());
            // 缓冲区对齐且已零初始化，前 9 个 int 有效
            let tm = &*(buf.bytes.as_ptr() as *const Tm);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                tm.year + 1900,
                tm.mon + 1,
                tm.mday,
                tm.hour,
                tm.min,
                tm.sec
            )
        }
    }
}

// ---- 统一封装：弹右上角通知 + 记操作日志（整改 #2） ----

/// 弹 info 通知并记录操作日志。
pub fn notify_info(
    window: &mut gpui::Window,
    cx: &mut gpui::App,
    message: impl Into<SharedString>,
) {
    let message = message.into();
    push_log(cx, OpLogLevel::Info, message.clone());
    window.push_notification(Notification::info(message), cx);
}

/// 弹 success 通知并记录操作日志。
pub fn notify_success(
    window: &mut gpui::Window,
    cx: &mut gpui::App,
    message: impl Into<SharedString>,
) {
    let message = message.into();
    push_log(cx, OpLogLevel::Success, message.clone());
    window.push_notification(Notification::success(message), cx);
}

/// 弹 warning 通知并记录操作日志。
pub fn notify_warn(
    window: &mut gpui::Window,
    cx: &mut gpui::App,
    message: impl Into<SharedString>,
) {
    let message = message.into();
    push_log(cx, OpLogLevel::Warning, message.clone());
    window.push_notification(Notification::warning(message), cx);
}

/// 弹 error 通知并记录操作日志（错误全文不截断，整改 #4）。
pub fn notify_error(
    window: &mut gpui::Window,
    cx: &mut gpui::App,
    message: impl Into<SharedString>,
) {
    let message = message.into();
    push_log(cx, OpLogLevel::Error, message.clone());
    window.push_notification(Notification::error(message), cx);
}

/// 只写操作日志、不弹右上角通知（第三轮返工 #3）。
/// 用于传输完成等后台自动事件：用户不需要被弹窗打扰，
/// 但「操作事件」Tab 里要能看到完整记录（内容/来源→目标/耗时）。
pub fn record(cx: &mut gpui::App, level: OpLogLevel, message: impl Into<SharedString>) {
    push_log(cx, level, message.into());
}

/// 写日志（Global 未注册时静默跳过，如启动早期/测试环境）。
fn push_log(
    cx: &mut gpui::App,
    level: OpLogLevel,
    message: SharedString,
) {
    if let Some(global) = cx.try_global::<OperationLogGlobal>() {
        let entity = global.entity.clone();
        entity.update(cx, |log, cx| log.push(level, message, cx));
    }
}

/// 级别 → 中文标签（操作事件 Tab 显示）。
pub fn level_label(level: OpLogLevel) -> &'static str {
    match level {
        OpLogLevel::Info => "信息",
        OpLogLevel::Success => "成功",
        OpLogLevel::Warning => "警告",
        OpLogLevel::Error => "错误",
    }
}

/// 级别 → 通知类型（着色用）。
#[allow(dead_code)]
pub fn level_type(level: OpLogLevel) -> NotificationType {
    match level {
        OpLogLevel::Info => NotificationType::Info,
        OpLogLevel::Success => NotificationType::Success,
        OpLogLevel::Warning => NotificationType::Warning,
        OpLogLevel::Error => NotificationType::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 本地时间戳格式() {
        let ts = local_timestamp();
        // "YYYY-MM-DD HH:MM:SS" = 19 字符
        assert_eq!(ts.len(), 19, "时间戳格式异常：{ts}");
        let b = ts.as_bytes();
        assert_eq!(b[4], b'-');
        assert_eq!(b[7], b'-');
        assert_eq!(b[10], b' ');
        assert_eq!(b[13], b':');
        assert_eq!(b[16], b':');
        // 年份合理（2020~2100）
        let year: u32 = ts[..4].parse().unwrap();
        assert!((2020..2100).contains(&year), "年份异常：{year}");
        // 月/日/时/分/秒在合法范围
        let mon: u32 = ts[5..7].parse().unwrap();
        let day: u32 = ts[8..10].parse().unwrap();
        let hour: u32 = ts[11..13].parse().unwrap();
        assert!((1..=12).contains(&mon) && (1..=31).contains(&day) && hour < 24);
    }

    #[test]
    fn 级别标签() {
        assert_eq!(level_label(OpLogLevel::Info), "信息");
        assert_eq!(level_label(OpLogLevel::Error), "错误");
    }
}
