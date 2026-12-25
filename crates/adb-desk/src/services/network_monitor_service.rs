// NetworkMonitorService：网络监控编排服务（第十一阶段 M1+M2+M4，Root 长驻实体）。
//
// 职责：
// - Standard 模式（M1+M2）：启停桌面端代理（ProxyServer）+ 经 ADB 设置/恢复
//   设备全局 HTTP 代理（settings put global http_proxy）；
// - Root 模式（M4，D-033 被动抓包）：设备端 `su 0 sh -c 'tcpdump -i <iface>
//   -U -w - -s 0 <BPF> 2>/dev/null'` 流式 pcap → RootCapturePipeline
//   （TCP 重组 + MQTT/HTTP/TLS 元数据解析）→ 统一记录模型入库；
//   不改任何防火墙规则；BPF 排除 adb 端口（无线调试 5555）防反馈环；
//   **su 用 `su 0 sh -c` 通吃 Magisk 与 AOSP 简单 su**（返工 R4：AOSP
//   su 不认 Magisk 的 `su -c`，报 invalid uid/gid）；停止时 kill 本地 adb
//   + pidfile 精确清理设备端 tcpdump（D-035 三重保险，只删自建）；
// - 记录入库：两种模式共用有界环形缓存（约束 3.4-7），数据驱动 notify UI；
// - CA 管理：CertAuthority 加载/生成（config 目录持久化）、导出 PEM（供设备
//   安装引导，总指令 5.4）；
// - 能力探测：Root 模式前置检测（su/tcpdump/iptables/接口）。
//
// 生命周期（约束 3.4-2/3/5）：stop 恢复设备原代理设置 + 停代理/杀 tcpdump；
// 设备断开由 Root 联动停止；Drop 调 stop 兜底（无 cx 时尽力而为）。
// 红线（总指令 5.2）：只设置全局代理/被动抓包，绝不修改目标 App、不注入、
// 不绕 Pinning、不改防火墙（D-033）。

use std::collections::VecDeque;
use std::net::{IpAddr, UdpSocket};
use std::path::Path;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, SharedString};

use crate::domain::net_capture::{CaptureMode, CaptureRecord, DecryptStatus};
use crate::domain::root_capture::{PipelineStats, RootCapturePipeline};
use crate::infra::process::{su_root_cmd, ProcessHandle, StreamChunk};
use crate::services::adb::AdbService;
use crate::services::cert_authority::{default_ca_dir, CertAuthority};
use crate::services::proxy_service::{ProxyServer, ProxyStats};

/// 记录缓存上限（有界；溢出丢弃最旧，约束 3.4-7）。
const RECORD_BUFFER_LIMIT: usize = 5000;

/// pcap 文件回放的分块读取大小（M5；后台执行器逐块喂管线）。
const REPLAY_READ_CHUNK: usize = 256 * 1024;

/// channel 容量（满则代理线程 send_blocking 阻塞 = 背压）。
const CHANNEL_CAPACITY: usize = 512;

/// CA 证书在设备端的固定文件路径（用户 2026-12-25 指定：直接导入
/// `/sdcard/Download`，无需用户再手动传文件）。
pub const CA_REMOTE_PATH: &str = "/sdcard/Download/adb-desk-ca.crt";

/// 监控模式（总指令 5.3 双模式；UI 启动前选择）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonitorMode {
    /// Standard：桌面代理 + ADB 全局代理（遵循系统代理的 HTTP/HTTPS）
    #[default]
    Proxy,
    /// Root：tcpdump 被动抓包（不遵循代理的直连 HTTP/明文 MQTT/TLS 元数据；
    /// 需 su+tcpdump，D-033 不改防火墙）
    Tcpdump,
}

impl MonitorMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Proxy => "代理（Standard）",
            Self::Tcpdump => "抓包（Root）",
        }
    }
}

/// Root 抓包会话状态（进程句柄 + 清理凭据；解析管线归消费任务所有）。
struct TcpdumpSession {
    handle: ProcessHandle,
    /// 启动前设备端已有 tcpdump PID 快照（停止时只杀差集新增，不误伤
    /// 其它工具的抓包进程——总指令「只删自建」同原则）
    preexisting_pids: Vec<u32>,
    serial: String,
    /// 设备端 pidfile 路径（本工具专属命名；tcpdump 启动时 `echo $$`
    /// 写入，异常退出后下次启动/退出清理的凭据——真机实证杀本地 adb
    /// 不会杀设备端 tcpdump，SIGPIPE 也不触发，必须显式 kill）
    pidfile: String,
    /// stderr 尾部（诊断：tcpdump/su 报错原文保留，约束 3.3-5）
    stderr_tail: String,
}

/// 生成本工具专属 pidfile 路径（按设备序列号区分，多设备不互相覆盖；
/// 序列号只保留字母数字点横线防路径注入——无线 serial 含冒号）。
fn tcpdump_pidfile_path(serial: &str) -> String {
    let safe: String = serial
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    format!("/data/local/tmp/adbdesk_tcpdump_{safe}.pid")
}

