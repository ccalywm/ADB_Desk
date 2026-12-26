# ADB Desk 架构文档

> 记录项目目录结构、模块职责、服务依赖、核心数据结构、任务与线程模型、外部进程管理方式。
> 架构调整必须先说明理由，并同步更新本文件与 `DECISIONS.md`。

## 1. 总体架构

分层架构，依赖方向自上而下，禁止反向依赖：

```
┌─────────────────────────────────────────────┐
│ Presentation（界面层，gpui-kit UI）           │  src/ui/
│   主窗口、导航、各模块页面、底部面板、设置页     │
├─────────────────────────────────────────────┤
│ Application（应用服务层）                     │  src/services/
│   DeviceService / AdbService / FileManager   │
│   LogcatService / ApkManager / DeviceInfo    │
│   CommandService / ScreenCapture / Scrcpy    │
│   ApiDebug / NetworkMonitor（代理+CA）        │
│   DeviceDiscovery（UDP 发现，独立于 ADB）      │
├─────────────────────────────────────────────┤
│ Domain(业务模型与规则)                        │  src/domain/
│   Device / LogEntry / ApkInfo / FileEntry…   │
│   过滤规则、权限判定规则、状态机               │
├─────────────────────────────────────────────┤
│ Infrastructure（基础设施）                    │  src/infra/
│   外部进程管理(adb/scrcpy)、本地文件系统、      │
│   配置持久化、日志                            │
└─────────────────────────────────────────────┘
```

核心原则：

1. UI 不直接执行 ADB 命令，全部经 `AdbService`。
2. **ADB 通路的**设备发现与状态只由 `DeviceService` 负责，其他服务向其订阅/查询；
   模块 M 的 UDP 发现通路（`DeviceDiscoveryService`，第十三阶段，前提恰是 adb 不可用）
   独立于 ADB，两者仅在 `adb connect` 成功后汇合到 `DeviceService`（D-042）。
3. 所有耗时操作异步执行（gpui 执行器 spawn），结果通过 `AsyncApp` 回投 UI 线程。
4. 长任务（logcat、track-devices、push/pull、screenrecord、scrcpy）必须有句柄可取消，
   设备断开时由对应 Service 清理。

## 2. 目录结构（第五阶段的实际落地）

```
ADB_Desk/
├── AGENTS.md                    # 项目总规则（AI 必读）
├── Cargo.toml                   # workspace 根
├── docs/                        # 项目文档（计划/进度/架构/决策/已知问题）
└── crates/
    └── adb-desk/                # 主程序 crate（当前单 crate，规模膨胀后再拆）
        ├── Cargo.toml
        ├── build.rs             # Windows 主线程栈 16MB（KI-012：gpui 深渲染栈需求）
        └── src/
            ├── main.rs          # 入口：tracing → application().run → open_window（TitleBar::window_options 隐藏原生标题栏）
            ├── config.rs        # AppConfig：TOML 读写（主题/窗口/侧栏/面板/adb_path/设备别名收藏）
            ├── domain/          # Domain 层：纯模型与解析，不依赖 gpui，可独立单测
            │   ├── mod.rs
            │   ├── device.rs        # Device/DeviceState/ConnectionType + track-devices/devices-l/getprop 解析
            │   ├── file.rs          # FileEntry/LocalEntry/FileKind + ls -l 解析 + 权限分类 + 设备路径工具
            │   ├── log.rs           # LogEntry/LogLevel + threadtime 解析 + LineFramer（终端页复用）+ ps 解析
            │   ├── log_filter.rs    # LogFilter 多维过滤（regex 可选，D-017）
            │   ├── apk.rs           # PackageInfo/AppDetail + pm list/ps/pm path/dumpsys 解析 + 路径可读化
            │   ├── apk_icon.rs      # 应用真实图标提取纯解析（D-056）：ZIP EOCD/中央目录/本地头 + store/deflate 解压 + 二进制 AXML 清单 android:icon + resources.arsc 多密度候选/别名解析 + IconFormat 魔数识别
            │   ├── device_info.rs   # 电池/内存/存储(df/stat-f)/屏幕/刷新率/网络/进程/磁盘扇区(diskstats)解析（第六阶段）
            │   ├── capture.rs       # 截图/录屏文件名生成（非法字符替换+紧凑时间戳）+ PNG 魔数 + MP4 moov 完整性检测 + 录屏失败中文解释（第七阶段）
            │   ├── scrcpy.rs        # ScrcpyParams/build_args argv 组装 + window_title（优雅停止窗口查找共用）+ parse_scrcpy_version（第八阶段）
            │   ├── api_debug.rs     # HttpMethod/AuthKind/BodyKind/ApiRequest 模型 + URL 组装/认证头/base64/Body 四形态编码/JSON 保序美化/敏感头脱敏/Cookie 罐/环境变量替换/HAR 导出（第十阶段）
            │   ├── net_capture.rs   # CaptureRecord 统一模型（Http/Tls/Mqtt，serde 标签枚举）+ DecryptStatus 七分类 + CaptureMode（代理/抓包）+ httparse 头解析 + rebuild_url（保留非标端口）+ ChunkedDecoder/decode_http_body（chunked/gzip/charset 解码，返工 R1）+ decode_url_for_display/split_query_params（URL 显示解码，返工 R2）+ mask_capture_headers 脱敏 + CaptureFilter 多维过滤（含 D-056 隐藏 MQTT 心跳开关）+ export_json_diagnostic/export_capture_har（第十一阶段）
            │   ├── pcap.rs          # pcap 流增量解析（大小端 magic/Ethernet/RawIP/SLL/Null 链路层/IPv4/TCP 段；污染流如实计数，M4）
            │   ├── tcp_stream.rs    # TCP 流重组（五元组 FlowKey 规范化/中途接入任意基准 seq/乱序缓存连锁冲刷/重传去重/seq 回绕/方向判定 SYN 权威+首见载荷启发/有界，M4）
            │   ├── mqtt.rs          # MQTT 14 类报文增量解析（粘包/分片/remaining length 变长/中途接入重同步/CONNECT 凭据字段刻意不落记录，M3）
            │   ├── http_stream.rs   # 被动方向 HTTP 流解析（上行请求/下行响应/keep-alive/EOF 界定 finish 冲刷/中途接入特征扫描重同步，M4）
            │   ├── tls_hello.rs     # TLS ClientHello 明文探测（SNI/ALPN；TLS 流只记元数据不解密，M4）
            │   ├── root_capture.rs  # RootCapturePipeline：pcap→流重组→协议分派（MQTT 端口/TLS 特征/HTTP）→CaptureRecord(Tcpdump)；请求响应顺序配对/孤立响应如实标注/统计可观测（M4）
            │   └── udp_rescue.rs    # 设备发现域模型（第十三阶段 N1）：ITC UDP 协议常量/发现包构造（85 字节）/ITC 报文解析/方向过滤（CMD）/按 MAC 去重/芯片类型启发式判定（ESP32 等非 Android 灰显，未知默认可操作，D-043）
            ├── infra/           # Infrastructure 层：外部进程与平台工具
            │   ├── mod.rs
            │   └── process.rs       # run() 一次性命令 + run_bytes() 二进制安全通道（D-028）+ spawn_streaming() 长驻流 + spawn_streaming_env() 环境变量注入（D-029）+ request_graceful_exit() WM_CLOSE/SIGINT 优雅退出（D-030）+ ProcessHandle + quote_device_arg
            ├── services/        # Application 层：业务服务
            │   ├── mod.rs
            │   ├── adb/
            │   │   ├── mod.rs
            │   │   ├── locator.rs   # AdbLocator：多候选路径收集 + 版本解析（KI-002）
            │   │   └── service.rs   # AdbService：argv 组装/超时/取消/getprops/connect/pair/restart_server/executor
            │   ├── device_service.rs # DeviceService：track-devices 事件驱动 + 退避重连 + 详情拉取（EventEmitter）
            │   ├── device_discovery.rs # DeviceDiscoveryService：设备发现与 UDP 救援（第十三阶段 N1/N2/N3，D-049/D-052）——std::net::UdpSocket 绑定 16666 与 26666（普通系统/养老系统，按端口复用）/受限广播或单播 FIND_DEVICE/收集窗口内双端口解析去重并记录 protocol_port/按设备端口单播 OPEN_ADB、UPDATE_IP、RESTART_DEVICE 等回执（run_udp_command 统一重试 3 次间隔≥2s/取消；空 MAC 与非法参数在触碰 socket 前拒绝）/软取消；无状态 Clone，ADB 连接由 UI 经 AdbService 执行
            │   ├── file_service.rs   # FileManagerService：设备端 ls/mkdir/rm/mv/stat/cat/sha256 + push/pull 启动；本地列目录/删除/新建/SHA-256
            │   ├── logcat_service.rs # LogcatService：长驻 adb logcat 流式消费 + 有界缓存 + 过滤重算 + 批量合并 flush（EventEmitter）
            │   ├── app_service.rs    # ApkManagerService：应用列表/详情/权限 + 启动/停止/清数据/卸载/停用启用(set_enabled)/安装（install[-multiple] -r -t）+ local_quick_roots（程序目录，两处共用）
            │   ├── device_info_service.rs # DeviceInfoService：静态/动态信息采集 + kill_process（am force-stop 回退，返工 F1）
            │   ├── command_service.rs # CommandService：终端命令拆分/变量替换/危险识别/流式执行（第六阶段）
            │   ├── operation_log.rs  # OperationLog：用户可见操作日志实体（Global 注册，notify_* 封装=通知+记录，record=只记录不弹通知，有界500条）
            │   ├── screen_capture_service.rs # ScreenCaptureService：截图（exec-out screencap 二进制通道）+ 录屏状态机（Recording/Stopping/Cancelling/Pulling，SIGINT 收尾 D-027，pidof 预检，临时文件清理，EventEmitter，第七阶段）
            │   ├── scrcpy_locator.rs # ScrcpyLocator：scrcpy 候选路径收集（用户配置>PATH>常见位置，第八阶段）
            │   ├── scrcpy_service.rs # ScrcpyService：投屏会话管理（HashMap<serial,会话> 多设备并发，ADB 环境变量注入 D-029，WM_CLOSE 优雅停止 D-030，断开联动清理幂等，EventEmitter，第八阶段）
            │   ├── api_debug_service.rs # ApiDebugService：API 调试（后台执行器阻塞 ureq D-031，软取消代际号，Cookie 罐，历史 100 条脱敏存储，收藏/环境变量，持久化 api_debug.json，EventEmitter，第十阶段）
            │   ├── cert_authority.rs # CertAuthority：本地 CA 生成/持久化（config 目录 adb-desk-ca.crt/.key）+ 按 SNI 动态签发叶子证书（ECDSA P-256，LRU 缓存 256）+ impl rustls ResolvesServerCert（第十一阶段）
            │   ├── proxy_service.rs # ProxyServer：桌面 HTTP/HTTPS 代理（独立 std 阻塞线程：accept+每连接，不占 gpui smol 执行器；绑 0.0.0.0 随机端口；明文转发+CONNECT MITM（rustls StreamOwned）；有界 async-channel send_blocking 背压；MAX_BODY 32MB；IO_TIMEOUT 30s；Drop 即 stop，第十一阶段）
            │   ├── network_monitor_service.rs # NetworkMonitorService：监控编排（Root Entity，EventEmitter Changed）——ensure_ca → local_ip_for_device → 代理启停 + ADB 全局代理设置/恢复（settings put global http_proxy，原值保存、空值归一 :0）+ 记录消费任务（代际号）+ 有界缓存 5000 + 解密分类统计 + probe_capability（su/tcpdump/iptables/ip6tables/nft/接口，M4 前置）+ export_ca_cert（第十一阶段）
            │   └── transfer.rs       # TransferCenter：传输任务实体（进度轮询/取消/重试/清空/计时，终态自动写操作日志，EventEmitter）
            └── ui/              # Presentation 层
                ├── mod.rs
                ├── root.rs          # Root 根视图：状态 + ADB/scrcpy 检测编排 + 布局组合 + FileBrowser/LogcatView/AppsView/DeviceInfoView/TerminalView/ScrcpyView/ApiDebugView/NetworkMonitorView/DeviceDiscoveryView 懒创建 + DirPickerView/OperationLog/ScreenCaptureService/ScrcpyService/ApiDebugService/NetworkMonitorService 长驻
                ├── title_bar.rs     # 顶部工具栏（组件库 TitleBar 自绘，含窗口控制按钮；真实设备状态/折叠开关/主题/设置）
                ├── sidebar.rs       # 左侧导航栏（Sidebar 组件，11 模块彩色图标 + 设置）
                ├── bottom_panel.rs  # 底部可折叠面板（顶部拖拽条调高；任务进度接 TransferCenter、操作事件接 OperationLog；终端/错误占位）
                ├── dir_picker.rs    # 自绘目录选择器浮层（Root 长驻持有，应用管理导出/设置页共用，整改 #6/#8）
                ├── icon_colors.rs   # 文件类型图标调色板（按扩展名分类着色，返工 G3）
                ├── theme.rs         # ThemeModeChoice → Theme::change 封装 + 夜间柔化（返工 G3）
                └── pages/           # 各模块页面
                    ├── mod.rs           # ModulePage 枚举 + PageContext/RootSnapshot + render 分发
                    ├── placeholder.rs   # 占位页公共构建（明确标注未实现）
                    ├── devices.rs       # 模块A（第二阶段：真实设备列表/无线连接/配对/重启Server）
                    ├── file_manager.rs  # 模块B（第三阶段：FileBrowser 实体页面，双栏+虚拟列表；返工R6阶段3：隐藏本地栏/列表↔宫格/栏宽拖拽/txt编辑+内建搜索+保存回写，[file_manager] 样式配置）
                    ├── logcat.rs        # 模块C（第四阶段：LogcatView 实体页面，虚拟列表+过滤+导出）
                    ├── apps.rs          # 模块D（第五阶段：AppsView 实体页面，列表+详情+安装/卸载/导出/停用/批量卸载）
                    ├── device_info.rs   # 模块E（第六阶段：DeviceInfoView 实体页面，信息卡片+Win11风格4栏监控条+进程列表+自动刷新1~30秒默认开启）
                    ├── terminal.rs      # 模块F（第六阶段：TerminalView 实体页面，流式输出+历史/收藏/模板+危险命令确认）
                    ├── scrcpy.rs        # 模块I（第八阶段；返工R6阶段2并入模块G截图录屏：ScrcpyView 实体页面，多设备宫格（screencap缩略图+复选框+3/5/10秒定时刷新默认开可暂停+代际号/inflight防堆积/离页deactivate）+ 多选/单选投屏 + 会话列表 + 截图预览/保存 + 录屏控制/拉取闭环 + 历史20条；投屏参数移设置页）
                    ├── api_debug.rs     # 模块J（第十阶段：ApiDebugView 实体页面，方法/URL/Params/Headers/Body/认证/设置 5 Tab + 响应三视图 + 历史/收藏/环境右栏 + Cookie 面板）
                    ├── network_monitor.rs # 模块K（第十一阶段：NetworkMonitorView 实体页面，能力边界横幅 + 开始/停止监控 + CA 引导对话框 + 过滤行六维 + 统计条 + 虚拟列表 + 详情面板（HTTP 请求/响应 Tab、TLS 元数据视图）+ 导出 JSON/HAR + 探测 Root 能力）
                    ├── device_discovery.rs # 模块M（第十三阶段 N1：DeviceDiscoveryView 实体页面，能力边界常驻提示 + 开始发现/取消 + 可选单播 IP + 发现列表（非 Android 灰显+禁用复选框+tooltip）+ 批量选择条（已选台数/已跳过非 Android 台数）+ ADB 在线辅助标记）
                    └── settings.rs      # 设置页（主题 + ADB 路径管理 + scrcpy 路径管理（第八阶段）+ scrcpy 投屏参数（返工R6阶段2：分辨率/码率/帧率[不限制/60/30/20/15]/只读/静音/同时录屏/宫格刷新）+ 导出目录 + 后台任务演示）
```

