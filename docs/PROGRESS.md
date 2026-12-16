# ADB Desk 开发进度

> 每完成一个任务必须及时更新本文件。这是更换 AI 窗口后的首要交接依据。

## 当前状态

- **当前阶段：第三阶段（文件管理器）—— 返工+二次返工完成（自由导航/全局设备/拖拽/文件夹传输/自动刷新/su回退），真机实测通过，待用户再次验收**
- 第一阶段：已验收通过（2026-12-14，git b3f24a5）
- 第二阶段：已验收通过（2026-12-15，git d7df447 / 66f3464 / 33b30b2）
- 更新日期：2026-12-15

## 第三阶段已完成任务

- [x] 3.1 `domain/file.rs`：FileEntry/LocalEntry/FileKind 模型、toybox `ls -la` 解析
      （前 7 列固定 + 剩余为文件名，多空格对齐安全，符号链接目标分离）、
      权限错误分类（PermissionDenied/NotFound/Other + 中文解释）、设备路径工具
      （join/parent/normalize）、human_size、format_unix_time
- [x] 3.2 `services/file_service.rs`：FileManagerService（设备端 list_dir/create_dir/delete/
      rename/move/remote_file_size/read_remote_text/pull_oneshot/remote_sha256、
      push/pull 流式启动）+ 本地操作（list_local_dir/delete_local/create_local_dir/
      rename_local/sha256_file）
- [x] 3.3 `services/transfer.rs`：TransferCenter 长驻实体——任务列表
      （Running/Completed/Failed/Cancelled）、活跃期 500ms 进度轮询
      （上传查设备 stat、下载查本地大小，D-013）、取消（kill 进程）、
      重试（原参数重新入队）、清空已完成、Drop 时 kill 全部进行中进程
- [x] 3.4 `ui/pages/file_manager.rs`：FileBrowser 实体页面（D-014）——双栏（本地|设备）、
      ListState 虚拟列表（统一行高 30px）、4 个设备快捷路径、返回上级、
      排序循环（名称/大小/修改时间）、隐藏文件开关、双栏搜索过滤、Ctrl 多选、
      上传/下载按钮、新建文件夹/重命名/删除（AlertDialog 二次确认）/SHA-256、
      文本与图片预览浮层（≤1MB 文本 cat / ≤8MB 图片 pull+解码）
- [x] 3.5 `ui/bottom_panel.rs`：「任务进度」Tab 接入 TransferCenter
      （任务数角标/进度条/取消/重试/清空已完成）
- [x] 3.6 Root 接线：transfer_center 长驻 + file_browser 懒创建（set_module 事件上下文）+
      DeviceService observe 回调同步目标设备序列号；AdbService.adb_path 改为
      Arc 共享（设置一次全部克隆生效）
- [x] 3.7 build.rs：Windows 主线程栈提升至 16MB（KI-012）
- [x] 3.8 修复 KI-012（渲染期创建/update 实体导致栈溢出）与
      KI-013（h_flex items_center 导致面板高度塌缩）

## 第三阶段真机实测记录（2026-12-15，Windows，真机 GEY6R20521019554 等）

全部按 KI-011 验证纪律执行（每次交互后确认进程存活 + 日志 grep panic/overflow）：

1. **页面进入**：侧栏点击"文件管理"→ FileBrowser 懒创建
   （日志：目标设备=Some("GEY6R20521019554")），设备目录 /sdcard/ 加载成功
   25~28 个条目，进程稳定无栈溢出。
2. **双栏渲染**：左本地栏（Downloads 目录列表）与右设备栏（路径栏/快捷路径/
   操作按钮/文件列表/状态栏）像素级确认完整渲染，两栏全高（items_stretch 修复后）。
3. **目录导航**：设备行点击进入子目录（/sdcard/Android/data 加载成功 53 条目）、
   返回上级正常、刷新按钮正常。
4. **上传**：选中本地文件 → 点击上传 → 日志"传输任务#1 完成"，adb 直接验证
   文件已出现在设备 /sdcard/（大小一致、mtime 保留源文件时间——adb push 特性）。
5. **下载**：选中设备文件（window.xml）→ 点击下载 → 日志"传输任务#1 完成"，
   本地 Downloads 出现 16592 字节新文件。
6. **删除二次确认**：选中文件 → 点删除 → AlertDialog 弹出（遮罩像素 diff 7346）→
   Escape 取消 → **adb 确认文件仍在设备上**，日志无删除记录（约束 3.5-2 取消路径安全）。
