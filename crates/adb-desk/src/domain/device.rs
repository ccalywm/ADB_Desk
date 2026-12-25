// 设备领域模型：设备状态、连接类型、设备信息与 ADB 输出解析。
// 本模块不依赖 gpui，解析逻辑全部可单元测试（约束：不得虚构真实设备数据）。

use std::collections::HashMap;

/// 设备连接状态（对应 adb devices 输出第二列）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    /// 正常连接，可执行命令
    Online,
    /// 设备离线（常见于 USB 接触不良或设备休眠）
    Offline,
    /// 等待用户在设备上授权 USB 调试
    Unauthorized,
    /// 授权确认中
    Authorizing,
    /// recovery 模式
    Recovery,
    /// rescue 模式
    Rescue,
    /// bootloader 模式
    Bootloader,
    /// sideload 模式
    Sideload,
    /// 其他未知状态，保留原始字符串（不得丢弃 ADB 原始数据）
    Unknown(String),
}

impl DeviceState {
    /// 从 adb 输出的状态字符串解析。
    pub fn parse(raw: &str) -> Self {
        match raw {
            "device" => Self::Online,
            "offline" => Self::Offline,
            "unauthorized" => Self::Unauthorized,
            "authorizing" => Self::Authorizing,
            "recovery" => Self::Recovery,
            "rescue" => Self::Rescue,
            "bootloader" => Self::Bootloader,
            "sideload" => Self::Sideload,
            other => Self::Unknown(other.to_string()),
        }
    }

    /// 中文显示名。
    pub fn label(&self) -> String {
        match self {
            Self::Online => "已连接".to_string(),
            Self::Offline => "离线".to_string(),
            Self::Unauthorized => "未授权".to_string(),
            Self::Authorizing => "授权中".to_string(),
            Self::Recovery => "Recovery 模式".to_string(),
            Self::Rescue => "Rescue 模式".to_string(),
            Self::Bootloader => "Bootloader 模式".to_string(),
            Self::Sideload => "Sideload 模式".to_string(),
            Self::Unknown(raw) => format!("未知状态（{raw}）"),
        }
    }

    /// 状态点的语义色（绿/灰/橙/红），供 UI 使用。返回 HSL 三元组。
    pub fn color_hsl(&self) -> (f32, f32, f32) {
        match self {
            Self::Online => (0.38, 0.72, 0.45),   // 绿
            Self::Offline => (0.0, 0.0, 0.55),     // 灰
            Self::Unauthorized | Self::Authorizing => (0.09, 0.85, 0.5), // 橙
            _ => (0.02, 0.75, 0.5),                // 红
        }
    }

    /// 该状态下用户可采取的操作提示（中文，面向用户可见错误提示规范）。
    pub fn hint(&self) -> Option<&'static str> {
        match self {
            Self::Offline => Some("设备离线：请检查 USB 连接是否稳定，或尝试重新插拔数据线。"),
            Self::Unauthorized => Some("设备未授权：请在设备屏幕上允许 USB 调试授权弹窗。"),
            Self::Authorizing => Some("正在等待设备确认授权，请查看设备屏幕。"),
            _ => None,
        }
    }
}

/// 连接类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    /// USB 有线连接
    Usb,
    /// 无线连接（serial 含 IP:端口）
    Wireless,
    /// 模拟器（serial 以 emulator- 开头）
    Emulator,
}

impl ConnectionType {
    /// 根据序列号推断连接类型。
    pub fn from_serial(serial: &str) -> Self {
        if serial.starts_with("emulator-") {
            Self::Emulator
        } else if serial.contains(':') {
            Self::Wireless
        } else {
            Self::Usb
        }
    }

    /// 中文显示名。
    pub fn label(&self) -> &'static str {
        match self {
            Self::Usb => "USB",
            Self::Wireless => "无线",
            Self::Emulator => "模拟器",
        }
    }
}