## 3. 关键设计

### 3.1 状态管理（第五阶段实际实现）

- `Root`（根视图实体）集中持有 UI 状态、配置与服务句柄：
  - `active_module: ModulePage`、`sidebar_collapsed`、`bottom_panel_open`、
    `bottom_panel_tab`、`bottom_panel_height`（拖拽调高，持久化）
  - `config: AppConfig`（持久化）
  - `device_service: Entity<DeviceService>`（设备发现与状态唯一来源）
  - `file_service: FileManagerService` + `transfer_center: Entity<TransferCenter>`（阶段三，传输中心长驻：切走页面后传输继续）
  - `file_browser: Option<Entity<FileBrowser>>`（阶段三，懒创建：首次进入文件管理页时在 set_module 事件上下文创建，约束 3.4-10）
  - `logcat_service: Entity<LogcatService>`（阶段四，长驻：进程生命周期由服务管理）
    + `logcat_view: Option<Entity<LogcatView>>`（懒创建；进入页自动 start、离开页自动 stop，约束 3.4-9）
  - `screen_capture_service: Entity<ScreenCaptureService>`（阶段七，长驻：录屏跨页面继续，与传输任务同语义；返工 R6 阶段 2 起 UI 并入 ScrcpyView，独立 capture_view 已删除）
  - `scrcpy_service: Entity<ScrcpyService>`（阶段八，长驻：投屏会话跨页面存活，scrcpy 窗口独立于应用窗口）
    + `scrcpy_view: Option<Entity<ScrcpyView>>`（懒创建；含截图录屏与设备宫格，离开页 deactivate 宫格循环）+ `scrcpy_info: ScrcpyInfo`（检测快照：路径/版本/候选）
  - `api_debug_service: Entity<ApiDebugService>`（阶段十，长驻：历史/收藏/环境/Cookie 跨页面保留）
    + `api_debug_view: Option<Entity<ApiDebugView>>`（懒创建）
  - `network_monitor_service: Entity<NetworkMonitorService>`（阶段十一，长驻：监控会话/记录缓存跨页面保留——切走页面代理与捕获继续）
    + `network_monitor_view: Option<Entity<NetworkMonitorView>>`（懒创建）；设备断开联动停止监控（observe 回调检查在线状态）
  - `device_discovery_view: Option<Entity<DeviceDiscoveryView>>`（阶段十三 N1，懒创建；
    进页不自动发送发现报文，用户显式点击「开始发现」；离开页 deactivate 取消进行中的
    UDP 收集并丢弃结果；服务无状态 Clone，socket 仅在单次发现期间存活）
  - `adb_info: AdbInfo`（检测快照：选定路径/版本/候选列表/版本冲突）
  - `_subscriptions`（observe DeviceService notify → 刷新 UI 并同步各页面设备序列号 + scrcpy 断开联动清理；持有防释放）
- 两种页面形态：
  - **无状态渲染函数**（devices/settings/占位页）：通过 `PageContext { root, device_service, snapshot }`
    渲染，数据来自 Root::render 组装的快照；
  - **实体页面**（file_manager 的 `FileBrowser: Render`，D-014）：持有跨渲染状态
    （路径/选中集/排序/搜索/预览/ListState），Root 只存句柄并在 render 中 clone 渲染。
- **渲染数据流纪律（KI-011/KI-012）**：页面渲染所需的 Root 数据由 `Root::render` 组装成
  `RootSnapshot`（值快照）传入；渲染期间**禁止** `read_with`/`update`/`cx.new` 任何实体
  （渲染期副作用会重入递归，轻则 panic 重则栈溢出）。实体的创建放事件回调（如 set_module），
  实体间同步放 observe/subscribe 回调；`WeakEntity::update` 只允许出现在事件回调与异步任务中。
- 页面按需渲染：仅当前模块页面构建元素；未激活模块不创建视图、不启动后台任务（约束 3.4-9）。
- **全局当前设备（第三阶段返工）**：`AppConfig.selected_device: Option<String>` 持久化；
  `Root::selected_device_serial(cx)` 读取，若该序列号不在在线设备中则回退第一台在线设备；
  `Root::select_device(serial, cx)` 写配置 + 同步 FileBrowser + notify。标题栏设备下拉
  （title_bar.rs）列出全部设备（离线置灰不可选），点击即切换；底部「设备管理…」跳设备页。
  后续模块（Logcat 等）一律通过 `selected_device_serial` 取目标设备，observe DeviceService
  的回调里跟随切换。
- ADB 启动检测流程（Root::start_adb_detection，全异步）：
  `AdbLocator::collect`（文件系统扫描）→ 后台逐个 `adb version` 探测（最多 5 个候选）
  → 选定第一个可用者 → 写入 adb_info → `DeviceService::update_adb_path` 启动 track 监听。

### 3.2 外部进程管理（infra/process.rs，第二阶段已实现）

- 统一 argv 构造：`adb [-s serial] <args...>`，参数数组传递，绝不拼接 Shell（约束 3.1-6）。
- 一次性命令 `run()`：async-process 异步 spawn → stdout/stderr 并行读尽 + status 等待
  （`futures::join!`）→ 返回 `CommandOutput { stdout, stderr, code, killed }`；
  超时由调用方 `select_biased!` 与 executor.timer 竞速，超时调 `ProcessHandle::kill()`。
- 长驻流式进程 `spawn_streaming()`：stdout/stderr 各一个后台读取任务，
  4KB 字节块经 mpsc channel 推 `StreamChunk::{Stdout, Stderr, Exit}`，
  上层按协议分帧（track-devices 长度前缀，KI-009）；句柄释放即 kill。
- Android 远程 Shell 转义：本地参数走 argv；嵌入设备端命令的用户值用
  `quote_device_arg`（单引号包裹，`'` → `'\''`），第三阶段起使用。

### 3.3 文件传输数据流（transfer.rs，第三阶段已实现，D-013）

```
用户操作（上传/下载/拖放）
  → TransferCenter.upload/download：启动 adb push/pull 流式子进程（spawn_streaming）
  → 两个附属任务：
     a) 流监视任务：消费 stdout/stderr 尾部（完成汇总/错误信息）→ Exit 时判定终态
        （exit=0 → Completed；killed → Cancelled；其他 → Failed(中文+原始输出)）
     b) 进度轮询任务：500ms 间隔，上传查设备端 stat -c %s、下载查本地文件长度；
        任务离开 Running 状态即自动退出（不留常驻定时器）
  → 状态变化 emit Changed + notify → 底部面板任务 Tab 刷新（进度条/取消/重试按钮）
  → 落终态时另 emit TaskFinished{serial, direction, succeeded}
     → 文件浏览器刷新对应一侧列表（上传→设备栏，下载→本地栏，见 3.3a）
```

任务记录保留在完成/失败后供查看与重试；「清空已完成」只清除终态任务。
TransferCenter 实体由 Root 长驻持有，切离文件管理页不中断传输；Drop 时 kill 全部进行中进程。
新任务创建时 emit `TaskCreated` → Root 订阅后自动展开底部面板并切到「任务进度」Tab
（第五阶段整改③：上传/下载/导出 APK 全部入口生效）。

