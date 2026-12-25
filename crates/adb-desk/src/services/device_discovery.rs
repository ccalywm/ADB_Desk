// DeviceDiscoveryService：设备发现与 UDP 救援服务（第十三阶段 N1/N2，D-042/D-043/D-048/D-049）。
//
// 职责：
// - 绑定本地 UDP 16666 与 26666（普通系统 16666 / 养老系统 26666，用户
//   2026-12-25 提供；与设备端同端口收发，N1 实证设备响应发往
//   255.255.255.255:16666）；
// - 向两个端口的广播/单播目标发送 FIND_DEVICE 发现包（默认受限广播
//   255.255.255.255:16666 与 :26666；N1 实证子网定向广播 172.16.14.255
//   无响应，必须用受限广播；已知 IP 时优先单播最干净）；
// - 在收集窗口内同时从两个端口接收并解析响应：只收 `CMD: MedicalClient`
//   （过滤自身回环）、ACTIONCODE 必须是 MedicalRequestNet，按 MAC 去重；
//   记录收到响应的监听端口为设备的 `protocol_port`；
// - N2：向指定设备按其 `protocol_port` 单播下发 OPEN_ADB（显式携带目标
//   MAC）并在同端口等待回执（ACTIONCODE=MedicalRequestOpenAdb +
//   CMD=MedicalClient）；重试 3 次，单次等待 1.5 秒，重试间隔 ≥2 秒（设备端
//   畸形包 NPE 重启监听线程约有 2 秒空窗，撞空窗会误判失败）；返回回执/
//   超时/取消状态，后续 `adb connect` 由 UI 层经 AdbService 执行；
// - 支持取消（软取消：取消标志置位后停止收集/等待，最多约 200ms 内结束）。
//
// 约束：
// - 零新增依赖：仅用 std::net::UdpSocket（D-042）；
// - 阻塞 socket 操作放后台执行器（D-031 同先例），不阻塞 UI 主线程；
// - 硬性安全规则：任何写报文必须显式携带目标 MAC，MAC 为空直接拒绝
//   （本服务在触碰 socket 前拒绝构造），绝不发送空 MAC 报文（D-043）；
// - 套接字按端口首次绑定时缓存（0.0.0.0:16666 与 0.0.0.0:26666），之后
//   **跨轮次复用**（用户反馈连续点击两次「开始发现」时每轮重新 bind 会报
//   Address already in use；复用同一 socket 后重复点击/取消后再点都能正常
//   发起新一轮）。空闲期间积压的旧报文在每轮发送前清空（drain_pending），
//   避免陈旧设备混入；
// - 发现与打开 ADB 共用 UDP 套接字，UI 层保证二者互斥（发现中禁用打开
//   ADB，打开 ADB 中禁用发现），避免互相抢读报文；
// - 所有下发由用户显式点击 + 二次确认触发，不自动/静默发送（合规约束）。

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::BackgroundExecutor;

use crate::domain::udp_rescue::{
    build_find_device_packet, build_open_adb_packet, is_open_adb_receipt, parse_device_response,
    upsert_device, DiscoveredDevice, UDP_PORTS,
};

/// 默认发现收集窗口：广播发出后等待设备响应的时间。
/// N1 真机响应为毫秒级；2.5 秒覆盖多设备应答与偶发丢包，又不会让用户久等。
pub const DEFAULT_COLLECT_WINDOW: Duration = Duration::from_millis(2500);

/// N2：OPEN_ADB 单次发送后等待回执的时长（文档建议 1~2 秒）。
pub const OPEN_ADB_ATTEMPT_WAIT: Duration = Duration::from_millis(1500);

/// N2：OPEN_ADB 重试间隔下限（文档硬性要求 ≥2 秒：设备端畸形包会 NPE
/// 重启监听线程，约有 2 秒空窗，撞空窗会误判失败）。
pub const OPEN_ADB_RETRY_INTERVAL: Duration = Duration::from_millis(2000);

/// N2：OPEN_ADB 最大尝试次数（首试 + 2 次重试，共 3 次）。
pub const OPEN_ADB_MAX_ATTEMPTS: u32 = 3;

/// 批量串行下发相邻两台设备之间的最小间隔（文档建议 ≥300ms，避免瞬时灌包）。
pub const BATCH_DEVICE_INTERVAL: Duration = Duration::from_millis(300);

/// 单次 recv 读超时（短超时保证取消标志与截止时间检查及时响应）。
const READ_TIMEOUT: Duration = Duration::from_millis(100);

/// 响应接收缓冲区（真机响应 383 字节；8192 留足余量）。
const RECV_BUF_LEN: usize = 8192;

