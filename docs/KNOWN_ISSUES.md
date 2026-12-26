# ADB Desk 已知问题记录

> 记录问题描述、复现条件、影响范围、当前状态、解决方案或后续计划。
> 状态取值：待处理 / 处理中 / 已解决 / 已规避。
>
> 注（2026-12-26，D-060）：依赖已由 gpui-kit 0.13.0（gpui-pre 0.3.16 快照）
> 升级为 gpui-kit 1.1.0（官方 gpui 0.3.0）。以下历史条目中引用 gpui-pre /
> gpui-pre-* 0.3.16 源码的根因分析保留为当时记录；对应行为在官方 gpui 0.3.0
> 上是否仍然存在需结合真机回归验证，如发现差异需更新相应 KI 状态。

## KI-001 Rust 工具链尚未安装完成

- **记录日期：** 2026-12-14
- **问题描述：** 本机 `cargo`、`rustc` 命令均不可用（`where cargo` 无输出），用户正在安装。
- **复现条件：** 在项目目录执行 `cargo --version` 报命令不存在。
- **影响范围：** 阻塞第一阶段任务 1.4 及之后的所有编码与编译验证工作。
  当前只能完成调研、计划与文档。
- **当前状态：** 已解决（2026-12-14：Rust 1.100.1 stable-x86_64-pc-windows-msvc 安装完成，
  VS2022 Community C++ 工具链可用，编译与运行验证全部通过）。
  注意：Git Bash 会话中 PATH 不含 `%USERPROFILE%\.cargo\bin`，需用完整路径调用 cargo。

## KI-002 本机存在多个 adb 可执行文件

- **记录日期：** 2026-12-14
- **问题描述：** `where adb` 返回两个结果：
  - `C:\app\asSdk\platform-tools\adb.exe`（Android SDK Platform Tools）
  - `D:\app\scrcpy-win64-v3.2\adb.exe`（scrcpy 发行包自带）
  两者版本可能不同，若混用会出现 ADB Server 版本冲突（server 被反复重启的风险）。
- **复现条件：** 在 PATH 中同时存在多个 adb 时执行 `adb version`，取决于 PATH 顺序。
- **影响范围：** 阶段二 ADB 定位与版本检测逻辑；阶段八 scrcpy 集成
  （**2026-12-19 修正**：scrcpy 5.x 已无 `--adb-path` 参数——本机
  v5.1 --help 实测核对，指定 adb 的唯一途径是 **ADB 环境变量**；
  不注入时 scrcpy 用其自带的 adb.exe（37.0.4），与项目 adb（37.0.1）
  版本冲突会触发共享 Server 反复重启）。
- **当前状态：** 已规避（阶段二 AdbLocator+冲突警告已落地；阶段八
  scrcpy 侧 2026-12-19 落地 D-029）。
- **解决方案/后续计划：**
  1. `AdbLocator` 收集全部候选路径，展示版本号供用户选择，默认优先 SDK Platform Tools；
  2. 检测到多版本不一致时在 UI 中给出中文警告（只提示，不擅自替换或 kill-server，遵守约束 3.1-9/10）；
  3. 用户选定的路径写入配置文件持久化；
  4. 启动 scrcpy 时注入 **ADB 环境变量**指向项目选定 adb（D-029，
     spawn_streaming_env 通道）。真机实测：投屏启动前后 adb server PID
     不变（19476），Server 零扰动。

## KI-003 gpui-kit API 文档与旧教程不一致的风险

- **记录日期：** 2026-12-14
- **问题描述：** 网络上大量 gpui-component 教程基于 git 依赖 + 旧 API（例如
  `Application::new().run(...)`、`Root::new()` 手写包装、`theme::all_theme()` 等），
  与 0.13.0 的 `gpui_kit::application()` / `gpui_kit::init(cx)` / `gpui_kit::open_window(...)`
  写法不同，直接照抄会编译失败。
- **复现条件：** 按旧教程编写入口代码后执行 `cargo check`。
- **影响范围：** 全部 UI 代码；每个阶段新增组件时都可能遇到。
- **当前状态：** 已规避（入口与侧栏 API 已通过官方 examples/hello_world、examples/sidebar 核实）。
- **解决方案/后续计划：**
  1. 编码前以本机 `Cargo.lock` 锁定版本对应的 docs.rs 与仓库 `examples/` 为准（见 D-001）；
  2. 首次编译后，把实际可用的关键 API 片段摘录进本文件或 ARCHITECTURE.md，作为后续阶段的参照；
  3. 不确定 API 时先查源码（`~/.cargo/registry/src/` 下的 gpui-component 源码）而不是猜测。

## KI-004 首次编译耗时与 Windows 构建环境未验证

- **记录日期：** 2026-12-14
- **问题描述：** gpui 依赖树庞大（含 windows crate、objc2 系、resvg、tree-sitter 可选等），
  Windows 首次 debug 编译可能需要十几分钟以上，且依赖 MSVC C++ 工具链；尚未实测。
- **复现条件：** 首次执行 `cargo build`。
- **影响范围：** 开发迭代效率；第一阶段验收进度。
- **当前状态：** 已解决（2026-12-14 实测：首次 debug 全量编译约 4 分 15 秒；
  增量编译 15-50 秒；MSVC 工具链（VS2022 Community）直接可用，无需额外安装）。
- **解决方案/后续计划：** 未启用 tree-sitter/syntect/speech 等非必要 feature，依赖保持精简。

## KI-005 gpui 的 flex_col()/flex_row() 不设置 display:flex（已踩坑）

- **记录日期：** 2026-12-14
- **问题描述：** gpui-pre 0.3.16 中 `Styled::flex_col()` / `flex_row()` 只设置
  `flex_direction`，不设置 `display: flex`（与 Tailwind 语义不同）。
  而 `Style::default()` 的 display 是 `Block`。对普通 `div()` 直接链
  `.flex_col()` 不会产生 flex 布局，子元素按块级流式排列，导致布局完全错乱
  （第一阶段实测出现过：工具栏被挤到内容区、右侧按钮被裁剪）。
- **复现条件：** `div().flex_col().child(a).child(b)` —— a、b 不会垂直 flex 排列。
- **影响范围：** 所有布局代码。这是本项目最容易反复踩的坑。
- **当前状态：** 已规避。
- **解决方案：** 一律使用 gpui-component 提供的 `v_flex()` / `h_flex()`
  （定义于 gpui-base StyledExt：`v_flex() = flex().flex_col()`，
  `h_flex() = flex().flex_row().items_center()`，会正确设置 display:flex）。
  注意 h_flex 自带 `items_center`（交叉轴居中），v_flex 不带（交叉轴拉伸）。

## KI-006 on_app_quit 在窗口关闭场景不会触发（已踩坑）

- **记录日期：** 2026-12-14
- **问题描述：** 通过 `Context::on_app_quit` 注册的退出回调，在用户点击窗口关闭按钮
  （WM_CLOSE）时**没有被触发**（第一阶段实测：eprintln 无输出、配置未保存）。
  原因：gpui 的 `QuitMode::Default` 在非 macOS 平台是"最后一个窗口关闭后 quit"，
  但窗口关闭流程会先释放窗口的根视图实体，`on_app_quit` 回调内部通过
  WeakEntity 更新实体时静默失败；且实测 PostQuitMessage 路径下回调也未及执行完毕。
- **复现条件：** 注册 on_app_quit 保存配置 → 点击窗口 X 关闭 → 回调不执行。
- **影响范围：** 所有需要"退出前保存状态"的逻辑（窗口位置、布局、未保存数据）。
- **当前状态：** 已解决。
- **解决方案：** 改用 `Window::on_window_should_close(cx, callback)`：
  窗口收到关闭请求时**同步**回调（此时窗口和根视图实体都还存活），
  在回调里读取 `window.window_bounds()` 并写盘，返回 true 允许关闭。
  已实测：移动窗口后关闭，位置正确保存，重启精确恢复。
  另外低频率状态变更（主题/侧栏/面板开关）采用"变更即保存"策略，双保险。

## KI-007 gpui-kit 默认 Assets 只含 106 个图标（已踩坑）