/// Root 能力探测结果（M4 前置检测）。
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
    /// pcap 文件回放结束（M5）：message 为中文结果摘要，
    /// UI 弹右上角通知（成功 success / 失败 error）并刷新列表
    ReplayDone {
        message: SharedString,
        is_error: bool,
    },
    /// CA 证书导出到本地并推送到设备 /sdcard/Download 完成（用户 2026-12-25）。
    /// error = None 表示本地导出与设备推送都成功；Some 时 error 为中文原因
    /// （本地导出失败时 local 可能未生成，提示按阶段区分由 error 文本承载）。
    CaInstallDone {
        local: std::path::PathBuf,
        remote: String,
        error: Option<String>,
    },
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
    /// 记录缓存（新在前，有界；每条带单调递增 seq——返工 R4：UI 选中
    /// 按 seq 锚定身份，新记录到达不再让选中内容漂移）
    records: VecDeque<(u64, CaptureRecord)>,
    /// 下一条记录的 seq（单调递增，清空记录也不回绕，防旧选中误匹配）
    next_seq: u64,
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
    /// Root 抓包会话（M4；与 proxy 互斥——同一时刻只有一种模式运行）
    tcpdump_session: Option<TcpdumpSession>,
    /// MQTT 判定端口（用户可配置，总指令 5.5「支持自定义端口」；
    /// 标准 1883 恒在管线判定集内）
    mqtt_ports: Vec<u16>,
    /// pcap 文件回放进行中（M5；防并发重复回放，UI 据此禁用按钮）
    replaying: bool,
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
            next_seq: 1,
            total_count: 0,
            dropped_count: 0,
            https_decrypted: 0,
            tls_not_decrypted: 0,
            status_message: None,
            status_is_error: false,
            capability: None,
            consumer_generation: 0,
            stats: None,
            tcpdump_session: None,
            mqtt_ports: Vec::new(),
            replaying: false,
        }
    }

    // ---- 只读访问（UI 渲染用） ----

    pub fn is_running(&self) -> bool {
        self.proxy.is_some() || self.tcpdump_session.is_some()
    }

    /// pcap 文件回放进行中（M5）。
    pub fn is_replaying(&self) -> bool {
        self.replaying
    }

    /// 设置 MQTT 自定义端口（运行中拒绝——管线端口集在启动时固化）。
    pub fn set_mqtt_ports(&mut self, ports: Vec<u16>, cx: &mut Context<Self>) {
        if self.is_running() {
            self.set_status("监控运行中，停止后才能修改 MQTT 端口", true);
            cx.emit(MonitorEvent::Changed);
            return;
        }
        self.mqtt_ports = ports;
        cx.emit(MonitorEvent::Changed);
    }

    pub fn monitoring_serial(&self) -> Option<&str> {
        self.monitoring_serial.as_deref()
    }

    /// 记录缓存（seq + 记录；seq 单调递增，UI 选中锚定用，返工 R4）。
    pub fn records(&self) -> &VecDeque<(u64, CaptureRecord)> {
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

    // ---- pcap 文件回放（M5） ----

    /// 回放本地 pcap 文件（M5）：后台执行器分块读文件 → 与实时抓包同构的
    /// RootCapturePipeline 解析（记录标注 CaptureMode::FileReplay）→ 主线程
    /// 批量入库。与监控可并存（只是往同一有界缓存灌记录，不碰设备/代理）。
    /// 结果经 MonitorEvent::ReplayDone 通知 UI（成功/失败中文摘要）。
    pub fn replay_pcap(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.replaying {
            self.set_status("已有回放正在进行中", true);
            cx.emit(MonitorEvent::Changed);
            return;
        }
        self.replaying = true;
        self.set_status(format!("正在回放 pcap：{}", path.display()), false);
        cx.emit(MonitorEvent::Changed);

        let mqtt_ports = self.mqtt_ports.clone();
        let path_text = path.display().to_string();
        cx.spawn(async move |this, cx| {
            // 文件读取与解析是纯 CPU/IO 工作，放后台执行器（不阻塞 UI 主线程，
            // 约束 3.4-1；与 D-031 后台阻塞 IO 模式同构）
            let result = cx
                .background_executor()
                .spawn(async move { replay_pcap_file(&path, &mqtt_ports) })
                .await;
            let _ = this.update(cx, |svc, cx| {
                svc.replaying = false;
                match result {
                    Ok((records, stats)) => {
                        let count = records.len();
                        svc.ingest_records(records);
                        let malformed = stats.pcap_malformed;
                        let tail = if malformed > 0 {
                            format!("；pcap 损坏包 {malformed} 个已跳过")
                        } else {
                            String::new()
                        };
                        svc.set_status(format!("回放完成：{path_text}"), false);
                        cx.emit(MonitorEvent::ReplayDone {
                            message: format!(
                                "pcap 回放完成：解析出 {count} 条记录{tail}（来源标注「文件回放」）"
                            )
                            .into(),
                            is_error: false,
                        });
                    }
                    Err(err) => {
                        svc.set_status(format!("pcap 回放失败：{err}"), true);
                        cx.emit(MonitorEvent::ReplayDone {
                            message: format!("pcap 回放失败：{err}").into(),
                            is_error: true,
                        });
                    }
                }
                cx.emit(MonitorEvent::Changed);
            });
        })
        .detach();
    }

    /// 批量入库（M5 回放专用；与实时路径共用 push_record 的有界/统计逻辑，
    /// 入库后不逐条 notify——由调用方统一 emit 一次 Changed）。
    fn ingest_records(&mut self, records: Vec<CaptureRecord>) {
        for record in records {
            self.push_record(record);
        }
    }

    // ---- 启动/停止监控（双模式分派） ----

    /// 启动监控（按模式分派；UI 选择后调用）。
    pub fn start(&mut self, serial: String, mode: MonitorMode, cx: &mut Context<Self>) {
        if self.is_running() {
            self.set_status("监控已在运行中", true);
            cx.emit(MonitorEvent::Changed);
            return;
        }
        match mode {
            MonitorMode::Proxy => self.start_proxy(serial, cx),
            MonitorMode::Tcpdump => self.start_tcpdump(serial, cx),
        }
    }

    /// 启动监控（Standard 模式）：加载 CA → 启动代理 → 设置设备全局代理 →
    /// 启动记录消费任务。异步执行（ADB 命令耗时，约束 3.4-1）。
    fn start_proxy(&mut self, serial: String, cx: &mut Context<Self>) {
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

    /// 启动监控（Root 模式，M4/D-033 被动抓包）：能力前置检查 → 快照已有
    /// tcpdump PID → spawn 流式 `adb exec-out su 0 sh -c 'tcpdump ... 2>/dev/null'`
    /// → 消费任务（pcap → RootCapturePipeline → 统一记录入库）。
    /// **零防火墙改动**（D-033）；BPF 排除 adb 端口防反馈环。
    fn start_tcpdump(&mut self, serial: String, cx: &mut Context<Self>) {
        // 前置：能力探测结果（未探测则先探测；缺 su/tcpdump 直接报错）
        let cap = self.capability.clone();
        if let Some(cap) = &cap {
            if cap.serial != serial {
                self.capability = None; // 缓存是别的设备的，作废
            }
        }
        let need_probe = self.capability.is_none();

        // 接口选择：能力缓存里有接口列表则取第一个数据接口；否则让探测任务定
        let preferred_iface = self
            .capability
            .as_ref()
            .and_then(|c| c.interfaces.first().cloned());

        let adb = self.adb.clone();
        let mqtt_ports = self.mqtt_ports.clone();
        let serial2 = serial.clone();
        self.consumer_generation += 1;
        let gen = self.consumer_generation;

        cx.spawn(async move |this, cx| {
            // 1. 能力检查（必要时现场探测 su + tcpdump）
            if need_probe {
                let su_ok = adb
                    .run_for_device(&serial2, &["shell", &su_root_cmd("id")])
                    .await
                    .map(|out| out.stdout.contains("uid=0"))
                    .unwrap_or(false);
                if !su_ok {
                    let _ = this.update(cx, |svc, cx| {
                        svc.set_status("设备无 root（su 不可用），无法被动抓包——请改用代理模式", true);
                        cx.emit(MonitorEvent::Changed);
                    });
                    return;
                }
                let has_tcpdump = adb
                    .run_for_device(&serial2, &["shell", &su_root_cmd("which tcpdump")])
                    .await
                    .map(|out| !out.stdout.trim().is_empty())
                    .unwrap_or(false);
                if !has_tcpdump {
                    let _ = this.update(cx, |svc, cx| {
                        svc.set_status(
                            "设备缺少 tcpdump（/system/bin/tcpdump 不存在），无法被动抓包",
                            true,
                        );
                        cx.emit(MonitorEvent::Changed);
                    });
                    return;
                }
            }

            // 2. 接口确定（参数传入优先；否则 ip -o link 现查，过滤 lo/dummy/虚拟）
            let interface = match preferred_iface {
                Some(i) => i,
                None => {
                    let out = adb
                        .run_for_device(&serial2, &["shell", "ip -o -4 addr show"])
                        .await
                        .map(|o| parse_interfaces(&o.stdout))
                        .unwrap_or_default();
                    match out.into_iter().next() {
                        Some(i) => i,
                        None => {
                            let _ = this.update(cx, |svc, cx| {
                                svc.set_status("无法确定设备网络接口，无法抓包", true);
                                cx.emit(MonitorEvent::Changed);
                            });
                            return;
                        }
                    }
                }
            };

            // 3. 清理上次异常退出的残留（stale pidfile：杀本地 adb 不会
            //    杀设备端 tcpdump——真机实证；上次崩溃/强杀的孤儿在此回收），
            //    再快照设备端已有 tcpdump PID（停止时差集兜底，「只删自建」）
            let pidfile = tcpdump_pidfile_path(&serial2);
            cleanup_stale_pidfile(&adb, &serial2, &pidfile).await;
            let preexisting = adb
                .run_for_device(&serial2, &["shell", &su_root_cmd("pidof tcpdump")])
                .await
                .map(|out| parse_pids(&out.stdout))
                .unwrap_or_default();

            // 4. BPF 过滤：只抓 TCP，排除 adb 端口 5555（无线调试反馈环
            //    防护：桌面↔设备的 adb 流量不是监控对象，且 exec-out 数据
            //    流本身量大——真机实测排除后 45 秒抓包 0 条 5555 流量）。
            //    接口名先校验字符集（只允许字母数字._-，来自 ip addr 解析
            //    或用户下拉选择；BPF 串为代码固定值，无用户输入注入面）
            if !interface.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-') {
                let _ = this.update(cx, |svc, cx| {
                    svc.set_status(format!("非法接口名：{interface}"), true);
                    cx.emit(MonitorEvent::Changed);
                });
                return;
            }
            let bpf = "tcp and not port 5555";

            // 5. 启动流式抓包：
            //    - `echo $$ > pidfile; exec tcpdump ...`——exec 换进程后 PID
            //      不变，pidfile 精确记录 tcpdump 的 PID（真机验证一致）；
            //    - 设备端 2>/dev/null——stderr 文本会污染 stdout 二进制流
            //      （真机踩坑，见 root_capture.rs 头注释）
            let device_cmd = format!(
                "echo $$ > {pidfile}; exec tcpdump -i {interface} -U -w - -s 0 '{bpf}' 2>/dev/null"
            );
            // su_root_cmd 用单引号包裹 → `$$` 由内层 sh -c 展开为 sh 自身 PID
            // （exec 后不变 = tcpdump PID），不被 adb 外层 shell 提前展开
            let su_cmd = su_root_cmd(&device_cmd);
            let spawned = this.update(cx, |svc, _| {
                // 与 LogcatService 同模式：显式 -s serial（约束 3.1-8）
                svc.adb.spawn_streaming(&["-s", &serial2, "exec-out", &su_cmd])
            });
            let (handle, receiver) = match spawned {
                Ok(Ok(pair)) => pair,
                Ok(Err(err)) => {
                    let _ = this.update(cx, |svc, cx| {
                        svc.set_status(format!("启动抓包失败：{err}"), true);
                        cx.emit(MonitorEvent::Changed);
                    });
                    return;
                }
                Err(_) => return, // 服务已释放
            };

            // 6. 会话登记（句柄 + PID 快照）
            let registered = this.update(cx, |svc, cx| {
                if svc.consumer_generation != gen {
                    return false; // 启动过程中已停止：立即杀进程
                }
                svc.tcpdump_session = Some(TcpdumpSession {
                    handle,
                    preexisting_pids: preexisting.clone(),
                    serial: serial2.clone(),
                    pidfile: pidfile.clone(),
                    stderr_tail: String::new(),
                });
                svc.monitoring_serial = Some(serial2.clone());
                svc.set_status(
                    format!("Root 抓包中：{serial2} 接口 {interface}（被动捕获，不改防火墙；MQTT 端口 {}）",
                        if mqtt_ports.is_empty() { "1883".to_string() } else {
                            mqtt_ports.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",") + ",1883"
                        }),
                    false,
                );
                cx.emit(MonitorEvent::Changed);
                true
            });
            let registered = registered.unwrap_or(false);
            if !registered {
                return;
            }

            // 7. 消费任务：pcap 字节 → 管线 → 记录入库（数据驱动）
            let mut receiver = receiver;
            let mut pipeline = RootCapturePipeline::new(mqtt_ports);
            loop {
                let stale = match receiver.next().await {
                    Some(StreamChunk::Stdout(bytes)) => {
                        let records = pipeline.feed(&bytes);
                        let stats = pipeline.stats;
                        let has_records = !records.is_empty();
                        this.update(cx, |svc, cx| {
                            if svc.consumer_generation != gen {
                                return true;
                            }
                            for r in records {
                                svc.push_record(r);
                            }
                            if stats.pcap_malformed > 0 {
                                svc.set_status(
                                    "抓包数据流被污染（pcap 损坏计数非零）——已停止解析，请重新启动抓包",
                                    true,
                                );
                            }
                            if has_records || stats.pcap_malformed > 0 {
                                cx.emit(MonitorEvent::Changed);
                            }
                            false
                        })
                        .unwrap_or(true)
                    }
                    Some(StreamChunk::Stderr(bytes)) => {
                        // su/tcpdump 报错（如权限被拒）：收集尾部供停止时展示
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        this.update(cx, |svc, _| {
                            if let Some(s) = svc.tcpdump_session.as_mut() {
                                s.stderr_tail.push_str(&text);
                                if s.stderr_tail.len() > 4096 {
                                    let drain = s.stderr_tail.len() - 4096;
                                    s.stderr_tail.drain(..drain);
                                }
                            }
                            false
                        })
                        .unwrap_or(true)
                    }
                    Some(StreamChunk::Exit(code)) => {
                        // 抓包进程退出（设备断开/su 被拒/被外部 kill）
                        let flushed = pipeline.finish_all();
                        this.update(cx, |svc, cx| {
                            if svc.consumer_generation != gen {
                                return true;
                            }
                            for r in flushed {
                                svc.push_record(r);
                            }
                            let stderr_tail = svc
                                .tcpdump_session
                                .as_ref()
                                .map(|s| s.stderr_tail.clone())
                                .unwrap_or_default();
                            // 会话终结：清理登记（stop_tcpdump_sync 会做差集杀）
                            svc.tcpdump_exited(code, stderr_tail, cx);
                            true // 消费循环结束
                        })
                        .unwrap_or(true)
                    }
                    None => true, // channel 关闭
                };
                if stale {
                    break;
                }
            }
        })
        .detach();
    }

    /// 抓包进程已退出（消费任务 Exit 分支回调）：清理会话 + 状态如实。
    fn tcpdump_exited(&mut self, code: Option<i32>, stderr_tail: String, cx: &mut Context<Self>) {
        if let Some(session) = self.tcpdump_session.take() {
            // 本地 adb 进程善后（大概率已随设备端退出而结束；kill 幂等）
            session.handle.kill();
            // 设备端清理：pidfile 精确 kill（杀本地 adb 不杀设备端 tcpdump，
            // 真机实证），差集兜底
            let serial = session.serial.clone();
            let pidfile = session.pidfile.clone();
            let preexisting = session.preexisting_pids.clone();
            let adb = self.adb.clone();
            cx.spawn(async move |_, _| {
                cleanup_tcpdump(&adb, &serial, &pidfile, &preexisting).await;
            })
            .detach();
        }
        self.monitoring_serial = None;
        let explain = match code {
            Some(0) | None => "Root 抓包已结束".to_string(),
            Some(c) => {
                let tail = stderr_tail.trim();
                if tail.is_empty() {
                    format!("Root 抓包进程退出（码 {c}）")
                } else {
                    // 外部错误原文保留 + 中文说明（约束 3.3-5）
                    format!("Root 抓包进程退出（码 {c}）：{tail}")
                }
            }
        };
        let is_error = !matches!(code, Some(0) | None);
        self.set_status(explain, is_error);
        cx.emit(MonitorEvent::Changed);
    }

    /// 停止监控：按当前模式分派清理（代理恢复 / 抓包进程差集清理）。
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.tcpdump_session.is_some() {
            self.stop_tcpdump(cx);
            return;
        }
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

    /// 停止 Root 抓包：kill 本地 adb + 设备端清理（pidfile 精确 kill 优先，
    /// PID 差集兜底——真机实证：杀本地 adb 不会杀设备端 tcpdump，SIGPIPE
    /// 也不触发，设备端进程必须显式 kill）。
    fn stop_tcpdump(&mut self, cx: &mut Context<Self>) {
        self.consumer_generation += 1;
        let Some(session) = self.tcpdump_session.take() else {
            return;
        };
        session.handle.kill();
        let serial = session.serial.clone();
        let pidfile = session.pidfile.clone();
        let preexisting = session.preexisting_pids.clone();
        self.monitoring_serial = None;
        self.set_status("正在停止抓包并清理设备端进程…", false);
        cx.emit(MonitorEvent::Changed);

        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let killed = cleanup_tcpdump(&adb, &serial, &pidfile, &preexisting).await;
            let _ = this.update(cx, |svc, cx| {
                tracing::info!("Root 抓包已停止：{serial}（设备端清理 {killed} 个进程）");
                svc.set_status(
                    "监控已停止（被动抓包不改设备网络配置，无需恢复）",
                    false,
                );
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

    /// 导出 CA 证书到本地并自动推送到设备固定目录 `/sdcard/Download`
    /// （用户 2026-12-25 需求：无需再手动经文件管理上传）。
    /// 流程：确保 CA 已生成/加载 → 写本地文件 → 异步 `adb push` 到
    /// `CA_REMOTE_PATH` → 发出 `MonitorEvent::CaInstallDone` 由 UI 通知。
    /// CA 未初始化也会先生成（无需先启动监控）。
    pub fn install_ca_cert(
        &mut self,
        serial: String,
        local_dest: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let export_result = (|| -> Result<(), String> {
            let ca = self.ensure_ca()?;
            if let Some(parent) = local_dest.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| format!("创建本地导出目录失败：{err}"))?;
                }
            }
            std::fs::write(&local_dest, ca.ca_cert_pem().as_bytes())
                .map_err(|err| format!("写入本地 CA 证书失败：{err}"))
        })();
        if let Err(err) = export_result {
            cx.emit(MonitorEvent::CaInstallDone {
                local: local_dest,
                remote: CA_REMOTE_PATH.to_string(),
                error: Some(err),
            });
            return;
        }
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let local_str = local_dest.to_string_lossy().to_string();
            let push_result = adb
                .run_for_device(&serial, &["push", &local_str, CA_REMOTE_PATH])
                .await
                .map(|_| ())
                .map_err(|err| format!("推送 CA 证书到设备失败：{err}"));
            let _ = this.update(cx, |_svc, cx| {
                cx.emit(MonitorEvent::CaInstallDone {
                    local: local_dest,
                    remote: CA_REMOTE_PATH.to_string(),
                    error: push_result.err(),
                });
            });
        })
        .detach();
    }

    // ---- Root 能力探测（M4 用；本阶段仅探测展示，D-033 不改防火墙）----

    /// 探测设备 Root 采集能力（su/tcpdump/iptables/接口）。异步。
    pub fn probe_capability(&mut self, serial: String, cx: &mut Context<Self>) {
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            // su 可用性（su 0 sh -c 通吃 Magisk/AOSP，返工 R4）
            let su = adb
                .run_for_device(&serial, &["shell", &su_root_cmd("id")])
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
                .run_for_device(&serial, &["shell", "ip -o -4 addr show"])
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
        let seq = self.next_seq;
        self.next_seq += 1;
        self.records.push_front((seq, record));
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
        // 应用退出兜底（约束 3.4-5）：
        // - 代理模式：停代理线程与监听 socket；
        // - Root 模式：kill 本地 adb exec-out 进程。**真机实证：杀本地
        //   adb 不会杀设备端 tcpdump（SIGPIPE 也不触发）**——Drop 无 cx
        //   跑不了异步任务，故此处做一次**同步有界**的设备端清理（单条
        //   adb shell 按 pidfile kill+删除，最长等 3 秒，与 save_on_close
        //   同步保存配置同性质）；双保险：下次启动 cleanup_stale_pidfile
        //   还会回收任何残留（如本次清理超时）。
        if let Some(mut proxy) = self.proxy.take() {
            proxy.stop();
        }
        if let Some(session) = self.tcpdump_session.take() {
            session.handle.kill();
            sync_kill_tcpdump_by_pidfile(&self.adb, &session.serial, &session.pidfile);
        }
    }
}