/// 设备发现/救援错误。Display 为中文提示并保留系统原始错误（约束 3.3-5）。
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    /// 绑定本地 UDP 端口失败（端口被占用等）
    #[error(
        "绑定本地 UDP 端口 {port} 失败：{message}（可能已有另一个 ADB_Desk 实例正在发现设备，或其它程序占用了 {port} 端口；若是上次异常退出残留的套接字，重启系统后可释放）"
    )]
    Bind { port: u16, message: String },
    /// 发送 UDP 报文失败
    #[error("发送 UDP 报文失败：{message}")]
    Send { message: String },
    /// 接收 UDP 报文失败
    #[error("接收设备响应失败：{message}")]
    Receive { message: String },
    /// 目标 MAC 为空（硬性安全规则：写操作必须显式携带目标 MAC，绝不发送空 MAC 报文）
    #[error("目标 MAC 为空，已拒绝发送：写操作必须显式携带目标设备 MAC，绝不发送空 MAC 报文")]
    EmptyMac,
    /// 目标设备 IP 无效（无法解析为 IPv4）
    #[error("目标设备 IP 无效：{0}（应为 IPv4，如 172.16.14.9）")]
    InvalidIp(String),
}

/// 单台设备 OPEN_ADB 下发的执行结果（不含 adb connect，连接由 UI 调 AdbService）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAdbStatus {
    /// 收到设备回执：ACTIONCODE=MedicalRequestOpenAdb 且 CMD=MedicalClient
    Receipt,
    /// 达到最大尝试次数仍未收到回执（超时无响应）
    Timeout,
    /// 用户取消 / 离开页面中止
    Cancelled,
}

/// 设备发现服务（Clone 共享按端口复用的 UDP 套接字；首次发现时绑定
/// 0.0.0.0:16666 与 0.0.0.0:26666，之后跨轮次复用）。
#[derive(Clone, Default)]
pub struct DeviceDiscoveryService {
    /// 按协议端口复用的 UDP 套接字（16666 普通系统 / 26666 养老系统）。
    /// 首次发现时创建，之后跨轮次复用，避免每轮重新 bind 在端口释放延迟
    /// 或残留占用时直接报端口被占用。
    sockets: Arc<Mutex<HashMap<u16, Arc<UdpSocket>>>>,
}

/// 发现端点（单端口）：协议端口 + 该端口的桌面监听/发送 socket + 该端口
/// 要发送的目标列表。拆出便于单测注入本地回环 socket 与自定义目标。
struct DiscoveryEndpoint<'a> {
    port: u16,
    socket: &'a UdpSocket,
    targets: Vec<SocketAddr>,
}

impl DeviceDiscoveryService {
    pub fn new() -> Self {
        Self::default()
    }

