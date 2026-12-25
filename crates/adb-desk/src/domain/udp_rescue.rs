// 设备发现与 UDP 救援域模型（第十三阶段 N1/N2，D-042/D-043/D-048）。
// 纯函数，无 gpui 依赖，可独立单元测试。
//
// 协议来源（禁止凭记忆修改，改动前必须对照 DEVELOPMENT_PLAN.md 第十三阶段
// 与 PROGRESS.md「第十三阶段 N1 协议验证记录」）：
// - 反编译 `com.itc.basemodule.receiver.UdpBroadcastThread` + 用户提供
//   `com.itc.basemodule.constants.UDP` 常量类；
// - 2026-12-24 真机脚本实证（桌面 172.16.14.212 ↔ 设备 172.16.14.9:5555，
//   FIND_DEVICE 85 字节请求 → 383 字节响应；OPEN_ADB 108 字节请求 → 76 字节回执）。
//
// 关键陷阱（实现时逐条遵守）：
// 1. 命令与响应共用同一个 ACTIONCODE，方向**只看 CMD 字段**：
//    发命令必带 `CMD: MedicalServer`，设备回发响应一律 `CMD: MedicalClient`。
//    桌面 bind 16666 后会收到自己发出的广播回环（CMD: MedicalServer），
//    必须按 MedicalClient 过滤，否则设备列表会混入"桌面机"幽灵条目。
// 2. 报文首行占位（如 `ITC/1.1 200 OK`），第 2 行（index 1）必须是
//    `ACTIONCODE: <值>`——设备端解析循环每轮都读 stringArray[1]。
// 3. `DEVICE_TYPE` 是自由字符串（实测出现 slave / switch_new，均不在源码
//    typeList 内）——解析须原样保留，**不得用枚举白名单校验**。
// 4. `PLATFORMIP` 源码拼写不一致（判断 contains("PLATFORMIP")、截值用
//    "PLATFIRMIP: ".length()，两串等长故无害）——后续 N4 若实现不得"修正"。

use std::net::Ipv4Addr;

/// 普通系统设备端 UDP 监听端口（`init(16666)`）；桌面绑定同一端口收发。
pub const UDP_PORT: u16 = 16666;

/// 养老系统设备端 UDP 监听端口（用户 2026-12-25 提供：养老系统为 26666，
/// 其他系统为 16666）。发现时两个端口都要搜索；某台设备用哪个端口由
/// 收到其响应的桌面监听端口决定（记录到 `DiscoveredDevice::protocol_port`），
/// N2 下发 OPEN_ADB 与等待回执使用同一端口。
pub const UDP_PORT_ELDERLY: u16 = 26666;

/// 发现与救援需要搜索的全部协议端口（普通系统 16666 + 养老系统 26666）。
pub const UDP_PORTS: [u16; 2] = [UDP_PORT, UDP_PORT_ELDERLY];

/// 报文首行占位（设备端解析循环固定从 index 1 读 ACTIONCODE，首行须占位）。
pub const HEADER_LINE: &str = "ITC/1.1 200 OK";

/// ACTIONCODE 常量（`com.itc.basemodule.constants.UDP`，五个全部已确认）。
pub mod action {
    /// 发现设备（FIND_DEVICE，只读，不重启设备）
    pub const FIND_DEVICE: &str = "MedicalRequestNet";
    /// 打开 ADB（OPEN_ADB，N2 实现；回执后调 openADBStartTimer）
    pub const OPEN_ADB: &str = "MedicalRequestOpenAdb";
    /// 修改 IP（UPDATE_IP，N3 实现；必然重启设备）
    pub const UPDATE_IP: &str = "MedicalModifyNet";
    /// 下发平台信息（SEND_INFORMATION，N4 默认不做；必然重启设备）
    #[allow(dead_code)]
    pub const SEND_INFORMATION: &str = "MedicalRequestPlatformInfo";
    /// 重启设备（RESTART_DEVICE，N3 实现；必然重启设备）
    pub const RESTART_DEVICE: &str = "MedicalRequestReboot";
}

/// CMD 字段取值：方向判别唯一依据（设备端仅处理 MedicalServer）。
pub mod cmd {
    /// 命令（桌面 → 设备）
    pub const SERVER: &str = "MedicalServer";
    /// 响应（设备 → 桌面）
    pub const CLIENT: &str = "MedicalClient";
}

/// 解析后的 ITC 报文（通用键值结构，供发现响应与 N2/N3 回执共用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItcMessage {
    /// 键值对（保持报文顺序；键重复时保留首个，后续同键忽略）
    pub fields: Vec<(String, String)>,
}

impl ItcMessage {
    /// 取字段值（首个匹配；不存在返回 None）。
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// ACTIONCODE 字段值。
    pub fn action_code(&self) -> Option<&str> {
        self.get("ACTIONCODE")
    }

    /// CMD 字段值（方向判别）。
    pub fn cmd(&self) -> Option<&str> {
        self.get("CMD")
    }
}

/// 解析 ITC 报文文本。返回 None 表示不是合法 ITC 报文（首行不以 ITC 开头
/// 或缺少 ACTIONCODE）。
///
/// 容错：行分隔兼容 `\r\n` 与 `\n`；忽略空行；遇到 `END` 即停止；
/// 键值按首个 `:` 切分，值去除首尾空白（设备端有 `KEY:` 空值形态）。
pub fn parse_itc_message(text: &str) -> Option<ItcMessage> {
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
    let first = lines.next()?.trim();
    // 首行必须是 ITC 占位行（设备端 `msg.startsWith("ITC")`）
    if !first.starts_with("ITC") {
        return None;
    }
    let mut fields: Vec<(String, String)> = Vec::new();
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line == "END" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || fields.iter().any(|(k, _)| k == key) {
            continue;
        }
        fields.push((key.to_string(), value.trim().to_string()));
    }
    let message = ItcMessage { fields };
    // 缺少 ACTIONCODE 的报文设备端会解析失败（NPE），桌面同样视为无效
    message.action_code()?;
    Some(message)
}

/// 组包：ITC 骨架 + ACTIONCODE + 追加字段（`\r\n` 行结束，末行也带 `\r\n`）。
/// 调用方保证 `action_code` 与各字段值不含换行（全部为内部常量/校验后输入）。
pub fn build_message(action_code: &str, fields: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(128);
    out.push_str(HEADER_LINE);
    out.push_str("\r\n");
    out.push_str("ACTIONCODE: ");
    out.push_str(action_code);
    out.push_str("\r\n");
    for (key, value) in fields {
        out.push_str(key);
        out.push_str(": ");
        out.push_str(value);
        out.push_str("\r\n");
    }
    out
}

/// 构造 FIND_DEVICE 发现包（真机实证 85 字节）：
/// ```
/// ITC/1.1 200 OK\r\n
/// ACTIONCODE: MedicalRequestNet\r\n
/// CMD: MedicalServer\r\n
/// DEVICE_TYPE: ANY\r\n
/// ```
/// `DEVICE_TYPE: ANY` 必须显式携带（设备端 `appType.equals(deviceType)`，
/// 缺字段即 NPE → 监听线程重启约 2 秒空窗）。
pub fn build_find_device_packet() -> Vec<u8> {
    build_message(
        action::FIND_DEVICE,
        &[("CMD", cmd::SERVER), ("DEVICE_TYPE", "ANY")],
    )
    .into_bytes()
}

/// ADB 网络调试默认端口（`adb connect <IP_0>:5555`）。
pub const ADB_DEFAULT_PORT: u16 = 5555;

/// 构造 `adb connect` 目标地址 `<IP_0>:5555`。
pub fn adb_connect_addr(ip: &str) -> String {
    format!("{}:{}", ip.trim(), ADB_DEFAULT_PORT)
}

/// 构造 OPEN_ADB 打开 ADB 报文（N2，真机实证请求 108 字节、回执 76 字节）：
/// ```
/// ITC/1.1 200 OK\r\n
/// ACTIONCODE: MedicalRequestOpenAdb\r\n
/// CMD: MedicalServer\r\n
/// PHYSICAL_ADDRESS: <MAC>\r\n
/// ```
/// 硬性安全规则：
/// - `PHYSICAL_ADDRESS` 必须显式携带，且**原样回传** FIND_DEVICE 响应中的
///   `PHYSICAL_ADDRESS_0`（不自行转换冒号/短横线：设备内部做 `:`→`-` 归一后
///   比对，原样回传最稳妥）；
/// - MAC 为空、仅空白或含空白/控制字符时**拒绝构造**（返回 None）——
///   缺字段会让设备端 NPE 重启监听线程（约 2 秒空窗），且任何写操作都
///   绝不允许发送无目标 MAC 的报文（D-043 硬性安全规则）。
pub fn build_open_adb_packet(mac: &str) -> Option<Vec<u8>> {
    let mac = mac.trim();
    if mac.is_empty() || mac.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(
        build_message(
            action::OPEN_ADB,
            &[("CMD", cmd::SERVER), ("PHYSICAL_ADDRESS", mac)],
        )
        .into_bytes(),
    )
}

/// 判断报文是否为指定 ACTIONCODE 的设备回执：`CMD: MedicalClient` 且
/// `ACTIONCODE` 与命令一致（五个命令命令与响应共用同一 ACTIONCODE，方向
/// 只看 CMD）。方向过滤同发现响应：桌面自己下发的 `CMD: MedicalServer`
/// 回环不算回执。
pub fn is_command_receipt(text: &str, action_code: &str) -> bool {
    let Some(message) = parse_itc_message(text) else {
        return false;
    };
    message.action_code() == Some(action_code) && message.cmd() == Some(cmd::CLIENT)
}

