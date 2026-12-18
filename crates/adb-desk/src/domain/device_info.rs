// 设备信息领域模型（第六阶段）。
//
// 数据来源（两台真机 Android 11 / 13 采样确认，格式一致）：
// - 静态信息：getprop 键值（型号/品牌/厂商/Android 版本/SDK/ABI/build/序列号/
//   硬件平台）、/proc/cpuinfo（核数）、cpufreq sysfs（最大频率）、
//   wm size / wm density（分辨率/DPI）、dumpsys SurfaceFlinger（刷新率行
//   `  refresh-rate              : 60.00 Hz`，A11 形态 `57.000002 fps`）
// - 动态信息：/proc/meminfo（MemTotal/MemFree/MemAvailable）、
//   stat -f -c '%S %b %f %a' /data（块大小/总块/空闲块/可用块）、
//   dumpsys battery（level/status/health/temperature/voltage/technology/
//   AC-USB-Wireless powered；rk 设备无标准 sysfs battery 节点，只能走 dumpsys）、
//   ip -4 addr show（接口+IPv4）、/proc/net/dev（各接口收发字节）、
//   /proc/uptime（开机时长秒）、ps -A（进程表）
//
// 本模块不依赖 gpui（D-004：domain 层保持纯净，可独立单测）。

/// 电池状态码（dumpsys battery 的 status 字段，Android BatteryManager 常量）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryStatus {
    Unknown,
    Charging,
    Discharging,
    NotCharging,
    Full,
}

impl BatteryStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "未知",
            Self::Charging => "充电中",
            Self::Discharging => "放电中",
            Self::NotCharging => "未充电",
            Self::Full => "已充满",
        }
    }

    /// dumpsys 数字码 → 状态（1=Unknown 2=Charging 3=Discharging 4=NotCharging 5=Full）。
    pub fn from_code(code: u32) -> Self {
        match code {
            2 => Self::Charging,
            3 => Self::Discharging,
            4 => Self::NotCharging,
            5 => Self::Full,
            _ => Self::Unknown,
        }
    }
}

/// 电池健康码（health 字段：1=Unknown 2=Good 3=Overheat 4=Dead 5=OverVoltage
/// 6=UnspecifiedFailure 7=Cold）。
pub fn battery_health_label(code: u32) -> &'static str {
    match code {
        2 => "良好",
        3 => "过热",
        4 => "损坏",
        5 => "过压",
        6 => "未知故障",
        7 => "温度过低",
        _ => "未知",
    }
}

/// 电池信息（dumpsys battery 解析产物；无电池设备各字段为 None）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatteryInfo {
    /// 电量百分比 0~100
    pub level: Option<u32>,
    pub status: Option<BatteryStatus>,
    /// 健康状态中文标签
    pub health: Option<String>,
    /// 温度（摄氏度；dumpsys 原始值为 0.1°C 或整数°C，两机实测 26 = 26°C，
    /// 部分设备为 260 = 26.0°C——按 >1000 判定为 0.1°C 量纲换算）
    pub temperature_c: Option<f32>,
    /// 电压（V；实测 rk 设备输出 3 = 3mV 量纲异常，按 <100 判定为 V，
    /// 常见设备为 mV 如 4200 → 4.2V）
    pub voltage_v: Option<f32>,
    pub technology: Option<String>,
    pub ac_powered: bool,
    pub usb_powered: bool,
    pub wireless_powered: bool,
    /// 设备是否根本没有电池（rk 工控板实测 present: false 或字段缺失）
    pub present: bool,
}

/// 解析 `dumpsys battery` 输出。
///
/// 真机采样形态（A11/A13 一致）：
/// ```text
/// Current Battery Service state:
///   AC powered: true
///   USB powered: true
///   Wireless powered: false
///   status: 3
///   health: 2
///   present: true
///   level: 50
///   scale: 100
///   voltage: 3
///   temperature: 26
///   technology: Li-ion
/// ```
pub fn parse_battery(output: &str) -> BatteryInfo {
    let mut info = BatteryInfo::default();
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            let value = value.trim();
            match key {
                "AC powered" => info.ac_powered = value == "true",
                "USB powered" => info.usb_powered = value == "true",
                "Wireless powered" => info.wireless_powered = value == "true",
                "present" => info.present = value == "true",
                "level" => info.level = value.parse().ok(),
                "status" => {
                    info.status = value.parse::<u32>().ok().map(BatteryStatus::from_code)
                }
                "health" => {
                    info.health = value.parse::<u32>().ok().map(battery_health_label).map(String::from)
                }
                "temperature" => {
                    info.temperature_c = value.parse::<f32>().ok().map(|t| {
                        // 量纲启发式：标准 BatteryManager 为 0.1°C（260=26.0°C）；
                        // rk 工控板实测直接报 °C（26）——≥100 视为 0.1°C 换算
                        if t >= 100.0 { t / 10.0 } else { t }
                    });
                }
                "voltage" => {
                    info.voltage_v = value.parse::<f32>().ok().map(|v| {
                        // 常见 mV（3000~5000）换算为 V；rk 工控板输出个位数
                        // 视为已是 V，不做换算（保留原始语义，量纲异常如实展示）
                        if v >= 100.0 { v / 1000.0 } else { v }
                    });
                }
                "technology" => info.technology = Some(value.to_string()),
                _ => {}
            }
        }
    }
    info
}