    /// 单端口受限广播目标：`255.255.255.255:<port>`。
    /// （N1 实证：子网定向广播 172.16.14.255 无任何响应，必须用受限广播）
    pub fn broadcast_target(port: u16) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port))
    }

    /// 全部协议端口的受限广播目标（16666 普通系统 + 26666 养老系统）。
    pub fn broadcast_targets() -> Vec<SocketAddr> {
        UDP_PORTS.iter().map(|port| Self::broadcast_target(*port)).collect()
    }

    /// 单端口单播目标：`ip:<port>`（已知 IP 时优先单播，最干净）。
    pub fn unicast_target(ip: Ipv4Addr, port: u16) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(ip, port))
    }

    /// 全部协议端口的单播目标（16666 普通系统 + 26666 养老系统）。
    pub fn unicast_targets(ip: Ipv4Addr) -> Vec<SocketAddr> {
        UDP_PORTS.iter().map(|port| Self::unicast_target(ip, *port)).collect()
    }

    /// 取指定端口复用的 UDP 套接字：已创建直接复用；未创建则绑定
    /// 0.0.0.0:<port>（设备响应发往 255.255.255.255:<port>，本 socket 接收）。
    /// 绑定失败不缓存失败态，下次点击可重试。
    fn shared_socket(&self, port: u16) -> Result<Arc<UdpSocket>, DiscoveryError> {
        let mut guard = self
            .sockets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(socket) = guard.get(&port) {
            return Ok(socket.clone());
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|err| {
            DiscoveryError::Bind {
                port,
                message: err.to_string(),
            }
        })?;
        socket
            .set_broadcast(true)
            .map_err(|err| DiscoveryError::Send {
                message: err.to_string(),
            })?;
        socket
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|err| DiscoveryError::Receive {
                message: err.to_string(),
            })?;
        let socket = Arc::new(socket);
        guard.insert(port, socket.clone());
        tracing::info!("设备发现：已绑定本地 UDP 端口 {port} 并缓存复用");
        Ok(socket)
    }

    /// 异步执行一次发现（阻塞 socket 操作放后台执行器，不阻塞 UI 主线程）。
    /// 调用方通过 `cancel` 标志软取消：置位后最多两个读超时（约 200ms）内
    /// 结束，返回已收集到的设备。套接字跨轮次复用，重复点击不会再次 bind。
    pub async fn discover(
        &self,
        executor: &BackgroundExecutor,
        targets: Vec<SocketAddr>,
        collect: Duration,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        let service = self.clone();
        executor
            .spawn(async move { service.discover_blocking(&targets, collect, &cancel) })
            .await
    }

    /// 同步阻塞执行一次发现（供后台执行器/单测调用）：
    /// 复用（或首次绑定）UDP 16666 与 26666 → 清空积压旧报文 → 各自向对应
    /// 端口的目标发送发现包 → 收集窗口内同时从两个端口接收解析并去重。
    pub fn discover_blocking(
        &self,
        targets: &[SocketAddr],
        collect: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        // 两个端口都需绑定（普通系统 + 养老系统）；任一失败即返回中文错误
        let mut sockets: Vec<(u16, Arc<UdpSocket>)> = Vec::new();
        for port in UDP_PORTS {
            sockets.push((port, self.shared_socket(port)?));
        }
        let endpoints: Vec<DiscoveryEndpoint<'_>> = sockets
            .iter()
            .map(|(port, socket)| DiscoveryEndpoint {
                port: *port,
                socket: socket.as_ref(),
                targets: targets
                    .iter()
                    .filter(|target| target.port() == *port)
                    .copied()
                    .collect(),
            })
            .collect();
        Self::run_discovery(&endpoints, collect, cancel)
    }

    /// 清空复用套接字里积压的旧报文（上一轮取消后的迟到响应、其它工具的
    /// 广播等），避免陈旧设备混入本轮发现结果。用 1ms 读超时读空后恢复。
    fn drain_pending(socket: &UdpSocket) {
        if socket
            .set_read_timeout(Some(Duration::from_millis(1)))
            .is_err()
        {
            return;
        }
        let mut buf = [0u8; RECV_BUF_LEN];
        while let Ok((len, src)) = socket.recv_from(&mut buf) {
            tracing::debug!("设备发现：清空套接字中积压的旧报文（来源 {src}，{len} 字节）");
        }
        let _ = socket.set_read_timeout(Some(READ_TIMEOUT));
    }

    /// 在多端口端点上执行发送与收集（拆出便于单测注入本地回环 socket）：
    /// 每个端口端点向自己的目标列表发送 FIND_DEVICE，收集窗口内轮询读取
    /// 每个端点 socket；响应按收到它的端点端口记录 `protocol_port`。
    fn run_discovery(
        endpoints: &[DiscoveryEndpoint<'_>],
        collect: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        // 发送前重置读超时并清空积压旧报文（复用套接字空闲期间可能有迟到响应）
        for endpoint in endpoints {
            endpoint
                .socket
                .set_read_timeout(Some(READ_TIMEOUT))
                .map_err(|err| DiscoveryError::Receive {
                    message: err.to_string(),
                })?;
            Self::drain_pending(endpoint.socket);
        }

        let packet = build_find_device_packet();
        let mut sent_total = 0usize;
        for endpoint in endpoints {
            for target in &endpoint.targets {
                endpoint
                    .socket
                    .send_to(&packet, target)
                    .map_err(|err| DiscoveryError::Send {
                        message: format!("目标 {target}：{err}"),
                    })?;
                sent_total += 1;
            }
        }
        tracing::info!(
            "设备发现：已向 {} 个目标（端口 {:?}）发送 FIND_DEVICE（收集窗口 {:?}）",
            sent_total,
            endpoints.iter().map(|e| e.port).collect::<Vec<_>>(),
            collect
        );

        let mut devices: Vec<DiscoveredDevice> = Vec::new();
        let mut buf = [0u8; RECV_BUF_LEN];
        let deadline = Instant::now() + collect;
        loop {
            if cancel.load(Ordering::Relaxed) {
                tracing::info!("设备发现：已取消（已收集 {} 台）", devices.len());
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            for endpoint in endpoints {
                match endpoint.socket.recv_from(&mut buf) {
                    Ok((len, src)) => {
                        let text = String::from_utf8_lossy(&buf[..len]);
                        let source_ip = src.ip().to_string();
                        match parse_device_response(&text, &source_ip, endpoint.port) {
                            Some(device) => {
                                tracing::info!(
                                    "设备发现：收到响应 {}（IP {}，MAC {}，芯片 {}，端口 {}）",
                                    device.name,
                                    device.ip,
                                    device.mac,
                                    device.chip_information,
                                    device.protocol_port
                                );
                                upsert_device(&mut devices, device);
                            }
                            None => {
                                // 自身广播回环（CMD=MedicalServer）、其它命令回执、
                                // 畸形报文：均在此被过滤，不进入设备列表
                                tracing::debug!(
                                    "设备发现：忽略非设备响应报文（来源 {src}，端口 {}，{len} 字节）",
                                    endpoint.port
                                );
                            }
                        }
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            ErrorKind::WouldBlock
                                | ErrorKind::TimedOut
                                | ErrorKind::Interrupted
                        ) => {}
                    Err(err) => {
                        return Err(DiscoveryError::Receive {
                            message: err.to_string(),
                        });
                    }
                }
            }
        }
        Ok(devices)
    }

    /// 异步执行一次 OPEN_ADB 下发 + 等待回执（阻塞 socket 操作放后台执行器，
    /// 不阻塞 UI 主线程）。`device_ip` 来自 FIND_DEVICE 响应的 `IP_0`，
    /// `mac` 原样回传 `PHYSICAL_ADDRESS_0`，`protocol_port` 为该设备响应对应
    /// 的协议端口（16666 普通系统 / 26666 养老系统，见 `DiscoveredDevice::protocol_port`）。
    pub async fn open_adb(
        &self,
        executor: &BackgroundExecutor,
        device_ip: &str,
        mac: &str,
        protocol_port: u16,
        cancel: Arc<AtomicBool>,
    ) -> Result<OpenAdbStatus, DiscoveryError> {
        let service = self.clone();
        let ip = device_ip.to_string();
        let mac = mac.to_string();
        executor
            .spawn(async move { service.open_adb_blocking(&ip, &mac, protocol_port, &cancel) })
            .await
    }

    /// 同步阻塞执行一次 OPEN_ADB 下发 + 等待回执（供后台执行器/单测调用）。
    /// 硬性安全规则：MAC 为空直接拒绝（不触碰 socket，绝不发送空 MAC 报文）。
    /// 报文单播发往 `device_ip:<protocol_port>`（设备按 `PHYSICAL_ADDRESS`
    /// 与自身 MAC 相等校验，只命中指定设备；回执为 `MedicalRequestOpenAdb`
    /// 且 `CMD: MedicalClient`），并在同一端口的监听 socket 上等待回执。
    pub fn open_adb_blocking(
        &self,
        device_ip: &str,
        mac: &str,
        protocol_port: u16,
        cancel: &AtomicBool,
    ) -> Result<OpenAdbStatus, DiscoveryError> {
        // 先校验并组包：空 MAC 在触碰 socket 前即拒绝
        let Some(packet) = build_open_adb_packet(mac) else {
            return Err(DiscoveryError::EmptyMac);
        };
        let ip = device_ip
            .trim()
            .parse::<Ipv4Addr>()
            .map_err(|_| DiscoveryError::InvalidIp(device_ip.to_string()))?;
        let target = Self::unicast_target(ip, protocol_port);
        let socket = self.shared_socket(protocol_port)?;
        Self::run_open_adb(
            &socket,
            target,
            &packet,
            OPEN_ADB_MAX_ATTEMPTS,
            OPEN_ADB_ATTEMPT_WAIT,
            OPEN_ADB_RETRY_INTERVAL,
            cancel,
        )
    }

    /// 在已绑定 socket 上执行一次 OPEN_ADB 下发（拆出便于单测注入本地回环
    /// socket）：逐次发送 → 单次最多等待 `attempt_wait` 的回执 → 未收到则
    /// 保证距上次发送至少 `retry_interval` 再重试，最多 `max_attempts` 次；
    /// 收到回执立即返回 Receipt。
    fn run_open_adb(
        socket: &UdpSocket,
        target: SocketAddr,
        packet: &[u8],
        max_attempts: u32,
        attempt_wait: Duration,
        retry_interval: Duration,
        cancel: &AtomicBool,
    ) -> Result<OpenAdbStatus, DiscoveryError> {
        socket
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|err| DiscoveryError::Receive {
                message: err.to_string(),
            })?;
        // 发送前清空积压旧报文（上一轮发现响应 / 迟到回执），避免误判本轮回执
        Self::drain_pending(socket);

        let mut buf = [0u8; RECV_BUF_LEN];
        for attempt in 1..=max_attempts {
            if cancel.load(Ordering::Relaxed) {
                tracing::info!("打开 ADB：已取消（第 {attempt}/{max_attempts} 次尝试前）");
                return Ok(OpenAdbStatus::Cancelled);
            }
            socket
                .send_to(packet, target)
                .map_err(|err| DiscoveryError::Send {
                    message: format!("目标 {target}：{err}"),
                })?;
            let attempt_start = Instant::now();
            tracing::info!(
                "打开 ADB：已向 {target} 发送 OPEN_ADB（第 {attempt}/{max_attempts} 次）"
            );

            // 单次等待回执：期间持续检查取消标志
            let wait_deadline = attempt_start + attempt_wait;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    tracing::info!("打开 ADB：等待回执期间被取消");
                    return Ok(OpenAdbStatus::Cancelled);
                }
                if Instant::now() >= wait_deadline {
                    break;
                }
                match socket.recv_from(&mut buf) {
                    Ok((len, src)) => {
                        let text = String::from_utf8_lossy(&buf[..len]);
                        if is_open_adb_receipt(&text) {
                            tracing::info!(
                                "打开 ADB：收到 {src} 回执（第 {attempt} 次尝试）"
                            );
                            return Ok(OpenAdbStatus::Receipt);
                        }
                        // 发现响应、命令回环或畸形包：均不是本轮回执，忽略
                        tracing::debug!(
                            "打开 ADB：忽略非回执报文（来源 {src}，{len} 字节）"
                        );
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                        ) => {}
                    Err(err) => {
                        return Err(DiscoveryError::Receive {
                            message: err.to_string(),
                        });
                    }
                }
            }

            // 未收到回执：若还有重试机会，须保证相邻两次发送间隔 ≥ retry_interval
            // （设备端畸形包 NPE 重启监听线程约有 2 秒空窗，撞空窗会误判失败）
            if attempt < max_attempts {
                let next_send_at = attempt_start + retry_interval.max(attempt_wait);
                if Self::wait_until_cancellable(next_send_at, cancel) {
                    tracing::info!("打开 ADB：重试等待期间被取消");
                    return Ok(OpenAdbStatus::Cancelled);
                }
            }
        }
        tracing::warn!("打开 ADB：{target} 尝试 {max_attempts} 次仍未收到回执（超时）");
        Ok(OpenAdbStatus::Timeout)
    }

    /// 可取消的阻塞等待（最多以 READ_TIMEOUT 步长休眠至 `deadline`）。
    /// 返回 true 表示期间收到取消。
    fn wait_until_cancellable(deadline: Instant, cancel: &AtomicBool) -> bool {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            std::thread::sleep((deadline - now).min(READ_TIMEOUT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::udp_rescue::{
        build_open_adb_packet, PlatformKind, UDP_PORT as PROTO_PORT, UDP_PORT_ELDERLY,
    };
    use std::thread;

    /// 单端点发现调用辅助（单端口测试用）。
    fn single_endpoint<'a>(
        port: u16,
        socket: &'a UdpSocket,
        targets: Vec<SocketAddr>,
    ) -> [DiscoveryEndpoint<'a>; 1] {
        [DiscoveryEndpoint {
            port,
            socket,
            targets,
        }]
    }

    /// 构造设备响应报文（与真机格式一致，字段可定制）。
    fn device_response(name: &str, ip: &str, mac: &str, chip: &str, device_type: &str) -> String {
        format!(
            "ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestNet\r\n\
REQUESTDESCRI: success\r\n\
NETNUM: 1\r\n\
CMD: MedicalClient\r\n\
DEVICE_NAME: {name}\r\n\
DEVICE_TYPE: {device_type}\r\n\
CHIP_INFORMATION: {chip}\r\n\
IP_0: {ip}\r\n\
MASK_0: 255.255.255.0\r\n\
GATEWAY_0: 172.16.15.254\r\n\
PHYSICAL_ADDRESS_0: {mac}\r\n\
DNS_0: 8.8.8.8\r\n\
Content-Length: 1\r\n\
END"
        )
    }

    #[test]
    fn 本地回环模拟设备_收集响应过滤回环并按mac去重() {
        // 模拟设备：绑定 127.0.0.1:0，收到发现包后先回发"自身回环"
        // （CMD=MedicalServer，应被过滤），再回发两条同 MAC 设备响应（去重）
        let fake_device = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_device
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device_addr = fake_device.local_addr().unwrap();
        let responder = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let (len, src) = fake_device.recv_from(&mut buf).expect("应收到发现包");
            let request = String::from_utf8_lossy(&buf[..len]).to_string();
            assert!(request.starts_with("ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestNet\r\n"));
            assert!(request.contains("CMD: MedicalServer\r\n"));
            assert!(request.contains("DEVICE_TYPE: ANY\r\n"));
            // 1) 模拟广播回环（我们自己的请求被自己收到）→ 必须被过滤
            fake_device.send_to(request.as_bytes(), src).unwrap();
            // 2) 真实设备响应（rk3568，Android）
            let first = device_response(
                "dev",
                "172.16.14.9",
                "42-4C-45-fc-23-63",
                "rk3568_11",
                "slave",
            );
            fake_device.send_to(first.as_bytes(), src).unwrap();
            // 3) 同 MAC 第二份（名字更新）→ 去重后以最新为准
            let second = device_response(
                "dev-new",
                "172.16.14.9",
                "42-4C-45-fc-23-63",
                "rk3568_11",
                "slave",
            );
            fake_device.send_to(second.as_bytes(), src).unwrap();
            // 4) 非 Android 设备（ESP32）→ 保留展示（operable=false）
            let esp32 = device_response(
                "Controller_0000",
                "172.16.13.165",
                "30-3a-ba-11-79-cc",
                "ESP32-3.2.3-12222",
                "switch_new",
            );
            fake_device.send_to(esp32.as_bytes(), src).unwrap();
        });

        // 桌面端：绑本地回环临时端口（不占 16666，避免与本机其它实例冲突）
        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(false);
        let endpoints = single_endpoint(PROTO_PORT, &desktop, vec![device_addr]);
        let devices = DeviceDiscoveryService::run_discovery(
            &endpoints,
            Duration::from_millis(400),
            &cancel,
        )
        .expect("本地回环发现应成功");
        responder.join().unwrap();

        // 回环被过滤、同 MAC 去重 → 恰好 2 台
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "dev-new");
        assert_eq!(devices[0].ip, "172.16.14.9");
        assert_eq!(devices[0].mac, "42-4C-45-fc-23-63");
        assert_eq!(devices[0].protocol_port, 16666);
        assert_eq!(devices[0].platform(), PlatformKind::Android);
        assert!(devices[0].is_operable());
        assert_eq!(devices[1].name, "Controller_0000");
        assert_eq!(devices[1].device_type, "switch_new");
        assert_eq!(devices[1].platform(), PlatformKind::NonAndroid);
        assert!(!devices[1].is_operable());
    }

    #[test]
    fn 取消标志置位后立即结束收集() {
        // 不可达目标（本地回环无人监听端口）：发送成功但无响应
        let sink = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sink_addr = sink.local_addr().unwrap();
        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(true);
        let started = Instant::now();
        let endpoints = single_endpoint(PROTO_PORT, &desktop, vec![sink_addr]);
        let devices = DeviceDiscoveryService::run_discovery(
            &endpoints,
            Duration::from_secs(5),
            &cancel,
        )
        .expect("发送成功即可返回空结果");
        assert!(devices.is_empty());
        // 取消态不应等满收集窗口（最多一次读超时）
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn 目标地址与协议端口一致() {
        // 普通系统 16666 + 养老系统 26666
        let broadcasts = DeviceDiscoveryService::broadcast_targets();
        assert_eq!(broadcasts.len(), 2);
        assert_eq!(broadcasts[0].ip(), Ipv4Addr::BROADCAST);
        assert_eq!(broadcasts[0].port(), 16666);
        assert_eq!(broadcasts[1].ip(), Ipv4Addr::BROADCAST);
        assert_eq!(broadcasts[1].port(), 26666);

        let unicast = DeviceDiscoveryService::unicast_targets(Ipv4Addr::new(172, 16, 14, 9));
        let unicast_text: Vec<String> = unicast.iter().map(|addr| addr.to_string()).collect();
        assert_eq!(
            unicast_text,
            vec!["172.16.14.9:16666", "172.16.14.9:26666"]
        );
        let single = DeviceDiscoveryService::unicast_target(
            Ipv4Addr::new(172, 16, 14, 9),
            UDP_PORT_ELDERLY,
        );
        assert_eq!(single.to_string(), "172.16.14.9:26666");
    }

    #[test]
    fn 双端口发现_普通16666与养老26666分别记录协议端口() {
        // 普通系统设备（16666 端点收到响应）
        let fake_normal = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_normal
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let normal_addr = fake_normal.local_addr().unwrap();
        let normal_responder = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let (len, src) = fake_normal
                .recv_from(&mut buf)
                .expect("普通端口端点应发送发现包");
            assert!(len > 0);
            let response = device_response(
                "nurse-dev",
                "172.16.14.20",
                "AA-BB-CC-DD-EE-01",
                "rk3588",
                "nurse",
            );
            fake_normal.send_to(response.as_bytes(), src).unwrap();
        });

        // 养老系统设备（26666 端点收到响应）
        let fake_elderly = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_elderly
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let elderly_addr = fake_elderly.local_addr().unwrap();
        let elderly_responder = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let (len, src) = fake_elderly
                .recv_from(&mut buf)
                .expect("养老端口端点应发送发现包");
            assert!(len > 0);
            let response = device_response(
                "host-elderly",
                "172.16.14.21",
                "AA-BB-CC-DD-EE-02",
                "rk3568_11",
                "host",
            );
            fake_elderly.send_to(response.as_bytes(), src).unwrap();
        });

        let desktop_normal = UdpSocket::bind("127.0.0.1:0").unwrap();
        let desktop_elderly = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(false);
        let endpoints = [
            DiscoveryEndpoint {
                port: PROTO_PORT,
                socket: &desktop_normal,
                targets: vec![normal_addr],
            },
            DiscoveryEndpoint {
                port: UDP_PORT_ELDERLY,
                socket: &desktop_elderly,
                targets: vec![elderly_addr],
            },
        ];
        let devices =
            DeviceDiscoveryService::run_discovery(&endpoints, Duration::from_millis(500), &cancel)
                .expect("双端口发现应成功");
        normal_responder.join().unwrap();
        elderly_responder.join().unwrap();

        assert_eq!(devices.len(), 2);
        let normal = devices
            .iter()
            .find(|d| d.mac == "AA-BB-CC-DD-EE-01")
            .expect("应发现普通系统设备");
        assert_eq!(normal.name, "nurse-dev");
        assert_eq!(normal.protocol_port, 16666);
        let elderly = devices
            .iter()
            .find(|d| d.mac == "AA-BB-CC-DD-EE-02")
            .expect("应发现养老系统设备");
        assert_eq!(elderly.name, "host-elderly");
        assert_eq!(elderly.protocol_port, 26666);
        // 同为 host 类型，养老设备通过协议端口 26666 区分
        assert_eq!(elderly.type_label(), "医护主机（host）");
    }

    #[test]
    fn 复用套接字发送前清空积压旧报文() {
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        let receiver_addr = receiver.local_addr().unwrap();
        // 空闲期间积压两条旧报文
        sender.send_to(b"stale-1", receiver_addr).unwrap();
        sender.send_to(b"stale-2", receiver_addr).unwrap();
        DeviceDiscoveryService::drain_pending(&receiver);
        // 清空后不应再读到旧报文（读超时）
        let mut buf = [0u8; 64];
        assert!(receiver.recv_from(&mut buf).is_err());
    }

    #[test]
    fn 复用同一套接字连续两轮发现均正常() {
        // 模拟设备：同一 socket 连续应答两轮发现请求（用户反馈的"连续点击
        // 两次开始发现"场景——旧实现每轮重新 bind 会报端口占用）
        let fake_device = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_device
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device_addr = fake_device.local_addr().unwrap();
        let responder = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            for round in 0..2 {
                let (len, src) = fake_device
                    .recv_from(&mut buf)
                    .unwrap_or_else(|err| panic!("第 {} 轮未收到发现包：{err}", round + 1));
                assert!(len > 0);
                let response = device_response(
                    "dev",
                    "172.16.14.9",
                    "42-4C-45-fc-23-63",
                    "rk3568_11",
                    "slave",
                );
                fake_device.send_to(response.as_bytes(), src).unwrap();
            }
        });

        // 同一桌面 socket 复用两轮（不重新 bind）
        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(false);
        for round in 1..=2 {
            let endpoints = single_endpoint(PROTO_PORT, &desktop, vec![device_addr]);
            let devices = DeviceDiscoveryService::run_discovery(
                &endpoints,
                Duration::from_millis(300),
                &cancel,
            )
            .unwrap_or_else(|err| panic!("第 {round} 轮发现失败：{err}"));
            assert_eq!(devices.len(), 1, "第 {round} 轮应发现 1 台设备");
            assert_eq!(devices[0].mac, "42-4C-45-fc-23-63");
        }
        responder.join().unwrap();
    }

    /// 真机实证 OPEN_ADB 回执（76 字节）。
    const OPEN_ADB_RECEIPT: &[u8] = b"ITC/1.1 200 OK\r\n\
ACTIONCODE: MedicalRequestOpenAdb\r\n\
CMD: MedicalClient\r\n\
END\r\n";

    #[test]
    fn 打开adb_收到回执即成功且不重发() {
        let fake_device = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_device
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device_addr = fake_device.local_addr().unwrap();
        let responder = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let (len, src) = fake_device.recv_from(&mut buf).expect("应收到 OPEN_ADB 包");
            let request = String::from_utf8_lossy(&buf[..len]).to_string();
            assert!(request.starts_with(
                "ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestOpenAdb\r\n"
            ));
            assert!(request.contains("CMD: MedicalServer\r\n"));
            assert!(request.contains("PHYSICAL_ADDRESS: 42-4C-45-fc-23-63\r\n"));
            // 先回两条非回执报文（发现响应 + 命令回环），应被忽略
            fake_device
                .send_to(
                    b"ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestNet\r\nCMD: MedicalClient\r\nEND\r\n",
                    src,
                )
                .unwrap();
            fake_device
                .send_to(
                    b"ITC/1.1 200 OK\r\nACTIONCODE: MedicalRequestOpenAdb\r\nCMD: MedicalServer\r\nEND\r\n",
                    src,
                )
                .unwrap();
            // 再回真正回执
            fake_device.send_to(OPEN_ADB_RECEIPT, src).unwrap();
            // 收到回执后不应再重发第二次
            fake_device
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let mut extra = [0u8; 64];
            assert!(
                fake_device.recv_from(&mut extra).is_err(),
                "收到回执后不应再重发 OPEN_ADB"
            );
        });

        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let packet = build_open_adb_packet("42-4C-45-fc-23-63").unwrap();
        let cancel = AtomicBool::new(false);
        let status = DeviceDiscoveryService::run_open_adb(
            &desktop,
            device_addr,
            &packet,
            3,
            Duration::from_millis(500),
            Duration::from_millis(800),
            &cancel,
        )
        .unwrap();
        assert_eq!(status, OpenAdbStatus::Receipt);
        responder.join().unwrap();
    }

    #[test]
    fn 打开adb_未收回执按间隔重试并在第二次成功() {
        let fake_device = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_device
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device_addr = fake_device.local_addr().unwrap();
        let responder = thread::spawn(move || -> Duration {
            let mut buf = [0u8; 4096];
            let (_len, src) = fake_device
                .recv_from(&mut buf)
                .expect("应收到第一次 OPEN_ADB 包");
            let first_at = Instant::now();
            // 第一次不回执，等第二次重发
            let _ = fake_device
                .recv_from(&mut buf)
                .expect("应收到第二次 OPEN_ADB 包");
            let gap = first_at.elapsed();
            // 第二次才回执
            fake_device.send_to(OPEN_ADB_RECEIPT, src).unwrap();
            gap
        });

        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let packet = build_open_adb_packet("42-4C-45-fc-23-63").unwrap();
        let cancel = AtomicBool::new(false);
        let retry_interval = Duration::from_millis(250);
        let status = DeviceDiscoveryService::run_open_adb(
            &desktop,
            device_addr,
            &packet,
            3,
            Duration::from_millis(100),
            retry_interval,
            &cancel,
        )
        .unwrap();
        assert_eq!(status, OpenAdbStatus::Receipt);
        let gap = responder.join().unwrap();
        // 接收端计时有微小抖动，留 20ms 容差
        assert!(
            gap + Duration::from_millis(20) >= retry_interval,
            "重试间隔应不小于 {retry_interval:?}，实际 {gap:?}"
        );
    }

    #[test]
    fn 打开adb_重试耗尽返回超时() {
        let fake_device = UdpSocket::bind("127.0.0.1:0").unwrap();
        fake_device
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device_addr = fake_device.local_addr().unwrap();
        let responder = thread::spawn(move || -> usize {
            let mut buf = [0u8; 4096];
            let mut count = 0usize;
            while let Ok((len, _src)) = fake_device.recv_from(&mut buf) {
                if len > 0 {
                    count += 1;
                }
                if count >= 3 {
                    break;
                }
            }
            count
        });

        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let packet = build_open_adb_packet("42-4C-45-fc-23-63").unwrap();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let status = DeviceDiscoveryService::run_open_adb(
            &desktop,
            device_addr,
            &packet,
            3,
            Duration::from_millis(80),
            Duration::from_millis(200),
            &cancel,
        )
        .unwrap();
        assert_eq!(status, OpenAdbStatus::Timeout);
        let count = responder.join().unwrap();
        assert_eq!(count, 3, "应恰好尝试 3 次（首试 + 2 次重试）");
        // 两次重试间隔（2 × 200ms）应已实际等待
        assert!(started.elapsed() >= Duration::from_millis(380));
    }

    #[test]
    fn 打开adb_空mac与非法ip拒绝发送() {
        let service = DeviceDiscoveryService::new();
        let cancel = AtomicBool::new(false);
        // 空 MAC 在触碰 socket 前拒绝（绝不发送空 MAC 写报文）
        let err = service
            .open_adb_blocking("127.0.0.1", "", PROTO_PORT, &cancel)
            .unwrap_err();
        assert!(matches!(err, DiscoveryError::EmptyMac));
        let err = service
            .open_adb_blocking("127.0.0.1", "   ", PROTO_PORT, &cancel)
            .unwrap_err();
        assert!(matches!(err, DiscoveryError::EmptyMac));
        // 养老端口同样拒绝空 MAC
        let err = service
            .open_adb_blocking("127.0.0.1", "", UDP_PORT_ELDERLY, &cancel)
            .unwrap_err();
        assert!(matches!(err, DiscoveryError::EmptyMac));
        // 非法 IP 在触碰 socket 前拒绝
        let err = service
            .open_adb_blocking("not-an-ip", "42-4C-45-fc-23-63", PROTO_PORT, &cancel)
            .unwrap_err();
        assert!(matches!(err, DiscoveryError::InvalidIp(_)));
    }

    #[test]
    fn 打开adb_取消标志置位立即结束且不发送() {
        let sink = UdpSocket::bind("127.0.0.1:0").unwrap();
        sink.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let sink_addr = sink.local_addr().unwrap();
        let desktop = UdpSocket::bind("127.0.0.1:0").unwrap();
        let packet = build_open_adb_packet("42-4C-45-fc-23-63").unwrap();
        let cancel = AtomicBool::new(true);
        let started = Instant::now();
        let status = DeviceDiscoveryService::run_open_adb(
            &desktop,
            sink_addr,
            &packet,
            3,
            Duration::from_secs(5),
            Duration::from_secs(10),
            &cancel,
        )
        .unwrap();
        assert_eq!(status, OpenAdbStatus::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(1));
        // 取消态不应发出任何报文
        let mut buf = [0u8; 64];
        assert!(sink.recv_from(&mut buf).is_err());
    }
}
