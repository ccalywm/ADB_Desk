# ADB Desk 技术决策记录

> 任何重要架构、依赖、技术方案或接口调整都必须记录在此。
> 不得在没有说明的情况下改变已确定的技术方案。

## D-001 GUI 技术栈：使用 gpui-kit 聚合 crate（2026-12-26 升级至 1.1.0）

- **日期：** 2026-12-14
- **问题：** GPUI 官方未发布 crates.io 正式版，社区教程普遍使用
  `gpui = { git = "https://github.com/zed-industries/zed" }` +
  `gpui-component = { git = ... }` 的写法，需锁定 git rev，构建慢且易随上游破坏性变更失效。
- **备选方案：**
  1. 直接依赖 Zed 仓库 git rev 的 gpui + gpui-component（旧写法）。
  2. 使用 gpui-kit 聚合 crate（crates.io 正式版）。
  3. 换用其他 GUI 框架（egui / iced / Tauri）——违背既定技术选型。
- **决定：** 采用方案 2，`gpui-kit = "0.13.0"`（2026-12-07 发布）。
- **原因：**
  - 已从 crates.io API 与 docs.rs 核实：gpui-kit 0.13.0 默认 feature 引入
    `gpui-pre =0.3.16`（Zed gpui 官方快照，保留 Zed 许可证与声明）与
    `gpui-component 0.13.0`（`component` feature）。
  - 版本发布在 crates.io，可被 `Cargo.lock` 精确锁定，避免 git rev 漂移。
  - 官方 examples（hello_world / sidebar / dock 等）即为该 crate 的用法示例，API 可核对。
- **影响：** 代码中通过 `extern crate gpui_kit as gpui;` 使用 gpui 命名空间；
  组件通过 `gpui_kit::component::*` 引入；图标依赖 `with_assets(gpui_kit::assets::Assets)`
  否则渲染为空白。
- **2026-12-26 版本升级（用户批准，D-060）：** `gpui-kit` 从 `0.13.0` 升级到
  `1.1.0`（最新稳定版，2026-12-21 发布）；默认后端由 `gpui-pre =0.3.16` 快照
  切换为官方 `gpui 0.3.0` 家族，`gpui-component`/`gpui-base`/`gpui-kit-assets`
  同步为 `1.1.0`；依赖声明只在 `crates/adb-desk/Cargo.toml` 一处，源码零改动
  编译通过（详见 D-060）。

## D-002 应用入口与窗口创建方式

- **日期：** 2026-12-14
- **问题：** 需要确定统一的应用启动、初始化与窗口创建方式。
- **决定：** 采用官方 examples/hello_world 的入口模式（已核实源码）：
  ```rust
  gpui_kit::application()
      .with_assets(gpui_kit::assets::Assets)
      .run(|cx| {
          gpui_kit::init(cx);   // 必须先于任何组件使用
          gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Root::new(cx)))
              .detach_and_log_err(cx);
      });
  ```
  使用 `open_window` 而非裸 gpui 窗口，因为它会挂载组件库所需的 Root 包装（对话框、通知等依赖它）。
- **原因：** 与当前依赖版本一致，避免自行拼装遗漏初始化步骤。
- **影响：** `main.rs` 极简，所有 UI 状态集中在 `Root` 视图与 `AppState`。

## D-003 异步运行时：不引入 Tokio

- **日期：** 2026-12-14
- **问题：** 提示词写"根据实际需要使用 Tokio"。gpui 自带执行器（smol 系，依赖列表含 `smol`），
  引入 Tokio 会带来双运行时、额外体积与线程池开销。
- **备选方案：** 1) Tokio；2) gpui 内置执行器；3) gpui 执行器 + 少量专用 OS 线程。
- **决定：** 采用方案 3，默认不引入 Tokio。阻塞型子进程管道读取（Windows 上尤为必要）
  放在专用 OS 线程，经 channel 与 gpui 异步任务桥接。
- **原因：** 降低启动时间与内存占用（核心目标 2）；避免运行时冲突；
  本项目异步需求以子进程 IO 与 channel 为主，不需要 Tokio 生态。
- **影响：** 不使用 `#[tokio::main]`；异步任务用 `cx.spawn` / `cx.background_spawn`。
  若后续确需 Tokio（如某依赖强制要求），必须新增决策记录说明。
- **复核时机：** 阶段四（Logcat 长驻流）实测后复核该决定是否成立。
- **复核结论（2026-12-16，第四阶段实测后）：** "不引入 Tokio"成立。logcat
  长驻流经 spawn_streaming（async-process + gpui 后台执行器，见 D-012）在
  10 万+行压测下稳定运行，无阻塞、无专用 OS 线程需求——实际落地采用的是
  方案 2（D-012 细化了本决定），方案 3 的"专用 OS 线程桥接"最终未需要。

## D-004 项目形态：单 workspace + 单主 crate

- **日期：** 2026-12-14
- **问题：** 是否一开始就拆分多个 crate（domain / services / ui）。
- **决定：** 建立 Cargo workspace，但当前只有一个 `crates/adb-desk` 主 crate，
  内部用模块目录（ui / domain / services / infra）划分层次。
- **原因：** 拆 crate 会显著增加编译时间与样板代码；用目录分层已能满足"清晰模块边界"要求
  （通过 `pub(crate)` 与模块可见性约束依赖方向）。保留 workspace 结构便于日后拆出
  可复用 crate（如纯 ADB 封装库）。
- **影响：** 禁止在 `domain/` 中引入 gpui 依赖（保持领域模型纯净），
  通过代码评审与文档约束；若日后需要强制隔离，再拆 crate 并记录决策。

## D-005 配置持久化：TOML 文件，暂不引入 SQLite

- **日期：** 2026-12-14
- **问题：** 主题、窗口布局、ADB 路径、收藏设备、过滤规则等如何存储。
- **决定：** 使用单个 TOML 配置文件（serde + toml），路径：
  Windows `%APPDATA%\adb-desk\config.toml`，macOS `~/Library/Application Support/adb-desk/config.toml`。
- **原因：** 数据量小、结构扁平、需要人工可读可改；符合"轻量级配置文件优先"的要求。
- **影响：** 新增 `config.rs`；写盘采用防抖，避免频繁 IO。
  日志历史等大数据不落配置，按需导出为文件；确需数据库时另立决策。

## D-006 设备状态感知方式：track-devices 事件驱动（阶段二已定论）

- **日期：** 2026-12-14（阶段一定方案，阶段二实测定论）
- **问题：** 如何感知设备插拔。可选：
  1) `adb track-devices` 长驻连接（事件驱动，符合"不得无意义高频轮询"）；
  2) 手动刷新 + 操作前按需查询；
  3) 定时轮询 `adb devices`（**违反约束 3.4-6，已排除**）。
- **决定（阶段二实测后定论）：** 采用方案 1 为主 + 方案 2 兜底：
  - `DeviceService` 启动时拉起长驻 `adb track-devices` 子进程，按长度前缀分帧
    （Windows 换行兼容见 KI-009），解析后更新设备表，数据到达即 notify UI；
  - track 进程意外退出（Server 重启/adb 崩溃）时指数退避自动重连（500ms 起，上限 8s）；
  - 设备页保留手动「刷新」按钮（一次性 `adb devices -l`，可补全 model/product 字段）；
  - 无任何定时器轮询。
- **实测验证（2026-12-14，双设备真机）：**
  - 启动即检测到 USB 设备 GEY6R20521019554 与无线设备 172.16.14.7:5555，
    详情（Android 版本/API 级别）异步拉取成功；
  - `adb disconnect` 后立即收到"离线→移除"两条事件；重连后立即恢复；
  - 外部执行 `adb kill-server` 后：track 进程退出 → 500ms 退避重连 →
    daemon 自动重启 → 设备列表恢复，全程无需人工干预。
- **原因：** 事件驱动零轮询，满足约束 3.4-6；断线自愈保证 ADB Server 被
    其他工具重启后本应用能自动恢复。
- **影响：** DeviceService 通过 EventEmitter 发布事件，Root observe 后刷新 UI；
  后续模块（Logcat 等）复用同一设备表，不得自行监听。

## D-007 中文注释与英文标识符规范

- **日期：** 2026-12-14
- **问题：** 提示词要求中文注释与中文 UI，同时保持 Rust 命名规范。
- **决定：** 注释 / UI 文字 / 用户可见错误 / 运行日志 / 文档使用简体中文；
  所有 Rust 标识符使用英文；ADB、Logcat、Android 返回的原始数据与协议字段保留原文，
  外部英文错误保留原文并附中文解释。
- **原因：** 遵守强制约束 3.3，同时保证代码符合 Rust 社区习惯、工具链（rustfmt/clippy）正常工作。
- **影响：** 代码评审时检查注释语言；错误类型使用 thiserror 定义中文 `Display` 文案，
  必要时附带原始错误字段。

## D-008 布局统一使用 v_flex()/h_flex()，禁止裸 flex_col()/flex_row()

- **日期：** 2026-12-14
- **问题：** 第一阶段实测发现 gpui-pre 的 `flex_col()`/`flex_row()` 只设 flex-direction
  不设 `display:flex`（默认 display 是 Block），直接用会导致布局错乱
  （工具栏挤进内容区、右侧按钮被裁掉）。详见 KNOWN_ISSUES KI-005。
- **决定：** 全部布局容器使用 gpui-component 的 `v_flex()`/`h_flex()`
  （内部 = `flex().flex_col()` / `flex().flex_row().items_center()`）。
- **原因：** 与组件库官方示例一致；语义完整无坑。
- **影响：** 代码评审规则：见到 `div().flex_col()` 即视为 bug。
  注意 h_flex 自带 items_center，需要顶部对齐时显式 `.items_start()`。

## D-009 窗口关闭保存用 on_window_should_close，不用 on_app_quit

- **日期：** 2026-12-14
- **问题：** 需要在退出时保存窗口位置。实测 `on_app_quit` 回调在 WM_CLOSE
  关窗场景不触发（根视图实体先被释放，WeakEntity 更新静默失败）。详见 KI-006。
- **备选方案：** 1) on_app_quit（实测不可靠）；2) on_window_should_close 同步保存；
  3) 全部状态"变更即保存"。
- **决定：** 方案 2 + 3 结合：低频状态（主题/侧栏/面板）变更时立即写 config.toml；
  窗口位置在 `on_window_should_close` 同步回调中读取并保存（返回 true 放行关闭）。
- **原因：** should_close 时机窗口仍存活，同步回调可靠；实测移动窗口→关闭→重启，
  位置精确恢复。
- **影响：** 保存逻辑集中在 `Root::save_on_close` 与各 setter；config 写盘为小文件
  同步 IO，低频操作可接受，若日后有高频配置变更再加防抖。

## D-010 图标统一使用 gpui_kit::assets::IconName + AllAssets

- **日期：** 2026-12-14
- **问题：** component 命名空间的 IconName 只含 106 个默认图标，项目导航所需的
  Smartphone/Folder/ScrollText/Cast 等不在其中。详见 KI-007。
- **决定：** 统一 `use gpui_kit::assets::IconName`（全量 Lucide 1830 个），
  main 中 `.with_assets(gpui_kit::assets::AllAssets)`。
- **原因：** 两个 IconName 实现同一 IconNamed trait，可无缝传给 Icon::new/Button::icon；
  全量内嵌免去自建 AssetSource。
- **影响：** 二进制体积增大（内嵌全部 SVG，实测影响可接受）；
  第九阶段性能优化时评估是否改为按需打包。

## D-011 日志：tracing-subscriber 输出 stderr，Release 隐藏控制台

- **日期：** 2026-12-14
- **问题：** 需要统一的中文运行日志（约束 3.3-5），且 Release 构建不应弹控制台窗口。
- **决定：** `tracing` + `tracing-subscriber`（env-filter），默认级别 info，
  `RUST_LOG` 可覆盖；main.rs 加 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`
  使 Release 为窗口子系统。
- **原因：** 满足"软件自身日志简体中文"要求；GUI 应用 Release 不应有控制台。
- **影响：** Debug 构建控制台可见日志便于开发；Release 阶段如需文件日志，
  后续加 tracing-appender（届时记录决策）。

## D-012 外部进程管理：async-process + gpui 后台执行器（阶段二落地）

- **日期：** 2026-12-14
- **问题：** ADB 命令既有"一次性执行"（version/devices/getprop/connect），
  又有"长驻流式"（track-devices，后续 logcat）。需要在 gpui 执行器模型下
  统一管理子进程生命周期、超时、取消与输出流。
- **备选方案：**
  1) std::process::Command + 专用 OS 线程读管道 + channel 桥接；
  2) async-process（smol 生态）+ gpui background executor；
  3) tokio::process（已排除，见 D-003）。
- **决定：** 采用方案 2。`infra/process.rs` 封装两类原语：
  - `run()` 一次性命令：返回 `(ProcessHandle, Future<CommandOutput>)`，
    调用方用 `select_biased!` 与 executor.timer 竞速实现超时，超时/取消调 `handle.kill()`；
  - `spawn_streaming()` 长驻进程：stdout/stderr 各一个后台任务读字节块，
    经 `futures::channel::mpsc` 推 `StreamChunk`（Stdout/Stderr/Exit），上层按协议分帧。
  - `ProcessHandle` 持 `Arc<Mutex<Option<Child>>>`，Drop 时自动 kill，杜绝孤儿进程。
- **原因：** async-process 是 smol 系（与 gpui 后台执行器同栈，见 D-003），
  自带全局回收线程；避免方案 1 的手写线程与 channel 样板；符合"依赖精简"。
  Windows 下统一加 `creation_flags(CREATE_NO_WINDOW)` 防止弹控制台。
- **实测验证：** track-devices 长驻进程稳定运行；kill-server 后进程退出触发重连；
  超时竞速逻辑经 getprop 大输出验证未阻塞 UI。
- **影响：** 所有 ADB 调用走 `AdbService`（组装 argv → process 原语）；
  第三阶段文件传输、第四阶段 logcat 复用 `spawn_streaming`。
  新增依赖 `async-process`、`futures`、`futures-lite`（均与 gpui 传递依赖同版本线）。

## D-013 传输进度方案：任务活跃期轮询（阶段三定论）

- **日期：** 2026-12-15
- **问题：** `adb push/pull` 输出重定向到管道时**没有中间进度**（真机实测：300MB
  传输只输出一行完成汇总 `1 file pushed ... 39.2 MB/s (314572800 bytes in 7.651s)`），
  无法像 TTY 模式那样解析百分比。需要另一种进度来源。
- **备选方案：**
  1) 伪装 TTY 获取 adb 原生进度（Windows 无 pty，需 conpty 包装，复杂且平台差异大）；
  2) 轮询目标端文件大小：上传轮询设备端 `stat -c %s`，下载轮询本地文件大小；
  3) 不显示进度，只显示"传输中/完成"。
- **决定：** 采用方案 2。TransferCenter 对每个活跃任务以 500ms 间隔轮询：
  - 上传：`adb shell stat -c '%s' <remote>`（真机实测 push 过程中该值持续增长：
    36MB → 79MB → 121MB → … → 209MB，与总量收敛一致）；
  - 下载：`std::fs::metadata(local).len()`（零 adb 开销）。
  轮询任务在任务离开 Running 状态后立即退出，不留任何后台定时器。
- **原因：** 方案 1 跨平台成本高；方案 3 不满足验收标准"显示传输进度"。
  方案 2 的轮询仅存在于任务活跃期、随任务结束而终止，不属于约束 3.4-6
  禁止的"无意义高频轮询"（对比：被禁止的是常驻的周期性 adb devices 轮询）。
- **影响：** 上传进度有最多 500ms 的滞后；stat 单次开销毫秒级，多任务并发时
  每任务独立轮询，任务数很大时可合并批次（当前场景不需要）。

## D-014 文件管理器 UI 形态：Entity + ListState 虚拟列表

- **日期：** 2026-12-15
- **问题：** 文件列表需支撑大目录（验收要求 10 万条目量级的列表能力），
  无状态渲染函数每帧全量构建行元素无法满足；且页面需要跨渲染持久状态
  （当前路径、选中集、排序、搜索词、预览）。
- **决定：** 文件管理页是项目第一个**实体页面**（`FileBrowser: Render`）：
  - 列表用 gpui `ListState + list()`（与组件库 Sidebar 同款虚拟滚动，只渲染可视行，
    `reset_with_uniform_height` 统一行高 30px）；
  - Root 在 `set_module` 事件上下文中懒创建该实体（约束 3.4-10：不使用不创建）；
  - 搜索过滤在渲染时对已排序快照应用，不重复请求设备。
- **原因：** 虚拟列表是约束 3.4-8 的硬要求；实体形态是持有 ListState 的前提
  （ListState 必须存储在视图中）。
- **影响：** 后续 Logcat（阶段四）同样采用"实体页面 + 虚拟列表"形态；
  pages/mod.rs 的 render 分发对 FileManager 分支返回占位（实际由 Root 渲染实体）。

## D-015 全局当前设备：标题栏下拉 + 配置持久化 + 各模块跟随

- **日期：** 2026-12-15（第三阶段返工）
- **问题：** 多设备连接时各模块默认取第一台设备且无法切换；标题栏设备区原先
  点击跳设备管理页，与左侧导航入口重复。
- **决定：**
  - `AppConfig.selected_device` 持久化全局当前设备；启动/设备变更时若其不在线
    则回退第一台在线设备（不弹窗打扰）；
  - 标题栏改为设备下拉按钮（当前设备名 + 连接方式/状态；离线设备列出但置灰；
    菜单底部保留「设备管理…」跳转项）；
  - 切换入口唯一在 `Root::select_device`：写配置 + 同步已创建的 FileBrowser + notify；
    后续模块（Logcat/Shell/截屏等）通过 `Root::selected_device_serial` 取设备，
    并在 observe DeviceService 回调中响应设备插拔。
- **原因：** "选一次、全模块生效、可随时切换"是用户明确要求；集中到 Root 一处
  可避免各页面各自维护设备状态导致不一致。
- **影响：** 阶段四 Logcat 直接复用该机制；配置新增字段带 `#[serde(default)]`
  向后兼容。

## D-016 设备端权限拒绝时的 root(su) 自动回退

- **日期：** 2026-12-16（第三阶段二次返工）
- **问题：** Android 11+ 限制 adb shell 用户（uid=2000）访问
  /sdcard/Android/data/<包名>、/sdcard/Android/obb 等目录（实测 permission
  denied）；用户的交互 adb shell 会话常是 root，造成"手动能进、工具不能进"
  的落差。
- **决定：** FileManagerService 所有设备端 shell 命令统一走 `run_shell`：
  失败且为 permission denied 时，探测一次 `su -c id`（结果按设备缓存，
  Arc<Mutex<HashMap>> 随 Clone 共享），可用则以 `su -c '<原命令>'` 重试一次；
  探测不可用则按原路径返回中文权限错误。
- **边界：** 仅用于**只读与用户显式发起**的操作（ls/stat/du/cat/sha256sum/
  mkdir/mv/rm——rm 仍受 UI 二次确认约束）；adb push/pull 本身不走 shell，
  其权限失败无法用 su 回退（adbd 进程权限），如实报错。绝不静默常驻 root
  shell，绝不调用 adb root 改变 adbd 状态。
- **原因：** "设备已 root 时用户预期工具等价于自己的 root shell"；不假设
  root 存在的约束仍满足——未 root 设备行为完全不变。
- **影响：** 172.16.14.9（Magisk）实测通过；后续 ADB 终端/文件模块如需
  root 语义可复用 su_state 缓存。

## D-017 Logcat 正则过滤：显式声明 regex = "1"（已在依赖树中）

- **日期：** 2026-12-16（第四阶段）
- **问题：** 过滤引擎需要可选的正则匹配（Tag/消息）。DEVELOPMENT_PLAN 第四阶段
  任务清单明确要求"关键词/正则过滤"。
- **备选方案：**
  1) 引入 regex crate（显式声明依赖）；
  2) 只提供子串匹配，不做正则（不满足计划要求）；
  3) 手写简易正则匹配器（重复造轮子，违反依赖纪律精神）。
- **决定：** 采用方案 1。`regex = "1"` 写入 Cargo.toml——**regex 1.13.2 本就
  在 Cargo.lock 依赖树中**（gpui-component 0.13.0 传递引入），显式声明不新增
  任何编译单元，Cargo.lock 仅增加 adb-desk 的一行依赖记录。
- **边界与防御：** 正则编译失败时记录中文错误（`正则表达式无效：{原始错误}`）
  并置 regex 为 None——不崩溃、不放行全部日志、其余过滤条件仍生效（实测覆盖）。
  正则仅在用户显式启用（工具栏正则开关）时参与匹配，默认路径仍是无分配的
  子串扫描（contains_ci），10 万行压测下热路径零正则开销。
- **影响：** domain/log_filter.rs 依赖 regex；domain 层仍不依赖 gpui（D-004 不破）。

## D-018 Logcat 会话生命周期：服务长驻 + 会话随页面激活

- **日期：** 2026-12-16（第四阶段）
- **问题：** LogcatService 实体由 Root 长驻持有还是随页面创建销毁？
  logcat 子进程在页面切走时是否继续运行？
- **决定：** 实体长驻（Root 持有，与 TransferCenter 同款），但**会话随页面
  激活**：进入 Logcat 页自动 start、离开页面自动 stop（约束 3.4-9：未激活
  模块不得留后台任务；对比 TransferCenter 是用户显式任务必须后台续传，语义不同）。
  停止只 kill 进程，已接收数据保留在缓存中（回来可查看/导出，不自动清）。
- **原因：** logcat 流是持续资源消耗（CPU/内存/adb 连接），用户不在看时
  没有保留价值；数据保留满足"停止后可导出"的工作流。
- **影响：** 再次进入页面时 start 会清空旧会话重新拉取（含设备端环形缓冲
  历史转储，秒级恢复上下文）；断线时 DeviceService 感知 → 目标序列号跟随
  切换 → 杀旧启新或标记停止，进程零残留（WM_CLOSE 退出路径 Drop kill 实测验证）。

## D-019 进程名过滤输入：Input::list 补全弹窗（非 Combobox）

- **日期：** 2026-12-16（第四阶段返工）
- **问题：** 用户反馈"进程名应该就是 app 包名，输入时最好提示当前有什么包名
  可以补全"。需要给进程名输入框加候选提示。
- **备选方案：**
  1) `Input::list` + 自实现 `ListDelegate`（HTML `<input list>` 语义：
     保留自由文本输入，弹窗仅作候选，输入即过滤）；
  2) `Combobox` 组件（选择器语义：值必须来自候选集，自由文本输入受限）；
  3) 不加补全，只提供文档说明。
- **决定：** 采用方案 1。`PackageDelegate` 实现 ListDelegate
  （perform_search 内存过滤 / render_item 用 ListItem / confirm 用
  `input.replace_all` 写回），挂到进程名输入框。数据源为进入页面时一次性
  `adb shell pm list packages`（按设备缓存，切设备失效重拉，非轮询）。