/// 回放本地 pcap 文件 → CaptureRecord 列表（纯函数，后台执行器运行，可单测）。
///
/// 与实时抓包完全同构：RootCapturePipeline 不关心字节来源（tcpdump stdout
/// 还是本地文件），pcap 全局头/记录头格式一致；记录时间戳是文件内抓包时刻
/// （非回放时刻），来源标注 CaptureMode::FileReplay 诚实区分。
/// 错误分类中文提示（约束 3.3-5）：文件不存在/无权限/魔数不符（非 pcap，
/// 如 pcapng——本工具抓包只产经典 pcap 格式）。
fn replay_pcap_file(
    path: &Path,
    mqtt_ports: &[u16],
) -> Result<(Vec<CaptureRecord>, PipelineStats), String> {
    use std::io::{Read, Seek};

    let path_text = path.display().to_string();
    let metadata = std::fs::metadata(path).map_err(|e| {
        format!("无法读取文件 {path_text}：{e}（请确认文件存在且有读取权限）")
    })?;
    if !metadata.is_file() {
        return Err(format!("{path_text} 不是文件"));
    }
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("打开文件失败 {path_text}：{e}"))?;

    // 魔数预检：经典 pcap 四种字节序/精度变体（与 PcapStreamParser 判定
    // 一致）。pcapng（0x0A0D0D0A）等其它格式明确拒绝——本工具抓包导出
    // 的是经典 pcap，Wireshark 也可另存为该格式
    let mut magic = [0u8; 4];
    if file.read_exact(&mut magic).is_ok() {
        let m = u32::from_le_bytes(magic);
        if !matches!(m, 0xA1B2C3D4 | 0xD4C3B2A1 | 0xA1B23C4D | 0x4D3CB2A1) {
            return Err(format!(
                "{path_text} 不是本工具支持的 pcap 文件（魔数不符；pcapng 等其它格式请先用 \
                 Wireshark 另存为 pcap）"
            ));
        }
    } else {
        return Err(format!("{path_text} 文件过小，不是有效的 pcap 文件"));
    }
    file.rewind()
        .map_err(|e| format!("读取文件失败 {path_text}：{e}"))?;

    let mut pipeline =
        RootCapturePipeline::with_mode(mqtt_ports.to_vec(), CaptureMode::FileReplay);
    let mut records = Vec::new();
    let mut buf = vec![0u8; REPLAY_READ_CHUNK];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取文件失败 {path_text}：{e}"))?;
        if n == 0 {
            break;
        }
        records.extend(pipeline.feed(&buf[..n]));
    }
    records.extend(pipeline.finish_all());
    tracing::info!(
        "pcap 回放解析完成：{path_text} → {} 条记录（IP 报文 {}，TCP 段 {}，损坏 {}）",
        records.len(),
        pipeline.stats.ip_packets,
        pipeline.stats.tcp_segments,
        pipeline.stats.pcap_malformed
    );
    Ok((records, pipeline.stats))
}

