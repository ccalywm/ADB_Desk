// DeviceInfoService：设备信息采集服务（第六阶段）。
//
// 职责（约束 3.1-5：所有 ADB 操作统一经服务封装，UI 不直接执行命令）：
// - 静态信息采集：getprop 全表 + /proc/cpuinfo + cpufreq + wm size/density +
//   SurfaceFlinger 刷新率——进入页面采集一次并缓存在页面实体中，不重复查询；
// - 动态信息采集：/proc/meminfo + stat -f /data + dumpsys battery +
//   ip -4 addr + /proc/net/dev + /proc/uptime + ps -A——手动刷新或按用户
//   配置的监控间隔刷新；
// - 采集频率纪律（约束 3.4-6 / 计划"禁止频繁 dumpsys"）：动态刷新间隔
//   由服务层钳制最小 5 秒（dumpsys battery 单次开销毫秒级但属重量命令，
//   下限保护防误配置）；页面离开即停止自动刷新（Root set_module 负责）。
//
// 全部为一次性命令，无长驻进程（约束 3.4-6）。

use std::time::Duration;

use thiserror::Error;

use crate::domain::device_info::{
    parse_battery, parse_cpu_cores, parse_df, parse_diskstats, parse_ip_addr, parse_meminfo,
    parse_net_dev, parse_proc_stat, parse_ps, parse_refresh_rate, parse_stat_f,
    parse_uptime_secs, parse_wm_density, parse_wm_size, static_info_from_props, BatteryInfo,
    CpuTicks, DeviceStaticInfo, DfEntry, DiskSectors, DisplayInfo, FsCapacity, MemoryInfo,
    NetDevStats, NetInterface, ProcessEntry,
};
use crate::services::adb::{AdbError, AdbService};

/// 采集错误。Display 为中文提示，原始 ADB 错误保留（约束 3.3-5）。
#[derive(Debug, Error)]
pub enum DeviceInfoError {
    #[error("{0}")]
    Adb(#[from] AdbError),
    #[error("{explain}（ADB 原始输出：{raw}）")]
    CommandFailed { explain: String, raw: String },
}

/// 查询类命令超时。
const QUERY_TIMEOUT: Duration = Duration::from_secs(20);
/// 自动刷新间隔下限（秒；返工 G5：用户明确要求 1 秒档监控）。
pub const MIN_AUTO_REFRESH_SECS: u32 = 1;

/// 动态信息快照（一次刷新的聚合产物；单项失败不阻塞其余项——
/// 工控板/定制 ROM 上部分命令可能不可用，字段保持 None 展示为"不可用"）。
#[derive(Debug, Clone, Default)]
pub struct DynamicInfo {
    pub memory: MemoryInfo,
    /// /data 分区容量（stat -f；用于内存卡片旁的快速总览）
    pub data_fs: Option<FsCapacity>,
    /// 全部用户相关分区（df -k 白名单过滤；返工 F2：存储不再只看 /data）
    pub df_entries: Vec<DfEntry>,
    pub battery: Option<BatteryInfo>,
    /// IPv4 接口列表（已过滤 lo）
    pub interfaces: Vec<NetInterface>,
    /// 各接口累计流量（已过滤 lo）
    pub net_stats: Vec<NetDevStats>,
    /// 开机时长（秒）
    pub uptime_secs: Option<f64>,
    /// 进程列表（ps -A）
    pub processes: Vec<ProcessEntry>,
    /// CPU 累计 jiffies 快照（/proc/stat 首行；返工 G6：
    /// 页面用相邻两次快照差分计算占用率并推入历史环形缓冲）
    pub cpu_ticks: Option<CpuTicks>,
    /// 磁盘累计读写扇区（/proc/diskstats；返工 P4：两次采样差分得实时吞吐）
    pub disk_sectors: Option<DiskSectors>,
    /// 单项采集失败的中文说明（展示在对应卡片，不影响其余）
    pub partial_errors: Vec<String>,
}

/// 设备信息采集服务。无状态可 Clone（同 ApkManagerService 形态）。
#[derive(Clone)]
pub struct DeviceInfoService {
    adb: AdbService,
}

impl DeviceInfoService {
    pub fn new(adb: AdbService) -> Self {
        Self { adb }
    }

    /// 执行单条设备端 shell 命令，返回 stdout。
    /// 命令为服务内部固定字符串（无用户输入拼接，约束 3.5-1）。
    async fn shell(&self, serial: &str, command: &str) -> Result<String, AdbError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", command], QUERY_TIMEOUT)
            .await?;
        Ok(output.stdout)
    }