- **记录日期：** 2026-12-14
- **问题描述：** `gpui_kit::assets::Assets` 只嵌入 gpui-component 组件库自身需要的
  106 个默认图标；完整 Lucide 目录（1830 个）在 `gpui_kit::assets::AllAssets`。
  且组件库的 `gpui_kit::component::IconName` 枚举只含这 106 个变体
  （由 default-icons.txt 决定），使用 Smartphone/Folder/ScrollText 等图标时
  必须改用全量枚举 `gpui_kit::assets::IconName`（实现同一 IconNamed trait，
  可直接传给 `Icon::new` 和 `Button::icon`），并把应用 assets 设为 AllAssets。
- **复现条件：** `IconName::Smartphone` 在 component 命名空间编译报 E0599；
  或用了 Assets 后部分图标渲染空白。
- **影响范围：** 所有图标使用。
- **当前状态：** 已解决。
- **解决方案：** 项目统一 `use gpui_kit::assets::IconName;`，
  main.rs 中 `.with_assets(gpui_kit::assets::AllAssets)`。
  代价：二进制体积增加（嵌入全部 SVG），第九阶段性能优化时评估是否换回
  自定义 AssetSource 只打包所需图标。

## KI-008 窗口 DPI 与自动化测试坐标（开发辅助知识）

- **记录日期：** 2026-12-14
- **问题描述：** 本机屏幕 100% 缩放，但截图为 3840x1080 双屏拼接；
  PowerShell 自动化点击需要：先 AttachThreadInput+ALT 键技巧强制置前
  （SetForegroundWindow 单独调用会失败），再用窗口 GetWindowRect 换算
  屏幕坐标（客户区 ≈ 窗口矩形内缩 8px，原生标题栏高约 32px）。
- **影响范围：** 仅开发期自动化验证脚本，不影响产品代码。
- **当前状态：** 已解决（验证脚本模式已固化，后续阶段可复用 /tmp 下脚本思路）。

## KI-009 Windows 上 adb track-devices 长度前缀与实际字节不符（已踩坑）

- **记录日期：** 2026-12-14
- **问题描述：** adb track-devices 每条消息为 `4位十六进制长度 + payload`。
  Windows 上 adb 把 payload 的 `\n` 输出为 `\r\n`，但长度前缀仍按 `\n` 计数：
  实测两台设备时前缀 `0030`（=48），实际字节 50。若按前缀字节数硬切帧，
  每帧多出的 `\r` 会累积错位，下一条消息把 `\r\n00` 当成非法长度前缀，
  导致断开/状态变化事件丢失（日志：`track-devices 消息长度前缀非法："\r\n00"`）。
  单设备时恰好不暴露，多设备或断开事件立即触发。
- **复现条件：** Windows + 多台设备（或断开设备）时运行 track-devices 流。
- **影响范围：** 设备自动监听的正确性——这是模块 A 的核心数据通路。
- **当前状态：** 已解决。
- **解决方案：** `split_track_frames` 按"逻辑长度"扫描帧边界：`\r` 不计入长度，
  payload 取出后统一去除 `\r`。已补充单元测试 `消息帧切分_Windows换行展开`
  复现真实字节场景。实测断开/重连/kill-server 恢复均正确。

## KI-010 window.use_keyed_state 不能在事件回调中调用（已踩坑）

- **记录日期：** 2026-12-14
- **问题描述：** `window.use_keyed_state` 内部调用 `current_view()`，
  带 `debug_assert_paint_or_prepaint` 断言，只能在 render/paint 阶段调用。
  在按钮 on_click 回调里调用会触发断言，debug 构建下 main 线程 panic
  （"panic in a function that cannot unwind"）导致应用崩溃。
- **复现条件：** 点击"重命名"等设备卡片按钮打开对话框时崩溃（debug 构建）。
- **影响范围：** 所有在对话框中嵌入 Input 的场景（无线连接/配对/重命名）。
- **当前状态：** 已解决。
- **解决方案：** 对话框内的 InputState 改用 `cx.new(|cx| InputState::new(window, cx))`
  创建（组件库 window_ext.rs 官方示例即此写法）。`use_keyed_state` 仅用于
  render 函数内（如设置页 ADB 路径输入框）。

## KI-011 渲染期间 read_with Root 导致借用冲突 panic 闪退（用户验收发现，已修复）

- **记录日期：** 2026-12-15
- **问题描述：** 点击侧栏左下角设置按钮后应用卡死并闪退。debug 日志显示：
  `panicked at gpui entity_map.rs: cannot read adb_desk::ui::root::Root while it is already being updated`。
  根因：`Root::render()` 执行期间 Root 实体处于可变借用状态，settings.rs 渲染函数
  内调用 `ctx.root.read_with(cx, ...)` 反向读取同一实体，触发 GPUI 实体借用冲突检查，
  主线程 panic。任何入口进入设置页都 100% 复现。
- **复现条件：** 进入设置页（侧栏底部或工具栏设置按钮）。
- **影响范围：** 设置页完全不可用，且直接崩溃整个应用（严重级）。
- **当前状态：** 已解决。
- **解决方案：** 恢复第一阶段的"快照传参"模式：Root::render 中组装
  `RootSnapshot { adb_info, config_adb_path, demo_state }` 放入 PageContext，
  页面渲染只读快照；`ctx.root`（WeakEntity）仅允许在事件回调（on_click/on_ok 等
  非渲染时机）中 update。已在 pages/mod.rs 顶部写入约束注释。
- **教训（必须遵守）：**
  1. GPUI 渲染函数内**禁止** read_with/update 正在渲染的实体（自身或持有链上游）；
     页面需要父级数据时一律由父级在 render 时以值/快照传入。
  2. 上一轮验证失误：自动化点击后未检查进程存活就分析截图（截到的其实是崩溃后的
     其他窗口内容），导致该 bug 漏检。后续每轮 UI 自动化验证必须：
     每次点击后 `Get-Process` 确认存活 + 日志 grep panic，再看像素。

## KI-012 主线程 1MB 默认栈不足以承载 gpui 深层渲染（已解决）

- **记录日期：** 2026-12-15
- **问题描述：** 进入文件管理页时主线程栈溢出（`thread 'main' has overflowed its stack`），
  进程闪退且无 panic 日志。原因有二：
  1. Windows 可执行文件主线程默认栈 1MB；gpui 渲染递归 + FileBrowser::render 的大型
     元素树（双栏、几十个按钮闭包）在 debug 构建下栈帧极大；
  2. 曾在 Root::render 渲染期调用 `cx.new` 创建子实体并 `update` 同步状态——
     渲染期 notify 触发重渲染递归，直接爆栈（与 KI-011 同源的"渲染期副作用"错误）。
- **复现条件：** debug 构建，点击侧栏"文件管理"。
- **影响范围：** 文件管理页完全不可用（闪退）。
- **当前状态：** 已解决。
- **解决方案：**
  1. 新增 `crates/adb-desk/build.rs`：Windows 链接参数 `/STACK:16777216,4194304`
     把主线程栈提高到 16MB（gpui 官方应用同样做法）；
  2. FileBrowser 懒创建移到 `set_module`（事件上下文），render 中只读取已存句柄；
     设备序列号同步移到 DeviceService 的 observe 回调（事件上下文）。
- **教训：** 渲染函数内禁止创建实体、禁止 update/notify（AGENTS.md 第 4 节已固化）。

## KI-013 h_flex() 自带 items_center 导致子元素高度塌缩（已踩坑）

- **记录日期：** 2026-12-15
- **问题描述：** gpui-base 的 `h_flex()` = `flex().flex_row().items_center()`，
  交叉轴居中导致子元素**高度不拉伸**；`v_flex()` 无此问题（交叉轴默认 stretch）。
  文件管理页双栏面板放在 `h_flex()` 行内且自身未设 `h_full()` 时，面板高度塌缩为
  内容高度，内部 `flex_1` 的虚拟列表高度归零，看起来"列表空白"。
- **复现条件：** `h_flex().child(面板)` 且面板依赖交叉轴拉伸。
- **影响范围：** 所有水平布局容器内的全高子元素。
- **当前状态：** 已解决。
- **解决方案：** 需要子元素全高的 `h_flex` 行显式加 `.items_stretch()`
  （root.rs 主体行、file_manager.rs 双栏行）。KI-005 的补充规则。

