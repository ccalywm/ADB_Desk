// 设备控制域模型（返工 R5）：亮度/音量采集解析与 keyevent 常量。
// 纯函数，无 gpui 依赖，可独立单元测试。
//
// 数据来源（真机采样 172.16.14.9 / .18，Android 11 rk3568）：
// - 亮度：`settings get system screen_brightness`（0~255）+
//   `screen_brightness_mode`（0=手动 1=自动）；
// - 音量：`dumpsys audio` 的 "Stream volumes" 段，每流
//   `- STREAM_XXX:` + `Min:` / `Max:` / `streamVolume:N`。
//   注意：`media volume --get` 在部分设备不可用（实测 rk3568 报
//   "media: inaccessible"），故读取一律走 dumpsys 解析；写入用
//   `cmd media_session volume --stream N --set V`（实测两台均可用）。
// - 按键：`input keyevent <code>`（HOME=3/BACK=4/VOLUME_UP=24/VOLUME_DOWN=25
//   /VOLUME_MUTE=164/POWER=26）。

/// 音频流类型（对应 Android AudioManager STREAM_*，值即 --stream 参数）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioStream {
    /// 通话音量（STREAM_VOICE_CALL = 0）
    VoiceCall,
    /// 系统音量（STREAM_SYSTEM = 1）
    System,
    /// 铃声音量（STREAM_RING = 2）
    Ring,
    /// 媒体音量（STREAM_MUSIC = 3）
    Music,
    /// 闹钟音量（STREAM_ALARM = 4）
    Alarm,
}

impl AudioStream {
    /// --stream 参数值（AudioManager 常量）。
    pub fn index(&self) -> u8 {
        match self {
            Self::VoiceCall => 0,
            Self::System => 1,
            Self::Ring => 2,
            Self::Music => 3,
            Self::Alarm => 4,
        }
    }

    /// dumpsys audio 中的流名（`- STREAM_XXX:` 段标识）。
    pub fn dumpsys_name(&self) -> &'static str {
        match self {
            Self::VoiceCall => "STREAM_VOICE_CALL",
            Self::System => "STREAM_SYSTEM",
            Self::Ring => "STREAM_RING",
            Self::Music => "STREAM_MUSIC",
            Self::Alarm => "STREAM_ALARM",
        }
    }

    /// 中文标签（UI 展示）。
    pub fn label(&self) -> &'static str {
        match self {
            Self::VoiceCall => "通话",
            Self::System => "系统",
            Self::Ring => "铃声",
            Self::Music => "媒体",
            Self::Alarm => "闹钟",
        }
    }

    /// 全部流（UI 遍历顺序与 index 一致）。
    pub const ALL: [AudioStream; 5] = [
        AudioStream::VoiceCall,
        AudioStream::System,
        AudioStream::Ring,
        AudioStream::Music,
        AudioStream::Alarm,
    ];
}

/// 单条音频流的音量状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamVolume {
    pub stream: AudioStream,
    /// 当前音量（streamVolume 字段）
    pub current: u8,
    pub min: u8,
    pub max: u8,
}

/// 解析中的流段累积态：(流类型, Min, Max, streamVolume)。
/// 独立别名避免闭包签名里的嵌套 Option 元组触发 type_complexity。
type StreamAcc = Option<(AudioStream, Option<u8>, Option<u8>, Option<u8>)>;

