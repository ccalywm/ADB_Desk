// ProxyServer：桌面端 HTTP/HTTPS 代理（第十一阶段 M1+M2，D-032）。
//
// 线程模型（关键决策）：代理用**独立 std 阻塞线程**，不跑在 gpui 的 smol
// 后台执行器上——长驻代理任务若占用 smol 线程池会饿死 ADB 命令等异步任务。
// accept 线程 + 每连接一个 std 线程（并发上限信号量防失控）；捕获记录经
// **有界 async-channel** 回传 gpui task（满则阻塞代理线程 = 天然背压，
// 总指令「高频必须背压+缓冲上限」），数据驱动零轮询。
//
// 采集能力边界（总指令 5.3，UI 必须明示）：
// - Standard 模式仅捕获遵循系统 HTTP 代理的流量；原生 socket/直连 TCP 不经代理；
// - HTTPS 经 CONNECT + MITM（rustls 服务端用 CertAuthority 按 SNI 动态签发叶子
//   证书，rustls 客户端连真实服务器）；
// - **Android 7+ 用户 CA 默认不被 app 信任** → 多数生产 app 的 HTTPS 无法解密，
//   只记录 CONNECT 隧道元数据（SNI/目标/时长），归类 CapturedNotDecrypted；
// - Certificate Pinning → 握手失败归类 PinningFailed/HandshakeFailed；
// - 绝不把加密数据伪装成明文（decrypt 状态如实标注）。
//
// 生命周期：stop() 置 shutdown 标志 + 关闭监听 socket（accept 线程退出）；
// 活跃连接线程设了读写超时，超时自然结束；Drop 调 stop（约束 3.4-5）。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::domain::net_capture::{
    content_length, header_get, is_chunked, mask_capture_headers, now_unix_secs,
    parse_request_head, parse_response_head, rebuild_url, CaptureMode, CaptureRecord,
    DecryptStatus, HttpCapture, TlsMeta, REQUEST_HEAD_LIMIT,
};
use crate::services::cert_authority::CertAuthority;

/// 连接读写超时（阻塞线程不能无限等待；也是「取消后连接自然结束」的上限）。
const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// 并发连接上限（超出拒绝新连接，防线程失控；总指令背压要求）。
const MAX_CONCURRENT_CONNS: usize = 64;

/// 单条 HTTP 消息体上限（防超大响应撑爆内存；总指令「大 Body 限制」）。
const MAX_BODY: usize = 32 * 1024 * 1024;

/// 代理统计（UI 展示；原子计数，代理线程写、UI 线程读）。
/// 代理统计（代理线程独占写、UI 线程读；仅 active_conns——
/// 记录类计数由服务层在入库时统计，避免双写不一致）。
#[derive(Debug, Default)]
pub struct ProxyStats {
    /// 当前活跃连接数
    pub active_conns: AtomicUsize,
}

/// 代理服务器控制器。
pub struct ProxyServer {
    /// 监听端口
    port: u16,
    /// 停止标志（accept 线程与连接线程轮询）
    shutdown: Arc<AtomicBool>,
    /// accept 线程句柄
    accept_thread: Option<std::thread::JoinHandle<()>>,
    /// 统计
    stats: Arc<ProxyStats>,
}

impl ProxyServer {
    /// 启动代理：绑定端口（0 = 系统分配）+ accept 线程。
    /// record_tx 为有界 channel 发送端（满则代理线程阻塞 = 背压）。
    ///
    /// 绑 0.0.0.0（全部接口）：被监控设备是独立主机，需经桌面端的局域网 IP
    /// （NetworkMonitorService::local_ip_for_device 算出）访问代理——绑
    /// 127.0.0.1 时设备永远连不上（真机实测前置核查发现）。
    pub fn start(
        ca: Arc<CertAuthority>,
        record_tx: async_channel::Sender<CaptureRecord>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", 0))?;
        let port = listener.local_addr()?.port();
        let shutdown = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(ProxyStats::default());

        let shutdown_thread = shutdown.clone();
        let stats_thread = stats.clone();
        let accept_thread = std::thread::Builder::new()
            .name("adbdesk-proxy-accept".to_string())
            .spawn(move || {
                accept_loop(listener, ca, record_tx, shutdown_thread, stats_thread);
            })?;

        tracing::info!("网络监控代理已启动：0.0.0.0:{port}（全部接口）");
        Ok(Self {
            port,
            shutdown,
            accept_thread: Some(accept_thread),
            stats,
        })
    }

    /// 监听端口（设置设备代理用）。
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 统计快照。
    pub fn stats(&self) -> Arc<ProxyStats> {
        self.stats.clone()
    }

    /// 停止代理（置标志 + 关监听；活跃连接超时自然结束）。
    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // 关闭监听 socket 让 accept 立即返回错误退出：连一个空连接唤醒 accept
        if let Ok(sock) = TcpStream::connect(("127.0.0.1", self.port)) {
            let _ = sock;
        }
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        tracing::info!("网络监控代理已停止：端口 {}", self.port);
    }
}

