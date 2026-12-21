// NetworkMonitorService：网络监控编排服务（第十一阶段 M1+M2，Root 长驻实体）。
//
// 职责：
// - Standard 模式：启停桌面端代理（ProxyServer）+ 经 ADB 设置/恢复设备全局
//   HTTP 代理（settings put global http_proxy）；
// - 记录入库：消费 ProxyServer 的有界 channel（满则代理线程阻塞=背压），
//   存入有界环形缓存（约束 3.4-7），数据驱动 notify UI；
// - CA 管理：CertAuthority 加载/生成（config 目录持久化）、导出 PEM（供设备
//   安装引导，总指令 5.4）；
// - 能力探测：Root 模式工具链检测（su/tcpdump/iptables，M4 用；本阶段仅探测
//   展示能力，不执行任何防火墙改动——D-033）。
//
// 生命周期（约束 3.4-2/3/5）：stop 恢复设备原代理设置 + 停代理；
// 设备断开由 Root 联动停止；Drop 调 stop 兜底。
// 红线（总指令 5.2）：只设置全局代理，绝不修改目标 App、不注入、不绕 Pinning。

use std::collections::VecDeque;
use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;

use gpui::{Context, EventEmitter, SharedString};

use crate::domain::net_capture::{CaptureRecord, DecryptStatus};
use crate::services::adb::AdbService;
use crate::services::cert_authority::{default_ca_dir, CertAuthority};
use crate::services::proxy_service::{ProxyServer, ProxyStats};

/// 记录缓存上限（有界；溢出丢弃最旧，约束 3.4-7）。
const RECORD_BUFFER_LIMIT: usize = 5000;

/// channel 容量（满则代理线程 send_blocking 阻塞 = 背压）。
const CHANNEL_CAPACITY: usize = 512;

/// Root 能力探测结果（M4 用；本阶段仅展示）。
#[derive(Debug, Clone, Default)]
pub struct DeviceCapability {
    pub serial: String,
    pub su_available: bool,
    pub tcpdump: bool,
    pub iptables: bool,
    pub ip6tables: bool,
    pub nft: bool,
    /// 网络接口名（tcpdump -i 用）
    pub interfaces: Vec<String>,
}

/// 服务事件（UI 订阅刷新）。新记录到达与状态变化统一为 Changed
/// （UI 两者都重建可见列表，无需区分；count 恒 1 无信息量，不单列变体）。
#[derive(Debug, Clone)]
pub enum MonitorEvent {
    /// 记录到达或状态变化（启停/代理设置/CA/能力探测），UI 刷新
    Changed,
}

impl EventEmitter<MonitorEvent> for NetworkMonitorService {}

/// 网络监控服务（Root 长驻实体）。
pub struct NetworkMonitorService {
    adb: AdbService,
    /// 本地 CA（懒加载：首次启动监控时 load_or_create）
    ca: Option<Arc<CertAuthority>>,
    /// 运行中的代理
    proxy: Option<ProxyServer>,
    /// 正在监控的设备（Standard 模式一次一台——全局代理是设备级设置）
    monitoring_serial: Option<String>,
    /// 启动监控前设备的原代理值（停止时恢复；None = 原本无代理 ":0"）
    saved_proxy: Option<String>,
    /// 记录缓存（新在前，有界）
    records: VecDeque<CaptureRecord>,
    /// 累计计数（含被丢弃的，UI 显示「共 N，缓存 M」）
    total_count: u64,
    /// 溢出丢弃计数
    dropped_count: u64,
    /// 成功解密的 HTTPS 记录数（UI 统计条）
    https_decrypted: u64,
    /// 捕获但未解密的 TLS 隧道数（UI 统计条）
    tls_not_decrypted: u64,
    /// 状态消息（中文）
    status_message: Option<SharedString>,
    status_is_error: bool,
    /// Root 能力探测缓存
    capability: Option<DeviceCapability>,
    /// channel 消费任务的代际号（stop 后旧任务退出）
    consumer_generation: u64,
    /// 代理统计句柄（UI 展示活跃连接数）
    stats: Option<Arc<ProxyStats>>,
}

