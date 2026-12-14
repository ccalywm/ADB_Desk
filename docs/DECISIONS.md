# ADB Desk 技术决策记录

> 任何重要架构、依赖、技术方案或接口调整都必须记录在此。
> 不得在没有说明的情况下改变已确定的技术方案。

## D-001 GUI 技术栈：使用 gpui-kit 0.13.0 聚合 crate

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

## D-006 设备状态感知方式：待定（阶段二决策）

- **日期：** 2026-12-14
- **问题：** 如何感知设备插拔。可选：
  1) `adb track-devices` 长驻连接（事件驱动，符合"不得无意义高频轮询"）；
  2) 手动刷新 + 操作前按需查询；
  3) 定时轮询 `adb devices`（**违反约束 3.4-6，已排除**）。
- **决定：** 阶段二先实现方案 2（手动刷新 + 按需查询）作为基线，
  同时验证方案 1（`adb track-devices` 输出为长度前缀的十六进制编码行）在本项目进程模型下的可行性；
  验证通过则改为事件驱动，并把结论追加到本文件。
- **原因：** 保证第一阶段骨架不被未验证的长驻协议解析阻塞；方案 3 明确违规。
- **影响：** 阶段二的 `DeviceService` 需要预留事件订阅接口，避免日后改造 UI。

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
