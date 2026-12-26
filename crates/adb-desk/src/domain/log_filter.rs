// Logcat 过滤引擎（第四阶段）。
//
// 过滤维度：最低级别 / PID / 进程名解析出的 PID 集合 / Tag（子串，不区分大小写）/
// 关键词（Tag+消息子串，不区分大小写）/ 正则（可选，匹配 Tag 或消息）。
//
// 纯数据结构与纯函数，不依赖 gpui，可独立单测（D-004）。
// 过滤条件变化时对缓存**重新过滤**（约束 3.2-7），不重新拉取设备日志。

use std::collections::HashSet;

use regex::Regex;

use super::log::{LogEntry, LogLevel};

/// 最低级别选项（UI 下拉与过滤共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MinLevel {
    #[default]
    Verbose,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl MinLevel {
    /// 全部选项（顺序即严重程度）。
    pub const ALL: [MinLevel; 6] = [
        MinLevel::Verbose,
        MinLevel::Debug,
        MinLevel::Info,
        MinLevel::Warn,
        MinLevel::Error,
        MinLevel::Fatal,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Verbose => "Verbose（全部）",
            Self::Debug => "Debug 及以上",
            Self::Info => "Info 及以上",
            Self::Warn => "Warn 及以上",
            Self::Error => "Error 及以上",
            Self::Fatal => "仅 Fatal",
        }
    }

    fn threshold(&self) -> u8 {
        match self {
            Self::Verbose => 0,
            Self::Debug => 1,
            Self::Info => 2,
            Self::Warn => 3,
            Self::Error => 4,
            Self::Fatal => 5,
        }
    }

    /// 预设过滤方案持久化编码（与枚举顺序一致，越界回退 Verbose）。
    pub fn to_code(self) -> u8 {
        self.threshold()
    }

    /// 从预设过滤方案编码还原（未知值回退 Verbose，兼容手改配置）。
    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Debug,
            2 => Self::Info,
            3 => Self::Warn,
            4 => Self::Error,
            5 => Self::Fatal,
            _ => Self::Verbose,
        }
    }
}

#[cfg(test)]
mod min_level_code_tests {
    use super::MinLevel;

    #[test]
    fn 最低级别编码往返一致() {
        for level in MinLevel::ALL {
            assert_eq!(MinLevel::from_code(level.to_code()), level);
        }
        // 手改配置越界值回退 Verbose
        assert_eq!(MinLevel::from_code(255), MinLevel::Verbose);
    }
}

/// 过滤规则。全部条件为 AND 关系；未设置的维度不参与过滤。
#[derive(Debug, Clone, Default)]
pub struct LogFilter {
    /// 最低级别
    pub min_level: MinLevel,
    /// 精确 PID（None = 不按 PID 过滤）
    pub pid: Option<u32>,
    /// 进程名（UI 输入；由 LogcatService 经 `adb shell ps -A` 解析为 pid_set。
    /// 本身不参与 matches 判定，解析失败/进程不存在时该条件不生效并提示）
    pub process: String,
    /// 进程名解析出的 PID 集合（空 = 不过滤）
    pub pid_set: HashSet<u32>,
    /// Tag 子串（不区分大小写；空 = 不过滤）
    pub tag: String,
    /// 关键词子串（不区分大小写，匹配 Tag+消息；空 = 不过滤）
    pub keyword: String,
    /// 正则（匹配 Tag 或消息；None = 不过滤）
    pub regex: Option<Regex>,
    /// 正则原文（UI 回显与错误提示；编译失败时保留原文 + 报错）
    pub regex_text: String,
    /// 正则编译错误（中文提示 + 原始错误，UI 展示）
    pub regex_error: Option<String>,
}

impl LogFilter {
    /// 是否完全没有过滤条件（快速路径：全部可见）。
    pub fn is_empty(&self) -> bool {
        self.min_level == MinLevel::Verbose
            && self.pid.is_none()
            && self.pid_set.is_empty()
            && self.tag.is_empty()
            && self.keyword.is_empty()
            && self.regex.is_none()
    }

    /// 设置 Tag 过滤（统一转小写；matches 按小写比较，避免热路径重复转换）。
    pub fn set_tag(&mut self, text: &str) {
        self.tag = text.trim().to_lowercase();
    }

    /// 设置关键词过滤（统一转小写）。
    pub fn set_keyword(&mut self, text: &str) {
        self.keyword = text.trim().to_lowercase();
    }