impl NetworkMonitorService {
    pub fn new(adb: AdbService) -> Self {
        Self {
            adb,
            ca: None,
            proxy: None,
            monitoring_serial: None,
            saved_proxy: None,
            records: VecDeque::new(),
            total_count: 0,
            dropped_count: 0,
            https_decrypted: 0,
            tls_not_decrypted: 0,
            status_message: None,
            status_is_error: false,
            capability: None,
            consumer_generation: 0,
            stats: None,
        }
    }

    // ---- 只读访问（UI 渲染用） ----

    pub fn is_running(&self) -> bool {
        self.proxy.is_some()
    }

    pub fn monitoring_serial(&self) -> Option<&str> {
        self.monitoring_serial.as_deref()
    }

    pub fn records(&self) -> &VecDeque<CaptureRecord> {
        &self.records
    }

    pub fn total_count(&self) -> u64 {
        self.total_count
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped_count
    }

    /// 成功解密的 HTTPS 记录数（UI 统计条）。
    pub fn https_decrypted(&self) -> u64 {
        self.https_decrypted
    }

    /// 捕获但未解密的 TLS 隧道数（UI 统计条）。
    pub fn tls_not_decrypted(&self) -> u64 {
        self.tls_not_decrypted
    }

    pub fn status_message(&self) -> Option<&SharedString> {
        self.status_message.as_ref()
    }

    pub fn status_is_error(&self) -> bool {
        self.status_is_error
    }

    pub fn capability(&self) -> Option<&DeviceCapability> {
        self.capability.as_ref()
    }

    pub fn stats(&self) -> Option<Arc<ProxyStats>> {
        self.stats.clone()
    }

    /// CA 是否已就绪（已加载/生成）。
    pub fn ca_ready(&self) -> bool {
        self.ca.is_some()
    }

    pub fn clear_records(&mut self, cx: &mut Context<Self>) {
        self.records.clear();
        self.total_count = 0;
        self.dropped_count = 0;
        self.https_decrypted = 0;
        self.tls_not_decrypted = 0;
        cx.emit(MonitorEvent::Changed);
    }

    // ---- Standard 模式：启动/停止监控 ----

    /// 启动监控（Standard 模式）：加载 CA → 启动代理 → 设置设备全局代理 →
    /// 启动记录消费任务。异步执行（ADB 命令耗时，约束 3.4-1）。
    pub fn start(&mut self, serial: String, cx: &mut Context<Self>) {
        if self.proxy.is_some() {
            self.set_status("监控已在运行中", true);
            cx.emit(MonitorEvent::Changed);
            return;
        }

        // 1. 加载/生成本地 CA（首次）
        let ca = match self.ensure_ca() {
            Ok(ca) => ca,
            Err(err) => {
                self.set_status(format!("初始化本地 CA 失败：{err}"), true);
                cx.emit(MonitorEvent::Changed);
                return;
            }
        };

        // 2. 计算桌面端对设备可达的 IP（代理 host）
        let proxy_host = match local_ip_for_device(&serial) {
            Some(ip) => ip,
            None => {
                self.set_status(
                    "无法确定桌面端对设备可达的 IP（USB 设备请用无线调试，或手动确认网络连通）",
                    true,
                );
                cx.emit(MonitorEvent::Changed);
                return;
            }
        };

        // 3. 启动代理（有界 channel）
        let (tx, rx) = async_channel::bounded(CHANNEL_CAPACITY);
        let proxy = match ProxyServer::start(ca.clone(), tx) {
            Ok(p) => p,
            Err(err) => {
                self.set_status(format!("启动代理失败：{err}"), true);
                cx.emit(MonitorEvent::Changed);
                return;
            }
        };
        let port = proxy.port();
        self.stats = Some(proxy.stats());

        self.proxy = Some(proxy);
        self.monitoring_serial = Some(serial.clone());
        self.set_status(
            format!("代理已启动（{proxy_host}:{port}），正在设置设备 {serial} 全局代理…"),
            false,
        );
        cx.emit(MonitorEvent::Changed);

        // 4. 启动记录消费任务（gpui task：channel → 有界缓存 → notify）
        self.consumer_generation += 1;
        let gen = self.consumer_generation;
        self.spawn_consumer(rx, gen, cx);

        // 5. 异步设置设备全局代理（保存原值用于恢复）
        let adb = self.adb.clone();
        let proxy_addr = format!("{proxy_host}:{port}");
        cx.spawn(async move |this, cx| {
            // 先读原代理值
            let original = adb
                .run_for_device(&serial, &["shell", "settings", "get", "global", "http_proxy"])
                .await
                .ok()
                .map(|out| out.stdout.trim().to_string());
            // 设置新代理
            let set_result = adb
                .run_for_device(
                    &serial,
                    &["shell", "settings", "put", "global", "http_proxy", &proxy_addr],
                )
                .await;
            let _ = this.update(cx, |svc, cx| {
                if svc.consumer_generation != gen && svc.proxy.is_none() {
                    return; // 已停止
                }
                svc.saved_proxy = original;
                match set_result {
                    Ok(_) => {
                        tracing::info!("已设置设备 {serial} 全局代理 → {proxy_addr}");
                        svc.set_status(
                            format!(
                                "监控中：设备 {serial} 全局代理已指向 {proxy_addr}（原值将在停止时恢复）"
                            ),
                            false,
                        );
                    }
                    Err(err) => {
                        tracing::warn!("设置设备代理失败：{err}");
                        svc.set_status(format!("设置设备代理失败：{err}"), true);
                    }
                }
                cx.emit(MonitorEvent::Changed);
            });
        })
        .detach();
    }