/// 内存信息（/proc/meminfo，单位 kB）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryInfo {
    pub total_kb: Option<u64>,
    pub free_kb: Option<u64>,
    pub available_kb: Option<u64>,
}

/// 解析 `/proc/meminfo`（只取前三项关键字段；行格式 `MemTotal:  2012508 kB`）。
pub fn parse_meminfo(output: &str) -> MemoryInfo {
    let mut info = MemoryInfo::default();
    for line in output.lines() {
        let line = line.trim_end_matches('\r');
        let Some((key, rest)) = line.split_once(':') else { continue };
        let value = rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok();
        match key.trim() {
            "MemTotal" => info.total_kb = value,
            "MemFree" => info.free_kb = value,
            "MemAvailable" => info.available_kb = value,
            _ => {}
        }
        if info.total_kb.is_some() && info.free_kb.is_some() && info.available_kb.is_some() {
            break;
        }
    }
    info
}

/// 文件系统容量（stat -f -c '%S %b %f %a' 解析：块大小/总块/空闲块/可用块）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FsCapacity {
    pub block_size: u64,
    pub total_blocks: u64,
    pub free_blocks: u64,
    pub avail_blocks: u64,
}

impl FsCapacity {
    pub fn total_bytes(&self) -> u64 {
        self.block_size * self.total_blocks
    }
    pub fn avail_bytes(&self) -> u64 {
        self.block_size * self.avail_blocks
    }
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes().saturating_sub(self.avail_bytes())
    }
    /// 已用百分比（总量为 0 返回 None）。
    pub fn used_percent(&self) -> Option<f32> {
        let total = self.total_bytes();
        if total == 0 {
            return None;
        }
        Some((self.used_bytes() as f32 / total as f32 * 100.0).clamp(0.0, 100.0))
    }
}

/// 解析 `stat -f -c '%S %b %f %a' <路径>` 输出（单行四整数；A11/A13 实测一致）。
pub fn parse_stat_f(output: &str) -> Option<FsCapacity> {
    let line = output.lines().next()?.trim().trim_end_matches('\r');
    let mut iter = line.split_whitespace();
    let block_size = iter.next()?.parse().ok()?;
    let total_blocks = iter.next()?.parse().ok()?;
    let free_blocks = iter.next()?.parse().ok()?;
    let avail_blocks = iter.next()?.parse().ok()?;
    Some(FsCapacity { block_size, total_blocks, free_blocks, avail_blocks })
}

/// df 分区条目（df -k 解析产物，KB 单位；返工 F2：展示全部用户相关分区）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DfEntry {
    pub filesystem: String,
    /// 挂载点
    pub mount: String,
    pub total_kb: u64,
    pub used_kb: u64,
    pub avail_kb: u64,
    /// 已用百分比 0~100（df 的 Use% 列）
    pub used_percent: u8,
}

/// 用户相关挂载点（白名单；rk 工控板/手机 df -k 实测采样确定）。
/// tmpfs/dm-verity 只读系统分区等对存储展示无意义，全部过滤。
const DF_INTERESTING_MOUNTS: &[&str] = &[
    "/data",
    "/cache",
    "/metadata",
    "/storage/emulated",
    "/sdcard",
    "/storage/sdcard1",
    "/mnt/expand",
];

/// 解析 `df -k` 输出为用户相关分区列表（按白名单过滤，保持 df 输出顺序）。
///
/// 真机采样形态（A11/A13 一致）：
/// ```text
/// Filesystem            1K-blocks    Used Available Use% Mounted on
/// /dev/block/dm-5        10594304 3887868   6575364  38% /data
/// /dev/fuse              10594304 3887868   6575364  38% /storage/emulated
/// ```
/// 挂载点可能含空格（理论形态），按 Use% 列定位后取剩余部分。
///
/// **去重（返工 G7）**：`/data`、`/storage/emulated`、`/sdcard` 是同一物理
/// 存储——`/storage/emulated` 是 `/data/media` 的 FUSE 视图，`/sdcard` 又指向
/// 前者，df 报告的 total/used/avail 三元组完全一致，并列显示会让用户误以为
/// 有两块相同容量的盘。按 (total, used, avail) 三元组去重，保留首次出现者
/// （df 输出中 /data 块设备行在 /dev/fuse 行之前，故规范名 /data 胜出）。
pub fn parse_df(output: &str) -> Vec<DfEntry> {
    let mut result = Vec::new();
    let mut seen_capacities: Vec<(u64, u64, u64)> = Vec::new();
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        if line.starts_with("Filesystem") || line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        // 列位：0=Filesystem 1=1K-blocks 2=Used 3=Available 4=Use% 5..=Mounted on
        let percent_text = cols[4].trim_end_matches('%');
        let (Ok(total_kb), Ok(used_kb), Ok(avail_kb), Ok(percent)) = (
            cols[1].parse::<u64>(),
            cols[2].parse::<u64>(),
            cols[3].parse::<u64>(),
            percent_text.parse::<u8>(),
        ) else {
            continue;
        };
        let mount = cols[5..].join(" ");
        if !DF_INTERESTING_MOUNTS.iter().any(|m| mount == *m || mount.starts_with(&format!("{m}/"))) {
            continue;
        }
        // 同一物理存储的多个挂载点（/data == /storage/emulated == /sdcard）去重
        let signature = (total_kb, used_kb, avail_kb);
        if seen_capacities.contains(&signature) {
            continue;
        }
        seen_capacities.push(signature);
        result.push(DfEntry {
            filesystem: cols[0].to_string(),
            mount,
            total_kb,
            used_kb,
            avail_kb,
            used_percent: percent,
        });
    }
    result
}

