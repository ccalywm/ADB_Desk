// 截图与录屏域模型（第七阶段）：文件名生成、格式校验、错误分类。
// 纯函数，无 gpui 依赖，可独立单元测试。

/// 录屏在设备端的临时目录（shell 用户可读写；不污染 /sdcard 用户空间）。
pub const RECORD_TEMP_DIR: &str = "/data/local/tmp";

/// 文件名非法字符替换为下划线（Windows/macOS 文件名约束；
/// 无线设备序列号形如 172.16.14.9:5555，含冒号必须处理）。
pub fn sanitize_file_component(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect()
}

/// 紧凑时间戳 "20261218_153045"（含秒——同分钟多次截图/录屏不重名；
/// format_unix_time 只到分钟，故此处自带 civil 换算，与 Logcat 导出同源算法）。
pub fn compact_stamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86400) as i64;
    let rem = unix_secs % 86400;
    let (h, min, sec) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant civil_from_days 算法（同 domain::file::format_unix_time）
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}{m:02}{d:02}_{h:02}{min:02}{sec:02}")
}

/// 截图落地文件名：`<序列号>_<时间戳>.png`。
pub fn screenshot_file_name(serial: &str, unix_secs: u64) -> String {
    format!(
        "{}_{}.png",
        sanitize_file_component(serial),
        compact_stamp(unix_secs)
    )
}

/// 录屏落地文件名：`<序列号>_<时间戳>.mp4`。
pub fn recording_file_name(serial: &str, unix_secs: u64) -> String {
    format!(
        "{}_{}.mp4",
        sanitize_file_component(serial),
        compact_stamp(unix_secs)
    )
}

/// 录屏在设备端的临时文件路径（固定前缀便于识别与清理）。
pub fn recording_remote_path(unix_secs: u64) -> String {
    format!(
        "{}/adbdesk_record_{}.mp4",
        RECORD_TEMP_DIR,
        compact_stamp(unix_secs)
    )
}

/// PNG 魔数校验（前 8 字节）。screencap -p 输出必须是 PNG。
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
}

/// MP4 完整性初检：扫描顶层 box，存在 `moov` 原子才可能可播放。
/// 录屏被直接 kill（未走 SIGINT 收尾）时 muxer 不写 moov，文件不可播放——
/// 拉取后用本函数校验（验收标准"录屏文件完整可播放"的自动化断言）。
pub fn mp4_has_moov(bytes: &[u8]) -> bool {
    let mut pos = 0usize;
    // box 数量护栏（正常 mp4 顶层 box 只有几个；防御损坏数据死循环）
    let mut guard = 0u32;
    while pos + 8 <= bytes.len() && guard < 4096 {
        guard += 1;
        let size = u32::from_be_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]) as u64;
        if bytes[pos + 4..pos + 8] == *b"moov" {
            return true;
        }
        let (header, box_size) = if size == 1 {
            // 64 位 largesize
            if pos + 16 > bytes.len() {
                return false;
            }
            let mut buf = [0u8; 8];
            buf.copy_from_slice(&bytes[pos + 8..pos + 16]);
            (16u64, u64::from_be_bytes(buf))
        } else if size == 0 {
            // box 延伸到文件末尾，之后无顶层 box
            return false;
        } else {
            (8u64, size)
        };
        if box_size < header {
            return false; // 非法尺寸，数据损坏
        }
        pos += box_size as usize;
    }
    false
}