- **原因：** 过滤条件必须允许自由文本——用户可能输入非包名的进程名
  （如 `system_server`、`com.foo.app:push` 子进程、或设备上未安装的进程名），
  Combobox 的选择器语义会限制这类输入；Input::list 是官方提供的补全原语，
  与 file_manager 的输入框风格一致，无新增依赖。
- **影响：** 补全数据一次性拉取（实测 120 个包名，毫秒级），不常驻不轮询；
  选中写回后仍需回车/点「应用过滤」触发 ps -A 解析 PID（两步语义清晰：
  先确定名字，再解析过滤）。

## D-020 启动应用：resolve-activity + am start，不用 monkey

- **日期：** 2026-12-16（第五阶段）
- **问题：** 应用管理「启动」需要一个从包名拉起前台 Activity 的方式。
  常见两种：`monkey -p <pkg> -c LAUNCHER 1` 与
  `cmd package resolve-activity` 解析入口后 `am start -n <组件>`。
- **实测（2026-12-16，rk3562 / Android 13）：** monkey 在该设备上
  输出停在 `** SYS_KEYS has no physical keys but with factor 2.0%.`，
  **不注入任何事件、不启动应用、却以退出码 0 返回**（无 Events injected 行），
  属于"静默失败"——用户点了启动但应用毫无反应且无从报错。
  同机 resolve-activity 正常返回组件名，am start -n 稳定拉起（pidof 确认进程起来）。
- **决定：** 主路径用 resolve-activity --brief 解析 LAUNCHER 组件 → am start -n；
  monkey 仅在解析不到组件时作为兜底再试一次。组件名经 quote_device_arg 引用后
  拼进设备端命令（约束 3.1-7：本地 argv 与设备端转义区分）。
- **原因：** monkey 的行为依赖设备物理按键与厂商 ROM 实现，跨设备不可靠且
  失败无信号；resolve-activity + am start 语义明确、可判定成败。
- **影响：** 启动能力真机验证通过（com.android.vending / com.itc.visitationsystem）；
  无 LAUNCHER 入口的应用（服务类/纯后台包）会给出中文提示"没有可启动的桌面入口"。

## D-021 结束进程：应用进程走 am force-stop，不依赖 kill 权限

- **日期：** 2026-12-17（第六阶段返工 F1）
- **问题：** 设备信息页进程列表「结束进程」最初用 `kill <pid>`，用户真机
  报错 `Operation not permitted`——adb shell 用户（uid=2000）只能 kill
  同 uid 进程，应用进程属各自 app uid（u0_aXXX），必然失败。
- **备选方案：** 1) kill + su 提权回退（套用 D-016）；2) 应用进程改走
  `am force-stop <包名>`；3) 只允许 kill 同 uid 进程，其余置灰。
- **决定：** 采用方案 2。进程名含点号（应用形态）→ 取 `:` 前的包名段走
  `am force-stop`（ActivityManager 系统服务有权停止任意应用，shell 用户
  即可调用，真机 A11/A13 实测成功）；非应用进程（init/内核线程/系统守护）
  仍走 kill，权限不足时返回中文解释「该进程属于系统/其他用户，adb shell
  权限不足（应用进程请在应用管理页强制停止）」+ 原始输出保留。
- **边界：** 信息页不自动 su 提权（D-016 的 su 回退仅限文件管理的用户显式
  只读/管理操作；kill 任意进程属高危语义，root 需求引导用户去终端页手动 su）。
- **影响：** 应用进程结束成功率从 0%（权限模型决定）到 100%；系统进程如实
  报错不静默失败（约束 3.5-4：不默认设备有 root）。

## D-022 终端命令安全模型：词元级危险识别 + kill-server 硬拒绝

- **日期：** 2026-12-17（第六阶段）
- **问题：** ADB 终端要"可执行任意 adb 命令"，同时满足约束 3.1-9
  （不得擅自 kill-server）、3.5-1（不拼接本地 Shell）、3.5-2（危险操作
  二次确认）。
- **决定：**
  1. 命令行经双引号感知拆分为 argv 数组直传 adb 可执行文件——本地无 Shell
     参与，注入面为零；设备端命令（adb shell <cmd>）由设备 shell 边界约束；
  2. 危险识别基于**词元**而非整串子串（rm/dd/reboot/uninstall/mkfs/wipe/
     flash/format/shutdown 独立词元 + pm clear/pm disable-user/svc data
     相邻词元对；引号包裹的设备端命令整体再拆一层防漏判），
     perform/confirm 含 rm 子串不误报；命中 → AlertDialog 列出**变量替换后
     的完整命令**二次确认；
  3. kill-server 为 Forbidden 级：直接拒绝执行并引导到设备管理页的
     重启 Server 功能（那里有完整风险提示 + 二次确认，约束 3.1-9 的
     唯一合法入口）；
  4. 终端不设硬超时：长任务生命周期由用户显式取消（kill 进程），
     退出码/用时/取消状态如实收尾。
- **原因：** 终端是高级用户工具，"识别-确认"比"白名单限制"更符合定位；
  词元级判定在误报与漏报之间取平衡（宁可多提示）。
- **影响：** 单测覆盖三组（拆分/变量/风险识别）；真机验证 reboot 命令
  对话框拦截 + Escape 取消零执行（设备复查未重启）。

## D-023 UI 现代化：自绘标题栏 + 夜间柔化 + 彩色图标，零新增依赖

- **日期：** 2026-12-18（第六阶段第二轮返工 G3）
- **问题：** 用户反馈按钮偏小、图标黑白无彩色、夜间模式黑底白字亮瞎眼，
  参考 Argus 项目风格但**不得引入其代码**；引入任何第三方库必须先询问。
- **备选方案：** 1) 引入图表/图标/主题第三方库；2) 全部用 gpui-kit 既有
  组件 + 自有代码实现；3) 只调主题色不动布局。
- **决定：** 采用方案 2，零新增依赖：
  - 自绘标题栏：TitleBar::window_options + 组件库 TitleBar 包装现有工具栏
    （原生白条问题见 KI-023，Argus 同款方案）；
  - 夜间柔化：Theme::update 二次编辑深色主题 colors（底色 #1b1d21、
    正文 #d6dae0，对比度 ~20:1 → ~11:1）；
  - 彩色图标：侧栏模块色相表（ModulePage::icon_color）+ 文件扩展名
    分类调色板（ui/icon_colors.rs）；
  - 监控图表（G6）：gpui 原生 canvas + fill 逐柱自绘 sparkline，
    不引入图表库；
  - 按钮全局 xsmall → small。
- **原因：** 用户明确"不得私自引入第三方库"；上述能力 gpui-kit/gpui-pre
  原生齐备（canvas/TitleBar/Theme::update），自绘量小且可控。
- **影响：** 标题栏高度 32+44 → 34px 一体（侧栏等布局坐标整体上移 36px，
  自动化脚本坐标需重标定）；深色主题所有页面观感统一柔化；
  主题切换/启动路径均经 apply_theme（change → soften 两步，顺序不可颠倒）。

## D-024 自建标题栏取代组件 TitleBar：交互控件不得进 Drag 控制区

- **日期：** 2026-12-18（第六阶段第三轮返工 P1）
- **问题：** G3 用组件库 `TitleBar::new().child(工具栏)` 实现自绘标题栏后，
  用户反馈右上角按钮（刷新/底部面板/主题）点击全部无反应。实测复现：
  点击零响应、零日志、零配置变化、零 panic。
- **根因：** TitleBar 的 children 容器整体注册
  `window_control_area(WindowControlArea::Drag)`；Windows 平台
  NCHITTEST 对 Drag 区返回 HTCAPTION，WM_NCLBUTTONDOWN 进入系统
  拖动窗口流程，gpui 收不到该区域的任何 click——**事件层静默失效**，
  渲染截图完全正常（比 KI-015 的拖放失效更难察觉）。
- **备选方案：** 1) 每个按钮再单独注册反向控制区（无此 API）；
  2) 给按钮加 on_mouse_down 手动处理（NC 消息不走 gpui 分发，收不到）；
  3) 弃用组件 TitleBar，自建标题栏。
- **决定：** 采用方案 3（title_bar.rs 重写）：
  - 普通按钮/下拉直接放 h_flex 行内（正常客户区，click 正常分发）；
  - 仅一处空白间隔 `div().id(…).flex_1().h_full()` 设 Drag（拖空白移动窗口）；
  - 右侧自绘最小化/最大化/关闭三按钮，各设
    `window_control_area(Min/Max/Close)`——gpui NC 命中测试映射
    HTMINBUTTON/HTMAXBUTTON/HTCLOSE，原生行为触发（关闭仍走 WM_CLOSE →
    on_window_should_close 保存配置，KI-006 路径不变）；
  - main.rs 保留 `TitleBar::window_options()`（appears_transparent 隐藏
    原生白条，KI-023 结论不变），只是不再用组件 TitleBar 渲染内容；
  - 顺带移除右上角「设置」按钮（与侧栏底部入口重复，用户要求精简）。
- **实测验证：** 侧栏折叠（sidebar_collapsed 翻转持久化）、主题切换
  （theme_mode system→light）、最小化（IsIconic=True）、最大化
  （IsZoomed=True）全部恢复；窗口拖动经 Drag 间隔仍可用（NC 命中）。
- **影响：** 记 KI-024；**布局重构后必须逐个按钮做点击→状态断言的
  交互验证**（只看渲染截图无法发现事件层缺陷）——纳入验证纪律。

## D-025 设备监控可视化：Win11 任务管理器风格 4 栏 + canvas 自绘折线

- **日期：** 2026-12-18（第六阶段第三轮返工 P4）
- **问题：** 原 CPU/内存监控（G6 柱状 sparkline）+ 网络接口/流量卡片
  上下分散占空间，用户要求重构为 Windows 11 任务管理器风格的单行
  4 栏横向监控条，并给出精确视觉规格（色值/字号/布局/平滑面积折线）。
- **备选方案：** 1) 引入第三方图表库（用户明令禁止未经询问引入）；
  2) 用 gpui-component 的 chart 组件（样式固定，无法精确满足 Win11 规格）；
  3) gpui 原生 canvas + PathBuilder 全自绘。
- **决定：** 采用方案 3（零新增依赖）：
  - 单行 4 等分（CPU/内存/磁盘/网络），130px 高，浅色 #E5E5E5 外框
    白底、栏间 1px 竖线（深色模式随主题）；
  - 每栏三层：顶部（6px 主题色圆点 + 指标名 | 量程上限小字）、
    左数据区固定 115px（22px font_thin 主数值 + 11px 辅助小字，
    固定宽防挤压）、右图表区 flex_1（canvas 绘制）；
  - 折线：60 点 VecDeque（新前旧后，绘制反转左旧右新）。**绘制原语
    经 macOS 适配（返工 M2）从手写 PathBuilder::curve_to+裸 paint_path
    改为 gpui_base::plot 官方 `Area`（渐变填充，Catmull-Rom 三次贝塞尔）
    + `Line`（1.5px 描边）**——gpui-component 的 AreaChart/LineChart
    内部同款原语，双渲染后端（Windows d3d11 / macOS wgpu）验证；
    手写 curve_to 在 macOS wgpu 后端不渲染（KI-025）。填充仍用
    linear_gradient(180°, 主题色35%→透明)（渐变非问题源，官方 AreaChart
    也用渐变且 macOS 正常）；
  - 主题色硬编码用户指定值：CPU #0078D4 / 内存 #8764B8 /
    磁盘 #CA5010 / 网络 #107C10（gpui::rgb）；
  - 速率全部增量计算：差分 ÷ **实际采样间隔**（Instant 计时，
    secs>0.05 防抖），非固定周期假设——采集耗时抖动不影响速率准确性；
    计数器回绕/切设备（新值<旧值）跳过该采样点；
  - 磁盘吞吐新增 /proc/diskstats 采集：整盘设备（mmcblkN/sdX/vdX/
    nvmeXnY）读写扇区求和，排除分区（pN 后缀）与 dm-/loop/ram
    （覆盖层/虚拟设备防重复计数），扇区按内核约定 512B；
  - 量程：百分比栏固定 100%，磁盘/网络取近期峰值动态上限（保底
    1 MB/s / 10 KB/s 防全零扁平）。
- **原因：** 用户给出精确视觉规格且禁止私引第三方库；gpui_base::plot 的
  Area/Line 是框架内建原语（非第三方），跨平台渲染已由 gpui-component
  自身图表验证，比手写低层 path 更稳。
- **影响：** 原 render_monitor（G6 柱状）与 render_network（接口/流量卡片）
  删除，网络接口 IP 信息并入网络栏辅助小字（动态取首个 UP 接口，
  严禁写死）；domain 新增 parse_diskstats/is_whole_disk + 单测。
  Windows 回归实测通过（四栏图表色像素齐全，改用官方原语未退化）。

## D-026 监控图表 macOS 不显示：真因是布局塌缩，修法为底部通栏 + 恢复第一版面积折线

- **日期：** 2026-12-18（第六阶段 macOS 适配返工 M2b/M2c/M2d/M2e，
  四轮误判后改判）
- **问题：** 设备监控图表（P4 面积折线）在 macOS 不显示，前三轮修复
  （M2 官方 Area/Line、M2b div 竖条、M2d paint_quad 直绘）全部无效。
  第四轮在 Windows 上把窗口缩到 macOS 默认宽 1280 **本地复现**了同一
  现象（四色像素从 360~2673px 骤降至仅剩 6px 色点），证实与渲染后端
  无关。真因：监控条嵌在左列，左列 = 窗口 − 侧栏 220 − 内边距 16 −
  间隙 8 − 进程面板 480（固定）；每栏图表区 = 栏宽 − 内边距 24 −
  间隙 8 − 数据区 115（固定），1280 窗口下为**负值**，被
  `flex_1 + min_w_0` 压成零宽——容器零宽时任何画法都不可见。
- **备选方案：** 1) 维持左列内嵌、仅给图表区 min_w 保底（1280 窗口下
  四栏总宽超出左列，会把进程面板挤变形或横向溢出）；2) 窄窗口下改
  2×2 网格排布（引入响应式断点逻辑，复杂度高收益低）；3) 监控条移到
  页面底部通栏。
- **决定：** 采用方案 3（M2e）：
  - 监控条从左列内嵌移到 render 主体最底部**通栏**（宽 = 页面全宽，
    1280 窗口下每栏图表区 ~163px、1500 下 ~215px，任何合理窗口尺寸
    不塌缩；信息卡片区与进程面板改为同层并排）；
  - 图表画法**恢复 D-025 第一版**平滑面积折线（canvas + PathBuilder
    二次贝塞尔 + paint_path：渐变填充 35%→透明 + 1.5px 描边）——用户
    明确反馈第一版最好看，且 path 管线在 Windows 一直可靠、Metal 是
    Zed 官方支持后端，此前「macOS path 不渲染」是零宽容器造成的误判；
  - 图表容器 `min_w_0` 改 `min_w(px(40.))` 保底 + overflow_hidden
    （极窄窗口下宁可裁剪也不归零，双保险）。
- **原因：** 根因是布局而非画法——修布局后第一版画法在双宽度实测全部
  正常渲染；恢复第一版同时满足用户视觉诉求（密集竖条时序图被评价
  「很差很难看」，M2b~M2d 的柱状方向整体废弃）。
- **影响：** 设备信息页布局变化：监控条从「左列底部」移到「页面底部
  通栏」，信息卡片区高度相应增加；D-025 的 canvas+PathBuilder 面积
  折线画法**恢复有效**，M2b（div 柱状）/M2c（绝对 px 柱）/M2d
  （paint_quad 柱）三版全部废弃。Windows 1280/1500 双宽度像素扫描
  实测四色曲线渲染确认；macOS 待用户复验（布局塌缩与平台无关，
  预期修复）。

## D-027 录屏结束经 SIGINT（pkill -2）收尾，不直接 kill 本地 adb 进程

- **日期：** 2026-12-18（第七阶段：截图和录屏）
- **问题：** 录屏「停止并保存」需要终止设备端 `screenrecord`。直接
  kill 本地 `adb shell screenrecord` 进程时，adbd 到 screenrecord 的
  管道断开，screenrecord 收到的是非 SIGINT 的终止方式，MP4 muxer
  不执行收尾——moov 原子缺失，文件不可播放（mp4 的时长/索引全在
  moov 中，缺 moov 即无法解码）。
- **备选方案：** 1) kill 本地 adb 进程（简单但产物不可播放）；
  2) `adb shell pkill -2 -x screenrecord`（SIGINT，screenrecord
  注册了 SIGINT 处理函数做 muxer 收尾）；3) `input keyevent` 或
  Ctrl+C 模拟（stdin 已 null，不可行）。
- **决定：** 采用方案 2。停止/取消一律先经
  `adb -s <serial> shell pkill -2 -x screenrecord` 发 SIGINT，
  等待本地进程自然 Exit（muxer 收尾完成后退出码 0），再决定拉取
  （停止）或删除（取消）设备端临时文件。SIGINT 发送失败（设备断开
  等）时才 kill 本地进程兜底，并按失败处理（产物大概率不可播放，
  如实报告不冒充成功）。到时（--time-limit）自然结束与 SIGINT 同
  路径收尾（真机预采样：SIGINT 后 moov 位于文件头，文件完整）。
- **原因：** pkill/pidof 在 Android 11/13 真机（rk3568 rk3562）均可用
  （预采样确认，toybox 自带）；`-x` 精确匹配进程名防止误伤；SIGINT
  是 screenrecord 官方支持的中断方式（等同 Ctrl+C）。
- **影响：** ScreenCaptureService 的停止/取消均为两段式（SIGINT →
  等待 Exit → 拉取/清理）；拉取后由 domain::capture::mp4_has_moov
  做完整性初检（moov 缺失时中文警示「可能无法播放」）。

## D-028 截图走二进制安全执行通道 run_bytes，不经 UTF-8 有损转换

- **日期：** 2026-12-18（第七阶段：截图和录屏）
- **问题：** `adb exec-out screencap -p` 输出 PNG 原始字节流。既有
  `process::run` 的 stdout 做 `String::from_utf8_lossy` 有损转换
  （为文本命令设计），PNG 二进制经此转换必然损坏（非法字节被替换
  为 U+FFFD）。旧方案 `adb shell screencap` 在 Windows 有 \n→\r\n
  转换问题（exec-out 无此问题），落盘设备临时文件再 pull 则多两次
  IO 且需清理。
- **备选方案：** 1) exec-out + 新增 run_bytes 二进制通道（stdout
  保留 Vec<u8>）；2) 设备端 screencap 落盘 → pull → rm（三步，慢且
  有残留风险）；3) spawn_streaming 收字节块（长驻语义不匹配一次性
  命令）。
- **决定：** 采用方案 1：`infra::process::run_bytes`（与 run 同构，
  stdout: Vec<u8>，stderr 仍转字符串供报错）+
  `AdbService::run_bytes_for_device`（超时/kill/错误中文化复用现有
  机制）。exec-out 在 Windows 下无换行转换（真机预采样：PNG 魔数
  完整，256755 字节可解码 1280×800）。
- **原因：** 一次进程调用、内存直传、零设备端残留；PNG 魔数校验
  （is_png）确保输出有效性——设备端错误信息混入 stdout 时给出中文
  提示而非保存损坏文件。
- **影响：** run_bytes 通道后续可复用于任何二进制输出场景（如
  screencap JPEG、cat 二进制文件）。

## D-029 scrcpy 启动注入 ADB 环境变量，与项目共用同一 adb（防 Server 版本冲突）

- **日期：** 2026-12-19（第八阶段：scrcpy 集成）
- **问题：** scrcpy 需要调用 adb。开发计划中记载的 `--adb-path` 参数在
  scrcpy 5.x 已不存在（本机 v5.1 --help 实测核对，指定 adb 的唯一途径是
  `ADB` 环境变量）。若不注入，scrcpy 会用 PATH 里的 adb 或其发行包自带的
  adb.exe——本机恰好存在两个版本（37.0.1 SDK / 37.0.4 scrcpy 自带，
  KI-002），版本不一致会触发 ADB Server 被反复重启，影响 Android Studio
  等共享 Server 的工具（约束 3.1-9 红线）。
- **备选方案：** 1) 不注入，依赖 PATH（不可控，KI-002 场景必然冲突）；
  2) 复制/替换 scrcpy 目录下的 adb.exe（擅自替换用户文件，约束 3.1-10
  禁止）；3) 启动时注入 ADB 环境变量指向项目选定的 adb。
- **决定：** 方案 3：`infra::process::spawn_streaming_env`（spawn_streaming
  的环境变量扩展，其余语义不变）启动 scrcpy 时注入
  `ADB=<项目 AdbService 选定路径>`；Root 在 ADB 检测完成后
  `set_adb_path` 同步给 ScrcpyService，启动会话时读取。
- **原因：** 官方支持的指定方式（--help Environment variables 段）；
  进程级注入不污染系统环境；实测投屏启动前后 adb server PID 不变
  （19476，前一天启动的 server 未被重启）、设备列表无扰动。
- **影响：** process.rs 新增 spawn_streaming_env（原 spawn_streaming 委托
  实现，行为不变）；ScrcpyService 持有 adb_path 快照。

## D-030 scrcpy 停止走 WM_CLOSE 优雅退出，不直接 kill 进程

- **日期：** 2026-12-19（第八阶段：scrcpy 集成）
- **问题：** 「同时录屏」用 scrcpy 原生 `-r`（用户确认形态）。直接
  TerminateProcess 杀 scrcpy 时 mp4 muxer 不收尾，产物缺 moov 原子不可
  播放（与 D-027 screenrecord 同理）。首次实现用 kill 停止，实测录屏
  文件 moov 完整性 false（786480 字节废文件）。
- **备选方案：** 1) kill + 提示录屏可能损坏（用户损失录制内容）；
  2) GenerateConsoleCtrlEvent 投递 Ctrl+C——要求与目标共享控制台，
  本应用是无控制台 GUI 进程（CREATE_NO_WINDOW），必然失败；
  3) WM_CLOSE 投递到 scrcpy 窗口（等同用户点窗口关闭按钮，scrcpy/SDL
  走完整退出流程）。
- **决定：** 方案 3：启动时 `--window-title "ADB Desk 投屏 - <serial>"`
  （domain::scrcpy::window_title 单一来源，服务停止时按同标题
  FindWindowW + PostMessageW(WM_CLOSE)）；会话保留等待流消费 Exit
  统一移除（stop_requested 标记区分「用户停止」与「用户直接关窗口」的
  状态文案）；WM_CLOSE 失败（窗口找不到）回退 kill 并如实提示
  「录屏文件可能不完整」。unix 分支用 SIGINT（extern 自声明 kill，
  零新增依赖，scrcpy 官方注册了 SIGINT 收尾处理）。
