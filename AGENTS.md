# AGENTS.md — ADB Desk 项目总规则

> 任何 AI 或开发者在开始工作前，必须先阅读本文件，然后依次阅读
> `docs/DEVELOPMENT_PLAN.md`、`docs/PROGRESS.md`，涉及架构调整时再阅读
> `docs/ARCHITECTURE.md` 和 `docs/DECISIONS.md`。

## 1. 项目定位

ADB Desk 是一款独立、轻量级的跨平台（当前目标：Windows / macOS）Android 开发辅助桌面应用，
定位为 Android Studio 的配套工具，而不是另一个 Android Studio。

核心用途：通过 ADB 管理设备、管理设备文件、实时查看 Logcat、安装管理 APK、
查看设备信息、执行 ADB 命令、截图录屏、后续集成 scrcpy 投屏。

## 2. 技术栈（已确认，不得擅自更换）

| 项目 | 选型 | 版本/说明 |
|---|---|---|
| 语言 | Rust | stable（安装时确认具体版本） |
| GUI | gpui-kit（聚合 crate） | `0.13.0`（2026-12-07 发布） |
| GPUI 后端 | gpui-pre（Zed gpui 官方快照） | `=0.3.16`，由 gpui-kit 默认 feature 引入 |
| 组件库 | gpui-component | `0.13.0`，经 gpui-kit 的 `component` feature 引入 |
| 序列化 | serde / serde_json / toml | 配置文件用 TOML |
| 日志 | tracing | 应用自身日志 |
| 错误处理 | thiserror（库层）/ anyhow（顶层） | |
| 异步 | gpui 内置执行器（smol 系）+ async-process | 不引入 tokio，除非有明确必要（见 DECISIONS.md D-003） |
| 构建期依赖 | zip / tar / flate2 | 仅 build.rs 解压自带工具（返工 R5，D-039），不进产品二进制 |

**依赖纪律：不得为了使用某个第三方库而引入不必要的依赖。新增依赖必须记录到 `docs/DECISIONS.md`。**
构建期依赖（[build-dependencies]）同样适用此纪律，但评估口径是「不进产品二进制、
不增加运行时体积」（D-039 先例：zip/tar/flate2 仅 build.rs 使用）。

参考仓库与文档（禁止凭空编造 API，编码前必须核对当前依赖版本的实际 API）：

- gpui-kit / gpui-component 仓库：https://github.com/longbridge/gpui-kit （示例在 `examples/` 目录）
- gpui-kit 文档：https://gpui-kit.com/docs/ （中文：https://gpui-kit.com/zh-CN/docs/）
- Zed GPUI：https://github.com/zed-industries/gpui

## 3. 强制技术约束（硬性要求，任何阶段不得违反）

### 3.1 ADB 集成

1. **禁止自行实现 ADB 协议 / ADB Server 协议 / USB 通信 / 重写 ADB 客户端。**
   必须调用官方 Android SDK Platform Tools 的 `adb` 可执行文件。
2. 优先自动检测系统已安装的 ADB（PATH、常见 SDK 路径），允许用户手动指定路径。
   本机已知路径示例：`C:\app\asSdk\platform-tools\adb.exe`。
   程序自带 scrcpy 包（返工 R5，D-039；返工 R6 阶段 4 精简：三平台
   scrcpy 包内已解包实测均含 adb，不再单独自带 platform-tools）只作
   **最后兜底**：检测优先级 = 用户配置 > 系统 PATH > SDK 环境变量 >
   常见位置 > 自带 scrcpy 目录内 adb。
3. 若系统无 ADB，程序自带 scrcpy 包内的 adb 兜底可用（构建时从 tools/
   解压到 exe 旁 `tools/scrcpy/`，官方原始二进制未修改）；不再提供下载
   管理功能（自带包已覆盖该场景，无网络下载行为）。
