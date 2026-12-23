// LogcatService：Logcat 日志会话服务（第四阶段）。
//
// 数据流（ARCHITECTURE 3.4，约束 3.2 硬性要求）：
//   adb -s <serial> logcat -v threadtime（长驻子进程，spawn_streaming）
//     → mpsc 字节块 → 消费任务：LineFramer 行分帧（\r\n 兼容，KI-009）
//     → LogcatParser 解析 LogEntry（无表头续行归属上一条表头）
//     → 写入有界缓存（VecDeque，容量来自 AppConfig，溢出丢弃最旧并计数）
//     → 过滤（LogFilter）通过的进入 pending 队列
//     → 短批量合并（80ms，约束 3.2-4 允许的批量窗口）flush 到 visible 并发 Appended 事件
//     → UI 增量 splice 虚拟列表（数据到达驱动，禁止定时器轮询 adb）
//
// 生命周期（约束 3.4-3/5）：
// - start/stop 显式控制；set_serial 切设备时杀旧进程、清缓存、启新会话（会话隔离）；
// - 进程退出（设备断线/adb 崩溃）→ 标记停止并给出中文状态 + 保留 stderr 原文，
//   不自动重连（设备恢复由 DeviceService 感知，页面激活/用户操作时再 start）；
// - 实体 Drop / 页面离开 / 应用退出 → kill 进程句柄，杜绝 adb logcat 残留。
//
// 暂停语义（约束 3.2-6）：暂停期间流仍被消费、日志仍写入有界缓存
// （内存有界不增长），但不追加 visible、不刷新 UI；恢复时从缓存重过滤重建
// visible（暂停期间的日志不丢）。

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui::{Context, EventEmitter, SharedString};

use crate::domain::log::{parse_package_list, parse_ps_pids, LineFramer, LogEntry, LogcatParser};
use crate::domain::log_filter::LogFilter;
use crate::infra::process::{ProcessHandle, StreamChunk};
use crate::services::adb::AdbService;

/// UI 批量合并间隔（约束 3.2-4：数据到达驱动 + 50–100ms 短批量合并）。
const FLUSH_INTERVAL: Duration = Duration::from_millis(80);

/// 缓存容量钳制范围（防止配置异常值导致内存失控或不可用）。
const MIN_CAPACITY: usize = 1_000;
const MAX_CAPACITY: usize = 1_000_000;

/// stderr 尾部保留长度（进程异常退出时展示原始错误，约束 3.3-5）。
const STDERR_TAIL_LIMIT: usize = 4096;

/// Logcat 会话事件（LogcatView 订阅后更新虚拟列表）。
#[derive(Debug, Clone)]
pub enum LogcatEvent {
    /// 一批日志经批量合并后到达：先从头部移除 trim_front 行（缓存溢出裁剪），
    /// 再在尾部追加 appended 行。UI 用 splice 增量更新（保留滚动位置）。
    Appended {
        trim_front: usize,
        appended: usize,
    },
    /// visible 已整体重建（清空/过滤变更/暂停恢复/切设备），UI 需全量 reset。
    Rebuilt,
    /// 运行状态变化（启动/停止/暂停/异常退出/统计更新），UI 刷新工具栏与状态栏。
    StatusChanged,
    /// 设备包名列表已加载/更新（进程名过滤输入补全数据源）。
    PackagesUpdated,
}

impl EventEmitter<LogcatEvent> for LogcatService {}

/// Logcat 会话服务。由 Root 长驻持有；同一时刻只服务一个设备
/// （会话隔离，约束 3.2-7；多设备标签页 = 多实例，后续任务）。
pub struct LogcatService {
    adb: AdbService,
    /// 目标设备序列号
    serial: Option<String>,
    /// logcat 子进程句柄（None = 未运行；kill 或 Drop 即终止进程）
    handle: Option<ProcessHandle>,
    /// 进程代际号：每次 start 递增，旧消费任务发现代际不符即丢弃数据退出
    generation: u64,
    /// 用户暂停显示（流仍消费、缓存仍写入，不刷 UI）
    paused: bool,
    /// 有界缓存（全量解析结果，溢出丢弃最旧）
    buffer: VecDeque<Arc<LogEntry>>,
    /// 过滤后的可见列表（UI 虚拟列表数据源；VecDeque 支持 O(1) 头部裁剪）
    visible: VecDeque<Arc<LogEntry>>,
    /// 过滤规则（变化时对缓存重过滤，不重新拉取——约束 3.2-7）
    filter: LogFilter,
    /// 缓存容量（来自 AppConfig）
    capacity: usize,
    /// 进程名 → PID 集合的解析结果（`adb shell ps -A` 一次性查询，按名缓存）
    resolved_process: Option<(String, HashSet<u32>)>,
    /// 设备已安装包名列表（进程名补全数据源；进入页面时一次性拉取，按设备缓存）
    packages: Vec<String>,
    /// 第三方包名子集（返工 R5：补全下拉空查询默认只列第三方，系统应用
    /// 仍可通过输入子串从全量 packages 搜到）
    third_party: Vec<String>,
    /// packages 对应的设备序列号（切设备后失效重拉）
    packages_serial: Option<String>,