/// 判断报文是否为 OPEN_ADB 设备回执（真机实证 76 字节）：
/// `ACTIONCODE: MedicalRequestOpenAdb` + `CMD: MedicalClient` + `END`。
pub fn is_open_adb_receipt(text: &str) -> bool {
    is_command_receipt(text, action::OPEN_ADB)
}

/// 判断报文是否为 UPDATE_IP 设备回执（未真机验证，按协议对称实现：
/// `ACTIONCODE: MedicalModifyNet` + `CMD: MedicalClient`）。
pub fn is_update_ip_receipt(text: &str) -> bool {
    is_command_receipt(text, action::UPDATE_IP)
}

/// 判断报文是否为 RESTART_DEVICE 设备回执（未真机验证，按协议对称实现：
/// `ACTIONCODE: MedicalRequestReboot` + `CMD: MedicalClient`）。
pub fn is_restart_device_receipt(text: &str) -> bool {
    is_command_receipt(text, action::RESTART_DEVICE)
}

/// UPDATE_IP 的新网络配置（经 `UpdateIpConfig::parse` 校验并归一化为
/// 点分十进制字符串后下发）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateIpConfig {
    /// 新 IP（`IP_0`）
    pub ip: String,
    /// 子网掩码（`MASK_0`）
    pub mask: String,
    /// 网关（`GATEWAY_0`）
    pub gateway: String,
    /// DNS（`DNS_0`）
    pub dns: String,
}

fn parse_ipv4_field(label: &str, raw: &str) -> Result<Ipv4Addr, String> {
    let text = raw.trim();
    // 中文标签直接接「无效」，英文/数字结尾的标签（DNS、IP）补一个空格
    let sep = if label
        .chars()
        .last()
        .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        " "
    } else {
        ""
    };
    let invalid = || {
        format!("{label}{sep}无效：{text}（应为 IPv4 点分十进制四段，如 172.16.14.30）")
    };
    // 严格要求四段点分十进制：std 解析会接受 "172.16.14" 之类的简写，
    // 改 IP 场景下必须拒绝含糊输入
    if text.split('.').count() != 4 {
        return Err(invalid());
    }
    text.parse::<Ipv4Addr>().map_err(|_| invalid())
}

/// 解析并校验子网掩码：必须是连续的 1 后接 0，且不能为 0.0.0.0。
fn parse_netmask(raw: &str) -> Result<Ipv4Addr, String> {
    let mask = parse_ipv4_field("子网掩码", raw)?;
    let bits = u32::from(mask);
    if bits == 0 {
        return Err(format!("子网掩码无效：{}（不能为 0.0.0.0）", raw.trim()));
    }
    let inv = !bits;
    if (inv & inv.wrapping_add(1)) != 0 {
        return Err(format!(
            "子网掩码无效：{}（应为连续掩码，如 255.255.255.0 或 255.255.248.0）",
            raw.trim()
        ));
    }
    Ok(mask)
}

impl UpdateIpConfig {
    /// 校验并归一化改 IP 的 4 个字段（设备端对 UPDATE_IP **无任何参数
    /// 校验**，此处是本工具的最后一道防线，D-043）：
    /// - 四项均须为合法 IPv4 四段点分十进制；
    /// - 掩码须为连续掩码且非 0.0.0.0；
    /// - 新 IP 不能是网络地址或广播地址，且不能等于网关；
    /// - 网关与 IP 同网段时，网关也不能是网络地址或广播地址。
    ///
    /// **新 IP 与网关不同网段不再阻断**（D-053）：真机实测存在
    /// `IP_0=172.16.14.9 / MASK_0=255.255.255.0 / GATEWAY_0=172.16.15.254`
    /// 的现网部署配置（用户 2026-12-25 反馈），严格同网段校验会误拦正常的
    /// 改 IP（如 172.16.14.9 → 172.16.14.10），此类情况改为
    /// `subnet_warning()` 在确认框提示但不阻断。
    pub fn parse(ip: &str, mask: &str, gateway: &str, dns: &str) -> Result<Self, String> {
        let ip_addr = parse_ipv4_field("新 IP", ip)?;
        let mask_addr = parse_netmask(mask)?;
        let gateway_addr = parse_ipv4_field("网关", gateway)?;
        let dns_addr = parse_ipv4_field("DNS", dns)?;
        let mask_bits = u32::from(mask_addr);
        let host_bits = !mask_bits;
        let ip_bits = u32::from(ip_addr);
        let gateway_bits = u32::from(gateway_addr);
        let same_subnet = (ip_bits & mask_bits) == (gateway_bits & mask_bits);
        if ip_addr == gateway_addr {
            return Err(format!("新 IP 不能与网关相同：{ip_addr}"));
        }
        let is_net_or_broadcast = |addr: Ipv4Addr| {
            if host_bits == 0 {
                // /32：无网络地址/广播地址概念（实际还会被"IP≠网关"拦截）
                return false;
            }
            let host = u32::from(addr) & host_bits;
            host == 0 || host == host_bits
        };
        if is_net_or_broadcast(ip_addr) {
            return Err(format!(
                "新 IP {ip_addr} 不能是网络地址或广播地址（掩码 {mask_addr}）"
            ));
        }
        // 网关不在同网段时无法用该掩码判定其网络/广播地址（现网存在跨段
        // 网关配置），仅在同网段时检查
        if same_subnet && is_net_or_broadcast(gateway_addr) {
            return Err(format!(
                "网关 {gateway_addr} 不能是网络地址或广播地址（掩码 {mask_addr}）"
            ));
        }
        Ok(Self {
            ip: ip_addr.to_string(),
            mask: mask_addr.to_string(),
            gateway: gateway_addr.to_string(),
            dns: dns_addr.to_string(),
        })
    }

    /// 新 IP 与网关不在同一网段时的提示文案（**仅提示不阻断**，D-053）：
    /// 现网真机存在 `172.16.14.9 / 255.255.255.0 / 网关 172.16.15.254` 的
    /// 历史配置，改 IP 时保留与网关的原有关系是正常需求。确认框据此展示
    /// 醒目提示，由用户核对网关实际可达性后自行决定是否继续。
    pub fn subnet_warning(&self) -> Option<String> {
        let ip = self.ip.parse::<Ipv4Addr>().ok()?;
        let mask = self.mask.parse::<Ipv4Addr>().ok()?;
        let gateway = self.gateway.parse::<Ipv4Addr>().ok()?;
        let mask_bits = u32::from(mask);
        if (u32::from(ip) & mask_bits) != (u32::from(gateway) & mask_bits) {
            Some(format!(
                "新 IP {ip} 与网关 {gateway} 不在同一网段（掩码 {mask}）；请确认网关在该网段实际可达（若为现网既有配置可继续）"
            ))
        } else {
            None
        }
    }
}

/// 批量改 IP 计划：「基准 IP + 自动递增」（用户 2026-12-25 选定方案）。
/// 按目标顺序为第 i 台（0 起）生成 `base + i`，逐台按 `UpdateIpConfig::parse`
/// 校验；任一台非法（地址溢出/网络地址/广播地址/与网关同址等）即整批返回
/// 中文错误，不发送任何报文；与网关不同网段仅产生提示不阻断（D-053）。
/// 递增天然保证各台新 IP 互不重复。
pub fn plan_incremental_ip_batch(
    base_ip: &str,
    mask: &str,
    gateway: &str,
    dns: &str,
    count: usize,
) -> Result<Vec<UpdateIpConfig>, String> {
    if count == 0 {
        return Err("没有需要改 IP 的目标设备".to_string());
    }
    let base = parse_ipv4_field("基准 IP", base_ip)?;
    let mut configs = Vec::with_capacity(count);
    for index in 0..count {
        let offset = u32::try_from(index).map_err(|_| "目标设备数量过多".to_string())?;
        let next = u32::from(base)
            .checked_add(offset)
            .map(Ipv4Addr::from)
            .ok_or_else(|| format!("按基准 IP {base} 递增第 {} 台时地址溢出", index + 1))?;
        let config = UpdateIpConfig::parse(&next.to_string(), mask, gateway, dns)
            .map_err(|err| format!("第 {} 台（新 IP {next}）：{err}", index + 1))?;
        configs.push(config);
    }
    Ok(configs)
}

/// 改 IP 地址冲突检查：`new_ip` 若与「不在本次修改目标内（`target_macs`
/// 之外）的已发现设备」当前 IP 相同，返回冲突设备描述（名称（MAC））。
/// 单台与批量改 IP 均须在发确认框前调用，防止改成同网段已有设备地址。
pub fn ip_conflicts_with_other_device(
    new_ip: &str,
    devices: &[DiscoveredDevice],
    target_macs: &[String],
) -> Option<String> {
    let candidate = new_ip.trim();
    if candidate.is_empty() {
        return None;
    }
    devices
        .iter()
        .filter(|device| !target_macs.iter().any(|mac| mac == &device.dedup_key()))
        .find(|device| device.ip.trim() == candidate)
        .map(|device| {
            let name = if device.name.trim().is_empty() {
                "（未命名设备）"
            } else {
                device.name.trim()
            };
            format!("{name}（MAC {}）", device.mac)
        })
}

/// 单行字段清洗：拒绝空/空白与控制字符（MAC、DEVICE_TYPE、IPv4 字段用）。
fn sanitize_token(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        None
    } else {
        Some(trimmed)
    }
}

/// 单行显示字段清洗：允许内部空格（设备名可能含空格），拒绝空与控制字符。
fn sanitize_single_line(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        None
    } else {
        Some(trimmed)
    }
}