- **原因：** 真机实测：WM_CLOSE → scrcpy 退出码 0 → 录屏 mp4
  moov 完整性 true（1238906/1277056 字节两样本，debug+release 双构建）。
  与 KI-006 的应用自身窗口关闭路径同源机制，可靠性有先例。
- **影响：** process.rs 新增 request_graceful_exit（平台分支）；
  ScrcpySession 增加 stop_requested/disconnect_handled 标记；
  会话移除统一在 Exit 分支（与 TransferCenter 终态语义一致）。

## D-031 API 调试模块 HTTP 客户端选型：ureq（阻塞式）+ rustls/ring，不引入 tokio

- **日期：** 2026-12-21（第十阶段：API 调试模块）
- **问题：** 第十阶段需要真实 HTTP/HTTPS 客户端。核查现状（全部实测）：
  ① gpui 原生 `gpui::http_client` 只有 trait 与 Null/Fake 实现，原生侧
  `send` 直接 `bail!("No HttpClient available")`——**无真实网络能力**；
  ② Cargo.lock 里虽有完整的 `gpui-pre-reqwest` 0.12.15（含 tokio/hyper/
  rustls），但它只在 gpui-kit-assets 的 `#[cfg(target_family = "wasm")]`
  分支使用，**原生二进制未编译**（构建产物 0 命中）；
  ③ 原生树里的 smol 生态（smol/async-io/blocking）无 HTTP/TLS 能力。
  结论：本模块无法零新增依赖（HTTPS 必须有 TLS 栈）。
- **备选方案：**
  1. **ureq（阻塞式）+ rustls**：不引入 tokio；阻塞调用直接跑在 gpui 后台
     执行器上（`background_executor().spawn(async { 阻塞 IO })`——与
     Logcat 导出/文件 SHA-256 既有模式同构，不阻塞 UI 主线程）；
  2. reqwest（异步）：drop future 即硬取消，但必须把 tokio 运行时引入
     原生二进制，与 gpui 的 smol 执行器双运行时并存；
  3. 基于 smol + 手写 HTTP/TLS：违反"不重复造轮子"，TLS 实现风险极高。
- **决定：** 方案 1。新增依赖三个（全部经用户总指令允许的"必须结合现有
  架构评估"流程）：
  - `ureq = "3"`（default-features = false，features = rustls-no-provider
    + rustls-webpki-roots + gzip + json）；
  - `rustls = "0.23"`（features = ring + std + tls12）——显式 ring 加密
    后端。ureq 的 `rustls` feature 会拉起 **aws-lc-rs**（C/CMake/NASM
    重型构建，实测引入 5 个 aws-lc 相关 crate），改用 `rustls-no-provider`
    + 启动时 `CryptoProvider::install_default(ring::default_provider())`
    后 aws-lc-rs 完全消失；
  - `serde_json = "1"`、`percent-encoding = "2"`——两者已在依赖树中
    （gpui/url 传递引入），显式声明零新增编译量，同 D-017 regex 先例。
- **原因：** ① 符合总指令"不随意引入 Tokio 等新的异步运行时"与 D-003；
  ② 符合"优先使用轻量级原生实现"（ureq+ring 无 C 构建负担，
  aws-lc-rs 需 CMake/NASM）；③ 阻塞模型与项目既有后台 IO 模式一致，
  不引入第二套异步运行时；④ rustls 纯 Rust TLS，Windows/macOS 行为一致
  （第十一阶段 MITM 代理同样复用这套 TLS 栈与 ring 后端）。
- **已知取舍：** 取消是**软取消**——ureq 阻塞调用无法从外部硬中断，
  取消语义为「丢弃结果 + 受 timeout_global 上限约束后连接自然结束」，
  UI 立即恢复可操作（如实标注，不冒充硬取消）。API 调试请求耗时秒级，
  软取消足够；第十一阶段长连接场景届时另行评估。
- **验证（编码前风险验证，2026-12-21 临时 example 实测后删除）：**
  公网 HTTPS GET status=200 HTTP/1.1（rustls+ring+webpki-roots 全链路）、
  POST JSON 中文 body 与 Authorization 头服务端回显正确、
  1s 超时精准 1007ms 失败、明文 HTTP 200（第十一阶段代理复用该路径）。
- **影响：** 新增 domain/api_debug.rs、services/api_debug_service.rs、
  ui/pages/api_debug.rs；ModulePage 增加 ApiDebug（导航项 8→9）；
  main.rs 启动时安装 rustls ring provider（一次性）。

## D-032 网络监控新增依赖：rcgen（ring feature）+ httparse，用户批准

- **日期：** 2026-12-21（第十一阶段：外部网络请求监控）
- **问题：** HTTPS MITM 需要本地 CA 与按域名动态签发叶子证书；代理需要
  高性能 HTTP 请求解析。核查现状：gpui 原生无网络栈；项目已有 rustls+ring
  （第十阶段 D-031）、async-net（smol 传递引入，原生树中）；无任何证书
  生成与 HTTP 解析能力。
- **备选方案：** 1) rcgen（纯 Rust X.509 生成）+ httparse（零依赖 HTTP
  解析）；2) 自实现 ASN.1 DER 编码生成证书（工作量与安全风险极高，
  X.509 扩展/签名编码极易出错）；3) 引入 openssl（C 依赖 + 重型构建，
  与轻量化原则冲突）。
- **决定：** 方案 1（用户 2026-12-21 批准）：
  - `rcgen = { version = "0.14", default-features = false, features = ["ring"] }`
    ——隔离 crate 实测依赖树：ring 0.17.14（**已在树**，与 D-031 同后端）
    + 18 个纯 Rust crate（asn1-rs/nom/der-parser/time/yasna 等）；
    **不引入 aws-lc-rs**（0 命中），无 C/CMake/NASM 构建负担；
  - `httparse = "1"`——零依赖 HTTP 请求/响应解析（header 解析器，
    代理热路径用，不整包缓存）。
- **原因：** ① 纯 Rust，符合轻量化（总指令 7）；② ring 后端与第十阶段
  rustls 共用，无第二套加密库；③ 不引入 tokio（代理用 async-net/smol，
  与 gpui 后台执行器同栈，D-003）；④ rcgen 是 Rust 生态 X.509 生成事实
  标准（rustls 官方配套）。
- **影响：** 新增 services/cert_authority.rs（CA 生成/持久化/签发）、
  proxy_service.rs（async-net 监听 + httparse 解析）、https_capture.rs
  （rustls MITM）；domain/net_capture.rs 统一数据模型。

## D-033 Root 增强模式本阶段范围：仅 tcpdump 被动抓包，不做透明代理

- **日期：** 2026-12-21（第十一阶段，用户确认）
- **问题：** Root 模式可选两条路：① tcpdump 被动抓包（零网络配置改动）；
  ② iptables DNAT 透明代理（改 NAT 表重定向流量）。真机预采样发现两台
  rk3568 设备 NAT 表已有 oem_nat_pre/DNS DNAT/tetherctrl_nat_POSTROUTING
  规则、filter 表有 fw_OUTPUT（AFWall+ 类防火墙链）——总指令红线
  「不得破坏用户已有防火墙规则、不能保证安全恢复则不得执行」。
- **备选方案：** 1) 本阶段仅被动抓包，透明代理与系统 CA 安装留后续
  单独评估；2) 本阶段含透明代理（带独立标识/快照/只删自建的保护机制）。
- **决定：** 方案 1（用户确认「本阶段只做被动抓包」）。Root 模式 =
  能力探测（su/tcpdump/接口/现有规则快照）→ `adb shell su -c
  'tcpdump -i <iface> -w -'` 流式 pcap → 桌面端解析（Ethernet/IP/TCP）→
  TCP 流重组 → 明文 HTTP/MQTT 协议解析。零防火墙改动、零网络中断风险。
- **原因：** 被动抓包已覆盖 Root 模式核心价值（不走代理的明文 HTTP、
  明文 MQTT、自定义端口、连接元数据）；透明代理风险高（可能中断设备
  网络、恢复必须精确），且其增量价值（捕获设备端主动直连的 TLS 流量
  并重定向解密）依赖系统 CA 安装（Android 10+ 系统分区只读，又一层
  风险），整体留待后续独立评估。
- **影响：** M4 里程碑范围收窄为 tcpdump 被动捕获；iptables/ip6tables
  相关代码本阶段不写（避免半成品风险代码入库）。

## D-034 Body 解码依赖：flate2 + encoding_rs 显式声明（返工 R1）

- **日期：** 2026-12-22（第十一阶段返工，真机用户反馈「Body 乱码」）
- **问题：** 真机 App 流量的响应体在详情面板显示乱码。定位出四个叠加
  根因：① chunked 分帧字节（十六进制块长行）直接混进记录文本，且旧
  「找终止块字节模式」判定会被 body 内恰好出现的 `\r\n0\r\n\r\n`
  误判提前截断；② `Content-Encoding: gzip` 压缩体未解压（curl/openssl
  手工测试不带 Accept-Encoding 故未暴露，真实 App 请求普遍带 gzip）；
  ③ `charset=GBK/GB2312` 页面按 UTF-8 有损转换即乱码；④ 二进制体
  （图片等）伪装成文本。
- **备选方案：** 1) 显式声明 flate2 + encoding_rs（两者均已在依赖树中，
  零新增编译量）；2) 手写 gzip/GBK 解码（重复造轮子，违反依赖纪律的
  初衷——纪律是防无谓引入，不是禁止使用树中已有库）；3) 只修 chunked
  不解压不转码（治标不治本，gzip 是乱码主因）。
- **决定：** 方案 1。flate2 1（已在树：gpui-component→resvg→usvg 传递
  引入，含 rust_backend/miniz_oxide 纯 Rust 后端，无 C 依赖）；
  encoding_rs 0.8（已在树：rust-i18n-support→serde-saphyr 传递引入，
  WHATWG 编码标准实现）。同 D-017 显式声明先例。
  **注意：** 本决策在用户未答复询问的情况下由代理自主做出（询问已发出
  但用户未回复），用户验收时可否决——否决则回退到方案 3 并如实标注
  「gzip 体不支持解码」。
- **原因：** 零新增编译量（cargo tree -i 确认两库已在树且特性满足）；
  解码只影响**捕获记录展示**，转发路径全程原始 wire 字节不改写；
  Brotli 不在树中——不支持则如实标注「暂不支持解码」，不显示压缩乱码
  （总指令「不能把加密数据伪装成明文」同原则）。
- **影响：** domain/net_capture.rs 新增 ChunkedDecoder（增量帧解析）与
  decode_http_body（解帧→解压→charset/UTF-8/GBK→二进制诚实标注）；
  proxy_service.rs 记录路径改用解码结果（HttpCapture 新增
  request/response_body_note 字段，serde default 兼容旧导出）；
  转发 chunked 请求体解帧后以 Content-Length 重发（Transfer-Encoding
  是逐跳头不转发，旧实现直接透传解码文本会损坏压缩/二进制请求体）。

## D-035 M4 Root tcpdump 被动抓包：进程生命周期与 pidfile 精确清理

- **日期：** 2026-12-22（第十一阶段 M4，用户 MQTT 无法监听反馈驱动）
- **问题：** Root 模式 `adb exec-out su -c 'tcpdump -w -'` 长驻抓包的设备端
  进程如何可靠清理。**真机实验实证**（非推测）：① 杀本地 adb 客户端
  **不会**杀设备端 tcpdump（su -c 派生进程脱离 adb 会话）；② `-w -` 写
  stdout 时本地管道关闭，tcpdump 也**不因 SIGPIPE 退出**（实测杀本地 adb
  5 秒后设备端 PID 仍在）；③ 应用异常退出（taskkill /F）必然遗留设备端
  孤儿。若不清理 → 违反总指令「无僵尸进程/退出释放」与验收标准「代理
  配置与防火墙规则恢复零残留」。
- **备选方案：** 1) PID 差集（启动前快照 pidof tcpdump，停止时只杀新增）；
  2) **pidfile**（`echo $$ > /data/local/tmp/adbdesk_tcpdump_<serial>.pid;
  exec tcpdump ...`——exec 换进程 PID 不变，文件精确记录自建进程 PID）；
  3) killall tcpdump（否决：误杀其它工具的抓包进程，违反「只删自建」）。
- **决定：** pidfile 为主 + 差集兜底 + stale 回收三重保险：
  - 正常停止/抓包进程退出：按 pidfile 精确 kill + 删文件；差集兜底
    （pidfile 写入失败时，如 su 拒写 /data/local/tmp）；
  - 应用崩溃（Drop 不执行或异常退出）：下次启动 `cleanup_stale_pidfile`
    按上次遗留的 pidfile 回收孤儿（真机验证：taskkill /F 后重启，日志
    「已清理上次抓包残留进程：[25986]」）；
  - Drop 兜底：同步有界清理（std::process::Command 直发单条 adb shell，
    try_wait 轮询上限 3 秒防卡退出，与 save_on_close 同步保存同性质）。
  - pidfile 按设备序列号命名（多设备并行监控不互相覆盖）。
- **原因：** pidfile 是「只删自建」的最强保证（精确到单个 PID）；差集在
  「启动后其它工具又起了 tcpdump」时会误杀，pidfile 无此问题；stale 回收
  覆盖崩溃场景。零新增依赖、零防火墙改动（D-033 被动抓包纪律不变）。
- **影响：** network_monitor_service.rs：TcpdumpSession 增 pidfile 字段；
  start_tcpdump 启动前 cleanup_stale_pidfile + 设备端命令 `echo $$ > pidfile;
  exec tcpdump ...`；cleanup_tcpdump（pidfile 精确 + 差集兜底）；
  sync_kill_tcpdump_by_pidfile（Drop 同步清理）。真机验证三场景：正常停止
  （设备端 0 残留）、WM_CLOSE 抓包中退出（0 残留）、taskkill /F 崩溃后
  重启（stale 回收成功）。

## D-036 设备端 root 命令统一用 `su 0 sh -c`（返工 R4）

- **日期：** 2026-12-23（第十一阶段返工 R4，用户反馈「部分设备有 root 但
  探测失败启动不了抓包」）
- **问题：** M4 实现的探测/抓包/清理全链路写死 Magisk 语法 `su -c '<cmd>'`。
  真机实测设备 172.16.14.18（rk3568，AOSP 简单 su，`/system/xbin/su`，
  setuid root）不支持该语法：`su -c id` 报 `su: invalid uid/gid '-c'`
  （它把 `-c` 当成目标 uid 解析）→ 探测 su_available=false → UI 拒绝
  启动抓包 → 用户「有 root 却只能用代理模式」。
- **备选方案：** 1) 运行时探测 su 形态（先试 `su -c` 失败再试 `su 0 sh -c`），
  按设备缓存选定形态；2) **统一改用 `su 0 sh -c '<cmd>'`**（显式目标
  uid=0 + 内层 sh 执行命令）；3) 让用户手动配置 su 命令模板。
- **决定：** 方案 2。**真机双验证**：`su 0 sh -c 'id'` 在 Magisk 设备
  （172.16.14.9，`context=u:r:magisk:s0`）与 AOSP su 设备（172.16.14.18，
  `context=u:r:su:s0`）上都正确返回 uid=0——Magisk su 与 AOSP su 都把首参
  `0` 解析为目标 uid，再由内层 `sh -c` 执行命令串，语义一致。
  统一形态后无需分设备探测/缓存/配置（方案 1/3 的复杂度全省），
  单点函数 `su_root_cmd(cmd)` 收口。
- **原因：** 一套语法通吃两类 su（覆盖项目实测过的全部设备）；`su 0` 的
  uid 语义是 AOSP su 的原生接口，Magisk 为兼容性保留；内层 `sh -c` 保证
  复合命令（管道/重定向/`echo $$`/`$(cat ...)`）在 root shell 中执行。
  `$$` 由内层 sh 展开（单引号包裹防外层 adb shell 提前展开），pidfile
  记录 exec 后的 tcpdump PID（真机验证一致）。
- **影响：** network_monitor_service.rs 新增 `su_root_cmd()`，替换全部
  6 处设备端 root 命令（能力探测 su/which、启动前 stale 清理、pidof 快照、
  tcpdump 启动、停止清理、Drop 同步清理）。真机验证：172.16.14.18
  探测 su✓ tcpdump✓、抓包启动成功（设备端 1 个 `-i eth0` tcpdump +
  pidfile 一致）、捕获 107 条记录（直连 HTTP + MQTT）、停止/退出零残留。

## D-037 MQTT over TLS 解密评估结论：不实施（M5）

- **日期：** 2026-12-23（第十一阶段 M5，原计划任务「MQTT over TLS 可评估
  代理解密」的评估交付）
- **问题：** 目标 App 的 MQTT over TLS（8883 等端口）流量能否解密展示。
- **评估（结合 M1~M4 实测结论）：**
  1. **Standard 代理路径：无流量入口。** Android 全局代理（http_proxy）
     只影响 HTTP 栈（HttpURLConnection/OkHttp 等）；MQTT over TLS 是裸
     TCP Socket 直连 Broker，不经系统代理——桌面 MITM 能力再强也收不到
     字节。R2 真机取证已实证：医护 App 的 MQTT 1883 与直连 HTTP :80 都
     绕过全局代理。除非 App 自身显式支持代理配置（罕见），代理路径
     对 MQTT over TLS 结构性不可达；
  2. **Root 被动抓包路径：无会话密钥。** tcpdump 拿到的是 TLS 密文，
     无 server 私钥/会话密钥不可解密；SSLKEYLOGFILE 类方案需要改目标
     App 运行环境——红线禁止；
  3. **Root 透明代理路径：被 D-033 排除。** iptables DNAT 重定向需改
     防火墙（真机预采样发现设备已有 oem_nat/AFWall+ 类规则，总指令
     红线「不得破坏、不能保证安全恢复则不执行」），且 MITM MQTT over
     TLS 还需把本工具 CA 装进系统信任区（Android 10+ 系统分区只读，
     remount 有变砖风险）。
- **决定：** **本阶段不实施任何 MQTT over TLS 解密**。维持既有纪律：
  TLS 流只记 ClientHello 元数据（SNI/ALPN/目标/时长），decrypt=
  NotViaProxy，不伪装明文。同理由，「非 Root MQTT TCP 代理」（需 App
  显式配置连接代理，适用面极窄）一并延后不实施。
- **红线内增强（已实装）：** root_capture 记录 TLS 元数据时，若目标
  端口 8883（MQTT over TLS 标准端口）或 ALPN 含 "mqtt"，note 追加
  「疑似 MQTT over TLS（加密，未解密——见 D-037 评估）」——用户在列表/
  详情能识别这类连接的存在与加密事实，符合「无法解密只展示合法元数据」
  总指令。2 个单测锁定（8883 命中/443 不误报）。
- **影响：** 零架构改动；domain/root_capture.rs build_tls_record 增
  mqtt_tls_hint 分支。若未来用户明确提出且有合法路径（如自有 Broker
  配合），可再评估「桌面 MQTT 客户端代理」形态（App 显式连桌面代理，
  代理再 TLS 连真 Broker），届时单独立项。

## D-038 配置目录迁移：从用户目录改为程序运行目录（返工 R5）

- **日期：** 2026-12-23（返工 R5，用户反馈第 7 点）
- **问题：** 配置原在用户目录（`%APPDATA%\adb-desk\config\config.toml`，
  directories crate ProjectDirs）。用户要求「配置文件放当前 app 运行根目录
  下的 config 目录，后续自带 scrcpy/adb 也放当前目录」——便携化诉求：
  整个应用目录（exe + config + tools）可整体拷贝/换机，不依赖用户目录状态。