4. 所有 ADB 操作统一通过 `AdbService` 封装；UI 层不得直接执行 ADB 命令。
5. 使用进程参数数组传参，**禁止字符串拼接本地 Shell 命令**。
6. 本地 Shell 与 Android 远程 Shell 的参数转义必须明确区分。
7. 正确处理 stdout、stderr、退出码、超时、取消、进程终止。
8. 多设备场景下，设备操作必须显式指定 `-s <serial>`。
9. **不得在启动、关闭或普通操作中擅自执行 `adb kill-server` 或重启 ADB Server**
   （Server 可能被 Android Studio 等工具共享）；只有用户明确操作并二次确认后才允许。
10. 检测 ADB 版本冲突时只提示，不擅自替换或终止。

### 3.2 Logcat 实时流

1. **禁止每秒刷新 / 定时轮询 / 周期性重新执行 adb logcat。**
2. 必须使用一个持续运行的 `adb logcat` 子进程，异步流式读取 stdout。
3. 数据流架构：`ADB Process → Async Stream Reader → Log Parser → Filter Engine → Bounded Log Buffer → Virtualized UI`。
4. UI 更新由数据到达驱动，允许短时间（如 50–100ms）批量合并，但不得引入定时器轮询。
5. 有界缓存，容量可配置，有丢弃策略和统计信息。
6. 支持暂停/继续显示（暂停不得导致内存无限增长）、清空、停止进程、取消任务、设备断开清理。
7. 多设备日志会话相互隔离；过滤规则变化后对缓存重新过滤；支持导出与文件回放。

### 3.3 中文规范

1. 源代码注释、UI 文字、用户可见错误提示、运行日志、项目文档：**统一简体中文**。
2. Rust 标识符（函数/结构体/变量/字段/类型/模块名）：**英文，遵循 Rust 社区命名规范**。
3. 第三方库、系统 API、ADB 命令、协议字段保留原始名称。
4. 不得为了中文化修改 ADB / Logcat / Android 返回的原始数据。
5. 外部工具返回的英文错误：保留原文，UI 中附中文解释。
   例：`ADB 进程启动失败：{原始错误信息}`、`无法连接设备，请检查 USB 调试是否已开启。`

### 3.4 异步与性能

1. UI 主线程不得执行耗时操作；ADB 命令、文件传输、日志读取、APK 安装必须异步。
2. 所有长任务必须有明确生命周期，支持取消；设备断开后及时清理。
3. 禁止无意义高频轮询；禁止无限制缓存日志/文件列表/设备信息。
4. 大量数据必须虚拟列表或分页；非当前页面不采集数据。
5. 启动时不得自动启动 Logcat、scrcpy，不得加载完整设备文件列表。

### 3.5 安全

1. 用户输入不得直接拼接为本地 Shell 命令。
2. 删除文件、清除应用数据、卸载应用等危险操作必须二次确认。
3. 明确区分本地文件系统与 Android 设备文件系统。
4. root 操作明确提示风险；不得默认设备有 root；不得默认普通 ADB Shell 可访问所有系统目录。
   `/data/data/<package>` 只能通过 `run-as`（debuggable 应用）或 root 访问。
5. 不得在后台擅自上传用户文件、日志或设备信息。

## 4. 架构原则

分层架构：Presentation（界面）→ Application（服务）→ Domain（业务模型）→ Infrastructure（外部工具/系统交互）。

1. UI 不直接执行 ADB 命令，所有 ADB 操作统一走 `AdbService`。
2. 服务划分：`DeviceService`、`AdbService`、`FileManagerService`、`LogcatService`、
   `ApkManagerService`、`DeviceInfoService`、`CommandService`、`ScreenCaptureService`、`ScrcpyService`。
   设备管理是基础模块，其他模块通过统一设备服务获取设备信息，不得各自重复实现设备发现。