impl Drop for ProxyServer {
    fn drop(&mut self) {
        // 应用退出/服务释放时确保代理停止（约束 3.4-5）
        self.stop();
    }
}

/// accept 主循环（独立线程）。
fn accept_loop(
    listener: TcpListener,
    ca: Arc<CertAuthority>,
    record_tx: async_channel::Sender<CaptureRecord>,
    shutdown: Arc<AtomicBool>,
    stats: Arc<ProxyStats>,
) {
    // accept 阻塞，用短超时轮询 shutdown 标志（仅 accept 层，非数据采集轮询）
    listener
        .set_nonblocking(false)
        .unwrap_or_default();
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(s) => s,
            Err(_) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                continue;
            }
        };
        // 并发上限：超出直接关闭（背压）
        if stats.active_conns.load(Ordering::SeqCst) >= MAX_CONCURRENT_CONNS {
            tracing::warn!("代理并发连接达上限 {MAX_CONCURRENT_CONNS}，拒绝新连接");
            let _ = stream;
            continue;
        }
        stats.active_conns.fetch_add(1, Ordering::SeqCst);
        let ca = ca.clone();
        let tx = record_tx.clone();
        let shutdown_conn = shutdown.clone();
        let stats_conn = stats.clone();
        // 每连接一个 std 线程（阻塞 IO；不占 gpui smol 执行器）
        let _ = std::thread::Builder::new()
            .name("adbdesk-proxy-conn".to_string())
            .spawn(move || {
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                let peer = stream.peer_addr().ok();
                handle_connection(stream, peer, ca, tx, shutdown_conn);
                stats_conn.active_conns.fetch_sub(1, Ordering::SeqCst);
            });
    }
    tracing::info!("代理 accept 循环退出");
}

/// 处理单个客户端连接：区分明文 HTTP 与 CONNECT 隧道。
fn handle_connection(
    mut stream: TcpStream,
    peer: Option<SocketAddr>,
    ca: Arc<CertAuthority>,
    record_tx: async_channel::Sender<CaptureRecord>,
    shutdown: Arc<AtomicBool>,
) {
    // 读首个请求头判断类型
    let mut head_buf = Vec::new();
    match read_request_head(&mut stream, &mut head_buf) {
        Ok(Some(head)) => {
            if head.method.eq_ignore_ascii_case("CONNECT") {
                handle_connect(stream, peer, head.target, ca, record_tx, shutdown);
            } else {
                handle_plain_http(stream, peer, head, &mut head_buf, record_tx, shutdown);
            }
        }
        Ok(None) => {
            // 连接关闭/无数据：忽略
        }
        Err(err) => {
            tracing::debug!("读取代理请求头失败：{err}");
        }
    }
}

/// 解析出的请求头（首行 + headers + 已读入缓冲的字节数）。
struct RequestHead {
    method: String,
    target: String,
    headers: crate::domain::net_capture::HeaderList,
    /// head 在缓冲中的结束偏移
    head_len: usize,
}

/// 从流读取请求头到 buf（流式累积直到 httparse Complete 或超限）。
/// 返回 None = 对端在发送完整头前关闭。
fn read_request_head(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
) -> std::io::Result<Option<RequestHead>> {
    let mut tmp = [0u8; 4096];
    loop {
        if let Some(head) = parse_request_head(buf) {
            return Ok(Some(RequestHead {
                method: head.method,
                target: head.target,
                headers: head.headers,
                head_len: head.head_len,
            }));
        }
        if buf.len() > REQUEST_HEAD_LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "请求头超过 64KB 上限",
            ));
        }
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None); // EOF
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