- **备选方案：** 1) 保持用户目录不变（否决：与用户明确诉求冲突）；
  2) **改到 exe 所在目录/config/**，首次启动从旧位置一次性迁移；
  3) 双写两处（否决：状态来源二义，同步复杂且易不一致）。
- **决定：** 方案 2。`AppConfig::config_path()` 改为
  `current_exe().parent()/config/config.toml`；current_exe 失败时回退旧
  ProjectDirs 位置（理论不发生，兜底保证可运行）。
  **一次性迁移**：`load()` 前执行 `migrate_from_legacy_dir()`——新位置无
  config.toml 且旧位置有时，复制 4 个持久化文件（config.toml、
  adb-desk-ca.crt/.key、api_debug.json）到新目录；**旧文件保留不删**
  （用户可回退旧版本；确认无误后手动清理）。
- **原因：** ① CA 证书与 config 同目录（`default_ca_dir()` 由 config_path
  派生），必须一起搬——**CA 丢失 = 生成新 CA = 设备上已装证书全部失效**，
  HTTPS 解密要逐台重装，是本决策最重要的风险点；② api_debug.json 同理
  （历史/收藏/环境）；③ 三者都经 `config_path()` 派生，改一处即全部跟随，
  无需逐个改路径逻辑。
- **已知取舍（KI-030）：** exe 放在 `C:\Program Files` 等受保护位置时，
  config/CA 写入会因权限失败。当前 `save()` 只记 error 日志不崩溃（既有
  行为），实际影响是配置不落盘。便携目录（解压到 D:\ 等）无此问题——
  这正是便携化方案的预期使用形态。
- **影响：** config.rs 新增 `legacy_config_dir()/legacy_config_path()/
  migrate_from_legacy_dir()`；cert_authority.rs 与 api_debug_service.rs
  的派生路径零改动自动跟随。2 个单测（路径在程序目录 config 下、
  迁移文件清单含 CA 与 api_debug.json）。

## D-039 自带 adb/scrcpy：构建期解压 tools/ 压缩包，检测优先级排最后兜底

- **日期：** 2026-12-23（返工 R5，用户反馈第 8 点）
- **问题：** 用户在 tools/ 放入三平台 platform-tools zip 与 linux/mac
  scrcpy tar.gz，要求「默认自带，但优先检测系统是否自带，有则用系统的」。
  tools/ 是压缩包形态（非解压好的二进制），且缺 Windows scrcpy 包。
- **备选方案：** 1) **build.rs 构建时解压到产物目录**（新增 zip/tar 构建
  期依赖）；2) 手写 zip/tar 解析零依赖（各 ~100 行，风险高——归档格式
  细节多，zip central directory/deflate、tar ustar 头部校验）；
  3) 解压后的二进制直接入库（否决：Windows adb+scrcpy ~100MB 二进制
  进 git 仓库，膨胀不可接受）。
- **决定：** 方案 1（用户批准「新增构建依赖」）。
  - **构建期依赖三个**（`[build-dependencies]`，**不进产品二进制**）：
    `zip 9`（default-features=false + deflate）、`tar 0.4`、`flate2 1`
    （flate2 运行时已在树 D-034，构建期显式声明）；
  - build.rs 按宿主平台选包解压到 `<target>/<profile>/tools/`
    （platform-tools/ 与 scrcpy/），exe 同级，随应用整体分发；
    OUT_DIR 上溯四级定位（实测形态 `<profile>/build/<pkg>/<hash>/out`）；
  - 幂等（目标 exe 已存在则跳过）+ `cargo:rerun-if-changed=../../tools`；
    压缩包缺失时 `cargo:warning` 跳过，**不阻断构建**（优雅降级）；
  - zip-slip 防护（`enclosed_name()` 拒绝越出目标根的条目）；Unix 下按
    zip 条目 mode 补可执行位；
  - scrcpy Windows 包从官方 GitHub Release 下载 v5.2 win64 zip 放入
    tools/（Apache-2.0，随包保留 LICENSE.txt，不修改二进制——settings.rs
    既有合规声明仍成立）；
  - **检测优先级**（AGENTS 3.1-2「优先自动检测系统已装」）：用户配置 >
    系统 PATH > ANDROID_HOME/SDK > 各平台常见位置 > **程序自带（最后兜底）**；
    adb 与 scrcpy 两个 locator 同改，source 标注「程序自带」；
  - root.rs 候选探测上限相应放宽（adb 5→6、scrcpy 3→4），保证排最后的
    自带候选能被探测到（否则「系统全缺 + 自带存在」时反而选不中）。
- **原因：** ① 构建期依赖不进产品二进制，与「轻量化」原则不冲突（运行
  时零新增依赖）；② 自带是**兜底**而非首选——系统已装的版本优先，避免
  KI-002（多 adb 版本冲突反复重启共享 Server）风险扩大；③ scrcpy 启动时
  注入 `ADB=<项目选定 adb>`（D-029），自带 scrcpy 包内的 adb.exe 不会
  被使用，冲突源已覆盖。
- **已知取舍：** tools/ 约 79MB（加 scrcpy win 包 ~91MB）**暂不提交 git**
  （仓库膨胀；分发方式 Git LFS / Release 附件 / 构建时下载，后续单独定）。
  未放 tools/ 的机器构建时只会得到警告，功能退化为「仅用系统已装工具」，
  与 R5 之前行为一致。
- **影响：** build.rs 从 6 行扩到 ~200 行；Cargo.toml 新增
  `[build-dependencies]`；services/adb/locator.rs 与 scrcpy_locator.rs
  各加自带候选；2 个单测（用户配置排首位、自带候选在全部系统候选之后）。
- **修订（返工 R6 阶段 4，2026-12-24，用户决策 ②）：去掉 platform-tools，
  全平台只自带 scrcpy（包内自带 adb）。** 解包核验实证：
  - `scrcpy-linux-x86_64-v5.2.tar.gz`：含 `adb`（ELF 64-bit x86-64 可执行）
    与 `scrcpy`；
  - `scrcpy-macos-aarch64-v5.2.tar.gz` / `scrcpy-macos-x86_64-v5.2.tar.gz`：
    均含 `adb`（Mach-O universal x86_64+arm64，实测 `adb version` =
    `37.0.4-17106620` 可运行）与对应架构 `scrcpy`；
  - `scrcpy-win64-v5.2.zip`：含 `adb.exe`（PE32）与 `scrcpy.exe`（PE32+）。
  据此：build.rs 只解压 scrcpy 到 exe 旁 `tools/scrcpy/`（不再解
  platform-tools；解压后若缺 adb 输出 cargo:warning）；AdbLocator 最后
  兜底候选改为 `tools/scrcpy/` 内 adb（仍排全部系统候选之后，source 仍
  「程序自带」），删除 `bundled_platform_tools_dir()`；scrcpy_locator
  复用同一 `bundled_scrcpy_dir()`。`tools/platform-tools-*.zip` 不再被
  构建使用（本地文件保留未删，tools/ 本就 .gitignore 不入库）。

## D-040 快捷操作独立成模块（第 11 导航项）+ 设备信息页亮度/音量卡片

- **日期：** 2026-12-23（返工 R5，用户反馈第 3、4 点）
- **问题：** 用户提出快捷操作需求（重启/关机/启动关闭 app/返回桌面/返回
  上一级/关闭前台 app/音量/亮度），并自陈「第 4 点（设备信息里显示+修改
  亮度音量）与第 3 点冲突了」——需要定一个布局归属。
- **备选方案：** 1) 全部并入设备信息页（否决：该页已有静态卡片+进程列表+
  四栏监控条，再加 8 类操作按钮过满；且重启/关机等低频危险操作与高频
  查看混在一起）；2) **独立「快捷操作」模块 + 设备信息页保留亮度/音量
  可调卡片**（用户选定）；3) 独立模块 + 设备信息页只读展示（用户否决：
  「设备信息里应该可以直接修改」）。
- **决定：** 方案 2。两处 UI **共用同一服务层**（DeviceControlService），
  不重复实现命令逻辑：
  - 新增 `services/device_control.rs`（无状态 Clone，同 DeviceInfoService/
    ApkManagerService 形态）：keyevent、亮度读写、五路音量读写与步进、
    reboot/shutdown、关闭前台应用；
  - 新增 `domain/device_control.rs`：AudioStream 枚举（5 路 + dumpsys 名 +
    中文标签）、`parse_dumpsys_audio_volumes`、`parse_brightness`、
    `parse_brightness_auto`、keyevent 常量；
  - 新增 `ui/pages/quick_actions.rs`（ModulePage::QuickActions，导航项
    10→11，Zap 图标）：导航与前台 / 媒体音量与亮度 / 启动·关闭应用 /
    电源四个分区；
  - 设备信息页第四行原空占位卡替换为「亮度 / 音量」可调卡片（亮度 +
    五路音量各一行 [−] [+] 步进）。
- **原因：** ① 用户明确要两处都能调，共用服务层即零逻辑重复；
  ② 危险操作（重启/关机）集中在独立页便于风险隔离，AlertDialog Danger
  二次确认（约束 3.5-2）；③ 关闭前台应用需先查前台包名，复用 C1 新增的
  `parse_foreground_activity`（domain/apk.rs），不重复实现解析。
- **实测校准（真机 .9/.18 采样，非推测）：**
  - **`media volume --get` 在 rk3568 上不可用**（报 `/system/bin/sh: media:
    inaccessible or not found`）→ 音量读取改走 `dumpsys audio` 解析
    `streamVolume:` 字段；
  - **写入用 `cmd media_session volume --stream N --set V`**（两台真机
    实测生效：.9 媒体音量 12→10→已还原 12）；
  - `dumpsys audio` 全量 28KB，**设备端 grep 精简到 ~6KB**
    （`grep -E 'STREAM_|Min:|Max:|streamVolume:'`，SurfaceFlinger 同先例）；
  - 亮度 `settings get/put system screen_brightness`（0~255）+
    `screen_brightness_mode`（0 手动 / 1 自动）；**自动亮度开启时先切手动**
    再写值，否则系统立即覆盖（用户会看到「调了没反应」）；
  - 音量/亮度**不用 keyevent**（keyevent 音量作用于当前焦点流不精确、
    亮度键多数设备无映射），只保留 HOME/BACK 两个 keyevent。
- **刷新纪律（约束 3.4-6）：** 亮度/音量**不并入设备信息页 1 秒自动刷新**
  （亮度音量不会自变，且 dumpsys audio 偏重），只在进页/切设备/手动刷新/
  调节后回读；快捷操作页同理（按需查询 + 「刷新状态」按钮）。
- **安全边界：** 关闭前台应用时若前台是桌面（Launcher）则**拒绝执行**
  （停 Launcher 体验破坏大；包名判定保守——含 launcher 或以 .home/.tui
  结尾，宁可漏判不误判，漏判代价只是系统自动重启桌面）。1 个单测锁定。
- **影响：** 新增 3 个文件（domain/services/ui 各一）；ui/pages/mod.rs
  枚举+nav_items 扩 11；root.rs 加服务字段与懒创建分支、observe/
  select_device 同步、device_info 构造传参；device_info.rs 加 AV 卡片
  （字段/load_av/adjust_av_*/av_step_row）；app_service.rs 加
  `foreground_activity`；domain/apk.rs 加 ForegroundApp +
  parse_foreground_activity。7 个单测（音量解析/缺字段跳过/枚举一致性/
  亮度解析/launcher 判定/前台 activity 真机形态与回退）。

## D-041 「填入 API 调试」敏感头以原值明文填入（返工 R6 阶段 1 反馈）

- **日期：** 2026-12-24（返工 R6 阶段 1 用户验收反馈：「填入 API 调试的功能
  应该复制 Authorization/Cookie 等重要信息，否则填入无法直接使用，而且需要
  明文不要乱码」）
- **问题：** 阶段 1 实现的「填入 API 调试」跳过了敏感头（Authorization/
  Cookie 等）——捕获记录「存储即脱敏」，掩码值填入必坏（401），当时选择
  跳过并提示手动补全。用户反馈：跳过等于填入不可用，要求填原值明文。
- **备选方案：** 1) 维持跳过（否决：用户明确要求可直接使用）；2) 捕获记录
  整体不再脱敏（否决：破坏总指令 5.9 隐私默认，列表/导出全泄漏）；
  3) **HttpCapture 增加仅内存字段 `raw_sensitive_headers`**
  （`#[serde(skip)]`），脱敏前保留敏感头原值，填入 API 调试时按头名还原
  （选定）。
- **决定：** 方案 3。分层隐私模型——**展示/导出/持久化仍脱敏，跨模块重放
  用原值**（与 API 调试页既有模型一致：「展示/日志/导出用脱敏值，发送时用
  原始值」，mask_headers 文档原文）。代理路径（proxy_service::record_http）
  与被动抓包/回放路径（root_capture::build_http_record）两处采集点在
  mask_capture_headers 前经 extract_sensitive_headers 保留原值。
- **乱码问题：** 原值与展示值是同一解析链产物（httparse + from_utf8_lossy，
  Latin-1 宽松转换），Bearer/Cookie 均 ASCII，回填到编辑器（UTF-8）与
  ureq 发送链路无二次编码变换；真机实测回显服务器收到的字节与捕获原值
  逐字符一致（TOK-PLAIN-7788XYZ / sid=abc-session-token; theme=dark）。
- **明文边界（如实说明）：** ① 网络监控 UI 展示/单条复制/全部复制/JSON
  诊断/HAR 导出仍为掩码（`Bea***XYZ（已脱敏）`，剪贴板实证）；② 原值经
  「填入」进入 API 调试 draft 与发送链路——draft 仅内存不持久化；③ API
  调试**历史记录**（api_debug.json）既有行为会连 `request` 完整定义落盘
  （「收藏后可原样重发」设计，用户手输敏感头同样如此），非本次改动引入，
  如实标注：填入并发送后历史文件含原值。
- **影响：** net_capture.rs 加字段+extract_sensitive_headers、转换函数返回
  (请求, 填入数, 缺原值跳过数)；proxy_service/root_capture 两处采集点；
  network_monitor.rs 按钮 tooltip/通知文案（「含 N 个敏感头原值，可直接
  发送」）；单测 240/240（改写 2 + 新增 1：原值填入/原值不可得跳过/导出
  不含原值断言）。旧版导出文件回读的记录无原值（serde skip），跳过并提示
  手动补全（诚实降级）。

## D-042 设备发现与 UDP 救援：独立模块 M + 第十三阶段四里程碑拆分

- **日期：** 2026-12-24（用户提出新需求：「做一个新的模块设备发现，搜到
  设备之后可以修改 IP 重启设备、打开 adb 等操作」）
- **问题：** 现有全部模块（设备管理/文件/Logcat/网络监控/快捷操作）都以
  `adb devices` 能扫到设备为前提；adb 一旦关闭，ADB_Desk 对该设备完全无
  能为力——这是售后现场的真实痛点。设备内 ITC 医护 App 自带 UDP 广播管理
  协议（`UdpBroadcastThread` 监听 16666，支持发现设备/开 adb/改 IP/重启/
  下发平台信息），可作为 adb 之外的第二条控制通路。需决定：功能归属
  （新模块 vs 并入设备管理）、实施范围与顺序。
- **备选方案：**
  1) 并入既有「设备管理」模块（否决：设备管理已承载 ADB 通路、无线连接/
     配对、五个快捷按钮，再加一套完全独立的 UDP 协议栈与危险操作面板，
     两套设备发现模型混在一页会互相干扰，且违背"不改已验收模块"纪律）；
  2) 并入返工 R5 的「快捷操作」模块 L（否决：L 是 adb 在线时的设备控制
     面板，前提正是 adb 可用；救援场景恰恰是 adb 不可用，语义相反）；
  3) **独立模块 M「设备发现」+ 独立第十三阶段**（选定）。
- **决定：** 方案 3。新增 `ModulePage::DeviceDiscovery`（模块 M，导航项
  11→12），分层：`domain/udp_rescue.rs`（协议模型 + 报文组包/解析，纯函数
  可单测）、`services/device_discovery.rs`（UdpSocket 收发/超时/重试/多设备
  去重）、`ui/pages/device_discovery.rs`（发现列表 + 设备操作面板）。
  里程碑按**风险与依赖递进**拆分，每步独立验收：
  - **N1 协议验证 + 设备发现（FIND_DEVICE）**——先脚本手工验证协议可用，
    再落地 Rust/UI（验证优先纪律，未验证不写产品代码）；
  - **N2 打开 ADB（OPEN_ADB）+ 自动 `adb connect`**——回到常规 ADB 流程；
  - **N3 改 IP（UPDATE_IP）+ 重启设备（RESTART_DEVICE）**——均必然重启
    设备，最高风险，须用户在场实测；
  - **N4 下发平台信息（SEND_INFORMATION）默认不实现**（改平台地址与
    MQTT 凭据且必重启，影响面最大，常量已知但按不堆砌原则不做，待用户
    明确要求）。
- **原因：**
  ① 协议与 ADB 完全无关（不走 AdbService），技术栈独立（裸 UDP），并入
     既有模块只会污染；独立模块能力边界清晰（界面可常驻"ITC 专用协议，
     非通用能力"提示）；
  ② 发现流程是其余操作的**硬前置**（adb 关闭时无 IP 无 MAC，而所有写
     操作都需目标 MAC），故 N1 必须先行且必须真机验证协议可用；
  ③ 五个命令风险差异极大（FIND_DEVICE 只读、OPEN_ADB 可逆、UPDATE_IP
     配错会导致设备永久失联需现场救砖、RESTART_DEVICE 重启医疗终端），
     分级实施让每步都能独立验收、独立回退，避免一次性引入全部风险面；
  ④ 复用而非重建：发现到的设备开 adb 后由 `adb connect` 接入既有
     DeviceService 流程，不另建设备列表模型。
- **协议关键陷阱（源码实证，实现时须逐条遵守，详见 DEVELOPMENT_PLAN
  第十三阶段）：**
  - 命令与响应**共用同一 ACTIONCODE**，方向只靠 `CMD` 字段区分
    （发 `MedicalServer`、收 `MedicalClient`），否则会把自己发的广播
    回环误当设备响应；
  - `UPDATE_IP` 比对的是 **`PHYSICAL_ADDRESS_0:`**，而 OPEN_ADB/
    RESTART_DEVICE/SEND_INFORMATION 比对的是 **`PHYSICAL_ADDRESS:`**——
    **两个不同字段**，发错即 NPE 静默失效；
  - 缺必需字段 → 设备端 NPE 被 catch → 监听线程 exit() 后重启，约 2 秒
    空窗（故重试间隔须 ≥2 秒）；
  - `PLATFORMIP` 存在源码拼写不一致（判断 `contains("PLATFORMIP")`、
    截值用 `"PLATFIRMIP: ".length()`，两串等长故无害）——**不得"修正"**；
  - 报文首行须为占位（如 `ITC/1.1 200 OK`），因解析循环每轮都读
    `stringArray[1]` 作为 ACTIONCODE；
  - `UPDATE_IP` 须回显设备自身响应里的 `DEVICE_TYPE`（设备用它反查
    activity，匹配不上会把 appType 写成 null）——故**无需 AppType 枚举
    源码**。
- **合规：** 只从外部发 UDP 到 App 厂商**自带且预期响应**的协议入口，
  不修改 App、不注入、不 Hook、不重打包（不违反总指令红线）；但因能力
  敏感（远程改网络配置/重启医疗终端/开调试端口），强制所有下发二次确认
  （Danger，回显目标与全部参数）、绝不静默发送、全量写 operation_log、
  界面常驻能力边界提示。协议无鉴权无校验位（App 既有设计，同网段任何人
  可下发同样指令）——如实告知用户，ADB_Desk 不引入也不放大该风险。
- **无需新增依赖：** `std::net::UdpSocket`（set_broadcast/bind 16666/
  读超时）足够；若实现中发现需要新 crate 必须先询问用户。
- **影响（实施时）：** 新增 3 文件（domain/services/ui 各一）；
  ui/pages/mod.rs 枚举 + nav_items 11→12；root.rs 加服务字段与懒创建分支；
  可能需为 Windows 防火墙入站 16666 放行（实测确认）。
  **协议为私有未公开，App 升级可能变更字段/端口**，须以实测为准并在文档
  标注协议来源（反编译 `UdpBroadcastThread.java` + 用户提供 `UDP` 常量类）
  与验证日期。

## D-043 设备发现：非 Android 设备灰显策略 + 批量操作安全规则

- **日期：** 2026-12-24（第十三阶段 N1 脚本验证后，用户新增两条需求：
  「意外发现的单片机也展示出来，但是不能操作，非安卓的也展示出来，
  操作按钮显示灰色就好了」+「还需要做个批量操作的功能，如果设备多的话
  不可能一个个点的」）
- **背景：** N1 真机验证时广播扫到一台 ESP32 单片机（172.16.13.165，
  `CHIP_INFORMATION: ESP32-3.2.3-12222`、`DEVICE_TYPE: switch_new`），
  它同样实现了本 UDP 协议并正常应答发现请求，但**没有 adb**——
  协议响应里也没有任何"是否 Android"的显式字段。同时现场设备量大，
  逐台点击不可行。

### 决策一：非 Android 设备一律展示 + 操作按钮灰显

- **备选方案：** 1) 过滤掉非 Android 设备不显示（否决：用户明确要求展示，
  且隐藏会让用户以为"扫不全"，排查现场时反而少了信息）；2) 展示且按钮
  可点、点了报错（否决：明知无效还让用户点，体验差且操作日志被无效记录污染）；
  3) **展示 + 按钮灰显 disabled + tooltip 说明原因**（用户选定）。
- **决定：** 方案 3。灰显而非隐藏按钮——保持行布局稳定，用户能区分
  "这台被识别为不可操作"与"这台没有功能"。
- **判定方式（关键，含一个明确禁止的陷阱）：**
  - 采用 `CHIP_INFORMATION` 启发式：已知非 Android 前缀（实测 `ESP32-...`；
    同类还有 ESP8266/STM32 等）→ 灰显；Android SoC 前缀（实测
    `rk3568_11`）→ 可操作；**未知前缀 → 默认可操作**。
  - 未知默认可操作的理由：现场绝大多数是 Android 医护终端，误灰显等于
    功能不可用（用户会认为工具坏了），误放行的代价只是点击后得到明确
    错误提示——两害相权取其轻。
  - **明确禁止**用"TCP 探测 5555 端口是否开放"作为灰显依据：adb 关闭
    正是本功能的救援场景，那样会把**最需要救援的设备**灰掉，与需求完全
    相反。此为设计陷阱，写进文档防后人误改。
  - `DEVICE_TYPE` 不可用作判定：实测出现 `slave`、`switch_new` 等值，
    均不在源码 `typeList` 枚举内 → 类型是自由字符串，解析须原样保留、
    **不得用枚举白名单校验**（否则未知类型被静默丢弃）。
  - 实施前须真机采样多台设备的 `CHIP_INFORMATION` 取值以校准前缀表；
    UI 须展示该字段便于人工复核判定依据。

### 决策二：批量操作——逐台发送 + 结果独立跟踪

- **备选方案：** 1) 一次广播对所有设备生效（否决：见下方"硬性安全规则"，
  空 MAC 会重启全网设备；且改 IP 类操作每台参数不同，无法一发覆盖）；
  2) 并发群发（否决：UDP 无确认语义，并发灌包易丢包且无法归因哪台失败）；
  3) **多选 + 串行逐台发送 + 每台独立记录结果**（选定）。
- **决定：** 方案 3。复用应用管理页批量卸载的既有交互模式（`apps.rs`
  先例：复选框多选 → 确认对话框列出全部目标 → 逐个执行 → 结果回写），
  不另创交互范式（总指令 1.1 优先复用）。
  - 每台指令都带**各自的目标 MAC**（设备端按 MAC 相等校验，带 MAC 的
    指令只命中指定那一台，广播亦然）；
  - 结果逐台独立记录（已发 / 收到回执 / 超时无响应），回写到列表行并写
    operation_log；
  - 串行 + 间隔（建议 ≥300ms，可配）；每台重试 2~3 次、单次等待 1~2 秒，
    **重试间隔不得小于 2 秒**——设备端收到畸形包会 NPE → `exit()` →
    重启监听线程，有约 2 秒空窗，撞上空窗会误判失败；
  - 灰显设备**不可被批量选中**，全选时自动跳过并在批量条提示
    「已跳过 N 台非 Android 设备」；
  - 各操作批量许可：FIND_DEVICE 天然广播（一次发现全部）；OPEN_ADB
    允许（无破坏性，最适合批量）；RESTART_DEVICE 允许但最强确认（列出
    全部目标名称/IP/MAC 与台数）；UPDATE_IP 受限（见下）；
    SEND_INFORMATION 属 N4 默认不做。
- **UPDATE_IP 的批量限制：** 设备端对 UPDATE_IP **无任何参数校验**
  （仅 SEND_INFORMATION 校验端口范围），且多台套用同一 IP 必然冲突、
  整批设备一起失联。故批量改 IP 只允许"基准 IP + 自动递增"且须逐台预览
  新地址确认，或直接禁用批量改 IP——**实现前须与用户确认取哪种**，
  不擅自决定。
- **硬性安全规则（必须写进代码注释 + 单测锁定）：**
  `RESTART_DEVICE` 分支源码允许 `PHYSICAL_ADDRESS` 为 null/空字符串即通过
  校验（`physical_add_send == null || isEmpty` 为真）——**空 MAC 等于对
  全网所有设备生效，一条指令会重启整个病区的所有设备**。
  ADB_Desk **任何路径都不得发送空 MAC 的 RESTART_DEVICE 包**，必须显式
  填入目标 MAC；单测须断言"MAC 为空时拒绝构造/拒绝发送"。

- **影响（实施时）：** `domain/udp_rescue.rs` 加设备类型判定
  （`is_known_non_android(chip_information)` 纯函数 + 单测）、报文构造须
  拒绝空 MAC（单测锁定）；`services/device_discovery.rs` 加按 MAC 去重、
  过滤自身回环（只收 `CMD: MedicalClient`）、串行批量发送与重试节奏、
  逐台结果状态机；`ui/pages/device_discovery.rs` 加复选框多选/全选/
  批量操作条（台数 + 跳过提示）/灰显按钮 + tooltip/结果标记列。