**目录（文件夹）传输（返工新增）**：`TransferTask.is_dir` 标记；总大小——本地目录递归
walk（`local_dir_size`）、设备目录 `du -sk`（`remote_dir_size`，60s 超时）；进度轮询按
分级间隔（文件 500ms / 目录下载 1s / 目录上传 2s）；目录 push 的目标是**父目录**
（避免 adb 已存在同名目录时的嵌套语义），目录 pull 直接落地为本地子目录。

**计时与终态操作日志（第五阶段第三轮返工）**：`TransferTask` 记录 `started_at`
（Instant）与终态固化的 `duration`；`elapsed()` 运行中返回至今时长、终态返回记录值。
流监视任务落终态时经 `operation_log::record`（只写日志、**不弹右上角通知**——后台
自动事件不打扰用户）写入完整记录：方向/内容名/「来源 → 目标」（`source_target()`：
上传=本地路径→[序列号]:设备路径，下载相反）/大小/用时（`format_duration` 分级
毫秒/秒/分秒/时分）。失败与取消同样记录（含已传字节与失败原文）。底部面板
「任务进度」行第二行渲染 `source_target()`、第一行渲染用时；「操作事件」Tab 可
回溯这些终态记录。

### 3.3a 文件管理器导航与拖拽（返工新增）

- **自由导航**：双栏面包屑（`device_path_breadcrumbs` / `local_breadcrumbs`，每段可点，
  横向滚动行**必须显式限高**，KI-014）；路径输入框回车跳转（PressEnter 订阅，事件上下文
  set_value 同步）；设备「快捷路径」下拉 + 本地「常用位置」下拉（`local_quick_roots`：
  程序目录 current_exe 父目录 + 用户目录 + Windows 盘符，构造期一次性收集，渲染期零 IO；
  文件管理器与目录选择器共用同一收集函数，第三轮返工 #1）。
- **拖拽**：drop 目标容器必须 `.id()`（KI-015）。`device-file-list-area` 挂两个
  on_drop（ExternalPaths → 外部文件上传；LocalDragPayload → 应用内上传）；
  `local-file-list-area` 挂 DeviceDragPayload → 下载。行级 `.on_drag(payload)`，
  payload 实体在 drag 回调里 `cx.new(|_| payload.clone())` 创建并渲染拖拽预览 chip。
- **传输后自动刷新（事件驱动，二次返工）**：TransferCenter 落终态时
  `cx.emit(TransferEvent::TaskFinished { serial, direction, succeeded })`；
  FileBrowser `subscribe_in` 该事件——上传成功且序列号匹配 → `reload_device`，
  下载成功 → `reload_local`。取代原先"拖拽下载后 1.5s 定时刷新"的猜测方案
  （定时方案无法覆盖大文件与非拖拽入口，且上传方向完全漏刷）。
- **root(su) 权限回退（D-016，返工 R4 更新 su 形态 D-036）**：所有设备端
  shell 命令统一经 `FileManagerService::run_shell`；permission denied 时
  探测一次 `su 0 sh -c 'id'`（按设备缓存于 `Arc<Mutex<HashMap>>`，随 Clone
  共享），可用则以 `su 0 sh -c '<原命令>'` 重试（infra::process::su_root_cmd
  单一实现，通吃 Magisk 与 AOSP 简单 su——AOSP su 不认 Magisk 的 `su -c`，
  真机 172.16.14.18 实证）。仅覆盖 shell 命令；adb push/pull 不经 shell，
  其权限失败如实报错。

### 3.3b 文件管理样式与文本编辑（返工 R6 阶段 3，D-045）

- **样式配置**：`[file_manager]`（`FileManagerConfig`：show_local_pane /
  view_mode(list|grid) / local_pane_width），serde(default) 兼容旧配置；
  栏宽钳制 240~720，渲染期再按可用宽度钳制（设备栏保底 280）；拖拽/切换
  只改内存，`Root::save_on_close` 读 `FileBrowser::style()` 统一落盘。
- **双视图**：列表与宫格共用同一 `ListState` 虚拟列表，宫格按「行 × 列」
  渲染（行高 92+8，列数 `grid_columns(栏宽)` 估算，末行补空占位）；布局键
  （是否宫格/列数/行数）变化才重置列表；点击/选中/多选拖拽与列表一致。
- **栏宽拖拽**：本地栏与设备栏之间 6px 分隔条，`on_drag` 记起点、
  `on_drag_move` 只更新内存宽度（复用 network_monitor col_resize_handle 模式）。
- **文本编辑与保存回写**：文本预览改为 `TextareaState` + `searchable(true)`
  （内建搜索面板 Ctrl+F/Cmd+F / 「搜索」按钮 `open_search`）；含 NUL 回退
  只读；不截断（≤1MB 上限内完整加载）；订阅 `InputEvent::Change` 维护
  dirty。本地保存 background executor 写文件；设备端写临时文件 →
  `FileManagerService::push_oneshot`（adb push argv 直传，60s 超时，仿
  pull_oneshot）→ 删临时文件；覆盖设备文件前 AlertDialog Danger 二次确认，
  有未保存修改关闭时亦二次确认。


### 3.4 Logcat 数据流（第四阶段已实现，与先行约定一致）

```
adb -s <serial> logcat -v threadtime（长驻，spawn_streaming，不加 -T：
  启动先转储设备环形缓冲历史，随后持续流式，与 Android Studio 一致）
  → mpsc 字节块（infra::process，无专用线程）
  → gpui 消费任务：LineFramer 行分帧（\r\n 去除 KI-009 同款、UTF-8 跨块安全）
  → LogcatParser 解析 LogEntry（无表头续行继承上一条表头：多行消息/堆栈归属）
  → 有界缓存 VecDeque<Arc<LogEntry>>（容量 AppConfig.logcat_buffer_capacity，
    服务内钳制 1k~1M；溢出丢弃最旧 + dropped 计数）
  → LogFilter 过滤通过的进 pending 队列
  → 80ms 批量合并 flush（合并窗口内多次到达只安排一次定时器；
    定时器只合并已到达数据，绝不轮询 adb）→ visible 追加
  → emit Appended{trim_front, appended} → LogcatView 用 ListState::splice
    增量更新（保留滚动位置）；Rebuilt 事件（清空/过滤变更/切设备）全量 reset
  → 虚拟列表只渲染可视区（22px 等高行）
```

- 暂停语义：暂停期间流仍消费、缓存仍写入（有界，内存不涨），不追加 visible
  不刷 UI；恢复时对缓存重过滤重建 visible（暂停期间日志不丢）。
- 过滤变更：对缓存重过滤（约束 3.2-7），不重新拉取设备日志；
  进程名过滤经一次性 `adb shell ps -A` 解析 PID 集合（回车/应用过滤触发，非轮询）。
- 生命周期：start/stop 显式；切设备（set_serial）杀旧启新 + 清缓存（会话隔离）；
  进程 Exit（断线/崩溃）→ 中文状态 + stderr 原文保留，不自动重连；
  代际号（generation）防旧消费任务竞态写入；页面离开自动 stop（约束 3.4-9）；
  服务 Drop 即 kill（应用退出零残留，WM_CLOSE 路径实测验证）。
- 自动滚动：ListState 原生 FollowMode::Tail——跟随尾部、用户上滚自动暂停
  跟随、滚回底部自动恢复（gpui-kit 1.1.0 / 官方 gpui 0.3.0 的 ListState 内建，无需手写滚动状态机）。
- 列显示自定义（返工）：时间列宽随 LogcatTimeFormat（完整/仅时间/无毫秒/最短）
  自适应，PID/TID/级别/Tag 列可开关，设置持久化到 config [logcat_view]；
  续行缩进按可见列宽动态计算保持消息列对齐；格式只截取显示，导出/复制仍为
  threadtime 完整原格式（约束 3.3-4）。
- 进程名补全（返工）：进程名输入框挂 gpui-component Input::list 补全弹窗
  （PackageDelegate: ListDelegate），数据源为进入页面时一次性
  `adb shell pm list packages`（按设备缓存，切设备失效重拉，非轮询）；
  输入即过滤、Down/点击选中、Enter 写回，再由 ps -A 解析 PID 集合过滤。

### 3.4a 应用管理数据流（app_service.rs + apps.rs，第五阶段已实现）

```
进入应用管理页（Root 懒创建 AppsView，KI-012）
  → 列表：一次 pm list packages [-3|-s] -U --show-versioncode（口径可切换）
          + 一次 ps -A 填充运行 PID + 一次 pm list packages -d 标记停用（均按需，非轮询）
  → 选中应用 → 懒加载详情：dumpsys package（版本/UID/SDK/路径/时间/flags/权限）
          + pm path（APK 路径列表，多行即 split）
  → 操作（全部一次性命令，经 ApkManagerService，UI 不直接执行 adb）：
     启动 = cmd package resolve-activity --brief 解析 LAUNCHER 组件 → am start -n
     停止 = am force-stop；清数据 = pm clear；卸载 = adb uninstall
     停用 = pm disable-user --user 0；启用 = pm enable（输出含 new state: 判成功）
     安装 = adb install -r（单文件）/ install-multiple -r（多文件 split）
  → 批量卸载：行复选框多选 → 确认对话框列出全部包名 → 逐个 adb uninstall 顺序执行
  → 导出 APK = pm path 取设备路径 → TransferCenter.download（统一进度/取消/任务面板）
  → 数据到达驱动 cx.notify 刷新（无定时器轮询，约束 3.4-6）
```

- 危险操作（卸载/清数据/停用）必须经 AppsView 的 AlertDialog 二次确认后才调用服务
  （约束 3.5-2；启用是恢复性操作免确认）；批量卸载确认对话框列出全部待卸载包名；
  取消路径零设备副作用（真机 Escape 取消验证）。
- 停用状态（`PackageInfo.disabled`）由列表加载时一次 `pm list packages -d` 标记；
  停用/启用成功后列表内状态即时翻转，不整表重查。已停用应用行置灰、PID 列显示
  「已停用」，详情徽标「已停用」，停用时禁用启动/停止按钮。
- 启动应用用 resolve-activity + am start，不用 monkey——真机实测 monkey 在
  rk3562/Android 13 上不注入事件也不报错（详见 D-020）。
- 外部英文错误码（INSTALL_FAILED_*/DELETE_FAILED_*）映射中文解释，原文保留
  （约束 3.3-5）；安装本地路径经 argv 直传 adb，不经 shell。
- 导出 APK（第五阶段整改）：目标目录取 config export_dir，未设置时打开
  **自绘目录选择器**（DirPickerView，Root 长驻 + 全屏模态浮层；不用系统
  对话框——OS 对话框无法嵌入「记住为默认」选项，两步询问流程割裂体验差）；
  单步完成浏览/快捷位置/记住勾选/确认，回调 (目录, remember)。
  落地名 `包名.apk`（split 附加 APK 为 `包名_splitN.<ext>`），
  经 TransferCenter.download(local_name) 传输。
- 拖入安装（第五阶段整改）：应用列表区 on_drop::<ExternalPaths>（带 .id()，
  KI-015），过滤 .apk 后与文件选择框共用 install_paths 安装函数。
- 安装参数：`install -r -t` / `install-multiple -r -t`——`-t` 必需：
  从设备导出的 debug 应用带 TEST_ONLY 标志，不加 -t 重装必失败
  （INSTALL_FAILED_TEST_ONLY，第二轮返工 G1）；-t 对 release 包无副作用。
- 操作日志（第二轮返工 G2/G3，第三轮 T4 增强）：所有用户可见通知统一经
  operation_log::notify_{info,success,warn,error} 封装（弹通知 + 写
  OperationLog 实体，Global 注册供任意调用点访问）；`record` 只写日志不弹通知
  （传输终态等后台自动事件用）；底部面板「操作事件」Tab 渲染该实体（时间戳与
  级别标签拆固定宽度 truncate 列——KI-017 修复「信息」换行、消息列允许换行展示
  含路径全文、级别着色、错误完整原文、有界 500 条）。入队消息带内容清单与
  来源→目标（transfer_queue_message），安装/导出/停用/启用消息统一带设备序列号。