/// 明文 HTTP 代理（Standard 模式对 http:// 请求；请求行为绝对 URL）。
fn handle_plain_http(
    mut client: TcpStream,
    peer: Option<SocketAddr>,
    head: RequestHead,
    head_buf: &mut Vec<u8>,
    record_tx: async_channel::Sender<CaptureRecord>,
    shutdown: Arc<AtomicBool>,
) {
    let started = Instant::now();
    let timestamp = now_unix_secs();
    // 读完整个请求体（head_buf 里 head_len 之后是 body 起始）
    let (req_body, req_body_bytes) = match read_body(&mut client, &head.headers, head_buf, head.head_len) {
        Ok((body, raw)) => (body, raw),
        Err(err) => {
            tracing::debug!("读取明文请求体失败：{err}");
            return;
        }
    };
    let _ = &req_body_bytes;

    // 解析目标 URL（绝对形态）→ host:port
    let (url, host, path) = rebuild_url(&head.target, &head.headers, false);
    let (upstream_host, upstream_port) = split_host_port(&host, 80);

    // 连接上游并转发（重建为 origin-form 请求）
    let forward_result = upstream_host.parse::<std::net::IpAddr>().ok();
    let _ = forward_result;
    let addr = format!("{upstream_host}:{upstream_port}");
    let mut upstream = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(err) => {
            let _ = send_502(&mut client);
            record_http(
                &record_tx,
                timestamp,
                &head.method,
                &url,
                &host,
                &path,
                &head.headers,
                req_body.as_deref(),
                None,
                &[],
                None,
                started.elapsed(),
                false,
                DecryptStatus::Decrypted,
                peer,
                Some(format!("上游连接失败：{err}")),
            );
            return;
        }
    };
    let _ = upstream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = upstream.set_write_timeout(Some(IO_TIMEOUT));

    // 重建 origin-form 请求转发（去掉代理特有的绝对 URL 与 Proxy-Connection）
    if let Err(err) = forward_request(&mut upstream, &head, &upstream_host, req_body.as_deref()) {
        tracing::debug!("转发明文请求失败：{err}");
        let _ = send_502(&mut client);
        return;
    }

    // 读上游响应
    let mut resp_buf = Vec::new();
    match read_response(&mut upstream, &mut resp_buf) {
        Ok(Some((resp_head, resp_body))) => {
            // 回写客户端（原样字节）
            let _ = client.write_all(&resp_buf);
            let _ = client.flush();
            record_http(
                &record_tx,
                timestamp,
                &head.method,
                &url,
                &host,
                &path,
                &head.headers,
                req_body.as_deref(),
                Some(resp_head.status),
                &resp_head.headers,
                resp_body.as_deref(),
                started.elapsed(),
                false,
                DecryptStatus::Decrypted,
                peer,
                None,
            );
        }
        Ok(None) => {
            tracing::debug!("上游无响应");
        }
        Err(err) => {
            tracing::debug!("读取上游响应失败：{err}");
        }
    }
    let _ = shutdown;
}

/// CONNECT 隧道：MITM 解密（M2）或仅记录元数据（无法解密时）。
fn handle_connect(
    mut client: TcpStream,
    peer: Option<SocketAddr>,
    target: String,
    ca: Arc<CertAuthority>,
    record_tx: async_channel::Sender<CaptureRecord>,
    shutdown: Arc<AtomicBool>,
) {
    let started = Instant::now();
    let timestamp = now_unix_secs();
    let (sni_host, port) = split_host_port(&target, 443);

    // 回 200 建立隧道（此后客户端在此连接上发起 TLS 握手）
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }
    let _ = client.flush();

    // 尝试 MITM：rustls 服务端（CA 按 SNI 签发叶子）
    match mitm_relay(client, peer, &sni_host, port, ca, &record_tx, timestamp, &shutdown) {
        MitmOutcome::Decrypted => {}
        MitmOutcome::NotDecrypted { note, sni } => {
            // TLS 握手失败/客户端不信任 CA：记录隧道元数据（不冒充明文）
            record_tls_meta(
                &record_tx,
                timestamp,
                sni.as_deref(),
                &target,
                started.elapsed(),
                None,
                None,
                CaptureMode::Proxy,
                DecryptStatus::CertUntrusted,
                Some(note),
            );
        }
        MitmOutcome::HandshakeFailed { note, sni, tls_version } => {
            record_tls_meta(
                &record_tx,
                timestamp,
                sni.as_deref(),
                &target,
                started.elapsed(),
                tls_version.as_deref(),
                None,
                CaptureMode::Proxy,
                DecryptStatus::HandshakeFailed,
                Some(note),
            );
        }
    }
}

/// MITM 结果分类（决定记录形态，总指令 5.4 七分类）。
enum MitmOutcome {
    /// 成功解密并转发了至少一个请求
    Decrypted,
    /// 客户端 TLS 握手未用我们的证书（不受信任/Pinning），只拿到 SNI
    NotDecrypted { note: String, sni: Option<String> },
    /// 握手层失败
    HandshakeFailed {
        note: String,
        sni: Option<String>,
        tls_version: Option<String>,
    },
}