/// 同步有界的设备端 tcpdump 清理（Drop 专用：无 cx/executor，用
/// std::process::Command 直发；try_wait 轮询上限 3 秒防 adb 异常卡退出）。
fn sync_kill_tcpdump_by_pidfile(adb: &AdbService, serial: &str, pidfile: &str) {
    let Some(adb_path) = adb.adb_path() else {
        return;
    };
    // 单条设备端命令：按 pidfile 精确 kill + 删除 pidfile（$(cat) 由内层
    // sh -c 展开；pidfile 路径由 tcpdump_pidfile_path 生成，字符集已限）
    let inner = format!("kill $(cat {pidfile} 2>/dev/null) 2>/dev/null; rm -f {pidfile}");
    let cmd_str = su_root_cmd(&inner);
    let child = std::process::Command::new(&adb_path)
        .args(["-s", serial, "shell", &cmd_str])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return;
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > std::time::Duration::from_secs(3) {
                    let _ = child.kill();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(_) => break,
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

/// 解析 `ip -o -4 addr show` 输出的**有 IPv4 地址**的接口名（按出现顺序）。
/// 用 -4 addr 而非 link show：只列真正承载 IPv4 流量的数据接口，天然排除
/// lo（127.0.0.1）与 dummy0 等无地址虚拟接口——后者会抓到零流量（真机实测
/// 踩坑：link show 下 dummy0 排在 eth0 前被误选，抓包无任何数据）。
fn parse_interfaces(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            // 格式：3: eth0    inet 172.16.14.9/24 brd ... scope global eth0\ ...
            let after_idx = line.split_once(": ")?;
            let rest = after_idx.1.trim_start();
            let name = rest.split_whitespace().next()?.trim();
            // 只保留 inet 行（-4 已保证），并过滤回环
            if !rest.contains("inet ") || name.is_empty() || name == "lo" {
                return None;
            }
            // 过滤 127.0.0.0/8 回环地址（保险，lo 已按名过滤）
            if let Some((_, addr_part)) = rest.split_once("inet ") {
                let addr = addr_part.split_whitespace().next().unwrap_or("");
                if addr.starts_with("127.") {
                    return None;
                }
            }
            Some(name.to_string())
        })
        .collect()
}