## KI-014 overflow_x_scrollbar（Scrollable 包装）在 v_flex 中撑满面板高度（已踩坑）

- **记录日期：** 2026-12-15（第三阶段返工实测发现）
- **问题描述：** gpui-component 的 `overflow_x_scrollbar()/overflow_y_scrollbar()`
  把宿主元素包进 `Scrollable`，其 render 的根 div 是 `.size_full()`。放在 `v_flex`
  的子行上时（如面包屑行），该行向父容器索要 100% 高度：flex 布局把剩余空间
  分给它，产生 ~280px 空洞，且挤占后面 `flex_1 + min_h_0` 的列表区域，
  文件列表渲染 0 行（表面症状：面板中部两块巨大空白、列表消失）。
- **复现条件：** `v_flex().child(h_flex()....overflow_x_scrollbar())` 且该 v_flex
  高度受限、内含其他 flex_1 子元素。
- **影响范围：** 所有在受限高度纵向布局中使用 Scrollable 包装的行。
- **当前状态：** 已解决。
- **解决方案：** 使用 `overflow_x_scrollbar/overflow_y_scrollbar` 的容器必须显式
  限定尺寸（面包屑行 `.h(px(26.))`）；或改为 `overflow_x_scroll()`（无包装）
  再自行叠加滚动条。devices.rs/settings.rs 的用法因外层是 flex_1+min_h_0 或
  内容自适应容器而恰好安全，但新增用例须逐一确认宿主高度语义。

## KI-015 on_drop 必须挂在带 .id() 的 Stateful 元素上（已踩坑）

- **记录日期：** 2026-12-15（第三阶段返工，用户反馈拖拽完全无效后定位）
- **问题描述：** gpui 的拖放监听（`on_drop`）依赖 hitbox 命中测试，而 hitbox 只在
  Stateful（有 `.id()`）的 div 上注册。把 `on_drop` 挂在无 id 的普通 div 上
  编译通过、事件却永远不触发（静默失败）。
- **复现条件：** `div().on_drop(...)`（无 `.id()`）。
- **影响范围：** 所有拖放目标（外部 OS 文件 ExternalPaths 与应用内 payload）。
- **当前状态：** 已解决。
- **解决方案：** 拖放目标容器一律 `div().id("...")` 后再 `.on_drop(...)`
  （file_manager.rs 的 device-file-list-area / local-file-list-area）。
  验证方式：应用内行拖拽用慢速合成 Drag 实测通过（传输任务#3/#4）；
  OS 外部拖入与应用内共用同一 drop 区域，无法用合成鼠标事件模拟，待用户手动确认。

## KI-016 强杀应用进程会绕过 Drop 留下孤儿 adb 子进程（已知边界，非缺陷）

- **记录日期：** 2026-12-16（第四阶段实测发现）
- **问题描述：** 用 `Stop-Process -Force`（TerminateProcess）强杀 adb-desk 后，
  其拉起的 `adb logcat` 子进程仍存活。原因：Rust 的 Drop（ProcessHandle 释放
  即 kill）在进程被外部强杀时不会执行。track-devices 进程同理（阶段二已存在，
  未显式记录）。
- **复现条件：** 任务管理器"结束任务"/Stop-Process -Force 强杀应用。
- **影响范围：** 仅外部强杀场景；正常关闭窗口（WM_CLOSE → on_window_should_close
  → 实体释放 → Drop kill）实测零残留（第四阶段验收项 11 实测确认）。
- **当前状态：** 已规避（接受为平台边界：Windows 无进程树自动清理机制；
  用户级缓解——孤儿 logcat 进程会因设备端无消费者自然保持低开销，重启应用
  前手动结束 adb.exe 或在设备管理页重启 ADB Server 可清理）。
- **解决方案/后续计划：** 若后续需要彻底解决，可用 Windows Job Object
  （CREATE_BREAKAWAY_FROM_JOB 反向：把子进程挂到应用 Job，应用退出内核自动
  清理），属跨平台差异较大的增强，留待第九阶段评估（届时记录决策）。

## KI-017 固定宽度列内的 Label 默认换行导致相邻列重叠（已踩坑）

- **记录日期：** 2026-12-16（第四阶段返工，用户反馈时间列完全看不清）
- **问题描述：** Logcat 行的时间列 `Label.w(px(116.))` 装不下 18 字符完整
  threadtime 时间戳（12px 等宽字体约需 136px），Label 默认允许换行，文字折成
  两行后溢出行高（22px）与相邻列内容重叠，肉眼无法辨认。
- **复现条件：** 虚拟列表固定行高 + 固定宽度文本列 + 内容超宽且未设 truncate。
- **影响范围：** 所有"等宽多列 + 固定行高"的表格型渲染（Logcat 行、未来终端输出等）。
- **当前状态：** 已解决。
- **解决方案：**
  1. 固定宽度的文本列一律加 `.truncate()`（= overflow_hidden + nowrap + ellipsis），
     杜绝换行溢出；
  2. 列宽按内容实际需求计算并留余量（时间格式四种对应 136/94/114/66px，
     随用户所选格式自适应）；
  3. 行容器加 `.overflow_hidden()` 作为最后一道防线。
- **教训：** 给文本列设固定宽度时必须同时考虑"内容超宽时的行为"——
  gpui 默认是换行而不是裁剪，与 HTML 表格单元格直觉不同。

## KI-018 monkey 启动应用在部分设备静默失败（已规避）

- **记录日期：** 2026-12-16（第五阶段真机实测发现）
- **问题描述：** `monkey -p <pkg> -c android.intent.category.LAUNCHER 1` 在
  rk3562（Android 13）上输出停在 `** SYS_KEYS has no physical keys but with
  factor 2.0%.`，**不注入事件、不启动应用，却返回退出码 0**——无 Events injected
  行、无报错。用户点击"启动"后应用毫无反应且无从判断失败，属静默失败。
- **复现条件：** 该机型/ROM 上通过 adb shell 调 monkey 拉起 LAUNCHER。
- **影响范围：** 应用管理「启动」功能。
- **当前状态：** 已规避（改用 `cmd package resolve-activity --brief` 解析组件
  + `am start -n` 启动，真机稳定；monkey 仅在解析不到组件时兜底。详见 D-020）。
- **解决方案/后续计划：** 启动能力不依赖 monkey；成败以 resolve-activity 是否
  返回组件、am start 输出是否含 Error 判定，无 LAUNCHER 入口的应用给出中文提示。

## KI-019 异步 update_in 回调中 open_alert_dialog 不重绘（已踩坑）

- **记录日期：** 2026-12-17（第五阶段返工实测发现）
- **问题描述：** 在 `cx.spawn` 的异步任务里经 `WeakEntity::update_in` 回调调用
  `window.open_alert_dialog(...)`，函数正常返回 `DialogId(0)` 且日志确认执行，
  但对话框**不显示**（界面零变化、无 panic）。同一份对话框代码放在按钮
  `on_click` 同步回调里则正常弹出。
- **复现条件：** prompt_for_paths 等异步操作完成后，在 update_in 中打开 AlertDialog。
- **影响范围：** 所有"先异步取数据/选择、再弹确认框"的流程（本轮的导出目录确认）。
- **当前状态：** 已规避。
- **解决方案：** 对话框一律在**同步事件回调**（on_click/on_ok/on_cancel）中打开。
  导出目录流程改为：点导出（同步）→ 先弹 AlertDialog 问"是否记住默认目录"→
  回调里再异步 prompt_for_paths 选目录 → 异步 do_export。把"要弹框的决策点"
  前移到同步路径，异步阶段只做无 UI 的数据操作。
- **教训：** 与 KI-011/012 同源——gpui 的窗口级 UI 副作用（对话框/通知层）
  对调用时机敏感；异步上下文里改窗口层状态可能不触发对应重绘。

## KI-020 gpui-component Progress::value() 取值 0..100 而非 0..1（已踩坑）