3. 模块低耦合；重要接口必须有明确的输入、输出和错误类型。
4. 不允许把所有代码写进一个文件；不允许业务逻辑全塞进 UI 组件。
5. **GPUI 渲染纪律（KI-011 血的教训）：**
   - 渲染函数（render）内**禁止**对正在渲染的实体链（自身或上游持有者，如 Root）
     调用 `read_with`/`update`——会触发实体借用冲突 panic 直接闪退；
   - 子页面需要父级数据时，一律由父级在 render 时组装**快照**（值拷贝）传入；
   - `WeakEntity` 的 `update` 只允许出现在事件回调（on_click/on_ok）与异步任务中；
   - 布局容器只用 `v_flex()`/`h_flex()`，禁止裸 `flex_col()`/`flex_row()`（KI-005）；
     需要子元素全高的 `h_flex` 行必须显式 `.items_stretch()`（KI-013）；
   - `overflow_x_scrollbar()/overflow_y_scrollbar()` 的 Scrollable 包装根节点是
     size_full，在受限高度的 v_flex 行中使用必须显式限定该行高度（KI-014）；
   - `on_drop` 必须挂在带 `.id()` 的 div 上，否则 hitbox 不注册、拖放静默失效（KI-015）；
   - `window.use_keyed_state` 只能在 render/paint 阶段调用，事件回调里创建
     InputState 必须用 `cx.new`（KI-010）。
6. **验证纪律（KI-011 教训）：** 每轮 UI 自动化验证必须在每次交互后确认
   进程存活（Get-Process）并检查日志无 panic，然后才允许分析截图内容；
   发现进程已死必须立即视为验证失败，禁止用死后截图继续"验证通过"。

详细结构见 `docs/ARCHITECTURE.md`。

## 5. 开发流程纪律（强制）

1. **先计划，再编码；一次只做一个阶段；每阶段编译、测试、验收后才能进入下一阶段。**
2. 每阶段流程：阅读现有代码 → 确认阶段任务与验收标准 → 分析要改的文件 → 说明实现方案 →
   编码 → 编译检查 → 测试 → 修复 → 更新 `docs/PROGRESS.md` → 汇报 → **等用户确认**。
3. 不得一次性生成多个阶段的代码；不得生成大量不能编译的占位代码。
4. 不得重复创建已完成的功能；不得擅自推翻已确认的架构或更换技术栈。
5. 新窗口接手时：先读文档 → 核对实际代码与文档是否一致 → 以代码和可验证测试结果为准 →
   从上次未完成的任务继续。发现不一致必须先指出差异再修正，不得推翻整个项目。
6. 无法访问项目文件必须如实说明；不得虚构测试结果；不能用模拟数据冒充真实设备功能。
7. 每完成一个阶段尽可能创建 Git 提交；未经用户同意不得执行破坏性 Git 操作。
8. 重要架构/依赖/接口决策必须记录到 `docs/DECISIONS.md`；已知问题记录到 `docs/KNOWN_ISSUES.md`。
9. 性能验收必须使用 Release 构建实测，不得编造性能数据。
10. **验证分工（用户指示 2026-12-24）：** 界面交互、真机实测、截图/录屏等验证
    一律由用户执行，AI 不再自行做界面自动化或截图验证。AI 负责编写并运行
    单元测试（`cargo test`）、编译与静态检查；汇报时必须按第 6 节给出
    **「用户验证清单」**（请用户测试的功能点、操作步骤与预期结果），等待用户
    反馈后再修复。

## 6. 汇报格式

每次向用户汇报使用以下结构：

**本次完成：** 实际完成的功能列表
**修改文件：** 修改或新增的文件列表
**测试结果：** 编译是否通过 / 单元测试是否通过 / 静态检查结果（真机与界面验证由用户执行）
**用户验证清单：** 请用户测试的功能点、操作步骤与预期结果（AI 不做截图/界面自动化）
**当前问题：** 尚未解决的问题
**项目进度：** 当前阶段 / 已完成任务 / 剩余任务
**下一步：** 只说明下一项计划任务，未经确认不继续执行