/// MITM 中继：rustls 服务端解密客户端请求 → rustls 客户端连真实服务器转发。
#[allow(clippy::too_many_arguments)]
fn mitm_relay(
    client: TcpStream,
    peer: Option<SocketAddr>,
    sni_host: &str,
    port: u16,
    ca: Arc<CertAuthority>,
    record_tx: &async_channel::Sender<CaptureRecord>,
    timestamp: u64,
    shutdown: &Arc<AtomicBool>,
) -> MitmOutcome {
    use rustls::{ServerConfig, ServerConnection, StreamOwned};

    // 服务端 TLS 配置：CA 作为动态证书解析器（按 SNI 签发叶子）。
    // builder_with_provider 用启动时安装的默认 provider（ring），避免
    // deprecated 的 ServerConfig::builder()。
    let provider = match crypto_provider() {
        Some(p) => p,
        None => {
            return MitmOutcome::HandshakeFailed {
                note: "rustls 加密后端未安装".to_string(),
                sni: Some(sni_host.to_string()),
                tls_version: None,
            };
        }
    };
    let server_config = match ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
    {
        Ok(b) => b.with_no_client_auth().with_cert_resolver(ca.clone()),
        Err(err) => {
            return MitmOutcome::HandshakeFailed {
                note: format!("构建 TLS 服务端配置失败：{err}"),
                sni: Some(sni_host.to_string()),
                tls_version: None,
            };
        }
    };
    let tls_conn = match ServerConnection::new(Arc::new(server_config)) {
        Ok(c) => c,
        Err(err) => {
            return MitmOutcome::HandshakeFailed {
                note: format!("创建 TLS 服务端连接失败：{err}"),
                sni: Some(sni_host.to_string()),
                tls_version: None,
            };
        }
    };

    // 用 StreamOwned 把 rustls 连接包在阻塞 TcpStream 上（明文 Read/Write）
    let mut tls_stream = StreamOwned::new(tls_conn, client);

    // 读客户端第一个（解密后的）HTTP 请求头——握手在此隐式完成
    let mut head_buf = Vec::new();
    let first_head = loop {
        if let Some(head) = parse_request_head(&head_buf) {
            break Some(RequestHead {
                method: head.method,
                target: head.target,
                headers: head.headers,
                head_len: head.head_len,
            });
        }
        if head_buf.len() > REQUEST_HEAD_LIMIT {
            break None;
        }
        let mut tmp = [0u8; 4096];
        match tls_stream.read(&mut tmp) {
            Ok(0) => break None,
            Ok(n) => head_buf.extend_from_slice(&tmp[..n]),
            Err(err) => {
                // 握手期错误：客户端可能不信任我们的证书（Pinning/未装 CA）。
                // ServerConnection 的 SNI 字段是 pub(super) 不可读，用 CONNECT
                // target 解析出的 host（即客户端请求的域名）作为 SNI 记录。
                let note = classify_tls_error(&err);
                let sni = Some(sni_host.to_string());
                let tls_version = tls_stream
                    .conn
                    .protocol_version()
                    .map(|v| format!("{v:?}"));
                return if is_cert_trust_error(&err) {
                    MitmOutcome::NotDecrypted { note, sni }
                } else {
                    MitmOutcome::HandshakeFailed {
                        note,
                        sni,
                        tls_version,
                    }
                };
            }
        }
    };

    let Some(head) = first_head else {
        // 客户端未发有效 HTTP（可能直接关闭）
        return MitmOutcome::NotDecrypted {
            note: "TLS 建立后未收到 HTTP 请求".to_string(),
            sni: Some(sni_host.to_string()),
        };
    };

    // 成功解密：进入 HTTP 请求/响应中继循环（支持 keep-alive）
    let mut current_head = head;
    let mut current_buf = head_buf;
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let req_started = Instant::now();
        // 读请求体
        let req_body = match read_body_stream(
            &mut tls_stream,
            &current_head.headers,
            &mut current_buf,
            current_head.head_len,
        ) {
            Ok((body, _)) => body,
            Err(_) => break,
        };
        let (url, host, path) = rebuild_url(&current_head.target, &current_head.headers, true);

        // 连真实上游（TLS 客户端）
        let upstream_result = connect_upstream_tls(&host, port, sni_host);
        let mut upstream = match upstream_result {
            Ok(s) => s,
            Err(err) => {
                let _ = write_502_stream(&mut tls_stream);
                record_http(
                    record_tx,
                    timestamp,
                    &current_head.method,
                    &url,
                    &host,
                    &path,
                    &current_head.headers,
                    req_body.as_deref(),
                    None,
                    &[],
                    None,
                    req_started.elapsed(),
                    true,
                    DecryptStatus::Decrypted,
                    peer,
                    Some(format!("上游 TLS 连接失败：{err}")),
                );
                break;
            }
        };

        // 转发请求到上游
        if let Err(err) = forward_request_stream(&mut upstream, &current_head, &host, req_body.as_deref()) {
            tracing::debug!("MITM 转发失败：{err}");
            let _ = write_502_stream(&mut tls_stream);
            break;
        }

        // 读上游响应
        let mut resp_buf = Vec::new();
        match read_response_stream(&mut upstream, &mut resp_buf) {
            Ok(Some((resp_head, resp_body))) => {
                // 回写给客户端（解密后再用我们的服务端 TLS 加密）
                if tls_stream.write_all(&resp_buf).is_err() {
                    break;
                }
                let _ = tls_stream.flush();
                record_http(
                    record_tx,
                    timestamp,
                    &current_head.method,
                    &url,
                    &host,
                    &path,
                    &current_head.headers,
                    req_body.as_deref(),
                    Some(resp_head.status),
                    &resp_head.headers,
                    resp_body.as_deref(),
                    req_started.elapsed(),
                    true,
                    DecryptStatus::Decrypted,
                    peer,
                    None,
                );
                // keep-alive 判定：Connection: close 则结束
                if !should_keep_alive(&resp_head.headers, &current_head.headers) {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => break,
        }

        // 读下一个请求（keep-alive）
        current_buf.clear();
        match read_request_head_stream(&mut tls_stream, &mut current_buf) {
            Ok(Some(next)) => current_head = next,
            _ => break,
        }
    }

    let _ = tls_stream.conn;
    MitmOutcome::Decrypted
}

/// 连接真实上游服务器（TLS 客户端，webpki-roots 验证）。
fn connect_upstream_tls(
    host: &str,
    port: u16,
    sni: &str,
) -> std::io::Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>> {
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

    let mut roots = RootCertStore::empty();
    roots.roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // builder_with_provider 避免 deprecated 的 ClientConfig::builder()
    let provider = crypto_provider().ok_or_else(|| {
        std::io::Error::other("rustls 加密后端未安装")
    })?;
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| std::io::Error::other(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();

    let server_name = ServerName::try_from(sni.to_string())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;
    let conn = ClientConnection::new(Arc::new(config), server_name)
        .map_err(|e| std::io::Error::other(e.to_string()))?;

    // 解析 host（去端口）→ 连接
    let (conn_host, _) = split_host_port(host, port);
    let addr = format!("{conn_host}:{port}");
    let sock = TcpStream::connect(&addr)?;
    let _ = sock.set_read_timeout(Some(IO_TIMEOUT));
    let _ = sock.set_write_timeout(Some(IO_TIMEOUT));
    Ok(StreamOwned::new(conn, sock))
}

// ---- HTTP 消息读取/转发（明文 TcpStream 与 rustls Stream 两套，逻辑同构）----

/// 响应头解析结果。
struct ResponseHead {
    status: u16,
    headers: crate::domain::net_capture::HeaderList,
    head_len: usize,
}

/// 从明文流读响应（头+体），返回解析结果与原始字节（原样回写客户端）。
fn read_response(
    stream: &mut TcpStream,
    raw: &mut Vec<u8>,
) -> std::io::Result<Option<(ResponseHead, Option<String>)>> {
    read_response_generic(stream, raw)
}

/// 从 rustls Stream 读响应。
fn read_response_stream(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
    raw: &mut Vec<u8>,
) -> std::io::Result<Option<(ResponseHead, Option<String>)>> {
    read_response_generic(stream, raw)
}

/// 通用响应读取（R: Read）。累积到 head 完整，再按 Content-Length/chunked/EOF 读体。
fn read_response_generic<R: Read>(
    stream: &mut R,
    raw: &mut Vec<u8>,
) -> std::io::Result<Option<(ResponseHead, Option<String>)>> {
    let mut tmp = [0u8; 8192];
    let head = loop {
        if let Some(h) = parse_response_head(raw) {
            break ResponseHead {
                status: h.status,
                headers: h.headers,
                head_len: h.head_len,
            };
        }
        if raw.len() > REQUEST_HEAD_LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "响应头超限",
            ));
        }
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        raw.extend_from_slice(&tmp[..n]);
    };
    // 读体
    let body = read_body_after_head(stream, &head.headers, raw, head.head_len)?;
    Ok(Some((head, body)))
}

