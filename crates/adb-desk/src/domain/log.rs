// Logcat 日志领域模型（第四阶段）。
//
// 职责：
// - `adb logcat -v threadtime` 输出行的解析（时间/PID/TID/级别/Tag/消息）；
// - 字节流 → 行的分帧（Windows 下 adb 输出 \r\n，KI-009 同款问题；UTF-8 多字节
//   字符可能跨字节块，必须按完整行做有损转换，不能按块转换）；
// - 无表头续行（多行消息/堆栈）归属到上一条表头；
// - FATAL EXCEPTION 与 Caused by 识别；
// - threadtime 格式重建（导出/复制用，与设备输出一致）。
//
// 本模块不依赖 gpui（DECISIONS D-004：domain 层保持纯净，可独立单测）。

use std::collections::HashSet;

/// 日志级别（threadtime 第 4 列单字符）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Verbose,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
    /// 未知级别字符（保留 ADB 原始字符，不丢弃——约束 3.3-4）
    Unknown(char),
}

impl LogLevel {
    /// 从 threadtime 级别字符解析。
    pub fn from_char(c: char) -> Self {
        match c {
            'V' => Self::Verbose,
            'D' => Self::Debug,
            'I' => Self::Info,
            'W' => Self::Warn,
            'E' => Self::Error,
            'F' | 'A' => Self::Fatal,
            other => Self::Unknown(other),
        }
    }

    /// 原始字符（级别筛选/导出重建用）。
    pub fn to_char(&self) -> char {
        match self {
            Self::Verbose => 'V',
            Self::Debug => 'D',
            Self::Info => 'I',
            Self::Warn => 'W',
            Self::Error => 'E',
            Self::Fatal => 'F',
            Self::Unknown(c) => *c,
        }
    }

    /// 严重程度序号（最低级别过滤用）。Unknown 视为最高严重度，
    /// 保证无法识别的行不会被级别过滤静默吞掉。
    pub fn rank(&self) -> u8 {
        match self {
            Self::Verbose => 0,
            Self::Debug => 1,
            Self::Info => 2,
            Self::Warn => 3,
            Self::Error => 4,
            Self::Fatal => 5,
            Self::Unknown(_) => 5,
        }
    }
}

impl Default for LogLevel {
    fn default() -> Self {
        Self::Verbose
    }
}

/// 单条日志（threadtime 表头 + 消息；续行复用上一条表头字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// 时间戳原文 "MM-DD HH:MM:SS.mmm"（threadtime 不含年份，保留 ADB 原始格式）
    pub timestamp: String,
    pub pid: u32,
    pub tid: u32,
    pub level: LogLevel,
    pub tag: String,
    pub message: String,
    /// 无表头续行（多行消息的后续行，如堆栈 "\tat ..."）
    pub is_continuation: bool,
    /// 消息含 FATAL EXCEPTION（崩溃起点，UI 高亮 + 堆栈复制锚点）
    pub is_fatal_exception: bool,
    /// 消息以 Caused by 开头（异常链）
    pub is_caused_by: bool,
}

impl LogEntry {
    /// 重建 threadtime 格式行（导出 TXT / 复制到剪贴板，与 adb 输出一致）。
    /// 续行没有自己的表头，原样输出消息行。
    pub fn to_threadtime(&self) -> String {
        if self.is_continuation {
            return self.message.clone();
        }
        format!(
            "{} {:5} {:5} {} {}: {}",
            self.timestamp,
            self.pid,
            self.tid,
            self.level.to_char(),
            self.tag,
            self.message
        )
    }
}

/// 字节流 → 完整行的分帧器。
///
/// - 只在完整行边界做 UTF-8 有损转换（多字节字符跨 4KB 块时不会被截断）；
/// - 行尾 `\r` 统一去除（Windows 下 adb 把 `\n` 输出为 `\r\n`，KI-009）；
/// - 末尾不完整行保留在内部缓冲，等下一个字节块。
#[derive(Debug, Default)]
pub struct LineFramer {
    buf: Vec<u8>,
}

impl LineFramer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    /// 送入一个字节块，返回其中包含的全部完整行。
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
            let mut line = String::from_utf8_lossy(&line_bytes).into_owned();
            line.pop(); // '\n'
            if line.ends_with('\r') {
                line.pop();
            }
            lines.push(line);
        }
        lines
    }

    /// 进程退出后取回残余的不完整行（若有）。
    pub fn take_remainder(&mut self) -> Option<String> {
        if self.buf.is_empty() {
            return None;
        }
        let rest = std::mem::take(&mut self.buf);
        let mut line = String::from_utf8_lossy(&rest).into_owned();
        if line.ends_with('\r') {
            line.pop();
        }
        if line.is_empty() {
            None
        } else {
            Some(line)
        }
    }
}