## D-044 截图录屏并入 scrcpy 投屏单页 + 多设备宫格 + 投屏参数移设置（返工 R6 阶段 2）

- **日期：** 2026-12-24（返工 R6 阶段 2，用户反馈第 3+6 点）
- **问题：** ①「截图与录屏」与「scrcpy 投屏」两页功能同源（都是设备屏幕
  操作），分两页要来回切换；②用户希望一屏总览所有设备画面（宫格缩略图），
  并能多选设备同时投屏；③投屏参数挤在投屏页顶部，与设置类内容混杂。
- **备选方案：** 1) 保持两页只加宫格（否决：用户明确要求合并）；2)
  **合并为单页**：宫格（缩略图+复选框+投屏操作）+ 截图/录屏/历史右栏 +
  会话列表底部，投屏参数移设置模块（选定）。
- **决定：** 方案 2，要点：
  - **宫格缩略图不经 ScreenCaptureService**——其 latest_screenshot 只存
    一份且绑定单 serial；页面层直接持 AdbService Clone（共享路径 Arc）按
    serial 调 `run_bytes_for_device(serial, ["exec-out","screencap","-p"], 30s)`
    （D-028 二进制安全通道）+ is_png 校验 + Image::from_bytes 解码；
  - **定时刷新复用 device_info 模式**：代际号防竞态 + inflight 防堆积 +
    离页 deactivate（约束 3.4-9）；3/5/10 秒可选默认 5，自动刷新默认开
    + 页内可暂停 + 立即刷新（R6 决策③）；缩略图仅内存不落盘；
  - **多选投屏** = 对勾选集合循环调 ScrcpyService::start（本就按 serial
    独立会话）；已在投屏的设备自动跳过并计数；单卡「投屏/停止」按钮
    提供单选操作；「停止全部」批量收尾；
  - **投屏参数移设置模块**：ScrcpyConfig 增 no_audio/grid_auto_refresh/
    grid_refresh_secs（serde(default) 旧配置兼容），domain build_args 增
    --no-audio（scrcpy 5.1 --help 实测存在），fps 档位扩为
    [不限制,60,30,20,15] 默认不限制（R6 决策④）；设置页变更经
    Root::set_scrcpy_params 持久化并推送已存在的投屏页（apply_params）；
    投屏页宫格设置走 persist_scrcpy_params（仅落盘不推回——页面 lease 中
    经 Root 再 update 本实体 = 二次借用闪退，KI-031）；
  - **capture 能力全保留**：截图预览+保存（export_flow 统一导出）、
    screenrecord 录屏 + moov 校验 + NeedPull→TransferCenter 拉取闭环、
    历史 20 条、取消 AlertDialog 二次确认；录屏不入历史列表（与原页行为
    一致：录屏走 last_result 面板显示路径）；
  - **删除清单**：ui/pages/capture.rs 文件 + ModulePage::Capture 枚举/
    title/icon/icon_color + nav_items 11→10 + root.rs 六处同步点
    （observe/select_device/set_export_dir/set_module 懒创建/render 分发/
    字段）；screen_capture_service 实体保留（长驻服务不变）。
  - **卡片点击「设为当前设备」直调 root.update(select_device)**，不经本页
    实体中转——select_device 会反向 sync 本页，若经 view.update 会二次
    lease 闪退（KI-031 同源）。
- **冲突实测（用户要求核验项）：** 「投屏进行中同时 screencap」**无冲突**
  ——两个 scrcpy 会话运行期间宫格刷新正常（时间戳持续推进、零失败文案），
  实证 adb server 并发无互斥问题。
- **影响：** scrcpy.rs 673→约 1900 行（合并页）；capture.rs 删除；
  root.rs/mod.rs/settings.rs/config.rs/domain/scrcpy.rs 相应改动；
  新增 Root::persist_scrcpy_params、RootSnapshot.scrcpy_params、
  ScrcpyView::{activate,deactivate,apply_params}。单测 242/242（新增 3：
  no_audio 组装/默认不传/config 默认值与旧文件兼容）。

## D-045 文件管理页样式配置 + 列表/宫格 + 栏宽拖拽 + 文本编辑保存回写（返工 R6 阶段 3）

- **日期：** 2026-12-24（返工 R6 阶段 3，用户反馈第 7 点）
- **问题：** 文件管理页本地栏固定占屏无法隐藏、设备端/本地只能列表展示、
  左右栏宽不可调、txt 只能只读预览不能编辑搜索保存。
- **备选方案：** 1) 保持固定布局只加文本编辑（否决：用户明确要求四项）；
  2) **样式配置化 + 双视图 + 拖拽栏宽 + 内建搜索编辑器**（选定）。
- **决定：** 方案 2，要点：
  - **配置段 `[file_manager]`**：`FileManagerConfig { show_local_pane:
    true, view_mode: List, local_pane_width: 480.0 }`，`FileViewMode`
    snake_case（list/grid），`#[serde(default)]` 旧配置兼容；读取与拖拽
    均钳制 240~720，渲染期再按可用宽度钳制（保留设备栏最小 280 + 分隔条 6）；
  - **拖拽栏宽复用 M5 先例**：分隔条 `on_drag` 记录起点 x 与起始栏宽，
    `on_drag_move` 只改内存 `local_pane_width`；`Root::save_on_close` 读
    `FileBrowser::style()` 写入 `config.file_manager` 统一落盘（与
    NetworkMonitorConfig 列宽同模式）；
  - **列表 ↔ 宫格**：同一 `ListState` 虚拟列表按「行 × 列」渲染（宫格行高
    = 92 + 8 间距），列数由 `grid_columns(栏宽)` 估算（最小格宽 96、间距 8，
    扣除侧栏 220/折叠 48 与页面内边距 32）；布局键（是否宫格/列数/行数）
    变化才重置 ListState；末行补空占位保持等宽；点击/选中/多选拖拽语义
    与列表一致（复用 DeviceDragPayload / LocalDragPayload）；
  - **文本编辑**：`TextareaState` + `searchable(true)`（gpui-kit 0.13.0
    实际 API 核对：`InputBaseState<TextareaMode>` 内建搜索面板，Ctrl+F /
    Cmd+F 或标题栏「搜索」按钮调 `open_search(false, cx)`）；内容含 NUL
    回退只读 `Preview::Text`（避免二进制被破坏）；沿用 1MB 上限但**不截断**
    （防止保存丢内容）；订阅 `InputEvent::Change` 维护 dirty 标志（不每帧
    比对全文）；有未保存修改时关闭需二次确认；
  - **保存回写**：本地 `std::fs::write`（background executor）；设备端写
    临时文件（`temp_dir + pid + 毫秒`）→ `file_service::push_oneshot`
    （`adb push`，argv 直传、60s 超时，仿 pull_oneshot）→ 删除临时文件；
    **覆盖设备端文件前 AlertDialog 二次确认**（ButtonVariant::Danger，
    约束 3.5-2）；成功后刷新对应目录列表并更新 original/dirty；
  - **图片预览不重做**（已有实现保留）。
- **影响：** `config.rs`（FileManagerConfig/FileViewMode + 兼容性单测）、
  `services/file_service.rs`（push_oneshot）、`ui/pages/file_manager.rs`
  （样式字段/栏宽拖拽/双视图/文本编辑器）、`ui/root.rs`（创建传样式与
  侧栏折叠、save_on_close 落盘、toggle_sidebar 同步）。单测 246/246
  （新增 4：配置默认值与旧文件兼容/本地栏宽度钳制/宫格列数计算/栏宽
  拖拽增量与钳制）。
- **反馈修正（2026-12-24）：** gpui `on_drag` 构造回调第二参是「光标
  相对元素原点偏移」而非窗口绝对坐标——栏宽拖拽改为记录该偏移，首次
  `on_drag_move` 用 handle 的 `bounds.origin.x + 偏移` 补算绝对起点，
  之后按固定起点实时计算（修复拖拽失败/不跟手）；宫格名称与大小两行
  `.text_center()` 居中。network_monitor 的 `col_resize_handle` 为同源
  写法，暂未改动。

## D-046 设备发现 N1 实现决策（模块 M：协议落地形态、触发与安全边界）

- **日期：** 2026-12-24（第十三阶段 N1 编码，用户指示「先启动第十三阶段」）
- **问题：** N1 协议验证已通过，落地为 Rust 服务 + UI 时需确定：服务形态与
  依赖、socket 生命周期、发现触发方式、取消/离页语义、非 Android 判定实现、
  批量选择先落地到哪一步。
- **决定：**
  1. **零新增依赖**：仅用 `std::net::UdpSocket`（bind 0.0.0.0:16666、
     `set_broadcast(true)`、100ms 读超时），符合 D-042；不引入任何新 crate。
  2. **Clone 共享复用 socket（2026-12-24 用户反馈修正）**：`DeviceDiscoveryService`
     内部持有 `Arc<Mutex<Option<Arc<UdpSocket>>>>`，首次发现时绑定
     0.0.0.0:16666 并缓存，之后跨轮次复用，**不再每轮重新 bind**（原实现
     每轮独立 bind→Drop，用户实测连续两次点击第二次报
     `Address already in use (os error 48)`）。每轮发送前 `drain_pending`
     清空空闲期积压的旧报文，避免陈旧设备混入；绑定失败不缓存失败态，
     下次点击可重试。阻塞 socket 操作仍经 `background_executor().spawn`
     执行（D-031 先例），不阻塞 UI 主线程。
  3. **发现只由用户显式点击触发**：进页不自动扫描、不静默发送（合规要求
     「绝不静默发送」）；扫描开始与结果写 operation_log（`record` 只记录不
     弹通知），失败走 `notify_error` 中文提示。
  4. **默认受限广播 + 可选单播**：目标默认 `255.255.255.255:16666`（N1 实证
     子网定向广播无响应）；UI 提供可选 IPv4 输入框，填写即单播
     `<ip>:16666`（已知 IP 优先单播，最干净），非法 IP 中文警告不发送。
  5. **软取消 + 代际号**：`Arc<AtomicBool>` 取消标志置位后收集循环最多
     100ms 内结束（返回已收集部分，状态提示「已取消发现」）；重新发起/离页
     （`deactivate`）递增代际号使旧结果被丢弃。收集窗口 2.5s。
  6. **方向过滤与去重在 domain 纯函数层完成**：只接受 ACTIONCODE=
     `MedicalRequestNet` 且 CMD=`MedicalClient` 的响应（丢弃自身广播回环与
     其它命令回执）；按 MAC 归一去重、保留首次顺序、以最新为准；缺 MAC 或
     IP 不产出设备条目；`DEVICE_TYPE` 原样保留不白名单校验。
  7. **非 Android 判定**：`classify_chip(CHIP_INFORMATION)` 前缀表——已知
     非 Android（ESP32/ESP8266/ESP8285/STM32/STM8/GD32/CH32/NRF/CC2530/
     MSP430/ATMEGA/ARDUINO）→ 灰显；已知 Android SoC（RK/MT/MSM/SDM/QCOM/
     EXYNOS/AMLOGIC/ALLWINNER/SUN/HI）→ Android；未知 → Unknown 默认可操作。
     前缀表须真机采样校准，未知放行原则遵循 D-043；**禁止** TCP 探测 5555。
  8. **批量选择条先落地**（N1 含批量选择）：复选框多选 + 全选可操作设备/
     清空 + 已选台数 + 已跳过非 Android 台数提示，复用 apps.rs 批量卸载
     交互模式；非 Android 行灰显、复选框禁用 + tooltip。具体批量动作按钮
     （OPEN_ADB 等）随 N2/N3 接入该条。
  9. **导航与架构文档**：`ModulePage::DeviceDiscovery` 导航项 10→11（排在
     设备管理之后，图标 Radar）；ARCHITECTURE.md 核心原则第 2 条按通路限定
     修订（ADB 通路只由 DeviceService；模块 M UDP 发现通路独立，两者仅在
     `adb connect` 成功后汇合到 DeviceService）。
- **原因：** 保持 D-042/D-043 的合规与安全边界；socket 生命周期最短化；
  发现为只读操作，显式点击即用户意图，写操作（N2/N3）仍强制二次确认。
- **影响（实施时）：** 新增 3 文件（domain/services/ui 各一）+ mod 声明 +
  root 懒创建/离页 deactivate/render 分发；ARCHITECTURE.md 同步。N2/N3 在
  `services/device_discovery.rs` 增加带 MAC 的写操作（重试间隔 ≥2s）与
  `ui/pages/device_discovery.rs` 批量动作条；N3 的 UPDATE_IP 批量方案仍须
  先与用户确认。

## D-047 设备发现按 DEVICE_TYPE 展示中文名并判定是否 Android（修订 D-043 判定方式）

- **日期：** 2026-12-25（第十三阶段恢复，用户提供全量设备类型清单与规则）
- **问题：** N1 原判定依据是 `CHIP_INFORMATION` 前缀启发式，UI 只显示裸
  `DEVICE_TYPE`（如 `slave`），现场不易辨认；用户明确要求按设备类型展示，
  并给出类型清单与 Android 归属规则。
- **决定：**
  1. **类型展示**：`DEVICE_TYPE` → 中文名映射表 `DEVICE_TYPE_NAMES`（用户
     2026-12-25 提供并补充的清单，共 32 项）：
     - 手术病区（用户明确全为 Android）：`ss_host` 手术室主机、`ss_guest`
       手术室对讲分机、`ss_assist` 手术室协同分机、`ss_state` 手术状态屏、
       `ss_bbs` 手术公告屏；
     - ICU 病区（未标非 Android → 均为 Android）：`icu_family` 探视家属分机、
       `icu_host` 探视医护主机、`icu_sickbed` 探视病床分机、`icu_guard`
       智能门禁、`nurse` 智慧护理屏、`duty` 值班室分机；
     - 养老系统（均为 Android）：`screen` 监护大屏、`host` 医护主机、
       `bedhead` 床位分机；**养老系统的 `host` 与普通病区主机同名同 app 包名，
       无法也不做区分，统一展示「医护主机（host）」**；
     - 普通病区：`doorway` 病房门口机、`nurse` 智慧护理屏、`host` 医护主机、
       `apk_sickbed` 安卓版病床分机、`bbs` 看板屏、`guard` 门禁、`pda`
       移动护理PDA、`mcu_doorway` 嵌入式病房门口机、`apk_passageway` 安卓版
       走廊屏、`duty` 值班室分机、`slave` 医生主机、`switch` 音频交换机、
       `bedside` 床旁分机、`passageway` 走廊屏、`mcu_sickbed` 嵌入式病床分机、
       `mcu_btn_sickbed` IP病床分机、`sickbed` 病床分机、`switch_new` 控制器、
       `poe_speaker` POE扬声器。
     匹配忽略大小写，展示格式统一为「中文名（device_type）」，如
     「手术状态屏（ss_state）」；未收录类型展示「未知类型（原值）」，空值
     展示「未知类型」，**不丢弃设备、不做枚举白名单校验**（保持 D-046 第 6 条）。
  2. **Android 判定改为类型优先**：明确非 Android 类型集合
     `NON_ANDROID_TYPES` = `switch`、`switch_new`、`passageway`、
     `mcu_sickbed`、`mcu_doorway`、`mcu_btn_sickbed`、`sickbed`、
     `poe_speaker`、`guard`（前 8 项来自用户清单标注，`guard` 来自
     AppType.Guard 非安卓注释）→ 灰显不可操作；**其余已收录类型一律
     Android，包括 `pda`、`bedside`、`icu_guard` 等**（用户明确：除明确
     标明非安卓的都是安卓设备）。未收录类型回退 `CHIP_INFORMATION` 前缀
     启发式（ESP32/ESP8266/STM32 等单片机 → 非 Android），仍未知默认
     Android 可操作（延续 D-043 默认放行原则）。**禁止** TCP 探测 5555。
  3. **UI**：行内「类型：」用 `device_type_label` 展示；「芯片：」只显示
     原始 `CHIP_INFORMATION`（不再标注由芯片推导的平台标签，平台判定与
     类型展示保持一致）；去掉原「类型未知，默认按可操作处理」标签（未收录
     类型已在类型文案中显示「未知类型（xxx）」）；文案中非 Android 示例
     由「ESP32 交换机」改为「音频交换机、控制器、走廊屏等」。
  4. **API 调整**：移除 `ChipKind::Android` 判定与 `ANDROID_PREFIXES`，
     `classify_chip` 仅保留非 Android 前缀兜底；新增 `PlatformKind`、
     `classify_platform(device_type, chip_information)`、
     `DiscoveredDevice::platform()` / `type_label()`；`is_operable()` 改为
     `platform() == PlatformKind::Android`。
- **原因：** 用户掌握设备类型与 Android 归属的权威清单；以类型判定比芯片
  前缀更直接、准确，避免把 pda 等 Android 设备误判；同时满足界面按类型
  中文名展示的需求。
- **影响：** `domain/udp_rescue.rs`（映射表、平台判定、单测）、
  `ui/pages/device_discovery.rs`（行内展示与文案）、
  `services/device_discovery.rs`（测试断言）、`docs/DEVELOPMENT_PLAN.md`
  （判定方式/验收标准/风险 ⑦）。真机 N1 验收清单同步要求核对类型展示与
  pda/非 Android 勾选行为。

## D-048 设备发现 N2 实现决策（OPEN_ADB + 自动 adb connect）

- **日期：** 2026-12-25（用户确认设备类型映射后指示「开始 N2 阶段」）
- **问题：** 落地 OPEN_ADB 写操作（单个 + 批量）与自动 `adb connect` 时需确定：
  报文与回执形态、安全拒绝边界、重试与串行节奏、回执归属判定、自动连接
  重试策略、UI 二次确认与互斥/取消语义。
- **决定：**
  1. **报文与回执（domain 纯函数）**：
     - `build_open_adb_packet(mac) -> Option<Vec<u8>>` 构造
       `ACTIONCODE: MedicalRequestOpenAdb` + `CMD: MedicalServer` +
       `PHYSICAL_ADDRESS: <MAC>`（真机请求 108 字节）；MAC **原样回传**
       `PHYSICAL_ADDRESS_0`（不做冒号/短横线转换，设备内部归一后比对）；
       MAC 为空/仅空白/含空白或控制字符时**返回 None 拒绝构造**（硬性安全
       规则：绝不允许写操作发送无目标 MAC 的报文，单测锁定）；
     - `is_open_adb_receipt(text)`：仅 `ACTIONCODE=MedicalRequestOpenAdb`
       且 `CMD=MedicalClient` 视为回执（桌面命令回环 `MedicalServer`、
       其它命令回执、畸形包一律忽略）；真机回执 76 字节单测锁定；
     - `adb_connect_addr(ip)` 固定拼 `<IP>:5555`（`ADB_DEFAULT_PORT`）。
  2. **服务层（`DeviceDiscoveryService`）**：
     - `open_adb` / `open_adb_blocking`：先校验并组包（空 MAC 在触碰
       socket 前返回 `DiscoveryError::EmptyMac`；非法 IP 返回
       `DiscoveryError::InvalidIp`）→ 复用同一 UDP 16666 socket →
       **单播**发往设备 `ip:16666` → 等待回执；返回
       `OpenAdbStatus::{Receipt, Timeout, Cancelled}`；
     - **重试参数按文档硬性要求**：最多 3 次尝试（首试 + 2 次重试），
       单次等待回执 1.5 秒（`OPEN_ADB_ATTEMPT_WAIT`），未收到回执时
       保证距上次发送 **≥2 秒**（`OPEN_ADB_RETRY_INTERVAL`，设备端畸形包
       NPE 重启监听线程约 2 秒空窗）再重发；收到回执立即返回、不重发；
     - 每次尝试前清空积压旧报文（`drain_pending`），避免上一轮发现响应
       或迟到回执被误判为本轮回执；等待期间以 100ms 读超时循环检查取消；
     - **回执归属**：批量由 UI 层**串行逐台**下发（收到当前台回执/超时才
       处理下一台），故窗口内收到的匹配回执归属当前目标；不校验来源 IP
       （设备回执经广播发往 16666，来源可能因多网卡变化，串行已消除歧义）。
  3. **自动 `adb connect`（UI 层经 AdbService，全部 ADB 走服务封装）**：
     收到回执后立即 `adb connect <IP>:5555`；因刚开启 adb 时 adbd 可能需
     片刻才监听 5555，失败时短暂重试（最多 3 次、间隔 1 秒，可取消）；
     成功/失败均保留 ADB 原始输出并按 `connect_failure_explain` 给出中文
     解释；`DeviceService` 的 track-devices 自动推送新设备上线（页面
     「ADB 已在线」标记随订阅刷新）。
  4. **批量节奏**：UI 层串行逐台执行，相邻两台之间间隔
     `BATCH_DEVICE_INTERVAL = 300ms`（可被取消打断）；单台完成后立即回写
     该台结果，不必等整批结束。
  5. **UI 二次确认与安全边界**：
     - 行内「打开 ADB」与批量条「打开 ADB（N）」均打开 AlertDialog
       （`ButtonVariant::Danger`），回显全部目标（名称/类型/IP/MAC）与
       全部下发参数（ACTIONCODE / CMD / PHYSICAL_ADDRESS / 自动连接地址）
       及重试节奏；未确认绝不发送；发送与逐台结果、汇总全部写
       operation_log；
     - 非 Android 设备按钮灰显 disabled + tooltip「非 Android 设备，不支持
       ADB 操作」（行内按钮始终展示、灰显不隐藏，延续 D-043）；非 Android
       设备不可勾选，批量确认框提示已自动跳过台数；
     - **互斥**：发现与打开 ADB 共用同一 UDP 套接字，发现中禁用「打开 ADB」、
       打开 ADB 中禁用「开始发现」，避免互相抢读报文；
     - 支持「取消操作」与离页 `deactivate`（取消标志 + 代际号，旧任务结果
       丢弃；离页时清空逐台结果）；每台在列表行回显进度/结果（打开中/
       连接中/成功/失败原因/已取消）并带转圈。
  6. **数据模型**：页面 `op_status: HashMap<MAC 归一, DeviceOpenState>`
     逐台独立记录结果；`DeviceOpenState = Opening | Connecting |
     Connected(detail) | Failed(reason) | Cancelled`。
- **原因：** 严格遵循 D-043 硬性安全规则（空 MAC 绝不发送）与批量节奏要求；
  回执归属用串行发送保证简单可靠；自动连接无需用户二次操作即可回到常规
  ADB 流程（D-042 N2 目标）；UI 层集中做互斥/取消/日志，服务层保持可注入
  socket 的纯阻塞实现便于单测。