/// 内部存储总量（返工 G7：用户要看"总存储大小"）。
///
/// 取 /data 分区（Android 内部存储主体；去重后 /storage/emulated、/sdcard
/// 已合并进来）。无 /data 时退化为容量最大的分区。返回 (总量, 已用, 可用) KB。
pub fn internal_storage(entries: &[DfEntry]) -> Option<(u64, u64, u64)> {
    let data = entries.iter().find(|e| e.mount == "/data");
    let picked = data.or_else(|| entries.iter().max_by_key(|e| e.total_kb));
    picked.map(|e| (e.total_kb, e.used_kb, e.avail_kb))
}

/// 磁盘累计读写扇区（/proc/diskstats；返工 P4 实时吞吐用，两次采样差分得速率）。
/// 扇区固定 512 字节（内核约定，与设备物理扇区无关）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskSectors {
    /// 累计读扇区（field 6：sectors read）
    pub read: u64,
    /// 累计写扇区（field 10：sectors written）
    pub written: u64,
}

/// 是否为整盘设备名（排除分区，避免整盘+分区重复计数）。
/// mmcblk2 是整盘、mmcblk2p1 是分区；sda 整盘、sda1 分区；nvme0n1 整盘、nvme0n1p1 分区。
fn is_whole_disk(name: &str) -> bool {
    // 只统计常见块设备前缀；跳过 dm-/loop/ram/zram（覆盖层或虚拟设备，会重复计数）
    let known = name.starts_with("mmcblk")
        || name.starts_with("sd")
        || name.starts_with("vd")
        || name.starts_with("nvme");
    if !known {
        return false;
    }
    if let Some(rest) = name.strip_prefix("mmcblk") {
        // mmcblkN 为整盘；mmcblkNpM 为分区
        !rest.contains('p')
    } else if let Some(rest) = name.strip_prefix("nvme") {
        // nvme0n1 整盘；nvme0n1p1 分区（p 后接数字）
        !rest.contains('p')
    } else {
        // sd*/vd*：末尾非数字为整盘（sda），末尾数字为分区（sda1）
        !name.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(true)
    }
}

/// 解析 `/proc/diskstats`，汇总所有整盘设备的累计读写扇区。
///
/// 真机采样行格式（字段以空白分隔）：
/// `major minor name reads reads_merged sectors_read ms_read writes writes_merged
///  sectors_written ms_write ios_in_progress ms_doing_io weighted_ms`
/// 其中 sectors_read 是第 6 列（0 基索引 5）、sectors_written 是第 10 列（索引 9）。
pub fn parse_diskstats(output: &str) -> DiskSectors {
    let mut total = DiskSectors::default();
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // major minor name + 至少 11 个统计字段
        if cols.len() < 14 {
            continue;
        }
        let name = cols[2];
        if !is_whole_disk(name) {
            continue;
        }
        let read = cols[5].parse::<u64>().unwrap_or(0);
        let written = cols[9].parse::<u64>().unwrap_or(0);
        total.read += read;
        total.written += written;
    }
    total
}

/// 屏幕信息（wm size / wm density / SurfaceFlinger 刷新率）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayInfo {
    /// 物理分辨率（宽, 高）
    pub physical_size: Option<(u32, u32)>,
    /// 物理密度 DPI
    pub physical_density: Option<u32>,
    /// 覆盖密度 DPI（wm density Override density，未覆盖为 None）
    pub override_density: Option<u32>,
    /// 当前刷新率 Hz
    pub refresh_rate_hz: Option<f32>,
}

/// 解析 `wm size` 输出（`Physical size: 1920x1080`；含 Override 行时取 Physical）。
pub fn parse_wm_size(output: &str) -> Option<(u32, u32)> {
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("Physical size:") {
            let (w, h) = rest.trim().split_once('x')?;
            return Some((w.trim().parse().ok()?, h.trim().parse().ok()?));
        }
    }
    None
}