- 进度条量纲（第二轮返工 G7）：gpui-component Progress::value() 取值
  **0..100**（非 0..1），TransferTask::progress() 返回 0..1 需乘 100。

### 3.4b 设备信息数据流（device_info_service.rs + device_info.rs，第六阶段已实现）

```
进入设备信息页（Root 懒创建 DeviceInfoView，KI-012）
  → 静态信息（一次采集 + 页面缓存，切设备才重查）：
     getprop 全表（型号/品牌/厂商/版本/SDK/ABI/build/序列号/平台）
     + cat /proc/cpuinfo（核数）+ cpufreq sysfs（最大频率，无权限降级 None）
     + wm size / wm density + dumpsys SurfaceFlinger | grep refresh
       （设备端 grep 过滤，回传体积从数百 KB 降到一行）
  → 动态信息（手动刷新 / 用户开启的自动刷新）：
     cat /proc/meminfo + stat -f /data + df -k（白名单分区去重，返工 F2/G7）
     + dumpsys battery + ip -4 addr + cat /proc/net/dev + /proc/uptime + ps -A
     + head -1 /proc/stat（CPU 累计 jiffies，返工 G6）
     + cat /proc/diskstats（整盘累计扇区，返工 P4 磁盘吞吐）
     单项失败进 partial_errors（工控板缺电池/无权限时其余照常展示）
  → 存储去重（返工 G7）：/data、/storage/emulated、/sdcard 是同一物理存储
     （FUSE 视图，df 容量三元组一致），parse_df 按 (total,used,avail) 去重
     只留 /data；internal_storage 取 /data 为内部存储总量（无则最大分区）
  → 监控采样（返工 P4 重写）：页面持 cpu/mem/disk/net 四条 60 点环形缓冲
     （新样本在前，切设备清空）；速率类指标 = 累计计数器差分 ÷ **实际采样
     间隔**（secs>0.05 防抖；计数器回绕/换设备跳过该点）——CPU jiffies、
     网络全接口字节、磁盘整盘扇区（512B/扇区）；内存为瞬时占比。
     渲染为 Win11 风格 4 栏监控条（见 3.4d，零第三方图表库）
  → 结束进程：应用进程（名含点号）走 am force-stop <包名>（返工 F1：
     shell 用户 kill 应用进程必 Operation not permitted）；
     非应用进程走 kill，权限不足返回中文解释 + 原始输出保留
  → 自动刷新：用户显式开启的监控语义（非无条件轮询），间隔下拉 1/2/3/5/10/30 秒
     钳制 ≥1 秒（MIN_AUTO_REFRESH_SECS，返工 G5：默认 1 秒）；代际号防旧任务竞态；
     离开页面 deactivate（递增代际号）停止采集（约束 3.4-9）；
     上一轮未完成时跳过本轮（防命令堆积，auto_inflight 与 dynamic_loading
     双标志互斥）；自动采集走 load_dynamic(silent=true)——不置
     dynamic_loading、不发起始 notify，刷新按钮无禁用态闪烁
     （返工 M5）；手动来源（刷新按钮/进页/切设备/结束进程后）
     silent=false 保留按钮禁用与卡片「采集中…」
```

### 3.4c ADB 终端数据流（command_service.rs + terminal.rs，第六阶段已实现）

```
输入命令行（回车 / 执行按钮，PressEnter 同步事件回调）
  → 变量替换 ${device_serial}（全局设备）/ ${package_name}（终端变量输入框）
    / ${output_directory}（默认导出目录，随设置页联动）
  → split_args：双引号感知拆分为 argv 数组（引号未闭合中文报错）；
    前导 adb/adb.exe 自动剥离；**绝不拼接本地 Shell**（约束 3.1-5/3.5-1）
  → assess_risk 词元级危险识别（引号包裹的设备端命令整体再拆一层防漏判）：
     kill-server → Forbidden 直接拒绝（约束 3.1-9，引导设备管理页）；
     rm/dd/reboot/uninstall/mkfs/wipe/flash/format/pm clear/disable-user
     等 → Destructive，AlertDialog 列出替换后完整命令二次确认（约束 3.5-2）
  → spawn_streaming 流式执行 adb <argv>（终端不设硬超时——长任务由用户取消，
    约束 3.4-2 生命周期明确）
  → stdout/stderr 各自 LineFramer 行分帧（\r\n 兼容 KI-009、UTF-8 跨块安全）
  → 80ms 批量合并 flush → ListState splice 增量上屏（FollowMode::Tail
    自动跟随，用户上滚暂停跟随；有界 5000 行溢出丢最旧，约束 3.4-7）
  → Exit：残余行兜底 + 收尾行（退出码/用时/取消标记），代际号防旧任务竞态
  → 取消 = ProcessHandle.kill（Drop 即 kill，退出零残留进程）
```

- 单命令模型：运行中拒绝第二条命令（notify_warn），取消/结束后放行。
- 历史（100 条）/收藏（toggle）持久化到 config [terminal]（低频写盘，D-009）；
  模板 11 条内置（变量占位，点击填充输入框不直接执行）。

### 3.4d 全局 UI 视觉规范（返工 G3 + 第三轮 P1/P4，零第三方库）

- **自建标题栏（第三轮返工 P1 重写 + macOS 适配 M1/M3）**：main.rs 用
  `TitleBar::window_options()`（appears_transparent）隐藏 Windows 原生标题栏
  （原生条不跟随应用主题——gpui 的 set_window_appearance 在非 macOS 是
  no-op，DWM IMMERSIVE_DARK_MODE 对 DirectComposition 窗口无效，实测白条
  依旧，KI-023）；但**不用组件库 TitleBar 包裹工具栏**——它把 children
  整个放进 Drag 窗口控制区，Windows 下 HTCAPTION 吞掉区内所有按钮点击
  （KI-024）。title_bar.rs 自建且**按平台分支**（KI-025）：
  - 非 macOS：普通按钮处于正常客户区可点击；仅空白间隔 div（带 .id()）设
    `window_control_area(Drag)` 拖动窗口；右侧自绘最小化/最大化/关闭按钮
    各设 Min/Max/Close 区域（gpui NC 命中测试触发原生行为，关闭走
    WM_CLOSE → on_window_should_close 保存，KI-006 路径不变）；
  - macOS：左内边距 80px 避让系统红绿灯（同 gpui-component
    TITLE_BAR_LEFT_PADDING），**不渲染**自绘窗口控制按钮（原生红绿灯
    已覆盖全部窗口控制）；
  - 拖拽空白区为**双机制并存**（M3，gpui-component TitleBar 同款）：
    `window_control_area(Drag)` 仅 Windows 生效（gpui-pre-macos 的
    on_hit_test_window_control 是空实现），故同一 spacer 再挂
    `on_mouse_down → window.start_window_move()`（macOS 走
    performWindowDragWithEvent:；Windows 上该方法 no-op 且 Drag 区
    收不到 gpui 鼠标事件，两者天然互斥）；
  - 右上角「设置」按钮已移除（与侧栏底部入口重复，返工 P1）。
  设备名显示：无线设备（serial 含 IP:端口）追加 `名称 (IP:端口)`
  区分同型号设备（返工 P2）。
- **夜间柔化**（theme.rs soften_dark_mode）：深色主题底色 neutral-950 纯黑 →
  深冷灰 #1b1d21、正文 neutral-50 纯白 → 柔和灰白 #d6dae0，对比度 ~20:1 收敛到
  ~11:1（仍高于 WCAG AA 4.5:1）；必须在 Theme::change 之后单独 Theme::update
  （change 会用注册主题覆盖全部颜色）；浅色模式不动。
- **彩色图标**：侧栏 8 模块图标按色相着色（ModulePage::icon_color）；文件类型
  图标按扩展名分类着色（ui/icon_colors.rs：目录蓝/文本绿/图片粉/音视频紫/
  压缩包橙/APK 青绿/可执行红棕，未知回退中性灰）；状态语义色仍走主题。
- **按钮尺寸**：全局 xsmall → small（图标按钮 20→24px）。
- **Win11 任务管理器风格监控条（第三轮返工 P4 + macOS 适配 M2e）**：
  设备信息页的 CPU/内存/磁盘/网络合并为单行 4 等分横向容器
  （render_monitor_strip，高 130px，1px #E5E5E5 外框、栏间 1px 竖线、
  无圆角无间距），**位于页面底部通栏**（render 主体最外层 v_flex 的
  最后一个 child；原嵌在左列内，被 480px 进程面板 + 220px 侧栏挤压，
  1280px 默认窗口（macOS）下每栏图表区宽度为负、被 flex 压成零宽，
  即四轮「macOS 图表不显示」的真因——布局塌缩而非渲染管线，
  KI-025/D-026）；每栏=顶部（6px 主题色圆点+11px 指标名 | 量程上限）
  + 左数据区（固定 115px：22px font_thin 主数值 + 11px 辅助小字）
  + 右图表区（flex_1 + **min_w(40px) 保底** + overflow_hidden，
  **平滑面积折线 area_chart**：canvas + PathBuilder 二次贝塞尔平滑 +
  paint_path 渐变填充（主题色 35%→透明自上而下）+ 1.5px 描边，
  60 点左旧右新、无坐标轴——即第一版视觉（用户认可），Windows
  1280/1500 双宽度像素扫描实测渲染确认）；主题色 CPU #0078D4/
  内存 #8764B8/磁盘 #CA5010/网络 #107C10。
  速率均增量计算：CPU=jiffies 差分、网络=/proc/net/dev 全接口累计字节
  差分、磁盘=/proc/diskstats 整盘（mmcblkN/sdX/nvmeXnY，排除分区与
  dm-/loop 防重复计数）扇区差分，除以**实际采样间隔**（secs>0.05
  防抖；计数器回绕/换设备跳过该点）。
- **macOS 应用菜单（M4）**：main.rs `cx.set_menus()` 注册标准菜单
  （App 菜单：Services/Hide/HideOthers/ShowAll/Quit；Edit 菜单：
  os_action 剪贴板四件套接系统响应链）；Quit/Hide 等动作用 `actions!`
  宏自定义（gpui-pre 不内置 Zed 系 actions）并经 `cx.on_action` 全局
  监听接 App::quit/hide——gpui_kit 从不设默认菜单，macOS 无主菜单时
  苹果菜单不可点（KI-025）；Windows/Linux 下无视觉效果无害。

### 3.4e 截图与录屏数据流（screen_capture_service.rs + scrcpy.rs 合并页，第七阶段实现；返工 R6 阶段 2 UI 并入投屏页）

