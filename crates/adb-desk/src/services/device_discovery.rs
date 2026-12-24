// DeviceDiscoveryService：设备发现与 UDP 救援服务（第十三阶段 N1，D-042/D-043）。
//
// 职责：
// - 绑定本地 UDP 16666（与设备端同端口收发，N1 实证设备响应发往
//   255.255.255.255:16666）；
// - 向目标发送 FIND_DEVICE 发现包（默认受限广播 255.255.255.255:16666；
//   N1 实证子网定向广播 172.16.14.255 无响应，必须用受限广播；已知 IP 时
//   优先单播最干净）；
// - 在收集窗口内接收并解析响应：只收 `CMD: MedicalClient`（过滤自身回环）、
//   ACTIONCODE 必须是 MedicalRequestNet，按 MAC 去重；
// - 支持取消（软取消：取消标志置位后停止收集，返回已收集部分）。
//
// 约束：
// - 零新增依赖：仅用 std::net::UdpSocket（D-042）；
// - 阻塞 socket 操作放后台执行器（D-031 同先例），不阻塞 UI 主线程；
// - 本服务不做任何写操作（OPEN_ADB/UPDATE_IP/RESTART_DEVICE 属 N2/N3）；
// - socket 仅在单次发现期间存活，发现结束即释放（约束 3.4 资源生命周期）。
// - 发现由用户显式点击触发，不自动/静默发送（合规约束：绝不静默发送）。

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::BackgroundExecutor;

use crate::domain::udp_rescue::{
    build_find_device_packet, parse_device_response, upsert_device, DiscoveredDevice, UDP_PORT,
};

/// 默认发现收集窗口：广播发出后等待设备响应的时间。
/// N1 真机响应为毫秒级；2.5 秒覆盖多设备应答与偶发丢包，又不会让用户久等。
pub const DEFAULT_COLLECT_WINDOW: Duration = Duration::from_millis(2500);

/// 单次 recv 读超时（短超时保证取消标志与截止时间检查及时响应）。
const READ_TIMEOUT: Duration = Duration::from_millis(100);

/// 响应接收缓冲区（真机响应 383 字节；8192 留足余量）。
const RECV_BUF_LEN: usize = 8192;

/// 设备发现错误。Display 为中文提示并保留系统原始错误（约束 3.3-5）。
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    /// 绑定本地 UDP 端口失败（端口被占用等）
    #[error(
        "绑定本地 UDP 端口 {port} 失败：{message}（可能已有另一个 ADB_Desk 实例正在发现设备，或其它程序占用了 {port} 端口）"
    )]
    Bind { port: u16, message: String },
    /// 发送发现报文失败
    #[error("发送设备发现报文失败：{message}")]
    Send { message: String },
    /// 接收响应失败
    #[error("接收设备响应失败：{message}")]
    Receive { message: String },
}

/// 设备发现服务（无状态 Clone；socket 仅在单次发现期间存在）。
#[derive(Clone, Default)]
pub struct DeviceDiscoveryService;

impl DeviceDiscoveryService {
    pub fn new() -> Self {
        Self
    }

    /// 默认发现目标：受限广播 `255.255.255.255:16666`。
    /// （N1 实证：子网定向广播 172.16.14.255 无任何响应，必须用受限广播）
    pub fn broadcast_target() -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, UDP_PORT))
    }

    /// 单播发现目标：指定设备 `ip:16666`（已知 IP 时优先单播，最干净）。
    pub fn unicast_target(ip: Ipv4Addr) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(ip, UDP_PORT))
    }

    /// 异步执行一次发现（阻塞 socket 操作放后台执行器，不阻塞 UI 主线程）。
    /// 调用方通过 `cancel` 标志软取消：置位后最多一个读超时（100ms）内结束，
    /// 返回已收集到的设备。
    pub async fn discover(
        &self,
        executor: &BackgroundExecutor,
        targets: Vec<SocketAddr>,
        collect: Duration,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        executor
            .spawn(async move { Self::discover_blocking(&targets, collect, &cancel) })
            .await
    }

    /// 同步阻塞执行一次发现（供后台执行器/单测调用）：
    /// 绑定 UDP 16666 → 发送发现包 → 收集窗口内接收解析并去重。
    pub fn discover_blocking(
        targets: &[SocketAddr],
        collect: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        // 绑定 0.0.0.0:16666（设备响应发往 255.255.255.255:16666，本 socket 接收）
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, UDP_PORT)).map_err(|err| {
            DiscoveryError::Bind {
                port: UDP_PORT,
                message: err.to_string(),
            }
        })?;
        socket
            .set_broadcast(true)
            .map_err(|err| DiscoveryError::Send {
                message: err.to_string(),
            })?;
        Self::run_discovery(&socket, targets, collect, cancel)
    }

    /// 在已绑定 socket 上执行发送与收集（拆出便于单测注入本地回环 socket）。
    fn run_discovery(
        socket: &UdpSocket,
        targets: &[SocketAddr],
        collect: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        socket
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|err| DiscoveryError::Receive {
                message: err.to_string(),
            })?;

        let packet = build_find_device_packet();
        for target in targets {
            socket
                .send_to(&packet, target)
                .map_err(|err| DiscoveryError::Send {
                    message: format!("目标 {target}：{err}"),
                })?;
        }
        tracing::info!(
            "设备发现：已向 {} 个目标发送 FIND_DEVICE（收集窗口 {:?}）",
            targets.len(),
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
            match socket.recv_from(&mut buf) {
                Ok((len, src)) => {
                    let text = String::from_utf8_lossy(&buf[..len]);
                    let source_ip = src.ip().to_string();
                    match parse_device_response(&text, &source_ip) {
                        Some(device) => {
                            tracing::info!(
                                "设备发现：收到响应 {}（IP {}，MAC {}，芯片 {}）",
                                device.name,
                                device.ip,
                                device.mac,
                                device.chip_information
                            );
                            upsert_device(&mut devices, device);
                        }
                        None => {
                            // 自身广播回环（CMD=MedicalServer）、其它命令回执、
                            // 畸形报文：均在此被过滤，不进入设备列表
                            tracing::debug!(
                                "设备发现：忽略非设备响应报文（来源 {src}，{len} 字节）"
                            );
                        }
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(err) => {
                    return Err(DiscoveryError::Receive {
                        message: err.to_string(),
                    });
                }
            }
        }
        Ok(devices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::udp_rescue::{ChipKind, UDP_PORT as PROTO_PORT};
    use std::thread;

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
        let devices = DeviceDiscoveryService::run_discovery(
            &desktop,
            &[device_addr],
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
        assert_eq!(devices[0].chip_kind(), ChipKind::Android);
        assert!(devices[0].is_operable());
        assert_eq!(devices[1].name, "Controller_0000");
        assert_eq!(devices[1].device_type, "switch_new");
        assert_eq!(devices[1].chip_kind(), ChipKind::NonAndroid);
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
        let devices = DeviceDiscoveryService::run_discovery(
            &desktop,
            &[sink_addr],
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
        let broadcast = DeviceDiscoveryService::broadcast_target();
        assert_eq!(broadcast.ip(), Ipv4Addr::BROADCAST);
        assert_eq!(broadcast.port(), PROTO_PORT);
        let unicast = DeviceDiscoveryService::unicast_target(Ipv4Addr::new(172, 16, 14, 9));
        assert_eq!(unicast.to_string(), "172.16.14.9:16666");
    }
}