    /// 设置正则文本。编译失败时记录中文错误（保留原文供 UI 提示），
    /// 此时 regex 为 None——**不得**因正则非法而放行全部日志或崩溃。
    pub fn set_regex(&mut self, text: &str) {
        let trimmed = text.trim();
        self.regex_text = trimmed.to_string();
        if trimmed.is_empty() {
            self.regex = None;
            self.regex_error = None;
            return;
        }
        match Regex::new(trimmed) {
            Ok(re) => {
                self.regex = Some(re);
                self.regex_error = None;
            }
            Err(err) => {
                self.regex = None;
                self.regex_error = Some(format!("正则表达式无效：{err}"));
            }
        }
    }

    /// 判定单条日志是否通过过滤。
    ///
    /// 续行（多行消息/堆栈的后续行）跟随其表头语义：级别/PID/Tag 继承自
    /// 上一条表头，因此级别过滤对堆栈行同样生效；关键词/正则只匹配消息本身。
    pub fn matches(&self, entry: &LogEntry) -> bool {
        // 级别：低于门槛直接淘汰
        if entry.level.rank() < self.min_level.threshold() {
            return false;
        }
        // PID：精确 PID 与进程名 PID 集合任一设置即生效（AND）
        if let Some(pid) = self.pid {
            if entry.pid != pid {
                return false;
            }
        }
        if !self.pid_set.is_empty() && !self.pid_set.contains(&entry.pid) {
            return false;
        }
        // Tag 子串（不区分大小写；无分配扫描，日志量大时避免每行两次 String 分配）
        if !self.tag.is_empty() && !contains_ci(&entry.tag, &self.tag) {
            return false;
        }
        // 关键词子串（不区分大小写，Tag+消息）
        if !self.keyword.is_empty()
            && !contains_ci(&entry.tag, &self.keyword)
            && !contains_ci(&entry.message, &self.keyword)
        {
            return false;
        }
        // 正则（Tag 或消息命中即通过）
        if let Some(re) = &self.regex {
            if !re.is_match(&entry.tag) && !re.is_match(&entry.message) {
                return false;
            }
        }
        true
    }
}

/// 大小写不敏感子串匹配：needle 必须已是小写（set_tag/set_keyword 保证）；
/// 逐字符比较不做任何堆分配。haystack 的 Unicode 字符按 to_lowercase 比较，
/// ASCII 快路径直接比较字节。
fn contains_ci(haystack: &str, needle_lowercase: &str) -> bool {
    if needle_lowercase.is_empty() {
        return true;
    }
    let n = needle_lowercase.as_bytes();
    // ASCII 快路径（日志绝大多数为 ASCII）：无分配窗口比较
    if haystack.is_ascii() && needle_lowercase.is_ascii() {
        if haystack.len() < n.len() {
            return false;
        }
        return haystack
            .as_bytes()
            .windows(n.len())
            .any(|w| w.eq_ignore_ascii_case(n));
    }
    // 通用路径：逐字符 lowercase 后朴素扫描（仅非 ASCII 文本走到）
    let h_chars: Vec<char> = haystack.chars().flat_map(|c| c.to_lowercase()).collect();
    let n_chars: Vec<char> = needle_lowercase.chars().collect();
    h_chars.len() >= n_chars.len()
        && h_chars.windows(n_chars.len()).any(|w| w == n_chars.as_slice())
}