    /// 停止监控：恢复设备原代理 → 停代理 → 停消费任务。
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.monitoring_serial.take() else {
            return;
        };
        // 递增代际号让消费任务退出
        self.consumer_generation += 1;

        // 停代理（关监听 + 等待 accept 线程；活跃连接超时自然结束）
        if let Some(mut proxy) = self.proxy.take() {
            proxy.stop();
        }
        self.stats = None;

        let saved = self.saved_proxy.take();
        self.set_status("正在恢复设备代理设置…", false);
        cx.emit(MonitorEvent::Changed);

        // 异步恢复设备原代理（总指令 5.3：停止时恢复原设置）
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            // 恢复：有原值还原，无则清空为 :0（设备默认无代理）
            let restore_value = saved.unwrap_or_else(|| ":0".to_string());
            let normalized = if restore_value.is_empty() || restore_value == "null" {
                ":0".to_string()
            } else {
                restore_value
            };
            let result = adb
                .run_for_device(
                    &serial,
                    &["shell", "settings", "put", "global", "http_proxy", &normalized],
                )
                .await;
            let _ = this.update(cx, |svc, cx| {
                match result {
                    Ok(_) => {
                        tracing::info!("已恢复设备 {serial} 全局代理 → {normalized}");
                        svc.set_status(format!("监控已停止，设备 {serial} 代理已恢复"), false);
                    }
                    Err(err) => {
                        tracing::warn!("恢复设备代理失败：{err}");
                        svc.set_status(
                            format!("监控已停止，但恢复设备代理失败：{err}（请手动检查）"),
                            true,
                        );
                    }
                }
                cx.emit(MonitorEvent::Changed);
            });
        })
        .detach();
    }

    /// 设备断开联动（Root observe 回调）：正在监控该设备则停止。
    pub fn on_device_disconnected(&mut self, serial: &str, cx: &mut Context<Self>) {
        if self.monitoring_serial.as_deref() == Some(serial) {
            tracing::info!("设备 {serial} 断开，停止网络监控");
            self.stop(cx);
        }
    }

    // ---- CA 管理 ----

    /// 确保 CA 已加载（首次生成并持久化到 config 目录）。
    fn ensure_ca(&mut self) -> Result<Arc<CertAuthority>, String> {
        if let Some(ca) = &self.ca {
            return Ok(ca.clone());
        }
        let dir = default_ca_dir().ok_or_else(|| "无法确定 CA 存储目录".to_string())?;
        let ca = CertAuthority::load_or_create(&dir).map_err(|err| err.to_string())?;
        self.ca = Some(ca.clone());
        Ok(ca)
    }

    /// 导出 CA 证书到指定路径（用户选择，供设备安装）。
    pub fn export_ca_cert(&self, dest: &std::path::Path) -> Result<(), String> {
        let ca = self.ca.as_ref().ok_or_else(|| "CA 尚未初始化".to_string())?;
        std::fs::write(dest, ca.ca_cert_pem().as_bytes()).map_err(|err| err.to_string())
    }

    // ---- Root 能力探测（M4 用；本阶段仅探测展示，D-033 不改防火墙）----

    /// 探测设备 Root 采集能力（su/tcpdump/iptables/接口）。异步。
    pub fn probe_capability(&mut self, serial: String, cx: &mut Context<Self>) {
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            // su 可用性
            let su = adb
                .run_for_device(&serial, &["shell", "su -c id"])
                .await
                .map(|out| out.stdout.contains("uid=0"))
                .unwrap_or(false);
            // 工具链（which）
            let which = |tool: &'static str| {
                let adb = adb.clone();
                let serial = serial.clone();
                async move {
                    adb.run_for_device(&serial, &["shell", "which", tool])
                        .await
                        .map(|out| !out.stdout.trim().is_empty())
                        .unwrap_or(false)
                }
            };
            let (tcpdump, iptables, ip6tables, nft) = futures::join!(
                which("tcpdump"),
                which("iptables"),
                which("ip6tables"),
                which("nft")
            );
            // 网络接口
            let interfaces = adb
                .run_for_device(&serial, &["shell", "ip -o link show"])
                .await
                .ok()
                .map(|out| parse_interfaces(&out.stdout))
                .unwrap_or_default();

            let _ = this.update(cx, |svc, cx| {
                svc.capability = Some(DeviceCapability {
                    serial: serial.clone(),
                    su_available: su,
                    tcpdump,
                    iptables,
                    ip6tables,
                    nft,
                    interfaces,
                });
                tracing::info!(
                    "设备 {serial} Root 能力探测：su={su} tcpdump={tcpdump} iptables={iptables}"
                );
                cx.emit(MonitorEvent::Changed);
            });
        })
        .detach();
    }

    // ---- 内部：记录消费 ----

    /// 消费代理 channel：有界缓存 + 数据驱动 notify（背压由 channel 满时
    /// 代理线程 send_blocking 阻塞实现）。代际号防旧任务竞态。
    fn spawn_consumer(
        &mut self,
        rx: async_channel::Receiver<CaptureRecord>,
        gen: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            // recv() 是 async_channel 内置异步方法（无需 StreamExt/Pin）；
            // channel 关闭（发送端全部 drop）时返回 Err 结束循环
            loop {
                let record = match rx.recv().await {
                    Ok(record) => record,
                    Err(_) => break, // channel 关闭
                };
                let stale = this
                    .update(cx, |svc, cx| {
                        if svc.consumer_generation != gen {
                            return true;
                        }
                        svc.push_record(record);
                        // 每条 notify（gpui 会合并同一帧内的多次 notify；
                        // 数据驱动刷新，非定时器轮询）
                        cx.emit(MonitorEvent::Changed);
                        false
                    })
                    .unwrap_or(true);
                if stale {
                    break;
                }
            }
        })
        .detach();
    }

    /// 记录入缓存（有界：新在前，溢出丢最旧并计数）+ 分类统计。
    fn push_record(&mut self, record: CaptureRecord) {
        // 解密统计（UI 统计条；总指令 5.4 的状态可视化）+ debug 级观测日志
        // （记录高频，用 debug 不刷屏；实测时设 RUST_LOG=adb_desk=debug 可见）
        match &record {
            CaptureRecord::Http(h) => {
                if h.is_https && h.decrypt == DecryptStatus::Decrypted {
                    self.https_decrypted += 1;
                }
                tracing::debug!(
                    "捕获记录：{} {} → {:?}（{:?}）",
                    h.method,
                    h.url,
                    h.status,
                    h.decrypt
                );
            }
            CaptureRecord::Tls(t) => {
                self.tls_not_decrypted += 1;
                tracing::debug!(
                    "捕获 TLS 隧道（未解密）：{} SNI={:?}（{:?}）",
                    t.target,
                    t.sni,
                    t.decrypt
                );
            }
            CaptureRecord::Mqtt(_) => {}
        }
        self.records.push_front(record);
        self.total_count += 1;
        while self.records.len() > RECORD_BUFFER_LIMIT {
            self.records.pop_back();
            self.dropped_count += 1;
        }
    }

    fn set_status(&mut self, message: impl Into<SharedString>, is_error: bool) {
        self.status_message = Some(message.into());
        self.status_is_error = is_error;
    }
}