/// 读完请求体（明文流），返回 (体文本, 原始体字节)。
fn read_body(
    stream: &mut TcpStream,
    headers: &[(String, String)],
    buf: &mut Vec<u8>,
    head_len: usize,
) -> std::io::Result<(Option<String>, Vec<u8>)> {
    let body = read_body_after_head(stream, headers, buf, head_len)?;
    Ok((body, Vec::new()))
}

/// 从 rustls Stream 读请求体。
fn read_body_stream(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
    headers: &[(String, String)],
    buf: &mut Vec<u8>,
    head_len: usize,
) -> std::io::Result<(Option<String>, Vec<u8>)> {
    let body = read_body_after_head(stream, headers, buf, head_len)?;
    Ok((body, Vec::new()))
}

/// 通用：头部之后读 body（buf 已含 head_len 之后的部分体）。
/// 返回体文本（UTF-8 有损；二进制体由 UI 按 content-kind 决定展示）。
fn read_body_after_head<R: Read>(
    stream: &mut R,
    headers: &[(String, String)],
    buf: &mut Vec<u8>,
    head_len: usize,
) -> std::io::Result<Option<String>> {
    // buf[head_len..] 是已读入的 body 前缀
    let mut body: Vec<u8> = buf[head_len..].to_vec();

    if is_chunked(headers) {
        // chunked：读到终止块 0\r\n\r\n
        let mut tmp = [0u8; 8192];
        while !ends_with_chunk_terminator(&body) {
            if body.len() > MAX_BODY {
                break;
            }
            let n = stream.read(&mut tmp)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }
    } else if let Some(len) = content_length(headers) {
        let len = len as usize;
        while body.len() < len {
            if body.len() > MAX_BODY {
                break;
            }
            let mut tmp = vec![0u8; (len - body.len()).min(8192)];
            let n = stream.read(&mut tmp)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }
    } else {
        // 无 Content-Length 且非 chunked：对响应而言读到 EOF（连接关闭界定）
        // 对请求（GET 等）通常无体，这里不主动读以免阻塞
        // 由调用方语义决定——请求路径 body 为空即可
    }

    // 把读到的 body 追加回 buf（供原样转发）
    buf.truncate(head_len);
    buf.extend_from_slice(&body);

    if body.is_empty() {
        Ok(None)
    } else {
        Ok(Some(String::from_utf8_lossy(&body).into_owned()))
    }
}