/// 构造 UPDATE_IP 报文（ACTIONCODE: MedicalModifyNet，N3）：
/// ```
/// ITC/1.1 200 OK\r\n
/// ACTIONCODE: MedicalModifyNet\r\n
/// CMD: MedicalServer\r\n
/// PHYSICAL_ADDRESS_0: <MAC>\r\n
/// IP_0: <新 IP>\r\n
/// MASK_0: <新掩码>\r\n
/// GATEWAY_0: <新网关>\r\n
/// DNS_0: <新 DNS>\r\n
/// DEVICE_NAME: <回显设备响应中的 DEVICE_NAME>\r\n
/// DEVICE_TYPE: <回显设备响应中的 DEVICE_TYPE>\r\n
/// ```
/// 关键陷阱（不得改动）：
/// - 设备端比对的是 `PHYSICAL_ADDRESS_0:`（带 `_0`），与 OPEN_ADB /
///   RESTART_DEVICE 的 `PHYSICAL_ADDRESS:` **不是同一字段**，发错即 NPE；
/// - `DEVICE_NAME` / `DEVICE_TYPE` 必须**回显设备自己 FIND_DEVICE 响应里
///   的原值**（设备用 DEVICE_TYPE 反查 activity，匹配不上会把 appType 写成
///   null）；
/// - 设备端对 UPDATE_IP 无任何参数校验且改完必然重启（`finally { reboot() }`，
///   异常路径也重启）——错误配置会让设备彻底失联，故本函数再次校验网络配置；
/// - MAC / DEVICE_NAME / DEVICE_TYPE 任一为空或含控制字符 → 返回
///   `Err(中文原因)` 拒绝构造（绝不发送不完整写报文）。
pub fn build_update_ip_packet(
    mac: &str,
    config: &UpdateIpConfig,
    device_name: &str,
    device_type: &str,
) -> Result<Vec<u8>, String> {
    let mac = sanitize_token(mac).ok_or_else(|| {
        "目标 MAC 为空或非法，已拒绝发送（写操作必须显式携带目标设备 MAC，绝不发送空 MAC 报文）"
            .to_string()
    })?;
    let device_type = sanitize_token(device_type).ok_or_else(|| {
        "设备类型 DEVICE_TYPE 为空或非法，无法回显（UPDATE_IP 必需字段）".to_string()
    })?;
    let device_name = sanitize_single_line(device_name).ok_or_else(|| {
        "设备名称 DEVICE_NAME 为空或非法，无法回显（UPDATE_IP 必需字段）".to_string()
    })?;
    let ip = sanitize_token(&config.ip).ok_or_else(|| "新 IP 字段为空或非法".to_string())?;
    let mask = sanitize_token(&config.mask).ok_or_else(|| "掩码字段为空或非法".to_string())?;
    let gateway = sanitize_token(&config.gateway).ok_or_else(|| "网关字段为空或非法".to_string())?;
    let dns = sanitize_token(&config.dns).ok_or_else(|| "DNS 字段为空或非法".to_string())?;
    // 防绕过 UpdateIpConfig::parse 手工构造非法配置
    UpdateIpConfig::parse(ip, mask, gateway, dns)?;
    Ok(build_message(
        action::UPDATE_IP,
        &[
            ("CMD", cmd::SERVER),
            ("PHYSICAL_ADDRESS_0", mac),
            ("IP_0", ip),
            ("MASK_0", mask),
            ("GATEWAY_0", gateway),
            ("DNS_0", dns),
            ("DEVICE_NAME", device_name),
            ("DEVICE_TYPE", device_type),
        ],
    )
    .into_bytes())
}

/// 构造 RESTART_DEVICE 报文（ACTIONCODE: MedicalRequestReboot，N3）：
/// ```
/// ITC/1.1 200 OK\r\n
/// ACTIONCODE: MedicalRequestReboot\r\n
/// CMD: MedicalServer\r\n
/// PHYSICAL_ADDRESS: <MAC>\r\n
/// ```
/// 硬性安全规则（D-043，单测锁定）：设备端源码允许 `PHYSICAL_ADDRESS`
/// 为 null/空字符串即通过校验——**空 MAC 等于对全网所有设备生效，一条
/// 指令会重启整个病区**。ADB_Desk 任何路径都不得发送空 MAC 的
/// RESTART_DEVICE 包：MAC 为空/仅空白/含空白或控制字符 → 返回 None
/// 拒绝构造。
pub fn build_restart_device_packet(mac: &str) -> Option<Vec<u8>> {
    let mac = sanitize_token(mac)?;
    Some(
        build_message(
            action::RESTART_DEVICE,
            &[("CMD", cmd::SERVER), ("PHYSICAL_ADDRESS", mac)],
        )
        .into_bytes(),
    )
}

/// 芯片类型兜底判定结果（仅用于未登记 `DEVICE_TYPE` 时判断是否明确非 Android）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipKind {
    /// 已知非 Android 单片机前缀（实测 ESP32-3.2.3-12222）
    NonAndroid,
    /// 未知前缀（含 rk3568 等 Android SoC 与空值；默认按 Android 可操作）
    Unknown,
}

/// 设备平台判定结果（非 Android 灰显策略，D-043 更新为按 DEVICE_TYPE 判定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    /// Android 设备（可执行 ADB 相关操作）
    Android,
    /// 非 Android 设备（操作灰显）
    NonAndroid,
}

/// 用户 2026-12-25 明确的**非 Android** DEVICE_TYPE 集合：
/// 「除了明确标明非安卓的都是安卓设备，包括 pda 也是安卓」。
/// guard 为 AppType.Guard（高新部提供的门禁，源码注释明确非安卓）。
/// 新增/校准请以用户提供清单为准，其余类型一律 Android。
const NON_ANDROID_TYPES: &[&str] = &[
    "switch",          // 音频交换机
    "switch_new",      // 控制器
    "passageway",      // 走廊屏
    "mcu_sickbed",     // 嵌入式病床分机
    "mcu_doorway",     // 嵌入式病房门口机
    "mcu_btn_sickbed", // IP 病床分机
    "sickbed",         // 病床分机
    "poe_speaker",     // POE 扬声器
    "guard",           // 高新部门禁
];

/// DEVICE_TYPE → 中文展示名（用户 2026-12-25 提供的清单：普通病区 19 项、
/// 手术病区 5 项、ICU 病区 6 项、养老系统 3 项；合并 AppType 枚举中未列出
/// 的类型；匹配时忽略大小写）。
/// 界面统一展示为「中文名（device_type）」，枚举白名单仅用于展示，不丢弃设备。
/// 注意：`host` 在普通病区与养老系统同名同包名，统一展示「医护主机」。
const DEVICE_TYPE_NAMES: &[(&str, &str)] = &[
    // 手术病区（用户明确全为 Android）
    ("ss_host", "手术室主机"),
    ("ss_guest", "手术室对讲分机"),
    ("ss_assist", "手术室协同分机"),
    ("ss_state", "手术状态屏"),
    ("ss_bbs", "手术公告屏"),
    // ICU 病区（未标注非 Android → 均为 Android）
    ("icu_family", "探视家属分机"),
    ("icu_host", "探视医护主机"),
    ("icu_sickbed", "探视病床分机"),
    ("icu_guard", "智能门禁"),
    // 养老系统（均为 Android；host 与普通病区相同）
    ("screen", "监护大屏"),
    ("host", "医护主机"),
    ("bedhead", "床位分机"),
    // 普通病区（用户清单；标注非 Android 的见 NON_ANDROID_TYPES）
    ("doorway", "病房门口机"),
    ("nurse", "智慧护理屏"),
    ("apk_sickbed", "安卓版病床分机"),
    ("bbs", "看板屏"),
    ("guard", "门禁"),
    ("pda", "移动护理PDA"),
    ("mcu_doorway", "嵌入式病房门口机"),
    ("apk_passageway", "安卓版走廊屏"),
    ("duty", "值班室分机"),
    ("slave", "医生主机"),
    ("switch", "音频交换机"),
    ("bedside", "床旁分机"),
    ("passageway", "走廊屏"),
    ("mcu_sickbed", "嵌入式病床分机"),
    ("mcu_btn_sickbed", "IP病床分机"),
    ("sickbed", "病床分机"),
    ("switch_new", "控制器"),
    ("poe_speaker", "POE扬声器"),
];

/// 按 DEVICE_TYPE 查中文展示名（未收录返回 None；忽略大小写与首尾空白）。
pub fn device_type_name(device_type: &str) -> Option<&'static str> {
    let key = device_type.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    DEVICE_TYPE_NAMES
        .iter()
        .find(|(t, _)| *t == key)
        .map(|(_, name)| *name)
}

/// 设备类型展示文案：已知类型 →「中文名（device_type）」，如
/// 「手术状态屏（ss_state）」；未收录 →「未知类型（原值）」；空 →「未知类型」。
pub fn device_type_label(device_type: &str) -> String {
    let raw = device_type.trim();
    if raw.is_empty() {
        return "未知类型".to_string();
    }
    match device_type_name(raw) {
        Some(name) => format!("{name}（{raw}）"),
        None => format!("未知类型（{raw}）"),
    }
}

/// 已知非 Android 单片机前缀（不区分大小写），仅作为**未登记 DEVICE_TYPE**
/// 时的兜底判断。实测 ESP32（`ESP32-3.2.3-12222`）；新机型需真机采样校准后追加。
const NON_ANDROID_PREFIXES: &[&str] = &[
    "ESP32", "ESP8266", "ESP8285", "STM32", "STM8", "GD32", "CH32", "NRF", "CC2530", "MSP430",
    "ATMEGA", "ARDUINO",
];