- **记录日期：** 2026-12-17（第五阶段第二轮返工，用户反馈进度条对不上且极慢）
- **问题描述：** `Progress::value(v)` 内部 `v.clamp(0., 100.)`，语义是百分比
  0..100；传入 0..1 的比例值时进度条恒显示 ≤1%，与旁边 "{:.0}%" 文字
  （已乘 100）严重不符，看起来"进度条非常慢"。
- **复现条件：** 任何把 0..1 比例直接传给 Progress 的代码。
- **影响范围：** 底部面板传输任务进度条（第三阶段起存在，直到用户反馈才发现）。
- **当前状态：** 已解决（bottom_panel.rs 传值乘 100；进度文字与进度条同源）。
- **解决方案：** 组件库 API 的量纲必须查源码确认（value.clamp(0.,100.)），
  不能凭 CSS/HTML progress 的 0..1 直觉。

## KI-021 异步回调中 WeakEntity::update_in 的 window 解析失败（已踩坑）

- **记录日期：** 2026-12-17（第五阶段第二轮返工排查导出链路时发现）
- **问题描述：** `update_in` 内部走 `cx.with_window(entity_id, ...)`，
  要求该实体是"当前窗口实体"；在自绘浮层回调等非渲染上下文中调用会返回
  Err（静默失败，业务代码不执行且无 panic）。与 KI-019（异步上下文
  open_alert_dialog 不重绘）同源：gpui 窗口级操作对调用上下文敏感。
- **复现条件：** DirPickerView 确认回调里对 AppsView 调 update_in。
- **影响范围：** 所有"浮层/对话框回调 → 更新非当前渲染实体"的链路。
- **当前状态：** 已解决（回调用 `this.update`（无 window 版本）更新实体，
  通知用回调自带的 window 参数）。
- **解决方案：** 异步/回调路径更新实体一律用 update（不带 window）；
  需要 window 的 UI 副作用（通知/对话框）用回调入参的 window 或
  确认调用链处于窗口上下文，update_in 失败时必须有日志兜底。

## KI-022 全屏像素 diff 在含动态数据的页面上会误判（验证方法改进）

- **记录日期：** 2026-12-17（第六阶段实测设备信息页对话框时踩坑，用户指正）
- **问题描述：** 用"点击前后全屏像素 diff 数量"判断对话框/浮层是否弹出，
  在**页面含持续变化的数据**（设备信息页自动刷新：开机时长秒级跳动、
  内存/进程列表变化）时完全失效——不开对话框 diff 也有十几万，
  开了对话框 diff 还是同样量级，导致误判"对话框没弹出来"并一度
  错误怀疑 open_alert_dialog 在 list 行回调里不渲染（实际是正常渲染的，
  用户肉眼可见）。
- **复现条件：** 对任何含定时器刷新/实时数据的页面做前后帧全屏 diff。
- **影响范围：** 仅开发期自动化验证脚本，不影响产品代码。
- **当前状态：** 已规避（第六阶段返工起执行新验证纪律）。
- **解决方案（验证纪律，后续必须遵守）：**
  1. **先冻结数据源再 diff**：关闭自动刷新/暂停采集后再截图对比；
  2. **对话框验证以 OCR 文本为准**：对预期对话框区域（窗口中心
     ±260px）裁剪放大后 OCR，找到标题/按钮文字即判定弹出，
     找不到才判未弹出；像素 diff 只作辅助信号；
  3. **区域 diff 替代全屏 diff**：只统计对话框预期区域的变化，
     避开数据区（列表/计时器）；
  4. 拿不准时用 `has_active_dialog` 类 API 的日志断言兜底
     （open_alert_dialog 返回 DialogId + active 状态打日志）。

## KI-023 Windows 原生标题栏不跟随 gpui 应用内主题（已规避：自绘 TitleBar）

- **记录日期：** 2026-12-18（第六阶段第二轮返工 G3，用户反馈夜间模式刺眼时深挖）
- **问题描述：** 应用内切到深色主题后，Windows 原生标题栏仍是白条。
  两个常规手段都无效：① gpui 的 `App::set_window_appearance` 在非 macOS
  平台是 no-op（源码确认）；② 直接调 DWM `DWMWA_USE_IMMERSIVE_DARK_MODE`
  （attr 20/19 都试）返回 hr=0 成功，但标题栏像素仍是 255,255,255——
  gpui-pre-windows 创建窗口时按系统外观调用过 configure_dwm_dark_mode，
  且窗口用 DirectComposition 渲染，事后改属性不触发重绘。
- **复现条件：** Windows + 系统浅色 + 应用内深色主题。
- **影响范围：** 全部窗口的原生标题栏区域（约顶部 32px 白条）。
- **当前状态：** 已规避（放弃改原生标题栏，改为隐藏它）。
- **解决方案：** 与 Argus（同 gpui-kit 栈的参考项目）同款：
  `WindowOptions = TitleBar::window_options()`（appears_transparent=true）
  隐藏原生标题栏，工具栏用组件库 `TitleBar` 包装——自绘条随主题着色，
  最小化/最大化/关闭按钮、拖拽移动、边缘缩放由组件与 gpui 内建
  （hide_title_bar 模式下 NCHITTEST/NCCALCSIZE 自行处理，源码确认）。
  实测深色模式标题栏区 rgb(33,34,37) 与内容区一体。
- **教训：** 改窗口 chrome 外观优先找组件库既有方案（TitleBar），
  平台 API 的"返回成功"不等于"视觉生效"，必须像素级验证。
- **后续更正（第三轮返工 P1，2026-12-18）：** 上述"用组件库 TitleBar
  包装工具栏"的方案在 Windows 上**不可用于含大量自定义子控件的工具栏**——
  组件 TitleBar 把 children 整个包进 `window_control_area(Drag)` 区域，
  Windows 命中测试返回 HTCAPTION 后内核把按下当拖动窗口，**区内所有
  按钮点击被吞掉**（详见 KI-024）。隐藏原生标题栏（appears_transparent）
  的做法保留，但标题栏内容改为自建（按钮区不设 Drag、仅空白间隔设 Drag、
  窗口控制按钮各设 Min/Max/Close 区域）。

## KI-024 组件库 TitleBar 拖拽区吞掉 children 按钮点击（Windows，已踩坑）

- **记录日期：** 2026-12-18（第六阶段第三轮返工 P1，用户反馈右上角按钮全部点不动）
- **问题描述：** gpui-component `TitleBar::new().child(工具栏)` 后，工具栏内
  所有 Button（刷新/底部面板/主题/设备下拉/侧栏折叠）点击完全无响应——
  无日志、无配置变化、无 panic。根因：TitleBar 的 children 容器调用
  `window_control_area(WindowControlArea::Drag)`，Windows 平台
  `handle_hit_test_msg` 对 Drag 区返回 `HTCAPTION`，随后
  `WM_NCLBUTTONDOWN` 进入系统拖动窗口流程（DefWindowProc），
  **gpui 永远收不到该区域的 click 事件**。组件自带的 min/max/close
  按钮能用是因为它们在 children 之外、各自注册了 Min/Max/Close 区域。
- **复现条件：** Windows + 组件 TitleBar 包裹任何含可点击子元素的自定义工具栏。
  macOS/Linux 不受影响（标题栏拖拽实现不同）。
- **影响范围：** 所有把交互控件放进组件 TitleBar 的窗口（本项目顶部
  工具栏整排按钮，第二轮返工 G3 引入、第三轮用户实测发现）。
- **当前状态：** 已解决（第三轮返工 P1：弃用组件 TitleBar 包裹，
  自建标题栏；appears_transparent 隐藏原生标题栏保留）。
- **解决方案（模式）：**
  ```
  h_flex()  // 自建标题栏容器
    .child(按钮组…)            // 正常客户区，可点击
    .child(div().id("drag")    // 仅空白间隔可拖动
        .flex_1().h_full()
        .window_control_area(WindowControlArea::Drag))
    .child(div().id("min").window_control_area(WindowControlArea::Min)…)
    .child(div().id("max").window_control_area(WindowControlArea::Max)…)
    .child(div().id("close").window_control_area(WindowControlArea::Close)…)
  ```
  窗口控制区点击经 gpui NC 命中测试触发原生最小化/缩放/关闭，无需自绑
  on_click（关闭走 WM_CLOSE → on_window_should_close 保存，KI-006 不变）。
