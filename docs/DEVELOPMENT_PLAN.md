# ADB Desk 开发计划

> 本文件是项目全部阶段的规划依据。调整阶段必须先说明原因并更新本文件。
> 当前总体进度：**第十一阶段（外部网络请求监控）M1~M5 与返工 R1~R5 已
> 验收通过；返工 R6（用户新反馈十点）分 4 阶段执行，阶段 1（快速项
> ②④⑤⑧⑩①：设备信息 CPU 去重/Header 复制/填入 API 调试/设备管理快捷
> 按钮/设置页路径 bug 修复+文件选择器/Linux 支持）编码与真机实测完成，
> 等待用户验收后进入阶段 2**；第九阶段 Windows 性能实测已验收
> （2026-12-21），macOS 验证延后（与第八阶段复验合并）。
> 第十/十一/十二阶段规划按用户总指令（2026-12-19）纳入本文件。详见 `PROGRESS.md`。

## 技术调研结论（2026-12-14）

在制定计划前已完成对 GUI 技术栈的实际核查：

1. **gpui-kit `1.1.0`**（2026-12-26 由 `0.13.0` 升级，D-060）是聚合 crate，作为唯一 GUI 依赖引入：
   - 默认 feature 含 `gpui-pre`（现选择官方 `gpui 0.3.0` 独立发布 crates，原 0.13 时代为 `=0.3.16` 快照）和 `component`（gpui-component 1.1.0 组件库）；`gpui-base`/`gpui-kit-assets` 同步 1.1.0。
   - **不再使用 git 依赖**，避免了旧版 gpui-component 必须锁 git rev 的问题。
2. 应用入口模式（来自官方 examples/hello_world，已核实）：
   ```rust
   gpui_kit::application()
       .with_assets(gpui_kit::assets::Assets)  // 缺省会导致图标渲染为空
       .run(|cx| {
           gpui_kit::init(cx);                  // 必须先于任何组件使用
           gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Root))
               .detach_and_log_err(cx);
       });
   ```
3. 侧栏组件（来自官方 examples/sidebar，已核实）：`Sidebar`、`SidebarMenu`、
   `SidebarMenuItem`（`.icon()` / `.active()`）、`SidebarGroup`、`SidebarHeader/Footer`、
   `SidebarCollapsible::{Icon, Offcanvas, None}`、`SidebarToggleButton`，支持折叠。
4. gpui-component 提供 Button、Label、Tab、Table、Input、DropdownMenu、Switch、
   Modal/Dialog、Dock（可停靠面板）、主题（深浅色）等组件，覆盖本项目 UI 需求。
5. 平台支持：gpui-pre 支持 Windows / macOS / Linux；本项目当前只验证 Windows 和 macOS。
6. 仓库 `examples/` 下有 dock、sidebar、window_title、system_monitor 等示例，
   后续阶段编码前应参照对应示例核对 API。

**风险与对策：**

| 风险 | 影响 | 对策 |
|---|---|---|
| gpui-kit API 迭代快，网上旧教程（gpui-component git 依赖写法）已过时 | 编译失败、返工 | 以本地 `Cargo.lock` 锁定的 1.1.0 为准；编码前查仓库 examples/ 与 docs.rs；1.x 起 Kit API 遵循 SemVer，GPUI API 变化仅在 minor 版本并列入发布说明 |
| Windows 上 gpui 首次编译时间长、需要 VS Build Tools（C++ 工具链） | 阻塞编译 | 提前确认 rustup + MSVC 工具链安装；首次编译预留时间 |
| 组件库缺少的控件（如专业日志虚拟列表） | 功能实现难度 | 优先用 `VirtualList`/`List` 类组件；不满足时基于 div + 滚动偏移自绘，记录决策 |
| ADB 长驻进程在 Windows 上的异步管道读取 | Logcat 流稳定性 | 用 async-process 或 std 线程桥接到 gpui 执行器；阶段四专项验证 |
| scrcpy 进程管理跨平台差异 | 阶段八 | 第一阶段即约定统一的进程生命周期抽象 |

## 阶段划分

### 第一阶段：项目基础架构和主窗口（已完成并验收）

**目标：** 建立稳定、清晰、可持续扩展的 GPUI 桌面应用骨架。不实现任何真实 ADB 功能。

任务清单：

- [x] 1.1 调研 GPUI / gpui-kit / gpui-component 当前版本与 API（见上文调研结论）
- [x] 1.2 确认 Windows、macOS 支持情况
- [x] 1.3 制定完整开发计划（本文件）
- [ ] 1.4 创建 Cargo workspace（等待 Rust 环境安装完成）
- [ ] 1.5 建立目录结构（见 ARCHITECTURE.md）
- [x] 1.6 创建 AGENTS.md
- [x] 1.7 创建 docs/ 五份文档
- [ ] 1.8 实现 GPUI 主窗口（标题 ADB Desk，合理默认尺寸）
- [ ] 1.9 实现顶部工具栏（应用名、设备选择占位、连接状态"未连接"、刷新按钮、设置入口）
- [ ] 1.10 实现左侧导航栏（8 个模块入口，可切换页面，可折叠）
- [ ] 1.11 实现中间内容区（按导航切换的占位页面，明确标注"占位/未实现"）
- [ ] 1.12 实现底部可折叠面板（占位：终端/任务进度/事件/错误四个 Tab）
- [ ] 1.13 实现基础主题切换（深色/浅色，持久化到配置文件）
- [ ] 1.14 建立基本状态管理（AppState：当前模块、主题、面板折叠状态、配置读写）
- [ ] 1.15 验证耗时任务不阻塞 UI（一个示例后台任务 + UI 响应验证）
- [ ] 1.16 编译（debug + release）、运行验证、git init 与首次提交

**验收标准：**

1. Cargo 项目在 Windows 上正常编译（macOS 编译在用户有环境时验证）。
2. 主窗口正常启动，布局完整（顶部工具栏 + 左侧导航 + 中间内容 + 底部面板）。
3. 左侧导航可切换 8 个模块页面，页面为明确标注的占位内容。
4. 顶部设备区域显示合理的"未连接设备"状态。
5. 底部面板可折叠/展开。
6. 深浅主题切换正常工作，且重启后保留。
7. 目录结构符合 ARCHITECTURE.md。
8. 文档齐备并与代码一致。
9. 后台任务运行时 UI 不阻塞。
10. 编译与运行结果真实可验证。

### 第二阶段：ADB 路径检测和设备管理（已完成并验收通过 2026-12-15）

**目标：** 真实识别设备并显示状态。

任务：AdbLocator（PATH + 常见 SDK 路径自动搜索 + 手动指定）、AdbService（统一进程调用封装，
参数数组、超时、取消、退出码/stderr 处理）、`adb devices -l` 解析、设备状态
（device/offline/unauthorized）、设备详情（型号、Android 版本、SDK 版本、连接类型）、
设备列表 UI（替换占位页）、设备事件监听（`adb track-devices` 长驻进程或按需刷新——需先
验证 track-devices 在 gpui 执行器下的可行性再决策，禁止无脑高频轮询）、无线 ADB 连接
（`adb connect`）、Android 11+ 配对（`adb pair`）、设备收藏与自定义名称（本地配置）、
重启 ADB Server（显式二次确认后才允许 kill-server/start-server）、设置页中的 ADB 路径管理。

**验收标准：** 插入真机能自动出现并显示正确状态与型号；unauthorized/offline 有中文提示；
手动刷新与自动感知可用；无线配对连接可用（有支持的设备时）；重启 Server 有二次确认；
未安装 ADB 时给出清晰的中文引导（含下载 Platform Tools 提示，不自动下载）。

### 第三阶段：文件管理器（已完成并验收通过 2026-12-16）

**目标：** 真实浏览、上传、下载设备文件。

任务：双栏布局（左本地/右设备）、设备端 `ls -l`（含权限列解析）与目录浏览、
预设快捷路径（/sdcard/、/sdcard/Download/、/sdcard/Android/data/、/data/local/tmp/）、
上传/下载（adb push/pull，进度解析）、删除/新建文件夹/重命名/复制/移动（mv）、
多选与批量操作、排序、显示隐藏文件、传输进度与取消、失败重试、
权限错误分类中文提示（普通目录 / run-as debuggable 应用目录 / root 目录 / 不可访问目录）、
文件预览（文本/JSON/XML/图片）、SHA-256 校验、拖放上传。

**验收标准：** 真机可浏览 /sdcard 并显示名称/大小/时间；上传下载有进度且可取消；
访问无权限目录时给出解释权限原因的中文提示而非崩溃；批量操作可用。

### 第四阶段：Logcat（已完成并验收通过 2026-12-16）

**目标：** 按 3.2 节流式架构实现持续实时日志。

任务：长驻 `adb logcat` 子进程 + 异步流读取（threadtime 格式）、日志行解析
（时间/PID/TID/级别/Tag/消息）、有界环形缓存（容量可配置、丢弃统计）、过滤引擎
（级别/PID/进程名/包名/Tag/关键词/正则）、过滤变更时对缓存重过滤、数据驱动的批量 UI 更新、
虚拟列表渲染、级别着色与关键字高亮、暂停/继续/清空、自动滚动、导出 TXT、
复制单条/完整堆栈、`FATAL EXCEPTION` 与 `Caused by` 识别、堆栈折叠、重复日志折叠、
一键过滤当前应用（结合模块 H 的包名）、PID 变化跟踪、多设备标签页、本地文件回放、
会话与过滤规则保存。

**实际完成范围（2026-12-16，详见 PROGRESS.md）：** 长驻流式子进程、threadtime
解析（含多行续行归属）、有界缓存（容量配置+丢弃计数）、六维过滤（级别/PID/
进程名/Tag/关键词/正则）+ 缓存重过滤、80ms 批量合并数据驱动更新、虚拟列表、
级别着色+关键词高亮、暂停/继续/清空、自动跟随尾部、导出 TXT（实测与显示逐字节
一致）、复制单条/完整堆栈、FATAL EXCEPTION 与 Caused by 识别（含红底高亮）。
返工新增（响应用户验收反馈）：时间格式自定义（4 种，列宽自适应修复换行重叠
KI-017）、PID/TID/级别/Tag 列显示开关（持久化到配置 [logcat_view]）、
进程名输入包名补全（Input::list + 一次性 pm list packages，D-019）。
未实现项（留待后续/第九阶段）：堆栈折叠 UI、重复日志折叠、一键过滤当前应用
（依赖模块 H）、PID 变化跟踪、多设备标签页、本地文件回放、过滤规则持久化。

**验收标准：** 日志到达即显示（无每秒轮询）；10 万条日志内存可控、滚动流畅；
停止/切设备/断线后进程正确清理；过滤实时生效；导出文件内容与显示一致。
（五项已全部真机实测通过，实测记录见 PROGRESS.md 第四阶段章节。）

### 第五阶段：APK 和应用管理（已完成并验收通过 2026-12-17，含三轮返工）

任务：安装（adb install / install-multiple 支持 Split APK）、覆盖安装、卸载（二次确认）、
已安装应用列表（`pm list packages` + dumpsys 补充版本信息，按需加载）、搜索、
启动（monkey/am start）、强制停止、清除数据（二次确认）、PID/UID/debuggable 查看、
权限查看、导出 APK（pm path + pull）。