/// screenrecord / 录屏链路失败的中文解释（原始英文输出保留在消息中，约束 3.3-5）。
pub fn explain_record_failure(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("no space left") || lower.contains("not enough space") || lower.contains("enospc")
    {
        return "设备存储空间不足，无法录屏".to_string();
    }
    if lower.contains("internal data generation error") {
        return "录屏编码器错误（该设备可能不支持当前分辨率/码率录屏）".to_string();
    }
    if lower.contains("permission denied") {
        return "设备端权限不足，无法写入录屏临时文件".to_string();
    }
    if lower.contains("device offline") || lower.contains("device not found") {
        return "设备已断开，录屏中断".to_string();
    }
    "录屏失败".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 文件名非法字符替换() {
        // 无线设备序列号含冒号
        assert_eq!(sanitize_file_component("172.16.14.9:5555"), "172.16.14.9_5555");
        // USB 序列号原样保留
        assert_eq!(sanitize_file_component("GEY6R20521019554"), "GEY6R20521019554");
        // 全部非法字符
        assert_eq!(
            sanitize_file_component("a\\b/c:d*e?f\"g<h>i|j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
    }

    #[test]
    fn 紧凑时间戳格式() {
        // 2026-12-18 00:00:00 UTC+8 附近取一个已知值验证格式（19 字符 → 15 字符）
        let full = crate::domain::file::format_unix_time(1_797_609_600);
        let stamp = compact_stamp(1_797_609_600);
        assert_eq!(stamp.len(), 15, "时间戳格式异常：{stamp}（原 {full}）");
        assert_eq!(stamp.as_bytes()[8], b'_');
        assert!(!stamp.contains('-') && !stamp.contains(':'));
    }

    #[test]
    fn 截图与录屏命名() {
        let name = screenshot_file_name("172.16.14.9:5555", 1_797_609_600);
        assert!(name.starts_with("172.16.14.9_5555_"), "{name}");
        assert!(name.ends_with(".png"));
        let rec = recording_file_name("abc", 1_797_609_600);
        assert!(rec.starts_with("abc_") && rec.ends_with(".mp4"));
        let remote = recording_remote_path(1_797_609_600);
        assert!(remote.starts_with("/data/local/tmp/adbdesk_record_"));
        assert!(remote.ends_with(".mp4"));
    }

    #[test]
    fn png魔数校验() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        assert!(is_png(&png));
        assert!(!is_png(&png[..7])); // 不足 8 字节
        assert!(!is_png(b"not a png"));
        assert!(!is_png(&[]));
    }

    /// 组装顶层 box：4 字节大端尺寸 + 4 字节类型 + 负载。
    fn box_bytes(typ: &[u8; 4], payload_len: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&(payload_len + 8).to_be_bytes());
        v.extend_from_slice(typ);
        v.extend(std::iter::repeat(0u8).take(payload_len as usize));
        v
    }

    #[test]
    fn mp4_moov检测() {
        // 正常收尾的 mp4：ftyp + mdat + moov
        let mut ok = box_bytes(b"ftyp", 16);
        ok.extend(box_bytes(b"mdat", 64));
        ok.extend(box_bytes(b"moov", 32));
        assert!(mp4_has_moov(&ok));

        // 被直接 kill 的录屏：只有 ftyp + mdat（muxer 未写 moov）→ 不可播放
        let mut bad = box_bytes(b"ftyp", 16);
        bad.extend(box_bytes(b"mdat", 64));
        assert!(!mp4_has_moov(&bad));

        // moov 在文件头（部分转码形态）
        let mut front = box_bytes(b"moov", 8);
        front.extend(box_bytes(b"mdat", 8));
        assert!(mp4_has_moov(&front));
    }

    #[test]
    fn mp4_largesize与损坏数据() {
        // 64 位 largesize 的 mdat（size 字段 = 1）后跟 moov
        let mut v: Vec<u8> = Vec::new();
        v.extend_from_slice(&1u32.to_be_bytes());
        v.extend_from_slice(b"mdat");
        v.extend_from_slice(&24u64.to_be_bytes()); // largesize = 24（头 16 + 负载 8）
        v.extend(std::iter::repeat(0u8).take(8));
        v.extend(box_bytes(b"moov", 8));
        assert!(mp4_has_moov(&v));

        // 尺寸小于头部长度：损坏数据，不死循环
        let corrupt = [0u8, 0, 0, 4, b'f', b't', b'y', b'p', 1, 2];
        assert!(!mp4_has_moov(&corrupt));
        // 空数据与截断数据
        assert!(!mp4_has_moov(&[]));
        assert!(!mp4_has_moov(&[0, 0, 0, 16, b'm']));
    }

    #[test]
    fn 录屏失败中文解释() {
        assert!(explain_record_failure("write failed: No space left on device").contains("存储空间不足"));
        assert!(explain_record_failure("ERROR: Internal data generation error").contains("编码器错误"));
        assert!(explain_record_failure("Permission denied").contains("权限不足"));
        assert!(explain_record_failure("error: device offline").contains("设备已断开"));
        assert_eq!(explain_record_failure("some unknown error"), "录屏失败");
    }
}
