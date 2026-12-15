# ADB Desk 开发进度

> 每完成一个任务必须及时更新本文件。这是更换 AI 窗口后的首要交接依据。

## 当前状态

- **当前阶段：第三阶段（文件管理器）—— 开发与真机实测完成，待用户验收**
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

未实现项（明确标注范围外，未冒充已实现）：

- 目录上传/下载（递归 push/pull）——UI 对目录给出"暂不支持目录上传/下载"提示
- 拖放上传——代码已接 ExternalPaths on_drop，但桌面拖拽无法自动化验证，待用户手动确认
- 文件复制/移动 UI 入口——服务层 move_path 已就绪，界面按钮未加
- 本地文件重命名 UI——服务层 rename_local 已就绪，界面按钮未加
- 本地 vs 设备 SHA-256 对比——两侧可分别计算，对比 UI 未做
- 10 万文件条目列表压测——虚拟列表架构已就绪（只渲染可视行），大规模压测留待第九阶段

## 已知问题

见 KNOWN_ISSUES.md。无阻塞项。
KI-012（主线程栈溢出）/ KI-013（h_flex 高度塌缩）为第三阶段实测发现并修复的
重要踩坑，规则已固化到 AGENTS.md 第 4 节第 5/6 条。

## 下一步（唯一）

**等待用户确认第三阶段验收，然后进入第四阶段：Logcat 日志查看器。**
第四阶段首要任务：LogEntry 解析（threadtime 格式）→ 有界环形缓存 →
流式消费任务（复用 spawn_streaming，架构见 ARCHITECTURE.md 3.4）→
过滤引擎 → 虚拟列表 UI。严格遵守 AGENTS.md 3.2（真实流式、数据到达驱动、禁止定时轮询）。