/// 级别字符 → MinLevel 映射失败时的兜底（未知字符按 Verbose 处理）。
impl From<char> for MinLevel {
    fn from(c: char) -> Self {
        match LogLevel::from_char(c) {
            LogLevel::Verbose => MinLevel::Verbose,
            LogLevel::Debug => MinLevel::Debug,
            LogLevel::Info => MinLevel::Info,
            LogLevel::Warn => MinLevel::Warn,
            LogLevel::Error => MinLevel::Error,
            LogLevel::Fatal => MinLevel::Fatal,
            LogLevel::Unknown(_) => MinLevel::Verbose,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::log::LogcatParser;

    fn entry(line: &str) -> LogEntry {
        LogcatParser::new().feed_line(line)
    }

    const SAMPLE: &str = "12-16 10:00:00.000  1234  5678 W ActivityThread: Slow operation";

    #[test]
    fn 空过滤全部通过() {
        let filter = LogFilter::default();
        assert!(filter.is_empty());
        assert!(filter.matches(&entry(SAMPLE)));
    }

    #[test]
    fn 最低级别过滤() {
        let mut filter = LogFilter::default();
        filter.min_level = MinLevel::Error;
        assert!(!filter.matches(&entry(SAMPLE))); // Warn < Error
        assert!(filter.matches(&entry(
            "12-16 10:00:00.000  1234  5678 E Tag: boom"
        )));
        assert!(filter.matches(&entry(
            "12-16 10:00:00.000  1234  5678 F Tag: fatal"
        )));
    }

    #[test]
    fn pid过滤() {
        let mut filter = LogFilter::default();
        filter.pid = Some(1234);
        assert!(filter.matches(&entry(SAMPLE)));
        filter.pid = Some(9999);
        assert!(!filter.matches(&entry(SAMPLE)));
    }

    #[test]
    fn 进程名pid集合过滤() {
        let mut filter = LogFilter::default();
        filter.pid_set = HashSet::from([1234, 4321]);
        assert!(filter.matches(&entry(SAMPLE)));
        filter.pid_set = HashSet::from([4321]);
        assert!(!filter.matches(&entry(SAMPLE)));
    }

    #[test]
    fn tag与关键词子串不区分大小写() {
        let mut filter = LogFilter::default();
        filter.set_tag("ActivityThread");
        assert!(filter.matches(&entry(SAMPLE)));
        filter.set_tag("nomatch");
        assert!(!filter.matches(&entry(SAMPLE)));
        filter.set_tag("");
        filter.set_keyword("SLOW");
        assert!(filter.matches(&entry(SAMPLE)));
        filter.set_keyword("缺失词");
        assert!(!filter.matches(&entry(SAMPLE)));
        // 非 ASCII 大小写路径：忽略大小写后 "slow operation" 命中 "Slow operation"
        filter.set_keyword("slow OPERATION");
        assert!(filter.matches(&entry(SAMPLE)));
        // 真正不含的子串不命中
        filter.set_keyword("fast operation");
        assert!(!filter.matches(&entry(SAMPLE)));
    }

    #[test]
    fn 大小写不敏感匹配处理非ascii() {
        // 通用路径（非 ASCII haystack）
        assert!(contains_ci("ＡＢＣ中文", "ａｂｃ"));
        assert!(!contains_ci("ＡＢＣ中文", "abd"));
        // 空 needle 恒真
        assert!(contains_ci("anything", ""));
    }

    #[test]
    fn 正则过滤与非法正则() {
        let mut filter = LogFilter::default();
        filter.set_regex(r"Slow \w+");
        assert!(filter.regex_error.is_none());
        assert!(filter.matches(&entry(SAMPLE)));
        filter.set_regex(r"^boom$");
        assert!(!filter.matches(&entry(SAMPLE)));
        // 非法正则：记录中文错误、regex 为 None（不崩溃、不放行全部）
        filter.set_regex(r"[unclosed");
        assert!(filter.regex.is_none());
        assert!(filter.regex_error.is_some());
        assert!(filter.regex_error.as_ref().unwrap().contains("正则表达式无效"));
        // 正则失效时其余条件仍正常判定
        assert!(filter.matches(&entry(SAMPLE)));
    }

    #[test]
    fn 多条件为and关系() {
        let mut filter = LogFilter::default();
        filter.min_level = MinLevel::Warn;
        filter.pid = Some(1234);
        filter.keyword = "slow".to_string();
        assert!(filter.matches(&entry(SAMPLE)));
        // 级别满足但 PID 不满足 → 淘汰
        assert!(!filter.matches(&entry(
            "12-16 10:00:00.000  9999  5678 E Tag: Slow"
        )));
    }

    #[test]
    fn 续行跟随表头级别() {
        let mut parser = LogcatParser::new();
        parser.feed_line("12-16 10:00:00.000  1234  1234 E AndroidRuntime: FATAL EXCEPTION: main");
        let cont = parser.feed_line("\tat com.example.Foo.bar(Foo.java:42)");
        let mut filter = LogFilter::default();
        filter.min_level = MinLevel::Error;
        assert!(filter.matches(&cont)); // 续行继承 Error 级别
        filter.min_level = MinLevel::Fatal;
        assert!(!filter.matches(&cont));
    }
}