/// 有状态的日志行解析器：无表头续行归属上一条表头。
#[derive(Debug, Default)]
pub struct LogcatParser {
    /// 上一条成功解析的表头（续行继承其 时间/PID/TID/级别/Tag）
    last_header: Option<(String, u32, u32, LogLevel, String)>,
}

/// 尝试按 threadtime 表头解析一行：
/// `MM-DD HH:MM:SS.mmm<space><PID,5><space><TID,5><space>LEVEL<space>TAG: message`。
///
/// 不用正则（每行都要解析，热路径）：按固定列位校验时间戳骨架，
/// 再手动扫描空白分隔的 PID/TID/级别（PID/TID 右对齐补空格，宽度不固定），
/// Tag 以第一个 ": " 结束。
fn parse_threadtime_header(line: &str) -> Option<(String, u32, u32, LogLevel, String, String)> {
    let bytes = line.as_bytes();
    // 表头最小长度：18(时间) + 空格 + pid≥1 + 空格 + tid≥1 + 空格 + 级别1 + 空格 = 24
    if bytes.len() < 24 || bytes[18] != b' ' {
        return None;
    }
    // 时间戳骨架校验：MM-DD HH:MM:SS.mmm
    if bytes[2] != b'-' || bytes[5] != b' ' || bytes[8] != b':' || bytes[11] != b':' || bytes[14] != b'.'
    {
        return None;
    }
    if !(bytes[..2].iter().all(u8::is_ascii_digit)
        && bytes[3..5].iter().all(u8::is_ascii_digit)
        && bytes[15..18].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let timestamp = line[..18].to_string();

    // 手动扫描：跳过空格 → 取数字 token（PID、TID 列宽不固定）
    let mut i = 19usize;
    let take_token = |i: &mut usize| -> Option<&str> {
        while *i < bytes.len() && bytes[*i] == b' ' {
            *i += 1;
        }
        let start = *i;
        while *i < bytes.len() && bytes[*i] != b' ' {
            *i += 1;
        }
        if start == *i {
            return None;
        }
        line.get(start..*i)
    };
    let pid: u32 = take_token(&mut i)?.parse().ok()?;
    let tid: u32 = take_token(&mut i)?.parse().ok()?;
    // take_token 后 i 停在 TID 与级别列之间的分隔空格上，先跳过
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    // 级别列固定单字符，后接一个空格
    let level_char = line[i..].chars().next()?;
    i += level_char.len_utf8();
    if i >= bytes.len() || bytes[i] != b' ' {
        return None;
    }
    i += 1;
    let level = LogLevel::from_char(level_char);
    let after_level = &line[i..];

    // "TAG: message"——Tag 到第一个 ": " 为止；无 ": " 时整段作 Tag、消息为空
    let (tag, message) = match after_level.split_once(": ") {
        Some((tag, message)) => (tag.trim_end().to_string(), message.to_string()),
        None => (after_level.trim_end_matches(':').trim_end().to_string(), String::new()),
    };
    Some((timestamp, pid, tid, level, tag, message))
}

/// 时间戳显示格式（列显示设置，UI 持久化到配置）。
/// threadtime 原文为 "MM-DD HH:MM:SS.mmm"（18 字符，不含年份）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogcatTimeFormat {
    /// MM-DD HH:MM:SS.mmm（threadtime 原文）
    #[default]
    Full,
    /// HH:MM:SS.mmm（去日期）
    TimeOnly,
    /// MM-DD HH:MM:SS（去毫秒）
    NoMillis,
    /// HH:MM:SS（最短）
    Short,
}

impl LogcatTimeFormat {
    /// UI 菜单标签。
    pub fn label(&self) -> &'static str {
        match self {
            Self::Full => "MM-DD HH:MM:SS.mmm（完整）",
            Self::TimeOnly => "HH:MM:SS.mmm（仅时间）",
            Self::NoMillis => "MM-DD HH:MM:SS（无毫秒）",
            Self::Short => "HH:MM:SS（最短）",
        }
    }

    /// 该格式下时间列的建议宽度（px；12px 等宽字体约 7.3px/字符 + 余量）。
    pub fn column_width(&self) -> f32 {
        match self {
            Self::Full => 136.0,
            Self::TimeOnly => 94.0,
            Self::NoMillis => 114.0,
            Self::Short => 66.0,
        }
    }
}