```
截图（一次性命令，二进制安全通道 D-028）：
  点击「截图」→ ScreenCaptureService::take_screenshot
    → adb -s <serial> exec-out screencap -p（run_bytes_for_device，
      stdout 原始 Vec<u8>，30s 超时）
    → PNG 魔数校验（is_png；非法输出给中文提示，不保存损坏数据）
    → ScreenshotTaken 事件 → 页面 Image::from_bytes 解码预览
    → 保存：已设 export_dir 直接落地 / 未设走系统保存对话框
      （prompt_for_new_path，同 Logcat 导出；写盘在后台执行器）
    → 入历史列表（有界 20 条，可重新预览/打开目录）

录屏（长驻流式进程，状态机 Recording/Stopping/Cancelling/Pulling）：
  开始 → pidof screenrecord 预检（已有录屏在跑则中文报错拒绝，防双录）
    → spawn_streaming：adb -s <serial> shell screenrecord
      --time-limit N /data/local/tmp/adbdesk_record_<时间戳>.mp4
      （时长下拉 30/60/180 秒，钳制 ≤180 = screenrecord 硬上限）
    → 代际号防旧任务竞态（同 LogcatService）；页面 1 秒 tick 仅刷新
      已录时长显示（展示性定时器，不做数据采集）
  停止并保存 → pkill -2 -x screenrecord（SIGINT 让 muxer 正常收尾，
    D-027：直接 kill 本地 adb 会缺 moov 不可播放）→ 等进程 Exit(0)
    → 阶段 Stopping → NeedPull 事件 → 页面经 TransferCenter::download
    统一拉取（进度/取消/操作日志复用；download 返回 task_id，
    TaskFinished 事件按 id 识别自己的任务）→ pull_finished：
    moov 完整性初检（缺失如实警示）+ 删除设备端临时文件
  到时（--time-limit）自然结束 → Exit(0) 阶段 Recording → 与停止同路径自动保存
  取消 → AlertDialog 二次确认（约束 3.5-2）→ SIGINT 收尾 → 不拉取，
    直接删除设备端临时文件（验收标准：取消资源正确清理）
  设备断开 → Exit(255) → explain_record_failure 中文解释 + 原始 stderr
    保留（约束 3.3-5）+ 尽力清理（设备不在时失败仅记日志）
  录屏中切设备 → 拒绝且不打断：记入 pending_serial，会话结束自动应用
  Drop 即 kill 本地进程（adbd 随之终止设备端 screenrecord，约束 3.4-5）
```

- 录屏跨页面切换**继续**（服务 Root 长驻，与传输任务同语义；Logcat 是
  离开页即停的对比形态）；回到页面状态如实恢复。
- 布局（返工 R6 阶段 2 合并后）：左宫格区 flex_1 + min_w(440px) 保底、
  右控制区固定 400px（截图预览/录屏/历史三卡）——1280×800 下宫格区仍有
  ~600px，不塌缩（KI-025 纪律，真机实测 max_x=1248）。

### 3.4f scrcpy 投屏数据流（scrcpy_service.rs + scrcpy.rs 合并页，第八阶段实现；返工 R6 阶段 2 增宫格与多选）

```
scrcpy 检测（启动时异步，同 ADB 检测模式）：
  ScrcpyLocator 收集候选（用户配置 > PATH > 常见安装位置）
    → 后台逐个 `scrcpy --version` 探测（infra::process::run，前 3 个候选）
    → parse_scrcpy_version（"scrcpy 5.1 <url>" 首行）→ 选定注入服务 + 设置页快照

设备宫格（返工 R6 阶段 2）：
  页面持 Entity<DeviceService>（在线设备）+ AdbService Clone（共享路径）
    → 定时循环（3/5/10 秒可配默认 5，默认开可暂停；代际号 + inflight
      防堆积 + 离页 deactivate，同 device_info 模式）
    → 逐台 exec-out screencap -p（run_bytes_for_device 二进制安全通道
      D-028，30s 超时，PNG 魔数校验）→ Image::from_bytes 缩略图（仅内存）
    → 复选框多选 + 单卡「投屏」/「停止」按钮 + 点卡片设为当前设备
      （root.update 直调 select_device，不经页面实体中转——KI-031）
  与投屏并发无冲突（真机实证：两会话投屏中宫格刷新正常，adb server 并发）

投屏会话（多设备并发，HashMap<serial, 会话>）：
  开始投屏（单卡按钮 / 「投屏所选设备」循环调用，按 serial 独立会话）
    → domain::scrcpy::build_args 组装 argv
    （-s serial 必选，约束 3.1-8；-m/-b/--max-fps/-n/--no-audio 按设置页
    参数（返工 R6 阶段 2 参数移设置模块，fps 默认不限制=不传）；
    同时录屏 = 原生 -r <export_dir/命名复用 capture 规则>.mp4，投屏+录制同进程；
    --window-title "ADB Desk 投屏 - <serial>"，window_title() 单一来源）
    → spawn_streaming_env：环境变量注入 ADB=<项目选定 adb>（D-029：
      scrcpy 5.x 无 --adb-path；不注入会用自带 adb.exe，版本不一致
      触发共享 Server 反复重启，KI-002 红线，约束 3.1-9）
    → 流消费：stderr 尾部收集 + Exit 统一移除会话（代际号防竞态）
  停止 → request_graceful_exit：FindWindowW(窗口标题) + PostMessage(WM_CLOSE)
    （D-030：直接 kill 会缺 moov——实测 kill 产物 moov false、WM_CLOSE
    产物 moov true；scrcpy/SDL 收到 WM_CLOSE 走完整退出流程）
    → 会话保留等待 Exit（stop_requested 标记区分「用户停止」与「直接关窗口」
    的状态文案）→ 录屏会话校验 mp4 moov 完整性（缺失如实警示不冒充成功）
    → WM_CLOSE 失败回退 kill + 中文提示录屏可能不完整；unix 分支 SIGINT
  用户直接关 scrcpy 窗口 → Exit(0) → 会话自动移除（事件驱动，非轮询）
  设备断开 → Root observe DeviceService：活跃会话中设备不再在线 →
    on_device_disconnected 兜底 kill（disconnect_handled 标记幂等，
    observe 多次触发只处理一次）→ scrcpy 自行退出 Exit(1) →
    中文异常消息 + 原始 stderr 保留（约束 3.3-5）+ 录屏如实标记不完整
  应用退出 → Drop 即 kill 全部会话（约束 3.4-5，WM_CLOSE 零残留实测）
```

- scrcpy 窗口独立于应用窗口：投屏会话跨页面切换存活（服务 Root 长驻，
  与 TransferCenter 同语义）；ScrcpyView 是订阅者（Changed 事件驱动）。
- 参数持久化 config [scrcpy]（变更即写盘，低频 D-009）；同 serial 重复
  启动拒绝（一设备一窗口）。
- 许可合规：仅调用官方可执行程序（Apache-2.0，© Genymobile），设置页
  scrcpy 区块含声明；不修改、不重新分发其代码，不重写协议。

### 3.4g API 调试数据流（api_debug_service.rs + api_debug.rs，第十阶段已实现）

```
编辑态（页面 InputState/TextareaState → subscribe_in Change → collect_draft
  → 服务 draft；跨页面保留）：
  方法下拉（七种）/ URL / Params / Headers（KvItem enabled 开关）/
  Body 五形态（None/Json/Raw/FormUrlencoded/Multipart，multipart 手写
  RFC 7578 boundary）/ 认证四形态（None/Basic(base64 自实现)/Bearer/
  ApiKey(header|query)）/ 设置（超时 1~300s、重定向 0~50）

发送（send）：
  变量替换 {{name}}（当前激活环境，未定义原样保留）→ JSON Body 语法校验
  （快速失败）→ ApiKey query 并入 params → build_url（百分号编码，已有
  query 续接）→ 头组装（Cookie 罐回送 + 认证头防同名覆盖 + Body
  Content-Type 自动补、用户显式优先）→ 代际号 +1 → sending=true
    → cx.spawn：background_executor().spawn(阻塞 ureq 调用)（D-031：
      不引入 tokio，与 Logcat 导出同构；UI 主线程零阻塞）
    → ureq Agent（timeout_global/max_redirects/http_status_as_error(false)
      ——4xx/5xx 按响应展示，Postman 同语义；rustls+ring，启动时
      CryptoProvider::install_default 一次性安装）
  完成 → 代际号核对（取消/新请求后旧结果丢弃）→ Set-Cookie 入罐 →
  内容分类（Content-Type 优先+嗅探）→ JSON 保序美化（自实现递归下降，
  serde_json BTreeMap 会重排键不可用）→ 历史入列（有界 100，头脱敏+
  Body 截断 100KB）→ api_debug.json 落盘 → ResponseReady/Changed 事件

取消（软取消，D-031 取舍）：代际号 +1 → sending=false → UI 立即恢复；
  飞行中的阻塞调用受 timeout_global 约束自然结束，结果按代际号丢弃不入库。

持久化：独立 JSON 文件 %APPDATA%\adb-desk\config\api_debug.json
  （history/favorites/envs/active_env/settings/cookie_jar；历史含 Body，
  不进 config.toml）；启动时解析失败重置并中文警告。
隐私（10.5）：历史/收藏/HAR 导出一律存脱敏头（9 项白名单：Authorization/
  Cookie/Set-Cookie/X-Api-Key 等，mask 首尾各 3 字符）；「显示敏感」
  开关仅内存态不持久化；导出前 UI 提示。
```

- 与设备无关：不经 AdbService/DeviceService（纯本地网络功能）；
  第十一阶段网络监控可复用 domain::api_debug 的模型/格式化/脱敏能力。

### 3.4h 网络监控数据流（network_monitor_service.rs + proxy_service.rs + network_monitor.rs，第十一阶段 M1+M2 已实现）

```
启动监控（Standard 模式，页面按钮 → 服务 start）：
  ensure_ca（首次生成/复用 config 目录 adb-desk-ca.crt/.key，rcgen ECDSA P-256）
  → local_ip_for_device（UdpSocket connect 设备 IP 技巧算本机可达源 IP，
    8.8.8.8 回退；无线设备直接取其 IP 同网段本机地址）
  → ProxyServer::start（**独立 std 阻塞线程**：accept 线程 + 每连接一线程，
    并发上限 64 超出拒绝；绑 0.0.0.0:随机端口——设备经局域网 IP 连入，
    绑回环则永远连不上；不占 gpui smol 执行器，长驻代理不饿死 ADB 命令）
  → 有界 async-channel(512) 记录回传 → gpui 消费任务（代际号防旧会话竞态）
    → 有界缓存 VecDeque 5000（溢出丢最旧+计数）→ 解密分类统计 → emit Changed
  → 异步 ADB：读设备原代理值保存（settings get global http_proxy）→
    settings put global http_proxy <本机IP>:<端口>（参数数组传递，约束 3.1-5）

数据面（代理线程内，全部阻塞 IO + 30s 超时）：
  明文 HTTP（M1）：读请求头（httparse，64KB 上限）→ 读体
    （Content-Length/chunked/EOF 三形态，MAX_BODY 32MB；chunked 用
    ChunkedDecoder 增量帧解析，返工 R1）→ rebuild_url
    （绝对形态保留非标端口）→ TcpStream 连上游 → origin-form 重建转发
    （逐跳头剥离 RFC 2616 13.5.1；chunked 体解帧后以 Content-Length
    重发）→ 读响应 → 原样字节回写客户端 → 记录路径独立经
    decode_http_body（解帧→gzip/deflate 解压→charset/UTF-8/GBK 解码→
    二进制诚实标注 note，D-034；转发字节与记录解码解耦）→
    record_http（头脱敏 mask_capture_headers）→ send_blocking（满则阻塞
    代理线程 = 天然背压，总指令「高频必须背压+缓冲上限」）
  CONNECT（M2 MITM）：回 200 Established → rustls ServerConnection
    （CertAuthority 实现 ResolvesServerCert：按 CONNECT target host 作 SNI
    动态签发叶子证书，缓存 256 条）→ StreamOwned 包阻塞流 → 握手隐式完成
    → 解密后的 HTTP keep-alive 循环（同 M1 转发/记录，is_https=true）→
    上游用 rustls 客户端（webpki-roots 验证真实服务器）
  握手失败分类（总指令 5.4 七分类，绝不伪装明文）：
    客户端发 UnknownCA/BadCertificate alert（不信任代理 CA/Pinning）→
    is_cert_trust_error → CertUntrusted「证书不受信任」；其余 →
    HandshakeFailed；两者都只记 TlsMeta 元数据（SNI/目标/时长/TLS 版本/
    note），详情面板明示「加密内容不会伪装成明文展示」

停止监控：代际号 +1（消费任务退出）→ ProxyServer::stop（shutdown 标志 +
  自连唤醒 accept + join；活跃连接 30s 超时自然结束；Drop 亦调 stop）→
  异步恢复设备原代理（空/null 归一化 `:0` = Android 无代理默认态）；
  设备断开 → Root observe 回调检查在线 → on_device_disconnected 联动停止；
  应用退出 → 服务 Drop → 代理 stop（WM_CLOSE 零残留实测两轮验证）。

探测 Root 能力（M4 前置，一次性命令非轮询）：su 0 sh -c id / which tcpdump,
  iptables,ip6tables,nft / ip -o link show → DeviceCapability{su_available,
  tcpdump, iptables, ip6tables, nft, interfaces}（过滤 lo/@ 虚拟接口）；
  D-033：真机探测发现设备 iptables 已有 AFWall+ 类规则链（oem_nat_pre/
  fw_OUTPUT），本阶段 Root 模式只做 tcpdump 被动抓包、不改防火墙规则。
```

