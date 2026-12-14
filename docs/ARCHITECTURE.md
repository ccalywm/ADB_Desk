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
2. 设备发现与状态只由 `DeviceService` 负责，其他服务向其订阅/查询。
3. 所有耗时操作异步执行（gpui 执行器 spawn），结果通过 `AsyncApp` 回投 UI 线程。
4. 长任务（logcat、track-devices、push/pull、screenrecord、scrcpy）必须有句柄可取消，
   设备断开时由对应 Service 清理。

## 2. 目录结构（第一阶段实际落地；domain/services/infra 在第二阶段起按需创建）

```
ADB_Desk/
├── AGENTS.md                    # 项目总规则（AI 必读）
├── Cargo.toml                   # workspace 根
├── docs/                        # 项目文档（计划/进度/架构/决策/已知问题）
└── crates/
    └── adb-desk/                # 主程序 crate（当前单 crate，规模膨胀后再拆）
        ├── Cargo.toml
        └── src/
            ├── main.rs          # 入口：tracing 初始化 → application().run → open_window
            ├── config.rs        # AppConfig：TOML 读写（主题/窗口位置/侧栏/面板状态）
            └── ui/              # Presentation 层（第一阶段全部代码在此）
                ├── mod.rs
                ├── root.rs          # Root 根视图：状态持有 + 布局组合 + 交互方法
                ├── title_bar.rs     # 顶部工具栏（设备占位/状态/折叠开关/主题/设置）
                ├── sidebar.rs       # 左侧导航栏（Sidebar 组件，8 模块 + 设置）
                ├── bottom_panel.rs  # 底部可折叠面板（4 Tab 占位）
                ├── theme.rs         # ThemeModeChoice → Theme::change 封装
                └── pages/           # 各模块页面
                    ├── mod.rs           # ModulePage 枚举 + render 分发
                    ├── placeholder.rs   # 占位页公共构建（明确标注未实现）
                    ├── devices.rs       # 模块A（第二阶段替换为真实实现）
                    ├── file_manager.rs  # 模块B（第三阶段）
                    ├── logcat.rs        # 模块C（第四阶段）
                    ├── apps.rs          # 模块D（第五阶段）
                    ├── device_info.rs   # 模块E（第六阶段）
                    ├── terminal.rs      # 模块F（第六阶段）
                    ├── capture.rs       # 模块G（第七阶段）
                    ├── scrcpy.rs        # 模块I（第八阶段）
                    └── settings.rs      # 设置页（主题切换 + 后台任务演示）
```

后续阶段将增加（当前未创建，避免空占位）：

```
            ├── domain/          # Domain 层：纯数据模型，不依赖 gpui
            │   └── device.rs        # Device / DeviceState / ConnectionType（阶段二）
            ├── services/        # Application 层
            │   └── adb/             # AdbService：locator.rs + runner.rs（阶段二）
            └── infra/           # Infrastructure 层
                └── process.rs       # 外部进程生命周期管理（阶段二）
```

## 3. 关键设计

### 3.1 状态管理（第一阶段实际实现）

- `Root`（根视图实体）集中持有 UI 状态与配置：
  - `active_module: ModulePage`（当前页面）
  - `sidebar_collapsed: bool`、`bottom_panel_open: bool`、`bottom_panel_tab: usize`
  - `config: AppConfig`（持久化：主题/窗口位置/折叠状态）
  - 各阶段加入服务句柄（`Rc<DeviceService>` 等）
- 子组件（title_bar/sidebar/bottom_panel/pages）是无状态渲染函数，
  通过 `WeakEntity<Root>` 回调修改状态（on_click 闭包捕获 weak handle，
  `root.update(cx, |r, cx| ...)`）。
- 页面按需渲染：仅当前模块页面构建元素；未激活模块不创建视图、不启动后台任务（约束 3.4-9）。

### 3.2 外部进程管理（AdbService 基础，阶段二实现）