/// 按 `CHIP_INFORMATION` 启发式判定芯片类型（仅供未登记 DEVICE_TYPE 兜底与展示）。
/// 注意：**禁止**改用"TCP 探测 5555 是否开放"作判定依据——adb 关闭正是
/// 救援场景，那样会把最需要救援的设备灰掉（设计陷阱，写进文档防误改）。
pub fn classify_chip(chip_information: &str) -> ChipKind {
    let upper = chip_information.trim().to_ascii_uppercase();
    if upper.is_empty() {
        return ChipKind::Unknown;
    }
    if NON_ANDROID_PREFIXES
        .iter()
        .any(|prefix| upper.starts_with(prefix))
    {
        return ChipKind::NonAndroid;
    }
    ChipKind::Unknown
}

/// 判定设备平台（D-043 更新，用户 2026-12-25 确认规则）：
/// - DEVICE_TYPE 在明确非 Android 清单内 → NonAndroid（灰显、不可勾选）；
/// - DEVICE_TYPE 是已收录类型（含 pda）→ Android；
/// - 未收录类型 → 回退芯片前缀启发式，明确非 Android 单片机才灰显，
///   其余一律默认 Android 可操作（D-043 决策一：未知默认放行）。
pub fn classify_platform(device_type: &str, chip_information: &str) -> PlatformKind {
    let key = device_type.trim().to_ascii_lowercase();
    if NON_ANDROID_TYPES.contains(&key.as_str()) {
        return PlatformKind::NonAndroid;
    }
    if device_type_name(&key).is_some() {
        return PlatformKind::Android;
    }
    if classify_chip(chip_information) == ChipKind::NonAndroid {
        PlatformKind::NonAndroid
    } else {
        PlatformKind::Android
    }
}

/// 设备所属病区/系统分组（用户 2026-12-25 确认按病区/系统 Tab 分组）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceGroup {
    /// 普通病区（含用户确认归入的 nurse、duty 以及 16666 端口的 host）
    General,
    /// 手术室病区（ss_*）
    Surgery,
    /// ICU 病区（icu_*；nurse/duty 已确认归普通病区）
    Icu,
    /// 养老病区（UDP 26666 设备 + screen/bedhead）
    Elderly,
    /// 其他（未收录/空设备类型）
    Other,
}

/// 分组 Tab 展示顺序（用户 2026-12-25 确认：全部 → 普通病区 → ICU 病区
/// → 手术室病区 → 养老病区；「全部」Tab 由 UI 置于首位，此处不含）。
/// 「其他」保留在末尾兜底未收录类型设备。
pub const DEVICE_GROUPS: [DeviceGroup; 5] = [
    DeviceGroup::General,
    DeviceGroup::Icu,
    DeviceGroup::Surgery,
    DeviceGroup::Elderly,
    DeviceGroup::Other,
];

impl DeviceGroup {
    /// Tab 展示名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "普通病区",
            Self::Surgery => "手术室病区",
            Self::Icu => "ICU 病区",
            Self::Elderly => "养老病区",
            Self::Other => "其他",
        }
    }
}

/// 手术病区设备类型（用户清单，全为 Android）。
const SURGERY_TYPES: &[&str] = &["ss_host", "ss_guest", "ss_assist", "ss_state", "ss_bbs"];

/// ICU 病区专属设备类型（nurse/duty 用户 2026-12-25 确认归普通病区）。
const ICU_TYPES: &[&str] = &["icu_family", "icu_host", "icu_sickbed", "icu_guard"];

/// 养老系统独有设备类型（host 与普通病区同名，靠 UDP 26666 端口区分，
/// 故不列入本表；port=26666 的设备先于类型判定归入养老系统）。
const ELDERLY_TYPES: &[&str] = &["screen", "bedhead"];

/// 普通病区已收录设备类型（用户清单 19 项，含 host 与护士屏/值班分机）。
const GENERAL_TYPES: &[&str] = &[
    "doorway",
    "nurse",
    "host",
    "apk_sickbed",
    "bbs",
    "guard",
    "pda",
    "mcu_doorway",
    "apk_passageway",
    "duty",
    "slave",
    "switch",
    "bedside",
    "passageway",
    "mcu_sickbed",
    "mcu_btn_sickbed",
    "sickbed",
    "switch_new",
    "poe_speaker",
];

/// 判定设备所属分组（按病区/系统，用户 2026-12-25 确认规则）：
/// 1. 收到响应的端口是养老系统端口（UDP 26666）→ 一律归「养老系统」
///    （含与普通病区同名同类型的 `host`，端口可区分）；
/// 2. 手术病区 `ss_*` / ICU 病区 `icu_*` 按类型归组（nurse/duty 归普通病区）；
/// 3. 养老系统独有类型 `screen`/`bedhead` 归养老系统；
/// 4. 其余已收录普通病区类型归「普通病区」；
/// 5. 未收录或空类型归「其他」（不丢弃设备）。
pub fn classify_group(device_type: &str, protocol_port: u16) -> DeviceGroup {
    if protocol_port == UDP_PORT_ELDERLY {
        return DeviceGroup::Elderly;
    }
    let key = device_type.trim().to_ascii_lowercase();
    if SURGERY_TYPES.contains(&key.as_str()) {
        return DeviceGroup::Surgery;
    }
    if ICU_TYPES.contains(&key.as_str()) {
        return DeviceGroup::Icu;
    }
    if ELDERLY_TYPES.contains(&key.as_str()) {
        return DeviceGroup::Elderly;
    }
    if GENERAL_TYPES.contains(&key.as_str()) {
        return DeviceGroup::General;
    }
    DeviceGroup::Other
}

/// 设备过滤匹配（用户 2026-12-25：按 IP、设备名称、设备类型过滤）：
/// 忽略大小写与首尾空白；查询为空恒匹配。类型同时匹配中文名与原始
/// `device_type`（`type_label()` 形如「中文名（device_type）」）。
pub fn device_matches_filter(device: &DiscoveredDevice, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let ip = device.ip.to_lowercase();
    let name = device.name.to_lowercase();
    let device_type = device.device_type.to_lowercase();
    let type_label = device.type_label().to_lowercase();
    ip.contains(&query)
        || name.contains(&query)
        || device_type.contains(&query)
        || type_label.contains(&query)
}

/// 按分组 + 过滤词筛选并排序（用户 2026-12-25 要求非 Android 设备排到底部）：
/// `group = None` 表示「全部」Tab；Android 在前、非 Android 在后，两组内部
/// 均保持发现顺序稳定（`sort_by_key` 稳定排序）。
pub fn select_visible_devices<'a>(
    devices: &'a [DiscoveredDevice],
    group: Option<DeviceGroup>,
    query: &str,
) -> Vec<&'a DiscoveredDevice> {
    let mut visible: Vec<&DiscoveredDevice> = devices
        .iter()
        .filter(|device| group.is_none_or(|g| device.group() == g))
        .filter(|device| device_matches_filter(device, query))
        .collect();
    visible.sort_by_key(|device| !device.is_operable());
    visible
}

/// 发现到的设备（FIND_DEVICE 响应解析结果）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    /// DEVICE_NAME（如 dev / Controller_0000）
    pub name: String,
    /// DEVICE_TYPE（自由字符串，原样保留：slave / switch_new / ...）
    pub device_type: String,
    /// CHIP_INFORMATION（如 rk3568_11 / ESP32-3.2.3-12222）
    pub chip_information: String,
    /// IP_0（设备 IP；开 adb 后 adb connect <ip>:5555 所需）
    pub ip: String,
    /// MASK_0
    pub mask: String,
    /// GATEWAY_0
    pub gateway: String,
    /// PHYSICAL_ADDRESS_0（设备 MAC；所有写操作按此 MAC 定向，原样回传）
    pub mac: String,
    /// DNS_0
    pub dns: String,
    /// 收到响应的来源 IP（UDP 源地址，排查用）
    pub source_ip: String,
    /// 设备使用的 UDP 协议端口（16666 普通系统 / 26666 养老系统），取自
    /// 收到该响应的桌面监听端口；N2 下发 OPEN_ADB 与等待回执均使用此端口
    /// （设备端 UDP 监听线程绑定哪个端口，命令与回执就走哪个端口）。
    pub protocol_port: u16,
}

impl DiscoveredDevice {
    /// 设备平台判定（DEVICE_TYPE 优先，未收录类型回退芯片启发式，D-043 更新）。
    pub fn platform(&self) -> PlatformKind {
        classify_platform(&self.device_type, &self.chip_information)
    }

    /// 是否允许执行 ADB 相关操作（非 Android 灰显，未知默认放行）。
    pub fn is_operable(&self) -> bool {
        self.platform() == PlatformKind::Android
    }

    /// 类型展示文案（「中文名（device_type）」）。
    pub fn type_label(&self) -> String {
        device_type_label(&self.device_type)
    }

    /// 所属病区/系统分组（按病区/系统 Tab 分组，用户 2026-12-25 确认）。
    pub fn group(&self) -> DeviceGroup {
        classify_group(&self.device_type, self.protocol_port)
    }

    /// 去重键：MAC 归一（去空白 + 大写；原值仍原样保存在 `mac` 字段，
    /// 下发命令时回传原值不做冒号/短横线转换）。
    pub fn dedup_key(&self) -> String {
        self.mac.trim().to_ascii_uppercase()
    }
}