/// 解析 `pidof tcpdump` 输出（空格分隔的 PID 列表，可能有多个实例）。
fn parse_pids(output: &str) -> Vec<u32> {
    output
        .split_whitespace()
        .filter_map(|tok| tok.parse::<u32>().ok())
        .collect()
}

/// 清理 stale pidfile（启动前调用）：上次应用崩溃/强杀遗留的孤儿
/// tcpdump 按 pidfile 精确回收（真机实证：杀本地 adb 不杀设备端 tcpdump，
/// SIGPIPE 也不触发——孤儿只能显式 kill；pidfile 保证只杀本工具自建的）。
async fn cleanup_stale_pidfile(adb: &AdbService, serial: &str, pidfile: &str) {
    let out = adb
        .run_for_device(serial, &["shell", &su_root_cmd(&format!("cat {pidfile} 2>/dev/null"))])
        .await;
    if let Ok(out) = out {
        let pids = parse_pids(&out.stdout);
        if !pids.is_empty() {
            let inner = format!(
                "kill {} 2>/dev/null; rm -f {pidfile}",
                pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" ")
            );
            let cmd = su_root_cmd(&inner);
            let _ = adb.run_for_device(serial, &["shell", &cmd]).await;
            tracing::info!("已清理上次抓包残留进程：{pids:?}（pidfile {pidfile}）");
        }
    }
}