- **教训：** ① 交互控件绝不能放进 Drag 窗口控制区（Windows 下点击被
  内核吞掉且无任何日志痕迹，比 KI-015 的静默失效更难察觉）；
  ② 布局重构后必须**逐个按钮**做点击→日志/配置断言的交互验证，
  只看渲染截图无法发现此类事件层缺陷。

## KI-025 macOS 交叉验收四点问题（标题栏红绿灯/监控图表布局塌缩/拖拽/应用菜单，已修复）

- **记录日期：** 2026-12-18（第六阶段 macOS 交叉验收，用户三轮实测发现）
- **问题描述（四处，均为 Windows 单平台开发盲区）：**
  1. **标题栏（M1，首轮发现）**：macOS 上右上角错误显示 Windows 式最小化/
     最大化/关闭按钮，且系统红绿灯盖住应用标题。根因：自建标题栏（P1）
     未按平台分支——macOS 的红绿灯是系统原生按钮（appears_transparent
     只隐藏标题文字，红绿灯仍在左上角），自绘 min/max/close 属重复且错位；
     内容区也没留红绿灯的左内边距（gpui-component 用
     TITLE_BAR_LEFT_PADDING=80px）。
  2. **监控图表（M2，四轮误判后定位真因）**：设备信息页 CPU/内存/磁盘/
     网络四栏图表在 macOS 不显示（数据文字正常）。**真因是响应式布局
     塌缩，与渲染管线无关**：监控条原嵌在左列（render 主体
     `h_flex` 的左子项），左列宽度 = 窗口 − 侧栏 220 − 页面内边距 16 −
     间隙 8 − 进程面板 480（固定）；每栏再减 px_3 内边距 24 + gap_2 8 +
     **数据区固定 115px**，留给图表区的宽度 = 栏宽 − 147。macOS 默认
     窗口宽 1280（main.rs `Bounds::centered(size(1280,800))`）→ 左列仅
     ~556px → 每栏 ~138px → 图表区 **−9px**，被 `.flex_1().min_w_0()`
     压成**零宽**。容器零宽时无论画 path/div/paint_quad 都不可见，而
     数据文字（flex_none 固定 115px）与顶部色点（6px）永远正常——造成
     「图表不渲染」的假象。
     **Windows 本地复现**：把窗口从 1484 缩到 1280，像素扫描四色从
     360~2673px 骤降到仅剩 24~28px（即 6px 色点），图表本体消失——
     与 macOS 现象完全一致，证实与平台/渲染后端无关。
     前四轮（M2 官方 Area/Line、M2b div 竖条、M2c 绝对 px、M2d
     paint_quad 直绘）全在换渲染原语，因方向错误全部无效；用户 Windows
     窗口宽 1484（图表区正宽）一直正常，故误判为「仅 macOS 坏」。
  3. **标题栏拖拽（M3，二轮发现）**：macOS 上操作栏无法拖动窗口。根因：
     gpui-pre-macos 的 `on_hit_test_window_control` 是**空实现**——
     `window_control_area(Drag)` 只在 Windows 的 NC 命中测试生效。
  4. **应用菜单（M4，二轮发现）**：macOS 上无法点击左上角苹果图标、
     应用不在菜单栏。根因：gpui_kit 从不调用 `set_menus`，macOS 应用
     没有主菜单时菜单栏/应用菜单异常（AppKit 硬性要求）。
- **复现条件：** 窗口宽度 ≤ ~1300px（图表区被压成零宽）即触发，与平台
  无关——macOS 默认窗口 1280 必然命中；Windows 已在 1280 宽度本地复现。
  标题栏/拖拽/菜单三点为 macOS 专属（Windows 无法复现，以 gpui 源码
  分析 + 用户实测定位）。
- **影响范围：** ① 全部窗口的标题栏观感与操作；② 设备信息页监控条图表
  （任何窗口宽度不足时，双平台均会塌缩）；③ 窗口拖动；④ macOS 应用菜单。
- **当前状态：** 已修复（四处；图表塌缩已在 Windows 1280/1500 双宽度
  实测验证，macOS 三点待用户复验）。
- **解决方案：**
  1. M1：`cfg!(target_os = "macos")` 时——容器左内边距 80px 避让红绿灯；
     窗口控制按钮（min/max/close + 分隔线）整体不渲染（原生红绿灯已覆盖）；
     非 macOS 行为不变。
  2. M2e：**布局修复**——监控条从左列内嵌改为**页面底部通栏**
     （render 主体 v_flex 的最后一个 child，宽度 = 整个页面宽，
     1280 窗口下每栏图表区 ~163px、1500 下 ~215px，永不塌缩）；图表
     画法**恢复第一版平滑面积折线**（canvas + PathBuilder 二次贝塞尔 +
     paint_path 渐变填充/1.5px 描边——用户认可的视觉，Windows 实测
     一直可靠，path 管线无罪）；图表容器 `min_w_0` 改 `min_w(px(40.))`
     保底 + `overflow_hidden`，极窄窗口下宁可溢出裁剪也不归零。
     Windows 1280/1500 双宽度像素扫描实测四色曲线全部渲染。
  3. M3：drag spacer 双机制并存（gpui-component TitleBar 同款）——
     `window_control_area(Drag)`（Windows NC 命中）+ `on_mouse_down →
     window.start_window_move()`（macOS 走 performWindowDragWithEvent:；
     Windows 上该方法为 no-op，且 Windows 的 Drag 区收不到 gpui 鼠标
     事件，两者天然互斥不冲突）。
  4. M4：main.rs `cx.set_menus()` 注册标准菜单（App 菜单：Services/Hide/
     HideOthers/ShowAll/Quit；Edit 菜单：os_action 剪贴板四件套接系统
     响应链）；Quit/Hide 等经 `cx.on_action` 全局监听接 App::quit/hide。
     gpui-pre 不内置 Zed 系 actions（属 zed_actions crate），用
     `actions!` 宏自定义。Windows/Linux 下 set_menus 无视觉效果，无害。
- **教训：**
  1. **涉及窗口 chrome 的代码必须按平台分支**：macOS 红绿灯/Windows 三键
     三种形态；window_control_area 是 Windows-only 机制，跨平台拖拽
     必须双机制并存；
  2. **macOS 应用必须 set_menus**：没有主菜单连苹果菜单都不可点，
     gpui_kit 不代办，应用自己注册；
  3. **「某平台元素不显示」先查布局尺寸，再查渲染原语**：容器被 flex
     压成零宽时，任何画法（path/div/quad）都不可见，换渲染 API 是
     徒劳。排查顺序应是——① 该元素的 bounds 宽高是否为正（加临时日志
     或在 paint 回调打印 bounds）；② 是否被 `min_w_0`/`overflow_hidden`
     裁掉；③ 才轮到怀疑渲染后端。本例四轮全在换原语，方向从一开始
     就错了；
  4. **平台差异优先怀疑「默认尺寸/布局」而非「渲染后端」**：macOS 默认
     窗口 1280 vs 开发者 Windows 窗口 1484，一个宽度差触发了布局塌缩，
     却长期被误判为「Metal 渲染管线坏」。跨平台问题若「Windows 好、
     macOS 坏」，先在 Windows 上把窗口调到 macOS 的默认尺寸复现——
     本轮正是这样在本地一击定位；
  5. **`flex_1 + min_w_0` 是可塌缩到零的危险组合**：内含图表/图像等
     不可为零的元素时，必须给 `min_w(px(N))` 保底或改用固定/通栏布局。

## KI-026 录屏中设备断开时设备端临时文件可能残留（已知边界）

- **记录日期：** 2026-12-18（第七阶段真机实测发现）
- **问题描述：** 录屏进行中设备断开（adb disconnect / 断网）时，本地
  adb 进程以退出码 255 结束，服务给出中文提示「录屏中断：设备已断开」
  并尽力发起 `rm -f /data/local/tmp/adbdesk_record_*.mp4` 清理——但设备
  已不可达，清理命令必然失败（仅 WARN 日志）。设备重新连接后，该临时
  文件仍留在 /data/local/tmp（设备端 screenrecord 进程随 adbd 会话断开
  而终止，不会继续增长）。