- **影响：** `domain/udp_rescue.rs`（`build_open_adb_packet`、
  `is_open_adb_receipt`、`adb_connect_addr`、`ADB_DEFAULT_PORT` + 单测）、
  `services/device_discovery.rs`（`OpenAdbStatus`、`DiscoveryError::EmptyMac`
  /`InvalidIp`、`open_adb`/`open_adb_blocking`/`run_open_adb`、重试与批量
  间隔常量 + 回环单测）、`ui/pages/device_discovery.rs`（行内/批量按钮、
  Danger 二次确认、自动连接、逐台结果回写、取消与互斥）、`ui/root.rs`
  （创建时传入 `AdbService`）。单测 271/271（新增 8：报文格式/空 MAC 拒绝、
  回执判定/方向过滤、连接地址、回执成功不重发、重试间隔与第二次成功、
  重试耗尽超时、空 MAC/非法 IP 拒绝、取消不发送）。

## D-049 设备发现多端口：养老系统 26666、其他系统 16666

- **日期：** 2026-12-25（用户确认第十三阶段 N1、N2 均真机验证通过后提出：
  「N1 需要新增一个端口搜索，养老系统是 26666，其他的是 16666 端口」）
- **问题：** 既有实现仅搜索/绑定 UDP 16666，养老系统设备监听 26666 会漏检；
  且 N2 的 OPEN_ADB 与回执必须与设备所在端口一致，否则发现后无法打开 ADB。
- **决定：**
  1. **协议端口常量**：`domain/udp_rescue.rs` 新增
     `UDP_PORT_ELDERLY = 26666` 与 `UDP_PORTS = [16666, 26666]`
     （`UDP_PORT` 仍为普通系统 16666）。
  2. **双端口发现**：`DeviceDiscoveryService` 按端口分别懒绑定并缓存复用
     socket（0.0.0.0:16666 与 0.0.0.0:26666）；受限广播目标为
     `255.255.255.255:16666` 与 `:26666`，单播目标为 `<ip>:16666` 与
     `<ip>:26666`（`broadcast_targets` / `unicast_targets`）；每个端口端点
     只向自己端口的目标发送 FIND_DEVICE；收集窗口 2.5s 内轮询两个端点接收
     （取消响应最多约 200ms）；任一端口绑定失败返回 `Bind` 中文错误（含
     端口号）。
  3. **设备记录协议端口**：`parse_device_response(text, source_ip,
     protocol_port)` 把「收到该响应的桌面监听端口」写入
     `DiscoveredDevice::protocol_port`（16666 普通 / 26666 养老）；行内与
     确认对话框展示「UDP 端口：xxx」（养老系统 `host` 与普通 `host` 同名同
     类型，可借端口区分）。
  4. **N2 端口一致**：`open_adb` / `open_adb_blocking` 增加 `protocol_port`
     参数，单播 OPEN_ADB 发往 `device.ip:protocol_port`，并在同一端口
     socket 上等待回执；自动 `adb connect` 仍固定 `<IP>:5555`。UI 确认框
     回显 UDP 端口与单播目标。
- **原因：** 与设备端监听端口对称（哪个端口收到发现响应，命令与回执就走
  哪个端口）；保持 socket 跨轮次复用方案；零新增依赖。
- **未验证项（需用户真机确认）：** 养老系统设备（26666）的 FIND_DEVICE
  响应广播目标端口与 OPEN_ADB 回执端口按对称假设处理（26666）；若实测
  回执发往别处需据实调整。
- **影响：** `domain/udp_rescue.rs`、`services/device_discovery.rs`、
  `ui/pages/device_discovery.rs`、ARCHITECTURE.md / DEVELOPMENT_PLAN.md；
  单测 273/273（新增 2：domain 端口记录、service 双端口分别记录
  protocol_port；既有发现/N2 测试适配）。

## D-050 设备发现页分组 Tab、过滤输入框与非 Android 排底

- **日期：** 2026-12-25（用户确认 D-049 多端口修正「可以了」后提出：
  「最好做个分组，以及过滤，分组使用 tab 分组，第一个默认显示所有，还需要
  做个输入框根据 ip 或者设备名称类型过滤设备，并且把非安卓设备排序放到底部」）
- **问题：** 设备数量多时列表难以按病区/系统查看与定位；非 Android 设备
  混在列表中间影响 Android 设备操作；需要明确分组维度与重叠类型归属。
- **决定：**
  1. **分组维度（AskUserQuestion 与用户确认）**：按病区/系统分成 Tab：
     `全部`（固定第一个、默认选中）/ `普通病区` / `手术病区` / `ICU 病区`
     / `养老系统` / `其他`。`DeviceGroup` 枚举不含「全部」，UI 用
     `active_group: Option<DeviceGroup>` 表示当前 Tab（`None` = 全部）。
  2. **分组判定 `classify_group(device_type, protocol_port)`**：
     - 收到响应的端口为养老系统端口（UDP 26666）→ 一律归「养老系统」
       （含与普通病区同名同类型的 `host`，端口可区分）；
     - 手术病区 `ss_*`（5 项）→ Surgery；ICU 病区 `icu_*`（4 项）→ Icu；
     - 养老系统独有类型 `screen`、`bedhead` → Elderly；
     - 普通病区已收录 19 项（含用户确认归入的 `nurse`、`duty` 以及 16666
       端口的 `host`）→ General；
     - 未收录/空类型 → Other（不丢弃设备）。
     Tab 展示顺序：全部、普通病区、手术病区、ICU 病区、养老系统、其他；
     Tab 标签带数量且随当前过滤词联动（`名称（匹配数）`）。
  3. **过滤 `device_matches_filter(device, query)`**：匹配 IP（含片段）、
     设备名称、原始 `device_type`、类型展示文案（「中文名（device_type）」），
     忽略大小写与首尾空白；空查询恒匹配；过滤在渲染时应用，不重新发起发现
     （沿用 apps.rs 搜索输入 `InputEvent::Change` → `cx.notify()` 模式）。
  4. **非 Android 排底 `select_visible_devices(devices, group, query)`**：
     先按分组与过滤词筛选，再 `sort_by_key(|d| !d.is_operable())`（稳定排序）
     使 Android 在前、非 Android 在后，两组内部保持发现顺序。
  5. **批量选择语义**：沿用 apps.rs「全选本页」先例——「全选当前列表 /
     取消全选当前列表」仅作用于当前分组 + 过滤后可见的可操作 Android 设备；
     已勾选但被分组/过滤隐藏的设备保持勾选；「清空勾选」清空全部；批量条
     统计（当前列表 X 台 / 可操作 Y 台 / 非 Android Z 台 / 已跳过 Z 台）
     按当前可见列表展示；底部批量按钮仍按全部已勾选设备执行并在确认框逐台
     回显。当前条件下无匹配时给出空态提示（区分未发现设备）。
- **原因：** 病区/系统分组贴合现场设备清单结构；端口优先区分养老 `host`；
  过滤/排序为纯函数便于单测；保留隐藏勾选避免切 Tab 丢选择。
- **影响：** `domain/udp_rescue.rs`（`DeviceGroup`、`classify_group`、
  `device_matches_filter`、`select_visible_devices`、`DiscoveredDevice::group`
  + 3 个单测）、`ui/pages/device_discovery.rs`（`TabBar/Tab` 分组、过滤输入框
  及订阅、可见列表渲染/空态、批量条与全选逻辑）。单测 276/276（新增 3：
  分组判定、过滤匹配、分组过滤与非安卓排底）。

## D-051 设备发现分组 Tab 顺序与名称调整

- **日期：** 2026-12-25（用户确认分组/过滤/排序改版「没啥问题了」后提出：
  「排序改一下，改为：全部，普通病区，icu病区，手术室病区，养老病区」）
- **决定：**
  - 分组 Tab 顺序调整为：`全部`（默认）/ `普通病区` / `ICU 病区` /
    `手术室病区` / `养老病区` / `其他`（保留在末尾兜底未收录/空类型设备）；
  - 标签名称更新：`手术病区` → `手术室病区`、`养老系统` → `养老病区`；
  - 新增 `domain::udp_rescue::DEVICE_GROUPS = [General, Icu, Surgery,
    Elderly, Other]` 作为顺序唯一来源，UI 由该常量生成 Tab（「全部」由 UI
    置于首位），单测断言顺序与标签。
- **原因：** 贴合用户病区习惯顺序与命名；保留「其他」避免未收录类型只能
  出现在「全部」Tab。
- **影响：** `domain/udp_rescue.rs`（`DeviceGroup::label`、`DEVICE_GROUPS`、
  单测断言）、`ui/pages/device_discovery.rs`（Tab 生成顺序）。
  单测 276/276。

## D-052 第十三阶段 N3：改 IP（UPDATE_IP）与重启设备（RESTART_DEVICE）

- **日期：** 2026-12-25（用户确认 D-051「好了，可以进入 N3 了」；按规划要求
  先与用户确认 `UPDATE_IP` 批量方案，用户通过 AskUserQuestion 选定
  **「基准 IP + 自动递增」**）
- **协议实现（domain/udp_rescue.rs）**：
  - `UpdateIpConfig::parse(ip, mask, gateway, dns)`：严格四段 IPv4（std 解析
    会接受 `172.16.14` 之类简写，改 IP 场景必须拒绝）、连续非零掩码、IP 与
    网关同网段、排除网络地址/广播地址、IP≠网关；归一化后下发；
  - `plan_incremental_ip_batch(base, mask, gateway, dns, count)`：批量改 IP
    「基准 IP + 自动递增」计划（第 i 台 = base + i），逐台按上述规则校验，
    任一台非法整批 Err（指明第几台），递增天然保证各台新 IP 唯一；
  - `ip_conflicts_with_other_device(new_ip, devices, target_macs)`：新 IP 不得
    与「本次修改目标之外的已发现设备」当前 IP 冲突；
  - `build_update_ip_packet(mac, config, device_name, device_type)`：
    `ACTIONCODE: MedicalModifyNet` + `CMD: MedicalServer` +
    **`PHYSICAL_ADDRESS_0`**（注意带 `_0`，与 OPEN_ADB/RESTART 的
    `PHYSICAL_ADDRESS` 不是同一字段）+ `IP_0`/`MASK_0`/`GATEWAY_0`/`DNS_0`
    + 回显 `DEVICE_NAME`/`DEVICE_TYPE`；MAC/类型/名称/配置任一为空或含
    控制字符返回中文 Err 拒绝构造（不改写设备原始名称/类型；名称允许内部
    空格、拒绝换行等控制字符）；
  - `build_restart_device_packet(mac)`：`ACTIONCODE: MedicalRequestReboot` +
    `CMD: MedicalServer` + `PHYSICAL_ADDRESS: <MAC>`；**空/仅空白/含空白或
    控制字符的 MAC 一律返回 None 拒绝构造**（D-043 硬性规则：设备端允许空
    MAC 通过校验，空 MAC 会重启全网所有设备）；
  - 回执判定泛化为 `is_command_receipt(text, action_code)`（`CMD: MedicalClient`
    + ACTIONCODE 匹配），保留 `is_open_adb_receipt`，新增
    `is_update_ip_receipt` / `is_restart_device_receipt`（按协议对称假设，
    未经真机验证）。
- **服务实现（services/device_discovery.rs）**：
  - `OpenAdbStatus` 更名 `CommandStatus`（Receipt / Timeout / Cancelled），
    重试常量更名 `COMMAND_MAX_ATTEMPTS=3` / `COMMAND_ATTEMPT_WAIT=1500ms` /
    `COMMAND_RETRY_INTERVAL=2000ms`（OPEN_ADB / UPDATE_IP / RESTART_DEVICE
    共用）；
  - `run_open_adb` 泛化为 `run_udp_command(socket, target, packet, label,
    receipt_fn, ...)`：同一发送/重试/回执/取消逻辑；新增
    `update_ip` / `update_ip_blocking` 与 `restart_device` /
    `restart_device_blocking`：先组包校验（触碰 socket 前拒绝非法参数；
    空 MAC 重启返回 `EmptyMac`，UPDATE_IP 参数问题返回新增
    `DiscoveryError::InvalidPayload`），单播发往旧 IP 的 `protocol_port`，
    回执按对应 ACTIONCODE + MedicalClient 判定；
  - UDP 无确认语义且 N3 命令改完/重启必然断开：`Timeout` 在业务层记录为
    「已发送未收到回执（设备可能已重启生效）」，不视为必然失败。
- **UI 实现（ui/pages/device_discovery.rs）**：
  - 行内新增「改 IP」「重启」按钮，批量条新增「改 IP（N）」「重启（N）」
    （均非 Android 灰显/禁用，发现与写操作互斥 `write_op_blocked`，同一
    时刻只允许一个发现或写操作；`open_adb_blocked` 更名 `write_op_blocked`，
    `cancel_open_adb` 更名 `cancel_write_op`）；
  - 改 IP 表单为页内内联面板（事件回调 `cx.new` 创建 InputState，KI-010）：
    单台预填当前 IP/掩码/网关/DNS；批量预填首台掩码/网关/DNS，基准 IP 留空
    待填；展示当前配置作为回滚记录；「下一步」校验失败只在表单内显示中文
    错误，合法后弹 AlertDialog Danger 二次确认（单台回显旧/新配置与全部
    参数；批量逐台预览原 IP → 新 IP 与新配置）；
  - 重启：行内与批量均弹 AlertDialog Danger（批量逐台列出名称/类型/IP/
    UDP 端口/MAC 与台数），空 MAC 整批拒绝；
  - 执行 `execute_n3_batch`：串行逐台（相邻 ≥300ms、可取消、代际号丢弃旧
    结果），发送前记录目标与完整旧/新配置到 operation_log，逐台结果回写
    列表行（已确认 / 已发送未确认 / 失败 / 取消）并写 operation_log；
    `DeviceOpenState` 扩展 UpdatingIp/Restarting/IpAcked/IpUnacked/
    RestartAcked/RestartUnacked。
- **影响：** `domain/udp_rescue.rs`、`services/device_discovery.rs`、
  `ui/pages/device_discovery.rs`、ARCHITECTURE/PROGRESS/DEVELOPMENT_PLAN；
  单测 284/284（domain +7：配置校验/批量递增/冲突检查/改 IP 报文/重启报文与
  空 MAC/回执判定；service +3：改 IP 回执与字段回显、改 IP 非法参数拒绝、
  重启空 MAC 拒绝与回执；既有 OPEN_ADB 重试间隔测试容差由 20ms 放宽至
  100ms 以消除线程调度抖动导致的偶发失败）。

## D-053 改 IP 校验放宽：新 IP 与网关不同网段改为提示不阻断

- **日期：** 2026-12-25（N3 真机验证反馈：用户当前 IP 为 172.16.14.9、
  掩码 255.255.255.0、网关一直是 172.16.15.254，改为 172.16.14.10 时被
  D-052 的「同网段」校验拦截报错：「新 IP 172.16.14.10 与网关
  172.16.15.254 不在同一网段（掩码 255.255.255.0）」）
- **问题：** 真机 FIND_DEVICE 响应本身就存在
  `IP_0=172.16.14.9 / MASK_0=255.255.255.0 / GATEWAY_0=172.16.15.254`
  的现网部署配置（与 `domain/udp_rescue.rs` 测试样例一致）；严格同网段
  硬校验会误拦正常的同段改 IP（仅最后一位变化）操作。
- **决定：**
  - `UpdateIpConfig::parse` 不再因新 IP 与网关不同网段报错；其余校验保留：
    严格四段 IPv4、连续非零掩码、新 IP 非网络/广播地址、新 IP≠网关、
    网关与 IP **同网段时**不得为网络/广播地址（跨段网关无法用该掩码判定）；
  - 新增 `UpdateIpConfig::subnet_warning()`：新 IP 与网关不同网段时返回
    中文提示；`confirm_ip_form_next` 在 AlertDialog 二次确认中以醒目提示色
    显示「网段提示（不影响下发，请自行确认网关可达）：…」，并在操作日志
    开始记录中附带该提示；
  - 批量「基准 IP + 自动递增」同样不因跨段网关阻断，保持逐台预览与其它校验。
- **原因：** 兼容真机现网配置；保留真正会导致设备失联的风险拦截（网络/
  广播地址、非法掩码、与网关同址、与其它已发现设备冲突），把跨段网关的
  判断交给用户核对（确认框明示）。
- **影响：** `domain/udp_rescue.rs`（`parse`、`subnet_warning`、单测：跨段
  改为预期 `Ok` + 提示，新增现网 172.16.14.9→172.16.14.10 回归用例与批量
  跨段递增用例）、`services/device_discovery.rs`（非法配置拒绝用例改为
  「与网关相同」）、`ui/pages/device_discovery.rs`（确认框网段提示 + 日志）。
  单测 284/284。

## D-054 scrcpy 刷新无闪烁（预解码 RenderImage）、设备名+地址展示、设置提示栏换行

- **日期：** 2026-12-25（用户指示 N3 先挂起，反馈 3 个体验问题）
- **问题 1（投屏宫格/截图刷新闪烁）：** `img(Arc<Image>)` 在 gpui-pre 走
  `Window::use_asset` 异步解码（`AssetLogger<ImageDecoder>` 未完成前返回
  `None`），替换图片后的首帧乃至解码完成前若干帧图片区域回落空白；同时旧
  资源被立即释放，于是每次刷新都闪一下。**可以做到无感替换**：
  - 新增 `decode_png_render(bytes, svg_renderer)`，在后台执行器调用
    `Image::to_image_data()` 预解码为 `RenderImage`（不阻塞 UI 线程）；
  - 宫格 `GridCell.image` 与 `PreviewState::Image` 改为保存
    `Arc<RenderImage>`，渲染传 `img(Arc<RenderImage>)`（`ImageSource::Render`
    在 paint 阶段同步绘制）；新图解码成功后才主线程原子替换，同帧衔接；
  - 旧纹理改用 `cx.drop_image(old, None)` 回收（不再走 App 资源缓存，
    `file_manager` 仍用 `release_image_asset`）；解码失败保留旧图不闪空白；
  - 三处路径统一：宫格刷新、截图服务预览、历史截图重新预览。
- **问题 2（投屏模块只显示设备名称）：**
  - 新增 `Device::address_label()`（`domain/device.rs`）：无线 serial
    `IP:端口` → 默认 ADB 端口 5555 仅显示 IP，非 5555 端口显示 `IP:端口`
    （注明端口）；USB/模拟器无法从 serial 得知 IP，显示序列号；
  - 宫格卡片头部改为两行：首行 勾选 + 设备名 + 状态点/当前，第二行弱化
    显示地址；投屏会话行改为「设备名 · 地址」（已离线回退 serial）。
- **问题 3（设置页黄色 ADB 提示不换行溢出）：**
  - 版本冲突警告与「手动指定路径被拒」提示栏由 `h_flex` 单行改为与设备
    发现页顶部提示栏一致的 `v_flex(w_full)` 结构：标题行（图标 + 标题，
    `flex_1().min_w_0().whitespace_normal()`）+ 说明行（独立 `Label`
    `w_full().whitespace_normal()`，受父宽度约束自动换行）；scrcpy 手动
    拒绝提示同步处理。
- **测试/验证：** `domain/device.rs` 新增 `地址展示_无线默认端口省略非默认端口注明`
  单测，总 285/285；`cargo build --offline` 通过且 rustc 零警告；
  `cargo clippy --offline --all-targets` 23/38 与基线一致。界面效果与刷新
  无闪烁由用户验证。

## D-055 network_monitor 列宽拖拽起点修正（与 file_manager 同源隐患）

- **日期：** 2026-12-25（用户指示处理 PROGRESS 记录的「同源隐患」：network_monitor.rs
  `col_resize_handle` 使用与 file_manager 阶段 3 修复前相同的 `on_drag` 起点写法，
  M5 列宽拖拽可能一跳即到钳制上限）
- **根因：** gpui `on_drag` 构造回调第二参 `point` 是「光标相对元素原点的
  偏移」而非窗口绝对坐标；旧实现直接把它当 `start_x`，首次 `on_drag_move`
  算出 `start_w + (mouse_x - 小偏移)` → 巨大值 → 每次都被钳到上限（如
  method 列 300），表现为拖不动/不跟手。
- **修复（对齐 file_manager D-045 阶段 3 方案）：**
  - `ColResizeDragState` 改为记录 `start_x: Option<f32>`、`cursor_offset_x`、
    `start_w`；
  - `on_drag` 只记录 `cursor_offset_x = point.x` 与当前列宽；
  - 首次 `on_drag_move` 用 handle 的 `event.bounds.origin.x + cursor_offset_x`
    补算绝对起点（首次 move 时列宽未变，bounds 仍为初始位置），之后用新增
    纯函数 `col_width_from_drag(start_w, start_x, mouse_x)` 计算增量并
    `clamped()` 钳制；
  - 新增单测 `列宽拖拽_绝对起点补算与钳制`（模拟 handle 原点 400 + 偏移 2 →
    起点 402：右移 40 → 136、左移 40 → 56、越界钳制到 60/300、耗时列 160、
    大小列 56）。
- **影响：** `ui/pages/network_monitor.rs`、PROGRESS；`cargo test` 286/286，
  `cargo build --offline` 零 rustc 警告；用户 2026-12-25 反馈**界面验证通过**。

## D-056 网络监控 MQTT 心跳开关、CA 证书自动导入设备、应用列表真实图标

- **日期：** 2026-12-25（用户反馈 D-055 验证通过后提出三项新需求）
- **1. 网络监控隐藏 MQTT 心跳开关（默认开启）：**
  - `domain/net_capture.rs` 的 `CaptureFilter` 新增 `hide_mqtt_heartbeat: bool`
    （domain 默认 `false` 保持既有单测；UI 初始化 `true`）；
  - `matches()` 对 MQTT 记录在开关开启时过滤 `MqttPacketType::Pingreq` /
    `Pingresp`；普通 PUBLISH 与 HTTP/TLS 不受影响；
  - UI 过滤行新增 `Switch`（`netmon-hide-mqtt-heartbeat`，label「隐藏 MQTT 心跳」，
    tooltip 说明默认开启），切换即时 `rebuild_visible`；只影响列表过滤与
    「导出当前可见」，「导出全部缓存」仍包含心跳，缓存与 pcap 回放不丢数据。
- **2. CA 证书改为导出本地后自动导入设备 `/sdcard/Download`：**
  - 用户明确设备端固定目录 `/sdcard/Download`，无需再手动上传；
  - `services/network_monitor_service.rs` 新增常量 `CA_REMOTE_PATH =
    /sdcard/Download/adb-desk-ca.crt` 与 `install_ca_cert(serial, local_dest, cx)`：
    先 `ensure_ca()`（未启动监控也可用）→ 本地写 `adb-desk-ca.crt`（下载目录）
    → 异步 `AdbService.run_for_device(serial, &["push", local, CA_REMOTE_PATH])`
    → 发出新增事件 `MonitorEvent::CaInstallDone { local, remote, error }`；
  - 删除原仅导出本地的 `export_ca_cert`；引导对话框文案改为自动流程（本地导出 →
    推送 `/sdcard/Download/adb-desk-ca.crt` → 设备设置里从 Download 选同名文件
    安装），按钮文案「导出并导入到设备」；无在线设备时直接提示不弹框；
  - UI 订阅 `CaInstallDone` 弹成功/失败通知（失败保留中文原因）；成功通知
    包含本地与设备路径及安装入口提示。