7. **底部任务面板**：工具栏展开按钮 → 面板打开（config bottom_panel_open=true 持久化）→
   「任务进度」Tab 正常渲染（空态提示文案）。
8. **预览浮层**：双击设备文件 → 预览浮层弹出（像素 diff 675）→ 关闭正常，进程稳定。
9. **权限错误分类**：单测覆盖 Permission denied → 中文提示（含 run-as/root 解释）；
   设备端实测 /data/data 返回 Permission denied（exit=1）。
10. 编译：debug/release 零警告；单元测试 21/21 通过（file 域新增 8 个测试，含时间格式化回归测试）。

## 第三阶段返工记录（2026-12-15，响应用户验收反馈）

用户反馈四点：① 双栏只能看固定目录、不能自由选目录（设备侧要参考 Android Studio 样式）；
② 无法选择设备，多设备时只能操作第一台；③ 拖拽上传/下载完全不可用；④ 只能传文件不能传文件夹。

返工内容：

- [x] R1 **自由导航（Android Studio 风格）**：双栏面包屑（每段可点、可横向滚动）、
      路径输入框（回车跳转、非法路径中文报错）、设备侧「快捷路径」下拉（7 个常用目录）、
      本地侧「常用位置」下拉（桌面/文档/下载/主目录 + Windows 全部盘符，directories v6 Option 安全）
- [x] R2 **全局设备选择**：标题栏设备下拉按钮（当前设备名 + 状态，离线设备置灰，
      底部「设备管理…」入口）；选中设备持久化到 config `selected_device`；
      启动时若持久化设备不在线则回退第一台在线设备；DeviceService observe 回调
      同步 FileBrowser 目标序列号（Logcat 等后续模块直接复用 Root::selected_device_serial）
- [x] R3 **拖拽修复与落地**：根因是 gpui 的 on_drop 只在带 `.id()` 的 Stateful div 上
      注册 hitbox（记为 KI-015）；修复后支持——外部 OS 文件/文件夹拖入设备栏上传、
      本地行拖到设备栏上传、设备行拖到本地栏下载（含多选拖拽）
- [x] R4 **文件夹传输**：上传/下载/拖拽均支持目录（adb push/pull 原生递归）；
      目录总大小（设备侧 `du -sk`、本地侧递归 walk）；进度轮询分级间隔
      （文件 500ms / 目录下载 1s / 目录上传 2s，D-013 扩展）；
      目录 push 目标为父目录（避免 adb 嵌套语义）
- [x] R5 **KI-014 修复**：`overflow_x_scrollbar`（Scrollable 包装）根节点 size_full，
      在 v_flex 中索要 100% 面板高度，把面包屑/路径输入行撑出两个 ~280px 空洞、
      文件列表高度归零。面包屑行显式 `.h(px(26.))` 后恢复。
- [x] R6 单测扩至 25/25（新增 du 解析、设备路径末段、面包屑、本地目录递归大小）

返工真机实测（2026-12-15，Windows，4 台设备在线：RK3568_10 / adc9d7e1e008ba2d /
172.16.14.7:5555 / 172.16.14.9:5555，全程 KI-011 验证纪律）：

1. 布局修复确认：像素扫描文件行恢复 30px 均匀分布（修复前两个 280px 空洞 + 0 行）。
2. 目录进入/面包屑：双击 Alarms 行进入 → 点面包屑 sdcard 段返回（日志两条加载成功）。
3. 设备切换：标题栏下拉 → 选 adc9d7e1e008ba2d → 日志「切换当前设备」→
   设备栏重载新设备 /sdcard（14 条目）→ config.toml `selected_device` 持久化确认。
4. 文件夹下载：设备端建 adbdesk_test/{a.txt,b.txt,sub/c.txt} → 选中 → 下载 →
   任务#1 完成，本地递归结构与内容逐字节一致。
5. 文件夹上传：本地 adbdesk_up_test/{x.txt,sub/y.txt} → 选中 → 上传 →
   任务#2 完成，adb shell 确认设备端结构与内容一致。
6. 拖拽下载：设备行 Alarms 拖到本地栏 → 任务#3 完成，本地出现 Alarms 目录。
7. 拖拽上传：本地 adbdesk_drag_up 拖到设备栏 → 任务#4 完成，设备端 cat 确认内容。
8. 全程进程零 panic / 零栈溢出；测试产物已从设备与本地清理。

待用户手动确认项：从 Windows 资源管理器拖文件到应用窗口（OS 级 ExternalPaths
路径无法用合成鼠标事件自动化，但应用内拖拽已实测通过，两者共用同一 drop 目标区域）。