- 页面订阅 Changed 事件驱动刷新（数据到达驱动，零定时器轮询，约束 3.2-4）；
  虚拟列表（ListState 22px 等高行）；过滤复用 domain::net_capture::
  CaptureFilter（keyword/method/status/mode/decrypt/kind 六维，单一实现
  不重复逻辑）；详情面板按记录类型分派（HTTP 请求/响应 Tab + JSON 保序
  美化复用 domain::api_debug::format_json + 复制；TLS 元数据视图；MQTT
  M3 就位）。
- **展示层解码与原始数据解耦（返工 R1/R2）**：记录的 url/body 字段一律
  存**原始 wire 语义**（Body 经 chunked/gzip/charset 解码为可读文本，
  但 URL 保留百分号编码）；显示时才 `decode_url_for_display`（仅 query
  解码；path 不解码保 `%2F` 路径语义；`+` 不转空格保 base64 签名值）
  与 `split_query_params`（详情 Query 参数表逐行「键 → 解码值」）；
  复制按钮与 JSON/HAR 导出保留原始编码 URL（可精确重放）。Body 区
  优先展示（独立复制 + 解码说明标注 gzip/GBK/截断/二进制），Headers
  默认折叠（点击展开显示条数，换记录自动收回），默认 Tab =「响应」。
- 能力边界横幅常驻页面顶部（总指令 5.3）：全局代理 ≠ 全部流量；原生
  socket/直连 TCP 不经代理；Android 7+ 应用默认不信任用户 CA；Pinning/
  HTTP3/QUIC 无法捕获。**真机诊断实证（返工 R2）**：目标医护 App
  （com.itc.medicalcare）并发持有 MQTT 1883、绕过全局代理的直连明文
  HTTP :80、UDP SIP 5060 三类连接——前两类是「大部分接口抓不到」的
  结构性来源，须由 M4 Root tcpdump 被动抓包覆盖（MQTT 报文解析归 M3，
  消费 M4 的 TCP 重组流）；UDP SIP 语音非 HTTP/MQTT，本工具范围外。
- CA 私钥仅本机（config 目录，不上传不导出——「导出 CA 证书」只含公钥
  证书 .crt）；导出诊断 JSON/HAR 前提示检查敏感数据；记录与导出头一律
  脱敏存储（与第十阶段同规则）。

### 3.4i Root tcpdump 被动抓包数据流（network_monitor_service.rs + domain 六模块，第十一阶段 M4+M3）

```
启动监控（Root 模式，D-033 被动抓包，零防火墙改动）：
  能力前置检查（su 0 sh -c id / which tcpdump，D-036 通吃 Magisk/AOSP su，
    缺失则中文报错拒绝启动）
  → 接口选择：`ip -o -4 addr show` 只取有 IPv4 的数据接口（parse_interfaces
    过滤 lo/127.；真机踩坑修复——`ip -o link show` 下 dummy0 排 eth0 前
    被误选抓到零流量）；接口名字符集校验（防注入）
  → cleanup_stale_pidfile（回收上次崩溃遗留的孤儿 tcpdump，按 pidfile 精确 kill）
  → 快照设备端已有 tcpdump PID（preexisting，停止时差集兜底用）
  → spawn_streaming：`adb -s <serial> exec-out su 0 sh -c 'echo $$ > <pidfile>;
    exec tcpdump -i <iface> -U -w - -s 0 "tcp and not port 5555" 2>/dev/null'`
    · exec 换进程 PID 不变 → pidfile 精确记录 tcpdump PID（真机验证一致）
    · BPF `not port 5555` 排除 adb 无线调试反馈环（真机 0 条 5555 流量）
    · **设备端 2>/dev/null 必须**：tcpdump 的 stderr 提示文本会污染 stdout
      二进制流（真机踩坑，pcap 解析器 malformed 检测拒收污染流）
  → 消费任务（gpui task，代际号防竞态）：StreamChunk::Stdout(pcap 字节块)
    → RootCapturePipeline.feed（4KB 块增量）→ CaptureRecord 入有界缓存

RootCapturePipeline（domain/root_capture.rs，纯字节变换零 gpui）：
  PcapStreamParser（pcap.rs：增量解帧，大小端 magic/Ethernet/IPv4/TCP，
    任意边界切分，异常 incl_len 如实计数）
  → IpPacket（protocol!=6 跳过：UDP SIP 等非 HTTP/MQTT 范围外）
  → parse_tcp → TcpFlowTable（tcp_stream.rs：五元组 FlowKey 规范化双向同键、
    **中途接入**任意基准 seq（真机取证：tcpdump 启动时连接早已建立）、
    乱序缓存连锁冲刷/重传去重/seq 回绕、方向判定 SYN 权威+首见载荷启发、
    每方向有界 512 段/2MB 超限丢最旧+计数）
  → 每流协议分派（首见判定 + 流状态）：
     · MQTT 端口（用户配置+标准 1883）→ MqttStreamParser（mqtt.rs：14 类
       报文/粘包/分片/remaining 变长/中途接入重同步；CONNECT 凭据字段
       刻意不解析不落记录）→ MqttCapture
     · TLS（looks_like_tls 首段上行）→ probe_client_hello（tls_hello.rs：
       SNI/ALPN）→ TlsMeta（decrypt=NotViaProxy，**只记元数据不解密**，
       红线「加密数据不伪装明文」）；后续字节忽略
     · 其余 → HttpStreamParser（http_stream.rs：上行请求/下行响应，
       keep-alive 顺序配对、中途接入特征扫描重同步、EOF 界定 finish 冲刷、
       204/304 无体）→ 请求响应配对 → HttpCapture（CaptureMode::Tcpdump，
       body 经 decode_http_payload 解 gzip/charset——复用返工 R1 解码链）
  → 流关闭（FIN/RST+缓存空）冲刷 EOF 响应+未配对请求，清理该流解析器；
    抓包停止 finish_all 冲刷全部流（最后一批不丢）

停止/退出清理（D-035 pidfile 三重保险）：
  正常停止/进程退出：kill 本地 adb + 设备端 cleanup_tcpdump
    （pidfile 精确 kill+删文件，差集兜底 pidfile 缺失场景）
  应用崩溃（Drop 不执行/异常退出）：下次启动 cleanup_stale_pidfile 回收孤儿
  Drop 兜底：sync_kill_tcpdump_by_pidfile（std Command 同步有界，try_wait
    轮询 3 秒上限防卡退出）
  真机三场景验证：正常停止/WM_CLOSE 抓包中退出 → 设备端 0 残留；
  taskkill /F 崩溃 → 孤儿残留 + 重启 stale 回收成功（日志「已清理上次
  抓包残留进程：[25986]」）
```

- **真机实证杀本地 adb 不杀设备端 tcpdump**（su 派生进程脱离 adb 会话；
  `-w -` 写 stdout 时本地管道关闭 tcpdump 也不因 SIGPIPE 退出）——这是
  pidfile 精确清理的根本原因（差集在「启动后其它工具又起 tcpdump」时会
  误杀，pidfile 无此问题）。
- 与代理模式记录并入统一 CaptureRecord 模型（CaptureMode::Tcpdump 区分
  来源），UI 列表/详情/过滤/导出**不分裂**（总指令 5.7）；MQTT 详情面板
  按报文类型只列有意义字段（返工 R3：`mqtt_detail_rows`——Broker/采集恒在，
  Client ID 仅 CONNECT，Topic/QoS/Retain/DUP 仅 PUBLISH 且置位才列，
  Subscribe 列首个订阅主题，CONNACK/SUBACK 细节归 status_note；避免
  PINGREQ 等心跳报文整排「—」「✗/✗」误导）；Payload 优先大区（占满
  剩余高度+JSON 美化）+ 双复制按钮（复制 Payload / 复制整条报文）；
  列表行（报文类型+方向箭头/Topic/耗时）由本阶段实装数据源。
- 能力边界横幅常驻页面顶部（总指令 5.3）：全局代理 ≠ 全部流量；原生
  socket/直连 TCP 不经代理；Android 7+ 应用默认不信任用户 CA；Pinning/
  HTTP3/QUIC 无法捕获。**真机诊断实证（返工 R2）**：目标医护 App
  （com.itc.medicalcare）并发持有 MQTT 1883、绕过全局代理的直连明文
  HTTP :80、UDP SIP 5060 三类连接——前两类是「大部分接口抓不到」的
  结构性来源，**已由 M4 Root tcpdump 被动抓包覆盖**（真机验证 MQTT 全
  报文 + 直连 HTTP 请求响应完整捕获）；UDP SIP 语音非 HTTP/MQTT，本工具
  范围外。Root 模式覆盖代理模式看不见的直连 HTTP/明文 MQTT，代理模式
  覆盖可解密 HTTPS——两模式互补，用户按场景选择。
- CA 私钥仅本机（config 目录，不上传不导出——「导出 CA 证书」只含公钥
  证书 .crt）；导出诊断 JSON/HAR 前提示检查敏感数据；记录与导出头一律
  脱敏存储（与第十阶段同规则）。

### 3.4j 设备发现 UDP 数据流（udp_rescue.rs + device_discovery.rs + device_discovery.rs 页面，第十三阶段 N1/N2 已实现）

```
用户点击「开始发现」
  → DeviceDiscoveryView.start_scan：解析可选单播 IP（留空=受限广播 255.255.255.255:16666 与 :26666）
  → 代际号 +1、取消标志重置 → cx.spawn（前台）→ background_executor.spawn（阻塞 socket）
  → DeviceDiscoveryService.discover_blocking：
      按端口绑定/复用 UdpSocket（0.0.0.0:16666 普通系统、0.0.0.0:26666 养老系统）
      → set_broadcast(true) → set_read_timeout(100ms) → drain_pending 清空旧报文
      → 每个端口端点向自己端口的目标发送 FIND_DEVICE（85 字节，CMD: MedicalServer + DEVICE_TYPE: ANY）
      → 收集窗口 2.5s 内轮询两个端口 recv_from（取消标志置位即退出）
      → parse_device_response(文本, 来源 IP, 端点端口)：ITC 开头 + ACTIONCODE=MedicalRequestNet
        + CMD=MedicalClient（过滤自身广播回环与其它命令回执）→ 按 MAC 去重（upsert_device）
        → 记录 protocol_port（收到响应的桌面监听端口）
  → 结果经 update_in 回投页面：代际号不符则丢弃；更新列表/状态/勾选集合（仅保留可操作设备）
  → operation_log 记录扫描开始与结果（只读发现不弹危险确认）
  → 渲染期应用分组/过滤/排序（纯函数，D-050/D-051）：
      classify_group（全部/普通病区/ICU 病区/手术室病区/养老病区/其他，养老按 26666 端口区分）
      → device_matches_filter（IP/名称/类型，忽略大小写）
      → select_visible_devices（非 Android 排底部，组内保持发现顺序）
      → TabBar 分组（顺序由 DEVICE_GROUPS 决定）+ 过滤输入框（InputEvent::Change 重渲染，不重新发起发现）