/// 一台 Android 设备的完整信息。
/// serial 与 state 来自 track-devices / devices -l；
/// 其余详情字段在设备上线后异步查询填充（可能为 None）。
#[derive(Debug, Clone)]
pub struct Device {
    /// 设备序列号（设备操作必须显式指定，约束 3.1-8）
    pub serial: String,
    /// 连接状态
    pub state: DeviceState,
    /// 连接类型（由序列号推断）
    pub connection: ConnectionType,
    /// `adb devices -l` 中的 model 字段（下划线为原始值）
    pub model: Option<String>,
    /// product 字段
    pub product: Option<String>,
    /// Android 版本（getprop ro.build.version.release）
    pub android_version: Option<String>,
    /// SDK API 级别（getprop ro.build.version.sdk）
    pub sdk_version: Option<u32>,
    /// 用户自定义别名（本地配置，优先于 model 显示）
    pub alias: Option<String>,
    /// 是否收藏
    pub favorite: bool,
}

impl Device {
    /// 以序列号与状态创建（详情字段待异步填充）。
    pub fn new(serial: String, state: DeviceState) -> Self {
        let connection = ConnectionType::from_serial(&serial);
        Self {
            serial,
            state,
            connection,
            model: None,
            product: None,
            android_version: None,
            sdk_version: None,
            alias: None,
            favorite: false,
        }
    }

    /// UI 显示名：别名 > 型号 > 序列号。
    pub fn display_name(&self) -> &str {
        if let Some(alias) = &self.alias {
            alias
        } else if let Some(model) = &self.model {
            model
        } else {
            &self.serial
        }
    }

    /// 设备地址展示（用于 scrcpy 宫格/会话等多设备区分场景，用户
    /// 2026-12-25）：无线连接 serial 形如 `IP:端口`——默认 ADB 端口 5555
    /// 仅显示 IP；非 5555 端口显示 `IP:端口`（注明端口）。USB/模拟器无法
    /// 从 serial 得知 IP，显示序列号（与 `display_name` 组合可区分同名设备）。
    pub fn address_label(&self) -> String {
        match self.connection {
            ConnectionType::Wireless => match self.serial.rsplit_once(':') {
                Some((ip, port)) if ip.parse::<std::net::Ipv4Addr>().is_ok() => {
                    if port == "5555" {
                        ip.to_string()
                    } else {
                        format!("{ip}:{port}")
                    }
                }
                _ => self.serial.clone(),
            },
            _ => self.serial.clone(),
        }
    }
}

/// 解析 `adb devices -l` 的输出（跳过首行 "List of devices attached"）。
///
/// 行格式（字段间空白分隔，顺序可能变化）：
/// `GEY6R20521019554   device product:AQM-AL10HN model:AQM_AL10 device:HWAQM-H transport_id:2`
///
/// 返回按出现顺序的设备列表。空行与无法解析的行跳过（保留原始数据于 Unknown）。
pub fn parse_devices_output(output: &str) -> Vec<Device> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with("*") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state_raw) = parts.next() else { continue };

        let mut device = Device::new(serial.to_string(), DeviceState::parse(state_raw));
        // 解析 key:value 附加字段（-l 模式）
        for field in parts {
            if let Some((key, value)) = field.split_once(':') {
                match key {
                    "model" => device.model = Some(value.replace('_', " ")),
                    "product" => device.product = Some(value.to_string()),
                    _ => {}
                }
            }
        }
        devices.push(device);
    }
    devices
}

/// 解析 `adb track-devices` 单条消息 payload。
///
/// payload 为若干行 `序列号\t状态\r\n`（无附加字段）；空 payload 表示当前无设备。
pub fn parse_track_devices_payload(payload: &str) -> Vec<(String, DeviceState)> {
    payload
        .lines()
        .filter_map(|line| {
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                return None;
            }
            let (serial, state_raw) = line.split_once('\t')?;
            Some((serial.to_string(), DeviceState::parse(state_raw)))
        })
        .collect()
}