/// 解析 `dumpsys audio` 输出中五路的音量（缺失的流不出现在结果里）。
///
/// 真机形态：
/// ```text
/// Stream volumes (device: index)
/// - STREAM_VOICE_CALL:
///    Muted: false
///    Min: 0
///    Max: 15
///    streamVolume:8
///    ...
/// ```
/// 解析规则：遇到 `- STREAM_XXX:` 开始一段，段内取 Min/Max/streamVolume
/// 首个值；遇到下一个 `- STREAM_` 或空段则结算上一段。
pub fn parse_dumpsys_audio_volumes(output: &str) -> Vec<StreamVolume> {
    let mut out = Vec::new();
    // 当前正在解析的流与其字段（流名 → 累积）
    let mut cur: StreamAcc = None;

    // 结算当前段：三字段齐全才产出（部分设备某流缺 streamVolume）
    let flush = |cur: &mut StreamAcc, out: &mut Vec<StreamVolume>| {
        if let Some((stream, min, max, vol)) = cur.take() {
            if let (Some(min), Some(max), Some(current)) = (min, max, vol) {
                out.push(StreamVolume { stream, current, min, max });
            }
        }
    };

    for raw in output.lines() {
        let line = raw.trim();
        // 新流段开始：先结算上一段；未知流（如 STREAM_NOTIFICATION）不跟踪，
        // 否则其字段会覆盖上一段的值
        if let Some(name) = line.strip_prefix("- ") {
            let name = name.trim_end_matches(':');
            flush(&mut cur, &mut out);
            cur = stream_from_dumpsys_name(name).map(|stream| (stream, None, None, None));
            continue;
        }
        // 段内字段
        if let Some((_, min, max, vol)) = cur.as_mut() {
            if let Some(v) = field_u8(line, "Min:") {
                *min = Some(v);
            } else if let Some(v) = field_u8(line, "Max:") {
                *max = Some(v);
            } else if let Some(v) = field_u8(line, "streamVolume:") {
                *vol = Some(v);
            }
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// dumpsys 流名 → AudioStream（不在五路内的返回 None，跳过该段）。
fn stream_from_dumpsys_name(name: &str) -> Option<AudioStream> {
    AudioStream::ALL
        .iter()
        .copied()
        .find(|s| s.dumpsys_name() == name)
}

/// 从 `前缀<数字>` 形态的行提取 u8（如 `Min: 0` / `streamVolume:8`）。
fn field_u8(line: &str, prefix: &str) -> Option<u8> {
    let rest = line.strip_prefix(prefix)?;
    rest.split_whitespace().next()?.parse().ok()
}

/// 解析 `settings get system screen_brightness` 输出为亮度值（0~255）。
/// 输出可能是 "null"（未设置）或带 \r 的数字行。
pub fn parse_brightness(output: &str) -> Option<u8> {
    let v = output.trim().trim_end_matches('\r');
    v.parse::<u8>().ok()
}

/// 解析 `settings get system screen_brightness_mode`（0=手动 1=自动）。
/// 返回 true 表示自动亮度开启。
pub fn parse_brightness_auto(output: &str) -> bool {
    output.trim().trim_end_matches('\r') == "1"
}

/// Android keyevent 码（`input keyevent <code>`；固定常量无注入面）。
/// 音量/亮度不用 keyevent（keyevent 音量作用于当前焦点流不精确、亮度键多数
/// 设备无映射），改走 cmd media_session volume / settings put——见服务层。
pub mod keyevent {
    /// 返回桌面（HOME）
    pub const HOME: u8 = 3;
    /// 返回上一级（BACK）
    pub const BACK: u8 = 4;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真机采样（172.16.14.9，grep 无关，取 Stream volumes 段原样）。
    const DUMPSYS_AUDIO_SAMPLE: &str = "Stream volumes (device: index)
- STREAM_VOICE_CALL:
   Muted: false
   Muted Internally: false
   Min: 0
   Max: 15
   streamVolume:8
   Current: 2 (speaker): 8, 40000000 (default): 11
   Devices: speaker
- STREAM_SYSTEM:
   Muted: false
   Min: 0
   Max: 15
   streamVolume:9
   Devices: speaker
- STREAM_RING:
   Min: 0
   Max: 15
   streamVolume:9
- STREAM_MUSIC:
   Min: 0
   Max: 15
   streamVolume:12
   Current: 2 (speaker): 12, 4 (headset): 10
- STREAM_ALARM:
   Min: 0
   Max: 15
   streamVolume:11
- STREAM_NOTIFICATION:
   Min: 0
   Max: 15
   streamVolume:9
";

    #[test]
    fn 解析五路音量() {
        let vols = parse_dumpsys_audio_volumes(DUMPSYS_AUDIO_SAMPLE);
        // 六段里只取五路（STREAM_NOTIFICATION 不在枚举内，跳过）
        assert_eq!(vols.len(), 5);
        let get = |s: AudioStream| vols.iter().find(|v| v.stream == s).copied();
        assert_eq!(
            get(AudioStream::VoiceCall),
            Some(StreamVolume { stream: AudioStream::VoiceCall, current: 8, min: 0, max: 15 })
        );
        assert_eq!(get(AudioStream::System).unwrap().current, 9);
        assert_eq!(get(AudioStream::Ring).unwrap().current, 9);
        assert_eq!(get(AudioStream::Music).unwrap().current, 12);
        assert_eq!(get(AudioStream::Alarm).unwrap().current, 11);
    }

    #[test]
    fn 解析音量_缺字段跳过() {
        // 只有 Min/Max 没有 streamVolume 的段不产出（不完整数据不冒充）
        let out = "- STREAM_MUSIC:\n   Min: 0\n   Max: 15\n";
        assert!(parse_dumpsys_audio_volumes(out).is_empty());
        // 空输出/无流段
        assert!(parse_dumpsys_audio_volumes("").is_empty());
        assert!(parse_dumpsys_audio_volumes("garbage\n").is_empty());
    }

    #[test]
    fn 流枚举_index与名称一致() {
        for s in AudioStream::ALL {
            assert_eq!(s.index() as usize, AudioStream::ALL.iter().position(|x| *x == s).unwrap());
            assert!(s.dumpsys_name().starts_with("STREAM_"));
            assert!(!s.label().is_empty());
        }
        assert_eq!(AudioStream::Music.index(), 3);
        assert_eq!(AudioStream::VoiceCall.index(), 0);
    }

    #[test]
    fn 解析亮度与自动模式() {
        assert_eq!(parse_brightness("250\n"), Some(250));
        assert_eq!(parse_brightness("150\r\n"), Some(150));
        assert_eq!(parse_brightness("0"), Some(0));
        assert_eq!(parse_brightness("null\n"), None);
        assert_eq!(parse_brightness(""), None);

        assert!(parse_brightness_auto("1\n"));
        assert!(!parse_brightness_auto("0\n"));
        assert!(!parse_brightness_auto("null\n"));
    }
}