/// 解析 FIND_DEVICE 响应报文。返回 None 的情况：
/// - 非 ITC 报文 / 缺少 ACTIONCODE；
/// - ACTIONCODE 不是 `MedicalRequestNet`（不是发现响应）；
/// - CMD 不是 `MedicalClient`（**方向过滤**：桌面自己发出的广播回环
///   CMD=MedicalServer 必须丢弃，否则列表混入桌面机幽灵条目）；
/// - 缺少 `PHYSICAL_ADDRESS_0`（MAC）或 `IP_0`（设备 IP）——二者是后续
///   定向操作与 adb connect 的硬前提，缺任一不产出设备条目。
///
/// `DEVICE_TYPE` 自由字符串原样保留，不做枚举白名单校验。
/// `protocol_port` 为收到该响应的桌面监听端口（16666 普通系统 /
/// 26666 养老系统），随设备记录供 N2 定向下发使用。
pub fn parse_device_response(
    text: &str,
    source_ip: &str,
    protocol_port: u16,
) -> Option<DiscoveredDevice> {
    let message = parse_itc_message(text)?;
    if message.action_code()? != action::FIND_DEVICE {
        return None;
    }
    if message.cmd()? != cmd::CLIENT {
        return None;
    }
    let mac = message.get("PHYSICAL_ADDRESS_0").unwrap_or("").to_string();
    let ip = message.get("IP_0").unwrap_or("").to_string();
    if mac.trim().is_empty() || ip.trim().is_empty() {
        return None;
    }
    Some(DiscoveredDevice {
        name: message.get("DEVICE_NAME").unwrap_or("").to_string(),
        device_type: message.get("DEVICE_TYPE").unwrap_or("").to_string(),
        chip_information: message.get("CHIP_INFORMATION").unwrap_or("").to_string(),
        ip,
        mask: message.get("MASK_0").unwrap_or("").to_string(),
        gateway: message.get("GATEWAY_0").unwrap_or("").to_string(),
        mac,
        dns: message.get("DNS_0").unwrap_or("").to_string(),
        source_ip: source_ip.to_string(),
        protocol_port,
    })
}