**实际完成范围（2026-12-16，详见 PROGRESS.md）：** 应用列表（第三方/系统/全部
三口径，versionCode/UID/运行 PID 真实数据）、包名搜索过滤、详情懒加载
（dumpsys package + pm path：版本/UID/SDK/ABI/安装时间/codePath/dataDir/
pkgFlags 派生 DEBUGGABLE/SPLIT 徽标、请求权限与授予状态）、启动
（resolve-activity + am start，monkey 真机不可靠已弃用，D-020）、强制停止、
清除数据（AlertDialog 二次确认）、卸载（二次确认 + 系统分区额外风险提示）、
安装（系统文件选择框，单文件 install -r -t / 多选 install-multiple -r -t
覆盖安装，-t 修复导出 debug 包 TEST_ONLY 重装失败）、
导出 APK（pm path → TransferCenter 统一传输通道，逐字节一致实测）；
INSTALL_FAILED_*/DELETE_FAILED_* 错误码中文解释。
第一轮返工新增（2026-12-17，响应用户反馈五点）：默认导出目录（设置页配置）、
导出命名 `包名.apk`（split 附加 `包名_splitN.ext`）、新任务自动展开底部面板
跳任务 Tab（TaskCreated 事件）、底部面板拖拽调高（持久化 bottom_panel_height）、
APK 拖入应用列表直接安装（on_drop ExternalPaths）。
第二轮返工新增（2026-12-17，响应用户反馈八点）：install 加 -t（TEST_ONLY 包
重装失败修复，medicalcare 真机对照验证）、OperationLog 操作日志（全部 25 处
右上角通知统一封装记录 + 底部面板「操作事件」Tab 真实渲染：本地时间戳/级别/
完整原文/有界 500 条）、失败消息进右上角 error 通知（完整 ADB 原文）、
详情字段复制按钮（gpui Label 不可选中）+ 安装路径 base64 随机段可读化缩短
（复制仍为原始值）、自绘目录选择器 DirPickerView（替换系统对话框与两步询问，
单步浏览+记住勾选+确认，导出/设置页共用）、进度条 0..100 量纲修复
（原 0..1 导致进度条恒近零）。
第三轮返工新增（2026-12-17，响应用户反馈四点）：常用位置与目录选择器新增
「程序目录」（exe 所在目录，file_manager 与选择器共用 local_quick_roots）、
停用/启用（pm disable-user --user 0 / pm enable，停用二次确认，列表置灰+
「已停用」标记，一次 pm list packages -d 标记状态）、批量卸载（行复选框
多选+工具栏全选/清空/卸载选中 N+确认对话框列出全部包名+逐个执行汇总通知）、
操作事件详细化（入队消息带内容清单与来源→目标；任务终态自动写日志：
方向/内容/两端路径/大小/用时，record 不弹通知；安装/导出消息带来源与用时；
时间戳与级别拆固定宽度列修复「信息」换行）、任务进度行第二行显示
「来源 → 目标」+ 用时（运行中「已用」随进度轮询刷新/终态「用时」固化）。
未实现项：应用图标显示（用户确认不需要，已移除出计划）。

**验收标准：** 真机可安装/卸载测试 APK；split APK 安装成功；列表按需加载不卡顿；
危险操作均有二次确认；应用信息真实来自设备。
（实测：gkd 测试包 UI 内安装→卸载全流程通过；120 个全量列表秒级加载；
卸载/清数据确认对话框弹出与取消零副作用均验证；两台真机 120 应用无天然
split 样本，install-multiple 命令链路真机验证 + 多 APK 导出循环单测覆盖。）

### 第六阶段：设备信息和 ADB 终端（Windows 已验收 2026-12-18；macOS 适配修复完成待复验，KI-025）

任务：设备信息页（型号/Android 版本/SDK/CPU/内存/存储/电池/分辨率/DPI/刷新率/Wi-Fi/IP，
按需采集 + 合理缓存 + 手动刷新 + 可配置监控频率，禁止频繁 dumpsys）、
进程列表与网络流量、ADB 终端（自定义命令、实时 stdout/stderr、退出码、取消、
命令历史与收藏、模板、`${package_name}`/`${device_serial}`/`${output_directory}` 变量替换、
破坏性命令识别与确认）。

**实际完成范围（2026-12-17，详见 PROGRESS.md）：** 设备信息页——静态信息
（getprop/CPU 核数与最大频率/屏幕分辨率/DPI/刷新率，进页采集一次缓存）、
动态信息（内存/存储分区表/电池/网络接口 IP/累计流量/开机时长/进程列表，
手动刷新 + 可配置自动刷新 5~60 秒、离开页面自动停止）、进程虚拟列表
（过滤/三态排序/结束进程二次确认）；ADB 终端——流式执行（spawn_streaming
实时上屏、80ms 批量合并、有界 5000 行、退出码+用时收尾、取消 kill）、
变量替换三枚、命令行双引号感知拆分（argv 直传零 Shell 拼接）、
危险命令词元级识别（rm/dd/reboot/uninstall/mkfs/wipe/flash/pm clear 等
AlertDialog 二次确认；kill-server 直接拒绝并引导设备管理页）、
命令历史（100 条持久化）/收藏 toggle/模板 11 条。
首轮返工（2026-12-17，响应用户四点反馈）：结束进程改 am force-stop 回退
+ 权限错误中文化（F1）、存储改 df -k 全分区白名单表（F2）、切设备自动刷新
（select_device 补同步信息页/终端页，F3）、验证方法改进固化 KI-022
（冻结数据源再 diff、对话框验证以裁剪 OCR 文本为准）。
第二轮返工（2026-12-18，响应用户七点反馈，零新增依赖 D-023）：
本地文件重命名（G1）、多选拖拽携带全部选中项修复只传第一个的 bug（G2）、
UI 现代化——夜间柔化+自绘标题栏+彩色图标+按钮 xsmall→small（G3，KI-023）、
启动应用后 PID 延迟重查（G4，500ms×6 有界重试）、自动刷新新增 1/2/3 秒档
默认 1 秒（G5）、CPU/内存监控 sparkline 图表（G6，canvas 自绘 + /proc/stat
差分）、存储 /data 与 /storage/emulated 去重 + 内部存储总量汇总（G7）。
第三轮返工（2026-12-18，响应用户四点反馈）：修复标题栏按钮点击失效
（G3 引入的组件 TitleBar Drag 区吞点击，KI-024；改自建标题栏）+ 移除
重复的设置按钮（P1）、无线设备名追加 (IP:端口)（P2）、自动刷新默认开启（P3）、
监控面板重构为 Win11 任务管理器风格单行 4 栏（CPU/内存/磁盘/网络，
指定色值+平滑面积折线 canvas/PathBuilder+磁盘网络实时速率差分，P4）。
未实现项：单进程 CPU 占用率列（整机监控已做，per-pid 差分暂缓）、
终端交互命令（stdin=null，top 类不适用）。

**验收标准：** 信息真实准确；刷新不阻塞 UI；终端可执行任意 adb 命令并实时显示输出；
变量替换正确；危险命令有确认。
（实测：两台真机静态/动态信息与 adb 直查逐项一致；自动刷新 1 秒周期与
停止验证；终端 devices -l 真实输出+退出码+用时；${device_serial} 替换回显
正确；reboot 危险命令对话框拦截、Escape 取消零执行（设备复查未重启）；
第二轮：启动 settings 后 PID 26369 自动刷新、本地重命名磁盘改名确认、
多选两文件均上传、存储去重无重复 emulated 行、CPU/内存柱状图渲染、
深色模式标题栏与内容一体 rgb(33,34,37)；
第三轮：侧栏折叠/主题/最小化/最大化按钮点击全部恢复（修复前实测零响应）
且设置按钮已移除、无线设备名「RK3562-ANDROID13-15 (172.16.14.7:5555)」
OCR 确认、启动即自动刷新、4 栏监控条白底 #E5E5E5 框/等距竖线 4 等分/
四色折线像素级确认、磁盘/网络实时速率非零；
详见 PROGRESS.md 第六阶段实测记录。）

### 第七阶段：截图和录屏（已完成并验收通过 2026-12-19）

任务：adb exec-out screencap 截图 + 预览 + 保存、adb shell screenrecord 录屏 +
状态/时长显示 + 结束自动 pull + 取消。

**实际完成范围（2026-12-18，详见 PROGRESS.md）：** 截图（二进制安全通道
run_bytes，D-028：exec-out screencap -p 输出 PNG 原始字节不经 UTF-8 有损
转换；魔数校验+页面预览+保存（export_dir 直接落地/未设弹系统保存框）+
历史列表有界 20 条）；录屏（长驻流式进程+代际号，时长上限 30/60/180 秒，
pidof 预检防双录，设备端临时文件固定管理 /data/local/tmp/adbdesk_record_*；
停止/到时经 SIGINT pkill -2 收尾保证 mp4 moov 完整可播放，D-027；结束自动
经 TransferCenter 统一拉取（进度/取消/操作日志复用）+ moov 完整性初检 +
设备端临时文件自动删除；取消 AlertDialog 二次确认且不拉取直接清理；
设备断开中文提示+尽力清理；录屏中切设备拒绝、pending 挂起会话结束自动
应用；录屏跨页面继续；WM_CLOSE 零 adb 残留）。
未实现项：截图区域裁剪、录屏参数（--size/--bit-rate）、录屏实时缩略图。

**验收标准：** 真机截图正确保存；录屏文件完整可播放；中途取消资源正确清理。
（实测：截图 256590 字节落地与日志一致、PNG 解码 1280×800；录屏到时/停止/
取消三路径全验证，moov 完整性 true、设备端 tmp 零残留；断线与切设备路径
验证；debug+release 双构建、1280×800 布局回归通过；详见 PROGRESS.md
第七阶段实测记录。）

### 第八阶段：scrcpy 集成（第一阶段：仅集成官方可执行程序）（暂时验收通过 2026-12-19；macOS 暂无条件验证，待复验）