用户点击行内「打开 ADB」或批量条「打开 ADB（N）」
  → AlertDialog Danger 二次确认（回显目标名称/类型/IP/UDP 端口/MAC 与全部参数；非 Android 灰显跳过）
  → 串行逐台（相邻间隔 300ms，可取消）：
      DeviceDiscoveryService.open_adb：单播 OPEN_ADB（108 字节，PHYSICAL_ADDRESS=<原样 MAC>）
        到 device.ip:protocol_port → 同端口等回执（MedicalRequestOpenAdb + MedicalClient）
        单次 1.5s、重试间隔 ≥2s、最多 3 次
      → 收到回执后经 AdbService 自动 adb connect <IP>:5555（短暂重试）
      → 逐台结果回写列表行并写 operation_log

用户点击行内「改 IP」/ 批量条「改 IP（N）」（N3，D-052）
  → 页内内联表单（单台预填当前 IP/掩码/网关/DNS；批量填基准 IP，按勾选顺序
    逐台 +1，掩码/网关/DNS 预填首台当前值）
  → UpdateIpConfig::parse（严格四段 IPv4/连续掩码/排除网络广播地址/
    IP≠网关；新 IP 与网关不同网段按 D-053 仅 subnet_warning 提示不阻断）
    + build_update_ip_packet 必需字段校验 + ip_conflicts_with_other_device
    + plan_incremental_ip_batch（批量，任一台非法整批拒绝），失败仅在表单内提示
  → AlertDialog Danger 二次确认：单台回显旧/新配置与全部参数（旧配置可回滚）；
    批量逐台预览原 IP → 新 IP 与配置；确认后关闭表单并串行下发：
      DeviceDiscoveryService.update_ip：单播 UPDATE_IP（MedicalModifyNet，
        PHYSICAL_ADDRESS_0=<MAC>，IP_0/MASK_0/GATEWAY_0/DNS_0，
        回显 DEVICE_NAME/DEVICE_TYPE）到旧 IP:protocol_port
      → 等 MedicalModifyNet + MedicalClient 回执（单次 1.5s、间隔 ≥2s、最多 3 次）
      → 收到回执记「已修改并收到回执」；超时记「已发送未收到回执（设备可能已重启）」
      → 旧/新配置与结果全部写 operation_log；提示按新 IP 重新发现/连接

用户点击行内「重启」/ 批量条「重启（N）」（N3，D-052）
  → AlertDialog Danger 二次确认（行内回显单台；批量逐台列出名称/类型/IP/UDP 端口/MAC）
  → build_restart_device_packet 强制携带目标 MAC（空 MAC 整批拒绝，单测锁定）
  → 串行下发 RESTART_DEVICE（MedicalRequestReboot）到各自 IP:protocol_port
  → 等 MedicalRequestReboot + MedicalClient 回执；超时记「已发送未收到回执（设备可能已重启）」
  → 结果与发送目标写 operation_log
```

- 非 Android 灰显（D-043）：`classify_chip(CHIP_INFORMATION)`——已知非 Android 前缀
  （ESP32/ESP8266/STM32 等）→ 行灰显、复选框禁用 + tooltip「非 Android 设备，不支持
  ADB 操作」、全选自动跳过并在批量条提示台数；Android SoC 前缀（rk/msm/...）与未知前缀
  均可操作（未知默认放行，避免误灰显等于功能不可用）。**禁止**用 TCP 探测 5555 作判定。
- `DEVICE_TYPE` 自由字符串原样展示，不做枚举白名单校验；「ADB 已在线」仅作辅助标记
  （读取 `DeviceService` 在线设备的 IP，不参与灰显判定）。
- 能力边界与风险常驻横幅（ITC 专用协议/App 未运行无效/协议无鉴权/广播仅同子网/
  Windows 防火墙入站 16666 与 26666）。协议细节见 DEVELOPMENT_PLAN.md 第十三阶段与
  PROGRESS.md「第十三阶段 N1 协议验证记录」。

### 3.5 配置持久化（第六阶段实际实现）

- TOML 文件（serde + toml + directories），实际路径：
  - Windows: `%APPDATA%\adb-desk\config\config.toml`（ProjectDirs::config_dir）
  - macOS: `~/Library/Application Support/adb-desk/config/config.toml`
- 当前字段：theme_mode、window_bounds、sidebar_collapsed、bottom_panel_open、
  `bottom_panel_height`（底部面板高度，顶部拖拽条可调 120~600px，
  拖拽中只写内存、save_on_close 统一落盘）、
  `adb_path`（手动指定的 adb，None=自动检测）、`selected_device`（全局当前设备序列号，
  离线时启动回退第一台在线设备）、`export_dir`（默认导出目录，None=导出时弹窗询问，
  弹窗中可选记住）、`logcat_buffer_capacity`（Logcat 有界缓存容量，
  默认 100000，字段级 serde(default) 函数保证旧配置兼容）、
  `[logcat_view]`（LogcatViewConfig 子表：time_format 时间显示格式 +
  show_pid/show_tid/show_level/show_tag 列开关，返工新增，serde default 兼容）、
  `[terminal]`（TerminalConfig 子表：history 命令历史 100 条上限 +
  favorites 收藏 + history_limit，第六阶段新增）、
  `[device_info]`（DeviceInfoConfig 子表：auto_refresh 默认开启 +
  refresh_secs 默认 1 秒、服务层钳制 ≥1，第六阶段新增，返工 G5/P3）、
  `scrcpy_path`（手动指定的 scrcpy 可执行文件路径，None=自动检测，
  第八阶段新增）、`[scrcpy]`（ScrcpyConfig 子表：max_size/bit_rate_mbps/
  max_fps/no_control/record 投屏参数，第八阶段新增，均 serde default 兼容）、
  `devices`（序列号 → {alias, favorite}）。
  另有独立持久化文件 `api_debug.json`（第十阶段：API 调试历史/收藏/环境/
  设置/Cookie 罐——历史含请求响应 Body，不进 TOML；见 3.4g）、
  `adb-desk-ca.crt`/`adb-desk-ca.key`（第十一阶段：本地 MITM CA 证书与
  私钥，config 同目录；私钥仅本机使用绝不导出/上传，导出对话框只给 .crt
  公钥证书；见 3.4h）。
  后续阶段追加过滤规则持久化等（新增字段必须 `#[serde(default)]`）。
- 写盘时机：低频状态变更即保存（主题/侧栏/面板/adb_path/别名/收藏/
  终端历史收藏/信息页刷新设置）；窗口位置在
  `on_window_should_close` 同步回调中保存（见 D-009，on_app_quit 不可靠）。
- 不引入 SQLite（除非后续确有需求，需记录决策）。

### 3.6 线程与进程模型（第五阶段已验证）

- UI 线程：gpui 主线程，只做渲染与轻状态更新；禁止任何阻塞 IO。
- gpui 前台执行器：`cx.spawn(async move |this, cx| ...)`，回投主线程更新实体。
- gpui 后台执行器：`cx.background_executor()` 跑耗时 future（ADB 命令、getprop 等）。
- 外部进程：`infra/process.rs` 用 **async-process**（smol 生态，与后台执行器同栈）
  异步管理子进程 stdout/stderr，**不再需要专用 OS 线程桥接**（D-012）。
  - 一次性命令：`run()` 返回 (ProcessHandle, Future)，超时用 select_biased + timer 竞速。
  - 长驻流：`spawn_streaming()` 把字节块经 `futures::channel::mpsc` 推给消费任务。
  - `ProcessHandle` Drop 即 kill，杜绝孤儿进程（track-devices/logcat 等）。
- 网络监控代理（第十一阶段，proxy_service.rs）：**独立 std 阻塞线程**——
  长驻代理任务若跑在 gpui smol 后台执行器上会饿死 ADB 命令等异步任务，
  故 accept 线程 + 每连接一线程（active_conns 原子计数，超上限 64 直接
  拒绝新连接防线程失控）；阻塞 IO 配
  30s 读写超时（取消后连接自然结束）；记录经**有界 async-channel
  send_blocking** 回传 gpui 消费任务（满则阻塞代理线程 = 天然背压）；
  ProxyServer Drop 即 stop（shutdown 标志 + 自连唤醒 accept + join）。
- 所有跨线程回 UI 必须经 `WeakEntity::update` / `AsyncApp::update`。

## 4. 核心数据结构（domain 层，已实现）

```rust
// domain/device.rs（第二阶段）
pub enum DeviceState {
    Online, Offline, Unauthorized, Authorizing,
    Recovery, Rescue, Bootloader, Sideload,
    Unknown(String),   // 保留 ADB 原始状态字符串，不丢弃
}
pub enum ConnectionType { Usb, Wireless, Emulator }  // 由 serial 推断
pub struct Device {
    pub serial: String,
    pub state: DeviceState,
    pub connection: ConnectionType,
    pub model: Option<String>,          // devices -l 的 model（下划线转空格）
    pub product: Option<String>,
    pub android_version: Option<String>,// getprop ro.build.version.release
    pub sdk_version: Option<u32>,       // getprop ro.build.version.sdk
    pub alias: Option<String>,          // 用户自定义名称（本地配置）
    pub favorite: bool,
}

// domain/file.rs（第三阶段）
pub enum FileKind { File, Dir, Symlink, Other }   // ls -l 权限串首字符
pub struct FileEntry {          // 设备端条目（toybox ls -la 解析）
    pub name: String,           // 文件名（可含空格；符号链接已剥离 " -> target"）
    pub kind: FileKind,
    pub size: u64,
    pub modified: String,       // "YYYY-MM-DD HH:MM"（ADB 原始格式）
    pub permissions: String,    // 如 rw-rw----
    pub owner: String,
    pub group: String,
    pub link_target: Option<String>,
}
pub struct LocalEntry { name, kind, size, modified_unix, path }  // 本地条目
pub enum DeviceFileErrorKind { PermissionDenied, NotFound, Other }

// domain/log.rs（第四阶段）
pub enum LogLevel { Verbose, Debug, Info, Warn, Error, Fatal, Unknown(char) }  // 保留原始字符
pub struct LogEntry {
    pub timestamp: String,      // threadtime 原文 "MM-DD HH:MM:SS.mmm"（不含年份）
    pub pid: u32, pub tid: u32,
    pub level: LogLevel, pub tag: String, pub message: String,
    pub is_continuation: bool,      // 无表头续行（多行消息/堆栈），继承上一条表头
    pub is_fatal_exception: bool,   // FATAL 级别或消息含 "FATAL EXCEPTION"
    pub is_caused_by: bool,         // 消息以 "Caused by" 开头
}
// domain/log_filter.rs（第四阶段）
pub struct LogFilter { min_level, pid, process, pid_set, tag, keyword, regex, regex_text, regex_error }

// domain/net_capture.rs（第十一阶段，统一数据模型）
pub enum CaptureMode { Proxy, Tcpdump }              // 代理 / 抓包（label）
pub enum DecryptStatus {                              // 七分类（总指令 5.4）
    Decrypted, CapturedNotDecrypted, CertUntrusted,
    PinningFailed, NotViaProxy, HandshakeFailed,      // + label()
}
pub enum CaptureRecord {                              // serde 外部标签枚举
    Http(Box<HttpCapture>), Tls(Box<TlsMeta>), Mqtt(Box<MqttCapture>),
}
pub struct HttpCapture {                              // 明文 HTTP / 解密后 HTTPS 同构
    timestamp_unix, method, url, host, path,          // url 保留原始百分号编码（显示层解码，返工 R2）
    request_headers: Vec<(String,String)>, request_body: Option<String>,
    request_body_note: Option<String>,                // 解码说明：gzip/GBK/截断/二进制标注（返工 R1，serde default 兼容）
    status: Option<u16>, response_headers, response_body: Option<String>,
    response_body_note: Option<String>,
    duration_ms, request_size, response_size,         // size = 解码后字节数
    mode: CaptureMode, decrypt: DecryptStatus, is_https: bool,
    client_addr: Option<String>, server_addr: Option<String>,
}
pub struct TlsMeta {                                  // 未解密隧道：只含合法元数据
    timestamp_unix, sni, target, duration_ms, tls_version,
    cert_subject, mode, decrypt, note,               // 禁止伪装成明文
}
pub struct MqttCapture { /* M3 实现，模型先就位：Broker/ClientID/Topic/Payload/QoS/… */ }
pub struct CaptureFilter { keyword, method, status, mode, decrypt, kind }  // 六维过滤
```

