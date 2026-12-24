// scrcpy 域模型（第八阶段）：参数组装与版本解析。
// 纯函数，无 gpui 依赖，可独立单元测试。
//
// 纪律（约束 3.1-5/6）：全部参数走 argv 数组直传，零 Shell 拼接；
// 数值参数为强类型 u32（无注入面），录屏文件路径由本程序生成
// （domain/capture 命名规则），不接受任意用户文本进入设备端命令。
//
// 参数以本机 scrcpy 5.1 --help 实测核对（禁止凭空编造 API）：
// -s <serial> / -m <max-size> / -b <bit-rate>（支持 M 后缀）/ --max-fps
// -r <file.mp4>（投屏+录制同进程，用户确认形态）/ --window-title / -n（只读）
// --no-audio（不转发设备音频，返工 R6 阶段 2；5.1 --help 实测存在）

/// scrcpy 启动参数（设置页下拉/开关收集，全部可选=用 scrcpy 默认值）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScrcpyParams {
    /// 分辨率上限（-m；None = 不限制，设备原始分辨率）
    pub max_size: Option<u32>,
    /// 视频码率 Mbps（-b NM；None = scrcpy 默认 8M）
    pub bit_rate_mbps: Option<u32>,
    /// 帧率上限（--max-fps；None = 不限制，跟随设备刷新率；Android 10+ 官方支持）
    pub max_fps: Option<u32>,
    /// 只读投屏（-n：禁用设备控制）
    pub no_control: bool,
    /// 不转发设备音频（--no-audio：投屏窗口静音，返工 R6 阶段 2）
    pub no_audio: bool,
    /// 同时录屏到本地文件（-r：投屏窗口+录制同进程，用户确认形态）
    pub record_path: Option<String>,
}

/// scrcpy 投屏窗口标题（--window-title；多窗口时区分设备）。
/// 服务优雅停止时按此标题查找窗口（WM_CLOSE），两处必须一致。
pub fn window_title(serial: &str) -> String {
    format!("ADB Desk 投屏 - {serial}")
}

/// 组装 scrcpy argv（不含程序路径本身；serial 必填——约束 3.1-8）。
/// 窗口标题带设备序列号便于多窗口区分。
pub fn build_args(serial: &str, params: &ScrcpyParams) -> Vec<String> {
    let mut args = Vec::new();
    args.push("-s".to_string());
    args.push(serial.to_string());
    if let Some(max_size) = params.max_size {
        args.push("-m".to_string());
        args.push(max_size.to_string());
    }
    if let Some(mbps) = params.bit_rate_mbps {
        args.push("-b".to_string());
        args.push(format!("{mbps}M"));
    }
    if let Some(fps) = params.max_fps {
        args.push("--max-fps".to_string());
        args.push(fps.to_string());
    }
    if params.no_control {
        args.push("-n".to_string());
    }
    if params.no_audio {
        args.push("--no-audio".to_string());
    }
    if let Some(record) = &params.record_path {
        args.push("-r".to_string());
        args.push(record.clone());
    }
    args.push("--window-title".to_string());
    args.push(window_title(serial));
    args
}

/// 参数摘要（会话列表展示，中文）。
pub fn params_summary(params: &ScrcpyParams) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = params.max_size {
        parts.push(format!("≤{m}px"));
    }
    if let Some(b) = params.bit_rate_mbps {
        parts.push(format!("{b}Mbps"));
    }
    if let Some(f) = params.max_fps {
        parts.push(format!("{f}fps"));
    }
    if params.no_control {
        parts.push("只读".to_string());
    }
    if params.no_audio {
        parts.push("静音".to_string());
    }
    if params.record_path.is_some() {
        parts.push("录屏中".to_string());
    }
    if parts.is_empty() {
        "默认参数".to_string()
    } else {
        parts.join(" · ")
    }
}