- **复现条件：** 录屏中 adb disconnect 或设备断网。
- **影响范围：** 仅设备端 /data/local/tmp 下最多一个 adbdesk_record_*
  文件（几十 KB~几十 MB）；不影响功能正确性。
- **当前状态：** 已规避（接受为平台边界，与 KI-016 同族：设备不可达时
  无法执行任何清理）。缓解：临时文件路径固定前缀 adbdesk_record_，
  用户可经文件管理页 /data/local/tmp 手动删除；后续可考虑重连后检测
  并提示清理（暂不实现，避免过度设计）。

## KI-027 自动化验证时前台焦点被他人程序持续抢占（验证方法改进）

- **记录日期：** 2026-12-19（第八阶段真机实测期间发现）
- **问题描述：** 开发机为共用环境，实测期间其它程序（飞书/钉钉/浏览器）
  持续抢占前台焦点：SetForegroundWindow + AttachThreadInput（KI-008 模式）
  返回成功但瞬间被抢回；合成点击落到错误窗口（实测曾误点到其它程序的
  列表项），OCR 截到的是别人程序的画面，导致多轮「点击无反应」假象。
- **复现条件：** 共用开发机 + 其它前台活跃程序 + 依赖焦点的自动化验证。
- **影响范围：** 仅开发期自动化验证脚本，不影响产品代码。
- **当前状态：** 已规避（第八阶段起执行新验证手段）。
- **解决方案（验证纪律补充）：**
  1. **SetWindowPos HWND_TOPMOST 置顶目标窗口**再截图/点击（验证完
     HWND_NOTOPMOST 还原）——置顶窗口不被普通窗口遮挡；
  2. **WM_MOUSEWHEEL 直发目标窗口句柄**（SendMessage，lParam 带坐标）
     替代依赖光标位置的滚轮事件，实现页面滚动；
  3. 每次点击后**立即以应用日志断言点击是否到达**（如「切换页面到：X」
     「投屏启动」），不依赖截图判断点击有效性——日志是唯一可靠信号；
  4. 截图分析前先 OCR 确认画面里有目标应用内容（如「ADBDesk」标题），
     防止分析别人窗口的画面（KI-011 教训「死后截图」的同族问题：
     「错窗截图」）。

## KI-028 设备端 su 语法不统一：Magisk `su -c` 在 AOSP 简单 su 上失效

- **记录日期：** 2026-12-23（第十一阶段返工 R4，用户反馈真机 172.16.14.18
  有 root 但探测失败）
- **问题描述：** Android 设备 su 实现分两类：Magisk su 支持 `su -c '<cmd>'`；
  AOSP 简单 su（/system/xbin/su，setuid root）把 `-c` 当目标 uid 解析，
  报 `su: invalid uid/gid '-c'`。项目早期（第三阶段文件管理 root 回退、
  第十一阶段 M4 抓包）都写死 `su -c`，在 AOSP su 设备上**静默失败**
  （探测返回无 root → 功能被拒或降级，无报错提示）。
- **复现条件：** 设备使用 AOSP 简单 su（非 Magisk 系）。
- **影响范围：** 一切设备端 root 命令（文件管理 root 回退、网络监控
  tcpdump 抓包/pidfile 清理、能力探测）。
- **当前状态：** 已修复（D-036）。
- **解决方案（纪律）：** 设备端 root 命令**一律**经
  `infra::process::su_root_cmd()`（`su 0 sh -c '<cmd>'`，真机双验证
  Magisk/AOSP 通吃：首参 `0` 是两类 su 共同的目标 uid 语义，内层 sh -c
  执行复合命令）。**禁止**在服务层手写 `su -c` 或裸 `su` 字符串；
  新增 root 能力时复用该单点函数。

## KI-029 PopupMenuItem handler 里 `weak.update_in` 对子页面实体静默失败

- **记录日期：** 2026-12-23（第十一阶段 M5，导出下拉菜单真机自动化实测
  发现：点击菜单项零反应、零日志、菜单不关闭）
- **问题描述：** gpui `WeakEntity::update_in` 内部走
  `cx.with_window(entity_id, ...)`——只有**窗口根实体**（open_window 创建
  的那个）注册了当前窗口，子页面实体（Root 里 `cx.new` 创建的
  NetworkMonitorView 等）调用返回 `Err("entity has no current window")`。
  若用 `let _ = weak.update_in(...)` 吞掉 Result，就是**完全静默失败**：
  点击事件到了、handler 也执行了，但业务闭包一行不跑。同文件里
  `cx.spawn` 异步任务内的 `this.update_in` 能工作，是因为异步上下文持有
  window 映射，与事件回调路径不同——两者极易混淆。
- **复现条件：** PopupMenuItem/Button 的 on_click 等事件回调中，对非窗口
  根实体调 `weak.update_in(cx, |view, window, cx| ...)` 且忽略返回值。
- **影响范围：** 一切需要 `&mut Window` 的事件回调业务（prompt_for_new_path/
  prompt_for_paths/open_alert_dialog/push_notification 等）。
- **当前状态：** 已修复（M5 导出菜单改为捕获外层 `window`：
  `on_click(move |_, window, cx| weak.update(cx, |view, cx| view.export_diagnostic(scope, window, cx)))`）。
- **解决方案（纪律）：** 事件回调 handler 的第二个参数**本身就是
  `&mut Window`**（gpui-component 的 on_click 签名
  `Fn(&ClickEvent, &mut Window, &mut App)`）——直接捕获使用，
  **禁止**绕道 `update_in`；`update_in` 只允许出现在 `cx.spawn` 异步任务内
  （该路径的窗口映射有效，页面既有先例）。写回调时对
  `weak.update/update_in` 的 Err 分支至少 `tracing::warn`，不得裸 `let _ =`
  吞掉（本 KI 排查因此多耗一轮）。

## KI-030 配置放程序运行目录后，exe 在只读位置会保存失败（D-038 边界）