/// 判断 chunked body 是否已到终止块（0\r\n\r\n，允许尾随 trailer）。
fn ends_with_chunk_terminator(body: &[u8]) -> bool {
    // 简化判定：包含 "\r\n0\r\n\r\n" 或以 "0\r\n\r\n" 开头
    body.windows(7).any(|w| w == b"\r\n0\r\n\r\n") || body.starts_with(b"0\r\n\r\n")
}

/// 从 rustls Stream 读下一个请求头（keep-alive 循环）。
fn read_request_head_stream(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
    buf: &mut Vec<u8>,
) -> std::io::Result<Option<RequestHead>> {
    let mut tmp = [0u8; 4096];
    loop {
        if let Some(h) = parse_request_head(buf) {
            return Ok(Some(RequestHead {
                method: h.method,
                target: h.target,
                headers: h.headers,
                head_len: h.head_len,
            }));
        }
        if buf.len() > REQUEST_HEAD_LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "请求头超限",
            ));
        }
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

/// 转发请求到明文上游（重建 origin-form）。
fn forward_request(
    upstream: &mut TcpStream,
    head: &RequestHead,
    host_header: &str,
    body: Option<&str>,
) -> std::io::Result<()> {
    let bytes = build_forward_request(head, host_header, body);
    upstream.write_all(&bytes)?;
    upstream.flush()
}

/// 转发请求到 TLS 上游。
fn forward_request_stream(
    upstream: &mut rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
    head: &RequestHead,
    host_header: &str,
    body: Option<&str>,
) -> std::io::Result<()> {
    let bytes = build_forward_request(head, host_header, body);
    upstream.write_all(&bytes)?;
    upstream.flush()
}

/// 构建转发的请求字节：origin-form 请求行 + Host 头 + 其余头 + 体。
fn build_forward_request(head: &RequestHead, host_header: &str, body: Option<&str>) -> Vec<u8> {
    // origin-form path（绝对 URL 取 path?query）
    let path = if head.target.starts_with("http://") || head.target.starts_with("https://") {
        url::Url::parse(&head.target)
            .map(|u| {
                let p = u.path().to_string();
                match u.query() {
                    Some(q) => format!("{p}?{q}"),
                    None => p,
                }
            })
            .unwrap_or_else(|_| "/".to_string())
    } else {
        head.target.clone()
    };

    let mut out = format!("{} {} HTTP/1.1\r\n", head.method, path).into_bytes();
    // Host 头：优先用原请求的 Host，否则用目标 host
    let has_host = head
        .headers
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("host"));
    if !has_host {
        out.extend_from_slice(format!("Host: {host_header}\r\n").as_bytes());
    }
    for (name, value) in &head.headers {
        // 去掉逐跳头（代理不应转发）
        if is_hop_by_hop(name) {
            continue;
        }
        out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    if let Some(body) = body {
        out.extend_from_slice(body.as_bytes());
    }
    out
}

/// 逐跳头（RFC 2616 13.5.1，代理不转发）。
fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "proxy-connection"
    )
}

/// keep-alive 判定（HTTP/1.1 默认保持，Connection: close 结束）。
fn should_keep_alive(
    resp_headers: &[(String, String)],
    req_headers: &[(String, String)],
) -> bool {
    let conn_close = |hs: &[(String, String)]| {
        header_get(hs, "connection")
            .map(|v| v.to_lowercase().contains("close"))
            .unwrap_or(false)
    };
    !conn_close(resp_headers) && !conn_close(req_headers)
}

// ---- 记录组装（脱敏后经有界 channel 回传，满则阻塞=背压）----

/// 记录 HTTP 捕获（脱敏头 + 阻塞发送到有界 channel）。
#[allow(clippy::too_many_arguments)]
fn record_http(
    record_tx: &async_channel::Sender<CaptureRecord>,
    timestamp: u64,
    method: &str,
    url: &str,
    host: &str,
    path: &str,
    req_headers: &[(String, String)],
    req_body: Option<&str>,
    status: Option<u16>,
    resp_headers: &[(String, String)],
    resp_body: Option<&str>,
    duration: Duration,
    is_https: bool,
    decrypt: DecryptStatus,
    peer: Option<SocketAddr>,
    error_note: Option<String>,
) {
    let record = HttpCapture {
        timestamp_unix: timestamp,
        method: method.to_string(),
        url: url.to_string(),
        host: host.to_string(),
        path: path.to_string(),
        request_headers: mask_capture_headers(req_headers.to_vec()),
        request_body: req_body.map(|s| s.to_string()),
        status,
        response_headers: mask_capture_headers(resp_headers.to_vec()),
        response_body: resp_body.map(|s| s.to_string()),
        duration_ms: duration.as_millis() as u64,
        request_size: req_body.map(|b| b.len() as u64).unwrap_or(0),
        response_size: resp_body.map(|b| b.len() as u64).unwrap_or(0),
        mode: CaptureMode::Proxy,
        decrypt,
        is_https,
        client_addr: peer.map(|p| p.to_string()),
        server_addr: error_note.clone().or_else(|| Some(host.to_string())),
    };
    let _ = error_note;
    // 有界 channel：满则阻塞代理线程（背压，总指令要求）
    let _ = record_tx.send_blocking(CaptureRecord::Http(Box::new(record)));
}