/// 解析 `scrcpy --version` 输出首行："scrcpy 5.1 <https://...>" → "5.1"。
pub fn parse_scrcpy_version(output: &str) -> Option<String> {
    let first = output.lines().next()?.trim();
    let mut tokens = first.split_whitespace();
    if tokens.next()? != "scrcpy" {
        return None;
    }
    let version = tokens.next()?;
    // 版本号至少形如 N.N（防把其它单词当版本）
    if version.chars().next()?.is_ascii_digit() {
        Some(version.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 参数组装_默认() {
        let params = ScrcpyParams::default();
        let args = build_args("172.16.14.9:5555", &params);
        assert_eq!(
            args,
            vec![
                "-s",
                "172.16.14.9:5555",
                "--window-title",
                "ADB Desk 投屏 - 172.16.14.9:5555"
            ]
        );
    }

    #[test]
    fn 参数组装_全量() {
        let params = ScrcpyParams {
            max_size: Some(1280),
            bit_rate_mbps: Some(4),
            max_fps: Some(30),
            no_control: true,
            no_audio: true,
            record_path: Some(r"D:\out\rec.mp4".to_string()),
        };
        let args = build_args("abc123", &params);
        // 顺序：-s serial -m -b --max-fps -n --no-audio -r --window-title
        assert_eq!(args[0..2], ["-s", "abc123"]);
        assert!(args.windows(2).any(|w| w == ["-m", "1280"]));
        assert!(args.windows(2).any(|w| w == ["-b", "4M"]));
        assert!(args.windows(2).any(|w| w == ["--max-fps", "30"]));
        assert!(args.contains(&"-n".to_string()));
        assert!(args.contains(&"--no-audio".to_string()));
        assert!(args
            .windows(2)
            .any(|w| w == ["-r", r"D:\out\rec.mp4"]));
        assert!(args.windows(2).any(|w| w[0] == "--window-title"));
    }

    #[test]
    fn 参数组装_no_audio默认不传() {
        // 返工 R6 阶段 2：--no-audio 仅在开启时传（默认关=转发设备音频，
        // 与 scrcpy 原生行为一致）；fps 默认 None 不传 --max-fps（跟随设备刷新率）
        let args = build_args("abc123", &ScrcpyParams::default());
        assert!(!args.contains(&"--no-audio".to_string()));
        assert!(!args.contains(&"--max-fps".to_string()));
        assert!(!args.contains(&"-n".to_string()));
    }

    #[test]
    fn 参数组装_多设备显式serial() {
        // 约束 3.1-8：多设备场景必须显式 -s
        for serial in ["172.16.14.9:5555", "172.16.14.18:5555", "GEY6R20521019554"] {
            let args = build_args(serial, &ScrcpyParams::default());
            assert_eq!(args[0], "-s");
            assert_eq!(args[1], serial);
        }
    }

    #[test]
    fn 参数摘要() {
        assert_eq!(params_summary(&ScrcpyParams::default()), "默认参数");
        let params = ScrcpyParams {
            max_size: Some(720),
            bit_rate_mbps: Some(2),
            max_fps: None,
            no_control: true,
            no_audio: true,
            record_path: Some("x.mp4".to_string()),
        };
        assert_eq!(
            params_summary(&params),
            "≤720px · 2Mbps · 只读 · 静音 · 录屏中"
        );
    }

    #[test]
    fn 版本解析() {
        let output = "scrcpy 5.1 <https://github.com/Genymobile/scrcpy>\n\nDependencies (compiled / linked):\n - SDL: 3.4.22 / 3.4.22\n";
        assert_eq!(parse_scrcpy_version(output), Some("5.1".to_string()));
        assert_eq!(parse_scrcpy_version("scrcpy 2.4"), Some("2.4".to_string()));
        assert_eq!(parse_scrcpy_version("scrcpy 1.25 <url>"), Some("1.25".to_string()));
        // 非 scrcpy 输出 / 垃圾数据
        assert_eq!(parse_scrcpy_version("adb 5.1"), None);
        assert_eq!(parse_scrcpy_version("scrcpy unknown"), None);
        assert_eq!(parse_scrcpy_version(""), None);
    }

    #[test]
    fn 窗口标题与argv一致() {
        // 服务优雅停止按 window_title 查找窗口，必须与 build_args 里的
        // --window-title 完全一致（WM_CLOSE 定向投递的前提，D-030）
        let serial = "172.16.14.9:5555";
        let title = window_title(serial);
        let args = build_args(serial, &ScrcpyParams::default());
        let ix = args
            .iter()
            .position(|a| a == "--window-title")
            .expect("argv 应含 --window-title");
        assert_eq!(args[ix + 1], title);
        assert_eq!(title, "ADB Desk 投屏 - 172.16.14.9:5555");
    }
}