/// 解析 track-devices 流的长度前缀消息帧。
/// 输入为累计缓冲区，返回 (完整消息列表, 已消费字节数)。
///
/// 帧格式：4 位十六进制长度 + payload（每行 `序列号\t状态`）。
///
/// Windows 兼容（实测发现，KI-009）：Windows 上 adb 把 payload 的 `\n` 输出为
/// `\r\n`，但长度前缀仍按 `\n` 计数（如两台设备前缀 `0030`=48，实际字节 50）。
/// 因此按"逻辑长度"扫描：`\r` 不计入长度，payload 取出后去除全部 `\r`。
pub fn split_track_frames(buffer: &str) -> (Vec<String>, usize) {
    let mut messages = Vec::new();
    let mut consumed = 0usize;
    let bytes = buffer.as_bytes();
    loop {
        if bytes.len() - consumed < 4 {
            break;
        }
        let len_str = &buffer[consumed..consumed + 4];
        let Ok(len) = usize::from_str_radix(len_str, 16) else {
            // 协议异常：无法解析长度前缀，丢弃整个缓冲避免死循环
            tracing::warn!("track-devices 消息长度前缀非法：{len_str:?}，重置接收缓冲");
            return (messages, buffer.len());
        };
        // 按逻辑长度（不含 \r）定位帧尾
        let start = consumed + 4;
        let mut logical = 0usize;
        let mut end = start;
        while end < bytes.len() && logical < len {
            if bytes[end] != b'\r' {
                logical += 1;
            }
            end += 1;
        }
        if logical < len {
            break; // 消息体未接收完整，等待更多数据
        }
        let payload = buffer[start..end].chars().filter(|c| *c != '\r').collect();
        messages.push(payload);
        consumed = end;
    }
    (messages, consumed)
}