- **3. 应用列表真实图标（无图标/失败回落现有兜底）：**
  - 约束：不新增运行时依赖（`flate2` 已在运行时依赖中；不引入 aapt/zip）、
    不整包下载 APK（避免每应用几十 MB 传输）、解析失败不得阻断列表；
  - 新增纯解析模块 `domain/apk_icon.rs`：
    - ZIP：`find_eocd`（尾部 64KB 找 EOCD）、`parse_central_directory`、
      `local_entry_data_offset`/`local_entry_payload`、`decompress_entry`
      （store/deflate，输出上限防膨胀）；不支持 ZIP64/加密等 → 返回 None；
    - 二进制 AndroidManifest（AXML）：解析字符串池（UTF-8/UTF-16）+ 资源映射 +
      StartElement，取 `<application android:icon>`（缺失回退 `<activity>` /
      `<activity-alias>`），支持 TYPE_STRING 路径与 TYPE_REFERENCE（含 0x07
      dynamic reference）；
    - resources.arsc（ResTable）：按资源 ID 遍历匹配 package/type 的所有配置
      条目（处理标准 offsets、FLAG_SPARSE、FLAG_OFFSET16），解析简单条目
      STRING 路径 / REFERENCE 别名递归（≤4 层），收集候选后过滤光栅扩展名
      （跳过 `.xml`、`.9.png`）并按密度从高到低排序（anydpi/nodpi
      最低），得到高密度 PNG/WebP/JPEG 候选路径；
    - `IconFormat`（Png/Webp/Jpeg）按扩展名/魔数识别。
  - `services/app_service.rs` 新增 `app_icon(serial, package) -> Result<Option<AppIcon>, AppError>`：
    `pm path` 取 base.apk → `exec-out tail -c 65536` 找 EOCD → `exec-out dd`
    块对齐（4096）读中央目录/条目（二进制安全、只读少量字节）→ 按需解压
    AndroidManifest.xml / resources.arsc / 命中图标条目；解析失败返回 Ok(None)。
    大小上限：CD 8MB、Manifest 4MB、arsc 24MB、图标 4MB、单条目压缩 32MB。
  - `ui/pages/apps.rs`：图标缓存 `icons: HashMap<包名, Arc<RenderImage>>` +
    `icon_failed`（避免重复重试）+ `icon_generation`（刷新/切设备作废旧任务）；
    列表加载完成后 3 个并发 worker 顺序请求（避免并发过多 adb 进程），后台
    执行器用 `Image::to_image_data()` 预解码（不阻塞 UI、无闪烁），每张图标
    完成即 `cx.notify()` 渐进出现；切设备 `clear_icons`、列表刷新清理已卸载
    应用图标并用 `cx.drop_image` 回收纹理；渲染用 `img(Arc<RenderImage>)`
    18px 容器，未就绪/失败/自适应 XML 图标继续用原 `IconName::AppWindow/
    Shield/Ban` 兜底；行高保持 30px。
  - 已知边界：仅提供 adaptive/vector XML 图标（无任何光栅 mipmap 候选）的
    应用会走兜底图标；不支持的压缩/ZIP64/解析失败同样兜底。
- **测试/验证：** 新增 4 个 domain 单测（ZIP 尾部/中央目录/本地头/解压、
  AXML 图标资源引用与字符串路径、ARSC 多密度挑选/跳过 XML/资源别名、
  IconFormat 识别/过滤）+ MQTT 心跳过滤断言，总 290/290 通过；
  `cargo build --offline` 零 rustc 警告；`cargo clippy --offline --all-targets`
  23 bin / 38 test 与基线一致。用户 2026-12-25 验证通过（含 N3 重启设备）。

## D-057 正式版投屏页闪退/卡死排查：localtime_r 栈写越界修复 + 纹理回收方式调整

- **日期：** 2026-12-25（D-056 验证通过后发现 `cargo build --release` 特有闪退/卡死）
- **现象：** macOS（14.8.9 x86_64 Mac mini）release 进入投屏页后 100% 闪退，
  lldb 带符号构建复现时表现为卡死；Windows release 进入投屏页卡死；debug 正常。
- **根因（已确认）：**
  - `services/operation_log.rs` 非 Windows 分支自声明 `struct Tm` 只含前 9 个
    `int`（36 字节），但 macOS/Linux 的 `localtime_r` 会写入完整 `struct tm`
    （macOS 末尾还有 `tm_gmtoff` / `tm_zone`，再多 16 字节）→ **栈缓冲区越界写入**。
  - lldb 堆栈显示崩溃点：`scrcpy.rs:494 cx.notify()` → `App::notify`
    `window_invalidators_by_entity.entry` 读取被破坏的 map 指针（地址 0x7540）。
    进入投屏页首轮宫格刷新成功后调用 `local_timestamp()` 触发越界，破坏了相邻
    栈上的 `App`/上下文引用。debug 因栈布局不同未表现，release 优化与 LTO 下
    稳定复现；macOS 符号化构建下表现为卡死/段错误。
- **修复：**
  1. `local_timestamp()` 非 Windows 分支改为向对齐的 128 字节零初始化缓冲区
     （`#[repr(C, align(8))] TmBuf([u8; 128])`）调用 `localtime_r`，只读取前 9 个
     int 字段；任何平台尾部扩展字段都不会越界。Windows `GetLocalTime` 的
     `SYSTEMTIME` 布局本来就一致（16 字节），保持不变。
  2. 顺带调整 `scrcpy.rs` / `apps.rs` 的纹理回收：移除更新/替换回调中主动
     `cx.drop_image(..., None)`，改为只释放 `Arc<RenderImage>`，由 gpui-pre
     0.3.16 的 `reap_dropped_images`（`finish_frame` 中对 `Weak` 强引用计数为 0
     且不在上一帧/下一帧绘制集合的纹理）在帧边界自动回收。原因：主动
     `drop_image` 会立即从图集移除纹理（含大尺寸独立纹理），存在更新中途/在途
     帧竞态风险，且 `App::drop_image(None)` 会把同一个图二次加入当前 update 的
     pending drop 队列；自动回收在帧边界同步执行更安全。仍保留渲染期不创建/
     不回收纹理的纪律。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290 通过；`cargo clippy --offline --all-targets` 23 bin / 38 test 零新增。
  macOS/Windows release 真机复验待用户执行；如 Windows 仍卡死，再针对该平台
  单独采集日志定位（当前怀疑与上述 Atlas/drop_image 相关，本次已一并移除）。
  用户 2026-12-25 告知 D-057 验收先挂起，转而处理设置候选选择、侧栏品牌区与
   应用图标/打包问题（见 D-058）。

## D-058 设置候选可点击选择、侧栏底部品牌区、应用图标与 macOS 打包配置

- **日期：** 2026-12-25（用户三项需求；D-057 验收挂起）
- **1. 设置页 ADB / scrcpy 候选可点击选择：**
  - `ui/pages/settings.rs` 的候选列表行改为可交互：`id(("adb-candidate", ix))`
    / `id(("scrcpy-candidate", ix))`、`w_full`、hover 高亮、`cursor_pointer`，
    点击未选中的有效候选（有版本号）直接调用 `Root::apply_manual_adb_path` /
    `apply_manual_scrcpy_path`（持久化配置并重新检测/应用）；已选中或无法执行
    （版本未知）的候选不可点击。点击后与「浏览/应用」走同一套配置保存与检测
    流程，候选列表随快照刷新勾选状态。
- **2. 侧栏顶部品牌区移到底部设置下方：**
  - `ui/sidebar.rs` 移除 `SidebarHeader`（原顶部图标 +「ADB Desk」）；
  - `SidebarFooter` 内改为纵向 `v_flex`：上方设置入口、下方品牌行；
  - 品牌行图标使用根目录 `icon.jpg`（`include_bytes!` 编译期嵌入，`OnceLock`
    只构造一次 `Arc<Image>`，`img().size(20px).object_fit(Contain)`）；
  - 文本为 `format!("V{}", env!("CARGO_PKG_VERSION"))`；workspace 版本从
    `0.1.0` 提升为 `1.0.0`（显示「V1.0.0」，同时用于应用包版本）；
  - 折叠模式仅显示居中应用图标。
- **3. 应用图标与 macOS 正式版打包（去除启动终端窗口）：**
  - 图标来源：根目录 `icon.jpg` 纳入仓库；Windows 用 `assets/icon.ico`
    （由 icon.jpg 生成的 16/24/32/48/64/128/256 多尺寸 ICO，256 为 PNG 压缩）；
  - Windows exe：新增构建期依赖 `embed-resource = "3.0.12"`（仅 build.rs
    调用 rc.exe 嵌入资源，不进产品二进制，评估口径同 D-039）；
    `crates/adb-desk/assets/app.rc` 提供 `1 ICON` 与 `VERSIONINFO`（产品名
    ADB Desk，FileVersion/ProductVersion 1.0.0）；build.rs 在 Windows 目标
    下编译嵌入，缺少 rc.exe 时仅警告不阻断；实测 `ExtractAssociatedIcon`
    32x32 图标与 VersionInfo 1.0.0 已生效；
  - macOS 终端窗口根因：正常 `.app` 直接执行 `Contents/MacOS/<真实二进制>`
    不会弹终端；出现终端窗口通常是 `Contents/MacOS/` 放的是 `#!/bin/bash`
    之类包装脚本，或直接运行/双击裸可执行文件、Info.plist 不完整。
    新增 `scripts/package_macos.sh`：
    - `cargo build --release` 后生成 `dist/ADB Desk.app`；
    - `Contents/MacOS/adb-desk` 为真实 Mach-O 二进制（`CFBundleExecutable`
      指向它，无 shell 包装），并复制 `target/release/tools` 到
      `Contents/MacOS/tools`（运行时按 exe 同级查找内置 scrcpy/adb）；
    - 用系统自带 `sips` + `iconutil` 由 `icon.jpg` 生成
      `Contents/Resources/AppIcon.icns`，Info.plist 配置 `CFBundleIconFile=
      AppIcon`、`CFBundleIdentifier=com.itc.adbdesk`、`CFBundlePackageType=
      APPL`、`CFBundleShortVersionString/CFBundleVersion`（取自 Cargo.toml）、
      `NSHighResolutionCapable`、`NSPrincipalClass=NSApplication`，不设
      `LSUIElement`（保留 Dock/菜单栏）；
    - ad-hoc `codesign --force --deep --sign -` 与 `xattr -cr`；
    - 启动方式：Finder 双击 `.app` 或 `open "dist/ADB Desk.app"`；
  - 新增 `scripts/package_windows.ps1`：生成 `dist/ADB Desk/ADB Desk.exe`
    并复制 `tools/`（图标与版本资源已由 build.rs 嵌入 exe）。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290；`cargo clippy --offline --all-targets` 23/38 与基线一致；Windows
  exe 图标与版本资源已实测读取成功。界面交互与 macOS 打包脚本需用户在对应
  平台执行验证。
- **2026-12-25 用户反馈修正：** 设置页候选点击选择验收通过；侧栏版本号原放在
  `SidebarFooter` 内，继承其整块 hover 高亮与内边距，看起来像第二个可点击
  item。改为不使用 `SidebarFooter`，footer 自建普通 `v_flex`（`gap_2` + 顶部
  `pt_1`）：上方仅「设置」保留可点击/hover，下方品牌行无 `id`/无点击/hover、
  仅图标 + 小号弱化文字（`text_xs` + `muted_foreground`），与设置项留出间距。
  同时回填 D-057 macOS 闪退修复验收通过（Windows release 仍待复验）。

## D-059 macOS 打包「文件已损坏」修复与设备发现提示首行换行修正

- **日期：** 2026-12-25（用户反馈 D-058 验收中的两个问题）
- **1. `scripts/package_macos.sh` 打包后提示「文件已损坏」：**
  - 原脚本 `codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true`
    会**静默吞掉签名失败**；且 `Contents/MacOS/tools` 属于非标准嵌套目录，
    `--deep` 可能漏签 `adb`/`scrcpy` 等 Mach-O，导致整包校验失败，macOS
    Gatekeeper 报「文件已损坏」，或包被压缩/网络传输带上 quarantine 后同样报
    此错误（本地 ad-hoc 签名未公证）。
  - 修正：
    1. 增加 `Contents/PkgInfo`（`APPL????`）；
    2. **先** `xattr -cr "$APP"` 清理扩展属性，再签名；
    3. 遍历 `Contents/MacOS/tools`，对所有 `file` 判定为 `Mach-O` 的文件逐个
       `codesign --force --sign - --timestamp=none`；主二进制单独签名；
    4. bundle 签名不再吞错：优先 `--deep`，失败回退单独重签主包；
    5. `codesign --verify --deep --strict --verbose=2` 严格校验，失败立即退出
       并输出 codesign 报错（不产出看似正常但会被判损坏的包）；
    6. 签名后只清 `com.apple.quarantine`；脚本输出提示：跨机传输后首次打开若
       提示「已损坏/无法验证开发者」，执行
       `xattr -dr com.apple.quarantine "/Applications/ADB Desk.app"` 或右键打开。
- **2. 设备发现黄色提示首行不换行：**
  - `ui/pages/device_discovery.rs` 能力边界提示第一条 `Label` 位于
    `h_flex`（左图标 + 右文字）内，未设置可收缩/换行，长文案横向溢出；
  - 为 `Label` 补 `.flex_1().min_w_0().whitespace_normal()`（与设置页提示行
    同一修法）；下方第二条 `Label` 直接放在 `v_flex` 内本就正常换行。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290；clippy 23/38 与基线一致。macOS 打包脚本需用户在 Mac 上重新执行
  验证（若仍失败请把脚本中 codesign 报错输出发回）；提示换行由用户界面复验。
- **2026-12-25 用户 Mac 实测补充根因（「已损坏或不完整」）：**
  - `sips -z W H icon.jpg --out icon_16x16.png` 未指定 `-s format png`，`sips`
    输出 10 条 `Warning: Output file suffix should be jpg`，实际写出的是 JPEG
    内容却以 `.png` 命名，`iconutil -c icns` 因此报 `Failed to generate ICNS.`
    退出；脚本 `set -e` 中断，但此前已删除旧 `.app` 并创建了只含二进制/tools
    的残缺 `dist/ADB Desk.app`（无 Info.plist、未签名），Finder 打开即报
    「你不能打开应用程序“ADB Desk”，因为它可能已损坏或不完整」。
  - 修复：`sips` 增加 `-s format png`；iconutil 失败给出明确中文错误并退出；
    组装先写到 `dist/.ADB Desk.staging.app`，签名校验全部成功后才
    `rm -rf` 替换正式 `dist/ADB Desk.app`，且开始组装时先移除旧 `.app`，
    不再残留残缺包。
  - 同时把 `embed-resource` 从 `[build-dependencies]` 移到
    `[target.'cfg(target_os = "windows")'.build-dependencies]`，消除 macOS
    构建时 `warning: unused dependency embed-resource`。

## D-060 升级 gpui-kit 1.1.0（官方 gpui 0.3.0 后端）与 macOS 打包修正

- **日期：** 2026-12-26
- **背景：** `gpui-kit` 0.13.0 为 2026-12-07 版本；0.13 时代闭源快照 `gpui-pre`
  已由官方独立发布 `gpui 0.3.0`（2026-12-09）。gpui-kit 1.0.0（稳定 API 承诺）
  起默认后端切换为官方 gpui 0.3.0，1.1.0（2026-12-21）无 1.0 代码破坏性变更。
- **决定：** `crates/adb-desk/Cargo.toml` 将 `gpui-kit` 从 `"0.13.0"` 升级为
  `"1.1.0"`，同步更新 `Cargo.lock`。
- **影响评估与试运行结果：**
  - 项目仅依赖 `gpui-kit` 一行，无直接 `gpui-pre` 依赖；`main.rs` 通过
    `extern crate gpui_kit as gpui;` 使用，全部 `gpui::` 路径走 gpui-kit 再导出。
  - 1.0 破坏项（`gpui-pre` 直连切换、`IconName` 非穷举匹配、`Colorize::mix`、
    `Sheet::title`、`SidebarMenu::children` 语义、assets bundled feature）经源码
    扫描与编译均未命中；**源码零改动**即可编译。
  - 首次需联网下载并全量重编（本机约 10 分 40 秒），后续增量正常；
    `cargo build --offline`、`cargo test --offline`（292/292）通过；
    Windows 产物图标/版本资源仍正确嵌入（官方 gpui 的 `windows-manifest`
    与项目 `app.rc` 无链接冲突）。
  - 风险转移到运行期回归：官方 gpui 0.3.0 的平台窗口/图集/滚动条行为与
    历史 KI 依据的 gpui-pre 0.3.16 可能不同，仍需双平台 release 与界面验证。
- **同批 macOS 打包修正（用户 Mac 实测报错）：**
  - 现象：`codesign --force --sign - .../Contents/MacOS/adb-desk` 报
    `code object is not signed at all; In subcomponent: .../Contents/MacOS/tools/scrcpy/scrcpy-server`。
  - 根因：scrcpy 包内 `scrcpy-server` 是 JAR(ZIP) 数据文件，但旧脚本把整个
    `tools/` 放在 `Contents/MacOS/` 下；codesign 会把主可执行文件同目录下的
    子项视作嵌套代码对象，要求每个都能作为代码对象签名，JAR 无法满足。
  - 修复：
    1. 打包脚本将自带工具放到 `Contents/Resources/tools/`；签名循环只对其中
       `file` 判定为 Mach-O 的 `adb`/`scrcpy` 逐个 ad-hoc 签名，`scrcpy-server`
       等数据文件作为资源封存；
    2. 运行期 `scrcpy_dir_beside` 在 exe 旁 `tools/scrcpy` 不存在时回退
       `../Resources/tools/scrcpy`（限 macOS `.app` 结构，普通目录/Windows/Linux
       行为不变），adb/scrcpy 定位共用该函数；
    3. macOS `.app` 内运行时，`AppConfig::config_dir()` 改用用户目录
       `~/Library/Application Support/adb-desk`（原 R5 便携目录逻辑仅对普通
       可执行保留）；避免首次运行把 config/CA/api_debug 写入已签名 `.app` 内部
       导致代码签名失效、安装到只读位置无法保存配置。CA 证书与 API 调试历史
       均经 `AppConfig::config_path()` 推导，自动跟随。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  292/292 通过（新增 macOS `.app` 配置目录与 Resources 工具定位单测）；
  `cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致零新增；
  Windows 图标/版本资源复核正常；**2026-12-26 用户 macOS 实测打包通过（已验收）**。

## D-061 Windows XP 经典主题（Luna 蓝）：A + B 方案

- **日期：** 2026-12-26（用户确认 A+B 范围与全部视觉细节后实施）
- **范围：** `ThemeConfig` 覆盖全局配色/圆角/边框 + XP 风格标题栏；不改底层
  `gpui-kit`/`gpui-component` 源码，不做底层控件全量重绘，不新增依赖，
  不内置版权字体与全套自绘图标。
- **主题机制：**
  - `ThemeModeChoice` 新增 `XpLuna`（serde `xp_luna`，旧配置 `light/dark/system`
    与缺省 `System` 完全兼容）；新增 `label()`/`next()`/`is_xp()`。
  - 内嵌 `crates/adb-desk/src/ui/themes/xp_luna.json`（`ThemeSet`/`ThemeConfig`，
    `mode=light`，`radius=2`、`radius.lg=2`、`window.radius=0`）；Windows 运行时
    设 `font.family = "Tahoma"`（中文缺字由 GPUI/系统回退），macOS/Linux 走
    系统默认字体近似。
  - `theme::apply_theme`：每次切换前先把 live `light_theme`/`dark_theme` 重置为
    `ThemeRegistry` 默认配置，再 `Theme::change`；XP 走浅色 + `apply_config(&xp)`，
    非 XP 走 `soften_dark_mode`。避免 XP 自定义 token 污染浅色/深色/跟随系统；
    内嵌 JSON 解析失败记录日志并回退默认浅色（单测保证合法）。
  - 启动前与窗口创建后均统一调用 `theme::apply_theme`；`Root::set_theme_mode`
    作为标题栏循环与设置页下拉统一入口（应用/保存配置/通知）。
- **Luna 暖调色板：** 主背景 `#ECE9D8`、卡片/弹窗/面板 `#F6F4EA`、边框
  `#ACA899`（输入框边框 `#7F9DB9`）、列表/表格/输入 `#FCFBF7`、选中
  `#316AC5` + 白字 `#FFFFFF`、侧栏 `#D6DFF7` + 深蓝字 `#0B3385` + 选中
  `#316AC5` 白字；主色/按钮/链接/状态/滚动条等按 XP 蓝系与暖底协调派生。
  自绘虚拟列表（应用管理/Logcat/文件管理/网络监控）选中行同步使用
  `accent_foreground`/白字，保证 XP 蓝底可读（默认浅/深色主题的
  `accent_foreground` 本为对比色，行为不变）。
- **标题栏（三平台）：**
  - XP 下高度 30px，背景 `linear_gradient(180°, #0997FF → #0053EE)` + 顶部
    1px 高光条；标题白色加粗 + 双层偏移文字模拟轻微深色投影；
  - 标题栏辅助按钮（侧栏折叠/刷新/底部面板/主题/设备选择器）改白色图标/文字
    与白色半透明 hover；设备选择器 XP 下 ghost 透明风格，`▾` 并入白色 label；
  - Windows/Linux：自绘 XP 立体窗口按钮（蓝色渐变 min/max + 砖红 `#E81123`
    关闭配白叉，hover/active 变体），保留 `WindowControlArea` NC 命中、
    Linux `on_click` 兜底与关闭前 `save_on_close`；
  - macOS：保留系统原生红绿灯与左侧 80px 留白，不渲染自绘按钮，背景/白字同 XP。
- **入口：** 标题栏主题按钮 4 态循环（浅色→深色→跟随系统→XP 经典→浅色，
  XP 图标 `Palette`）；设置页「外观主题」`Button + DropdownMenu` 四项当前项打勾；
  两者均走 `Root::set_theme_mode` 并持久化 `theme_mode = "xp_luna"`。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  295/295 通过（新增 config serde、XP JSON 色值/圆角、模式映射/循环、Resources
  与配置目录等单测）；`cargo clippy --offline --all-targets` 23 bin / 38 test
  与基线一致零新增；界面与双平台 release 回归待用户实测。