任务：scrcpy 检测与手动指定路径（本机已有 `D:\app\scrcpy-win64-v3.2\`）、
启动/关闭投屏、分辨率/码率/帧率参数、投屏进程生命周期管理、多设备投屏、
`--record` 录屏。禁止重写 scrcpy 协议；遵守其 Apache-2.0 许可与版权声明。

**计划修正（2026-12-19 预采样）：** 本机 `D:\app\scrcpy-win64-v3.2\` 目录名
为 v3.2 但实际是 **scrcpy 5.1**（--version 实测）；v5.x **无 --adb-path
参数**（原任务描述基于旧版），指定 adb 的唯一途径是 **ADB 环境变量**——
启动时注入 ADB=<项目选定 adb>，防止 scrcpy 用自带 adb（37.0.4）与项目
adb（37.0.1）版本冲突触发共享 Server 反复重启（KI-002 红线，D-029）。
录屏采用「同时录屏」形态（原生 -r，投屏窗口+录制同进程，用户确认）；
停止必须走 WM_CLOSE 优雅退出而非 kill（否则录屏 mp4 缺 moov 不可播放，
同 D-027 语义，D-030）。

**实际完成范围（2026-12-19，详见 PROGRESS.md）：** scrcpy 检测
（候选收集+版本探测+设置页管理区块+许可声明）、启动/停止投屏
（WM_CLOSE 优雅退出+moov 校验）、参数（分辨率/码率/帧率下拉+只读/
同时录屏开关，持久化 [scrcpy]）、多设备并发会话（各自停止互不影响）、
会话列表（参数摘要+运行时长）、设备断开联动清理（幂等）、
Drop 即 kill 全部会话（WM_CLOSE 零残留实测）、ADB 环境变量注入
（实测 server PID 不变）。
未实现项：窗口内嵌视频流（第二阶段另行立项）、scrcpy 高级参数
（摄像头/OTG 等）、--no-playback 独立录制模式。

**验收标准：** 能对真机启动投屏窗口并正常关闭；参数生效；进程退出后无残留。
（实测：两台真机投屏窗口正常、-n 只读与 -r 录屏参数生效（moov true）、
多设备双会话、停止/关窗/断开/应用退出四路径零 scrcpy 残留、adb Server
未被扰动；debug+release 双构建、1280×800 布局回归；详见 PROGRESS.md
第八阶段实测记录。）

### 第九阶段：性能优化和跨平台测试（Windows Release 实测完成 2026-12-19；macOS 验证待用户具备条件）

任务：用 Release 构建实测并建立基准记录（注：原任务行引用的「第八章清单」
经核实从未写入本文件，属早期规划悬空引用，现内联为以下清单）：
1. 冷启动时间（进程创建 → 主窗口可交互）；
2. 空闲内存占用（WorkingSet）与空闲 CPU 占用；
3. 10 万条日志：Logcat 灌入内存峰值、滚动流畅性、缓冲有界性复核；
4. 10 万文件条目列表：加载时间与内存（真机无此规模目录时用本地构造数据，
   如实标注数据来源）；
5. 长时间运行内存增长（≥30 分钟采样序列，判定有无泄漏趋势）；
6. 多设备连接下的资源占用（两台真机在线 + 各页面轮巡）；
7. 多设备同时投屏性能（scrcpy 双会话时本应用的 CPU/内存增量）；
8. 后台线程数、子进程与资源释放检查（各功能启停后归零，无僵尸进程）。

**执行拆分（2026-12-19，用户指令）：** macOS 暂时没有条件验证——本阶段
先完成 **Windows Release 性能实测**（全部量化数据记录在案，不允许主观
评价代替实测）；macOS 跨平台验证（编译/启动/ADB 发现/设备操作/scrcpy
投屏录屏/子进程生命周期/路径权限兼容性）待用户具备条件后执行。

**验收标准：** 各项实测数据记录在案；无泄漏趋势、无僵尸进程、资源释放
归零；Windows + macOS 双平台通过全流程测试（macOS 部分允许延期，
但必须完成后方可进入第十阶段）。

### 第十阶段：API 调试模块（编码与实测完成 2026-12-21，待用户验收）

目标：轻量级 API 调试工具（类 Postman 基本功能）。**只借鉴功能，不复制
其他工具的 UI 布局/配色/图标/按钮样式/专属文案**（总指令 2.3）。

任务清单：
- HTTP 方法：GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS；
- 请求编辑：URL/Query/Headers/Body；Body 支持 JSON、Raw Text、
  x-www-form-urlencoded、multipart/form-data；
- 认证：No Auth / Basic / Bearer Token / API Key；
- 执行：异步发送（不阻塞 GPUI 主线程）、超时设置、取消、重定向配置、
  Cookie 管理、耗时/状态码/响应 Headers/Body/大小展示；
- 响应查看：JSON 格式化、Raw、普通文本、HTML 源码（不做浏览器级渲染）；
- 辅助：请求历史、收藏、环境变量、常用变量替换、敏感 Header/Token/Cookie
  脱敏、本地保存、历史清理；
- 实现约束：Rust 原生 HTTP 客户端（优先评估现有依赖，新增依赖必须先
  询问用户）；禁 WebView/Electron/浏览器内核；不影响现有 ADB 与 scrcpy 功能。

与第十一阶段网络监控**独立成模块**，可共享请求数据模型、JSON 格式化、
过滤、持久化等基础能力。

**依赖决策（D-031，2026-12-21）：** 核查确认 gpui 原生 http_client 无真实
网络实现、reqwest 仅 wasm 目标编译——无法零依赖实现 HTTPS。选定
**ureq 3（阻塞式）+ rustls/ring**：不引入 tokio（D-003/总指令），阻塞调用
跑在 gpui 后台执行器（与既有后台 IO 模式同构）；rustls-no-provider+ring
显式后端避开 aws-lc-rs 的 CMake/NASM 重型构建；serde_json/percent-encoding/
url 均已在依赖树（显式声明零新增编译量，D-017 先例）。
编码前 TLS 链路风险验证通过（HTTPS 200/中文 JSON/超时/明文 HTTP）。

**实际完成范围（2026-12-21，详见 PROGRESS.md）：** 七种 HTTP 方法、
URL+Query 百分号编码组装、四种 Body 形态（multipart 手写 RFC 7578）、
四种认证（Basic base64 自实现/Basic 密码 masked+明文切换）、超时/重定向
配置、软取消（代际号丢弃飞行结果）、Cookie 罐（Set-Cookie 解析/域路径
匹配回送/持久化/面板清理）、JSON **保序**美化格式化（自实现递归下降，
数字/键序原文保留）、内容分类（JSON/HTML/文本/二进制）、响应三视图+复制、
历史有界 100 条（头脱敏+Body 截断存储）/收藏（去重）/点击回填、
环境变量 CRUD+{{name}} 替换、HAR 1.2 导出（脱敏）、敏感头 9 项白名单
默认脱敏（显示开关仅内存态）、独立持久化 api_debug.json。
未实现项：multipart 二进制文件字段、请求集合/目录、二进制响应预览、
cURL 导入导出、WS/SSE。

**验收标准：** 各 HTTP 方法与 Body 形态真实请求成功；取消/超时生效；
敏感信息脱敏；历史/收藏/环境变量可用；主线程零阻塞；资源零泄漏。
（实测：本地测试服务器+公网 httpbin 双目标——GET/POST JSON（中文 UTF-8
字节数精确）/Basic 认证 200/404/HTML/302 跟随/HTTPS 200；Cookie
往返服务端回显确认；{{host}} 变量替换生效；取消后飞行结果丢弃不入库；
脱敏存储（Authorization=Bas***XNz）；历史/收藏/环境跨重启恢复；
1280×800 布局回归；WM_CLOSE 零残留；126/126 测试、双构建零警告；
详见 PROGRESS.md 第十阶段实测记录。）

### 第十一阶段：外部网络请求监控（M1~M5 + 返工 R1~R5 用户基本验收通过；后续十个反馈点作为返工 R6 四阶段 + R7 修正全部完成并通过用户验证）

> **里程碑拆分（用户确认 2026-12-21）：** M1=Standard 明文 HTTP 代理、
> M2=HTTPS CONNECT MITM（本次一起实施验收）；M3=MQTT 代理与报文解析、
> M4=Root tcpdump 被动抓包（D-033）、M5=导出/过滤打磨与整合（后续实施）。
> 依赖批准（D-032）：rcgen 0.14（ring+pem，避开 aws-lc-rs）+ httparse 1；
> webpki-roots/async-channel 已在依赖树显式声明（D-017 先例）。

目标：Android App 售后诊断——在**目标 App 外部**观察 App 与服务器通信
（HTTP 参数/Headers/Body、响应、HTTPS（满足解密条件时）、MQTT Topic/Payload、
时间/耗时/连接状态），展示业务层可读信息而非底层网络数据。

**红线（绝对禁止）：** 修改目标 App 源码/增加采集代码/SDK/Interceptor/
埋点、修改 APK、注入代码、Hook、Xposed/LSPosed、绕过证书锁定。
允许：ADB、系统代理、独立代理程序、Root、tcpdump、用户主动安装并授权的
独立 VPNService 辅助程序（不得伪装成目标 App 组成部分）。

任务清单（双模式统一数据模型，底层按设备权限选择采集方式）：
- **Standard Mode（非 Root）**：ADB 配置 Android 全局代理 → 桌面端本地
  HTTP 代理（HTTP CONNECT + HTTPS MITM + MQTT 代理能力）+ 代理状态检测；
  停止/断开/退出时恢复设备原代理设置并清理本工具全部配置。必须明示能力
  边界：全局代理不保证所有 App 遵循；直接 Socket/普通 MQTT TCP 不经
  HTTP 代理；用户 CA 不受信任则 HTTPS 无法解密；Certificate Pinning 致
  MITM 失败；HTTP/3、QUIC 可能绕过——「代理开启 ≠ 全部流量已捕获」；
- **Root Mode（增强）**：先检测 su/tcpdump/网络接口/IPv4v6/iptables/
  ip6tables/nftables/现有防火墙规则，按设备实际能力选方案（tcpdump 捕获
  + TCP 流重组 + 透明代理/流量重定向）。**不得破坏用户已有防火墙规则
  （含 AFWall+）**；本工具规则必须带独立标识，停止时只删自建规则；
  无法保证安全恢复则不执行规则修改。Root 增强价值：不遵循系统代理的
  明文 HTTP、普通 MQTT TCP、自定义端口、TCP 流解析、连接元数据；
  Root 不承诺自动解密 HTTPS/MQTT over TLS；
- **HTTPS**：桌面端 TLS MITM——本地 CA 生成/管理/导出/设备安装引导/
  TLS 代理/HTTP 解析/解密状态显示/证书错误处理。状态必须区分：成功解密/
  已捕获未解密/证书不受信任/Pinning 失败/未经过代理/握手失败/未知。
  无法解密只展示合法元数据（目标 IP/端口/时间/时长/TLS 版本/SNI/证书），
  禁止把加密数据伪装成明文；
- **MQTT**（独立协议，不得当 HTTP）：解析 CONNECT/CONNACK/PUBLISH/PUBACK/
  PUBREC/PUBREL/PUBCOMP/SUBSCRIBE/SUBACK/UNSUBSCRIBE/UNSUBACK/PINGREQ/
  PINGRESP/DISCONNECT；展示 Broker/ClientID/Topic/Payload/方向/QoS/
  Retain/DUP/消息类型/时间/连接状态/订阅信息；正确处理分片粘包拆包；
  支持自定义端口。明文 MQTT：Root 走 tcpdump+流重组；非 Root 优先可配置
  MQTT TCP 代理（评估目标 App 连接方式，独立 VPNService 作可选方案）；
  MQTT over TLS 可评估代理解密（需客户端连代理+信任证书+协议兼容），
  不承诺全部可解密；
- **可选 VPNService 辅助 APK**（非 Root 增强，可后置迭代）：用户主动
  安装+主动授权才启动；不影响设备正常联网；评估电量/性能/兼容性；
  不得作为非 Root 基础功能强制依赖；
- **统一数据模型**：HTTP 记录（Timestamp/Method/URL/Host/Path/Query/
  请求响应 Headers+Body/Status/Duration/大小/CaptureMode/CaptureStatus）、
  HTTPS 记录（解密后完整 HTTP 或 TLS 元数据+失败原因）、MQTT 记录
  （Timestamp/Broker/ClientID/Direction/Topic/QoS/Retain/DUP/类型/
  Payload/CaptureMode/CaptureStatus）——两种采集方式不得导致 UI 逻辑分裂；
- **UI**（自有设计语言）：HTTP 页（时间/Method/URL/状态码/耗时/请求
  响应详情）、MQTT 页（时间/Topic/方向/QoS/Payload/详情）；详情支持
  Headers/JSON 格式化/Raw/Payload 格式化/复制/搜索/过滤/时间排序；
  过滤维度：URL/Host/Method/Status/Topic/Payload 关键词/时间范围/
  采集模式/解密状态。**不做 Wireshark 式底层分析界面**，十六进制/原始
  二进制不作主要展示（内部用于重组解析）；
- **导出与隐私**：JSON 诊断文件/HAR（适用时）/选中记录/时间范围/协议
  类型导出；默认本地保存、不主动上传；Token/Cookie/Authorization 默认
  脱敏；导出前提醒检查敏感数据；普通日志不输出完整敏感 Payload；
  支持清理历史；
- **性能与资源**：抓包任务可停止、代理可关闭、子进程生命周期管理、
  设备断开清理、应用退出释放、无僵尸进程、网络数据不无限缓存（高频
  消息背压+缓冲上限、大 Body 大小限制）、无后台轮询。

服务拆分建议（按实际复杂度合理拆分，不机械一名一模块）：ApiDebugService/
NetworkMonitorService/ProxyService/HttpCaptureService/HttpsCaptureService/
MqttCaptureService/TcpCaptureService/CaptureParser/CaptureStorage。

**验收标准：** 非 Root 真机经代理捕获 HTTP 明文与可解密 HTTPS；Root 真机
tcpdump 捕获不走代理的明文 HTTP 与 MQTT；统一模型 UI 业务可读；代理配置
与防火墙规则恢复零残留；导出脱敏生效；长时间高频流量内存有界。

**M1+M2 实际完成范围（2026-12-21，详见 PROGRESS.md 第十一阶段记录）：**
统一数据模型（Http/Tls/Mqtt serde 标签枚举 + DecryptStatus 七分类 +
CaptureMode）、本地 CA 生成/持久化/按 SNI 动态签发（rcgen ECDSA P-256，
CA 跨重启复用）、桌面代理（std 阻塞线程，绑 0.0.0.0，并发上限 64，
有界 channel 背压，MAX_BODY 32MB）、明文 HTTP 转发（httparse + origin-form
重建 + 逐跳头剥离 + keep-alive）、HTTPS CONNECT MITM（rustls 动态证书 +
上游 webpki-roots 验证）、ADB 全局代理设置/恢复（原值保存，空值归一 :0）、
设备断开联动停止、能力探测（su/tcpdump/iptables/ip6tables/nft/接口）、
监控页 UI（能力边界横幅/过滤六维/统计条/虚拟列表/HTTP+TLS 详情/CA 安装
引导对话框）、导出（诊断 JSON 全保真 + HAR 1.2 双文件，敏感头脱敏）。
（实测：真机 172.16.49.95:5555 代理设置/恢复 `:0` 验证；设备内 nc 经
全局代理全链路捕获（client_addr=设备真实 IP）；MITM 解密 baidu.com
200/167KB（openssl 信任 CA，证书链 depth=1 本 CA）；不信任 CA →
UnknownCA alert → 「证书不受信任」分类+元数据记录不伪装明文（实测暴露
分类 bug 当日修复+回归测试）；Authorization/Cookie/X-Api-Key 脱敏
`Bea***ure` 落盘验证；qq.com 经代理与直连响应逐字节对照排除串流；
1280×800 布局回归；WM_CLOSE 两轮零残留；149/149 测试、零警告。）
M3/M4/M5 未实施项：MQTT 报文解析与代理、Root tcpdump 被动抓包、
导出选中记录/时间范围过滤。

**返工 R1（2026-12-22，Body 乱码 + URL 显示/复制 + 详情布局，已真机
复验）：** Body 乱码四个叠加根因全修——chunked 分帧字节混入正文（旧
字节模式终止判定会被 body 内容误判）→ `ChunkedDecoder` 增量帧解析；
`Content-Encoding: gzip` 未解压（真实 App 流量普遍带 gzip，M1+M2 验收
漏测项）→ `decode_http_body` 解码链（解帧→gzip/deflate 解压→charset/
UTF-8/GBK 回退→二进制诚实标注，Brotli 不支持则如实说明）；转发路径
全程原始 wire 字节不改写（chunked 请求体解帧后以 Content-Length 重发）。
依赖 flate2 + encoding_rs 显式声明（均已在依赖树，零新增编译量，D-034；
**该决策在用户未答复询问时自主做出，验收可否决回退**）。UI：列表行
tooltip 完整 URL、详情 URL 换行全显+复制按钮、Body 区优先（独立复制+
解码说明标注）、Headers 默认折叠、默认 Tab 改「响应」。真机实证：五类
测试端点（gzip/chunked/chunked+gzip/GBK/PNG）+ 真实 App 流量（医护 App
HTTPS 经 MITM 解密，Body 中文正常；doubao App 拒绝代理 CA → 证书不受
信任分类）；155/155 测试。

**返工 R2（2026-12-22，URL 参数编码显示 + 抓取覆盖面诊断，已真机复验）：**
① 用户反馈的「URL 参数乱码」定性为**百分号编码非乱码**，按显示层解码
处理：`decode_url_for_display`（仅 query 解码；path 不解码保 `%2F` 路径
语义；`+` 不转空格保 base64 签名）+ `split_query_params` + 详情**Query
参数表**（逐行键→解码值）；复制/导出保留原始编码（可精确重放）。
② 「同一 App 大部分接口抓不到」真机诊断（inode 级归属确认，设备
172.16.14.9 前台 com.itc.medicalcare）：该 App 并发持有 **MQTT
172.16.14.170:1883**、**绕过全局代理的直连明文 HTTP 172.16.14.170:80**、
**UDP SIP 5060**（医护对讲语音，本工具范围外）三类连接——前两类是
覆盖面缺口的结构性来源，代理模式无法覆盖。
**里程碑顺序建议改为 M4 → M3 → M5（待用户确认）：** 两类缺口都能由
M4 Root tcpdump 被动抓包一并解决（设备 su ✓ + tcpdump ✓），且 M4 的
TCP 重组流正是 M3 MQTT 解析的数据来源；原顺序 M3 先行会处于「无数据
来源、无法真机验收」状态。157/157 测试。

**M4+M3 实际完成范围（2026-12-22，用户「MQTT 无法监听（明文）」反馈
驱动，按上述建议顺序实施，零新增依赖，详见 PROGRESS.md 第十一阶段
M4+M3 记录）：** Root tcpdump 被动抓包全链路——domain 六个纯函数模块
（pcap 增量解帧 / tcp_stream 五元组流重组含中途接入 / mqtt 14 类报文 /
http_stream 被动方向请求响应配对 / tls_hello ClientHello SNI 探测 /
root_capture 管线编排）+ 服务层 Root 模式（能力前置检查、接口自动选择
`ip -o -4 addr show`、BPF 排除 adb 5555 反馈环、exec-out 流式 spawn、
消费任务）+ UI（模式下拉/MQTT 端口输入/MQTT 详情面板）。
**设备端进程清理三重保险（D-035，真机实验实证「杀本地 adb 不杀设备端
tcpdump、SIGPIPE 也不触发」）：** pidfile（`echo $$ > file; exec tcpdump`）
精确 kill + 差集兜底 + Drop 同步有界清理 + 下次启动 stale 回收崩溃孤儿。
与代理记录并入统一 CaptureRecord（CaptureMode::Tcpdump），UI 不分裂。
TLS 流只记 ClientHello 元数据（SNI/ALPN，decrypt=NotViaProxy）不解密
（红线「加密数据不伪装明文」）。
（实测：**实际发布管线跑真机 37KB pcap** → MQTT 24 条（心跳）+ 直连
HTTP 11 条（getIcuVisitHistory→200、getSickbedDayVolumeConfig→500/1803B
体完整，client=设备真实 IP）+ 103 TCP 段、0 malformed；早期真机 pcap
另捕获 MQTT CONNECT/PUBLISH/SUBSCRIBE/SUBACK 全报文 + 直连 HTTP
accessToken 请求响应；UI 端到端模式下拉→抓包启动（设备端仅 1 个
`-i eth0` tcpdump、pidfile 一致）→MQTT 列表/详情→共 101 条；**零残留
三场景**：正常停止/WM_CLOSE 抓包中退出 → 设备端 0 残留，taskkill /F
崩溃 → 孤儿残留+重启 stale 回收成功「已清理上次抓包残留进程：[25986]」；
接口选择回归（dummy0→eth0）；1280×800 布局；211/211 测试、零警告。）
**M5 实际完成范围（2026-12-23，用户确认先做 M5 收尾本阶段，零新增依赖，
详见 PROGRESS.md 第十一阶段 M5 记录）：**
① 导出下拉三范围（当前可见/选中记录/全部缓存——domain 导出函数接受
任意切片，只换传入集合）；② 时间范围过滤（CaptureFilter time_start/
time_end 秒级闭区间 + UI 六档下拉，「最近 X」按重建时系统时间换算，
无轮询）；③ pcap 文件回放（CaptureMode::FileReplay 诚实标注 + 魔数
预检拒绝 pcapng + 后台 256KB 分块喂 RootCapturePipeline::with_mode——
与实时抓包同构零 domain 改动 + ReplayDone 事件通知，与监控可并存）；
④ 列宽跨重启持久化（[network_monitor] 段 + 拖拽只改内存、save_on_close
统一落盘的 bottom_panel_height 先例 + 加载钳制防手改异常值）；
⑤ MQTT over TLS 解密评估结论 **不实施**（D-037：代理路径无流量入口、
Root 被动抓包无会话密钥、透明代理被 D-033 红线排除）+ 红线内元数据
增强（8883 端口或 ALPN mqtt → note「疑似 MQTT over TLS（加密，未解密）」）。
（实测：真机 tcpdump 实抓 75 秒 pcap 回放 48 条 MQTT 记录全标「文件回放」；
三种导出落盘内容抽查（选中恰 1 条/file_replay mode 字段/HAR 不含 MQTT
正确）；时间过滤「最近 1 分钟」对 25 分钟前样本缓存归 0、恢复全部回 48；
列宽拖 382→586 → WM_CLOSE → config 300.0 → 重启保持；手改 9999/-50 钳制
300/56；1280×800 布局回归；设备端/本地零残留（含清理早间取证遗留的
2 个孤儿 tcpdump 与 3 个孤儿 adb）；223/223 测试、debug/release 零警告、
改动文件 clippy 清零。验证中发现并修复 KI-029：PopupMenuItem handler 里
weak.update_in 对非窗口根实体静默失败。）
**M5 后仍未实施项：** 非 Root MQTT TCP 代理（需 App 显式连代理，适用面窄，
D-037 一并定性延后）；MQTT over TLS 解密（D-037 评估结论不做）。

**返工 R5（2026-12-23，用户验收反馈九点，编码与真机实测完成、待用户
验收，详见 PROGRESS.md R5 记录）：** 九点跨全项目细节完善——
① Logcat 包名下拉默认第三方（-3 子集空查询候选，输入子串仍搜全量）；
② 应用管理展示当前前台 Activity（dumpsys mResumedActivity 解析 + 横幅 +
快捷选中）；③④ **快捷操作独立模块**（第 11 导航项，D-040：HOME/BACK/
关闭前台应用/媒体音量±/亮度±/启动关闭应用/重启关机二次确认）+ 设备信息页
「亮度/音量」可调卡片（两处共用 DeviceControlService；真机校准 media
volume 不可用→dumpsys audio 读取 + cmd media_session 写入）；
⑤ Logcat 长日志换行开关（动态行高）+ 横向滚动（单行模式）双形态，过滤
输入实时生效（300ms 防抖代际号，移除「应用过滤」按钮）；
⑥ **导出对话框四处统一**（Logcat TXT/网络监控 JSON+HAR/API 调试 HAR/
截图保存——共享 ui/export_flow.rs：export_dir 直落或自绘 DirPicker 记住
默认，不再用系统对话框）；⑦ **配置迁移到程序运行目录**（D-038：
exe/config/，首启一次性搬迁 config+CA+api_debug.json，旧文件保留；
KI-030 只读目录边界）；⑧ **自带 adb/scrcpy**（D-039：build.rs 构建期
解压 tools/ 压缩包（zip/tar/flate2 构建依赖不进产品二进制），检测优先级
系统 PATH > SDK > 常见位置 > 自带兜底，AGENTS 3.1-2 系统优先不变）；
⑨ 设备管理页常驻 IP 输入框+连接按钮（替代对话框）、无线设备卡片断开
按钮（接线既有 AdbService.disconnect）、无线配对保留二级入口。
（已实测：236/236 测试（新增 13）、debug/release 零 rustc 警告、clippy
新增清零；配置迁移真实触发（4 文件搬迁+旧文件保留+APPDATA 未动）；
自带 adb 候选排最后（系统优先成立）；build.rs 解压产物齐全；UI 交互
九点真机验证通过（Logcat 实时过滤 47→4 条/换行两态/横滚滚出截断尾部/
导出直落；前台横幅随设备联动；断开→重连闭环；快捷操作音量 9→11/亮度
230→255→230/关前台应用/启动应用/重启取消 uptime 连续零副作用；设备信息
亮度音量卡片真机回读一致且可调；四处导出直落+DirPicker None 分支双验证；
1280×800 五页布局回归；零残留清理含 1 组孤儿 tcpdump + 5 个孤儿 adb）。
验证中发现并修复 KI-031：共享导出辅助直落分支对同一实体 WeakEntity::update
造成重入闪退——签名改收 `view: &mut T` 同步直调。）

**返工 R3（2026-12-22，MQTT 详情可用性三点，已真机复验）：** MQTT 详情
按报文类型只列有意义字段（`mqtt_detail_rows`——PINGREQ/PINGRESP 等本无
Topic/QoS/ClientID，旧 UI 整排「—」「✗/✗」是误导）；Payload 提为优先
大区 + 双复制按钮（复制 Payload / 复制整条报文，连带修复 Broker 重复
bug）；端口输入改「固定标签 MQTT 端口 + 短占位 默认 1883」（旧整句
placeholder 在 170px 框内截断）。215/215 测试。

**返工 R4（2026-12-23，选中漂移 + 列宽 + AOSP su 三点，已真机复验）：**
① 选中记录按 seq 身份锚定（记录缓存 `VecDeque<(u64, CaptureRecord)>`
单调 seq；旧按下标选中在新记录涌入时详情「内容漂移」）；② 列表新增
表头行 + 三条可调列分隔条拖拽（on_drag 起点记录 + on_drag_move 增量，
钳制范围防拖爆；URL 列 flex_1 占余量）；③ **AOSP 简单 su 适配
（D-036）**：真机取证 172.16.14.18 是 AOSP su，不认 Magisk 的 `su -c`
（报 invalid uid/gid '-c'）→ root 探测失败拒绝启动抓包；统一改
`su 0 sh -c`（真机双验证 Magisk/AOSP 通吃），收口
`infra::process::su_root_cmd()` 单一实现，替换网络监控 6 处 +
**同源修复第三阶段文件管理器 root 回退**（file_service.rs D-016 同写死
`su -c`，在 AOSP su 设备上同样静默失效——最小修复非重写）。
（实测：.18 探测 su✓ tcpdump✓ → 抓包启动成功 → 捕获 107 条记录；
选中 PINGRESP 后 8 条新记录涌入详情不漂移；列宽拖拽表头 382→586
右移生效；1280×800 布局回归；停止/WM_CLOSE 零残留；216/216 测试、
debug/release 零警告。）

### 返工 R6：用户新反馈十点（2026-12-24，分 4 阶段执行；阶段 1、2 完成）

R5 验收通过后用户提出十点新反馈。规划阶段经 AskUserQuestion 确认四项
决策：①**分 4 阶段先易后难**（每阶段独立汇报验收，符合「一次一个阶段」
纪律）；②全平台只自带 scrcpy 去掉 platform-tools（用户称三平台包都含
adb；阶段 4 实施时**先解包核验**，不含则如实汇报只为该平台保留兜底）；
③宫格自动刷新默认开+可暂停；④fps 默认「不限制」（实测 scrcpy
`--max-fps` 无默认值，不传=跟随设备刷新率）加 60/30/20/15 档。

**阶段 1（快速项 ②④⑤⑧⑩①，已完成真机实测）：**
- ② 设备信息 CPU 去重：删静态 CPU 卡片（与监控条 CPU 栏重复），ABI 并入
  监控条 sub_text2，卡片网格重排；
- ④ 网络监控 Header 复制：Headers 整块文本 → 逐行 name+value（敏感头
  「已脱敏」标注）+ 单条复制按钮 + 详情右上「复制 Headers」全部；
- ⑤ 选中请求填入 API 调试：`http_capture_to_api_request` 纯函数（3 单测）
  + HTTP 详情「填入 API 调试」按钮 → Root::fill_api_debug 跳页回填；
  **敏感头处理经用户验收反馈修正（D-041）**：首版跳过脱敏头被推翻，改为
  HttpCapture 增仅内存字段 raw_sensitive_headers（serde skip 不进导出/
  持久化）保留捕获原值，填入时以原值明文还原（可直接发送）；展示/导出/
  复制仍脱敏不泄漏；原值不可得（旧导出回读）才跳过并提示手动补全；
- ⑧ 设备管理：IP/端口拆两个输入框（端口默认 5555）；在线设备卡片加快捷
  操作行——桌面（绿）/投屏（蓝）/关前台（紫）/重启（橙）/关机（红），
  危险两项 Danger 二次确认，经 Root 代理方法执行（函数页 spawn 无 window）；
- ⑩ 设置页手动路径 bug 修复：**根因 = 渲染期每帧把配置值回写输入框**
  （use_keyed_state 按键 notify → 重渲染 → 逐键抹除用户输入，「应用」
  提交的永远是旧值）；改用 PathInputState（input + synced_from）只在配置
  真变化时回写一次；探测失败不再静默（manual_rejected 红色警告条）；
  DirPickerView 扩展**文件模式**（new_file + allowed_names 精确匹配 +
  单击选中 +「选择此文件」）供选 adb/scrcpy 可执行文件，设置页加「浏览…」
  选中即自动应用；
- ① Linux 支持补齐：reveal_in_file_manager 补 xdg-open；**标题栏窗口按钮
  Linux 失效修复（KI-032：gpui-pre-linux X11/Wayland 的
  on_hit_test_window_control 是空实现 → 补 on_click 兜底，关闭必须先
  save_on_close 因 remove_window 不触发 on_should_close；Windows NC 路径
  拦截不会双执行）**；locator/scrcpy_locator 补 Linux 路径（opt/snap/
  flatpak）；local_quick_roots 补 /media /mnt /run/media。
  验证限制如实说明：本机无 Linux 交叉工具链，只能 rustc --target 交叉
  类型检查（含反向验证），运行时行为待用户 Linux 实测。

（实测：239/239 测试（新增 3）、debug/release 零警告、clippy 相对 R5
基线零新增；真机六点全通过——重启确认框取消 uptime 连续、桌面 HOME
前台 medicalcare→launcher3、关前台桌面拒绝/settings 真关、投屏 scrcpy
进程+跳页+停止零残留、设置页手输新路径真实写 config（旧代码此处必为空）、
无效路径红色警告条、浏览选 adb.exe 自动应用、Header 全部复制剪贴板 1182
字符+单条复制恰 45 字符、填入 API 调试 URL 原始编码+4 头回填+跳过 1 个
脱敏头通知、CPU 卡已删+ABI 入监控条、1280 布局四页 max_x<1280；
零残留（设备端 tcpdump/代理/tmpfile 清零、前台 App 恢复、测试实例与
产物清理，用户 release 实例未受影响）。）

（**⑤ 阶段 1 验收反馈修正（D-041，2026-12-24）**：上述「跳过 1 个脱敏头」
行为经用户反馈推翻——改为敏感头原值明文填入。240/240 测试、双构建零警告、
clippy 零新增；真机端到端实证：构造含 Authorization/Cookie 的 pcap → 回放
→「填入 API 调试」Headers 回填原值明文（`Bearer TOK-PLAIN-7788XYZ`/
`sid=abc-session-token; theme=dark`）→「发送」→ 宿主机回显服务器记录实际
字节逐字符一致（无掩码无乱码）；展示/复制/导出仍脱敏（剪贴板实证
`Bea***XYZ（已脱敏）`）；api_debug.json 历史 request_headers 仍掩码。
详见 PROGRESS.md「返工 R6 阶段 1 反馈修正」。）

**阶段 2~4：**
- **阶段 2（第 3+6 点）已完成真机实测（D-044）**：合并「截图与录屏」入
  「scrcpy 投屏」单页（导航 11→10，capture.rs 删除，screen_capture_service
  保留；截图预览/保存、录屏 SIGINT+moov+拉取闭环、历史 20 条、取消二次
  确认全迁移）+ 多设备宫格（每台在线设备 screencap 缩略图——页面层直调
  run_bytes_for_device 不经 ScreenCaptureService，3/5/10 秒可选默认 5，
  自动刷新默认开+可暂停+立即刷新，代际号+inflight 防堆积+离页 deactivate，
  设备离线自动清格）+ 多选/单选投屏（循环调 ScrcpyService::start，已在
  投屏跳过计数；点卡片设为当前设备走 root.update 直调防 KI-031 重入）+
  参数移设置模块（分辨率/码率/fps[不限制,60,30,20,15] 默认不限制/只读/
  --no-audio/同时录屏/宫格刷新两项；ScrcpyConfig serde(default) 旧配置
  兼容；设置页变更实时推投屏页，投屏页宫格设置走 persist 不推回防重入）。
  （实测：242/242 测试（新增 3）、双构建零警告、clippy 零新增（41→39）；
  真机——6 台在线宫格全渲染、定时刷新时间戳推进/暂停冻结/手动恢复三态
  实证、勾选 2 台投屏独立会话+停止全部 code=0 零残留、**投屏进行中宫格
  screencap 无冲突**（用户要求核验项，adb server 并发实证）、截图
  10197 字节+录屏 60 秒 moov true+设备端临时文件清零、设置页 fps 五档
  选 30fps+静音开关落盘 config、scrcpy 进程命令行实证 `--max-fps 30
  --no-audio`、1280 布局 max_x=1248、零残留（孤儿 adb 按父进程已死判据
  清理，用户实例与其 scrcpy 会话未受影响——用户 49.97 会话退出系该设备
  自行离线所致，已核查日志实证）。）
- **阶段 3（第 7 点）已完成编码与 macOS 构建验证（D-045），待用户真机验收**：
  文件管理——隐藏本地栏（可切换）+ 列表↔宫格（设备端/本地同时生效，
  虚拟列表按行×列渲染）+ 左右栏宽拖拽（分隔条拖拽只改内存，save_on_close
  统一落盘）+ txt 预览编辑+内建搜索+保存回写（TextareaState searchable；
  设备端新增 `file_service::push_oneshot` 写临时文件后 adb push，覆盖前
  二次确认）+ 记住样式（`[file_manager]` 段 serde(default) 旧配置兼容）；
  图片预览已有不重做。本机 macOS 无 ADB 设备连接，真机实测项（设备端
  宫格/编辑回写/拖拽落盘）待用户在 Windows 真机环境验证后验收。
- **阶段 4（第 9 点）已完成编码与 macOS 构建验证，待用户真机验收**：
  解包核验三平台 scrcpy 包（linux x86_64 / macos aarch64 / macos x86_64 /
  win64 v5.2）**均含真实 adb**（ELF / universal Mach-O 可运行 / PE32）；
  build.rs 只解压 scrcpy（不再解 platform-tools，缺 adb 时警告）；
  AdbLocator 最后兜底改为 `tools/scrcpy/` 内 adb（仍排系统候选之后，
  source「程序自带」），删除 `bundled_platform_tools_dir()`；同步更新
  D-039 修订、AGENTS.md 3.1-2/3、build.rs 注释；单测 247/247（新增
  自带 scrcpy 目录解析单测）。真机验收项见 PROGRESS.md 阶段 4 节。

### 第十二阶段：功能整合与稳定性优化（第十、十一阶段完成后；**尚未开工**——R6/R7 完成后用户指示先启动第十三阶段，本阶段顺延待用户确认）

任务：API 调试与网络监控独立运行 + 共享数据模型/基础设施（JSON 格式化/
过滤/导出不重复实现）；GPUI UI 更新与异步任务生命周期检查；设备断开资源
清理、代理进程异常退出、Root 采集进程异常退出、多设备同时监控、长时间
运行内存、高频请求 UI 响应、大量 MQTT 消息列表性能、Windows/macOS
兼容性检查；更新全部项目文档。

### 第十三阶段：设备发现与 UDP 救援（模块 M，规划 2026-12-24 用户提出；N1/N2、D-049 多端口修正、D-050 分组/过滤/非 Android 排底、D-051 Tab 顺序命名调整、N3 改 IP（D-052 + D-053）及 D-054 三项体验修复均已通过用户真机验证（2026-12-25）；N3 重启设备分支待用户补验；N4 下发平台信息默认不做）

> 决策记录：**D-042**（独立模块 M + 四里程碑拆分）、**D-043**（非 Android
> 设备灰显策略 + 批量操作安全规则）、**D-046**（N1 实现决策）。协议验证结论见
> PROGRESS.md「第十三阶段 N1 协议验证记录」（2026-12-24 真机脚本实证）；
> N1 编码实现与验证记录见 PROGRESS.md「第十三阶段 N1 实现」（2026-12-24）。

目标：解决**设备 adb 关闭时彻底失联**的运维痛点。现有模块（设备管理/
文件/Logcat/网络监控/快捷操作）全部以 `adb devices` 能扫到设备为前提；
adb 一关，ADB_Desk 对该设备完全无能为力。本阶段利用设备内 ITC 医护 App
（`com.itc.medicalcare` 等，system uid）**自带的 UDP 广播管理协议**，
在 adb 不可用时仍能发现设备并远程下发运维指令（开 adb / 改 IP / 重启），
开 adb 后即可回到常规 ADB 流程。

用户已确认两点（2026-12-24）：① 本功能**就是针对这个特定 App**，通用性
不是问题（不做成通用能力，界面须明示适用边界）；② `ADBManager.
openADBStartTimer()` 确实能打开 adb，是 App 的合规功能，**无需再反编译
确认**。

**协议规格（源：反编译 `com.itc.basemodule.receiver.UdpBroadcastThread`
+ 用户提供的 `com.itc.basemodule.constants.UDP` 常量。以下为实现依据，
编码前不得凭记忆臆测，须逐条比对源码）：**

- **端口**：设备 `init(16666)` 监听 UDP 16666；设备回发响应也发往
  `255.255.255.255:16666`。桌面须 bind 16666 收发（同一端口）。
  **养老系统端口 26666（用户 2026-12-25 补充，D-049）**：养老系统设备监听
  UDP 26666，其他系统 16666；桌面同时绑定 16666 与 26666，向两个端口发送
  发现包并从两个端口收集响应，设备记录其协议端口（`protocol_port`），
  后续 OPEN_ADB 与回执均走对应端口。
- **ACTIONCODE 常量（五个，全部已确认）**：
  `FIND_DEVICE="MedicalRequestNet"`、`OPEN_ADB="MedicalRequestOpenAdb"`、
  `UPDATE_IP="MedicalModifyNet"`、`SEND_INFORMATION="MedicalRequestPlatformInfo"`、
  `RESTART_DEVICE="MedicalRequestReboot"`。
- **方向判别（关键易错点）**：命令与响应使用**同一个 ACTIONCODE**
  （五个命令均如此——设备的响应报文里也写 `MedicalRequestNet` 等）。
  区分方向**只看 `CMD` 字段**：设备端仅处理 `CMD: MedicalServer`
  （`if (cmd.equals("MedicalServer"))`）；设备回发的响应一律
  `CMD: MedicalClient`。故：发命令必带 `CMD: MedicalServer`，
  收响应按 `CMD: MedicalClient` + ACTIONCODE 过滤（否则会把自己发的
  广播回环误当设备响应）。
- **报文骨架**：以 `ITC` 开头（`msg.startsWith("ITC")`）、`\r\n` 分行、
  **第 2 行（index 1）必须是 `ACTIONCODE: <值>`**（解析循环内每轮都读
  `stringArray[1]`，故首行须为占位行如 `ITC/1.1 200 OK`）。
- **各命令的必需字段（缺字段 → 设备端 NPE 被 catch → 该监听线程 exit()
  后重启，约 2 秒空窗，操作静默失效）**：
  | 命令 | 必需字段 | 分支条件与副作用 |
  |---|---|---|
  | FIND_DEVICE | `DEVICE_TYPE: ANY` | `appType.equals(deviceType) \|\| deviceType.equals("ANY")`；deviceType 为 null 即 NPE，故必须显式发 ANY（或该设备确切 appType）。命中则广播回设备信息。**不重启** |
  | OPEN_ADB | `PHYSICAL_ADDRESS: <MAC>` | 首项即 `physical_add_send.equals(本机MAC)`，null 时短路前就 NPE，故必须带。设备内部做 `:`→`-` 归一后比对。回执后调 openADBStartTimer()。**不重启** |
  | UPDATE_IP | `PHYSICAL_ADDRESS_0: <MAC>` + `IP_0`/`MASK_0`/`GATEWAY_0`/`DNS_0` + `DEVICE_NAME` + `DEVICE_TYPE` | **比对的是 `physical_add`（来自 `PHYSICAL_ADDRESS_0:`），与 OPEN_ADB 的 `physical_add_send` 不是同一字段**——发错字段名即 NPE 静默失效。改完 IP 后 `finally { reboot() }`，**必然重启（异常路径也重启）** |
  | RESTART_DEVICE | `PHYSICAL_ADDRESS: <MAC>`（或留空 = 全网生效） | `physical_add_send` 匹配或 null/empty → restartDevice() + reboot()。**必然重启** |
  | SEND_INFORMATION | `PHYSICAL_ADDRESS:` + `PLATFORMIP:` + `HTTPPORT:` + `MQTTPORT:` + `MQTTNAME:` + `MQTTPASSWORD:` | 校验端口 0~65535 与 IPv4 合法性后写入 appCache 并 reboot()。**必然重启**；会改设备连接的平台地址与 MQTT 凭据 |
- **`PLATFORMIP` 源码拼写 bug（无害，但须知）**：判断用
  `contains("PLATFORMIP")`，截值却用 `"PLATFIRMIP: ".length()`——两字符串
  长度同为 12，故按 `PLATFORMIP: x.x.x.x` 发送可正确解析。**不要"修正"
  成 PLATFIRMIP**（那样 contains 判断不过）。
- **FIND_DEVICE 响应格式**（`findDevice()` 拼装，设备发现的解析依据）：
  `ITC/1.1 200 OK` / `ACTIONCODE: MedicalRequestNet` /
  `REQUESTDESCRI: success` / `NETNUM: 1` / `CMD: MedicalClient` /
  `DEVICE_NAME:` / `DEVICE_TYPE:` / `CHIP_INFORMATION:`(=Build model) /
  **`IP_0:`(设备 IP)** / `MASK_0:` / `GATEWAY_0:` /
  **`PHYSICAL_ADDRESS_0:`(设备 MAC)** / `DNS_0:` / `IP_1`~`DNS_1` 恒为 0 /
  `Content-Length: 1` / `END`。
- **发现流程是其余操作的硬前置**：adb 关闭时既无 IP 也无 MAC，而
  OPEN_ADB/UPDATE_IP/RESTART_DEVICE 均需目标 MAC。FIND_DEVICE 响应中的
  `PHYSICAL_ADDRESS_0` 即所需 MAC，`IP_0` 即随后 `adb connect <ip>:5555`
  所需。实现时 MAC **原样回传**（不自行转换冒号/短横线，最稳妥）；
  `UPDATE_IP` 的 `DEVICE_TYPE` **必须回显设备自己响应里的值**（设备用它
  反查 activity，匹配不上会把 appType 写成 null）——因 FIND_DEVICE 已给出
  该值，**无需 `AppType` 枚举源码**。
- **安全属性**：设备端对 MAC 做相等校验，故带 MAC 的指令**只命中指定那一台**
  （广播亦然）；`RESTART_DEVICE` 允许 MAC 留空 = 全网生效，UI 须明示并
  默认不勾选。
- **设备端为单例、字段跨包不复位**（可能残留上一次的值），故每包都要
  显式带齐必需字段，不依赖残留状态。

**里程碑拆分（按风险与依赖递进，每步独立验收）：**

- **N1 协议验证 + 设备发现（FIND_DEVICE）**：协议**已于 2026-12-24 真机
  脚本验证通过**（证据见下节「N1 协议验证结论」）；**Rust 服务 + UI 发现
  列表已编码完成并已通过用户真机验证**（`domain/udp_rescue.rs`、
  `services/device_discovery.rs`、`ui/pages/device_discovery.rs`，含非
  Android 设备展示与灰显、批量选择条；2026-12-25 新增养老系统 26666 端口
  搜索与设备协议端口记录，D-049 已通过用户真机验证；新增分组 Tab（全部/
  普通病区/ICU 病区/手术室病区/养老病区/其他，D-051 顺序命名调整已通过
  用户验证）、过滤输入框（IP/设备名称/设备类型）与非 Android 排底，D-050
  已通过用户验证；D-054 三项体验修复（投屏刷新无闪烁、投屏设备名称+地址、
  设置页提示换行）已于 2026-12-25 通过用户验证；见 PROGRESS.md「第十三阶段
  N1 实现」「N1/N2 验证通过与多端口修正」「N1 增强」「验证收尾记录」）。
- **N2 打开 ADB（OPEN_ADB）+ 自动连接（单个 + 批量）**：带 MAC 下发 →
  收到 `MedicalRequestOpenAdb`/`CMD: MedicalClient` 回执即视为成功
  （脚本验证已确认此回执可得）→ 自动 `adb connect <IP_0>:5555`。
  批量场景逐台发送并独立记录结果（已发/收回执/超时）。
  **编码已完成并已通过用户真机验证**（2026-12-25，D-048；单测 271/271）：
  `build_open_adb_packet` 拒绝空 MAC、按设备协议端口（16666 普通 / 26666
  养老，D-049）单播下发、最多尝试 3 次（单次等待 1.5 秒、重试间隔 ≥2 秒）、
  收到回执后经 AdbService 自动 `adb connect <IP>:5555`（短暂重试）、批量
  串行间隔 300ms、行内与批量按钮均 Danger 二次确认并写 operation_log、
  逐台结果回写列表行、取消与离页中止。养老系统 26666 端口（D-049）待用户
  真机验证。
  **仍未测出的一项**：`openADBStartTimer` 的 "StartTimer" 是否限时后
  自动关闭 adb——脚本验证时该设备 adb 本就开着，监控 3 分钟无变化，
  **必须在 adb 处于关闭状态的设备上实测**才能确定救援窗口时长（N2 已实现
  收到回执后立刻自动 connect；若存在限时关闭需据实测结果再评估倒计时提示）。
- **N3 改 IP（UPDATE_IP）+ 重启设备（RESTART_DEVICE）**（**D-052**：UPDATE_IP
  批量经用户 2026-12-25 确认采用「基准 IP + 自动递增」，确认框逐台预览新
  IP；单台/批量改 IP 均校验严格四段 IPv4、连续掩码、非网络/广播地址、
  IP≠网关及与其它已发现设备当前 IP 冲突；新 IP 与网关不同网段按 D-053 改为
  确认框提示不阻断，兼容现网 172.16.14.x/24 + 网关 172.16.15.254 配置；
  重启空 MAC 整批拒绝并由单测锁定。**用户 2026-12-25 真机验证：改 IP 已通过；
  重启设备分支尚未单独反馈，待补验**）：两者均**必然重启设备**，Danger
  二次确认须逐项回显（目标 MAC/IP、新 IP/掩码/网关/DNS、"设备将立即重启"）；
  改 IP 须校验 IPv4 合法性（D-053 放宽同网段为提示）
  （设备端仅对 SEND_INFORMATION 校验端口，UPDATE_IP **无任何校验**，
  错误配置会让设备彻底失联——**这是本阶段最高风险操作**，UI 须强提示
  并支持"先记录当前配置"以便回滚）。改 IP 后设备 IP 变化，原
  `adb connect` 地址失效，UI 须提示新地址。
  **批量限制**：UPDATE_IP **不允许多台套用同一 IP**（必然 IP 冲突、
  整批设备一起失联）——批量改 IP 只允许"基准 IP + 自动递增"模式且须
  预览每台的新地址逐条确认，或直接禁用批量改 IP（实现前与用户确认取哪种）。
  RESTART_DEVICE 允许批量（多台重启是真实运维需求），但须最强确认
  （列出全部目标设备名/IP/MAC 与台数）。
- **N4 下发平台信息（SEND_INFORMATION）**：**默认不做，待用户明确要求**。
  改的是设备连接的平台 IP/HTTP 端口/MQTT 端口/**MQTT 账号密码**且必重启，
  风险与影响面最大；常量已知但本阶段不实现（不堆砌代码原则）。

**N1 协议验证结论（2026-12-24 真机脚本实证，桌面 172.16.14.212 ↔
设备 172.16.14.9:5555，PowerShell UdpClient 独立脚本，验证后已删除脚本、
未触碰项目代码）：**

- **发现流程可用**：单播 `172.16.14.9:16666` 发送发现包 → 383 字节完整
  响应，解析出 `DEVICE_NAME: dev`、`DEVICE_TYPE: slave`、
  `CHIP_INFORMATION: rk3568_11`、`IP_0: 172.16.14.9`、
  `MASK_0: 255.255.255.0`、`GATEWAY_0: 172.16.15.254`、
  `PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63`、`DNS_0: 8.8.8.8`。
- **开 adb 可用**：把响应里的 `PHYSICAL_ADDRESS_0` **原样回传**作为
  `PHYSICAL_ADDRESS` → 设备回执 `ACTIONCODE: MedicalRequestOpenAdb` +
  `CMD: MedicalClient` + `END`；设备 logcat 打出 `开启adb 111` →
  **`开启adb 222`**（后者证明 MAC 比对通过，即 `openADB()` 与
  `ADBManager.openADBStartTimer()` 均已执行）。发包前后 adb 连接保持
  ALIVE，未受影响。
- **规划中两个未知已解**：① `UdpBroadcastThread` **确实 App 启动即常驻**
  （UDP 16666 在 `/proc/net/udp6` 通配地址监听，uid=1000，socket inode
  经 `/proc/<pid>/fd` 确认归属 medicalcare 进程）；② `appType` **不为
  null**（若为 null 则 `appType.equals(deviceType)` NPE 无响应，实际
  `DEVICE_TYPE: ANY` 正常命中并应答）。
- **包格式正确性实证**：设备端 logcat 全程 `while port:16666` 循环未中断
  （畸形/缺字段包会 NPE → `exit()` → 重启线程，日志会出现空窗），
  说明我们发的两种包都被完整正确解析。
- **三个新发现（原规划未涵盖，实现须处理）：**
  1. **子网定向广播无效，必须用 `255.255.255.255`**：发往
     `172.16.14.255:16666` **无任何响应**，发往 `255.255.255.255:16666`
     才有响应。故发现流程用受限广播；已知 IP 时优先单播（最干净）。
  2. **自己发的广播会被自己收到（回环）**：桌面 bind 16666 后向 16666
     广播，会收到来自**桌面自身 IP**（172.16.14.212:16666）的包，其
     `CMD: MedicalServer`（即我们发的命令本身）。**必须按
     `CMD: MedicalClient` 过滤**，否则设备列表会混入"桌面机"这类幽灵
     条目。设备端自身也收到自己回发的 `MedicalClient` 包，但因
     `cmd != MedicalServer` 未二次触发——**设备不会自激**（已实证）。
  3. **协议生态里存在非 Android 设备**：广播扫到 `172.16.13.165`
     （`CHIP_INFORMATION: ESP32-3.2.3-12222`、`DEVICE_TYPE: switch_new`、
     `DEVICE_NAME: Controller_0000`、掩码 `255.255.248.0` 即 /21）。
     该单片机**同样实现了本 UDP 协议并正常应答发现请求**，但没有 adb。
     另注：其网段（172.16.13.x/21）与桌面（172.16.14.x/24）实为同一
     大网段，故广播可达——**发现结果可能跨子网**，列表不能假设同 /24。
- **`DEVICE_TYPE` 取值不可枚举校验**：实测出现 `slave`、`switch_new`，
  两者都不在源码 `typeList`（Doorway/Nurse/Host/BedExtension/Bbs/
  DutyRoomExtension/NurseAuxiliaryTerminal）内 → 响应里的类型是自由字符串，
  **解析须原样保留、不得用枚举白名单校验**（否则未知类型被丢弃）。

**非 Android 设备的展示与灰显（用户 2026-12-24 要求）：**
- **一律展示，不因非 Android 而隐藏**——发现列表如实反映"网段内所有会
  应答本协议的设备"（含 ESP32 交换机等），这对现场排查有价值。
- **操作按钮灰显（disabled）而非隐藏**，并给出 tooltip 说明原因
  （"非 Android 设备，不支持 ADB 操作"），保持布局稳定、用户能看出
  "这台被识别为不可操作"而不是"这台没有功能"。
- **判定方式（2026-12-25 用户确认，D-047 更新）**：协议响应中**没有**"是否
  Android"的显式字段，但**设备类型 `DEVICE_TYPE` 可直接区分**（用户提供
  全量类型清单）：
  - **明确非 Android 的类型**（操作灰显）：`switch`（音频交换机）、
    `switch_new`（控制器）、`passageway`（走廊屏）、`mcu_sickbed`
    （嵌入式病床分机）、`mcu_doorway`（嵌入式病房门口机）、
    `mcu_btn_sickbed`（IP病床分机）、`sickbed`（病床分机）、`poe_speaker`
    （POE扬声器）、`guard`（高新部门禁）；
  - **除上述明确标注非 Android 的类型外，全部按 Android 处理**（可操作），
    **包括 `pda`（移动护理PDA）、`bedside`（床旁分机）、`icu_guard` 等**；
  - 未收录类型回退 `CHIP_INFORMATION` 前缀启发式（ESP32/ESP8266/STM32 等
    单片机 → 非 Android）；仍无法判定时**默认 Android 可操作**（误灰显
    等于功能不可用，误放行代价只是点击后得到明确错误提示）；
  - **不能**用"TCP 探测 5555 是否开放"作灰显依据——adb 关闭正是救援
    场景，那样会把最需要救援的设备灰掉（设计陷阱，明确禁止）；
  - 可叠加"已在 `adb devices` 中在线"作为辅助标记（显示为在线，仍允许
    操作），不作灰显依据。
- **类型展示（用户 2026-12-25 要求）**：发现列表统一按设备类型展示为
  **「中文名（device_type）」**（如 `ss_state` →「手术状态屏（ss_state）」、
  `pda` →「移动护理PDA（pda）」、`switch_new` →「控制器（switch_new）」）；
  全量映射表见 `domain/udp_rescue.rs` 的 `DEVICE_TYPE_NAMES`（用户
  2026-12-25 提供并补充，共 32 项）：
  - 手术病区（全为 Android）：`ss_host` 手术室主机、`ss_guest` 手术室对讲
    分机、`ss_assist` 手术室协同分机、`ss_state` 手术状态屏、`ss_bbs`
    手术公告屏；
  - ICU 病区（均为 Android）：`icu_family` 探视家属分机、`icu_host`
    探视医护主机、`icu_sickbed` 探视病床分机、`icu_guard` 智能门禁、
    `nurse` 智慧护理屏、`duty` 值班室分机；
  - 养老系统（均为 Android）：`screen` 监护大屏、`host` 医护主机、
    `bedhead` 床位分机（养老 `host` 与普通病区主机同名同 app 包名，无法
    区分，统一展示「医护主机（host）」）；
  - 普通病区：`doorway` 病房门口机、`host` 医护主机、`apk_sickbed`
    安卓版病床分机、`bbs` 看板屏、`guard` 门禁、`pda` 移动护理PDA、
    `mcu_doorway` 嵌入式病房门口机、`apk_passageway` 安卓版走廊屏、
    `slave` 医生主机、`switch` 音频交换机、`bedside` 床旁分机、
    `passageway` 走廊屏、`mcu_sickbed` 嵌入式病床分机、`mcu_btn_sickbed`
    IP病床分机、`sickbed` 病床分机、`switch_new` 控制器、`poe_speaker`
    POE扬声器。
  未收录类型展示「未知类型（原值）」、空值展示「未知类型」，且不丢弃设备、
  仍按可操作处理。

**批量操作（用户 2026-12-24 要求：设备多时不能一个个点）：**
- **多选机制**：列表行复选框 + 全选/反选 + 底部批量操作条（显示已选台数），
  复用应用管理页批量卸载的既有交互模式（`apps.rs` 先例：复选框多选 →
  确认对话框列出全部目标 → 逐个执行）。
- **逐台发送、独立结果跟踪**：批量不是"一次广播搞定"——每条指令都带
  **各自的目标 MAC**，逐台发送并独立记录结果（已发/收到回执/超时无响应），
  结果回写到列表行（成功/失败标记）并写 operation_log。
- **发送节奏**：串行 + 间隔（建议 ≥300ms，可配），避免瞬时灌包；
  UDP 无确认语义 → **每台须重试**（建议 2~3 次、单次等待 1~2 秒；
  注意设备端畸形包会 NPE 重启监听线程有约 2 秒空窗，**重试间隔不得
  小于 2 秒**以免撞上空窗期误判失败）。
- **灰显设备不可被批量选中**（全选时自动跳过，并在批量条提示
  "已跳过 N 台非 Android 设备"）。
- **各操作的批量许可**：
  | 操作 | 批量 | 约束 |
  |---|---|---|
  | FIND_DEVICE 发现 | 天然广播（一次发现全部） | — |
  | OPEN_ADB | **允许** | 无破坏性，最适合批量 |
  | RESTART_DEVICE | **允许但最强确认** | 列出全部目标（名称/IP/MAC）与台数；医疗终端整批重启影响面大 |
  | UPDATE_IP | **受限**（见 N3） | 同 IP 套多台必冲突；用户 2026-12-25 确认采用「基准 IP + 自动递增」：按勾选顺序逐台 +1，确认框逐台预览原 IP → 新 IP，发送前校验唯一/网段合法/不与其它已发现设备冲突 |
  | SEND_INFORMATION | N4 默认不做 | — |
- **硬性安全规则（实现时必须遵守）**：`RESTART_DEVICE` 分支源码允许
  `PHYSICAL_ADDRESS` 留空 → **空值等于对全网所有设备生效**
  （`physical_add_send == null || isEmpty` 即通过校验）。
  **ADB_Desk 任何情况下都必须显式填入目标 MAC，绝不发送空 MAC 包**——
  否则一条指令会重启整个病区的所有设备。此规则须写进代码注释与单测锁定。

**合规与安全约束（红线）：**
- 不违反总指令红线：只从外部发 UDP 到 App 厂商**自带且预期响应**的协议
  入口，不修改 App、不注入、不 Hook、不重打包 APK。性质等同"使用厂商
  管理协议"，与现有 `settings put`、拉起官方 scrcpy.exe 同级。
- 但本阶段能力**安全敏感度高于既有模块**（可远程改设备网络配置、远程
  重启医疗终端、远程开启调试端口），故强制：所有下发操作二次确认
  （AlertDialog Danger，列出目标设备与全部参数）、绝不静默发送、
  发送与结果全部写 operation_log、界面常驻"ITC 专用协议，非通用能力"
  与"App 未运行时救援无效"能力边界提示。
- **新增依赖**：无需（`std::net::UdpSocket` 足够：`set_broadcast(true)`、
  bind 16666、读超时）。若实现中发现需要新 crate，必须先询问用户。
- Windows 防火墙：桌面 bind/接收 16666 广播响应可能需放行入站，实测确认
  并写入文档；macOS/Linux 同网段广播行为差异需验证（约束：全平台兼容）。
- 广播 `255.255.255.255` 仅同子网可达（当前 172.16.14.x 满足）；跨网段需
  known-IP 单播或 directed broadcast，界面如实说明限制。
- 与既有模块的关系：**不修改** 设备管理/快捷操作等已验收模块；发现到的
  设备开 adb 后由 `adb connect` 接入既有 DeviceService 流程（复用，不另建
  设备列表模型）。`domain/` 放协议模型与报文组包/解析（纯函数可单测），
  `services/` 放 UDP 收发与超时/重试，`ui/pages/` 放页面（模块 M）。
- **实施时须同步修订 ARCHITECTURE.md（避免遗漏）**：其「核心原则」第 2 条
  现为「设备发现与状态**只由** `DeviceService` 负责，其他服务向其订阅/查询」
  ——模块 M 引入的是**第二条独立于 ADB 的发现通路**（UDP 广播，前提恰是
  adb 不可用），与该"只由"表述冲突。实施时须把该原则改为按通路限定
  （如「**ADB 通路的**设备发现与状态只由 DeviceService 负责；模块 M 的
  UDP 发现通路独立，两者仅在 `adb connect` 成功后汇合到 DeviceService」），
  并把新服务/页面写入目录树、状态管理与服务依赖关系三处。
  另：ARCHITECTURE.md 按项目惯例**只记录已落地实现**（模块 H 至今未实现
  故未写入），故本阶段规划期不改该文件，留待编码时同步。

**验收标准：** 真机（ITC App 在跑）上发现流程能列出设备（IP/MAC/名称/
类型/机型正确，类型按「中文名（device_type）」展示）；**发现结果包含非
Android 设备（如音频交换机/控制器）且如实展示、操作按钮灰显 + tooltip
说明原因，pda 等 Android 设备正常可勾选**；带 MAC 下发 OPEN_ADB 后设备 adb
真实可连（`adb connect` 成功）；**批量操作可用**（多选/全选跳过灰显设备/
逐台发送并独立回写结果/失败重试/台数与目标清单在二次确认对话框中完整回显）；
改 IP / 重启在真机上生效且二次确认与操作日志齐备；畸形/缺字段包不会导致
设备端异常（实测确认 NPE 空窗行为并在实现中规避）；**任何路径都不会发出
空 MAC 的 RESTART_DEVICE 包**（须有单测锁定）；桌面 socket 资源在页面关闭
/应用退出时释放；1280×800 布局回归；Windows 实测 + macOS 行为如实说明。

**风险提示（写入文档，实施时须复核）：** ① 协议为**私有未公开**，App 升级
可能变更字段/端口，须以实测为准（本节已标注验证日期 2026-12-24 与来源：
反编译 `UdpBroadcastThread.java` + 用户提供 `UDP` 常量类 + 真机脚本实证）；
② 报文**无鉴权、无校验位**，同网段任何人都能下发同样指令（含改 IP/重启）
——这是 App 既有设计，ADB_Desk 不引入也不放大该风险，但界面须告知用户；
③ 多台同型号设备同时应答时需按 MAC 去重；④ UPDATE_IP 配错网段会导致设备
永久失联（需现场救砖），必须最强确认；⑤ **空 MAC 的 RESTART_DEVICE 会
重启全网所有设备**（源码允许 null/empty 通过校验）——绝对禁止发送；
⑥ 发现结果可能跨子网（实测扫到 /21 网段的 172.16.13.165），列表不能
假设同 /24，批量操作的目标可能分布在多个网段；⑦ 非 Android 判定以
`DEVICE_TYPE` 明确非 Android 清单为准（用户 2026-12-25 确认，D-047），未收录
类型回退 `CHIP_INFORMATION` 启发式并默认按可操作处理——策略为"未知默认可
操作"（误放行代价小、误灰显等于功能不可用），列表展示「中文名（device_type）」
便于人工复核；类型清单若随设备固件升级新增，需按用户提供清单同步维护。

### 后续（暂不排期）

- 模块 H：Android Studio 项目关联（解析 applicationId/namespace、关联包名过滤、一键装 APK）。
  依赖模块 D/H 基础，可在第四、五阶段后穿插实现。
- scrcpy 第二阶段：窗口内嵌视频流（需评估解码方案，另行立项）。
- 原第九阶段性能基准若未达标项的专项优化。

## 阶段依赖关系

```
阶段一(骨架) → 阶段二(设备/AdbService) → { 阶段三(文件) / 阶段四(Logcat) / 阶段五(APK) / 阶段七(截屏) }
阶段二 → 阶段六(信息/终端)
阶段二 → 阶段八(scrcpy)
全部 → 阶段九(性能/跨平台) → 阶段十(API 调试) → 阶段十一(网络监控) → 阶段十二(整合优化)
阶段二(设备/AdbService) → 阶段十三(设备发现/UDP 救援)
```

阶段十与十一串行执行（用户指令：未经确认不得跳过阶段、改变顺序或合并
阶段）；两者共享基础能力但模块独立。模块 H（项目关联）依赖阶段二、四、五。
阶段十三（设备发现/UDP 救援）技术上仅依赖阶段二的 AdbService（开 adb 后
`adb connect` 接入既有设备流程），业务上独立于 adb 通路（UDP 广播自成
一路），可在阶段十二前后独立实施；其 N2~N4 存在真实设备重启风险，须在
用户在场时实测。

## 总指令要点（2026-12-19 用户下达，全阶段适用）

1. 保持现有架构/代码风格/命名规范，优先复用现有服务、数据模型与基础设施；
2. 不随意引入依赖（新增依赖必须先询问用户）；不引入 Tokio 等新异步运行时
   （除非结合实际需求评估并记录 DECISIONS）；禁 WebView/Electron/浏览器内核；
3. 所有新功能必须考虑 Windows/macOS 兼容性；重要操作必须有错误处理、
   资源释放与异常退出清理；
4. 禁止随意重构：不重写已验收功能、不破坏现有模块、不改公共接口、
   不删已有功能、不大调目录结构；确需调整必须先说明原因/影响/替代方案；
5. UI 保持 ADB_Desk 自身设计语言：可参考其他项目的功能/协议/架构，
   不得复制其 UI 布局、配色、图标、按钮样式、专属文案；
6. 每阶段流程：检查现有代码与文档一致性 → 明确目标 → 分析影响 → 给出
   方案与新增依赖说明 → 分步实施 → 编译检查 → 单测 → 必要真机测试 →
   资源释放检查 → 更新文档 → 汇报（含已知问题与下一阶段建议）；
   待真机验证的功能明确标记，不得虚构测试结果；编译通过 ≠ 验收通过。

## 独立主题阶段：Windows XP 经典（Luna 蓝）主题（D-061，A+B 方案）

- 范围：`ThemeConfig` 调色（暖调 XP 奶油/象牙/云蓝 + `#316AC5` 选中蓝白字 +
  2px 方正圆角）+ XP 标题栏（`#0997FF→#0053EE` 渐变、顶部高光、白字投影、
  白色辅助按钮、Windows/Linux XP 立体窗口按钮、macOS 原生红绿灯保留）。
- 入口：标题栏 4 态循环 + 设置页「外观主题」下拉；配置 `theme_mode = "xp_luna"`；
  切回浅色/深色/跟随系统必须完整恢复默认主题。
- 验收：三平台 release UI 回归（重点标题栏拖拽/窗口控制/关闭保存、选中行对比度、
  切换无残留、旧配置兼容）；不做底层控件全量重绘与图标/滚动条箭头复刻。
- 进度与结果见 `docs/PROGRESS.md` 与 `docs/DECISIONS.md` D-061。