/// 按显示格式截取时间戳。原文不足对应长度时原样返回（防御异常行，
/// 不修改 ADB 原始数据语义——约束 3.3-4）。
pub fn format_log_timestamp(raw: &str, fmt: LogcatTimeFormat) -> &str {
    match fmt {
        LogcatTimeFormat::Full => raw,
        LogcatTimeFormat::TimeOnly => raw.get(6..).unwrap_or(raw),
        LogcatTimeFormat::NoMillis => raw.get(..14).unwrap_or(raw),
        LogcatTimeFormat::Short => raw.get(6..14).unwrap_or(raw),
    }
}

/// 消息级标志识别（FATAL EXCEPTION / Caused by）。
fn message_flags(level: LogLevel, message: &str) -> (bool, bool) {
    let fatal_exception =
        matches!(level, LogLevel::Fatal) || message.contains("FATAL EXCEPTION");
    let caused_by = message.trim_start().starts_with("Caused by");
    (fatal_exception, caused_by)
}

impl LogcatParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// 解析一行，产出一条 LogEntry。
    /// 无法按表头解析的行（多行消息续行、"--------- beginning of main" 等
    /// 分隔行）继承上一条表头作为续行；没有任何表头时按 Unknown 级别兜底。
    pub fn feed_line(&mut self, line: &str) -> LogEntry {
        if let Some((timestamp, pid, tid, level, tag, message)) = parse_threadtime_header(line) {
            let (is_fatal_exception, is_caused_by) = message_flags(level, &message);
            self.last_header = Some((timestamp.clone(), pid, tid, level, tag.clone()));
            return LogEntry {
                timestamp,
                pid,
                tid,
                level,
                tag,
                message,
                is_continuation: false,
                is_fatal_exception,
                is_caused_by,
            };
        }

        let (is_fatal_exception, is_caused_by) = message_flags(LogLevel::Verbose, line);
        match &self.last_header {
            Some((timestamp, pid, tid, level, tag)) => LogEntry {
                timestamp: timestamp.clone(),
                pid: *pid,
                tid: *tid,
                level: *level,
                tag: tag.clone(),
                message: line.to_string(),
                is_continuation: true,
                is_fatal_exception,
                is_caused_by,
            },
            None => LogEntry {
                timestamp: String::new(),
                pid: 0,
                tid: 0,
                level: LogLevel::Unknown('?'),
                tag: String::new(),
                message: line.to_string(),
                is_continuation: true,
                is_fatal_exception,
                is_caused_by,
            },
        }
    }
}

/// 解析 `adb shell pm list packages` 输出为包名列表（按字母排序）。
/// 输出格式：每行 `package:<包名>`；异常行跳过（不修改原始数据语义）。
pub fn parse_package_list(output: &str) -> Vec<String> {
    let mut packages: Vec<String> = output
        .lines()
        .filter_map(|line| {
            let line = line.trim_end_matches('\r');
            line.strip_prefix("package:").map(|p| p.trim().to_string())
        })
        .filter(|p| !p.is_empty())
        .collect();
    packages.sort();
    packages
}

/// 解析 `adb shell ps -A` 输出，返回指定进程名对应的全部 PID。
///
/// ps -A 列格式：USER PID PPID VSZ WCHAN ADDR S NAME（NAME 为最后一列）。
/// 同一进程名可能有多个 PID（隔离进程/多进程应用），全部返回。
pub fn parse_ps_pids(ps_output: &str, process_name: &str) -> HashSet<u32> {
    let mut pids = HashSet::new();
    for line in ps_output.lines() {
        let mut cols = line.split_whitespace();
        let _user = cols.next();
        let Some(pid_text) = cols.next() else { continue };
        if pid_text == "PID" {
            continue; // 表头
        }
        let Ok(pid) = pid_text.parse::<u32>() else {
            continue;
        };
        // NAME 是最后一列（WCHAN/ADDR 可能为 "-"，列数固定为 8）
        if let Some(name) = cols.last() {
            if name == process_name {
                pids.insert(pid);
            }
        }
    }
    pids
}

