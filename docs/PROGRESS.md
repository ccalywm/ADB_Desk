# ADB Desk 开发进度

> 每完成一个任务必须及时更新本文件。这是更换 AI 窗口后的首要交接依据。

## 当前状态

- **当前阶段：第二阶段（ADB 路径检测和设备管理）—— 开发与真机实测完成，待用户验收**
- 第一阶段：已验收通过（2026-12-14，git b3f24a5）
- 更新日期：2026-12-14

## 第一阶段（已验收）

- [x] 1.1–1.16 全部完成：GPUI 骨架、布局、导航、主题、配置持久化、非阻塞验证
- 验收方式：程序化交互实测 8 项全部通过（详见 git b3f24a5 提交说明）

## 第二阶段已完成任务

- [x] 2.1 `domain/device.rs`：Device/DeviceState/ConnectionType 模型 +
      devices -l / track-devices / getprop 解析 + 长度前缀分帧（13 个单元测试全过）
- [x] 2.2 `infra/process.rs`：async-process 封装——一次性命令（超时竞速/取消/kill 句柄，
      Drop 自动终止）+ 长驻流式进程（字节块 channel，Stdout/Stderr/Exit）+
      `quote_device_arg` 设备端转义（第三阶段启用）；Windows CREATE_NO_WINDOW
- [x] 2.3 `services/adb/locator.rs`：AdbLocator 多候选路径收集
      （用户配置 > PATH 全部 adb > ANDROID_HOME/SDK_ROOT > 各平台常见位置），
      版本解析；多版本冲突检测报告（KI-002，只提示不处理）
- [x] 2.4 `services/adb/service.rs`：AdbService 统一 ADB 出口——argv 数组、
      15s 默认超时、结构化中文错误（保留 ADB 原始输出）、
      version/devices/getprops/connect/pair/restart_server
- [x] 2.5 `services/device_service.rs`：track-devices 事件驱动监听（数据到达驱动，零轮询）+
      指数退避重连（500ms→8s）+ 新上线设备异步拉取详情（getprop）+
      别名/收藏注入 + EventEmitter 事件 + Drop 自动 kill track 进程
- [x] 2.6 `config.rs` 扩展：adb_path（手动指定/留空自动检测）、devices 表（alias/favorite）
- [x] 2.7 UI 设备管理页：设备卡片（状态点/显示名/型号/Android 版本/API/连接类型/序列号）、
      异常状态中文提示（unauthorized/offline hint）、收藏切换、重命名对话框、
      无线连接对话框（adb connect）、无线配对对话框（adb pair，配对码不保存不上传）、
      重启 ADB Server（AlertDialog 二次确认 + Danger 样式）、监听状态指示、手动刷新
- [x] 2.8 UI 顶部工具栏：真实设备状态（N 台在线/设备异常/ADB 不可用/监听中），
      设备按钮点击跳转设备管理页；刷新按钮触发 refresh_once
- [x] 2.9 UI 设置页：ADB 区块——当前路径与版本、全部候选列表（来源+版本+选中标记）、
      版本冲突中文警告、手动指定路径输入框（应用/留空恢复自动检测）
- [x] 2.10 修复 KI-009：Windows 上 track-devices 长度前缀按 `\n` 计数但实际输出 `\r\n`
      导致的分帧错位（真机实测发现，已修复并补单测）
- [x] 2.11 修复 KI-010：use_keyed_state 在事件回调中调用触发 debug_assert 崩溃，
      改用 cx.new 创建对话框 InputState

## 第二阶段真机实测记录（2026-12-14，Windows，2 台真实设备）

设备：GEY6R20521019554（USB，AQM-AL10，Android 10/API 29）+
172.16.14.7:5555（无线，RK3562，Android 13/API 33）。全部通过日志与配置文件核实：

1. **ADB 自动检测**：启动 1 秒内选定 `C:\app\asSdk\platform-tools\adb.exe`（版本 37.0.1），
   日志确认；检测到本机双 adb（KI-002）候选列表生效。
2. **双设备检测**：track-devices 启动即推送两台设备（USB + 无线），
   状态"已连接"，详情（型号/Android 版本/API）异步拉取成功。