/// 解析 `wm density` 输出（`Physical density: 320` + 可选 `Override density: 220`）。
pub fn parse_wm_density(output: &str) -> (Option<u32>, Option<u32>) {
    let mut physical = None;
    let mut over = None;
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("Physical density:") {
            physical = rest.trim().parse().ok();
        } else if let Some(rest) = line.strip_prefix("Override density:") {
            over = rest.trim().parse().ok();
        }
    }
    (physical, over)
}

/// 解析 `dumpsys SurfaceFlinger` 输出中的刷新率。
///
/// 两台真机采样形态不同（都要覆盖）：
/// - A13：`  refresh-rate              : 60.00 Hz`
/// - A11：`  refresh-rate              : 57.000002 fps`
/// 也兼容 Refresh Rate Map 行 `refreshRate=60.00 Hz`。
pub fn parse_refresh_rate(output: &str) -> Option<f32> {
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        // 主形态：`refresh-rate : 60.00 Hz|fps`
        if line.starts_with("refresh-rate") {
            if let Some(rest) = line.split_once(':').map(|(_, v)| v) {
                let num = rest
                    .trim()
                    .trim_end_matches("Hz")
                    .trim_end_matches("fps")
                    .trim();
                if let Ok(v) = num.parse::<f32>() {
                    return Some(v);
                }
            }
        }
        // 备选形态：`{... refreshRate=60.00 Hz ...}`
        if let Some(pos) = line.find("refreshRate=") {
            let rest = &line[pos + "refreshRate=".len()..];
            let num = rest.split_whitespace().next().unwrap_or("");
            if let Ok(v) = num.trim_end_matches("Hz").parse::<f32>() {
                return Some(v);
            }
        }
    }
    None
}

/// 网络接口地址（ip -4 addr show 解析产物）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetInterface {
    pub name: String,
    /// IPv4 地址（不含掩码）
    pub ipv4: String,
    /// 是否 UP 状态（接口标题行含 ",UP" 或 "<...UP...>"）
    pub up: bool,
}

/// 解析 `ip -4 addr show` 输出。
///
/// 真机采样形态：
/// ```text
/// 3: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 ... state UP ...
///     inet 172.16.14.7/24 brd 172.16.14.255 scope global eth0
/// ```
/// lo 回环接口对展示无意义，调用方可自行过滤；本函数保留全部。
pub fn parse_ip_addr(output: &str) -> Vec<NetInterface> {
    let mut result = Vec::new();
    let mut current: Option<(String, bool)> = None;
    for line in output.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        // 接口标题行：`N: name: <FLAGS> ...`（行首无缩进）
        if !line.starts_with(' ') && !line.starts_with('\t') {
            let mut parts = trimmed.splitn(3, ':');
            if let (Some(_idx), Some(name)) = (parts.next(), parts.next()) {
                let name = name.trim().split('@').next().unwrap_or("").to_string();
                let up = trimmed.contains("UP");
                if !name.is_empty() {
                    current = Some((name, up));
                }
            }
            continue;
        }
        // inet 行（缩进）
        if trimmed.starts_with("inet ") {
            if let Some((name, up)) = &current {
                let addr = trimmed
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if !addr.is_empty() {
                    result.push(NetInterface {
                        name: name.clone(),
                        ipv4: addr,
                        up: *up,
                    });
                }
            }
        }
    }
    result
}

/// 单接口流量（/proc/net/dev 解析产物，字节为设备启动以来累计值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetDevStats {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// 解析 `/proc/net/dev`。前两行为表头；数据行形态：
/// `  eth0: 6906204969 53961766    0    6 ... 4765348381 9670901 ...`
/// （第 1 列 rx_bytes，第 9 列 tx_bytes）。
pub fn parse_net_dev(output: &str) -> Vec<NetDevStats> {
    let mut result = Vec::new();
    for line in output.lines() {
        let line = line.trim().trim_end_matches('\r');
        let Some((name, rest)) = line.split_once(':') else { continue };
        let name = name.trim();
        if name.is_empty() || name.contains('|') || name.contains("face") {
            continue; // 表头
        }
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let (Ok(rx), Ok(tx)) = (cols[0].parse::<u64>(), cols[8].parse::<u64>()) else {
            continue;
        };
        result.push(NetDevStats { name: name.to_string(), rx_bytes: rx, tx_bytes: tx });
    }
    result
}

/// 进程条目（ps -A 解析产物；只取展示所需列）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEntry {
    pub user: String,
    pub pid: u32,
    pub ppid: u32,
    /// 虚拟内存 KB（VSZ）
    pub vsz_kb: u64,
    /// 常驻内存 KB（RSS）
    pub rss_kb: u64,
    pub name: String,
}

/// 解析 `ps -A` 输出。
///
/// 列格式：USER PID PPID VSZ RSS WCHAN ADDR S NAME（NAME 为最后一列，
/// 可含 ':' 子进程名；与 logcat 的 parse_ps_pids 同源采样）。
pub fn parse_ps(output: &str) -> Vec<ProcessEntry> {
    let mut result = Vec::new();
    for line in output.lines() {
        let line = line.trim_end_matches('\r');
        let mut cols = line.split_whitespace();
        let Some(user) = cols.next() else { continue };
        if user == "USER" {
            continue; // 表头
        }
        let Some(pid) = cols.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(ppid) = cols.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let vsz_kb = cols.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let rss_kb = cols.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let Some(name) = cols.last() else { continue };
        result.push(ProcessEntry {
            user: user.to_string(),
            pid,
            ppid,
            vsz_kb,
            rss_kb,
            name: name.to_string(),
        });
    }
    result
}