    // ---- flush 批量合并状态 ----
    /// 等待 flush 追加到 visible 的条目
    pending: Vec<Arc<LogEntry>>,
    /// 等待 flush 的 visible 头部裁剪行数（缓存溢出同步裁剪）
    pending_trim: usize,
    /// 已安排 flush 任务（合并窗口内多次到达只安排一次定时器）
    flush_scheduled: bool,

    // ---- 统计与状态 ----
    /// 累计接收行数
    received: u64,
    /// 缓存溢出丢弃行数
    dropped: u64,
    /// 最近状态消息（中文；进程异常退出的原因等）
    status_message: Option<SharedString>,
    /// stderr 尾部（进程异常退出时展示原始错误）
    stderr_tail: String,
}

impl LogcatService {
    pub fn new(adb: AdbService, capacity: usize) -> Self {
        Self {
            adb,
            serial: None,
            handle: None,
            generation: 0,
            paused: false,
            buffer: VecDeque::new(),
            visible: VecDeque::new(),
            filter: LogFilter::default(),
            capacity: capacity.clamp(MIN_CAPACITY, MAX_CAPACITY),
            resolved_process: None,
            packages: Vec::new(),
            third_party: Vec::new(),
            packages_serial: None,
            pending: Vec::new(),
            pending_trim: 0,
            flush_scheduled: false,
            received: 0,
            dropped: 0,
            status_message: None,
            stderr_tail: String::new(),
        }
    }

    // ---- 只读访问（UI 渲染用） ----

    pub fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// 可见条目（UI 增量读尾部 / 重建时全量迭代；Arc 共享，克隆成本低）。
    pub fn visible(&self) -> &VecDeque<Arc<LogEntry>> {
        &self.visible
    }

    pub fn status_message(&self) -> Option<&SharedString> {
        self.status_message.as_ref()
    }

    /// 缓存容量（UI 状态栏显示）。
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 已加载的设备包名列表（进程名过滤补全数据源；未加载时为空）。
    pub fn packages(&self) -> &[String] {
        &self.packages
    }

    /// 第三方包名子集（补全下拉空查询的默认候选，返工 R5）。
    pub fn third_party_packages(&self) -> &[String] {
        &self.third_party
    }

    // ---- 会话控制 ----

    /// 启动日志会话。已在运行且目标一致时幂等返回。
    /// 每次启动清空上一会话数据（会话隔离，多设备日志不混杂）。
    pub fn start(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        let Some(serial) = serial else {
            self.status_message = Some("没有可用的在线设备，无法启动 Logcat".into());
            cx.emit(LogcatEvent::StatusChanged);
            return;
        };
        if self.handle.is_some() && self.serial.as_deref() == Some(serial.as_str()) {
            return;
        }
        // 杀掉旧进程（切设备/重复启动）
        self.kill_process();
        self.reset_session_data();
        self.serial = Some(serial.clone());

        // argv 数组传参（约束 3.1-6）：adb -s SERIAL logcat -v threadtime。
        // 不加 -T：启动时先转储设备端环形缓冲的历史日志，随后持续流式输出
        // （与 Android Studio Logcat 行为一致）。
        match self
            .adb
            .spawn_streaming(&["-s", &serial, "logcat", "-v", "threadtime"])
        {
            Ok((handle, receiver)) => {
                self.generation += 1;
                let gen = self.generation;
                self.handle = Some(handle);
                self.paused = false;
                self.status_message = Some(format!("Logcat 已启动：{serial}").into());
                tracing::info!(
                    "Logcat 启动：设备 {serial}（代际 {gen}，缓存容量 {}）",
                    self.capacity
                );
                cx.emit(LogcatEvent::Rebuilt);
                cx.emit(LogcatEvent::StatusChanged);
                self.spawn_consumer(receiver, gen, cx);
            }
            Err(err) => {
                self.status_message = Some(format!("启动 Logcat 失败：{err}").into());
                tracing::error!("启动 Logcat 失败：{err}");
                cx.emit(LogcatEvent::StatusChanged);
            }
        }
    }