- 统一 `Command` 构造：`adb [-s serial] <args...>`，参数数组传递，绝不拼接 Shell。
- 一次性命令：spawn → 收集 stdout/stderr → 超时控制 → 返回结构化结果
  `AdbOutput { stdout, stderr, code }` + thiserror 错误类型。
- 长驻进程（logcat / track-devices / screenrecord / scrcpy）：
  后台线程或 async task 持续读管道，经 channel 回投；持有 kill 句柄支持取消。
- Android 远程 Shell 转义：`adb shell` 参数在本地作为独立 argv 传递，
  设备端需要引号的内容用专用转义函数处理（阶段二提供 `quote_device_arg`）。

### 3.3 Logcat 数据流（阶段四实现，架构先行约定）

```
adb logcat 子进程(长驻)
  → 后台读取线程逐行读 stdout（阻塞 IO 隔离在专用线程）
  → mpsc channel
  → gpui 异步任务：解析(LogEntry) → 过滤(FilterEngine) → 写入有界缓存(VecDeque, 容量可配)
  → 到达驱动 + 短批量合并(约 50–100ms) notify UI
  → 虚拟列表只渲染可视区
```

禁止定时器轮询 adb；暂停显示时丢弃或仅计数（可配置），不得无限积累。

### 3.4 配置持久化（第一阶段实际实现）

- TOML 文件（serde + toml + directories），实际路径：
  - Windows: `%APPDATA%\adb-desk\config\config.toml`（ProjectDirs::config_dir）
  - macOS: `~/Library/Application Support/adb-desk/config/config.toml`
- 当前内容：theme_mode（system/light/dark）、window_bounds（退出时保存）、
  sidebar_collapsed、bottom_panel_open。后续阶段追加 ADB 路径覆盖、收藏设备、
  Logcat 缓存容量与过滤规则等（新增字段必须 `#[serde(default)]` 保证旧配置兼容）。
- 写盘时机：低频状态变更即保存（主题/侧栏/面板）；窗口位置在
  `on_window_should_close` 同步回调中保存（见 D-009，on_app_quit 不可靠）。
- 不引入 SQLite（除非后续确有需求，需记录决策）。

### 3.5 线程模型（第一阶段已验证）

- UI 线程：gpui 主线程，只做渲染与轻状态更新。
- gpui 前台执行器：`cx.spawn(async move |this, cx| ...)`，可通过
  `cx.background_executor()` 在后台跑耗时操作再回投（设置页 3 秒演示任务已实测
  UI 不阻塞）。
- 后台执行器：`cx.background_spawn` / `cx.background_executor()`（Send future）。
- 专用 OS 线程：预留给无法异步化的阻塞管道读取（阶段二起 ADB 长驻进程），
  通过 channel 与异步世界桥接。
- 所有跨线程回 UI 必须经 `WeakEntity::update` / `AsyncApp::update` 系列 API。

## 4. 核心数据结构（随阶段扩充，先列已确定的）

```rust
// domain/device.rs（阶段二正式实现，此处为约定）
pub enum DeviceState { Online, Offline, Unauthorized, Unknown(String) }
pub enum ConnectionType { Usb, Wireless, Emulator }
pub struct Device {
    pub serial: String,          // 设备序列号
    pub state: DeviceState,
    pub model: Option<String>,   // adb devices -l 解析
    pub connection: ConnectionType,
    pub android_version: Option<String>,
    pub sdk_version: Option<u32>,
    pub alias: Option<String>,   // 用户自定义名称
    pub favorite: bool,
}
```

## 5. 服务依赖关系

```
UI pages ──► DeviceService ──► AdbService ──► infra::process
UI pages ──► FileManagerService / LogcatService / ApkManagerService / …
                     └──────────────► AdbService（唯一 ADB 出口）
ScrcpyService ──► infra::process（scrcpy 可执行文件，不经 AdbService）
```

- AdbService 不依赖任何上层服务；DeviceService 是设备信息唯一来源。
- 模块间通过服务接口交互，禁止页面直接互相持有状态。