3. **断开事件**：`adb disconnect` 后立即收到"离线→移除"两条事件（无轮询延迟）。
4. **重连事件**：`adb connect` 后立即恢复设备并补拉详情。
5. **Server 重启自愈**：外部执行 `adb kill-server` → track 进程退出 →
   500ms 退避重连 → adb daemon 自动重启 → 设备列表恢复，全程无人工干预。
6. **收藏持久化**：点击收藏按钮 → config.toml 写入 `[devices.GEY6R20521019554] favorite = true`。
7. **别名持久化**：重命名对话框输入文本 → 保存 → config.toml 写入 alias 字段，
   日志记录变更（自动化输入被中文输入法转换出现乱码属测试环境现象，
   恰好证明输入框→回调→持久化全链路正常）。
8. **UI 渲染**：设备卡片、状态点颜色（绿色在线）、工具栏按钮、对话框均像素级确认。
9. 编译：debug 无警告；单元测试 13/13 通过。

补充验证（同日第二轮）：

10. **ADB 版本冲突检测（KI-002）**：本机双 adb（PATH 中 37.0.1-15733141 与
    35.0.2-12147458）被正确识别，运行日志输出中文警告
    "检测到 ADB 版本冲突：37.0.1-15733141 与 35.0.2-12147458（仅提示，不做处理）"，
    候选列表（路径+来源+版本）完整记录；符合约束 3.1-10 只提示不处理。
11. **重启 ADB Server 确认对话框**：点击设备页「重启 ADB Server」→ AlertDialog
    正常弹出（遮罩+对话框像素 diff 239005）；按 Escape 关闭 → 对话框消失、
    页面恢复（diff=18）、**未触发 kill-server**（日志无 track 退出/重连记录），
    验证约束 3.1-9（仅确认后执行）的取消路径安全。

未实测项（无对应设备条件）：unauthorized 状态展示（需未授权新设备）、
Android 11+ 配对完整流程（对话框 UI 已实现并验证不崩溃，配对成功路径需真机
开配对窗口配合）、「确认重启」按钮的实际执行路径（会中断用户其他 ADB 工具，
本机日常使用中不宜自动化触发；取消路径已验证，restart_server 逻辑经
kill-server 恢复测试间接覆盖）。

验收失败与修复（2026-12-15）：

- **用户验收反馈：点击左下角（侧栏底部）设置按钮卡死后闪退。**
- 复现：debug 版 100% 复现，panic 日志明确
  `cannot read adb_desk::ui::root::Root while it is already being updated`。
- 根因（KI-011）：settings.rs 在渲染期间 `ctx.root.read_with()` 反向读取
  正在被 Root::render 可变借用的实体，GPUI 借用冲突检查 panic。
- 上轮漏检原因：自动化脚本点击后未确认进程存活就分析截图（分析的是崩溃后
  的其他窗口画面）。验证纪律已写入 AGENTS.md 第 4 节第 6 条。
- 修复：Root::render 组装 `RootSnapshot { adb_info, config_adb_path, demo_state }`
  放入 PageContext，设置页只读快照；WeakEntity 仅在事件回调中 update。
  pages/mod.rs 顶部写入约束注释防止复发。
- 回归验证（每步之后均确认进程存活 + 日志无 panic）：
  1. debug 版：侧栏设置按钮 → 设置页正常渲染（内容墨迹 1838）；
  2. 工具栏主题切换 → 页面变化（diff=2975）不崩溃；
  3. 侧栏导航回设备页 → 正常；
  4. 工具栏设置按钮 → 设置页正常（墨迹 1851，与路径 1 特征一致）；
  5. release 版（用户实际使用的构建）完整重走上述路径：全部通过，
     内存 52MB，Responding=True；
  6. 编译零警告，单元测试 13/13 通过。

## 已知问题

见 KNOWN_ISSUES.md。产品相关未决项：无阻塞项。
KI-009/KI-010/KI-011 为本阶段实测（KI-011 为用户验收）发现并已修复的踩坑记录。
KI-002 双 adb 已由候选列表 + 冲突提示机制覆盖。

## 下一步（唯一）

**等待用户确认第二阶段验收，然后进入第三阶段：文件管理器（双栏布局）。**
第三阶段首要任务：infra 扩展设备端 ls 解析（含权限列）→ FileManagerService
（push/pull 进度解析）→ 双栏 UI（本地列 + 设备列 + 快捷路径）→ 权限错误中文分类提示。