/// 按 MAC 去重写入设备列表：同 MAC 已存在则原地更新（保留首次出现顺序，
/// 以最新响应为准）；否则追加。多台同型号设备同时应答时按 MAC 区分。
pub fn upsert_device(devices: &mut Vec<DiscoveredDevice>, device: DiscoveredDevice) {
    let key = device.dedup_key();
    if let Some(existing) = devices.iter_mut().find(|d| d.dedup_key() == key) {
        *existing = device;
    } else {
        devices.push(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真机实测响应（2026-12-24，172.16.14.9，rk3568 + medicalcare，383 字节）。
    const REAL_ANDROID_RESPONSE: &str = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
REQUESTDESCRI: success\r\n\
NETNUM: 1\r\n\
CMD: MedicalClient\r\n\
DEVICE_NAME: dev\r\n\
DEVICE_TYPE: slave\r\n\
CHIP_INFORMATION: rk3568_11\r\n\
IP_0: 172.16.14.9\r\n\
MASK_0: 255.255.255.0\r\n\
GATEWAY_0: 172.16.15.254\r\n\
PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63\r\n\
DNS_0: 8.8.8.8\r\n\
IP_1: 0\r\n\
MASK_1: 0\r\n\
GATEWAY_1: 0\r\n\
PHYSICAL_ADDRESS_1: 0\r\n\
DNS_1: 0\r\n\
Content-Length: 1\r\n\
END";

    /// 真机实测广播扫到的 ESP32 交换机响应（非 Android，CHIP_INFORMATION
    /// 以 ESP32 开头，DEVICE_TYPE=switch_new 不在源码 typeList 内）。
    const REAL_ESP32_RESPONSE: &str = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
REQUESTDESCRI: success\r\n\
NETNUM: 1\r\n\
CMD: MedicalClient\r\n\
DEVICE_NAME: Controller_0000\r\n\
DEVICE_TYPE: switch_new\r\n\
CHIP_INFORMATION: ESP32-3.2.3-12222\r\n\
IP_0: 172.16.13.165\r\n\
MASK_0: 255.255.248.0\r\n\
GATEWAY_0: 172.16.13.1\r\n\
PHYSICAL_ADDRESS_0: 30-3a-ba-11-79-cc\r\n\
DNS_0: 8.8.8.8\r\n\
IP_1: 0\r\n\
MASK_1: 0\r\n\
GATEWAY_1: 0\r\n\
PHYSICAL_ADDRESS_1: 0\r\n\
DNS_1: 0\r\n\
Content-Length: 1\r\n\
END";

    #[test]
    fn 发现包与真机实证85字节逐字节一致() {
        let packet = build_find_device_packet();
        // N1 真机脚本实证：发送 85 字节发现包
        assert_eq!(packet.len(), 85);
        let text = String::from_utf8(packet).unwrap();
        assert_eq!(
            text,
            "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
CMD: MedicalServer\r\n\
DEVICE_TYPE: ANY\r\n"
        );
        // 第 2 行（index 1）必须是 ACTIONCODE（设备端解析循环固定读该下标）
        let second_line = text.split("\r\n").nth(1).unwrap();
        assert!(second_line.starts_with("ACTIONCODE: "));
    }

    #[test]
    fn 解析真机android发现响应() {
        let device = parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT)
            .expect("真机响应应解析成功");
        assert_eq!(device.name, "dev");
        assert_eq!(device.device_type, "slave");
        assert_eq!(device.chip_information, "rk3568_11");
        assert_eq!(device.ip, "172.16.14.9");
        assert_eq!(device.mask, "255.255.255.0");
        assert_eq!(device.gateway, "172.16.15.254");
        assert_eq!(device.mac, "42-4C-45-fc-23-63");
        assert_eq!(device.dns, "8.8.8.8");
        assert_eq!(device.source_ip, "172.16.14.9");
        assert_eq!(device.protocol_port, UDP_PORT);
        assert_eq!(device.platform(), PlatformKind::Android);
        assert!(device.is_operable());
        // slave 在用户清单中展示为「医生主机（slave）」
        assert_eq!(device.type_label(), "医生主机（slave）");
    }

    #[test]
    fn 解析esp32响应_类型原样保留且灰显() {
        let device = parse_device_response(REAL_ESP32_RESPONSE, "172.16.13.165", UDP_PORT)
            .expect("ESP32 响应应解析成功");
        // DEVICE_TYPE 自由字符串：switch_new 不在源码 typeList 内也必须保留
        assert_eq!(device.device_type, "switch_new");
        assert_eq!(device.name, "Controller_0000");
        assert_eq!(device.chip_information, "ESP32-3.2.3-12222");
        assert_eq!(device.mask, "255.255.248.0");
        assert_eq!(device.mac, "30-3a-ba-11-79-cc");
        assert_eq!(device.platform(), PlatformKind::NonAndroid);
        assert!(!device.is_operable(), "非 Android 设备不可操作（按钮灰显）");
        assert_eq!(device.type_label(), "控制器（switch_new）");
    }

    #[test]
    fn 方向过滤_自身广播回环被丢弃() {
        // 桌面自己发出的发现包（CMD: MedicalServer）被自己收到 → 必须丢弃
        let request = String::from_utf8(build_find_device_packet()).unwrap();
        assert!(
            parse_device_response(&request, "172.16.14.212", UDP_PORT).is_none(),
            "CMD=MedicalServer 的回环不能当设备响应"
        );
        // 即使带齐设备字段，CMD 不是 MedicalClient 也不接受
        let spoof = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
CMD: MedicalServer\r\n\
DEVICE_NAME: ghost\r\n\
IP_0: 172.16.14.212\r\n\
PHYSICAL_ADDRESS_0: AA-BB-CC-DD-EE-FF\r\n\
END";
        assert!(parse_device_response(spoof, "172.16.14.212", UDP_PORT).is_none());
        // 缺少 CMD 字段也不接受（方向不明）
        let no_cmd = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
IP_0: 172.16.14.9\r\n\
PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63\r\n\
END";
        assert!(parse_device_response(no_cmd, "172.16.14.9", UDP_PORT).is_none());
    }

    #[test]
    fn 非发现响应与畸形报文被忽略() {
        // 其他 ACTIONCODE（如开 adb 回执）不是发现响应
        let open_adb_receipt = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestOpenAdb\r\n\
CMD: MedicalClient\r\n\
END";
        assert!(parse_device_response(open_adb_receipt, "172.16.14.9", UDP_PORT).is_none());
        // 非 ITC 开头
        assert!(parse_itc_message("HTTP/1.1 200 OK\r\nACTIONCODE: X\r\n").is_none());
        // 缺少 ACTIONCODE
        assert!(parse_itc_message("ITC/1.1 200 OK\r\nCMD: MedicalClient\r\nEND").is_none());
        // 空报文
        assert!(parse_itc_message("").is_none());
        // 缺 MAC 或 IP 不产出设备条目
        let no_mac = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
CMD: MedicalClient\r\n\
IP_0: 172.16.14.9\r\n\
END";
        assert!(parse_device_response(no_mac, "172.16.14.9", UDP_PORT).is_none());
        let no_ip = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
CMD: MedicalClient\r\n\
PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63\r\n\
END";
        assert!(parse_device_response(no_ip, "172.16.14.9", UDP_PORT).is_none());
    }

    #[test]
    fn 通用报文解析支持空值与换行容错() {
        // \n 分隔 + KEY: 空值 + 重复键保留首个 + END 之后忽略
        let text = "ITC/1.1 200 OK\n\
ACTIONCODE: MedicalRequestOpenAdb\n\
CMD: MedicalClient\n\
DEVICE_NAME:\n\
DEVICE_NAME: 第二份\n\
END\n\
GARBAGE: 1\n";
        let message = parse_itc_message(text).expect("应可解析");
        assert_eq!(message.action_code(), Some("MedicalRequestOpenAdb"));
        assert_eq!(message.cmd(), Some("MedicalClient"));
        assert_eq!(message.get("DEVICE_NAME"), Some(""));
        assert_eq!(message.get("GARBAGE"), None);
    }

    #[test]
    fn 按mac去重_保留顺序且以最新为准() {
        let first = parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT).unwrap();
        let mut second = first.clone();
        second.name = "dev-renamed".to_string();
        let esp32 =
            parse_device_response(REAL_ESP32_RESPONSE, "172.16.13.165", UDP_PORT).unwrap();

        let mut list = Vec::new();
        upsert_device(&mut list, first.clone());
        upsert_device(&mut list, esp32.clone());
        upsert_device(&mut list, second);
        // 同 MAC 只保留一条，顺序按首次出现
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].mac, "42-4C-45-fc-23-63");
        assert_eq!(list[0].name, "dev-renamed");
        assert_eq!(list[1].mac, "30-3a-ba-11-79-cc");
    }

    #[test]
    fn 芯片前缀仅作未登记类型的兜底判断() {
        assert_eq!(classify_chip("ESP32-3.2.3-12222"), ChipKind::NonAndroid);
        assert_eq!(classify_chip("esp8266"), ChipKind::NonAndroid);
        assert_eq!(classify_chip("STM32F103"), ChipKind::NonAndroid);
        // rk3568 等 Android SoC 与未知前缀均不判定为非 Android
        assert_eq!(classify_chip("rk3568_11"), ChipKind::Unknown);
        assert_eq!(classify_chip("XYZ-9000"), ChipKind::Unknown);
        assert_eq!(classify_chip(""), ChipKind::Unknown);
    }

    #[test]
    fn 设备类型展示_中文名加原类型码() {
        // 用户给出的示例
        assert_eq!(device_type_label("ss_state"), "手术状态屏（ss_state）");
        assert_eq!(device_type_label("pda"), "移动护理PDA（pda）");
        // 手术病区（2026-12-25 补充清单：全为 Android）
        assert_eq!(device_type_label("ss_bbs"), "手术公告屏（ss_bbs）");
        assert_eq!(device_type_label("ss_assist"), "手术室协同分机（ss_assist）");
        assert_eq!(device_type_label("ss_guest"), "手术室对讲分机（ss_guest）");
        assert_eq!(device_type_label("ss_host"), "手术室主机（ss_host）");
        // ICU 病区（2026-12-25 补充清单）
        assert_eq!(device_type_label("icu_family"), "探视家属分机（icu_family）");
        assert_eq!(device_type_label("icu_host"), "探视医护主机（icu_host）");
        assert_eq!(device_type_label("icu_sickbed"), "探视病床分机（icu_sickbed）");
        // 养老系统（2026-12-25 补充清单；host 与普通病区相同）
        assert_eq!(device_type_label("screen"), "监护大屏（screen）");
        assert_eq!(device_type_label("bedhead"), "床位分机（bedhead）");
        // 普通病区
        assert_eq!(device_type_label("doorway"), "病房门口机（doorway）");
        assert_eq!(device_type_label("nurse"), "智慧护理屏（nurse）");
        assert_eq!(device_type_label("host"), "医护主机（host）");
        assert_eq!(device_type_label("apk_sickbed"), "安卓版病床分机（apk_sickbed）");
        assert_eq!(device_type_label("bbs"), "看板屏（bbs）");
        assert_eq!(device_type_label("icu_guard"), "智能门禁（icu_guard）");
        assert_eq!(device_type_label("guard"), "门禁（guard）");
        assert_eq!(device_type_label("mcu_doorway"), "嵌入式病房门口机（mcu_doorway）");
        assert_eq!(device_type_label("apk_passageway"), "安卓版走廊屏（apk_passageway）");
        assert_eq!(device_type_label("duty"), "值班室分机（duty）");
        assert_eq!(device_type_label("slave"), "医生主机（slave）");
        assert_eq!(device_type_label("switch"), "音频交换机（switch）");
        assert_eq!(device_type_label("bedside"), "床旁分机（bedside）");
        assert_eq!(device_type_label("passageway"), "走廊屏（passageway）");
        assert_eq!(device_type_label("mcu_sickbed"), "嵌入式病床分机（mcu_sickbed）");
        assert_eq!(device_type_label("mcu_btn_sickbed"), "IP病床分机（mcu_btn_sickbed）");
        assert_eq!(device_type_label("sickbed"), "病床分机（sickbed）");
        assert_eq!(device_type_label("switch_new"), "控制器（switch_new）");
        assert_eq!(device_type_label("poe_speaker"), "POE扬声器（poe_speaker）");
        // 空值与未收录类型：不丢弃、原样展示
        assert_eq!(device_type_label(""), "未知类型");
        assert_eq!(device_type_label("  "), "未知类型");
        assert_eq!(device_type_label("mystery_box"), "未知类型（mystery_box）");
        // 忽略大小写匹配，展示保留原值
        assert_eq!(device_type_label("SS_STATE"), "手术状态屏（SS_STATE）");
    }

    #[test]
    fn 平台判定_按设备类型区分且pda属于android() {
        // 明确非 Android 的类型（用户清单标注 + guard）
        for t in [
            "switch",
            "switch_new",
            "passageway",
            "mcu_sickbed",
            "mcu_doorway",
            "mcu_btn_sickbed",
            "sickbed",
            "poe_speaker",
            "guard",
        ] {
            assert_eq!(
                classify_platform(t, "rk3568_11"),
                PlatformKind::NonAndroid,
                "{t} 应判定为非 Android（类型优先于芯片）"
            );
        }
        // 其余已列出的类型全部是 Android（含 pda、bedside、icu_guard，
        // 以及 2026-12-25 补充的手术病区 / ICU 病区 / 养老系统设备）
        for t in [
            "ss_state",
            "ss_bbs",
            "ss_assist",
            "ss_guest",
            "ss_host",
            "icu_family",
            "icu_host",
            "icu_sickbed",
            "icu_guard",
            "screen",
            "bedhead",
            "doorway",
            "nurse",
            "host",
            "apk_sickbed",
            "bbs",
            "pda",
            "apk_passageway",
            "duty",
            "slave",
            "bedside",
        ] {
            assert_eq!(
                classify_platform(t, "ESP32-3.2.3-12222"),
                PlatformKind::Android,
                "{t} 应判定为 Android（类型优先于芯片）"
            );
        }
        // 未收录类型：回退芯片启发式，ESP32 非 Android，其余默认 Android 可操作
        assert_eq!(
            classify_platform("new_device", "ESP32-3.2.3-12222"),
            PlatformKind::NonAndroid
        );
        assert_eq!(classify_platform("new_device", "rk3568_11"), PlatformKind::Android);
        assert_eq!(classify_platform("new_device", ""), PlatformKind::Android);
        assert_eq!(classify_platform("", ""), PlatformKind::Android);
    }

    #[test]
    fn 打开adb包格式与空mac拒绝() {
        let packet = build_open_adb_packet("42-4C-45-fc-23-63").expect("有效 MAC 应可构造报文");
        // 实测长度：16 + 35 + 20 + 37 = 108 字节
        assert_eq!(packet.len(), 108);
        let text = String::from_utf8(packet).unwrap();
        assert_eq!(
            text,
            "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestOpenAdb\r\n\
CMD: MedicalServer\r\n\
PHYSICAL_ADDRESS: 42-4C-45-fc-23-63\r\n"
        );
        // 第 2 行（index 1）必须是 ACTIONCODE（设备端解析循环固定读该下标）
        assert!(text.split("\r\n").nth(1).unwrap().starts_with("ACTIONCODE: "));
        // 原样回传：冒号形态 MAC 不做冒号/短横线归一转换
        let colon =
            String::from_utf8(build_open_adb_packet(" aa:bb:cc:dd:ee:ff ").unwrap()).unwrap();
        assert!(colon.contains("PHYSICAL_ADDRESS: aa:bb:cc:dd:ee:ff\r\n"));
        // 硬性安全规则：空 MAC / 空白 / 含换行或空白控制字符一律拒绝构造
        assert!(build_open_adb_packet("").is_none());
        assert!(build_open_adb_packet("   ").is_none());
        assert!(build_open_adb_packet("42-4C-45\r\nCMD: MedicalServer").is_none());
        assert!(build_open_adb_packet("42 4C 45").is_none());
    }

    #[test]
    fn 打开adb回执判定与方向过滤() {
        // 真机实证 76 字节回执
        let receipt = "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestOpenAdb\r\n\
CMD: MedicalClient\r\n\
END\r\n";
        assert_eq!(receipt.len(), 76);
        assert!(is_open_adb_receipt(receipt));
        // 桌面自己下发的命令（CMD: MedicalServer）回环不算回执
        let request =
            String::from_utf8(build_open_adb_packet("42-4C-45-fc-23-63").unwrap()).unwrap();
        assert!(!is_open_adb_receipt(&request));
        // 其它命令回执不是 OPEN_ADB 回执
        let discovery = "ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestNet\r\nCMD: MedicalClient\r\nEND";
        assert!(!is_open_adb_receipt(discovery));
        assert!(!is_open_adb_receipt("garbage"));
        assert!(!is_open_adb_receipt(""));
    }

    #[test]
    fn adb连接地址固定5555端口() {
        assert_eq!(adb_connect_addr("172.16.14.9"), "172.16.14.9:5555");
        assert_eq!(adb_connect_addr(" 172.16.14.9 "), "172.16.14.9:5555");
    }

    #[test]
    fn 养老系统端口26666记录到设备协议端口() {
        // 用户 2026-12-25：养老系统 UDP 端口 26666，其他系统 16666
        assert_eq!(UDP_PORTS, [16666, 26666]);
        let device = parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT_ELDERLY)
            .expect("养老系统响应应解析成功");
        assert_eq!(device.protocol_port, 26666);
        assert_eq!(device.protocol_port, UDP_PORT_ELDERLY);
        // 设备字段解析与端口无关
        assert_eq!(device.ip, "172.16.14.9");
        assert_eq!(device.mac, "42-4C-45-fc-23-63");
    }

    #[test]
    fn 分组判定_按病区与系统且养老靠端口区分() {
        // 养老系统端口 26666：host 与普通病区同名同类型，靠端口区分
        assert_eq!(
            classify_group("host", UDP_PORT_ELDERLY),
            DeviceGroup::Elderly
        );
        assert_eq!(classify_group("host", UDP_PORT), DeviceGroup::General);
        // 26666 端口上的任何设备都归养老系统
        assert_eq!(
            classify_group("doorway", UDP_PORT_ELDERLY),
            DeviceGroup::Elderly
        );
        // 养老系统独有类型（16666 端口上出现也按类型归养老系统）
        assert_eq!(classify_group("screen", UDP_PORT), DeviceGroup::Elderly);
        assert_eq!(classify_group("bedhead", UDP_PORT), DeviceGroup::Elderly);
        // 手术病区
        for device_type in ["ss_host", "ss_guest", "ss_assist", "ss_state", "ss_bbs"] {
            assert_eq!(
                classify_group(device_type, UDP_PORT),
                DeviceGroup::Surgery,
                "{device_type}"
            );
        }
        // ICU 病区（nurse/duty 用户确认归普通病区）
        for device_type in ["icu_family", "icu_host", "icu_sickbed", "icu_guard"] {
            assert_eq!(
                classify_group(device_type, UDP_PORT),
                DeviceGroup::Icu,
                "{device_type}"
            );
        }
        // 普通病区（含重叠的 nurse/duty 与普通 host）
        for device_type in [
            "doorway",
            "nurse",
            "host",
            "apk_sickbed",
            "bbs",
            "guard",
            "pda",
            "mcu_doorway",
            "apk_passageway",
            "duty",
            "slave",
            "switch",
            "bedside",
            "passageway",
            "mcu_sickbed",
            "mcu_btn_sickbed",
            "sickbed",
            "switch_new",
            "poe_speaker",
        ] {
            assert_eq!(
                classify_group(device_type, UDP_PORT),
                DeviceGroup::General,
                "{device_type}"
            );
        }
        // 大小写忽略；未收录/空类型归其他（不丢弃设备）
        assert_eq!(classify_group("SS_STATE", UDP_PORT), DeviceGroup::Surgery);
        assert_eq!(
            classify_group("mystery_box", UDP_PORT),
            DeviceGroup::Other
        );
        assert_eq!(classify_group("", UDP_PORT), DeviceGroup::Other);
        // Tab 名称与顺序（全部 → 普通病区 → ICU 病区 → 手术室病区 → 养老病区 → 其他）
        assert_eq!(DeviceGroup::General.label(), "普通病区");
        assert_eq!(DeviceGroup::Surgery.label(), "手术室病区");
        assert_eq!(DeviceGroup::Icu.label(), "ICU 病区");
        assert_eq!(DeviceGroup::Elderly.label(), "养老病区");
        assert_eq!(DeviceGroup::Other.label(), "其他");
        assert_eq!(
            DEVICE_GROUPS,
            [
                DeviceGroup::General,
                DeviceGroup::Icu,
                DeviceGroup::Surgery,
                DeviceGroup::Elderly,
                DeviceGroup::Other,
            ]
        );
    }

    #[test]
    fn 过滤_按ip设备名称与类型匹配且忽略大小写() {
        // REAL_ANDROID_RESPONSE：name=dev，type=slave（医生主机），ip=172.16.14.9
        let device =
            parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT).unwrap();
        assert!(device_matches_filter(&device, ""));
        assert!(device_matches_filter(&device, "   "));
        // 按 IP（完整或片段）
        assert!(device_matches_filter(&device, "172.16.14.9"));
        assert!(device_matches_filter(&device, "14.9"));
        // 按设备名称（忽略大小写）
        assert!(device_matches_filter(&device, "DEV"));
        // 按设备类型：原始 device_type 与中文名均可
        assert!(device_matches_filter(&device, "slave"));
        assert!(device_matches_filter(&device, "SLAVE"));
        assert!(device_matches_filter(&device, "医生主机"));
        assert!(device_matches_filter(&device, "医生主机（slave）"));
        // 不匹配
        assert!(!device_matches_filter(&device, "172.16.14.20"));
        assert!(!device_matches_filter(&device, "pda"));
    }

    #[test]
    fn 分组过滤与非安卓设备排底部() {
        let mut android =
            parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT).unwrap();
        android.protocol_port = UDP_PORT;
        let esp32 =
            parse_device_response(REAL_ESP32_RESPONSE, "172.16.13.165", UDP_PORT).unwrap();
        assert!(!esp32.is_operable());

        let mut elderly = android.clone();
        elderly.device_type = "host".to_string();
        elderly.name = "养老主机".to_string();
        elderly.protocol_port = UDP_PORT_ELDERLY;

        let mut surgery = android.clone();
        surgery.device_type = "ss_state".to_string();
        surgery.name = "手术状态屏".to_string();

        let mut icu = android.clone();
        icu.device_type = "icu_host".to_string();
        icu.name = "探视医护主机".to_string();

        let devices = vec![
            esp32.clone(),
            android.clone(),
            elderly.clone(),
            surgery.clone(),
            icu.clone(),
        ];

        // 全部：非 Android 排到底部，Android 组内保持发现顺序稳定
        let all = select_visible_devices(&devices, None, "");
        let names: Vec<&str> = all.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["dev", "养老主机", "手术状态屏", "探视医护主机", "Controller_0000"]
        );
        assert!(!all.last().unwrap().is_operable());

        // 分组筛选
        let elderly_only = select_visible_devices(&devices, Some(DeviceGroup::Elderly), "");
        assert_eq!(elderly_only.len(), 1);
        assert_eq!(elderly_only[0].name, "养老主机");
        let general = select_visible_devices(&devices, Some(DeviceGroup::General), "");
        let general_names: Vec<&str> = general.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(general_names, vec!["dev", "Controller_0000"]);
        let surgery_only = select_visible_devices(&devices, Some(DeviceGroup::Surgery), "");
        assert_eq!(surgery_only.len(), 1);
        assert_eq!(surgery_only[0].name, "手术状态屏");
        let icu_only = select_visible_devices(&devices, Some(DeviceGroup::Icu), "");
        assert_eq!(icu_only.len(), 1);
        assert_eq!(icu_only[0].name, "探视医护主机");
        assert!(select_visible_devices(&devices, Some(DeviceGroup::Other), "").is_empty());

        // 分组 + 过滤词组合
        let general_filtered =
            select_visible_devices(&devices, Some(DeviceGroup::General), "switch");
        assert_eq!(general_filtered.len(), 1);
        assert_eq!(general_filtered[0].name, "Controller_0000");
        // 跨分组不会被过滤词带入（手术设备不在普通分组内）
        assert!(select_visible_devices(&devices, Some(DeviceGroup::General), "ss_state").is_empty());
    }

    #[test]
    fn 改ip配置校验_保留地址校验与跨网段仅提示() {
        // 正常 /24
        let cfg = UpdateIpConfig::parse(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
        )
        .unwrap();
        assert_eq!(
            cfg,
            UpdateIpConfig {
                ip: "172.16.14.30".into(),
                mask: "255.255.255.0".into(),
                gateway: "172.16.14.254".into(),
                dns: "8.8.8.8".into(),
            }
        );
        assert!(cfg.subnet_warning().is_none());
        // 前后空白被归一化
        let cfg = UpdateIpConfig::parse(
            " 172.16.14.30 ",
            " 255.255.255.0 ",
            "172.16.14.254",
            "8.8.8.8",
        )
        .unwrap();
        assert_eq!(cfg.ip, "172.16.14.30");
        // 非法 IPv4（含 std 会接受的简写 "172.16.14"）
        assert!(UpdateIpConfig::parse("172.16.14", "255.255.255.0", "172.16.14.254", "8.8.8.8")
            .unwrap_err()
            .contains("新 IP 无效"));
        assert!(
            UpdateIpConfig::parse("172.16.14.30", "255.255.255.0", "bad", "8.8.8.8")
                .unwrap_err()
                .contains("网关无效")
        );
        assert!(
            UpdateIpConfig::parse("172.16.14.30", "255.255.255.0", "172.16.14.254", "")
                .unwrap_err()
                .contains("DNS 无效")
        );
        // 非法掩码：非连续 / 0.0.0.0
        assert!(UpdateIpConfig::parse(
            "172.16.14.30",
            "255.255.0.255",
            "172.16.14.254",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("子网掩码无效"));
        assert!(UpdateIpConfig::parse(
            "172.16.14.30",
            "0.0.0.0",
            "172.16.14.254",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("子网掩码无效"));
        // 新 IP 与网关不同网段：不再阻断（D-053），但给出网段提示
        let cross = UpdateIpConfig::parse(
            "172.16.15.30",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
        )
        .expect("不同网段不应阻断（仅提示）");
        assert!(cross.subnet_warning().unwrap().contains("不在同一网段"));
        // 现网真实回归（用户 2026-12-25）：当前 IP 172.16.14.9 / 掩码
        // 255.255.255.0 / 网关 172.16.15.254 → 改为 172.16.14.10 必须通过
        let live = UpdateIpConfig::parse(
            "172.16.14.10",
            "255.255.255.0",
            "172.16.15.254",
            "8.8.8.8",
        )
        .expect("现网跨段网关配置下改同段 IP 应允许");
        assert_eq!(live.ip, "172.16.14.10");
        assert!(live.subnet_warning().is_some());
        // 网络地址 / 广播地址
        assert!(UpdateIpConfig::parse(
            "172.16.14.0",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("网络地址或广播地址"));
        assert!(UpdateIpConfig::parse(
            "172.16.14.255",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("网络地址或广播地址"));
        // 与网关相同
        assert!(UpdateIpConfig::parse(
            "172.16.14.254",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("不能与网关相同"));
        // 同网段时网关本身是广播地址仍拒绝；跨网段网关不做该判定
        assert!(UpdateIpConfig::parse(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.14.255",
            "8.8.8.8"
        )
        .unwrap_err()
        .contains("网关 172.16.14.255"));
        assert!(UpdateIpConfig::parse(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.15.255",
            "8.8.8.8"
        )
        .is_ok());
        // /21 掩码（ESP32 实测 255.255.248.0）
        assert!(UpdateIpConfig::parse(
            "172.16.15.30",
            "255.255.248.0",
            "172.16.15.254",
            "8.8.8.8"
        )
        .is_ok());
    }

    #[test]
    fn 改ip批量计划_基准ip递增逐台校验() {
        let configs = plan_incremental_ip_batch(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
            3,
        )
        .unwrap();
        let ips: Vec<&str> = configs.iter().map(|c| c.ip.as_str()).collect();
        assert_eq!(ips, vec!["172.16.14.30", "172.16.14.31", "172.16.14.32"]);
        // 新 IP 互不重复
        let mut unique = ips.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 3);
        // 递增途中撞到网关 → 整批报错并指明第几台
        let err = plan_incremental_ip_batch(
            "172.16.14.253",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
            3,
        )
        .unwrap_err();
        assert!(err.contains("第 2 台"), "err={err}");
        assert!(err.contains("不能与网关相同"), "err={err}");
        // 基准本身是广播地址 → 第 1 台即报错
        let err = plan_incremental_ip_batch(
            "172.16.14.255",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
            2,
        )
        .unwrap_err();
        assert!(err.contains("第 1 台"), "err={err}");
        assert!(err.contains("网络地址或广播地址"), "err={err}");
        // 非法基准 IP / 0 台
        assert!(plan_incremental_ip_batch("bad", "255.255.255.0", "172.16.14.254", "8.8.8.8", 1)
            .unwrap_err()
            .contains("基准 IP 无效"));
        assert!(!plan_incremental_ip_batch(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
            0
        )
        .unwrap_err()
        .is_empty());
        // 现网跨段网关（D-053）：172.16.14.x /24 + 网关 172.16.15.254 批量递增应通过
        let batch = plan_incremental_ip_batch(
            "172.16.14.10",
            "255.255.255.0",
            "172.16.15.254",
            "8.8.8.8",
            3,
        )
        .expect("跨段网关不应阻断批量递增");
        let batch_ips: Vec<&str> = batch.iter().map(|c| c.ip.as_str()).collect();
        assert_eq!(batch_ips, vec!["172.16.14.10", "172.16.14.11", "172.16.14.12"]);
        assert!(batch[0].subnet_warning().is_some());
    }

    #[test]
    fn 改ip冲突检查_不改为其他已发现设备当前ip() {
        let a = parse_device_response(REAL_ANDROID_RESPONSE, "172.16.14.9", UDP_PORT).unwrap();
        let mut b = a.clone();
        b.mac = "AA-BB-CC-DD-EE-02".to_string();
        b.ip = "172.16.14.10".to_string();
        b.name = "设备B".to_string();
        let devices = vec![a.clone(), b.clone()];
        // 只改 a，目标地址是 b 当前 IP → 冲突，描述含设备名
        let conflict =
            ip_conflicts_with_other_device("172.16.14.10", &devices, &[a.dedup_key()]);
        assert!(conflict.unwrap().contains("设备B"));
        // 改成全新地址不冲突
        assert!(ip_conflicts_with_other_device("172.16.14.30", &devices, &[a.dedup_key()])
            .is_none());
        // 两台都在本次修改目标内 → 不视为与其它设备冲突
        assert!(ip_conflicts_with_other_device(
            "172.16.14.10",
            &devices,
            &[a.dedup_key(), b.dedup_key()]
        )
        .is_none());
    }

    #[test]
    fn 改ip报文格式与必需字段回显() {
        let cfg = UpdateIpConfig::parse(
            "172.16.14.30",
            "255.255.255.0",
            "172.16.14.254",
            "8.8.8.8",
        )
        .unwrap();
        let packet = build_update_ip_packet("42-4C-45-fc-23-63", &cfg, "dev", "slave")
            .expect("合法字段应可构造");
        let text = String::from_utf8(packet).unwrap();
        assert!(text.starts_with("ITC/1.1 200 OK\r\nACTIONCODE: MedicalModifyNet\r\n"));
        assert!(text.contains("CMD: MedicalServer\r\n"));
        // 关键：设备端比对的字段是 PHYSICAL_ADDRESS_0（不是 PHYSICAL_ADDRESS）
        assert!(text.contains("PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63\r\n"));
        assert!(!text.contains("\r\nPHYSICAL_ADDRESS: "));
        assert!(text.contains("IP_0: 172.16.14.30\r\n"));
        assert!(text.contains("MASK_0: 255.255.255.0\r\n"));
        assert!(text.contains("GATEWAY_0: 172.16.14.254\r\n"));
        assert!(text.contains("DNS_0: 8.8.8.8\r\n"));
        // 必须回显设备响应里的 DEVICE_NAME / DEVICE_TYPE
        assert!(text.contains("DEVICE_NAME: dev\r\n"));
        assert!(text.contains("DEVICE_TYPE: slave\r\n"));
        // 第 2 行（index 1）必须是 ACTIONCODE
        assert!(text.split("\r\n").nth(1).unwrap().starts_with("ACTIONCODE: "));
        // 空 MAC / 空名称 / 空类型 / 含换行 → 拒绝构造
        assert!(build_update_ip_packet("", &cfg, "dev", "slave")
            .unwrap_err()
            .contains("MAC"));
        assert!(build_update_ip_packet("   ", &cfg, "dev", "slave")
            .unwrap_err()
            .contains("MAC"));
        assert!(build_update_ip_packet("42-4C-45-fc-23-63", &cfg, "", "slave")
            .unwrap_err()
            .contains("DEVICE_NAME"));
        assert!(build_update_ip_packet("42-4C-45-fc-23-63", &cfg, "dev", "")
            .unwrap_err()
            .contains("DEVICE_TYPE"));
        assert!(build_update_ip_packet(
            "42-4C-45-fc-23-63",
            &cfg,
            "dev\r\nACTIONCODE: X",
            "slave"
        )
        .unwrap_err()
        .contains("DEVICE_NAME"));
        // 手工构造非法配置也应被二次校验拒绝
        let bad = UpdateIpConfig {
            ip: "999.1.1.1".into(),
            mask: "255.255.255.0".into(),
            gateway: "172.16.14.254".into(),
            dns: "8.8.8.8".into(),
        };
        assert!(build_update_ip_packet("42-4C-45-fc-23-63", &bad, "dev", "slave").is_err());
    }

    #[test]
    fn 重启报文格式与空mac绝拒绝() {
        let packet = build_restart_device_packet("42-4C-45-fc-23-63").expect("有效 MAC 应可构造");
        let text = String::from_utf8(packet).unwrap();
        assert_eq!(
            text,
            "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestReboot\r\n\
CMD: MedicalServer\r\n\
PHYSICAL_ADDRESS: 42-4C-45-fc-23-63\r\n"
        );
        // 硬性安全规则（D-043）：空 MAC 等于重启全网所有设备，任何形态必须拒绝构造
        assert!(build_restart_device_packet("").is_none());
        assert!(build_restart_device_packet("   ").is_none());
        assert!(build_restart_device_packet("\r\n").is_none());
        assert!(build_restart_device_packet("42-4C-45\r\nCMD: MedicalServer").is_none());
        assert!(build_restart_device_packet("42 4C 45").is_none());
        // 回执判定：命令与响应共用 ACTIONCODE，方向只看 CMD
        let restart_receipt =
            "ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestReboot\r\nCMD: MedicalClient\r\nEND\r\n";
        assert!(is_restart_device_receipt(restart_receipt));
        assert!(!is_restart_device_receipt(&text));
        let update_request =
            "ITC/1.1 200 OK\r\nACTIONCODE: MedicalModifyNet\r\nCMD: MedicalServer\r\nEND\r\n";
        assert!(!is_update_ip_receipt(update_request));
        let update_receipt =
            "ITC/1.1 200 OK\r\nACTIONCODE: MedicalModifyNet\r\nCMD: MedicalClient\r\nEND\r\n";
        assert!(is_update_ip_receipt(update_receipt));
        // 不同命令的回执互不误判
        assert!(!is_open_adb_receipt(update_receipt));
        assert!(!is_update_ip_receipt(restart_receipt));
    }
}