解析/工具函数（均有单元测试，domain 层不依赖 gpui）：
`parse_devices_output`（devices -l）、`parse_track_devices_payload`、
`split_track_frames`（长度前缀分帧，含 Windows `\r\n` 兼容，KI-009）、
`apply_props`（getprop 键值合并）、`parse_ls_output`（toybox ls -la，
前 7 列固定 + 剩余为文件名，多空格对齐安全）、`classify_device_error`
（权限/不存在分类 + 中文解释）、`device_path_join`/`device_path_parent`/
`normalize_device_path`、`human_size`、`format_unix_time`、
`LogcatParser::feed_line`（threadtime 表头解析 + 续行归属）、
`LineFramer::push`（字节流分帧）、`parse_ps_pids`（ps -A → PID 集合）、
`stack_block_range`（堆栈块聚合范围）、`LogEntry::to_threadtime`（原格式重建）、
`LogFilter::matches`（多维 AND 过滤，无分配大小写不敏感子串匹配）、
`sanitize_file_component`（文件名非法字符替换，无线序列号含冒号）、
`compact_stamp`（含秒紧凑时间戳，同分钟多次截图不重名）、
`is_png`（PNG 魔数校验）、`mp4_has_moov`（MP4 顶层 box 扫描，moov
缺失 = 不可播放，D-027/D-030 收尾校验）、`explain_record_failure`（录屏
失败中文解释）、`build_args`（scrcpy argv 组装，数值参数强类型无注入面）、
`window_title`（--window-title 与优雅停止窗口查找共用单一来源）、
`params_summary`（会话列表参数摘要）、`parse_scrcpy_version`
（"scrcpy 5.1 <url>" 首行解析）、`build_url`（Query 追加+百分号编码，
第十阶段）、`auth_headers`/`base64_encode`（Basic 认证自实现，RFC 4648
测试向量验证）、`encode_body`（JSON/Raw/urlencoded/multipart 四形态，
multipart 手写 RFC 7578）、`format_json`（**保序** JSON 美化——serde_json
默认 BTreeMap 会重排键，调试场景不可接受，自实现递归下降拷贝原文 token）、
`classify_content`（Content-Type 优先+内容嗅探）、`mask_headers`/
`is_sensitive_header`（9 项白名单脱敏）、`substitute_vars`（{{name}}
替换，未定义原样保留）、`parse_set_cookie`/`CookieJar`（域后缀+路径前缀
匹配、host-only 语义、过期剔除）、`export_har`（HAR 1.2，脱敏头）。
第十一阶段（net_capture.rs）：`parse_request_head`/`parse_response_head`
（httparse 流式头解析，64KB 上限）、`header_get`/`content_length`/
`is_chunked`、`rebuild_url`（绝对形态重建，**保留非标端口 authority**——
集成测试发现的丢端口 502 bug 已修+回归测试）、`mask_capture_headers`
（复用 api_debug 脱敏规则）、`CaptureFilter::matches`（六维 AND 过滤）、
`export_json_diagnostic`（原始记录全保真）/`export_capture_har`（HAR 1.2，
含 _captureMode/_decryptStatus/_requestBodyNote/_responseBodyNote 扩展
字段，TLS/MQTT 不进 HAR）。返工 R1/R2 新增：`ChunkedDecoder`（增量帧
解析，块长驱动，chunk-ext/trailer/大写块长/非法块长全覆盖）、
`decode_http_body`（解帧→gzip/deflate 解压→声明 charset/UTF-8/GBK 回退
→二进制诚实标注；Brotli 不支持则说明，D-034）、`decode_url_for_display`
（仅 query 百分号解码，path/`+` 刻意不动）、`split_query_params`
（详情参数表数据源）。

## 5. 服务依赖关系

```
UI pages ──► DeviceService ──► AdbService ──► infra::process
FileBrowser(实体页) ──► FileManagerService ──► AdbService
        └────────────► TransferCenter(Entity, Root 长驻) ──► FileManagerService
LogcatView(实体页) ──► LogcatService(Entity, Root 长驻) ──► AdbService
AppsView(实体页) ──► ApkManagerService ──► AdbService
        └──────────► TransferCenter(导出 APK 复用统一传输通道)
DeviceInfoView(实体页) ──► DeviceInfoService ──► AdbService
TerminalView(实体页) ──► CommandService ──► AdbService(executor) ──► infra::process
CaptureView(实体页) ──► ScreenCaptureService(Entity, Root 长驻) ──► AdbService
        └───────────► TransferCenter(录屏结束自动拉取复用统一传输通道)
ScrcpyView(实体页) ──► ScrcpyService(Entity, Root 长驻) ──► infra::process
                     （spawn_streaming_env 拉起官方 scrcpy.exe，不经 AdbService；
                      ADB 环境变量指向项目选定 adb，D-029）
ApiDebugView(实体页) ──► ApiDebugService(Entity, Root 长驻) ──► ureq(后台执行器
                     阻塞调用，rustls+ring，D-031；不经 AdbService——纯本地网络
                     功能，与设备无关)
NetworkMonitorView(实体页) ──► NetworkMonitorService(Entity, Root 长驻)
        ├──► CertAuthority(rcgen CA 生成/持久化/按 SNI 签发叶子)
        ├──► ProxyServer(独立 std 阻塞线程代理：明文 HTTP + CONNECT MITM，
        │    rustls；有界 async-channel 记录回传服务消费任务)
        ├──► AdbService(settings put/get global http_proxy 设置/恢复设备代理
        │    + probe_capability 能力探测 + exec-out 流式 tcpdump，M4)
        └──► RootCapturePipeline(M4 被动抓包管线，domain 纯函数：
             pcap 解帧 → TcpFlowTable 流重组 → MQTT/HTTP/TLS ClientHello
             协议分派 → CaptureRecord(Tcpdump) 统一模型)
DeviceDiscoveryView(实体页) ──► DeviceDiscoveryService（std::net::UdpSocket，
                     不经 AdbService——UDP 发现通路独立于 ADB，D-042；
                     仅读取 DeviceService 在线状态作辅助标记）
```

- AdbService 不依赖任何上层服务，内部 adb_path 为 `Arc<Mutex<Option<PathBuf>>>`，
  所有克隆（DeviceService/FileManagerService/TransferCenter/LogcatService/
  ApkManagerService/DeviceInfoService/CommandService/ScreenCaptureService
  各自持有）共享同一路径，
  ADB 检测完成后设置一次全局生效；`executor()` 访问器供 CommandService
  直接 spawn_streaming adb 进程（终端命令不走 run_with 的一次性语义）。
- DeviceService 是设备信息唯一来源；FileBrowser/LogcatView/AppsView/
  DeviceInfoView/TerminalView 的目标设备序列号由 Root 在 DeviceService
  observe 回调与 select_device 中同步（事件上下文，非渲染期；返工 F3 补齐
  select_device 对信息页/终端页的同步）。
- TransferCenter 由 Root 长驻持有：切离文件管理页传输不中断；底部面板任务 Tab
  直接渲染该实体（Entity 渲染天然规避 KI-011 反向读取问题）。
  AppsView 导出 APK 同样复用 TransferCenter.download（进度/取消/任务面板统一）。
- LogcatService 由 Root 长驻持有，但**会话随页面激活**：进入 Logcat 页 start、
  离开 stop（约束 3.4-9：未激活模块不留后台任务）；LogcatView 是其唯一订阅者
  （Appended/Rebuilt/StatusChanged 事件驱动虚拟列表增量更新）。
- ApkManagerService 无状态可 Clone（同 FileManagerService 形态）：全部为一次性
  查询/操作命令，无长驻进程、无轮询（约束 3.4-6）；危险操作（卸载/清数据）由
  AppsView 的 AlertDialog 二次确认后才调用服务（约束 3.5-2）。
- DeviceInfoService/CommandService 同为无状态可 Clone 形态：信息页静态信息
  页面级缓存、动态信息手动/用户配置的自动刷新（间隔钳制 ≥5 秒、离开页面
  deactivate 停止，见 3.4b）；终端单命令模型，运行中的 adb 进程句柄由
  TerminalView 持有（Drop 即 kill），历史/收藏经 Root 持久化到 config。
- ScreenCaptureService 由 Root 长驻持有（Entity），**录屏跨页面继续**（与
  TransferCenter 同语义，区别于 LogcatService 的会话随页面激活）：录屏中
  拒绝切设备（pending_serial 挂起，会话结束自动应用）；CaptureView 是其
  订阅者（StatusChanged/ScreenshotTaken/NeedPull 事件驱动）；拉取经
  TransferCenter::download 统一通道（返回 task_id，TaskFinished 按 id
  识别）。见 3.4e。
- ScrcpyService 由 Root 长驻持有（Entity）：多设备会话并发
  （HashMap<serial, 会话>）、投屏跨页面存活；启动注入 ADB 环境变量
  （D-029）、停止走 WM_CLOSE 优雅退出（D-030，录屏 moov 完整性关键）；
  设备断开由 Root 在 DeviceService observe 回调中调 on_device_disconnected
  兜底清理（幂等标记）。见 3.4f。
- ApiDebugService 由 Root 长驻持有（Entity，阶段十）：编辑态 draft 也在
  服务里（跨页面保留）；发送为后台执行器上的阻塞 ureq 调用（D-031，
  UI 主线程零阻塞）；软取消（代际号丢弃飞行结果）；Cookie 罐/历史
  （有界 100 条，头脱敏+Body 截断 100KB 存储）/收藏/环境变量持久化到
  独立 `api_debug.json`（config 同目录；历史含 Body 不进 TOML）；
  与设备无关（不经 AdbService/DeviceService）。见 3.4g。
- NetworkMonitorService 由 Root 长驻持有（Entity，阶段十一）：**监控会话
  跨页面存活**（与 TransferCenter/ScrcpyService 同语义，区别于 Logcat
  的会话随页面激活——代理中断会丢流量）；记录缓存有界 5000、channel
  有界 512（背压）；**双模式互斥**（Standard 代理 / Root tcpdump，同一
  时刻只运行一种）：代理模式设备代理设置/恢复经 AdbService（原值保存、
  空值归一 `:0`、异常退出 Drop 兜底），Root 模式 spawn_streaming 拉起
  `adb exec-out su 0 sh -c tcpdump` 流式 pcap → RootCapturePipeline 解析入库
  （pidfile 三重清理，D-035）；设备断开由 Root observe 回调联动
  on_device_disconnected 停止；NetworkMonitorView 是其唯一订阅者
  （Changed 事件驱动）。见 3.4h（代理）/ 3.4i（Root 抓包）。
- 模块间通过服务接口交互，禁止页面直接互相持有状态。