/// 记录 TLS 隧道元数据（未解密；只含合法可获取信息，总指令 5.4）。
#[allow(clippy::too_many_arguments)]
fn record_tls_meta(
    record_tx: &async_channel::Sender<CaptureRecord>,
    timestamp: u64,
    sni: Option<&str>,
    target: &str,
    duration: Duration,
    tls_version: Option<&str>,
    cert_subject: Option<&str>,
    mode: CaptureMode,
    decrypt: DecryptStatus,
    note: Option<String>,
) {
    let meta = TlsMeta {
        timestamp_unix: timestamp,
        sni: sni.map(|s| s.to_string()),
        target: target.to_string(),
        duration_ms: duration.as_millis() as u64,
        tls_version: tls_version.map(|s| s.to_string()),
        cert_subject: cert_subject.map(|s| s.to_string()),
        mode,
        decrypt,
        note,
    };
    let _ = record_tx.send_blocking(CaptureRecord::Tls(Box::new(meta)));
}

// ---- 工具 ----

/// 获取 rustls 加密后端（启动时已 install_default 的 ring provider）。
/// 返回 None 表示未安装（调用方应报错，不静默降级）。
fn crypto_provider() -> Option<Arc<rustls::crypto::CryptoProvider>> {
    rustls::crypto::CryptoProvider::get_default().cloned()
}

/// 拆分 host:port（无端口用默认）。
fn split_host_port(host: &str, default_port: u16) -> (String, u16) {
    // IPv6 字面量 [::1]:port
    if let Some(rest) = host.strip_prefix('[') {
        if let Some((ip, port)) = rest.split_once("]:") {
            if let Ok(p) = port.parse::<u16>() {
                return (ip.to_string(), p);
            }
        }
        return (host.trim_matches(|c| c == '[' || c == ']').to_string(), default_port);
    }
    match host.rsplit_once(':') {
        Some((h, p)) => match p.parse::<u16>() {
            Ok(port) => (h.to_string(), port),
            Err(_) => (host.to_string(), default_port),
        },
        None => (host.to_string(), default_port),
    }
}

/// 发 502（明文流）。
fn send_502(stream: &mut TcpStream) -> std::io::Result<()> {
    let body = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    stream.write_all(body)?;
    stream.flush()
}

/// 发 502（rustls Stream）。
fn write_502_stream(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
) -> std::io::Result<()> {
    let body = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    stream.write_all(body)?;
    stream.flush()
}

/// TLS 错误分类（总指令 5.4：区分证书不受信任/Pinning/握手失败）。
fn classify_tls_error(err: &std::io::Error) -> String {
    // rustls 握手错误经 io::Error 包装；客户端拒绝证书时发 UnknownCA/
    // bad certificate 等 alert（真机实测：openssl -verify_return_error →
    // "received fatal alert: UnknownCA"）
    let msg = err.to_string();
    if is_cert_trust_error(err) {
        format!("客户端拒绝代理证书（可能未安装 CA 或证书校验失败）：{msg}")
    } else if msg.to_lowercase().contains("handshake") {
        format!("TLS 握手失败：{msg}")
    } else {
        format!("TLS 连接中断：{msg}")
    }
}

/// 是否证书信任类错误（归类 CapturedNotDecrypted/PinningFailed 而非 HandshakeFailed）。
/// 匹配 rustls alert 名（UnknownCA/BadCertificate/CertificateUnknown，无空格小写化）
/// 与常见证书错误关键词。
fn is_cert_trust_error(err: &std::io::Error) -> bool {
    let msg = err.to_string().to_lowercase().replace([' ', '_'], "");
    msg.contains("unknownca")
        || msg.contains("badcertificate")
        || msg.contains("certificateunknown")
        || msg.contains("certificateexpired")
        || msg.contains("certificate")
}


#[cfg(test)]
mod tests {
    use super::*;