/// 把 `adb shell getprop` 相关键值对合并进设备信息。
pub fn apply_props(device: &mut Device, props: &HashMap<String, String>) {
    if let Some(release) = props.get("ro.build.version.release") {
        device.android_version = Some(release.clone());
    }
    if let Some(sdk) = props.get("ro.build.version.sdk") {
        device.sdk_version = sdk.trim().parse::<u32>().ok();
    }
    if device.model.is_none() {
        if let Some(model) = props.get("ro.product.model") {
            device.model = Some(model.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析_devices_l_输出() {
        let output = "List of devices attached\n\
                      GEY6R20521019554       device product:AQM-AL10HN model:AQM_AL10 device:HWAQM-H transport_id:2\n\
                      192.168.1.5:5555       offline product:x model:Pixel_7 transport_id:3\n\
                      emulator-5554          device product:sdk model:sdk_gphone transport_id:1\n\
                      \n";
        let devices = parse_devices_output(output);
        assert_eq!(devices.len(), 3);

        assert_eq!(devices[0].serial, "GEY6R20521019554");
        assert_eq!(devices[0].state, DeviceState::Online);
        assert_eq!(devices[0].connection, ConnectionType::Usb);
        assert_eq!(devices[0].model.as_deref(), Some("AQM AL10"));
        assert_eq!(devices[0].product.as_deref(), Some("AQM-AL10HN"));

        assert_eq!(devices[1].state, DeviceState::Offline);
        assert_eq!(devices[1].connection, ConnectionType::Wireless);

        assert_eq!(devices[2].connection, ConnectionType::Emulator);
    }

    #[test]
    fn 解析_track_devices_载荷() {
        let payload = "GEY6R20521019554\tdevice\r\n192.168.1.9:40001\tunauthorized\r\n";
        let parsed = parse_track_devices_payload(payload);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "GEY6R20521019554");
        assert_eq!(parsed[0].1, DeviceState::Online);
        assert_eq!(parsed[1].1, DeviceState::Unauthorized);

        // 空 payload 表示设备全部断开
        assert!(parse_track_devices_payload("").is_empty());
    }

    #[test]
    fn 消息帧切分_完整与半包() {
        // 两帧完整数据
        let buf = "000Babc\tdevice\n0000";
        let (msgs, consumed) = split_track_frames(buf);
        assert_eq!(msgs, vec!["abc\tdevice\n".to_string(), "".to_string()]);
        assert_eq!(consumed, buf.len());

        // 半包：长度前缀完整但消息体不足
        let buf2 = "0018GEY6R2052101";
        let (msgs2, consumed2) = split_track_frames(buf2);
        assert!(msgs2.is_empty());
        assert_eq!(consumed2, 0);

        // 长度前缀不足 4 字节
        let (msgs3, consumed3) = split_track_frames("00");
        assert!(msgs3.is_empty());
        assert_eq!(consumed3, 0);
    }

    #[test]
    fn 消息帧切分_Windows换行展开() {
        // KI-009 实测场景：Windows 上 adb 把 payload 的 \n 输出为 \r\n，
        // 但长度前缀按 \n 计数。两台设备：逻辑长度 0x30=48，实际字节 50。
        let frame1_payload =
            "GEY6R20521019554\tdevice\r\n172.16.14.7:5555\tdevice\r\n";
        assert_eq!(
            frame1_payload.chars().filter(|c| *c != '\r').count(),
            0x30,
            "测试数据必须与逻辑长度一致"
        );
        let buf = format!("0030{frame1_payload}");
        let (msgs, consumed) = split_track_frames(&buf);
        assert_eq!(msgs.len(), 1);
        // payload 中 \r 已去除
        assert_eq!(
            msgs[0],
            "GEY6R20521019554\tdevice\n172.16.14.7:5555\tdevice\n"
        );
        assert_eq!(consumed, buf.len());

        // 连续两帧（第二帧为设备全部断开：前缀 0000）
        let buf2 = format!("0030{frame1_payload}0000");
        let (msgs2, consumed2) = split_track_frames(&buf2);
        assert_eq!(msgs2.len(), 2);
        assert_eq!(msgs2[1], "");
        assert_eq!(consumed2, buf2.len());

        // 解析结果正确
        let entries = parse_track_devices_payload(&msgs2[0]);
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn 非法长度前缀不导致死循环() {
        // "zzzzgarbage" 共 11 字节：前缀非法时整段丢弃，consumed = 全长
        let (msgs, consumed) = split_track_frames("zzzzgarbage");
        assert!(msgs.is_empty());
        assert_eq!(consumed, 11);
    }

    #[test]
    fn 状态解析保留未知原始值() {
        assert_eq!(DeviceState::parse("device"), DeviceState::Online);
        assert_eq!(
            DeviceState::parse("weird"),
            DeviceState::Unknown("weird".to_string())
        );
    }

    #[test]
    fn getprop_合并() {
        let mut device = Device::new("SERIAL".into(), DeviceState::Online);
        let mut props = HashMap::new();
        props.insert("ro.build.version.release".to_string(), "14".to_string());
        props.insert("ro.build.version.sdk".to_string(), "34".to_string());
        props.insert("ro.product.model".to_string(), "Test Model".to_string());
        apply_props(&mut device, &props);
        assert_eq!(device.android_version.as_deref(), Some("14"));
        assert_eq!(device.sdk_version, Some(34));
        assert_eq!(device.model.as_deref(), Some("Test Model"));
    }

    #[test]
    fn 地址展示_无线默认端口省略非默认端口注明() {
        // 无线默认 ADB 端口 5555：只显示 IP
        let default_port = Device::new("172.16.14.9:5555".into(), DeviceState::Online);
        assert_eq!(default_port.address_label(), "172.16.14.9");
        // 无线非 5555 端口：注明端口
        let custom_port = Device::new("172.16.14.9:37789".into(), DeviceState::Online);
        assert_eq!(custom_port.address_label(), "172.16.14.9:37789");
        // USB / 模拟器：无法从 serial 得知 IP，显示序列号
        let usb = Device::new("GEY6R20521019554".into(), DeviceState::Online);
        assert_eq!(usb.address_label(), "GEY6R20521019554");
        let emulator = Device::new("emulator-5554".into(), DeviceState::Online);
        assert_eq!(emulator.address_label(), "emulator-5554");
    }
}