/// 从 visible 列表中找选中条目所属的"堆栈块"范围：
/// 以选中条目为锚点，向前后扩展连续的同 PID 同 Tag 条目（含续行）。
/// 用于「复制完整堆栈」（FATAL EXCEPTION 后 AndroidRuntime 连续输出整段堆栈）。
///
/// 返回 [start, end) 索引区间；条目不属于任何多行块时返回单条范围。
pub fn stack_block_range<'a, I>(entries: I, selected: usize) -> (usize, usize)
where
    I: IntoIterator<Item = &'a LogEntry>,
    I::IntoIter: ExactSizeIterator,
{
    let list: Vec<&LogEntry> = entries.into_iter().collect();
    let Some(anchor) = list.get(selected) else {
        return (selected, selected + 1);
    };
    // 只有异常/错误类条目才有"堆栈"语义；普通单条日志只复制自身
    if !(anchor.is_fatal_exception
        || anchor.is_caused_by
        || anchor.is_continuation
        || matches!(anchor.level, LogLevel::Error | LogLevel::Fatal))
    {
        return (selected, selected + 1);
    }
    let same_block = |e: &LogEntry| {
        e.pid == anchor.pid
            && (e.is_continuation || e.tag == anchor.tag || anchor.is_continuation)
    };
    let mut start = selected;
    while start > 0 && same_block(list[start - 1]) {
        start -= 1;
    }
    let mut end = selected + 1;
    while end < list.len() && same_block(list[end]) {
        end += 1;
    }
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 时间格式截取() {
        let raw = "12-16 10:23:45.678";
        assert_eq!(format_log_timestamp(raw, LogcatTimeFormat::Full), raw);
        assert_eq!(
            format_log_timestamp(raw, LogcatTimeFormat::TimeOnly),
            "10:23:45.678"
        );
        assert_eq!(
            format_log_timestamp(raw, LogcatTimeFormat::NoMillis),
            "12-16 10:23:45"
        );
        assert_eq!(format_log_timestamp(raw, LogcatTimeFormat::Short), "10:23:45");
        // 异常短行防御：原样返回不 panic
        assert_eq!(format_log_timestamp("abc", LogcatTimeFormat::TimeOnly), "abc");
        assert_eq!(format_log_timestamp("", LogcatTimeFormat::Short), "");
    }

    #[test]
    fn 包名列表解析() {
        let output = "package:com.android.settings\npackage:com.example.app\r\npackage:android\ninvalid line\n";
        let packages = parse_package_list(output);
        // 排序 + \r 去除 + 非法行跳过
        assert_eq!(
            packages,
            vec!["android", "com.android.settings", "com.example.app"]
        );
        assert!(parse_package_list("").is_empty());
    }

    #[test]
    fn 解析threadtime标准行() {
        let mut parser = LogcatParser::new();
        let entry = parser.feed_line(
            "12-16 10:23:45.678  1234  5678 D ActivityThread: Start proc for com.example",
        );
        assert_eq!(entry.timestamp, "12-16 10:23:45.678");
        assert_eq!(entry.pid, 1234);
        assert_eq!(entry.tid, 5678);
        assert_eq!(entry.level, LogLevel::Debug);
        assert_eq!(entry.tag, "ActivityThread");
        assert_eq!(entry.message, "Start proc for com.example");
        assert!(!entry.is_continuation);
    }

    #[test]
    fn 解析宽pid与各级别字符() {
        let mut parser = LogcatParser::new();
        let entry = parser.feed_line("01-01 00:00:00.000 32767 32767 W dalvikvm: warn msg");
        assert_eq!(entry.pid, 32767);
        assert_eq!(entry.level, LogLevel::Warn);
        let entry = parser.feed_line("01-01 00:00:00.000   100   200 E Tag: err");
        assert_eq!(entry.pid, 100);
        assert_eq!(entry.tid, 200);
        assert_eq!(entry.level, LogLevel::Error);
        assert_eq!(entry.tag, "Tag");
        assert_eq!(entry.message, "err");
    }

    #[test]
    fn 消息内含冒号不被截断() {
        let mut parser = LogcatParser::new();
        let entry = parser.feed_line("12-16 10:00:00.000  1000  1000 I Tag: key: value: more");
        assert_eq!(entry.tag, "Tag");
        assert_eq!(entry.message, "key: value: more");
    }

    #[test]
    fn 空消息行() {
        let mut parser = LogcatParser::new();
        let entry = parser.feed_line("12-16 10:00:00.000  1000  1000 I Tag: ");
        assert_eq!(entry.tag, "Tag");
        assert_eq!(entry.message, "");
    }

    #[test]
    fn 崩溃标志识别() {
        let mut parser = LogcatParser::new();
        let fatal = parser.feed_line(
            "12-16 10:00:00.000  1234  1234 E AndroidRuntime: FATAL EXCEPTION: main",
        );
        assert!(fatal.is_fatal_exception);
        let caused = parser.feed_line(
            "12-16 10:00:00.001  1234  1234 E AndroidRuntime: Caused by: java.lang.NullPointerException",
        );
        assert!(caused.is_caused_by);
        assert!(!caused.is_fatal_exception);
        let normal = parser.feed_line("12-16 10:00:00.002  1234  1234 I ActivityManager: ok");
        assert!(!normal.is_fatal_exception && !normal.is_caused_by);
    }

    #[test]
    fn 续行继承表头() {
        let mut parser = LogcatParser::new();
        parser.feed_line("12-16 10:00:00.000  1234  1234 E AndroidRuntime: FATAL EXCEPTION: main");
        let cont = parser.feed_line("\tat com.example.Foo.bar(Foo.java:42)");
        assert!(cont.is_continuation);
        assert_eq!(cont.pid, 1234);
        assert_eq!(cont.tag, "AndroidRuntime");
        assert_eq!(cont.level, LogLevel::Error);
        let caused = parser.feed_line("Caused by: java.lang.IllegalStateException");
        assert!(caused.is_continuation && caused.is_caused_by);
    }

    #[test]
    fn 无前文续行兜底() {
        let mut parser = LogcatParser::new();
        let entry = parser.feed_line("--------- beginning of main");
        assert!(entry.is_continuation);
        assert_eq!(entry.level, LogLevel::Unknown('?'));
    }

    #[test]
    fn 分帧器处理跨块行与回车() {
        let mut framer = LineFramer::new();
        // 一行被拆成两个字节块，且中文多字节字符恰好跨块
        let full = "12-16 10:00:00.000  1  2 I Tag: 中文消息\r\nsecond\n";
        let bytes = full.as_bytes();
        let split = 40; // 落在"中"字多字节序列附近
        let lines1 = framer.push(&bytes[..split]);
        let lines2 = framer.push(&bytes[split..]);
        assert_eq!(lines1.len() + lines2.len(), 2);
        let mut all = lines1;
        all.extend(lines2);
        assert_eq!(
            all[0],
            "12-16 10:00:00.000  1  2 I Tag: 中文消息" // \r 已去除
        );
        assert_eq!(all[1], "second");
        assert!(framer.take_remainder().is_none());
    }

    #[test]
    fn 分帧器残余行() {
        let mut framer = LineFramer::new();
        assert!(framer.push(b"no newline").is_empty());
        assert_eq!(framer.take_remainder().as_deref(), Some("no newline"));
    }

    #[test]
    fn threadtime重建与导出一致() {
        let mut parser = LogcatParser::new();
        let line = "12-16 10:23:45.678  1234  5678 D Tag: hello world";
        let entry = parser.feed_line(line);
        assert_eq!(entry.to_threadtime(), line);
        let cont = parser.feed_line("\tat Foo.bar(Foo.java:1)");
        assert_eq!(cont.to_threadtime(), "\tat Foo.bar(Foo.java:1)");
    }

    #[test]
    fn 进程名解析pid集合() {
        let ps = "USER           PID  PPID     VSZ    RSS WCHAN            ADDR S NAME\n\
                  root             1     0   12345   1234 0                   0 S init\n\
                  u0_a123       4321  1000  999999  88888 0                   0 S com.example.app\n\
                  u0_a123       4400  1000  999999  88888 0                   0 S com.example.app:push\n\
                  u0_a99        5000  1000  111111  22222 0                   0 S system_server\n";
        let pids = parse_ps_pids(ps, "com.example.app");
        assert_eq!(pids, HashSet::from([4321]));
        let none = parse_ps_pids(ps, "com.nonexistent");
        assert!(none.is_empty());
    }

    #[test]
    fn 堆栈块范围() {
        let mut parser = LogcatParser::new();
        let entries: Vec<LogEntry> = vec![
            parser.feed_line("12-16 10:00:00.000  999  999 I ActivityManager: unrelated"),
            parser.feed_line("12-16 10:00:00.001  1234  1234 E AndroidRuntime: FATAL EXCEPTION: main"),
            parser.feed_line("12-16 10:00:00.002  1234  1234 E AndroidRuntime: Process: com.example, PID: 1234"),
            parser.feed_line("\tat com.example.Foo.bar(Foo.java:42)"),
            parser.feed_line("12-16 10:00:00.003  1234  1234 E AndroidRuntime: Caused by: java.lang.NPE"),
            parser.feed_line("12-16 10:00:00.009  999  999 I ActivityManager: after crash"),
        ];
        // 选中 FATAL 行 → 覆盖整段崩溃块（含续行与 Caused by），不含前后无关行
        assert_eq!(stack_block_range(entries.iter(), 1), (1, 5));
        // 选中普通 Info 行 → 只复制自身
        assert_eq!(stack_block_range(entries.iter(), 0), (0, 1));
        // 越界防御
        assert_eq!(stack_block_range(entries.iter(), 99), (99, 100));
    }
}