/// 解析 `/proc/uptime` 首列（开机秒数，浮点）。
pub fn parse_uptime_secs(output: &str) -> Option<f64> {
    output
        .lines()
        .next()?
        .trim()
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// CPU 累计 jiffies（/proc/stat 首行；单调递增，两次采样差分得占用率）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTicks {
    /// 全部模式累计（user+nice+system+idle+iowait+irq+softirq+steal）
    pub total: u64,
    /// 空闲累计（idle+iowait）
    pub idle: u64,
}

/// 解析 `/proc/stat` 首行 `cpu  user nice system idle iowait irq softirq steal ...`。
pub fn parse_proc_stat(output: &str) -> Option<CpuTicks> {
    let line = output.lines().next()?.trim_end_matches('\r');
    let mut cols = line.split_whitespace();
    if cols.next()? != "cpu" {
        return None;
    }
    let mut vals = [0u64; 8];
    for v in vals.iter_mut() {
        *v = cols.next()?.parse().ok()?;
    }
    // user nice system idle iowait irq softirq steal
    let idle = vals[3] + vals[4];
    let total = vals.iter().sum();
    Some(CpuTicks { total, idle })
}

/// 两次采样差分 → CPU 占用率百分比 0~100（采样间隔内非空闲 jiffies 占比）。
/// 前值不小于后值（计数器回绕/重启）时返回 None。
pub fn cpu_usage_percent(prev: CpuTicks, cur: CpuTicks) -> Option<f32> {
    let total_delta = cur.total.checked_sub(prev.total)?;
    let idle_delta = cur.idle.checked_sub(prev.idle)?;
    if total_delta == 0 {
        return None;
    }
    let busy = total_delta.saturating_sub(idle_delta);
    Some((busy as f32 / total_delta as f32 * 100.0).clamp(0.0, 100.0))
}

/// 内存占用率百分比（(total-available)/total；缺字段返回 None）。
pub fn memory_used_percent(mem: &MemoryInfo) -> Option<f32> {
    match (mem.total_kb, mem.available_kb) {
        (Some(total), Some(avail)) if total > 0 => {
            Some(((total - avail) as f32 / total as f32 * 100.0).clamp(0.0, 100.0))
        }
        _ => None,
    }
}

/// 开机时长友好格式化：X 天 X 小时 X 分（不足 1 分显示 X 秒）。
pub fn format_uptime(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let days = s / 86400;
    let hours = (s % 86400) / 3600;
    let mins = (s % 3600) / 60;
    if days > 0 {
        format!("{days} 天 {hours} 小时 {mins} 分")
    } else if hours > 0 {
        format!("{hours} 小时 {mins} 分")
    } else if mins > 0 {
        format!("{mins} 分")
    } else {
        format!("{s} 秒")
    }
}

/// 设备静态信息（getprop 等一次性采集，缓存不重复查询）。
/// 含浮点字段（刷新率）故只实现 PartialEq 不实现 Eq。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceStaticInfo {
    pub model: Option<String>,
    pub brand: Option<String>,
    pub manufacturer: Option<String>,
    pub android_version: Option<String>,
    pub sdk_version: Option<u32>,
    pub abi: Option<String>,
    pub build_id: Option<String>,
    pub build_fingerprint: Option<String>,
    pub serial_no: Option<String>,
    pub hardware: Option<String>,
    pub board_platform: Option<String>,
    /// CPU 核心数（/proc/cpuinfo processor 行数）
    pub cpu_cores: Option<u32>,
    /// CPU 最大频率 kHz（cpufreq sysfs；部分设备无权限为 None）
    pub cpu_max_freq_khz: Option<u64>,
    pub display: DisplayInfo,
}

/// 从 getprop 键值表提取静态信息字段。
pub fn static_info_from_props(
    props: &std::collections::HashMap<String, String>,
) -> DeviceStaticInfo {
    let get = |key: &str| props.get(key).filter(|v| !v.is_empty()).cloned();
    DeviceStaticInfo {
        model: get("ro.product.model"),
        brand: get("ro.product.brand"),
        manufacturer: get("ro.product.manufacturer"),
        android_version: get("ro.build.version.release"),
        sdk_version: get("ro.build.version.sdk").and_then(|v| v.parse().ok()),
        abi: get("ro.product.cpu.abi"),
        build_id: get("ro.build.display.id"),
        build_fingerprint: get("ro.build.fingerprint"),
        serial_no: get("ro.serialno"),
        hardware: get("ro.hardware"),
        board_platform: get("ro.board.platform"),
        cpu_cores: None,
        cpu_max_freq_khz: None,
        display: DisplayInfo::default(),
    }
}