    /// 停止日志会话（页面离开/用户点击停止/应用退出）。进程立即 kill，
    /// 已接收的日志保留在缓存中供查看与导出。
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.handle.is_none() {
            return;
        }
        self.kill_process();
        // 停止前把未 flush 的数据落进 visible（不丢已接收日志）
        self.flush_now(cx);
        self.status_message = Some("Logcat 已停止".into());
        tracing::info!(
            "Logcat 停止：设备 {:?}（累计 {} 行，丢弃 {} 行）",
            self.serial,
            self.received,
            self.dropped
        );
        cx.emit(LogcatEvent::StatusChanged);
    }

    /// 切换目标设备（全局设备下拉跟随，D-015）。
    /// 运行中 → 杀旧进程、清缓存、用新设备重启（会话隔离）；未运行 → 只记录目标。
    pub fn set_serial(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial == serial {
            return;
        }
        let was_running = self.handle.is_some();
        if was_running {
            self.kill_process();
        }
        self.serial = serial;
        if was_running {
            // start 内部幂等清数据并用新设备重启
            self.start(self.serial.clone(), cx);
        } else {
            cx.emit(LogcatEvent::StatusChanged);
        }
    }

    /// 暂停显示（流继续消费、缓存继续写入，UI 冻结；约束 3.2-6）。
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if self.paused || self.handle.is_none() {
            return;
        }
        self.paused = true;
        // 暂停瞬间先把已 pending 的数据 flush（冻结的画面即当前 visible）
        self.flush_now(cx);
        self.status_message = Some("已暂停显示（后台仍在接收，缓存有界）".into());
        cx.emit(LogcatEvent::StatusChanged);
    }

    /// 恢复显示：从缓存重过滤重建 visible（暂停期间日志不丢）。
    pub fn resume(&mut self, cx: &mut Context<Self>) {
        if !self.paused {
            return;
        }
        self.paused = false;
        self.rebuild_visible();
        self.status_message = None;
        cx.emit(LogcatEvent::Rebuilt);
        cx.emit(LogcatEvent::StatusChanged);
    }

    /// 清空缓存与可见列表（进程不停止，继续接收新日志）。
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.reset_session_data();
        cx.emit(LogcatEvent::Rebuilt);
        cx.emit(LogcatEvent::StatusChanged);
    }

    /// 应用新过滤规则：对缓存重过滤（约束 3.2-7），不重新拉取设备日志。
    ///
    /// 进程名过滤：filter.process 与已解析名一致时直接复用 PID 集合；
    /// 不一致且非空时异步执行一次 `adb shell ps -A` 解析（用户输入触发，
    /// 非周期轮询），结果到达后再次重过滤。
    pub fn apply_filter(&mut self, mut filter: LogFilter, cx: &mut Context<Self>) {
        let process = filter.process.trim().to_string();
        filter.process = process.clone();
        let needs_resolve = if process.is_empty() {
            self.resolved_process = None;
            false
        } else if let Some((name, pids)) = &self.resolved_process {
            if *name == process {
                filter.pid_set = pids.clone();
                false
            } else {
                true
            }
        } else {
            true
        };

        self.filter = filter;
        self.rebuild_visible();
        cx.emit(LogcatEvent::Rebuilt);

        if needs_resolve {
            self.resolve_process(process, cx);
        }
    }

    /// 异步解析进程名 → PID 集合（一次性 `adb shell ps -A`）。
    fn resolve_process(&mut self, process: String, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.status_message = Some("没有可用的在线设备，无法解析进程名".into());
            cx.emit(LogcatEvent::StatusChanged);
            return;
        };
        let adb = self.adb.clone();
        cx.spawn(async move |this, cx| {
            let result = adb.run_for_device(&serial, &["shell", "ps", "-A"]).await;
            let _ = this.update(cx, |svc, cx| {
                // 结果到达时进程名过滤条件可能已被用户改掉，只在仍匹配时生效
                if svc.filter.process != process {
                    return;
                }
                match result {
                    Ok(output) => {
                        let pids = parse_ps_pids(&output.stdout, &process);
                        if pids.is_empty() {
                            svc.status_message = Some(
                                format!("未在设备上找到进程：{process}（该过滤条件不生效）").into(),
                            );
                        } else {
                            tracing::info!("进程 {process} 解析到 PID：{pids:?}");
                            svc.status_message = Some(
                                format!(
                                    "进程 {process} → {} 个 PID",
                                    pids.len()
                                )
                                .into(),
                            );
                            svc.resolved_process = Some((process, pids.clone()));
                            svc.filter.pid_set = pids;
                            svc.rebuild_visible();
                            cx.emit(LogcatEvent::Rebuilt);
                        }
                        cx.emit(LogcatEvent::StatusChanged);
                    }
                    Err(err) => {
                        svc.status_message = Some(format!("查询设备进程失败：{err}").into());
                        cx.emit(LogcatEvent::StatusChanged);
                    }
                }
            });
        })
        .detach();
    }

    /// 拉取设备已安装包名列表（一次性两条命令，非轮询）：
    /// `pm list packages`（全量）+ `pm list packages -3`（第三方子集，
    /// 返工 R5：补全下拉空查询默认只列第三方）。
    /// 进入 Logcat 页或切设备后调用；结果按设备缓存，重复调用直接命中。
    /// 用作进程名过滤输入框的补全数据源。
    pub fn load_packages(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        // 同设备已加载则跳过（避免每次进页面都查询设备）
        if self.packages_serial.as_deref() == Some(serial.as_str()) && !self.packages.is_empty() {
            return;
        }
        self.packages.clear();
        self.third_party.clear();
        self.packages_serial = None;
        let adb = self.adb.clone();
        let adb2 = self.adb.clone();
        let serial2 = serial.clone();
        cx.spawn(async move |this, cx| {
            // 两条命令并发拉取（互不依赖；任一失败不阻断另一个）
            let all_task =
                adb.run_for_device(&serial, &["shell", "pm", "list", "packages"]);
            let tp_task =
                adb2.run_for_device(&serial2, &["shell", "pm", "list", "packages", "-3"]);
            let (all_result, tp_result) = futures::join!(all_task, tp_task);
            let _ = this.update(cx, |svc, cx| {
                match all_result {
                    Ok(output) => {
                        let packages = parse_package_list(&output.stdout);
                        // 第三方子集（失败则退化为空——下拉空查询无候选，
                        // 但输入子串仍可从全量过滤，功能不中断）
                        let third_party = match tp_result {
                            Ok(tp_output) => parse_package_list(&tp_output.stdout),
                            Err(err) => {
                                tracing::warn!("拉取设备 {serial} 第三方包名失败：{err}");
                                Vec::new()
                            }
                        };
                        tracing::info!(
                            "设备 {serial} 已加载 {} 个包名（第三方 {} 个，补全数据源）",
                            packages.len(),
                            third_party.len()
                        );
                        svc.packages = packages;
                        svc.third_party = third_party;
                        svc.packages_serial = Some(serial);
                        cx.emit(LogcatEvent::PackagesUpdated);
                    }
                    Err(err) => {
                        // 补全数据源获取失败不影响日志主流程，只记日志
                        tracing::warn!("拉取设备 {serial} 包名列表失败：{err}");
                    }
                }
            });
        })
        .detach();
    }

    // ---- 内部：流消费与批量合并 ----

    /// 消费任务：字节块 → 行分帧 → 解析 → 缓存/过滤 → 批量 flush。
    /// 全程数据到达驱动（约束 3.2-1/2/4）；代际号不符（会话已重启/停止）立即退出。
    fn spawn_consumer(
        &mut self,
        mut receiver: futures::channel::mpsc::UnboundedReceiver<StreamChunk>,
        gen: u64,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut framer = LineFramer::new();
            let mut parser = LogcatParser::new();
            while let Some(chunk) = receiver.next().await {
                match chunk {
                    StreamChunk::Stdout(bytes) => {
                        let lines = framer.push(&bytes);
                        if lines.is_empty() {
                            continue;
                        }
                        // stale = 会话已重启/停止（代际不符或句柄已清除）
                        let stale = this
                            .update(cx, |svc, cx| {
                                if svc.generation != gen || svc.handle.is_none() {
                                    return true;
                                }
                                for line in lines {
                                    if line.is_empty() {
                                        continue;
                                    }
                                    svc.ingest(parser.feed_line(&line));
                                }
                                svc.schedule_flush(cx);
                                false
                            })
                            .unwrap_or(true);
                        if stale {
                            return;
                        }
                    }
                    StreamChunk::Stderr(bytes) => {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let _ = this.update(cx, |svc, _| {
                            if svc.generation == gen {
                                svc.stderr_tail.push_str(&text);
                                if svc.stderr_tail.len() > STDERR_TAIL_LIMIT {
                                    let drain_to = svc.stderr_tail.len() - STDERR_TAIL_LIMIT;
                                    svc.stderr_tail.drain(..drain_to);
                                }
                            }
                        });
                    }
                    StreamChunk::Exit(code) => {
                        // 进程退出（设备断线/adb 崩溃/被 kill）：清理状态，不自动重连
                        let remainder = framer.take_remainder();
                        let _ = this.update(cx, |svc, cx| {
                            if svc.generation != gen {
                                return; // 已被新会话取代
                            }
                            if let Some(line) = remainder {
                                svc.ingest(parser.feed_line(&line));
                            }
                            svc.on_process_exit(code, cx);
                        });
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// 单条日志入缓存 + 过滤（消费任务的主线程实体上下文中调用）。
    fn ingest(&mut self, entry: LogEntry) {
        self.received += 1;
        let entry = Arc::new(entry);
        self.buffer.push_back(entry.clone());
        // 有界缓存：溢出丢弃最旧（约束 3.2-5）。visible ⊆ buffer 且保序，
        // 被丢弃的条目若恰是 visible 头部则同步裁剪（Arc 指针比对，O(1)）。
        while self.buffer.len() > self.capacity {
            if let Some(evicted) = self.buffer.pop_front() {
                self.dropped += 1;
                if self
                    .visible
                    .front()
                    .is_some_and(|head| Arc::ptr_eq(head, &evicted))
                {
                    self.visible.pop_front();
                    self.pending_trim += 1;
                }
            }
        }
        if !self.paused && self.filter.matches(&entry) {
            self.pending.push(entry);
        }
    }

    /// 安排一次批量 flush。合并窗口内多次数据到达只安排一次定时器；
    /// 定时器仅用于合并已到达的数据，不轮询 adb（约束 3.2-4 明确允许）。
    fn schedule_flush(&mut self, cx: &mut Context<Self>) {
        if self.flush_scheduled {
            return;
        }
        self.flush_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLUSH_INTERVAL).await;
            let _ = this.update(cx, |svc, cx| {
                svc.flush_scheduled = false;
                svc.flush_now(cx);
            });
        })
        .detach();
    }

    /// 立即把 pending 数据合入 visible 并发 Appended 事件（无数据时静默）。
    fn flush_now(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_empty() && self.pending_trim == 0 {
            return;
        }
        let trim_front = std::mem::take(&mut self.pending_trim);
        let appended = self.pending.len();
        for entry in self.pending.drain(..) {
            self.visible.push_back(entry);
        }
        cx.emit(LogcatEvent::Appended {
            trim_front,
            appended,
        });
    }

    /// 从缓存按当前过滤规则全量重建 visible。
    fn rebuild_visible(&mut self) {
        self.pending.clear();
        self.pending_trim = 0;
        if self.filter.is_empty() {
            self.visible = self.buffer.clone();
        } else {
            self.visible = self
                .buffer
                .iter()
                .filter(|entry| self.filter.matches(entry))
                .cloned()
                .collect();
        }
    }

    /// 进程退出处理：区分正常停止（stop 已取走句柄）与异常退出，中文状态 + 原文。
    fn on_process_exit(&mut self, code: Option<i32>, cx: &mut Context<Self>) {
        let stop_requested = self.handle.is_none();
        self.handle = None;
        // 退出前 flush 剩余数据（不丢已接收日志）
        self.flush_now(cx);
        let raw_stderr = self.stderr_tail.trim().to_string();
        self.status_message = Some(if stop_requested {
            "Logcat 已停止".into()
        } else {
            let mut message = match code {
                Some(code) => format!("Logcat 进程退出（退出码 {code}），设备可能已断开"),
                None => "Logcat 进程意外终止，设备可能已断开".to_string(),
            };
            if !raw_stderr.is_empty() {
                // 外部英文错误保留原文 + 中文解释（约束 3.3-5）
                message.push_str("：");
                message.push_str(&raw_stderr);
            }
            message.into()
        });
        tracing::info!(
            "Logcat 进程退出：code={code:?}，累计接收 {} 行，丢弃 {} 行",
            self.received,
            self.dropped
        );
        cx.emit(LogcatEvent::StatusChanged);
    }

    /// 终止进程（幂等）。
    fn kill_process(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.kill();
        }
    }

    /// 清空会话数据（缓存/可见/统计/pending/进程名解析），进程不动。
    fn reset_session_data(&mut self) {
        self.buffer.clear();
        self.visible.clear();
        self.pending.clear();
        self.pending_trim = 0;
        self.received = 0;
        self.dropped = 0;
        self.stderr_tail.clear();
        self.resolved_process = None;
        self.status_message = None;
    }
}

impl Drop for LogcatService {
    fn drop(&mut self) {
        // 实体释放（应用退出）时终止 logcat 进程，防止 adb 残留（约束 3.4-5）
        self.kill_process();
    }
}