impl Drop for NetworkMonitorService {
    fn drop(&mut self) {
        // 应用退出兜底：停代理（约束 3.4-5）。
        // 注意：Drop 无 cx，无法异步恢复设备代理——正常路径应经 stop()。
        // 此处仅确保代理线程与监听 socket 释放，不遗留孤儿线程。
        if let Some(mut proxy) = self.proxy.take() {
            proxy.stop();
        }
    }
}

/// 计算桌面端对设备可达的本地 IP（UdpSocket connect 技巧：不发包，
/// 只让内核选路由，读 local_addr 得到出口 IP）。
///
/// 无线设备：serial 形如 172.16.14.9:5555，取 host 段为设备 IP，
/// connect 到它得到桌面端在同网段的出口 IP。
/// USB 设备：无法从 serial 得知设备 IP，回退枚举首个非回环 IPv4。
fn local_ip_for_device(serial: &str) -> Option<String> {
    // 无线设备：从 serial 解析设备 IP
    let device_host = serial.split(':').next().unwrap_or(serial);
    if let Ok(device_ip) = device_host.parse::<IpAddr>() {
        // connect 到设备（UDP 不实际发包），内核选出出口 IP
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect((device_ip, 9)).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    let ip = local.ip();
                    if !ip.is_unspecified() {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }
    // 回退：connect 到一个公网地址（不发包），得到默认出口 IP
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:53").is_ok() {
            if let Ok(local) = sock.local_addr() {
                let ip = local.ip();
                if !ip.is_unspecified() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

/// 解析 `ip -o link show` 输出的接口名（过滤 lo/虚拟接口）。
fn parse_interfaces(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            // 格式：2: eth0: <...> mtu ...
            let after_idx = line.split_once(": ")?;
            let name = after_idx.1.split(':').next()?.trim();
            if name.is_empty() || name == "lo" || name.contains('@') {
                return None;
            }
            Some(name.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 接口解析_过滤回环与虚拟() {
        let output = "1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536\n\
                      2: eth0: <BROADCAST,MULTICAST,UP> mtu 1500\n\
                      3: wlan0: <BROADCAST,MULTICAST> mtu 1500\n\
                      4: ip_vti0@NONE: <NOARP> mtu 1480\n\
                      5: dummy0: <BROADCAST,NOARP> mtu 1500\n";
        let ifs = parse_interfaces(output);
        assert!(ifs.contains(&"eth0".to_string()));
        assert!(ifs.contains(&"wlan0".to_string()));
        assert!(ifs.contains(&"dummy0".to_string()));
        assert!(!ifs.contains(&"lo".to_string()), "回环应过滤");
        assert!(!ifs.iter().any(|i| i.contains('@')), "虚拟接口 @NONE 应过滤");
    }

    #[test]
    fn 本地ip解析_无线serial() {
        // 无线 serial → 设备 IP → 出口 IP（本机测试环境有网卡时应能解析）
        // 用本机可达的网段地址；若无网络环境则跳过（不断言具体 IP，只验证不 panic）
        let result = local_ip_for_device("172.16.14.9:5555");
        // 结果依赖测试机网络，可能是 Some 或 None，都不应 panic
        let _ = result;
    }

    #[test]
    fn 本地ip解析_usb_serial回退() {
        // USB serial（无 IP）→ 回退默认出口
        let result = local_ip_for_device("GEY6R20521019554");
        let _ = result; // 不 panic 即可
    }
}