    /// mini HTTP 服务器（测试线程内运行）：固定响应 JSON。
    fn spawn_test_server() -> (std::thread::JoinHandle<()>, u16) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(s) => s,
                    Err(_) => break,
                };
                // 读到请求头结束即可（测试请求无 body）
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let body = br#"{"echo":"from-test-server","n":42}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        (handle, port)
    }

    fn ensure_provider() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let _ = rustls::crypto::CryptoProvider::install_default(
                #[allow(deprecated)]
                rustls::crypto::ring::default_provider(),
            );
        });
    }

    /// 真机实测回归：openssl -verify_return_error 拒绝代理证书时，
    /// rustls 报错为 "received fatal alert: UnknownCA"（无空格），
    /// 必须归类为证书信任错误（CertUntrusted 而非 HandshakeFailed）。
    #[test]
    fn tls错误分类_未知ca_alert归为证书不受信任() {
        let err = std::io::Error::new(
            std::io::ErrorKind::Other,
            "received fatal alert: UnknownCA",
        );
        assert!(is_cert_trust_error(&err));
        assert!(classify_tls_error(&err).contains("客户端拒绝代理证书"));

        let err2 = std::io::Error::new(
            std::io::ErrorKind::Other,
            "received fatal alert: BadCertificate",
        );
        assert!(is_cert_trust_error(&err2));

        // 非证书类错误不归为信任问题
        let err3 = std::io::Error::new(std::io::ErrorKind::Other, "connection reset by peer");
        assert!(!is_cert_trust_error(&err3));
        assert!(classify_tls_error(&err3).contains("TLS 连接中断"));
    }

    /// M1 端到端：明文 HTTP 经代理 → 捕获记录字段正确（方法/URL/状态/体/耗时）。
    #[test]
    fn 明文http代理端到端() {
        ensure_provider();
        let (_server, server_port) = spawn_test_server();

        let dir = std::env::temp_dir().join(format!("adbdesk_proxy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ca = CertAuthority::load_or_create(&dir).unwrap();

        let (tx, rx) = async_channel::bounded(16);
        let mut proxy = ProxyServer::start(ca, tx).unwrap();
        let proxy_port = proxy.port();

        // 原始 socket 客户端：以代理协议发绝对 URL 请求
        let mut client =
            TcpStream::connect(("127.0.0.1", proxy_port)).expect("连接代理失败");
        let req = format!(
            "GET http://127.0.0.1:{server_port}/api/items?x=1 HTTP/1.1\r\nHost: 127.0.0.1:{server_port}\r\nUser-Agent: adbdesk-test\r\nConnection: close\r\n\r\n"
        );
        client.write_all(req.as_bytes()).unwrap();
        // 读完整响应（Connection: close 后 EOF 界定）
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).unwrap();
        let resp_text = String::from_utf8_lossy(&resp).to_string();
        assert!(resp_text.starts_with("HTTP/1.1 200"), "响应头异常：{resp_text}");
        assert!(resp_text.contains("from-test-server"), "响应体透传异常");

        // 捕获记录：channel 应收到一条 Http 记录
        let record = rx
            .recv_blocking()
            .expect("代理应产出捕获记录");
        match record {
            CaptureRecord::Http(h) => {
                assert_eq!(h.method, "GET");
                assert_eq!(h.status, Some(200));
                assert!(h.url.contains("/api/items?x=1"), "URL 异常：{}", h.url);
                assert_eq!(h.host, format!("127.0.0.1:{server_port}"));
                assert_eq!(h.request_body, None);
                let body = h.response_body.expect("响应体应被捕获");
                assert!(body.contains("from-test-server"), "响应体异常：{body}");
                assert_eq!(h.mode, CaptureMode::Proxy);
                assert_eq!(h.decrypt, DecryptStatus::Decrypted);
                assert!(!h.is_https);
                // 请求头脱敏存储（User-Agent 非敏感应原样）
                assert!(h
                    .request_headers
                    .iter()
                    .any(|(n, v)| n == "User-Agent" && v == "adbdesk-test"));
            }
            other => panic!("应为 Http 记录，实际 {other:?}"),
        }

        proxy.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// POST 请求体捕获 + Content-Length 处理。
    #[test]
    fn 明文post请求体捕获() {
        ensure_provider();
        let (_server, server_port) = spawn_test_server();
        let dir = std::env::temp_dir().join(format!("adbdesk_proxy_post_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ca = CertAuthority::load_or_create(&dir).unwrap();
        let (tx, rx) = async_channel::bounded(16);
        let mut proxy = ProxyServer::start(ca, tx).unwrap();

        let mut client =
            TcpStream::connect(("127.0.0.1", proxy.port())).expect("连接代理失败");
        let body = r#"{"name":"测试中文","value":42}"#;
        let req = format!(
            "POST http://127.0.0.1:{server_port}/submit HTTP/1.1\r\nHost: 127.0.0.1:{server_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        client.write_all(req.as_bytes()).unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).unwrap();

        let record = rx.recv_blocking().expect("应产出捕获记录");
        match record {
            CaptureRecord::Http(h) => {
                assert_eq!(h.method, "POST");
                let captured = h.request_body.expect("请求体应被捕获");
                assert_eq!(captured, body);
                assert_eq!(h.request_size as usize, body.len());
                assert_eq!(h.status, Some(200));
            }
            other => panic!("应为 Http 记录，实际 {other:?}"),
        }
        proxy.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