/// 解析 `/proc/cpuinfo` 的 processor 行数（核心数）。
pub fn parse_cpu_cores(output: &str) -> Option<u32> {
    let count = output
        .lines()
        .filter(|line| {
            line.trim()
                .strip_prefix("processor")
                .map(|rest| rest.trim_start().starts_with(':'))
                .unwrap_or(false)
        })
        .count();
    if count > 0 { Some(count as u32) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 电池信息解析() {
        let output = "Current Battery Service state:\n  AC powered: true\n  USB powered: true\n  Wireless powered: false\n  Max charging current: 0\n  Max charging voltage: 0\n  Charge counter: -1000\n  status: 3\n  health: 2\n  present: true\n  level: 50\n  scale: 100\n  voltage: 3\n  temperature: 26\n  technology: Li-ion\n";
        let info = parse_battery(output);
        assert_eq!(info.level, Some(50));
        assert_eq!(info.status, Some(BatteryStatus::Discharging));
        assert_eq!(info.health.as_deref(), Some("良好"));
        assert_eq!(info.temperature_c, Some(26.0));
        assert_eq!(info.voltage_v, Some(3.0));
        assert_eq!(info.technology.as_deref(), Some("Li-ion"));
        assert!(info.ac_powered && info.usb_powered && !info.wireless_powered);
        assert!(info.present);
    }

    #[test]
    fn 电池温度电压量纲换算() {
        // 常见手机形态：temperature 260（0.1°C）、voltage 4200（mV）
        let output = "  temperature: 260\n  voltage: 4200\n  status: 2\n  health: 3\n";
        let info = parse_battery(output);
        assert_eq!(info.temperature_c, Some(26.0));
        assert_eq!(info.voltage_v, Some(4.2));
        assert_eq!(info.status, Some(BatteryStatus::Charging));
        assert_eq!(info.health.as_deref(), Some("过热"));
    }

    #[test]
    fn 内存信息解析() {
        let output = "MemTotal:        2012508 kB\nMemFree:          184952 kB\nMemAvailable:     888248 kB\nBuffers:          123456 kB\n";
        let info = parse_meminfo(output);
        assert_eq!(info.total_kb, Some(2012508));
        assert_eq!(info.free_kb, Some(184952));
        assert_eq!(info.available_kb, Some(888248));
    }

    #[test]
    fn 存储容量解析() {
        let cap = parse_stat_f("4096 786420 685721 665050\n").unwrap();
        assert_eq!(cap.block_size, 4096);
        assert_eq!(cap.total_bytes(), 4096 * 786420);
        assert_eq!(cap.avail_bytes(), 4096 * 665050);
        let pct = cap.used_percent().unwrap();
        // used = (786420-665050)/786420 ≈ 15.4%
        assert!((pct - 15.4).abs() < 0.2, "used_percent={pct}");
        // 非法输出
        assert!(parse_stat_f("garbage").is_none());
        assert!(parse_stat_f("").is_none());
    }

    #[test]
    fn df分区表解析与过滤() {
        // 真机采样（rk3568/Android 11 形态，含只读系统分区与 tmpfs 应被过滤）
        let output = "Filesystem            1K-blocks    Used Available Use% Mounted on\n\
tmpfs                   1000688       0   1000688   0% /dev\n\
/dev/block/dm-0          999652  996624         0 100% /\n\
/dev/block/dm-2          234632  233920         0 100% /vendor\n\
/dev/block/mmcblk2p10    364504     444    352264   1% /cache\n\
/dev/block/dm-5        10594304 2412864   8050368  24% /data\n\
tmpfs                   1000688       0   1000688   0% /data_mirror\n\
/dev/fuse              10594304 2412864   8050368  24% /storage/emulated\n";
        let entries = parse_df(output);
        // /cache、/data 保留；tmpfs//、/vendor、/data_mirror 过滤；
        // /storage/emulated 与 /data 同容量三元组 → 去重（返工 G7）
        let mounts: Vec<&str> = entries.iter().map(|e| e.mount.as_str()).collect();
        assert_eq!(mounts, vec!["/cache", "/data"]);
        let data = entries.iter().find(|e| e.mount == "/data").unwrap();
        assert_eq!(data.filesystem, "/dev/block/dm-5");
        assert_eq!(data.total_kb, 10594304);
        assert_eq!(data.used_kb, 2412864);
        assert_eq!(data.avail_kb, 8050368);
        assert_eq!(data.used_percent, 24);
    }

    #[test]
    fn df同存储多挂载点去重() {
        // /sdcard → /storage/emulated → /data 三者同一物理存储，容量三元组一致，
        // 只保留首个（df 输出顺序中 /data 块设备行最先）
        let output = "Filesystem            1K-blocks    Used Available Use% Mounted on\n\
/dev/block/dm-5        10594304 2412864   8050368  24% /data\n\
/dev/fuse              10594304 2412864   8050368  24% /storage/emulated\n\
/dev/fuse              10594304 2412864   8050368  24% /sdcard\n";
        let entries = parse_df(output);
        assert_eq!(entries.len(), 1, "同容量多挂载点应去重为一条");
        assert_eq!(entries[0].mount, "/data");
        // 内部存储总量取 /data
        let (total, used, avail) = internal_storage(&entries).unwrap();
        assert_eq!((total, used, avail), (10594304, 2412864, 8050368));
    }

    #[test]
    fn 内部存储总量无data时取最大分区() {
        let output = "Filesystem            1K-blocks    Used Available Use% Mounted on\n\
/dev/block/mmcblk2p10    364504     444    352264   1% /cache\n\
/dev/block/sda1        30000000 5000000  25000000  17% /mnt/expand/abcd/data\n";
        let entries = parse_df(output);
        let (total, _, _) = internal_storage(&entries).unwrap();
        assert_eq!(total, 30000000, "无 /data 时取容量最大分区");
    }

    #[test]
    fn df挂载点子路径匹配() {
        // /mnt/expand/<uuid>/data 形态（外置存储扩容卷）应命中 /mnt/expand 白名单
        let output = "Filesystem            1K-blocks    Used Available Use% Mounted on\n\
/dev/block/vold/public:17  31457280 8000000  23457280  25% /mnt/expand/abcd-1234/data\n";
        let entries = parse_df(output);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].mount, "/mnt/expand/abcd-1234/data");
    }

    #[test]
    fn 分辨率与密度解析() {
        assert_eq!(parse_wm_size("Physical size: 1920x1080\n"), Some((1920, 1080)));
        assert_eq!(
            parse_wm_size("Override size: 1280x720\nPhysical size: 1920x1080\n"),
            Some((1920, 1080))
        );
        let (p, o) = parse_wm_density("Physical density: 320\nOverride density: 220\n");
        assert_eq!(p, Some(320));
        assert_eq!(o, Some(220));
        let (p, o) = parse_wm_density("Physical density: 160\n");
        assert_eq!(p, Some(160));
        assert_eq!(o, None);
    }

    #[test]
    fn 刷新率解析双形态() {
        // A13 形态：Hz
        assert_eq!(
            parse_refresh_rate("  refresh-rate              : 60.00 Hz\n"),
            Some(60.0)
        );
        // A11 形态：fps
        assert_eq!(
            parse_refresh_rate("  refresh-rate              : 57.000002 fps\n"),
            Some(57.000002)
        );
        // Refresh Rate Map 备选形态
        assert_eq!(
            parse_refresh_rate("      {id=0, hwcId=0, resolution=1920x1080, refreshRate=60.00 Hz, dpi=320.00x320.00}\n"),
            Some(60.0)
        );
        assert_eq!(parse_refresh_rate("no rate here"), None);
    }

    #[test]
    fn 网络接口解析() {
        let output = "1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 qdisc noqueue state UNKNOWN group default qlen 1000\n    inet 127.0.0.1/8 scope host lo\n3: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc mq state UP group default qlen 1000\n    inet 172.16.14.7/24 brd 172.16.14.255 scope global eth0\n9: wlan0: <BROADCAST,MULTICAST> mtu 1500 state DOWN\n";
        let list = parse_ip_addr(output);
        assert_eq!(list.len(), 2); // wlan0 无 inet 不产出
        assert_eq!(list[0].name, "lo");
        assert_eq!(list[0].ipv4, "127.0.0.1");
        assert!(list[0].up);
        assert_eq!(list[1].name, "eth0");
        assert_eq!(list[1].ipv4, "172.16.14.7");
        assert!(list[1].up);
    }

    #[test]
    fn 网络流量解析() {
        let output = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo:   15744     218    0    0    0     0          0         0    15744     218    0    0    0     0       0          0\n  eth0: 6906204969 53961766    0    6    0     0          0         0 4765348381 9670901    0    0    0     0       0          0\n";
        let stats = parse_net_dev(output);
        assert_eq!(stats.len(), 2);
        assert_eq!(stats[0].name, "lo");
        assert_eq!(stats[0].rx_bytes, 15744);
        assert_eq!(stats[1].name, "eth0");
        assert_eq!(stats[1].rx_bytes, 6906204969);
        assert_eq!(stats[1].tx_bytes, 4765348381);
    }

    #[test]
    fn 进程表解析() {
        let output = "USER           PID  PPID     VSZ    RSS WCHAN            ADDR S NAME\nroot             1     0 10895612  5512 do_epoll_wait       0 S init\nu0_a123       875   620 14000000 120000 ep_poll         0 S com.android.settings\nshell        2345  2340   12345   4567 0                 0 R ps -A\n";
        let procs = parse_ps(output);
        assert_eq!(procs.len(), 3);
        assert_eq!(procs[0].pid, 1);
        assert_eq!(procs[0].name, "init");
        assert_eq!(procs[1].user, "u0_a123");
        assert_eq!(procs[1].rss_kb, 120000);
        // NAME 含空格时取最后一段（ps 形态 NAME 即最后一列）
        assert_eq!(procs[2].name, "-A");
    }

    #[test]
    fn 开机时长解析与格式化() {
        assert_eq!(parse_uptime_secs("872554.09 3047146.75\n"), Some(872554.09));
        assert_eq!(format_uptime(872554.0), "10 天 2 小时 22 分");
        assert_eq!(format_uptime(3661.0), "1 小时 1 分");
        assert_eq!(format_uptime(125.0), "2 分");
        assert_eq!(format_uptime(42.0), "42 秒");
    }

    #[test]
    fn cpu占用率差分() {
        // 真机采样形态：cpu  user nice system idle iowait irq softirq steal 0 0
        let prev = parse_proc_stat("cpu  359249 17577 162306 5845766 3462 103364 62329 0 0 0\n").unwrap();
        let cur = parse_proc_stat("cpu  359262 17577 162318 5846236 3462 103372 62333 0 0 0\n").unwrap();
        // total Δ=507，idle Δ=470（5846236-5845766），busy Δ=37 → ≈7.3%
        let usage = cpu_usage_percent(prev, cur).unwrap();
        assert!((usage - 7.3).abs() < 0.5, "usage={usage}");
        // 全空闲：Δtotal=100 Δidle=100 → 0%
        let a = CpuTicks { total: 1000, idle: 900 };
        let b = CpuTicks { total: 1100, idle: 1000 };
        assert_eq!(cpu_usage_percent(a, b), Some(0.0));
        // 全忙：Δidle=0 → 100%
        let c = CpuTicks { total: 1200, idle: 1000 };
        assert_eq!(cpu_usage_percent(b, c), Some(100.0));
        // 计数器回绕（后值更小）→ None
        assert_eq!(cpu_usage_percent(c, a), None);
    }

    #[test]
    fn 内存占用率() {
        let mem = MemoryInfo {
            total_kb: Some(2012508),
            free_kb: Some(184952),
            available_kb: Some(888248),
        };
        let pct = memory_used_percent(&mem).unwrap();
        // (2012508-888248)/2012508 ≈ 55.9%
        assert!((pct - 55.9).abs() < 0.2, "pct={pct}");
        assert_eq!(memory_used_percent(&MemoryInfo::default()), None);
    }

    #[test]
    fn 磁盘扇区解析只取整盘() {
        // 真机采样：mmcblk2 整盘 + 分区 + dm-（应跳过）+ loop（应跳过）
        let output = "\
   7       0 loop0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n\
 179       0 mmcblk2 34548 46929 2924882 73512 318049 3891 5150264 659352 0 182400 273684 42358 0 6848912 187088\n\
 179       1 mmcblk2p1 10 20 30 40 50 60 70 80 90 100 110 120 130 140 150\n\
 253       0 dm-0 8301 0 1512458 23048 0 0 0 0 0 7554 23094 0 0 0 0\n";
        let d = parse_diskstats(output);
        // 只取 mmcblk2 整盘：sectors_read=2924882（第6列），sectors_written=5150264（第10列）
        assert_eq!(d.read, 2924882);
        assert_eq!(d.written, 5150264);
    }

    #[test]
    fn 磁盘整盘判定() {
        assert!(super::is_whole_disk("mmcblk2"));
        assert!(!super::is_whole_disk("mmcblk2p1"));
        assert!(super::is_whole_disk("sda"));
        assert!(!super::is_whole_disk("sda1"));
        assert!(super::is_whole_disk("nvme0n1"));
        assert!(!super::is_whole_disk("nvme0n1p1"));
        // dm-/loop/ram 虚拟或覆盖设备跳过（避免重复计数）
        assert!(!super::is_whole_disk("dm-0"));
        assert!(!super::is_whole_disk("loop0"));
    }

    #[test]
    fn cpu核心数解析() {
        let output = "processor\t: 0\nBogoMIPS : 48.00\nprocessor\t: 1\nprocessor\t: 2\nprocessor\t: 3\n\nHardware : rk30board\n";
        assert_eq!(parse_cpu_cores(output), Some(4));
        assert_eq!(parse_cpu_cores("Hardware : rk30board"), None);
    }

    #[test]
    fn 静态信息提取() {
        let mut props = std::collections::HashMap::new();
        props.insert("ro.product.model".to_string(), "RK3562-ANDROID13-15".to_string());
        props.insert("ro.build.version.release".to_string(), "13".to_string());
        props.insert("ro.build.version.sdk".to_string(), "33".to_string());
        props.insert("ro.product.cpu.abi".to_string(), "arm64-v8a".to_string());
        props.insert("ro.board.platform".to_string(), "rk3562".to_string());
        props.insert("ro.empty.prop".to_string(), "".to_string());
        let info = static_info_from_props(&props);
        assert_eq!(info.model.as_deref(), Some("RK3562-ANDROID13-15"));
        assert_eq!(info.android_version.as_deref(), Some("13"));
        assert_eq!(info.sdk_version, Some(33));
        assert_eq!(info.abi.as_deref(), Some("arm64-v8a"));
        assert_eq!(info.board_platform.as_deref(), Some("rk3562"));
        // 空值归一为 None
        assert!(info.build_fingerprint.is_none());
    }
}