## 第三阶段二次返工（2026-12-16，响应用户第二轮反馈）

用户反馈两点：① PC 拖文件到设备后设备列表不自动刷新（反方向会刷新）；
② 打开 /sdcard/Android/data/<包名> 报 permission denied，但用户 adb shell 手动可以访问。

问题定位（真机复核）：

- ① 根因：下载方向靠拖拽时的 1.5s 定时刷新（schedule_local_reload）碰巧生效，
  上传方向完全没有刷新逻辑。定时猜测本身也不可靠（大文件传输远超 1.5s）。
- ② 根因：用户的 adb shell 会话是 root（rk3562_t:/ # 提示符，id uid=0），
  而应用走 adb 非交互 shell（uid=2000 shell 用户）。Android 11+（172.16.14.9
  实测）限制 shell 用户读 /sdcard/Android/data/<包名>（drwx--S---）；该设备装有
  Magisk，`su -c id` 返回 uid=0，故可用 su 提权访问。

修复内容：

- [x] F1 **传输完成自动刷新（事件驱动）**：TransferEvent 新增
      `TaskFinished { serial, direction, succeeded }`，流监视任务落终态时发出；
      FileBrowser 由 observe 改为 subscribe——上传成功且序列号匹配时刷新设备列表，
      下载成功刷新本地列表。删除 schedule_local_reload 定时猜测方案。
- [x] F2 **root(su) 自动回退**：FileManagerService 新增 `run_shell`
      （所有设备端 shell 命令统一入口）：命令失败且 stderr 含 permission denied 时，
      探测一次 `su -c id`（结果按设备缓存于 Arc<Mutex<HashMap>>，克隆共享），
      可用则以 `su -c '<原命令>'` 重试（外层 quote_device_arg 整体引用，内层引号安全）。
      覆盖 list_dir/create_dir/delete/move/stat/du/cat/sha256sum。
      未 root 设备行为不变：探测失败即返回原权限错误（中文提示已更新，
      说明"已 root 会自动尝试 su 提权重试"）。

二次返工真机实测（2026-12-16，172.16.14.9:5555 = Android 11 + Magisk，
即用户报告的失败设备；全程 KI-011 验证纪律，零 panic）：

1. **su 回退**：路径输入跳转 /sdcard/Android/data/com.itc.visitationsystem →
   日志「root(su) 可用性探测：true」→「已通过 root(su) 回退访问设备路径：
   ls -la '/sdcard/Android/data/com.itc.visitationsystem/'」→ 加载成功 3 个条目
   （修复前该目录必然 permission denied）。父目录 /sdcard/Android/data 用普通
   shell 即可列出（10 条目），未触发 su——按需回退，不滥用 root。
2. **上传自动刷新**：上传 refresh_probe 文件夹到 /sdcard → 不做任何手动操作
   等待 8s → 日志「传输任务#1 完成」后 0.3s 内出现「设备目录 /sdcard 加载成功：
   24 个条目」（此前 23），设备列表自动出现新目录，adb shell cat 确认内容一致。
3. **下载自动刷新**：设备端 p.txt 下载到本地 refresh_dl → 无手动操作等待 8s →
   本地列表自动显示 p.txt（1 项，6B，OCR 像素级确认）。
4. 单测 25/25 通过（权限错误分类断言随中文文案更新为 su 提示）。
5. 测试产物已清理（设备 /sdcard/refresh_probe、本地 refresh_probe/refresh_dl）。


原「未实现项」更新：目录上传/下载 ✅（本次返工）、拖放上传 ✅（本次返工，
OS 外部拖入待用户手动确认）。仍未实现：文件复制/移动 UI 入口、本地重命名 UI、
SHA-256 双侧对比 UI、10 万条目压测（留待第九阶段）。

## 已知问题

见 KNOWN_ISSUES.md。无阻塞项。
KI-012（主线程栈溢出）/ KI-013（h_flex 高度塌缩）为第三阶段实测发现并修复的
重要踩坑，规则已固化到 AGENTS.md 第 4 节第 5/6 条。

## 下一步（唯一）

**等待用户确认第三阶段验收，然后进入第四阶段：Logcat 日志查看器。**
第四阶段首要任务：LogEntry 解析（threadtime 格式）→ 有界环形缓存 →
流式消费任务（复用 spawn_streaming，架构见 ARCHITECTURE.md 3.4）→
过滤引擎 → 虚拟列表 UI。严格遵守 AGENTS.md 3.2（真实流式、数据到达驱动、禁止定时轮询）。