- **记录日期：** 2026-12-23（返工 R5，D-038 配置便携化迁移）
- **问题描述：** 配置从用户目录（`%APPDATA%\adb-desk\config`）迁到
  **exe 所在目录/config/**（便携化）。若 exe 被放在
  `C:\Program Files\` 等受 UAC 保护的目录，普通权限进程无法在其下创建/
  写入 config 目录，`AppConfig::save()`、CA 证书持久化、api_debug.json
  都会写盘失败。
- **复现条件：** 应用安装在需要管理员权限写入的目录（Program Files 等），
  以普通权限运行。
- **影响范围：** 配置不落盘（主题/窗口位置/设备别名/默认导出目录/CA 证书
  等重启后丢失；HTTPS 解密每次生成新 CA 需设备重装）。功能仍可用，
  只是不持久化。
- **当前状态：** 已规避（接受为便携化方案的固有边界）。`save()` 写失败
  只记 `tracing::error` 中文日志、不崩溃、不阻断 UI（既有健壮行为）。
  便携化方案的预期使用形态是解压到用户可写目录（如 `D:\adb-desk\`），
  此时无任何问题。
- **后续可选缓解（暂不实现，避免过度设计）：** 启动时探测 config 目录
  可写性，不可写则中文提示「当前目录无写入权限，配置不会保存，建议将
  应用移动到用户可写目录或以管理员运行」；或回退到用户目录。待用户实际
  遇到再评估。

## KI-031 页面实体 Context 内经 WeakEntity 再 update 同一实体 = 重入闪退

- **记录日期：** 2026-12-23（返工 R5，共享导出辅助 export_flow 真机验证：
  API 调试页点「导出 HAR」（export_dir 已设的直落分支）进程直接闪退，
  无 panic 堆栈——GPUI 实体借用冲突的典型形态）
- **问题描述：** 页面方法（已持有 `&mut Context<Self>`，实体被框架 lease）
  内部再调 `this.update(cx, ...)`（this = 自身 WeakEntity）= 对同一实体
  二次 lease → GPUI 检测借用冲突直接 abort。共享辅助函数若设计成
  「一律经 WeakEntity 回调」，同步直落分支就会踩中此雷；而**延迟回调**
  （DirPicker 确认等，调用栈已退出、lease 已释放）用 WeakEntity::update
  是安全的——同一函数两分支必须区别对待。
- **复现条件：** 在实体自身的事件回调/方法执行期间，对同一实体调
  WeakEntity::update（含经共享 helper 间接调用）。
- **影响范围：** 任何抽取「同步 + 异步回调」两态共享辅助的场景。
- **当前状态：** 已修复（export_flow::resolve_export_dir 签名改收
  `view: &mut T`——直落分支直接同步调用；仅 None 分支的 DirPicker 延迟
  回调内用 `this.update`。三处调用点修正后真机复验通过）。
- **解决方案（纪律）：** ① 页面方法内操作 self 直接用 `&mut self`
  （已在 lease 中），**禁止**绕 WeakEntity 自更新；② 共享 helper 需要
  双分支时签名同时收 `view: &mut T` 与 `this: WeakEntity<T>`，同步分支
  用前者、延迟回调用后者；③ 与 KI-011（render 内禁 read_with/update
  正在渲染的实体链）同源——GPUI 实体同一时刻只允许一个 lease，
  「谁持有 lease 谁直接改，跨栈才走 weak」。

## KI-032 Linux 下自绘窗口按钮失效：gpui NC 命中测试是空实现（返工 R6）

- **记录日期：** 2026-12-24（返工 R6，第 1 点「完善 Linux 支持」）
- **问题描述：** 自绘标题栏的最小化/最大化/关闭按钮只挂
  `window_control_area(Min/Max/Close)`，依赖 gpui 的 NC（非客户区）命中
  测试触发原生行为。**实测核对 gpui-pre-linux 0.3.16 源码：X11
  （linux/x11/window.rs:1770）与 Wayland（linux/wayland/window.rs:2039）
  的 `on_hit_test_window_control` 都是空函数体**（headless 亦然），
  回调从未被注册 → Linux 下这三个按钮点了完全没反应。
  Windows 正常（gpui-pre-windows events.rs:993-999 返回
  HTCLOSE/HTMINBUTTON/HTMAXBUTTON，NC 路径处理点击）。
  macOS 不渲染自绘按钮（系统红绿灯），不受影响。
- **复现条件：** Linux（X11 或 Wayland）运行，点自绘标题栏窗口按钮。
- **影响范围：** 仅 Linux 的窗口最小化/最大化/关闭；拖拽区同理依赖
  `on_mouse_down → start_window_move()` 兜底（返工 M3 已加，故拖动正常）。
- **当前状态：** 已修复（返工 R6）——`title_bar.rs::window_button` 增加
  `on_click` 兜底：`Min → window.minimize_window()`、`Max →
  window.zoom_window()`、`Close → 先 root.save_on_close(window, cx) 再
  window.remove_window()`。
- **两个关键陷阱（务必注意）：**
  1. **`Window::remove_window()` 不触发 `on_window_should_close`**
     （app.rs:3562 只做内部表移除），直接调用会**绕过 KI-006 的配置保存**
     （窗口位置/列宽等全部丢失）。故关闭兜底必须自己先调 save_on_close。
  2. **Windows 不会双执行**：NC 命中测试返回非 HTCLIENT 后，鼠标事件走
     NC 消息路径（events.rs handle_nc_mouse_*，`return Some(0)` 阻断默认
     窗口过程），普通 click 事件不会派发到该元素，因此 on_click 与 NC
     机制在 Windows 上互斥、在 Linux 上互补——两机制并存是安全的。
- **验证限制：** 本机（Windows）无 Linux 链接器与 C 交叉工具链（cc-rs
  需 x86_64-linux-gnu-gcc，ring 的 C 构建依赖），无法 cargo check 整包；
  已用 rustc --target x86_64-unknown-linux-gnu 对全部 4 处
  `cfg(target_os="linux")` 代码做交叉类型检查（并用「故意注入类型错误
  应报错」反向验证分支真被编译）。**运行时行为待 Linux 实测**。

## KI-033 use_keyed_state 输入框被渲染期同步块逐键抹除（返工 R6，第 10 点 bug 根因）

- **记录日期：** 2026-12-24（返工 R6，用户反馈「设置页手动输入 adb/scrcpy
  路径点击应用无效」）
- **问题描述：** 设置页手动路径输入框旁有「配置值变化时同步输入框」的逻辑：
  ```rust
  let input = window.use_keyed_state("adb-path-input", cx, /* init 回填配置值 */);
  if let Some(path) = configured_path {
      if input.read(cx).value() != path {          // ← 每次渲染都比较
          input.update(cx, |s, cx| s.set_value(path, window, cx));  // ← 回写配置值
      }
  }
  ```
  gpui 的 `use_keyed_state` 内部注册 `observe_keyed_state`，会把该 state
  实体的每次 notify 转发给当前视图触发重渲染；而 InputState **每次按键都
  emit Change + notify**（光标闪烁也会）。于是形成闭环：敲一个字符 →
  notify → Root 重渲染 → 进设置页 render → 发现「输入内容 ≠ 配置值」→
  `set_value(配置值)` 把这个字符抹掉。结果：**只要配置里已有值，用户根本
  无法输入新路径**，点「应用」提交的始终是旧值 = 表现为「点了没反应」。
  注释「仅当内容不同，避免打断用户输入」的判断逻辑恰好反了——打字过程中
  「不同」正是常态。
- **复现条件：** 渲染期（render 函数体内）对 use_keyed_state 的输入框做
  「与某外部值比较后 set_value 回写」的同步，且该外部值在用户输入期间不变。
- **影响范围：** 一切「函数式页面 + use_keyed_state 输入框 + 渲染期回写
  外部值」的组合。设置页 adb/scrcpy 两处均中招（返工 R6 已修）。
- **当前状态：** 已修复——引入包装 state `PathInputState { input, synced_from }`，
  只在 `synced_from != 当前配置值` 时回写一次（配置真变化：应用成功写回 /
  重新自动检测清空），用户打字不改变 synced_from 故零干扰。
- **解决方案（纪律）：**
  1. **渲染期禁止无条件回写输入框内容**——必须先判断「同步源是否真的变了」
     （记住上次同步值，只在源变化时写一次），不得用「内容不同就写」；
  2. 需要「外部值 → 输入框」单向同步时，把上次同步值一起存进 keyed state
     （包装结构体），而不是每帧与渲染快照比较；
  3. 关联反馈不可静默：本次还有第二重「看起来无效」——手动路径探测失败时
     `apply_detection` 静默回退到其他候选、无日志无提示，用户看不到任何
     变化。已补 `manual_rejected` 字段 + 设置页红色警告条 + apply 日志。
     **规则：用户显式操作后必须有可见反馈（成功/失败都要），静默回退等于 bug。**

## KI-034 虚拟列表 Scrollbar 直接放裸 div 父容器 → 被布局到右下角只剩一小截

- **记录日期：** 2026-12-25（返工 R7 三次修正，用户反馈「滚动条确实有，
  但显示在右下角底部，一滑动就没有了」并附截图）
- **问题描述：** 七处虚拟列表直接写
  `div().relative().child(list).child(Scrollbar::vertical(&state).mode(Always).viewport_from_layout())`。
  gpui-pre 的 `Scrollbar` 元素在 `request_layout` 里把自身样式设为
  `position: absolute`、`width/height: 100%` 且 **不设置任何 inset**；
  而 gpui 中裸 `div()` 的默认 `display` 是 `Block`（不是 flex！只有
  `v_flex()/h_flex()/.flex()` 才是 flex）。在 block 布局里，绝对定位子
  元素 auto inset 的静态位置落在前一个流内子元素之后（列表是
  `size_full()` 占满整高），于是 Scrollbar 被摆到父容器底部；滚动时
  滑块随偏移移出可视区被父级 `overflow_hidden` 裁掉，表现为「一滑就没了」。
  在 flex 父容器里（如 gpui-component 的 `List`：`v_flex().relative().size_full()`）
  绝对定位子元素的静态位置区是容器内容盒，直接放才是正确的——所以只看
  `List` 源码照抄会踩坑。
- **影响范围：** 所有把 `Scrollbar`（或任何「absolute + 100% 且无 inset」
  的自定义 Element）直接挂在裸 `div()` 下的地方。返工 R7 七处均已修。
- **当前状态：** 已修复——七处统一按 gpui-component `Scrollable::render_scrollbar`
  的做法包一层 `div().absolute().inset_0()` 全尺寸包裹层，包裹层是唯一父级，
  Scrollbar 的静态位置回到左上角、宽高 100% 铺满列表区。
- **解决方案（纪律）：** `Scrollbar` 叠加到普通 `div()` 容器上时，必须包一层
  `div().absolute().inset_0()`（与 gpui-component 一致）；或者把父容器改成
  `v_flex()`/`.flex()`。不要依赖「父容器 `.relative()` 就够了」。

## KI-035 `img(Arc<Image>)` 的 gpui 资源缓存永不回收 → scrcpy 宫格定时刷新内存飙升

- **记录日期：** 2026-12-25（用户反馈：进入 scrcpy 投屏模块且连接设备后，
  ADB Desk 进程内存从 <40MB 飙升到 400MB+ 且持续上涨）
- **根因（gpui-pre 0.3.16 源码核对）：**
  1. `Image::from_bytes(format, bytes)` 的 `id = hash(&bytes)`（`platform.rs`
     `from_bytes`），每次 `adb exec-out screencap -p` 的 PNG（含状态栏时间等）
     字节都不同 → 每轮都是新的 `ImageId`；
  2. `img(Arc<Image>)` 在 prepaint 走 `ImageSource::Image(data) =>
     window.use_asset::<AssetLogger<ImageDecoder>>(data, cx)`，`asset_entry`
     把**解码后的 `Result<Arc<RenderImage>, _>`（全分辨率 BGRA，1080p ≈ 8MB、
     2K ≈ 16MB）永久缓存在 `App.loading_assets`**，注释明言
     "Pending loads and completed results are cached until [`Self::remove_asset`]"，
     没有任何自动淘汰；窗口 sprite atlas 用 `Weak<RenderImage>` 判断图片是否
     已释放，强引用一直在缓存里故纹理也不会及时回收；
  3. scrcpy 页面宫格自动刷新（默认开、每 5 秒一轮）每轮对每台在线设备重拍
     screencap 并 `Image::from_bytes` 替换 `GridCell.image`，旧图只从格子字段
     丢弃、从未 `remove_asset` → 每 5 秒 × 设备数 永久新增 ~8–16MB，几分钟即
     400MB+。同理：投屏页连续截图预览/历史预览切换、文件管理图片预览每次
     替换都会新增一份缓存（只是触发频率低）。
- **影响范围：** 所有用 `Image::from_bytes` 动态生成、且会被替换/丢弃的
  `img(Arc<Image>)`（原 `scrcpy.rs` 宫格 + 截图预览、`file_manager.rs` 图片预览）。
- **当前状态：** 已修复。
  - 初版修复（R7 四次修正）：新增 `ui::release_image_asset(&Arc<Image>, &mut App)`
    （`ImageSource::Image(image).remove_asset(cx)`），在替换/清理旧图前调用：
    `scrcpy.rs`（refresh_grid / prune_grid / replace_preview）与
    `file_manager.rs`（`FileBrowser::replace_preview` 统一释放旧图）。
  - **2026-12-25 追加修正（D-054，同时解决刷新闪烁）**：`scrcpy.rs` 不再把
    `Image::from_bytes` 交给 `img(Arc<Image>)` 走 `App.loading_assets` 异步解码
    （异步完成前 `img` 返回 None 造成刷新闪空白）；改为后台执行器
    `Image::to_image_data()` 预解码为 `RenderImage`，主线程原子替换后直接
    `img(Arc<RenderImage>)` 同步绘制（不经 App 资源缓存）。
  - **2026-12-25 再次调整（D-057）**：不再在更新回调里主动 `cx.drop_image`；
    只释放 `Arc<RenderImage>`，由 gpui-pre 0.3.16 的帧边界
    `reap_dropped_images` 自动回收纹理（避免更新中途销毁在途帧/独立大纹理的
    竞态与二次 pending drop）。`file_manager.rs` 仍走 `ImageSource::Image` +
    `release_image_asset`。
- **2026-12-25 追加根因（D-057，正式版投屏页闪退/卡死）：** `operation_log.rs`
  非 Windows 分支的 `struct Tm` 缺少 `tm_gmtoff`/`tm_zone` 导致 `localtime_r`
  栈越界写入，release 下破坏 `App` 引用，在 `scrcpy.rs` 首轮宫格刷新后的
  `cx.notify()` 崩溃/卡死。已改为对齐 128 字节缓冲区并修复；详见 DECISIONS D-057。
- **解决方案（纪律）：** gpui-pre 中 `img(Arc<Image>)` 依赖 App 级资源缓存，
  **不会**随 `Arc<Image>` 释放自动回收。凡动态生成/会替换的 `Image`，替换时必须
  调用 `ImageSource::Image(old).remove_asset(cx)`（或统一用
  `crate::ui::release_image_asset`）；若同时要求无闪烁刷新，改用后台预解码
  `RenderImage` + `img(Arc<RenderImage>)`，只释放旧 `Arc` 即可由 gpui-pre
  帧边界自动回收纹理（不要再主动 `drop_image`，见 D-057）；渲染期禁改状态、
  释放操作放事件/异步回调。定期刷新图片的界面须在替换/移出列表/关闭预览时
  释放旧 Arc。

## KI-036 正式版（release）进入投屏页闪退/卡死（已修复，D-057）

- **现象：** debug 正常；`cargo build --release` 下 macOS Intel（14.8.9）
  进入投屏页 100% 闪退（带符号构建复现时卡死），Windows release 进入投屏页
  卡死。两者都是 D-056 验证通过后出现。
- **根因：** `operation_log.rs` 非 Windows 分支的 `localtime_r` 缓冲区
  （`struct Tm` 仅前 9 个 int）小于平台真实 `struct tm`（macOS/Linux 在
  isdst 后还有 `tm_gmtoff`/`tm_zone`），栈越界写 16 字节；release 优化布局下
  破坏相邻 `App`/上下文引用，首轮宫格刷新调用 `local_timestamp()` 后
  `cx.notify()` 崩溃（lldb：`App::notify` hash map 访问非法地址 0x7540）。
- **修复：** `TmBuf([u8; 128])` 对齐零初始化缓冲区，只读前 9 个 int；
  Windows `GetLocalTime` 结构一致不变。同时移除更新回调中的主动
  `cx.drop_image(..., None)`，改由 gpui-pre 帧边界自动回收纹理（D-057）。
- **当前状态：** 代码已修复并通过 290/290 单测与编译检查；**macOS release
  投屏页验收通过（2026-12-25 用户反馈）**；Windows release 仍待复验，若仍
  卡死需进一步采集该平台日志（release 无控制台，需临时文件日志）定位。

## KI-037 XP 经典主题的已知外观边界（D-061，暂不处理）

- **范围：** 底层 `gpui-component` 控件保持原组件结构；通过 `ThemeConfig`
  调整颜色/3~4px 圆角/边框，并在标题栏、侧栏、设备信息页按 XP 激活状态做局部
  皮肤增强（三段高光标题栏、白色圆角立体窗口按钮、XP 任务窗格侧栏、卡片浮雕
  渐变、XP 普通按钮与工具栏双线分隔）。经典 XP 滚动条箭头、全控件 3D 倒角、
  分组框经典分隔线、系统彩色经典图标集仍未复刻（当前保留 Lucide 单色图标）。
- **字体：** 不打包 Tahoma/宋体；Windows 设 `font.family="Tahoma"`，中文缺字依赖
  GPUI/系统字体回退；macOS 无 Tahoma，走系统默认字体近似。
- **标题投影：** GPUI 0.3.0 无原生 `text_shadow`，XP 标题使用深蓝半透明底层 +
  白色顶层双层偏移模拟，若个别布局下偏移感异常需微调。
- **状态：** 已知边界/设计取舍，非缺陷；如后续要求像素级复刻再单独立项评估。