    /// 采集现场包用设备信息文本（固定命令逐项执行，单项失败保留中文说明，
    /// 不因某一项失败中断整个现场包；D-069）。
    pub async fn collect_report_text(&self, serial: &str) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut out = format!(
            "设备信息（序列号：{serial}）\n采集时间：{}\n\n",
            crate::domain::file::format_unix_time(now)
        );
        let sections: [(&str, &str); 9] = [
            ("系统属性（getprop）", "getprop"),
            ("屏幕尺寸（wm size）", "wm size"),
            ("屏幕密度（wm density）", "wm density"),
            ("CPU 信息（/proc/cpuinfo）", "cat /proc/cpuinfo"),
            ("内存信息（/proc/meminfo）", "cat /proc/meminfo"),
            ("分区容量（df -k）", "df -k"),
            ("电池状态（dumpsys battery）", "dumpsys battery"),
            ("网络接口（ip -4 addr show）", "ip -4 addr show"),
            ("开机时长（/proc/uptime）", "cat /proc/uptime"),
        ];
        for (title, command) in sections {
            out.push_str("========== ");
            out.push_str(title);
            out.push_str(" ==========\n");
            match self.shell(serial, command).await {
                Ok(text) => out.push_str(text.trim_end()),
                Err(err) => {
                    out.push_str(&format!("读取失败：{err}"));
                }
            }
            out.push_str("\n\n");
        }
        out
    }

    /// 采集静态信息（进入页面/切设备时调用一次；页面缓存）。
    ///
    /// 并行发起 getprop 与其余查询（gpui 后台执行器上 join），
    /// 单项失败降级为 None（如 cpufreq 无权限）。
    pub async fn collect_static(
        &self,
        serial: &str,
    ) -> Result<DeviceStaticInfo, DeviceInfoError> {
        let props = self.adb.getprops(serial).await?;
        let mut info = static_info_from_props(&props);

        // CPU 核数（/proc/cpuinfo）
        if let Ok(out) = self.shell(serial, "cat /proc/cpuinfo").await {
            info.cpu_cores = parse_cpu_cores(&out);
        }
        // CPU 最大频率（无权限/无节点时静默跳过）
        if let Ok(out) = self
            .shell(
                serial,
                "cat /sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq 2>/dev/null",
            )
            .await
        {
            info.cpu_max_freq_khz = out.trim().parse().ok();
        }

        // 屏幕：wm size / wm density（轻量命令）
        let mut display = DisplayInfo::default();
        if let Ok(out) = self.shell(serial, "wm size").await {
            display.physical_size = parse_wm_size(&out);
        }
        if let Ok(out) = self.shell(serial, "wm density").await {
            let (p, o) = parse_wm_density(&out);
            display.physical_density = p;
            display.override_density = o;
        }
        // 刷新率：dumpsys SurfaceFlinger 输出很大，grep 过滤后只回传关键行
        // （设备端 grep 可用；输出体积从数百 KB 降到一行）
        if let Ok(out) = self
            .shell(serial, "dumpsys SurfaceFlinger | grep -i 'refresh-rate\\|refreshRate='")
            .await
        {
            display.refresh_rate_hz = parse_refresh_rate(&out);
        }
        info.display = display;
        Ok(info)
    }

    /// 采集动态信息（手动刷新/自动刷新调用；单项失败记录到 partial_errors）。
    pub async fn collect_dynamic(
        &self,
        serial: &str,
    ) -> Result<DynamicInfo, DeviceInfoError> {
        let mut info = DynamicInfo::default();

        // 内存
        match self.shell(serial, "cat /proc/meminfo").await {
            Ok(out) => info.memory = parse_meminfo(&out),
            Err(err) => info.partial_errors.push(format!("内存信息读取失败：{err}")),
        }
        // /data 分区容量（stat -f 格式化输出，A11/A13 实测一致）
        match self.shell(serial, "stat -f -c '%S %b %f %a' /data").await {
            Ok(out) => match parse_stat_f(&out) {
                Some(cap) => info.data_fs = Some(cap),
                None => info.partial_errors.push("存储信息解析失败（stat -f 输出异常）".to_string()),
            },
            Err(err) => info.partial_errors.push(format!("存储信息读取失败：{err}")),
        }
        // 全部分区容量（df -k；返工 F2：存储不只看 /data，白名单过滤用户相关分区）
        match self.shell(serial, "df -k").await {
            Ok(out) => info.df_entries = parse_df(&out),
            Err(err) => info.partial_errors.push(format!("分区信息读取失败：{err}")),
        }
        // 电池（无电池工控板也有输出：present false / 字段缺省）
        match self.shell(serial, "dumpsys battery").await {
            Ok(out) => {
                let battery = parse_battery(&out);
                // present 且 level 存在才视为有效电池信息
                if battery.present || battery.level.is_some() {
                    info.battery = Some(battery);
                }
            }
            Err(err) => info.partial_errors.push(format!("电池信息读取失败：{err}")),
        }
        // 网络接口与 IP（过滤 lo 回环）
        match self.shell(serial, "ip -4 addr show").await {
            Ok(out) => {
                info.interfaces = parse_ip_addr(&out)
                    .into_iter()
                    .filter(|i| i.name != "lo")
                    .collect();
            }
            Err(err) => info.partial_errors.push(format!("网络接口读取失败：{err}")),
        }
        // 各接口累计流量（过滤 lo）
        match self.shell(serial, "cat /proc/net/dev").await {
            Ok(out) => {
                info.net_stats = parse_net_dev(&out)
                    .into_iter()
                    .filter(|s| s.name != "lo")
                    .collect();
            }
            Err(err) => info.partial_errors.push(format!("网络流量读取失败：{err}")),
        }
        // 开机时长
        match self.shell(serial, "cat /proc/uptime").await {
            Ok(out) => info.uptime_secs = parse_uptime_secs(&out),
            Err(err) => info.partial_errors.push(format!("开机时长读取失败：{err}")),
        }
        // CPU 累计 jiffies（返工 G6：监控图表数据源；只取首行，开销微秒级）
        match self.shell(serial, "head -1 /proc/stat").await {
            Ok(out) => info.cpu_ticks = parse_proc_stat(&out),
            Err(err) => info.partial_errors.push(format!("CPU 采样读取失败：{err}")),
        }
        // 磁盘累计扇区（返工 P4：磁盘栏实时吞吐；失败不阻塞，UI 显示 0 占位）
        match self.shell(serial, "cat /proc/diskstats").await {
            Ok(out) => info.disk_sectors = Some(parse_diskstats(&out)),
            Err(err) => info.partial_errors.push(format!("磁盘吞吐读取失败：{err}")),
        }
        // 进程列表
        match self.shell(serial, "ps -A").await {
            Ok(out) => info.processes = parse_ps(&out),
            Err(err) => info.partial_errors.push(format!("进程列表读取失败：{err}")),
        }
        Ok(info)
    }

    /// 终止单个进程（进程列表「结束进程」入口）。
    /// 危险操作：调用前 UI 必须已二次确认（约束 3.5-2）。
    ///
    /// 返工 F1（用户真机报错 "kill: Operation not permitted"）：
    /// shell 用户（uid=2000）只能 kill 同 uid 进程，应用进程属各自 app uid
    /// 必然失败。改为两段式——应用进程走 `am force-stop <包名>`（ActivityManager
    /// 有权停任意应用，真机 A11/A13 实测成功）；非应用进程（进程名无点号，
    /// 如 init/内核线程）尝试 `kill <pid>`，权限不足时返回中文解释
    /// （root 设备可经终端页 su 手动处理，信息页不自动提权——D-016 边界）。
    pub async fn kill_process(
        &self,
        serial: &str,
        pid: u32,
        process_name: &str,
    ) -> Result<(), DeviceInfoError> {
        // 进程名形如 com.foo.bar / com.foo:push → 取包名段走 am force-stop
        let looks_like_app = process_name.contains('.');
        if looks_like_app {
            let package = process_name.split(':').next().unwrap_or(process_name);
            let command = format!(
                "am force-stop {}",
                crate::infra::process::quote_device_arg(package)
            );
            let output = self
                .adb
                .run_with(Some(serial), &["shell", &command], QUERY_TIMEOUT)
                .await?;
            let combined = format!("{}{}", output.stdout, output.stderr);
            if !combined.trim().is_empty() {
                return Err(DeviceInfoError::CommandFailed {
                    explain: format!("强制停止 {package} 失败"),
                    raw: combined.trim().to_string(),
                });
            }
            return Ok(());
        }

        // 非应用进程：普通 kill（同 uid 才会成功；失败给出可理解的中文解释）
        let command = format!("kill {pid}");
        let result = self
            .adb
            .run_with(Some(serial), &["shell", &command], QUERY_TIMEOUT)
            .await;
        match result {
            Ok(output) => {
                let combined = format!("{}{}", output.stdout, output.stderr);
                if !combined.trim().is_empty() {
                    Err(DeviceInfoError::CommandFailed {
                        explain: format!("结束进程 {pid}（{process_name}）失败"),
                        raw: combined.trim().to_string(),
                    })
                } else {
                    Ok(())
                }
            }
            Err(err) => {
                let raw = err.to_string();
                let explain = if raw.contains("not permitted") || raw.contains("Permission") {
                    format!(
                        "结束进程 {pid}（{process_name}）失败：该进程属于系统/其他用户，\
adb shell 权限不足（应用进程请在「应用管理」页强制停止）"
                    )
                } else if raw.contains("No such process") {
                    format!("进程 {pid}（{process_name}）已不存在（可能刚刚退出）")
                } else {
                    format!("结束进程 {pid}（{process_name}）失败")
                };
                Err(DeviceInfoError::CommandFailed { explain, raw })
            }
        }
    }
}