/// 设备端 tcpdump 清理（停止/异常退出用）：
/// 1. pidfile 精确 kill（本工具自建的 tcpdump，`echo $$` 记录）+ 删 pidfile；
/// 2. PID 差集兜底（pidfile 缺失时——如 su 拒绝写 /data/local/tmp）：
///    只杀启动后新增的 PID，不碰启动前已存在的其它工具进程（「只删自建」）。
///
/// 返回实际发出 kill 的进程数。
async fn cleanup_tcpdump(adb: &AdbService, serial: &str, pidfile: &str, preexisting: &[u32]) -> usize {
    let mut killed = 0usize;
    // 1. pidfile 精确清理
    let out = adb
        .run_for_device(serial, &["shell", &su_root_cmd(&format!("cat {pidfile} 2>/dev/null"))])
        .await;
    let pidfile_pids = out.map(|o| parse_pids(&o.stdout)).unwrap_or_default();
    if !pidfile_pids.is_empty() {
        let list = pidfile_pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" ");
        let cmd = su_root_cmd(&format!("kill {list} 2>/dev/null; rm -f {pidfile}"));
        if adb.run_for_device(serial, &["shell", &cmd]).await.is_ok() {
            killed += pidfile_pids.len();
        }
    }
    // 2. 差集兜底（只杀 pidfile 之外的新增进程；preexisting 与已杀的不动）
    let current = adb
        .run_for_device(serial, &["shell", &su_root_cmd("pidof tcpdump")])
        .await
        .map(|out| parse_pids(&out.stdout))
        .unwrap_or_default();
    for pid in current {
        if preexisting.contains(&pid) || pidfile_pids.contains(&pid) {
            continue;
        }
        let cmd = su_root_cmd(&format!("kill {pid}"));
        if adb.run_for_device(serial, &["shell", &cmd]).await.is_ok() {
            killed += 1;
        }
    }
    killed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 接口解析_只取有ipv4的数据接口() {
        // `ip -o -4 addr show` 真机输出形态：lo 有 127.0.0.1、dummy0 无 inet 行
        let output = "1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever\n\
                      3: eth0    inet 172.16.14.9/24 brd 172.16.14.255 scope global eth0\\       valid_lft forever\n\
                      9: wlan0    inet 192.168.48.123/24 brd 192.168.48.255 scope global wlan0\\       valid_lft forever\n";
        let ifs = parse_interfaces(output);
        assert_eq!(ifs, vec!["eth0".to_string(), "wlan0".to_string()]);
        assert!(!ifs.contains(&"lo".to_string()), "回环（127.）应过滤");
    }

    #[test]
    fn 接口解析_dummy0无地址被排除() {
        // 回归（真机踩坑）：dummy0 在 link show 下排 eth0 前被误选、抓到零流量；
        // -4 addr show 下它无 inet 行 → 天然排除，eth0 成为首选
        let output = "2: dummy0    inet 172.16.99.1/24 scope global dummy0\\\n\
                      3: eth0    inet 172.16.14.9/24 scope global eth0\\\n";
        let ifs = parse_interfaces(output);
        // dummy0 若真有 IPv4 会保留（它此时确实承载流量）；关键是顺序按出现
        assert!(ifs.contains(&"eth0".to_string()));
        // 无 inet 行的接口（link show 残留形态）不会出现
        let no_inet = "5: dummy0: <BROADCAST,NOARP> mtu 1500\n3: eth0    inet 10.0.0.5/24 scope global eth0\n";
        assert_eq!(parse_interfaces(no_inet), vec!["eth0".to_string()]);
    }

    #[test]
    fn pidof解析_空格分隔多值() {
        assert_eq!(parse_pids("1234 5678\n"), vec![1234u32, 5678]);
        assert_eq!(parse_pids("  999  "), vec![999u32]);
        assert!(parse_pids("").is_empty());
        assert!(parse_pids("no such process\n").is_empty(), "非数字应忽略");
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

    // ---- pcap 文件回放（M5） ----

    /// 构造最小 pcap 文件字节（全局头 + 一对明文 HTTP 请求/响应帧）。
    fn sample_pcap_bytes() -> Vec<u8> {
        fn tcp_frame(sport: u16, dport: u16, seq: u32, flags: u8, payload: &[u8]) -> Vec<u8> {
            let src = [172u8, 16, 14, 9];
            let dst = [172u8, 16, 14, 170];
            let mut tcp = Vec::new();
            tcp.extend_from_slice(&sport.to_be_bytes());
            tcp.extend_from_slice(&dport.to_be_bytes());
            tcp.extend_from_slice(&seq.to_be_bytes());
            tcp.extend_from_slice(&0u32.to_be_bytes());
            tcp.push(0x50);
            tcp.push(flags);
            tcp.extend_from_slice(&8192u16.to_be_bytes());
            tcp.extend_from_slice(&0u16.to_be_bytes());
            tcp.extend_from_slice(&0u16.to_be_bytes());
            tcp.extend_from_slice(payload);
            let total = 20 + tcp.len();
            let mut ip = vec![0x45, 0];
            ip.extend_from_slice(&(total as u16).to_be_bytes());
            ip.extend_from_slice(&[0, 0, 0, 0, 64, 6, 0, 0]);
            ip.extend_from_slice(&src);
            ip.extend_from_slice(&dst);
            ip.extend_from_slice(&tcp);
            let mut frame = vec![0xff; 6];
            frame.extend_from_slice(&[0x11; 6]);
            frame.extend_from_slice(&0x0800u16.to_be_bytes());
            frame.extend_from_slice(&ip);
            frame
        }
        let req = b"GET /replay-test HTTP/1.1\r\nHost: a.b\r\n\r\n";
        let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let packets = [
            tcp_frame(33100, 80, 10, 0x18, req),
            tcp_frame(33100, 80, 10, 0x11, b""), // FIN（服务端帧序简化：同 src 触发配对冲刷）
        ];
        let mut out = Vec::new();
        out.extend_from_slice(&0xA1B2C3D4u32.to_le_bytes());
        out.extend_from_slice(&[2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&65535u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        for (i, pkt) in packets.iter().enumerate() {
            out.extend_from_slice(&(1_700_000_000u32 + i as u32).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(pkt);
        }
        let _ = resp; // 响应帧略：验证请求无响应也如实入库（与 domain 测试同语义）
        out
    }

    /// 测试用临时文件路径（唯一名，测试结束删除）。
    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "adbdesk_test_{}_{}_{}.pcap",
            name,
            std::process::id(),
            crate::domain::net_capture::now_unix_secs()
        ))
    }

    #[test]
    fn 回放_合法pcap产出filereplay记录() {
        let path = temp_path("ok");
        std::fs::write(&path, sample_pcap_bytes()).unwrap();
        let result = replay_pcap_file(&path, &[1883]);
        let _ = std::fs::remove_file(&path);
        let (records, stats) = result.expect("合法 pcap 应解析成功");
        assert!(!records.is_empty(), "应至少解析出 1 条 HTTP 记录");
        assert!(records.iter().all(|r| r.mode() == CaptureMode::FileReplay));
        assert_eq!(stats.pcap_malformed, 0);
        match &records[0] {
            CaptureRecord::Http(h) => {
                assert!(h.url.contains("/replay-test"));
                // 时间戳来自 pcap 记录头（抓包时刻），非回放时刻
                assert_eq!(h.timestamp_unix, 1_700_000_000);
            }
            other => panic!("应为 HTTP 记录：{other:?}"),
        }
    }

    #[test]
    fn 回放_非pcap魔数拒绝并中文提示() {
        let path = temp_path("bad");
        // pcapng 魔数（0x0A0D0D0A）——明确拒绝并给出可操作的中文提示
        std::fs::write(&path, [0x0Au8, 0x0D, 0x0D, 0x0A, 0x1A, 0x2B, 0x3C, 0x4D]).unwrap();
        let result = replay_pcap_file(&path, &[]);
        let _ = std::fs::remove_file(&path);
        let err = result.expect_err("非 pcap 应拒绝");
        assert!(err.contains("不是本工具支持的 pcap 文件"), "实际：{err}");
        assert!(err.contains("Wireshark"), "应给出可操作提示：{err}");
    }

    #[test]
    fn 回放_文件不存在中文提示() {
        let path = temp_path("missing_never_created");
        let err = replay_pcap_file(&path, &[]).expect_err("不存在的文件应报错");
        assert!(err.contains("请确认文件存在"), "实际：{err}");
    }

    #[test]
    fn 回放_空文件拒绝() {
        let path = temp_path("empty");
        std::fs::write(&path, []).unwrap();
        let result = replay_pcap_file(&path, &[]);
        let _ = std::fs::remove_file(&path);
        let err = result.expect_err("空文件应拒绝");
        assert!(err.contains("文件过小"), "实际：{err}");
    }
}