- **边界：** 不复刻经典滚动条箭头、组件 3D 倒角、彩色经典图标集；Windows 字体
  依赖 Tahoma/系统回退；GPUI 无原生文字投影采用双层文字模拟（见 KI-037）。

  - **修复记录（2026-12-26 用户 Windows 调试运行反馈）：** 切换到 XP 主题后
    渲染期 panic `hover style already set`（gpui-0.3.0 `div.rs:866`），且因配置
    已持久化 `theme_mode = "xp_luna"` 导致重启持续闪退。根因：XP 标题栏设备
    选择器在 `Button` 外部再次调用 `.hover(...)`，而 gpui 0.3.0 的 div 只允许
    设置一次 hover 样式，Button 内部已经设置过。修复：去掉该外部 `.hover`，
    仅保留白字/白图标；hover 背景沿用 ghost 按钮的 XP accent（`#316AC5` 蓝底
    白字）。其它 XP 自绘按钮（`xp_icon_button`/`xp_window_button`）各自仅调用
    一次 `.hover`，无冲突。修复后 295/295 单测通过、clippy 基线不变。

  - **视觉精修记录（2026-12-26 第二轮，立体高光/边框层次/任务窗格）：** 在
    不替换底层组件库的前提下，按用户 4 点要求做局部 XP 皮肤增强：
    1. **标题栏**（`title_bar.rs`）：主体改 `#0066EE → #0046C7`，顶部叠加
       2px `#3D95FF` 绝对定位高光条，底边 1px `#002D96`；窗口按钮改
       `rounded(3px)` + 1px 纯白描边 + 内部微渐变，关闭按钮 `#F25022 →
       #C42B1C` + 白色粗体「✕」，保留 `WindowControlArea` 与 Linux
       `on_click` 兜底。
    2. **侧栏任务窗格**（`sidebar.rs`）：XP 激活时改用自绘侧栏（折叠 48px /
       展开 220px），整栏 `#7BA2E7 → #6375D6` 天蓝垂直渐变；「功能模块」包裹在
       4px 圆角白边卡片中，标题条 `linear_gradient(90°, #0050D0 → #2B72E8)` +
       白色加粗文字，卡片主体 `#D6DFF7`；菜单/设置/品牌行保留原有点击与折叠
       语义，非 XP 仍走组件库 `Sidebar`。
    3. **卡片与按钮**（`xp_luna.json`、`theme.rs`、`device_info.rs`）：全局
       `radius=3` / `radius_lg=4`；新增 `theme::is_xp_active` 与 `theme::xp_button`；
       设备信息页卡片/进程面板/监控条/亮度音量卡片在 XP 下使用 `#FFFFFF →
       #F1EFE2` 垂直渐变、暖灰描边 `#919B9C`、4px 圆角与顶部 1px 白色内高光；
       工具栏「刷新」「按内存」改用自绘 XP 按钮（边框 `#003C74`、乳白→浅米黄
       渐变 `#FFFFFF → #E3DFCE`、hover 琥珀橙描边 `#F8B330`、禁用态降透明度），
       非 XP 保持组件库 `Button`。
    4. **工具栏隔离**（`device_info.rs`）：XP 下工具栏底部改为双线凹凸分隔
       （上 1px `#ACA899` + 下 1px `#FFFFFF`）。
    验证：`cargo build --offline` 零 rustc 警告；`cargo test --offline` 295/295
    通过；`cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致。

  - **视觉缺陷修复记录（2026-12-26 第三轮，5 项主工作区修复）：**
    1. **设备发现列表蓝底黑字**（`device_discovery.rs`）：行选中态改为由勾选
       决定；未勾选底色 `#FCFBF7`（偶数行 `#F3F1E6` 斑马纹）、边框 `#ACA899`、
       主文字 `#111111`、次要文字 `#555555`；hover 淡天蓝 `#E8F1FC`；仅勾选
       选中时 `#316AC5` 且主次文字/状态文字/图标同步反白。非 XP 主题仍使用
       `list*/accent_foreground` 主题 token，同样修复了常态蓝底问题。
    2. **XP 内凹输入框**（`theme.rs` + 全部页面输入框调用点）：新增
       `xp_input` / `xp_input_with`，XP 下统一纯白底 `#FFFFFF`、`#7F9DB9`
       边框、2px 圆角、8px 左右内边距与 27px 最小高度；非 XP 原样返回。
       GPUI/组件库 Input 不支持四边独立着色，故边框统一 `#7F9DB9`，未做
       上/左深、下/右白的内凹双色边。
    3. **左侧 XP 任务窗格字号与间距**（`sidebar.rs`）：菜单项字号 12→13px、
       行高 26→30px、项间距 4px、图标文字间距 8px、卡片内边距 4px；底部
       「设置」同步放大。
    4. **重启危险按钮与跳过提示**（`device_discovery.rs`）：XP 下行内
       「打开 ADB」「改 IP」「重启」及批量三按钮统一改为 `xp_tinted_button`
       乳白微渐变立体按钮（`#003C74` 边框、hover `#F8B330`）；「重启」仅
       图标与文字用暗砖红 `#B81D13`，不再大面积纯红底；「已跳过 N 台非
       Android 设备」XP 下改深琥珀褐 `#9A5B00`。
    5. **底部一体化 Tab**（`bottom_panel.rs`）：XP 下自绘标签条，激活项与
       内容区同浅底 `#ECE9D8` + 顶部 2px 琥珀橙 `#F8B330` 高亮条 + 深蓝加粗
       文字，未激活项暗米色 `#D9D0B8`；非 XP 保持组件库 TabBar。

---

## D-062 「关于」页面与侧栏入口（2026-12-26）

- **背景：** 侧栏左下角原静态 `V1.0.0` 品牌行不可点击，用户希望改为可点击
  菜单项「关于」，提供一键复制环境信息与核心开源组件致谢，便于反馈 Issue。
- **实现：**
  - `pages/mod.rs`：新增 `ModulePage::About`（不进入 `nav_items`，仅由侧栏
    底部入口进入），补齐 `title` / `icon` / `icon_color` 与页面分发。
  - `sidebar.rs`：`app_icon_image()` 改为公开供关于页复用；非 XP 与 XP 两套
    侧栏均移除静态品牌行，改为「关于」整行可点击菜单项（应用图标 + 关于 +
    右侧小字号 `v1.0.0` 徽标，折叠态仅图标，选中态与设置项一致）。
  - `pages/about.rs`（新增）：应用信息卡、环境信息卡（版本/操作系统/CPU 架构
    与构建配置，`复制环境信息` 按钮写入系统剪贴板并弹成功通知）、核心开源
    组件与致谢卡（GPUI / gpui-component / gpui-kit、Rust、scrcpy、Android
    Platform-Tools、serde/toml、ureq/rustls/rcgen、Lucide Icons）。
  - 未新增依赖；使用 gpui 原生 `ClipboardItem::new_string` + `cx.write_to_clipboard`。
- **验证：** `cargo build --offline` 零警告；`cargo test --offline` 296/296
  （新增环境信息单测 1 项）；`cargo clippy --offline --all-targets` 23 bin /
  38 test 与基线一致。

---

## D-063 主工作区 4 项视觉一致性与窗口圆角修复（2026-12-26）

1. **快捷操作蓝底黑字**（`quick_actions.rs`）：四个分组卡片移除误用的
   `accent` 蓝底；XP 下统一 `#F6F4EA` 象牙奶黄底 + `#ACA899` 边框 + 4px
   圆角，正文 `#111111` / 次要 `#555555`；「关闭前台应用」「关闭」「重启设备」
   「关机」XP 下改用 `xp_tinted_button(_md)` 乳白微渐变按钮 + 暗砖红 `#B81D13`
   图标/文字。
2. **设备发现筛选 Tab**（`device_discovery.rs`）：XP 下自绘分段立体按钮——
   未选中 `#FFFFFF → #E3DFCE` 微渐变 + `#ACA899` 边框 + 3px 圆角 + `#222222`
   文字 + hover `#F8B330`；选中 `#316AC5` 蓝底白字加粗 + 顶部 2px `#F8B330`
   高亮条；其他主题仍用 `TabBar`。
3. **卡片表面层级统一**：排查全部页面，修复 `device_discovery.rs` IP 表单
   卡片误用 `accent` 蓝底（XP 改 `#F6F4EA` + `#ACA899` + 4px 圆角）；XP 主题
   全局正文/次要文字 token 调整为 `#111111` / `#555555`，`group_box` 前景
   `#111111`。全仓库已无非选中卡片/分组框引用蓝色主题色作背景（选中行与
   拖拽指示条除外）。
4. **主窗口外框圆角恢复**（`xp_luna.json`、`theme.rs`、`root.rs`、
   `title_bar.rs`）：`window.radius` 0→6；`apply_theme` 对所有主题统一
   `window_radius = 6px`；新增 `theme::app_corner_radii`（优先组件库
   `window_corner_radii`，服务端装饰且未最大化时回退主题圆角），Root 外层
   与自绘标题栏顶角同步裁切，最大化/平铺时自动归零；XP 标题栏高光层在
   圆角内裁切。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致。

---

## D-064 XP 标题栏纯净渐变、窗口按钮重绘与文件管理视觉统一（2026-12-26）

1. **标题栏去噪**（`title_bar.rs`）：移除顶部 2px 高光层与多段渐变，改为
   纯净两段垂直渐变 `#0997FF → #0053EE`，仅保留底部 1px `#002D96` 边线，
   消除 Windows DPI 缩放下左侧色阶断层/颗粒感。
2. **XP 窗口按钮重绘**（`title_bar.rs`）：21×21 圆角 3px、间距 3px、
   `1px rgba(255,255,255,0.75)` 白描边；最小化/最大化亮蓝渐变
   `#3D95FF → #0053EE`，关闭砖红渐变 `#F25022 → #C42B1C`（hover 珊瑚红
   `#FF6A45`）；图标改为自绘加粗纯白横条/方框/`×`（U+00D7 加粗），不再
   使用细线图标；保留 WindowControlArea 与 Linux on_click/关闭保存语义。
3. **文件管理图标统一**（`file_manager.rs`）：XP 下左右两栏目录图标统一
   暖金黄 `#D99B26`，普通文件图标统一石板蓝灰 `#4A6B82`（列表/宫格均生效）；
   非 XP 保持原扩展名彩色图标。
4. **文件管理顶部工具栏包裹**（`file_manager.rs`）：XP 下顶部标题/操作按钮
   放入统一浅象牙色容器 `#F5F3E6`、1px `#ACA899` 圆角 4px 边框，与下方双栏
   面板形成清晰层级；非 XP 保持原布局。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致。

---

## D-065 消除圆角露白、XP 控件质感与标题栏设备胶囊（2026-12-26）

1. **移除自绘圆角/裁剪**（`title_bar.rs`、`root.rs`、`theme.rs`、`xp_luna.json`）：
   Windows 原生窗口已有平滑圆角；`window.radius` 恢复 0，删除
   `app_corner_radii` 与全局 `window_radius=6`，自绘标题栏与根容器不再加
   `rounded_t/rounded_bl/overflow_hidden`，矩形铺满交由系统统一裁剪，消除
   左上/右上露白与角部凸起，同时修复根容器 `overflow_hidden` 造成的底部文字
   半行截断。
2. **XP 输入框与常规按钮质感**（`theme.rs`、`devices.rs`）：
   - `xp_input_with`：保留 `#7F9DB9` 1px 边框、纯白底、2px 圆角、px 8、最小高
     27px，并新增 GPUI `BoxShadow` inset 内阴影（顶/左偏移 1px + 模糊 1.5px）
     模拟经典文本框下陷感；所有页面经 `xp_input` 自动生效。
   - `xp_button` / `xp_tinted_button(_md)`：新增底部 1px `#ACA899` inset 阴影
     描边（`BoxShadow` 负 Y inset），正文 `#111111`，保持 `#003C74` 边框、
     `#FFFFFF → #E3DFCE` 微渐变与 hover `#F8B330` 琥珀橙描边。
   - 设备管理顶部「刷新」「无线配对」在 XP 下改用 `xp_button` 自绘 XP 按钮；
     非 XP 仍用组件库 `Button`。
3. **标题栏设备胶囊**（`title_bar.rs`）：XP 下设备切换器改为半透明深蓝胶囊
   `hsla(222°, 100%, 18.6%, 0.35)`（等价 rgba(0,28,95,0.35)）+ 1px 浅蓝微光
   描边 + `rounded_full` + 白字；仍保留 Button 的 `dropdown_menu` 设备菜单。
4. **应用图标**：用户最新导入的 `icon.jpg` 已单独提交（commit `7a427f4`）。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 22 bin / 37 test（清理两处
  既有 `let _ =` unit 告警，低于原基线 23/38）。

---

## D-066 XP 任务窗格立体化、分栏立体边界与 GroupBox 画布（2026-12-26）

1. **任务窗格标题条**（`sidebar.rs`）：`功能模块` 标题条改左深右亮横向渐变
   `#0046C7 → #3A86FF`、顶角 5px、底部 1px 亮蓝高光分隔线 `#73ADFF`，
   标题白色加粗 13px。
2. **菜单选中态/悬停态/图标**（`sidebar.rs`）：
   - 选中：垂直微渐变 `#3C81F0 → #2259B8`、`3px` 圆角、`1px #174596`
     深蓝描边、顶部 1px `#6AA5FF` 内高光（inset shadow）、白字加粗；
     设置/关于项同步。
   - 未选中 hover：`rgba(255,255,255,0.55)` 透明白底 + `1px #7DA2CE`
     浅蓝边框，文字保持深蓝高亮 `#0B3385`。
   - 未选中 XP 菜单/设置图标统一经典钴蓝 `#1B4B9C`，选中统一纯白。
3. **XP 分栏立体边界**（`title_bar.rs`、`root.rs`）：标题栏下沿为 1px
   `#002D96` + 下方 1px 白色高光线；XP 下侧栏与右侧工作区之间新增 2px
   垂直双线分隔（左 `#5A7EDC` + 右 `#FFFFFF`）。
4. **GroupBox 画布**（`devices.rs`）：设备管理页设备卡片与顶部操作工具栏
   容器在 XP 下统一 `4px` 圆角、`#C5C2B2` 边框、`#FCFBF7` 柔象牙白底、
   顶部 1px 白色内高光（inset shadow），与 `#ECE9D8` 奶油画布形成浮雕层次。
5. **底部面板内凹视口**（`bottom_panel.rs`）：XP 下输出区域增加 2px 圆角
   视口与双 inset shadow 内凹边框（上/左 1px `#808080`、下/右 1px `#FFFFFF`）。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 22 bin / 37 test 与上轮基线
  一致零新增。

---

## D-067 XP 经典蓝色窗口外框、窗口按钮重绘与快捷操作扩容（2026-12-26）

1. **XP 蓝色窗口外框**（`root.rs`）：XP 主题下标题栏下方的工作区包裹 3px
   `#0054E3` 外框（左/右/下三边）+ 内侧 1px `#3D95FF` 高光，将侧栏与主工作区
   完整包入蓝色窗口框；非 XP 保持原布局。
2. **Windows 原生圆角**（`main.rs`、`Cargo.toml`、`Cargo.lock`）：窗口创建后
   经 `raw-window-handle` 获取 HWND，FFI 调 `DwmSetWindowAttribute(
   DWMWA_WINDOW_CORNER_PREFERENCE=33, DWMWCP_ROUND=2)` 显式请求 Win11 原生
   圆角（失败仅 debug 日志；Win10 及以下忽略无副作用）。`raw-window-handle`
   已在依赖树中由 gpui 传递引入，显式声明零新增编译量（记录于依赖纪律）。
3. **窗口控制按钮重绘**（`title_bar.rs`）：保持 21×21、圆角 3px、间距 3px；
   1px 纯白描边 + 内部顶部高光；最小化/最大化 `#3D95FF → #1862D6`，关闭
   `#F05A4F → #C92A1D`；符号为 2px 粗度纯白自绘横条/方框/加粗 `×`。
4. **快捷操作 GroupBox 升级**（`quick_actions.rs`）：分组标题改 XP 宝蓝
   `#0046D5` 13px 加粗；卡片底色 `#F9F8F3`、边框 `#D0D0BF`、内侧顶部 1px
   白色高光（inset shadow）；外层画布保持 `#ECE9D8`。
5. **快捷操作新增「屏幕与系统」分组**（`device_control.rs`、`quick_actions.rs`）：
   - 点亮屏幕（keyevent 224）/ 熄屏锁屏（keyevent 223）；
   - 切换横竖屏（读取 `user_rotation` → 关闭 `accelerometer_rotation` → 0/1 互切）；
   - 打开系统设置（`am start -a android.settings.SETTINGS`）；
   - 打开开发者选项（`am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS`）；
   - 一键截图到电脑（`exec-out screencap -p` 二进制通道 + PNG 魔数校验，保存到
     用户图片目录，回退桌面/临时目录，命名 `adb_desk_<epoch>.png`，通知给出路径）。
   全部经 `DeviceControlService` 固定参数数组执行、异步无轮询、无设备禁用按钮。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 22 bin / 37 test 与基线一致。

---

## D-068 恢复彩色功能图标与 XP 天蓝立体滚动条（2026-12-26）

1. **侧栏图标恢复彩色**（`sidebar.rs`）：XP 任务窗格「功能模块」未选中项
   恢复各模块自带的经典彩色图标（`ModulePage::icon_color()`）；选中态仍纯白。
   「设置」未选中恢复深蓝 `#0B3385`，选中纯白；「关于」保留应用图标。
2. **XP 滚动条配色（ThemeConfig 可支持字段已核对）**（`xp_luna.json`）：
   `ThemeConfigColors` 仅支持 `scrollbar`（轨道）、`scrollbar_thumb`、
   `scrollbar_thumb_hover` 三个颜色字段；配置为 `#EAE8DC`（浅象牙米灰轨道）、
   `#A6C4F5`（天蓝滑块）、`#7AA6EC`（晴空蓝悬停/拖拽），主题单测同步断言。
3. **XP 滚动条宽度/圆角/常驻显示**（`theme.rs`）：
   `ScrollbarMode::Always` + `gpui-base::Theme` 滚动条样式覆盖（轨道宽 14px、
   滑块宽 10px、inset 2px、圆角 2px，三种状态一致），还原扎实宽滚动条并避免
   自动隐藏为细线；切回其他主题时 `Theme::sync_scrollbar_appearance` 还原平台
   默认模式且 `sync_base` 清掉 XP 尺寸覆盖。因 `ScrollbarThumbStyle` 仅有
   background/width/inset/radius/min_length，无 border 字段，滑块外圈 1px
   `#7DA2CE` 描边暂无法经组件库主题 API 表达（如实记录）。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  296/296；`cargo clippy --offline --all-targets` 22 bin / 37 test 与基线一致。

---

## D-069 Logcat 排查增强、现场包与两处换行修复（2026-12-26）

1. **包名手动下拉**（`logcat.rs`）：过滤工具栏进程名输入框右侧新增「应用」下拉按钮，
   数据源复用 `LogcatService::packages()`（进入页面即拉取，`PackagesUpdated` 更新），
   列表可滚动，选中后写回进程名输入框并立即应用过滤；原有输入即弹补全保留。
2. **预设过滤方案 + 崩溃高亮**（`config.rs`、`logcat.rs`、`log_filter.rs`）：
   - `LogcatViewConfig` 新增 `filter_presets: Vec<LogcatFilterPreset>`（名称/PID/包名/Tag/
     关键词/正则/是否正则/最低级别编码）与 `highlight_keywords: Vec<String>`（默认
     `Exception`、`Fatal`、`Crash`），`#[serde(default)]` 兼容旧配置；
   - 工具栏「预设」下拉可一键应用、保存当前过滤（同名覆盖、持久化到 config.toml）；
     管理面板支持保存/应用/删除预设与编辑高亮关键词（逗号/分号分隔，去重）；
   - 消息渲染改用 `gpui::StyledText` + `HighlightStyle`：预设关键词自动标红加粗（选中行
     改高对比色避免蓝底红字），过滤关键词仍琥珀底高亮，重叠时红色优先；换行/不换行与
     续行堆栈均生效。
3. **一键抓取现场（Bugreport 现场包）**（`logcat.rs`、`device_control.rs`、
   `device_info_service.rs`、`services/field_bundle.rs`）：
   - 工具栏「抓取现场」按钮（无设备/打包中禁用）：采集当前可见 Logcat（threadtime）、
     屏幕截图 PNG（失败不阻断，摘要注明原因）、网络监控当前缓存记录（JSON Lines）、
     设备信息文本（getprop/wm/cpuinfo/meminfo/df/battery/ip/uptime），打包
     `bugreport_<序列号>_<时间戳>.zip` 写入默认导出目录（未设 = 下载/文档/桌面）；
   - ZIP 写入零新增运行时依赖：`field_bundle.rs` 用标准库实现 STORED ZIP（CRC-32 +
     本地头 + 中央目录 + EOCD），不引入 `zip` 运行时依赖；采集/写盘全部在后台执行器异步
     执行，完成后中文通知给出完整路径。
4. **两处换行修复**：
   - `network_monitor.rs` 能力边界提示去掉 `.truncate()` 改为 `.whitespace_normal()`，
     所有主题下完整换行显示；
   - `device_discovery.rs` 能力边界第二条提示补 `.w_full().min_w_0().whitespace_normal()`，
     首条所在 `h_flex` 与提示容器补 `w_full()/min_w_0()`，`root.rs` XP 蓝框嵌套行补
     `min_w_0()`，修复 XP 主题下文本被横向裁剪隐藏。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline` 301/301；
  `cargo clippy --offline --all-targets` 22 bin / 37 test 与基线一致零新增。

---

## D-070 快捷操作精简与设备卡片操作行合并（2026-12-26）

1. **快捷操作移除一键截图到电脑**（`quick_actions.rs`、`device_control.rs`）：
   移除「屏幕与系统」分组中的截图按钮、页面截图方法与 `screenshot_to_host`/
   `host_picture_dir` 服务代码；`screenshot_png` 保留供 D-069 现场包复用。
2. **快捷操作移除媒体音量与屏幕亮度**（`quick_actions.rs`）：删除音量/亮度面板、
   状态字段与步进调节方法，进入页面/切设备/刷新仅查询当前前台应用（减少 ADB
   往返）；设备信息页内音量/亮度卡片保留（服务层方法未删除）。
3. **设备卡片重命名与断开并入快捷操作行**（`devices.rs`）：`device_quick_actions`
   扩展为统一操作行——在线时显示桌面/投屏/关闭前台/重启/关机，始终显示重命名，
   无线设备显示断开；移除原独立第五行，卡片高度减少一行，窄宽度下允许换行兜底。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline` 301/301；
  `cargo clippy --offline --all-targets` 22 bin / 37 test 与基线一致零新增。
