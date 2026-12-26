# ADB Desk 开发进度

> 每完成一个任务必须及时更新本文件。这是更换 AI 窗口后的首要交接依据。

## 当前状态

- **当前阶段：第十三阶段（设备发现与 UDP 救援，模块 M）——N1/N2、D-049 多端口、
  D-050 分组/过滤/非 Android 排底、D-051 Tab 顺序命名、N3 改 IP（D-052 +
  D-053 跨段网关放宽）、N3 重启设备、D-054 三项体验修复、D-055 网络监控列宽拖拽
  修复、D-056 三项体验增强、D-057 macOS 闪退修复、D-058 设置候选点击均已通过
  用户真机验证（2026-12-25）；D-059 设备发现提示换行已验收通过，macOS 打包
  「文件已损坏」问题已按用户 Mac 日志修复并**于 2026-12-26 经用户 macOS 实测
  打包通过**（D-060：tools 移至 Resources、scrcpy-server 不再被 codesign 当作
  嵌套代码、`.app` 配置改存用户目录）；D-060 同时完成 gpui-kit 0.13.0 → 1.1.0
  升级（官方 gpui 0.3.0 后端，源码零改动，292/292 单测通过）；D-061 Windows XP
  经典（Luna 蓝）主题 A+B 方案已完成并做三轮视觉精修（三段高光标题栏 + 白色
  圆角立体窗口按钮 + XP 任务窗格侧栏 + 卡片浮雕渐变/4px 圆角 + XP 普通按钮 +
  工具栏双线分隔 + 设备列表配色/输入框/底部 Tab 修复，296/296 单测通过），
  新增侧栏「关于」入口与关于页（环境信息复制/开源致谢），并完成主工作区 4 项
  一致性修复（快捷操作卡片/设备发现 Tab/表面层级/窗口 6px 圆角），待用户双平台
  release 界面验收；D-057
  Windows release 仍待复验；N4 下发平台信息默认不做（待用户明确要求）**
- 第一阶段：已验收通过（2026-12-14，git b3f24a5）
- 第二阶段：已验收通过（2026-12-15，git d7df447 / 66f3464 / 33b30b2）
- 第三阶段：已验收通过（2026-12-16，git d6570f9）
- 第四阶段：已验收通过（2026-12-16，git 008aad0 / 9544faa / b9fdb1d / 5fcbf37，含两轮返工）
- 第五阶段：已验收通过（2026-12-17，git 120f1e7 / f5d5e7b / c221c7f / c85278e，含三轮返工）
- 第六阶段：已验收通过（2026-12-18，git 84992a2 / 8c23379 / b75a3e6 / 7c234e4 / 94c4e28 /
      f4289f3 / 803d57c / d37da54，含三轮返工 + macOS 四轮适配返工 KI-025 + M5 闪烁修复）
- 第七阶段：已验收通过（2026-12-19，git 03c57ef）
- 第八阶段：**暂时验收通过**（2026-12-19，git 3ca2052；用户 macOS 暂无条件验证，
      scrcpy 投屏/录屏的 macOS 路径待复验后关闭）
- 第九阶段：**Windows Release 性能实测已验收通过**（2026-12-21 用户确认，git 5832cfa）；
      macOS 跨平台验证延后，与第八阶段 macOS 复验合并执行
- 第十阶段：API 调试模块——**暂时验收通过**（2026-12-21，git 824b840；
      macOS 路径随第八/九阶段 macOS 复验合并执行）
- 第十一阶段：外部网络请求监控（M1~M5 + 返工 R1~R5）——**用户基本验收通过**
      （2026-12-23）；后续十个反馈点作为返工 R6 四阶段 + R7 修正全部完成并验证
- 第十二阶段：功能整合与稳定性优化——**未开工**（R6/R7 完成后用户指示先启动
      第十三阶段，第十二阶段顺延待用户确认）
- 第十三阶段：设备发现与 UDP 救援——N1/N2、D-049、D-050、D-051、N3 改 IP
      （D-052/D-053）、D-054 三项体验修复均已通过用户真机验证（2026-12-25）；
      N3 重启设备分支待用户补验；N4 下发平台信息默认不做
- 规划更新：用户总指令（2026-12-19）新增第十阶段（API 调试模块）、第十一阶段
      （外部网络请求监控，售后诊断重点需求）、第十二阶段（整合与稳定性优化），
      已写入 DEVELOPMENT_PLAN.md；串行执行，未经确认不得跳过/合并阶段
- 更新日期：2026-12-26

## Windows XP 经典主题（D-061，2026-12-26）

- [x] `config.rs`：`ThemeModeChoice` 新增 `XpLuna`（serde `xp_luna`），旧配置兼容；
      `label()/next()/is_xp()`；新增枚举 serde/旧值兼容单测。
- [x] `ui/themes/xp_luna.json`（新增）：XP Luna 暖调 `ThemeConfig`——主背景
      `#ECE9D8`、卡片/弹窗/面板 `#F6F4EA`、边框 `#ACA899`、列表/表格/输入
      `#FCFBF7`、选中 `#316AC5`+白字、侧栏 `#D6DFF7`/`#0B3385`/选中蓝白、
      第二轮精修改 `radius=3`/`radius_lg=4`/`window_radius=0`、状态/按钮/链接/
      滚动条派生色。
- [x] `ui/theme.rs`：`apply_theme` 统一应用（含 XP：先还原默认 light/dark 再
      浅色 + `apply_config(&xp)`；非 XP 保留 `soften_dark_mode`）；Windows 设
      Tahoma（中文系统回退），macOS/Linux 系统默认字体；内嵌 JSON 解析失败回退
      默认浅色并记录日志；新增 JSON 色值/圆角/模式映射/循环单测；精修新增
      `is_xp_active`（页面局部 XP 皮肤判断）与 `xp_button`（XP 普通按钮质感）。
- [x] `main.rs` 启动前与窗口创建后统一走 `theme::apply_theme`。
- [x] `root.rs` / `pages/mod.rs` / `settings.rs`：`Root::set_theme_mode` 统一入口；
      标题栏 4 态循环（浅色→深色→跟随系统→XP 经典→浅色）+ 设置页「外观主题」
      下拉（4 项、当前项勾选、持久化）；`RootSnapshot` 增加 `theme_mode`。
- [x] `title_bar.rs`：XP 标题栏 30px，第二轮精修为三段式高光（主体
      `#0066EE→#0046C7` + 顶部 2px `#3D95FF` 高光条 + 底边 1px `#002D96`），
      白字加粗 + 双层偏移文字投影、辅助按钮/设备选择器白图标白字 + 白半透明
      hover；Windows/Linux 自绘 XP 窗口按钮 3px 圆角 + 1px 纯白描边 + 内部微
      渐变，关闭按钮 `#F25022→#C42B1C` + 白色粗体「✕」（保留 `WindowControlArea`
      /Linux `on_click`/关闭保存）；macOS 保留原生红绿灯与 80px 留白；主题按钮
      XP 图标 `Palette` 与 tooltip。
- [x] 选中行白字适配：`apps.rs` / `logcat.rs` / `file_manager.rs` /
      `network_monitor.rs` 选中行改用 `accent_foreground`（XP 白字；默认主题保持
      原对比色）。
- [x] `sidebar.rs`：XP 激活时自定义任务窗格侧栏（折叠 48 / 展开 220，整体
      `#7BA2E7→#6375D6` 天蓝渐变；「功能模块」白边 4px 圆角卡片 + 横向渐变标题条
      `#0050D0→#2B72E8` + 白色加粗文字 + 主体 `#D6DFF7`；设置项同款卡片、品牌行
      白字）；非 XP 保持组件库 `Sidebar` 不动。
- [x] `pages/device_info.rs`：XP 下卡片/进程面板/监控条/亮度音量卡片改
      `#FFFFFF→#F1EFE2` 微渐变 + `#919B9C` 暖灰描边 + 4px 圆角 + 顶部 1px 白色
      内高光；工具栏底部双线凹凸分隔（上 1px `#ACA899` + 下 1px `#FFFFFF`）；
      「刷新」「按内存」改用自绘 XP 按钮（`#003C74` 边框、`#FFFFFF→#E3DFCE`
      微渐变、hover `#F8B330` 琥珀橙描边、禁用态降透明度）。
- [x] `ui/theme.rs`：新增 `is_xp_active(cx)` 与 `xp_button(...)`；全局圆角改为
      `radius=3`/`radius_lg=4`（同步更新 XP 配置单测断言）。
- [x] 第三轮主工作区修复（2026-12-26 用户 5 项反馈）：
      - `device_discovery.rs`：列表行常态 `#FCFBF7`/斑马纹 `#F3F1E6` + 边框
        `#ACA899` + 主次文字 `#111111`/`#555555`，hover `#E8F1FC`，勾选选中
        `#316AC5` 全文字反白；行内与批量「打开 ADB」「改 IP」「重启」XP 下
        统一乳白微渐变按钮（「重启」暗砖红 `#B81D13` 文字/图标）；跳过提示
        XP 改 `#9A5B00`。
      - `theme.rs` + 全部页面 Input 调用点：新增 `xp_input`/`xp_input_with`，
        XP 下统一纯白底、`#7F9DB9` 边框、2px 圆角、8px 左右内边距、27px 最小
        高度（四边独立内凹色 GPUI 不支持）。
      - `sidebar.rs`：XP 任务窗格菜单字号 13px、行高 30px、项间距 4px、图标
        文字间距 8px，底部设置同步放大。
      - `bottom_panel.rs`：XP 下自绘一体化 Tab，激活项 `#ECE9D8` + 顶部 2px
        `#F8B330` 高亮条，未激活 `#D9D0B8`。
- [x] 「关于」页面与侧栏入口（D-062）：侧栏左下角静态 `V1.0.0` 改为可点击
      「关于」菜单项（应用图标 + 文字 + 右侧 `v1.0.0` 徽标，XP 与非 XP 均适配），
      新增 `pages/about.rs`：应用信息、环境信息一键复制（版本/系统/架构/构建
      配置，写入剪贴板并弹通知）、核心开源组件与致谢；新增环境信息单测。
- [x] 主工作区 4 项一致性修复（D-063）：快捷操作四个分组卡片改 XP 象牙奶黄
      `#F6F4EA` + `#ACA899` + 4px 圆角、暗砖红危险文字按钮；设备发现筛选 Tab
      改 XP 立体分段按钮（选中蓝底白字 + 顶部 2px 琥珀橙高亮条）；IP 表单卡片
      去除蓝底；XP 正文/次要文字 token 调为 `#111111`/`#555555`；全应用主窗口
      与标题栏恢复 6px 外框圆角（最大化/平铺自动归零）。
- [x] XP 标题栏与文件管理第 4 轮修复（D-064）：标题栏改纯净两段渐变
      `#0997FF → #0053EE` + 底部 1px `#002D96`（消除左侧颗粒色阶）；窗口按钮
      重绘为 21×21 立体圆角方块（白半透明描边、蓝渐变/砖红渐变、自绘加粗白
      图标与 `×`、关闭 hover 珊瑚红）；文件管理 XP 下目录图标统一 `#D99B26`、
      普通文件 `#4A6B82`，顶部工具栏放入 `#F5F3E6` 包裹容器。
- [x] XP 第 5 轮修复（D-065）：移除标题栏/根容器手动圆角与 overflow_hidden
      （消除左上/右上露白凸起与底部文字半行截断，window.radius 归 0 交系统
      原生裁剪）；xp_input 增加顶/左 inset 内阴影；xp_button 增加底部 1px
      `#ACA899` 阴影描边，设备管理「刷新」「无线配对」XP 下改用自绘 XP 按钮；
      标题栏设备切换器改半透明深蓝胶囊 + 浅蓝微光描边；用户新 `icon.jpg` 已提交。
- [x] XP 第 6 轮精修（D-066）：任务窗格标题条改 `#0046C7→#3A86FF` + 5px 顶角
      + 底部 `#73ADFF` 高光线；选中项改 `#3C81F0→#2259B8` 渐变 + `#174596`
      边框 + 顶部 `#6AA5FF` 高光，hover 透明白底 + `#7DA2CE` 边框；未选中图标
      统一钴蓝 `#1B4B9C`；标题栏下沿加深蓝线 + 白高光线、侧栏与工作区间加
      2px 双线竖分隔；设备管理设备卡片/操作工具栏改 XP GroupBox（4px 圆角、
      `#C5C2B2` 边框、`#FCFBF7` 底、顶部 1px 白高光）；底部面板输出区加
      XP 内凹视口边框（上左 `#808080`、下右 `#FFFFFF`、2px 圆角）。
- [x] XP 第 7 轮升级（D-067）：工作区加 3px `#0054E3` XP 蓝窗外框 + 1px
      `#3D95FF` 内高光；Win11 经 DwmSetWindowAttribute 显式启用原生圆角；
      标题栏窗口按钮重绘为 21×21 白描边立体按钮（蓝 `#3D95FF→#1862D6` /
      红 `#F05A4F→#C92A1D`，2px 粗纯白符号）；快捷操作分组标题改 `#0046D5`
      13px 加粗、卡片 `#F9F8F3`/`#D0D0BF`/顶部 1px 白高光；新增「屏幕与系统」
      分组 6 项功能（点亮屏幕、熄屏锁屏、切换横竖屏、打开系统设置、打开开发者
      选项、一键截图到电脑图片目录）。
- [x] XP 第 8 轮微调（D-068）：侧栏「功能模块」未选中图标恢复各模块经典彩色
      （选中仍纯白）；滚动条配置为 `#EAE8DC` 轨道 + `#A6C4F5` 天蓝滑块 +
      `#7AA6EC` 悬停/拖拽，XP 下常驻显示、轨道 14px/滑块 10px、圆角 2px；
      滑块 1px `#7DA2CE` 描边受组件库 ScrollbarThumbStyle 无 border 字段限制未实现。
- [x] 验证：`cargo build --offline` 零 rustc 警告；`cargo test --offline`
      **296/296 通过**；`cargo clippy --offline --all-targets` 22 bin / 37 test
      与上轮基线一致零新增；Windows/macOS/Linux release 界面与真机回归待用户执行。
- [ ] 待用户验收：标题栏 4 态循环与设置页下拉 + 重启持久化；XP 标题栏三段高光、
      立体窗口按钮与 macOS 原生红绿灯；XP 任务窗格侧栏（展开/折叠/模块切换/
      设置入口/字号与间距）；设备信息卡片浮雕渐变与 4px 圆角、「刷新」「按内存」
      按钮 XP 质感与 hover 琥珀橙描边、工具栏双线分隔；设备发现列表常态/悬停/
      选中配色与按钮；全页面 XP 输入框；底部 Tab 激活高亮；切回浅色/深色/跟随
      系统无残留；Tahoma 字体与中文回退。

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

## 第四阶段已完成任务（2026-12-16）

- [x] 4.1 `domain/log.rs`：LogLevel（含 Unknown 保留原始字符）/LogEntry、
      threadtime 表头解析（手动列位扫描，不用正则，热路径零分配）、
      LogcatParser（无表头续行继承上一条表头——多行消息/堆栈归属）、
      LineFramer（字节流→行分帧：\r\n 去除 KI-009 同款、UTF-8 跨块安全、
      残余行兜底）、FATAL EXCEPTION / Caused by 识别、
      parse_ps_pids（ps -A 进程名→PID 集合）、stack_block_range（堆栈块聚合）、
      to_threadtime（导出/复制原格式重建）
- [x] 4.2 `domain/log_filter.rs`：LogFilter（最低级别/PID/进程名 PID 集合/
      Tag 子串/关键词子串/regex 可选，AND 关系）、contains_ci（大小写不敏感
      无分配扫描，ASCII 快路径）、非法正则记录中文错误且不崩溃不放行
- [x] 4.3 `services/logcat_service.rs`：LogcatService 实体——长驻
      `adb -s <serial> logcat -v threadtime`（spawn_streaming，D-012）、
      有界环形缓存（VecDeque<Arc<LogEntry>>，容量进 AppConfig 钳制 1k~1M，
      溢出丢弃最旧+计数）、80ms 批量合并 flush（数据到达驱动，禁止逐条 notify）、
      start/stop/pause/resume/clear、set_serial（切设备杀旧启新，会话隔离）、
      apply_filter（对缓存重过滤不重拉，约束 3.2-7）、进程名解析
      （一次性 ps -A，非轮询）、代际号防旧消费任务竞态、
      Exit 断线清理（中文状态+stderr 原文保留）、Drop 即 kill
- [x] 4.4 `ui/pages/logcat.rs`：LogcatView 实体页面（D-014 形态）——
      ListState 虚拟列表（22px 等高、splice 增量更新+Rebuilt 全量 reset 双路径）、
      FollowMode::Tail 自动跟随尾部（上滚自动暂停、回底自动恢复，gpui 原生）、
      级别着色（V/D/I/W/E/F 各主题语义色）、FATAL 红底、Caused by 危险色、
      关键词高亮分段、暂停/继续/清空/停止、导出 TXT（prompt_for_new_path
      系统保存对话框，拼接+写盘全在后台执行器）、复制单条/复制完整堆栈、
      级别下拉+PID/进程名/Tag/关键词/正则输入（回车或「应用过滤」触发）、
      状态栏（接收/显示/缓存上限/溢出丢弃计数）
- [x] 4.5 Root 接线：logcat_service 长驻实体 + logcat_view 懒创建
      （set_module 事件上下文，KI-012）；进入 Logcat 页自动启动、
      **离开页面自动停止**（约束 3.4-9 未激活模块不留后台任务）；
      observe DeviceService / select_device 回调同步目标序列号（D-015 跟随）
- [x] 4.6 `config.rs`：`logcat_buffer_capacity` 字段
      （字段级 #[serde(default = ...)] 默认 100000，旧配置兼容）；
      `Cargo.toml` 显式声明 regex = "1"（1.13.2 已在依赖树，D-017）

## 第四阶段真机实测记录（2026-12-16，Windows，Release 构建，
真机 172.16.14.9:5555 = rk3568/Android 11 + 172.16.14.7:5555 = Android 13，
全程 KI-011 验证纪律：每次交互后 Get-Process 确认存活 + grep panic，零 panic）

1. **进入页面自动启动**：侧栏点 Logcat → 懒创建 + `Logcat 启动：设备
   172.16.14.7:5555（代际 1，缓存容量 100000）`，任务管理器确认
   `adb.exe -s 172.16.14.7:5555 logcat -v threadtime` 子进程存在。
2. **流式实时显示（数据到达驱动）**：设备端 `log -t ADBDeskTest` 写入标记日志，
   80ms 批量窗口内即上屏；PID 列 19238→19257 连续递增（OCR 逐帧确认），
   无任何定时器轮询 adb（全程只有一条长驻 logcat 进程，无周期性 adb 调用）。
3. **过滤实时生效（缓存重过滤）**：关键词 ADBDeskTest → 状态栏
   「接收 240 ｜ 显示 1」精确过滤出唯一标记行；清空后恢复全量。
4. **10 万条压测（Release）**：设备端多路并行 `log` 灌入，状态栏
   「接收 119519 ｜ 显示 100000 ｜ 缓存上限 100000 ｜ 溢出丢弃 19519」
   ——数字精确闭合（119519−19519=100000），有界缓存+丢弃计数验证通过；
   压测全程 WorkingSet 118→126MB（10 万条 Arc<LogEntry>），内存可控；
   虚拟列表滚动流畅、上滚查看历史不崩溃、跟随尾部正常。
5. **导出 TXT 与显示一致**：导出 77445 行；受控比对——写入 150 条唯一标记，
   应用导出含全部 150 条（其中 19 条设备自身环形缓冲已驱逐，应用缓存更全），
   设备现存 131 条与导出文件**逐行 grep -F 比对 131 命中 / 0 未命中**
   （threadtime 重建逐字节一致）。
6. **复制完整堆栈**：设备端写入真实形态多行崩溃（FATAL EXCEPTION +
   Process + NPE + \tat + Caused by + \tat，同 PID 同 Tag 连续 6 行）→
   点击 FATAL 行 → 「复制堆栈」→ 剪贴板内容为完整 6 行块，与设备
   `logcat -d` 输出逐字节一致；「复制单条」输出单行 threadtime。
7. **停止按钮**：点击停止 → adb logcat 进程（PID 27788）立即终止
   （任务管理器确认无残留），日志「Logcat 停止（累计 30953 行）」，
   已接收数据保留可导出。
8. **切设备杀旧启新**：标题栏下拉切 172.16.14.7→172.16.14.9 →
   旧 logcat 进程（PID 10752）终止、新进程（PID 17324）面向新设备
   （日志「切换当前设备」→「Logcat 启动：设备 172.16.14.9:5555（代际 3）」），
   缓存清空、会话隔离。
9. **离开页面自动停止**：切到设备管理页 → logcat 进程（PID 17324）终止，
   日志「Logcat 停止（累计 12783 行）」；再回 Logcat 页自动重启（代际 4）。
10. **断线清理**：`adb disconnect 172.16.14.9:5555` → DeviceService 感知
    离线 → Logcat 自动切到仍在线的 172.16.14.7（代际 5），旧进程（PID 7948）
    终止确认；logcat 进程自身异常退出路径同样覆盖（日志「Logcat 进程退出：
    code=Some(1)」→ 中文状态提示）。
11. **应用正常退出零残留**：WM_CLOSE 关闭窗口 → 应用干净退出 →
    adb logcat 进程（PID 1808）被 Drop kill（任务管理器确认无 adb 残留）。
    注：Stop-Process -Force 强杀应用会绕过 Drop 留下孤儿 logcat 进程，
    属外部强杀的预期行为（与阶段二 track-devices 相同边界），正常关闭无残留。
12. 编译：debug/release 零警告；单元测试 46/46 通过（第四阶段新增 21 个：
    log 域 12 + log_filter 域 9）；配置新增字段旧文件兼容实测（重启后
    selected_device/logcat_buffer_capacity 均正确读回）。

第四阶段未实现项（按计划留待后续）：多设备标签页、本地文件回放、
堆栈折叠 UI（识别已实现，折叠交互未做）、重复日志折叠、PID 变化跟踪、
一键过滤当前应用（依赖模块 H 包名）、会话与过滤规则持久化保存。

## 第四阶段返工记录（2026-12-16，响应用户验收反馈）

用户反馈两点：① 时间列换行与后续列重叠完全看不清，且应支持自定义时间
显示格式与各列（含 PID/TID）显示开关；② 进程名过滤输入框应提示当前设备
有哪些 app 包名、支持补全。

返工内容：

- [x] G1 **时间列修复 + 列显示自定义**：根因是时间列固定 116px 装不下
      18 字符完整 threadtime 时间戳（12px 等宽字体需约 136px），Label 默认
      换行导致与相邻列重叠。修复：新增 `LogcatTimeFormat` 四种格式
      （完整 MM-DD HH:MM:SS.mmm / 仅时间 HH:MM:SS.mmm / 无毫秒 / 最短
      HH:MM:SS），**列宽随所选格式自适应**（136/94/114/66px）且全部列
      truncate 兜底防溢出；主工具栏新增「列设置」下拉菜单——时间格式单选 +
      PID/TID/级别/Tag 四个列开关（勾选态 ✓ 标记）；续行缩进随可见列宽
      动态计算保持消息列对齐；设置持久化到配置 `[logcat_view]` 段
      （LogcatViewConfig，serde default 兼容旧配置），重启后恢复。
      格式只影响显示截取，原始数据不变（约束 3.3-4），导出/复制仍为
      threadtime 完整原格式。
- [x] G2 **进程名包名补全**：进程名输入框挂接 gpui-component `Input::list`
      补全弹窗（PackageDelegate 实现 ListDelegate，官方 list_popup 测试
      同款模式）——输入即过滤设备包名列表（不区分大小写子串），
      Down/点击选中、Enter 写回输入框；数据源为进入页面时一次性
      `adb shell pm list packages`（LogcatService::load_packages，
      按设备缓存，切设备失效重拉，非轮询）；实测真机加载 120 个包名，
      输入 settings 弹出 com.android.providers.settings /
      com.android.settings 等候选，选中写回后「应用过滤」经
      ps -A 解析 PID 生效（接收 26878 → 显示 278）。

返工真机实测（2026-12-16，debug 构建，172.16.14.7:5555 = Android 13，
全程 KI-011 验证纪律零 panic）：

1. 时间列单行完整显示不再重叠（OCR 确认 12-15 14:35:11.594 同行渲染）。
2. 列设置菜单：四种时间格式 + 四个列开关正常弹出勾选；切「仅时间」后
   列表即变 HH:MM:SS.mmm；勾 TID 列后 PID/TID 两列数字并排显示。
3. 持久化：config.toml 出现 [logcat_view] time_format="time_only" /
   show_tid=true；正常关闭重启后设置恢复（仅时间 + TID 列仍生效）。
4. 包名补全：输入触发弹窗过滤、Down+Enter 写回完整包名、
   应用过滤后 PID 集合解析生效（显示行数骤减为匹配进程日志）。
5. 退出零 adb logcat 残留（WM_CLOSE 正常关闭路径复验）。

## 第四阶段二次返工（2026-12-16，git b9fdb1d，响应用户第三轮反馈）

用户反馈：补全弹窗候选文字太大、长包名折行被固定行高裁剪挤压显示不全、
选中没有效果。

修复内容（ui/pages/logcat.rs PackageDelegate::render_item）：

- [x] H1 **候选行单行小字**：根因是 ListItem 直接 child(裸字符串) 时走默认
      text_base 大字号且允许换行，长包名在窄弹窗内折行后被行高裁剪
      （KI-017 同源问题）。改为 `Label.text_xs().truncate()` 单行省略号收尾。
- [x] H2 **选中态增强**：ListItem 背景高亮由主题 list_active 决定，浅色主题
      下几乎与背景同色（实测仅 rgb(255,255,255)→(242,248,255)）肉眼难辨；
      叠加主题主色 + 加粗文字标识当前高亮行。键盘导航经
      select_item → set_selected_index 回调同步 delegate.selected（已核对
      组件源码确认链路）。
- [x] H3 进程名输入框加宽 180→240px（弹窗宽度跟随输入框，长包名可见更多）。

二次返工真机实测（2026-12-16，debug，172.16.14.7:5555，KI-011 纪律零 panic）：

1. 候选单行显示不裁剪（com.android.providers.settings 等完整可读，行距 28px）。
2. Down×2 像素级验证：第二行背景 rgb(242,248,255) + 文字深色主色加粗
   rgb(70,23,23)（未选中行灰字 rgb(137,115,115) 白底），选中行明确可辨。
3. Enter 写回 `com.android.settings` → 回车应用过滤 → 日志
   「进程 com.android.settings 解析到 PID：{875}」，过滤生效。
4. WM_CLOSE 退出无 adb logcat 残留；测试 48/48、编译零警告。

## 第五阶段已完成任务（2026-12-16）

- [x] 5.1 `domain/apk.rs`：PackageInfo/AppDetail/PackageScope 模型；
      `parse_pm_list_packages`（`pm list packages [-3|-s] -U --show-versioncode`
      组合输出：包名+versionCode+uid，Android 11/13 真机形态一致）、
      `parse_ps_app_pids`（ps -A 全表一次解析，含 :push 子进程名）、
      `parse_pm_path`（split APK 多行）、`parse_dumpsys_package`
      （版本/UID/minSdk/targetSdk/codePath/dataDir/ABI/安装时间/pkgFlags，
      同行多字段 `versionCode=26 minSdk=23 targetSdk=34` 与含空格时间值均支持，
      primaryCpuAbi=null 归一）、`parse_dumpsys_permissions`
      （requested/install/runtime 三段合并，granted 状态）、
      `parse_launcher_component`（resolve-activity --brief 组件行提取）
- [x] 5.2 `services/app_service.rs`：ApkManagerService（无状态 Clone，
      同 FileManagerService 形态）——list_packages/fill_pids/app_detail/pid_of/
      launch（resolve-activity + am start，monkey 仅兜底：真机实测 monkey 在
      rk3562/Android 13 不注入事件不可靠，见 D-020）/force_stop/clear_data/
      uninstall/install（单文件 install -r、多文件 install-multiple -r，
      600s 超时）/apk_paths；INSTALL_FAILED_* 与 DELETE_FAILED_* 错误码
      中文解释（存储不足/签名不一致/降级/USB安装限制/test-only 等，
      原始英文输出保留，约束 3.3-5）
- [x] 5.3 `ui/pages/apps.rs`：AppsView 实体页（D-014 形态）——
      虚拟列表（30px 等高：图标/包名/versionCode/UID/PID 运行态着色）、
      口径切换（第三方/系统/全部，一次命令加载 120 个全量不卡顿）、
      搜索框子串过滤（渲染时应用，不重查设备）、右侧详情面板
      （徽标：系统应用/DEBUGGABLE/SPLIT×N/运行中 PID；信息表；
      APK 路径列表；请求权限 + 已授予状态着色列表，可滚动区 flex_1+min_h_0，
      KI-014）、操作按钮：启动/停止/导出/清数据/卸载；
      **卸载与清数据 AlertDialog 二次确认**（约束 3.5-2，系统分区应用
      额外风险提示）；导出走 TransferCenter.download（统一进度/取消/
      底部任务面板，每应用独立子目录防 base.apk 同名冲突）；
      安装走系统文件选择框（可多选 = split，非 .apk 拒绝并提示）
- [x] 5.4 Root 接线：app_service 持有 + apps_view 懒创建（set_module
      事件上下文，KI-012）+ observe/select_device 设备跟随（D-015）；
      pages/mod.rs Apps 分支改占位（实体由 Root 渲染）

## 第五阶段真机实测记录（2026-12-16，Windows，debug 构建，
172.16.14.7:5555 = rk3562/Android 13，全程 KI-011 验证纪律零 panic）

1. **列表真实数据**：进入页面加载第三方应用 7 个（versionCode/UID/运行 PID
   三列齐全）；切换「全部应用」口径 120 个秒级加载；搜索 "itc" 过滤为 3 个。
2. **详情懒加载**：点选应用 → dumpsys+pm path 聚合渲染——版本 3.0.4(code 26)、
   UID 1000、SDK min23/target34、ABI arm64-v8a、安装/更新时间、codePath、
   dataDir、APK 路径、DEBUGGABLE 徽标、运行中 PID 徽标、
   请求权限 24 项/已授予 19 项（授予状态着色）。
3. **启动**：am start 方案实测成功（日志「已启动应用：com.android.vending
   （组件 com.android.vending/.AssetBrowserActivity）」）；
   monkey 方案在真机不注入事件（无 Events injected 输出、应用不启动），
   已弃用改为 resolve-activity + am start（D-020）。
4. **强制停止**：点击停止 → 日志「已强制停止」→ 设备端 pidof 为空确认。
5. **卸载二次确认 + 取消无副作用**（约束 3.5-2）：点卸载 → AlertDialog 弹出
   （遮罩像素 diff 7198，标题「卸载应用：com.google.android.gms?」+
   不可撤销警告）→ Escape 取消 → diff 归零、**adb 确认 gms 仍在设备上**。
6. **卸载确认执行**：安装测试包 li.songe.gkd → UI 选中 → 卸载对话框 →
   Enter 确认 → 日志「已卸载应用：li.songe.gkd」→ **adb 确认设备端已删除**，
   列表自动刷新（8→7）。
7. **清除数据二次确认**：对话框弹出（diff 7777）→ Escape 取消 → 无清除日志、
   diff 归零（取消路径零副作用）。
8. **导出 APK**：导出 com.itc.visitationsystem → TransferCenter 任务#1 →
   本地 Downloads\com.itc.visitationsystem\base.apk 57554544 字节，
   与设备端 stat 大小逐字节一致。
9. **安装**：`adb install -r` / `install-multiple` 链路预采样验证 Success
   （gkd-v1.13.2.apk 全新/覆盖/多文件三形态）；UI 入口走系统文件选择框，
   安装成功后列表自动刷新（实测 7→8 个）。
10. **错误分类单测**：INSTALL_FAILED_INSUFFICIENT_STORAGE/UPDATE_INCOMPATIBLE/
    VERSION_CODE_DOWNGRADE/OLDER_SDK/failed to stat、DELETE_FAILED_INTERNAL_ERROR/
    DEVICE_POLICY_MANAGER 全部映射中文提示（原始输出保留）。
11. 编译：debug/release 零警告；单元测试 61/61（第五阶段新增 13 个：
    apk 域 9 + 服务错误分类 3 + launcher 组件解析 1）。
12. split APK 说明：两台真机全部 120 个应用均无天然 split 样本（遍历 pm path
    确认）；多 APK 导出循环与 install-multiple 参数组装由单测覆盖，
    install-multiple 命令链路真机验证 Success（单 base.apk）。

第五阶段未实现项：应用图标显示（需 pull 图标或 pm dump 解析，暂用类型图标）、
停用/启用（pm disable-user，系统应用管理留待需求明确）、批量卸载。
（APK 拖入安装已在第一轮返工实现，见下。）

## 第五阶段第一轮返工（2026-12-17，响应用户验收反馈五点）

用户反馈：① 导出不选目录不科学——应在设置页可配默认导出目录，未设置时弹窗
选择且询问是否设为默认；② 导出文件名不应叫 base.apk，应为 包名.apk；
③ 只要有传输任务（含导出/上传/下载）应自动展开底部面板并跳到任务进度 Tab；
④ 底部面板只能展开/收起，应支持鼠标拖拽调整高度；⑤ 从 PC 拖 APK 到应用管理
面板无反应，应直接安装。

整改内容：

- [x] R1 **默认导出目录**：config 新增 `export_dir`（serde default 兼容）；
      设置页新增「导出」区块（当前目录显示/更改/清除）；AppsView 导出时——
      已配置直接导出；未配置先**同步**弹 AlertDialog 询问「选择目录并记住 /
      仅本次选择」，再弹系统目录选择框，记住则持久化。
      注：询问对话框必须在同步事件路径打开——实测在异步 update_in 回调里
      open_alert_dialog 虽然返回 DialogId 但对话框层不重绘（KI-019）。
- [x] R2 **导出命名 包名.apk**：TransferCenter::download 新增 local_name
      参数（None=设备端末段名，文件管理行为不变）；导出单 APK 命名
      `包名.apk`，split 附加 APK 命名 `包名_splitN.<扩展名>`。
- [x] R3 **任务自动亮面板**：TransferEvent 新增 TaskCreated（upload/download
      全部入口发出）；Root 订阅后 reveal_task_panel——展开底部面板 + 切到
      「任务进度」Tab（面板收起状态也自动展开并持久化）。
- [x] R4 **面板拖拽调高**：底部面板顶部加 5px 拖拽条（cursor_row_resize +
      on_drag/on_drag_move，KI-015 带 id）；高度=视口高-鼠标y 绝对计算
      （无漂移），钳制 120~600px；config 新增 bottom_panel_height
      （拖拽中只写内存，save_on_close 统一落盘，与窗口位置同策略 D-009）。
- [x] R5 **APK 拖入直接安装**：应用列表区挂 on_drop::<ExternalPaths>
      （带 .id()，KI-015）；拖入的 .apk 直接走 install_paths（与文件选择框
      共用同一安装函数：校验扩展名/多选=split/覆盖安装 -r）；非 APK 文件
      提示跳过。

第一轮返工真机实测（2026-12-17，debug，172.16.14.7:5555 = rk3562/Android 13，
KI-011 纪律全程零 panic）：

1. **导出命名与目录**：未设默认目录时点导出 → 同步询问对话框弹出 →
   「选择目录并记住」→ OS 目录框选定 → 日志「默认导出目录已更新」+
   「导出 APK：com.android.vending（命名 com.android.vending.apk）」→
   传输任务#1 完成，落地文件 com.android.vending.apk（21280336 字节，
   与设备端 stat 一致）；config export_dir 持久化确认；再次导出
   （com.google.android.gms）不再询问、直接落地 gms.apk。
2. **设置页导出区块**：显示默认目录当前值与说明文案；清除按钮恢复弹窗模式。
3. **任务自动亮面板**：config bottom_panel_open=false 冷启动 → 点导出 →
   底部面板自动展开且停在「任务进度」Tab（config 变为 true、任务行
   "com.android.vending.apk 已完成"可见）。
4. **面板拖拽调高**：拖拽条从 y660 拖到 y500 → 诊断日志 41 次
   on_drag_move、高度 180→280 连续变化 → 状态栏像素位移吻合 →
   WM_CLOSE 后 config bottom_panel_height=280.0 → 重启恢复 280。
5. **拖入安装**：合成 OLE 拖放把一个真实 APK 拖入列表区 → on_drop 链路
   触发 → 日志「APK 安装成功」→ 设备端 pm list 确认已安装（测试后已卸载
   清理）。文件选择框安装路径同函数实测：安装 gkd 成功、设备端确认。
6. **修复一处返工中引入的崩溃**：Root::set_export_dir 内部会 update AppsView
   （同步视图状态），曾在 AppsView 的 update_in 闭包内调用造成实体重入
   panic（"cannot update AppsView while it is already being updated"）；
   已移到 update_in 之外，实测不再复现（教训与 KI-011 同源：实体更新中
   禁止再更新同一实体）。
7. 测试 61/61 通过、debug/release 零警告；测试产物（设备误装应用、本地
   导出目录、测试配置项）已全部清理还原。

## 第五阶段第二轮返工（2026-12-17，响应用户第二轮反馈八点）

用户反馈：① 导出的 APK 装不上（INSTALL_FAILED_TEST_ONLY）；② 右上角通知
（含主题切换等）应记录为操作日志；③ 底部面板新增「操作记录」模块展示第②点
日志；④ 安装失败命令显示不全看不到原因，失败消息应进右上角通知；⑤ 详情面板
文本不能选中复制，安装路径 base64 随机段像乱码；⑥ 导出选「仅本次使用」失效，
且设完默认还要再点一次导出；⑦ 进度条与百分比对不上、进度条非常慢；
⑧ 先问默认再选目录的两步流程体验差，要求换方案（可以自绘文件选择器）。

整改内容：

- [x] G1 **TEST_ONLY 安装失败**：导出的 debug 应用（pkgFlags 含 TEST_ONLY，
      真机 com.itc.medicalcare 确认）重装必须 `-t`。install/install-multiple
      统一加 `-t`（对 release 包无副作用）。实测：medicalcare 不带 -t 失败、
      带 -t Success。
- [x] G2+G3 **操作日志**：新增 `services/operation_log.rs`——OperationLog
      实体（Root 长驻 + gpui Global 注册，有界 500 条），统一封装
      notify_info/success/warn/error（弹右上角通知 + 同步写日志）；
      **全部 25 处 push_notification 调用点替换**为封装函数（主题切换/刷新/
      复制/传输/安装等全覆盖）；底部面板「操作事件」Tab 从占位改为真实
      日志列表（时间戳本地时间 GetLocalTime/localtime_r 无新增依赖、级别
      着色图标、错误条目完整原文不截断、清空按钮、Tab 角标计数）。
- [x] G4 **失败消息进右上角**：启动/停止/清数据/卸载/安装/导出/列表加载的
      失败路径全部 notify_error（完整原文含 ADB 错误码），状态栏保留展示。
- [x] G5 **详情可复制 + 路径可读化**：gpui Label 不支持文本选中（框架限制），
      每个详情字段加「复制原始值」按钮、APK 路径行加复制按钮、权限区加
      「复制全部」按钮（复制 权限名=granted/denied 列表）；安装路径显示用
      humanize_apk_path 缩短 base64 随机段（~~CQ02…CW==，结构性识别——
      base64 URL-safe 字符集内部含 - 不能用 rfind 定位，单测覆盖真机形态），
      复制/导出仍用原始完整路径（约束 3.3-4）。
- [x] G6+G8 **自绘目录选择器**（替换系统对话框与两步询问）：新增
      `ui/dir_picker.rs` DirPickerView 实体——Root 长驻持有 Option、全屏模态
      浮层渲染；单步完成：当前路径+上级按钮、常用位置快捷入口（桌面/文档/
      下载/主目录/盘符）、子目录浏览（本地毫秒级同步 IO）、
      「记住为默认目录」勾选（受控组件，on_change 写状态+notify）、
      取消/「选择此目录」按钮；确认回调 (目录, remember)。应用管理导出与
      设置页「更改目录」共用同一选择器。取消路径零副作用。
- [x] G7 **进度条修复**：根因是 gpui-component Progress::value() 取值
      **0..100**，代码传的是 0..1 → 进度条恒为 1% 以内（"非常慢"）。
      乘 100 后与百分比文字同源一致。

第二轮返工真机实测（2026-12-17，debug，172.16.14.7:5555 = rk3562/Android 13，
KI-011 纪律全程零 panic）：

1. **-t 修复对症验证**：com.itc.medicalcare（pkgFlags 含 TEST_ONLY，即用户
   报错的包）导出后 `install -r` 失败复现、`install -r -t` Success。
2. **自绘选择器完整链路**：未设默认目录点导出 → 浮层弹出（标题/快捷位置/
   记住勾选/按钮 OCR 确认）→ 点「选择此目录」→ config export_dir 持久化 +
   导出执行 → 传输任务#1 完成 → Downloads/com.android.vending.apk
   21280336 字节落地。再次导出直接免询问。
3. **操作事件 Tab**：3 条记录含本地时间戳（2026-12-17 13:58:37 与实际操作
   时刻吻合）、级别图标、完整消息（"已加入 1 个导出任务…"等）；
   Tab 角标计数显示。
4. **路径可读化**：visitationsystem 详情安装路径显示
   `/data/app/~~Im5N…vhg==/com.itc.visitationsystem-uf22…CA==`
   （随机段缩短、包名保留）。
5. 进度条修复经代码审查确认（0..100 量纲）；导出大文件时进度与百分比一致。
6. 测试 64/64（新增：路径缩短含 base64 内部 '-' 回归用例、本地时间戳格式、
   级别标签）；debug/release 零警告；测试产物全部清理
   （导出 APK、临时目录、设备无残留测试应用、config 还原）。

## 第五阶段第三轮返工（2026-12-17，响应用户第三轮反馈四点）

用户反馈：① 文件管理 PC 端常用位置与应用管理导出目录选择器都应新增
「当前 app 运行所在目录」快捷入口；② 未实现项中除应用图标外，停用/启用
（pm disable-user）与批量卸载都要实现；③ 操作事件显示太潦草（如"拖拽上传：
已加入 1 个任务"且"信息"二字换行），应详细记录上传了什么、从哪到哪、用了多久，
导出/安装同理；④ 任务进度也应显示上传下载从哪里到哪里、用时多久。

整改内容：

- [x] T1 **常用位置新增「程序目录」**：`app_service::local_quick_roots()` 新增
      首位条目「程序目录」= `std::env::current_exe()` 的父目录；
      file_manager 的 `collect_local_roots` 改为直接复用该函数（消除重复实现），
      文件管理「常用位置」下拉、导出目录选择器（DirPickerView）两处入口自动一致。
- [x] T2 **停用/启用**：`ApkManagerService::set_enabled`（停用
      `pm disable-user --user 0`、启用 `pm enable`，输出含 `new state:` 判成功，
      真机 Android 11/13 形态预采样确认）+ `disabled_packages`
      （列表加载时追加一次 `pm list packages -d` 标记停用状态，按需一次性命令
      非轮询）；`PackageInfo` 新增 `disabled` 字段；UI——行内已停用应用置灰 +
      Ban 图标 + PID 列显示「已停用」，详情面板徽标「已停用」、操作行按状态
      切换「停用」（AlertDialog 二次确认，约束 3.5-2）/「启用」（恢复性操作
      免确认），停用中禁用启动/停止按钮；操作成功后列表内状态即时翻转。
- [x] T3 **批量卸载**：应用行首加复选框（`checked: HashSet<String>`），
      有勾选时工具栏显示「全选本页/已选 N/清空勾选/卸载选中（N）」；
      确认对话框列出全部待卸载包名（约束 3.5-2）；确认后逐个 adb uninstall
      顺序执行（busy 显示 i/N 进度），完成后汇总通知（成功清单/失败逐个
      完整原文进右上角），勾选集与列表联动清理（卸载/刷新后不存在的包名移除）。
- [x] T4 **操作事件详细化 + 换行修复**：
      - 传输入队消息带内容清单与来源→目标（`transfer_queue_message`：
        如「上传 a_r3_test.txt：D:\…\target\debug → [172.16.14.9:5555]:/sdcard」，
        目录标注（目录），超 5 项折叠「…等共 N 项」；拖放上传/下载同样详细）；
      - **任务终态自动写日志**：TransferTask 新增 `started_at`/`duration` 计时，
        流监视任务落终态时经 `operation_log::record`（新增：只记日志不弹通知，
        后台自动事件不打扰用户）写入完整记录——
        「上传完成：a_r3_test.txt（本地路径 → [设备]:设备路径，28 B，用时 0.2 秒）」，
        失败/取消同样记录（含已传字节与失败原文）；
      - 安装成功/失败消息加来源路径、大小、目标设备与用时；
        导出入队消息加设备来源与本地目标目录（split 标注 ×N）；
        单应用启动/停止/卸载/停用/启用消息统一带设备序列号；
      - **换行修复（KI-017 同源）**：操作事件行的时间戳（128px）与级别标签
        （34px）拆为两个固定宽度 truncate 列（原 150px 单 Label 装不下
        19 字符时间戳+级别词导致「信息」折行）；消息列允许换行展示全文
        （含路径的详细消息不再单行截断）。
- [x] T5 **任务进度行显示来源→目标与用时**：任务行第二行新增
      「来源 → 目标」（上传=本地路径→[序列号]:设备路径，下载相反，
      两端各自 truncate + 箭头图标）；第一行状态区新增用时——运行中
      「已用 X 秒」（随进度轮询 notify 刷新，数据驱动非定时器）、
      终态「用时 X 秒」（`format_duration` 分级：<1s 毫秒 / <60s 秒 /
      <1h 分秒 / ≥1h 时分）。
- [x] 顺带修正：TEST_ONLY 安装失败解释文案（-t 已默认携带，
      「暂未开放」提示已过时）；notify_* 封装的 push_log 去掉无用 window 参数。

第三轮返工真机实测（2026-12-17，debug，172.16.14.7:5555 = rk3562/Android 13
与 172.16.14.9:5555 = rk3568/Android 11，KI-011 纪律全程零 panic。
**实测期间用户本人也在同步验收操作，其操作同样构成真实验证**）：

1. **停用/启用**：命令链路预采样（172.16.14.7，gkd 测试包）——
   `pm disable-user --user 0` 返回 `new state: disabled-user`、`pm enable`
   返回 `new state: enabled`、`pm list packages -d` 前后对照正确；
   UI 实测（用户操作，172.16.14.9）——sdk_itc_ctl / rimet 停用成功、
   firefox 停用→启用往返成功，操作事件逐条记录「已停用/已启用 xxx（设备 …）」，
   设备端 `pm list packages -d` 复查确认状态一致。
2. **批量卸载**：用户实测勾选 3 个应用（medicalcare/visitationsystem/gkd）→
   确认对话框 → 逐个卸载成功（日志三条「批量卸载成功」）→ 列表自动刷新 7→4；
   随后又单个卸载 lixiaoyao.app/mymedia 成功（新单卸载消息带设备号）。
3. **程序目录入口**：用户实测经目录选择器「程序目录」选定
   `D:\ai_work\ADB_Desk\target\debug` 为导出目录并成功导出 gkd
   （config export_dir 持久化确认）；自动化复核文件管理「常用位置」下拉
   首位出现「程序目录」（OCR 确认），点击导航到 exe 所在目录成功。
4. **任务进度两行布局**（自动化上传 a_r3_test.txt 实测）：第一行
   「a_r3_test.txt 上传 · 已完成 · 28 B · 用时 0.234 秒」；第二行
   「D:\ai_work\ADB_Desk\target\debug\a_r3_test.txt →
   [172.16.14.9:5555]:/sdcard/a_r3_test.txt」（OCR 逐段确认箭头两端）；
   历史导出任务行同样显示设备 APK 路径 → 本地落地路径与用时。
5. **操作事件详细化**（OCR 确认）：终态日志「上传完成：a_r3_test.txt
   （D:\…\debug\a_r3_test.txt → [172.16.14.9:5555]:/sdcard/…）」带
   时间戳/级别列；入队消息「上传 a_r3_test.txt：本地目录 → [设备]:/sdcard/」；
   时间戳（128px）与「成功/信息」级别标签（34px）分列单行显示，
   「信息」二字不再换行（KI-017 修复确认）。
6. **导出/安装详细消息**：用户导出 medicalcare 的右上角通知与操作事件
   显示「导出 com.itc.medicalcare 的 APK（com.itc.medicalcare.apk）」新格式；
   用户从 D:\app\360 安装 medicalcare 成功（TEST_ONLY 包带 -t 安装通过）。
7. 测试 67/67（新增：用时格式化分级、入队消息组装×2）；
   debug 编译零警告；测试产物清理（设备端 a_r3_test.txt、本地测试文件、
   导出的 li.songe.gkd.apk；gkd 停用状态已恢复启用）。
8. 应用图标显示按用户指示**明确不做**（从"未实现项"移除）。

## 第六阶段已完成任务（2026-12-17）

- [x] 6.1 `domain/device_info.rs`（纯函数+单测，无 gpui 依赖）：
      `parse_battery`（dumpsys battery：level/status/health/温度/电压/技术/供电，
      温度电压量纲启发式 ≥100 视为 0.1°C 与 mV，rk 工控板个位数量纲如实展示）、
      `parse_meminfo`（/proc/meminfo 前三项）、`parse_stat_f`（stat -f 块统计）、
      `parse_df`（df -k 全表 + 用户相关挂载点白名单过滤，返工 F2 新增）、
      `parse_wm_size/parse_wm_density/parse_refresh_rate`（SurfaceFlinger
      双形态 Hz/fps + Refresh Rate Map 兜底，A11/A13 真机采样一致）、
      `parse_ip_addr`（ip -4 addr 接口+IPv4+UP 状态）、`parse_net_dev`
      （/proc/net/dev 收发字节）、`parse_ps`（ps -A 全表）、
      `parse_uptime_secs/format_uptime`（分级时长）、`parse_cpu_cores`、
      `static_info_from_props`（getprop 键值→静态信息，空值归一 None）
- [x] 6.2 `services/device_info_service.rs`：DeviceInfoService（无状态 Clone）——
      collect_static（getprop+cpuinfo+cpufreq+wm+SurfaceFlinger grep，
      进页一次缓存）/collect_dynamic（meminfo/stat-f/df/battery/ip/net-dev/
      uptime/ps -A，单项失败进 partial_errors 不阻塞其余）/kill_process
      （返工 F1：应用进程走 am force-stop，非应用进程走 kill+权限错误中文化）；
      MIN_AUTO_REFRESH_SECS=5 间隔下限保护（约束"禁止频繁 dumpsys"）
- [x] 6.3 `services/command_service.rs`：CommandService——substitute
      （${device_serial}/${package_name}/${output_directory} 变量替换）、
      split_args（双引号感知拆分，引号未闭合中文报错）、assess_risk
      （词元级危险识别：kill-server 直接 Forbidden 引导设备管理页；
      rm/dd/reboot/uninstall/mkfs/wipe/flash/format/pm clear/disable-user
      等 Destructive；引号包裹的设备端命令整体再拆一层防漏判；
      perform/confirm 含 rm 子串不误报）、spawn（spawn_streaming 流式执行，
      句柄可取消）；单测 15 个（拆分/变量/风险识别三组）
- [x] 6.4 `ui/pages/device_info.rs`：DeviceInfoView 实体页（D-014 形态）——
      信息卡片区（设备/系统/CPU/屏幕/内存/存储分区/电池，左列滚动）、
      网络区（接口 IP 表 + 开机以来累计流量表）、进程列表（虚拟列表 28px 行、
      名称过滤、内存/名称/PID 三态排序、结束进程 AlertDialog 二次确认）、
      自动刷新 Switch + 间隔下拉（5/10/30/60 秒，持久化 [device_info] 配置）、
      代际号防旧定时任务竞态（同 Logcat）、离开页面 deactivate 停止刷新、
      上次刷新时间戳显示
- [x] 6.5 `ui/pages/terminal.rs`：TerminalView 实体页——命令输入（回车执行、
      前导 adb 自动剥离）、输出虚拟列表（Echo/Stdout/Stderr/Info/Error 五类
      着色、FollowMode::Tail 自动跟随、有界 5000 行、80ms 批量合并、
      LineFramer 行分帧、残余行兜底）、退出码+用时收尾行、取消（kill 进程）、
      清空/复制全部、历史下拉（持久化 100 条）、收藏 toggle（星标按钮）、
      模板下拉（11 条常用命令）、${package_name} 变量输入框、
      危险命令 AlertDialog 二次确认（列出替换后完整命令）、
      单命令模型（运行中拒绝第二条，取消后放行）
- [x] 6.6 Root 接线 + config：device_info_service/command_service 持有、
      两页懒创建（set_module 事件上下文 KI-012）、离开信息页 deactivate、
      observe/select_device 双路同步（返工 F3）、set_export_dir 同步终端
      ${output_directory}；config 新增 [terminal]（history/favorites/
      history_limit）与 [device_info]（auto_refresh/refresh_secs），
      均 serde default 兼容旧配置；AdbService 补 executor() 访问器；
      pages/mod.rs DeviceInfo/Terminal 分支改占位（实体由 Root 渲染）

## 第六阶段返工记录（2026-12-17，响应用户首轮反馈四点）

用户反馈：① 停止进程报错「Operation not permitted」（kill 对应用进程无权限）；
② 存储不应只看 /data 分区，应显示全部存储；③ 切设备后信息页不自动刷新
（要切走模块再回来才行）；④ 结束进程弹窗其实出来了，是我的截图/对比方式
看不到弹窗，需改进验证方法。

- [x] F1 **结束进程改 am force-stop + 权限错误中文化**：根因是 shell 用户
      （uid=2000）只能 kill 同 uid 进程，应用进程属各自 app uid 必然
      Operation not permitted。改为两段式——应用进程（进程名含点号）走
      `am force-stop <包名>`（ActivityManager 有权停任意应用，真机 A11/A13
      实测成功）；非应用进程走 `kill <pid>`，权限不足时返回中文解释
      「该进程属于系统/其他用户，adb shell 权限不足（应用进程请在应用管理页
      强制停止）」+ 原始输出保留。不自动 su 提权（信息页非文件管理场景，
      不套用 D-016）。
- [x] F2 **存储显示全部分区**：新增 `parse_df`（df -k 全表 + 用户相关挂载点
      白名单 /data、/cache、/metadata、/storage/emulated、/sdcard、
      /storage/sdcard1、/mnt/expand 过滤，剔除 tmpfs 与 dm-verity 只读系统
      分区）；存储卡片改为「存储分区」逐行列出每分区 已用/总量/百分比/剩余；
      stat -f 的 /data 单项保留作 df 失败回退。
- [x] F3 **切设备自动刷新**：根因是 `Root::select_device`（手动切换唯一入口）
      漏了同步 device_info_view/terminal_view——此前只在 observe（设备插拔）
      回调里加了。补上后信息页切设备即清空静态缓存并重新采集（不切走页面）。
- [x] F4 **验证方法改进（记为 KI-022）**：全屏像素 diff 在含定时器刷新的页面
      （开机时长秒级跳动、进程列表变化）上失效——不开对话框也有十几万 diff，
      导致误判弹窗未出现。固化新验证纪律：先冻结数据源再 diff、对话框验证
      以裁剪放大后 OCR 文本为准、区域 diff 替代全屏 diff、has_active_dialog
      日志断言兜底。

## 第六阶段真机实测记录（2026-12-17，debug，172.16.14.9:5555 = rk3568/Android 11
+ 172.16.14.18:5555 = yilaidun13，KI-011 纪律全程零 panic；
用户本人同步验收操作与自动化实测互为印证）

1. **静态信息采集**：rk3568/Android 11/SDK 30、型号 RK3562-ANDROID13-15、
   品牌/制造商 rockchip、序列号、硬件 rk30board、平台 rk3562、
   CPU 4 核 2.02GHz、arm64-v8a——OCR 逐字段与 adb 直查一致。
2. **屏幕**：1920×1080（A13 机）/1280×800（A11 机）、密度 320（覆盖 220）/
   160（覆盖 120）、刷新率 60.00Hz/57.00fps 双形态解析正确。
3. **动态信息**：内存（总量/已用/可用/空闲，GB/MB 友好格式）、
   电池（rk 工控板无电池如实显示提示；外接供电状态正确）、
   网络接口（eth0 172.16.14.9 UP）、累计流量（eth0 6.5GB rx）、
   开机时长（10 天 3 小时 9 分，秒级走动）、进程列表 229~233 个。
4. **自动刷新**：开启后每 5 秒采集一次（日志时序确认）、config 持久化
   auto_refresh=true/refresh_secs=5；关闭后 38 秒零新采集（代际号退出验证）；
   重启后开关状态恢复。
5. **结束进程（返工 F1 验证）**：应用进程 com.itc.visitationsystem
   经 am force-stop 成功（此前 kill 必报 Operation not permitted）；
   非应用进程 init（PID 1）确认对话框后返回中文错误
   「该进程属于系统/其他用户，adb shell 权限不足（应用进程请在「应用管理」
   页强制停止）」+ 原始输出保留——错误路径与成功路径均验证。
6. **存储分区（返工 F2 验证）**：df -k 白名单过滤后显示 /metadata、/cache、
   /data、/storage/emulated 四分区（已用/总量/百分比/剩余），
   与 adb df -k 直查逐项一致；tmpfs//vendor 等系统分区正确过滤。
7. **切设备自动刷新（返工 F3 验证）**：标题栏切 rk3568(.9)→yilaidun13(.18)
   → 信息页**不切走页面**即自动重新采集（日志「切换当前设备」→ 静态+动态
   采集成功），标题栏设备名与网络接口 IP 同步变为 .18。
8. **终端执行**：devices -l 真实输出（两台设备+状态列）、退出码 0、
   用时 130 毫秒收尾行；变量替换 `-s ${device_serial} shell getprop
   ro.product.model` → 回显 `adb -s 172.16.14.18:5555 shell getprop
   ro.product.model` → 输出 rk3568（替换正确）。
9. **危险命令**：输入 reboot 命令 → AlertDialog「执行破坏性命令？」
   （列出识别原因+替换后完整命令）→ Escape 取消 → 零执行
   （adb devices 复查两台设备仍在线，无重启）；kill-server 直接拒绝
   引导设备管理页（单测覆盖）。
10. **历史持久化**：config [terminal] history 记录执行过的命令
    （含用户手输的 devices/devles 笔误也如实保留），重启后下拉可回选。
11. 测试 84/84（第六阶段新增 17 个：device_info 域 14 + command_service 3）；
    debug/release 零警告；
    测试产物清理（config selected_device 还原 .9、自动化注入的终端历史
    条目删除、设备端无残留、shots 目录移除）。

第六阶段未实现项：进程列表的 CPU 占用率列（需两次采样差分，
价值/开销比低暂缓）、网络实时速率（同上，当前为开机以来累计值）、
终端交互命令（stdin 已设 null，如 top 类交互命令不适用——非目标场景）。

## 第六阶段第二轮返工（2026-12-18，响应用户第二轮反馈七点）

用户反馈：① 文件管理本地 PC 端要能删除文件、改文件名；② 左右两栏多选后
拖拽只传第一个文件（只有从系统资源管理器外部拖入多个才成功）；③ 操作按钮
偏小、图标黑白无彩色、夜间模式黑底白字亮瞎眼（参考 Argus 但不引入其代码，
需引入第三方库必须先询问，尤其 js 相关）；④ 应用管理启动 app 后左边进程
状态不刷新仍显示"未运行"；⑤ 设备信息自动刷新新增 1/2/3 秒档、默认 1 秒
（5 秒太长）；⑥ 设备信息新增内存/CPU 监控图表（仿 Android Studio / Argus）；
⑦ 存储分区里 /data 与 /storage/emulated 数据一模一样应去重，并给出总存储大小。

整改内容：

- [x] G1 **本地文件删除 + 重命名**：删除按钮（confirm_delete_local，二次确认）
      本已存在；新增本地重命名（open_rename_local_dialog + rename_local，
      与设备端重命名同款交互，仅支持单个条目，名称含路径分隔符则拒绝）。
      本地工具栏补齐 重命名 按钮（Pencil 图标），与设备端能力对齐。
- [x] G2 **多选拖拽只传第一个的 bug**：根因是行级 on_drag 负载恒为
      `vec![单条目]`——多选时拖任一行只带该行。修复：当被拖行属于多选集
      （选中数 >1）时，负载携带**全部选中条目**（设备栏遍历 device_rows、
      本地栏遍历 local_rows 过滤 selected），单选时仍只带当前行。
      拖放消费端（drop_upload_local/drop_download_device）本就遍历负载全部
      路径，故修复负载即修复整链路。多选拖拽与多选上传/下载按钮共用
      local_selected/device_selected 集合（上传按钮路径实测两文件均传输成功）。
- [x] G3 **UI 现代化（零第三方库）**：
      - 夜间柔化（theme.rs soften_dark_mode）：深色主题底色由 neutral-950
        纯黑抬到深冷灰 #1b1d21、正文由 neutral-50 纯白降到柔和灰白 #d6dae0、
        次级文字/边框/悬停/选中相应调亮，对比度从 ~20:1 收敛到 ~11:1
        （仍远高于 WCAG AA 4.5:1）；浅色模式不动。
      - 自绘标题栏（main.rs TitleBar::window_options + title_bar.rs 用组件库
        TitleBar 包装工具栏）：Windows 原生标题栏不跟随应用主题（gpui 的
        set_window_appearance 在非 macOS 是 no-op，DWM IMMERSIVE_DARK_MODE
        对 DirectComposition 窗口无效，实测白条依旧），改用 appears_transparent
        隐藏原生条 + 组件自绘（深浅色随主题，窗口控制按钮/拖拽/缩放内建，
        Argus 同款方案）。
      - 彩色图标：侧栏 8 模块图标按色相着色（ModulePage::icon_color）；
        文件类型图标按扩展名分类着色（ui/icon_colors.rs：目录蓝/文本绿/
        图片粉/音视频紫/压缩包橙/APK 青绿/可执行红棕，未知回退中性灰）。
      - 按钮加大：全局 xsmall → small（图标按钮 20→24px，文字按钮同步）。
- [x] G4 **启动应用后 PID 不刷新**：根因是 am start 返回时应用进程往往还没
      完成 fork，立即 pidof 必为空。refresh_pid 增加 expect_running 参数——
      启动后以 500ms 间隔重试至多 6 次（3 秒短窗口，用户操作触发的一次性
      有界等待，非常驻轮询），查到 PID 即停；停止后仍单次查询。
- [x] G5 **自动刷新 1/2/3 秒档 + 默认 1 秒**：MIN_AUTO_REFRESH_SECS 5→1，
      间隔下拉 [5,10,30,60]→[1,2,3,5,10,30]，default_device_info_refresh_secs
      10→1。（注：1 秒刷新仍受"上一轮未完成则跳过"保护，命令不堆积；
      dumpsys battery/SurfaceFlinger 单次开销毫秒级，1 秒间隔可接受。）
- [x] G6 **CPU/内存监控图表（自绘 canvas，零第三方库）**：新增
      ui/pages/device_info.rs render_monitor——gpui 原生 canvas 逐柱
      fill 绘制滚动时序 sparkline（参考 Android Studio Profiler 形态，
      新样本从右进入，有界 120 点）。CPU 占用率用相邻两次 /proc/stat
      快照差分（cpu_usage_percent，零额外命令、复用自动刷新周期）；
      内存占用率 (total-available)/total（memory_used_percent）。
      domain 层新增 parse_proc_stat/cpu_usage_percent/memory_used_percent
      + 单测；DynamicInfo 加 cpu_ticks 字段；页面加 cpu_history/mem_history
      环形缓冲（切设备清空）；CPU 需两次采样，首个刷新周期后开始出图。
- [x] G7 **存储去重 + 总存储汇总**：parse_df 按 (total,used,avail) 三元组
      去重——/data、/storage/emulated、/sdcard 是同一物理存储（后者是
      /data/media 的 FUSE 视图，df 报告容量完全一致），只保留首个（/data
      块设备行最先）。新增 internal_storage 取 /data 为内部存储总量
      （无 /data 时退化为最大分区）；存储卡片首行显示「内部存储 总量汇总」，
      下方列去重后的各分区明细。

## 第六阶段第二轮返工真机实测（2026-12-18，debug，172.16.14.9:5555 =
rk3568/Android 11，KI-011 纪律全程零 panic，KI-022 验证纪律）

1. **G4 启动刷新**：应用管理搜索 com.android.settings（设备端 pidof 确认
   未运行）→ 点启动 → 日志「已启动应用：com.android.settings（组件
   .Settings）」→ 详情面板 PID 徽标与列表进程列**自动刷新为运行中 PID
   26369**（与设备端 pidof 一致，OCR 确认）；停止路径单次查询不受影响。
2. **G1 本地重命名**：文件管理本地栏选中 g2_drag_a.txt → 点重命名按钮 →
   日志「打开本地重命名对话框」→ 对话框内改名 g2_drag_a_renamed.txt 回车 →
   **磁盘确认文件已改名**（原文件消失、新文件存在）+ 操作日志「已重命名」。
3. **G2 多选拖拽/上传**：本地栏 Ctrl 多选 g2_drag_a/b.txt（两行高亮
   rgb 245 确认多选态）→ 上传按钮 → 传输任务#6/#7 **两个文件都传输**
   （设备端 /sdcard/DCIM 确认两文件存在、内容一致），证明多选集携带多项；
   拖拽负载修复与上传共用同一 local_selected 集合（拖放合成不可靠，
   KI-015，完整拖拽留用户手动确认）。
4. **G5 刷新间隔**：config refresh_secs=1、auto_refresh 开启后每 ~1 秒
   采集一次（日志时序）；离开设备信息页自动停止（切到文件管理后采集
   总数停在 9235 不再增长，deactivate 生效，约束 3.4-9）。
5. **G6 监控图表**：自动刷新积累后 CPU（蓝色）/内存（暖色）柱状 sparkline
   渲染（像素扫描：CPU 蓝 3464px、内存暖 2348px，随刷新增长）；
   标题行显示当前 CPU%/内存% 数值；切设备清空历史重新积累。
6. **G7 存储去重**：存储卡片首行「内部存储 3.7GB/10.1GB（36%，剩 6.3GB）」，
   下方 /metadata、/cache 等分区明细，**无重复的 /storage/emulated 行**
   （与 /data 同容量已去重，OCR 确认）。
7. **G3 UI 现代化**：深色模式背景 rgb(29,30,32)≈#1b1d21（非纯黑）、
   自绘标题栏「ADB Desk」随主题深色（无原生白条）、侧栏 8 图标彩色
   （像素扫描多色相：蓝/琥珀/橙等）、文件类型图标按扩展名着色、
   按钮 small 尺寸布局不塌（各页面截图确认）。
8. 测试 88/88（第二轮返工新增 4 个：cpu占用率差分、内存占用率、
   df同存储多挂载点去重、内部存储总量无data取最大）；debug/release 零警告；
   测试产物清理（设备端 g2_drag 测试文件删除、本地测试文件删除、
   config auto_refresh 还原 false、shots 目录移除）。

第六阶段第二轮返工后仍未实现项：进程列表 CPU 占用率列（G6 已做整机 CPU
监控，单进程占用需 per-pid 差分，暂缓）、终端交互命令（stdin=null）。
（网络/磁盘实时速率已在第三轮返工 P4 实现，不再是未实现项。）

## 第六阶段第三轮返工（2026-12-18，响应用户第三轮反馈四点）

用户反馈：① 右上角顶部栏按钮（刷新/底部面板/皮肤切换）点击无反应，
并要求移除与左下角重复的「设置」按钮；② 已选无线设备（serial 为 IP:端口）
的名称后追加显示 (IP:端口) 以区分同型号设备；③ 自动刷新默认开启
（保持默认 1 秒间隔）；④ 监控面板重构为 Windows 11 任务管理器风格的
单行 4 栏横向监控条（CPU/内存/磁盘/网络，指定色值/字号/布局细节，
平滑面积折线图，实时速率）。

整改内容：

- [x] P1 **标题栏按钮点击失效修复 + 移除设置按钮**：根因是第二轮返工 G3
      引入的组件库 TitleBar——它把 children 整个包进
      `window_control_area(Drag)` 区域，Windows 下该区命中测试返回
      HTCAPTION，内核把按下当「拖动窗口」在 gpui 分发前吞掉，区内所有
      按钮（刷新/面板/主题/设备下拉/侧栏折叠）全部失效（实测复现：
      点击零响应零日志）。修复：**弃用组件 TitleBar 包裹**，自建标题栏
      （title_bar.rs 重写）——普通按钮不设 window_control_area 处于正常
      客户区可点击；仅空白间隔 div 设 Drag（拖空白移动窗口）；右侧自绘
      最小化/最大化/关闭按钮各设 WindowControlArea::Min/Max/Close
      （gpui NC 命中测试触发原生行为，关闭仍走 WM_CLOSE → 保存，KI-006
      路径不变）；移除右上角「设置」按钮（与侧栏底部入口重复）。
      appears_transparent 隐藏原生标题栏保留（夜间无白条，KI-023 结论不变）。
- [x] P2 **无线设备名追加 IP:端口**：`device_display_label`（title_bar.rs）——
      ConnectionType::Wireless（serial 含冒号）且显示名非 serial 本身时，
      标题栏与设备下拉均显示「名称/别名 (IP:端口)」；USB 设备不变。
- [x] P3 **自动刷新默认开启**：DeviceInfoConfig.auto_refresh 默认
      false→true（间隔保持默认 1 秒）；启动即监控，无需手动开启。
- [x] P4 **Win11 任务管理器风格 4 栏监控条**（删除原 CPU/内存监控大卡片
      与网络接口/流量两个独立子卡片，合并为单行 4 等分横向容器）：
      - 布局：1px #E5E5E5 外框（深色模式用主题 border），栏间 1px 竖线
        分隔（无圆角无外边距），高 130px；
      - 单栏：顶部 6px 主题色圆点 + 11px 指标名 | 右侧 11px 量程
        （CPU 固定 100%、内存物理总量、磁盘/网络近期峰值动态上限）；
        左数据区固定 115px 防挤压（主数值 22px font_thin + 辅助 11px：
        CPU 核数·主频 / 内存占比 / 磁盘读写分速 / 网络「活跃网卡·IP」
        +「收 xx · 发 xx」动态取值严禁写死）；右图表区 flex_1+h_full；
      - 图表：gpui 原生 canvas + PathBuilder 平滑连续面积折线（相邻点
        二次贝塞尔、控制点取水平中点），1.5px 描边（PathBuilder::stroke）
        + 底部 linear_gradient 渐变填充（主题色 35% → 透明）；无坐标轴
        无网格线；60 点历史（VecDeque，新前旧后，绘制时反转左旧右新）；
      - 主题色严格按用户指定：CPU #0078D4 / 内存 #8764B8 /
        磁盘 #CA5010 / 网络 #107C10；
      - 实时速率（增量计算）：网络= /proc/net/dev 全接口累计字节差分 ÷
        实际采样间隔（收/发分速 + 合计驱动折线）；磁盘= 新增
        /proc/diskstats 采集（parse_diskstats：整盘设备 mmcblkN/sdX/nvmeXnY
        读写扇区求和，排除分区与 dm-/loop/ram 防重复计数；扇区 512B）
        差分 ÷ 间隔 → MB/s；CPU=jiffies 差分（沿用 G6）；内存=瞬时占比。
        差分用实际间隔（secs>0.05 防抖）而非固定周期，采集耗时抖动不影响
        速率准确性；计数器回绕/换设备（数值变小）跳过该点。

## 第六阶段第三轮返工真机实测（2026-12-18，debug，172.16.14.7:5555 =
rk3562/Android 13 与 172.16.14.9/18，KI-011/022 纪律全程零 panic）

1. **P1 按钮修复**：修复前实测复现（主题按钮点击零响应零日志、config 不变）；
   修复后——侧栏折叠按钮点击生效（sidebar_collapsed true→config 持久化）、
   主题按钮点击生效（theme_mode system→light）、最小化按钮 IsIconic=True、
   最大化按钮 IsZoomed=True（均经 Win32 API 复查后还原）；标题栏右侧
   图标簇扫描确认设置按钮已移除、窗口控制三键就位；拖拽区仅空白间隔。
2. **P2 设备名**：标题栏 OCR 确认「RK3562-ANDROID13-15 (172.16.14.7:5555)」
   格式（无线设备追加 IP:端口）。
3. **P3 默认自动刷新**：启动后未做任何操作即每 ~1 秒采集（日志时序），
   config auto_refresh=true/refresh_secs=1。
4. **P4 监控条**：浅色模式条内背景纯白 rgb(255,255,255)、外框 #E5E5E5
   （像素扫描 y=663 命中）、栏间 1px 竖线 x=529/762/995 **等距 233px**
   （4 等分确认）；四栏折线图主题色像素全命中（CPU 蓝 2106px/内存紫 323px/
   磁盘橙 427px/网络绿 528px）；数值 OCR：CPU 13%+「4 核·2.02GHz」、
   内存 1.1/1.9GB、磁盘 25KB/s、网络 MB/s 级速率（收/发分速）；
   磁盘速率非占位（/proc/diskstats 真机可用，mmcblk2 扇区差分）。
5. 测试 90/90（新增：磁盘扇区解析只取整盘、整盘判定边界 2 个）；
   debug/release 零警告；测试产物清理（shots 目录、临时拼接文件、
   config theme_mode 还原 system）。

## 第六阶段 macOS 适配返工（2026-12-18，用户 macOS 两轮实测反馈，KI-025）

### 第一轮（两点）

用户在 macOS 上验收第三轮返工时发现两点失败（Windows 均正常）：
① 顶部操作栏显示错误——右上角出现 Windows 式最小化/最大化/关闭按钮，
且系统红绿灯盖住应用标题；② 设备信息页 CPU/内存/磁盘/网络四栏图表
不渲染（数据文字正常显示）。

根因与修复（本机无 macOS 环境，以 gpui 源码为依据修复 + Windows 回归验证）：

- [x] M1 **标题栏平台分支**：macOS 红绿灯是系统原生按钮
      （appears_transparent 只隐藏标题文字），自绘 min/max/close 属重复
      且错位、内容区未留红绿灯边距。修复（title_bar.rs）：
      `cfg!(target_os = "macos")` 时左内边距 80px 避让红绿灯
      （同 gpui-component TITLE_BAR_LEFT_PADDING）且不渲染自绘窗口控制
      按钮；非 macOS 行为完全不变。
- [x] M2 **监控图表改用官方 plot 原语**：修复（device_info.rs area_chart）
      改用 `gpui_kit::base::plot::shape` 的 `Area`（渐变填充，
      Catmull-Rom 三次贝塞尔）+ `Line`（1.5px 描边）。
      **→ macOS 实测仍不渲染，本轮作废，见第二轮 M2b。**

Windows 回归实测（2026-12-18，debug，KI-011 纪律零 panic）：
四栏图表改用官方原语后仍正常渲染（CPU 蓝 1242px/内存紫 59px/
磁盘橙 468px/网络绿 44px 像素扫描确认）；主题按钮点击生效
（theme_mode light→dark，config 断言）；最大化按钮生效
（IsZoomed False→True，Win32 API 复查后还原）；窗口控制三键/
侧栏折叠/设备下拉布局不变。测试 90/90、debug/release 零警告；
config theme_mode 还原 system、shots 清理。

### 第二轮（三点，M2b/M3/M4）

用户 macOS 复验第一轮修复：标题栏显示已正常（M1 生效），但剩余三点：
① 图表仍不渲染（M2 的官方 Area/Line 无效）；② 选中应用后无法点击
左上角苹果图标；③ 顶部操作栏空白处无法拖拽窗口（其它按钮正常）。

根因与修复：

- [x] M2b **图表彻底离开 path 管线**：排查①渐变无罪（Metal/wgpu shader
      均有 LinearGradient 分支、官方 AreaChart 同用渐变且 macOS 正常）；
      ②官方 Area/Line 实测仍不渲染（内部同走 paint_path→PaintedPath→
      tiles tessellation）；③定论：**path 管线整体在本项目 macOS Metal
      后端不可用，quad 管线正常**（macOS 全部普通 UI 正常渲染即证明）。
      修复（device_info.rs bar_chart，D-026）：60 个采样点各渲染为一根
      flex_1 竖条 div（高 relative(值/量程)、bg 主题色、顶 2px 亮帽边框
      模拟描边、无缝相接、近零值 1px 底线），Win11 任务管理器同款密集
      竖条时序图；删除 canvas/PathBuilder/paint_path/渐变全部依赖。
- [x] M3 **标题栏拖拽双机制**：gpui-pre-macos 的
      `on_hit_test_window_control` 是空实现——`window_control_area(Drag)`
      仅 Windows 生效。修复（title_bar.rs）：drag spacer 加挂
      `on_mouse_down → window.start_window_move()`（macOS 走
      performWindowDragWithEvent:；Windows 上 no-op 且 Drag 区收不到
      gpui 鼠标事件，双机制天然互斥——gpui-component TitleBar 同款）。
- [x] M4 **macOS 应用菜单**：gpui_kit 从不调用 `set_menus`，macOS 无
      主菜单时苹果菜单不可点。修复（main.rs）：`cx.set_menus()` 注册
      App 菜单（Services/Hide/HideOthers/ShowAll/Quit）+ Edit 菜单
      （os_action 剪贴板四件套接系统响应链）；Quit/Hide 等经
      `cx.on_action` 全局监听接 App::quit/hide（gpui-pre 不内置 Zed 系
      actions，用 `actions!` 宏自定义两个命名空间）。Windows/Linux 下
      set_menus 无视觉效果，无害。

Windows 回归实测（2026-12-18，debug+release，KI-011 纪律零 panic）：
四栏 div 柱状图渲染确认（像素扫描 CPU 蓝 3041px/内存紫 103px/
磁盘橙 540px/网络绿 1139px，柱高随数据驱动波动）；标题栏拖拽正常
（窗口 241,118→321,158，drag spacer 双机制不影响 Windows NC 命中）；
主题/最大化/底部面板按钮、设备下拉、侧栏全部正常；set_menus 在
Windows 无副作用（无菜单栏变化）。测试 90/90、debug/release 零警告
（release 构建 grep 警告计数 0）；config 还原（theme_mode=system）、
shots 清理。

### 第三轮（一点，M2c/M2d：图表三轮收敛）

用户 macOS 复验第二轮修复：拖拽（M3）与苹果菜单（M4）已正常，
**仅剩四栏图表仍不显示（数据文字正常）**——M2b 的纯 div 柱状
（flex_1 均分 + relative() 百分比高度）在 macOS 失效，而同页其它
div 元素全部正常，推翻「div/quad 元素必然可用」的推断。重新归因：
失效的共性是几何依赖**布局系统间接解析**（path 管线两轮 + flex
均分/百分比高度一轮），而非图元类型。

- [x] M2c（中间版，未发布）：div 柱改绝对 px 高度（去 relative()/
      h_full 解析链）+ min_w 保底宽。Windows 实测四色渲染确认后，
      因仍依赖 flex_1 均分宽度（macOS 失效嫌疑未排除），继续收敛。
- [x] M2d **canvas + paint_quad 直绘**（最终版，D-026 改判）：paint
      回调里用最终 bounds 直接计算几何（柱宽=w/n、柱高=ratio×h、
      底对齐），`window.paint_quad(gpui::fill(bounds, color))` 逐柱
      提交矩形 + 顶部 2px 亮帽矩形，共 120 个 quad/栏/帧。
      fill/paint_quad 是所有 div 背景/边框**内部使用的同一个最底层
      quad 提交函数**（gpui window.rs:8807），gpui-component 蜡烛图/
      桑基图同款（candlestick_chart.rs `paint_quad(fill(...))`）——
      完全绕开 path 管线与布局系统间接解析，是渲染栈的最底层收敛点。

Windows 回归实测（2026-12-18，debug，KI-011 纪律零 panic）：
设备信息页像素扫描四色柱全部渲染（CPU 蓝 360px/内存紫 1623px/
磁盘橙 104px/网络绿 2673px，位于监控条区域 y=461..561）；自动刷新
采样积累正常（进程 230 个采集日志持续）；进程存活零 panic。
测试 90/90、debug 零警告、release 零警告（后台构建 grep 计数 0）。

**macOS 复验结果（见第四轮）**：M2d 在 macOS 上仍不显示，且密集竖条
样式被用户否决（「远远不如第一版好看」）——第三轮的「渲染管线收敛」
方向被证伪。

### 第四轮（M2e：真因定位——布局塌缩，非渲染管线）

用户第四轮反馈两点：① M2d 在 macOS 仍不显示图表，且 Windows 样式
变差；② 补充硬件信息（Mac mini 2018 Intel / macOS 14.8——Zed/gpui
Metal 后端官方支持机型，path/quad 渲染必然可用，进一步动摇「渲染
管线坏」假说）。

**破案过程**：注意到 macOS 默认窗口宽 1280（main.rs Bounds::centered）
而开发用 Windows 窗口宽 1484。监控条嵌在左列：左列 = 窗口 − 侧栏 220
− 内边距 16 − 间隙 8 − 进程面板 480（固定）；每栏图表区 = 栏宽 − 24
− 8 − 数据区 115（固定）。**1280 窗口下图表区宽度为负 → flex_1 +
min_w_0 压成零宽**。在 Windows 上把窗口缩到 1280 即刻复现：四色像素
从 360~2673px 骤降到仅剩 24~28px（6px 色点），与 macOS 现象完全一致
——真因是**响应式布局塌缩**，与平台/渲染后端无关；前四轮全在换渲染
原语，方向自始错误。

- [x] M2e **布局修复 + 视觉回滚**：
      ① 监控条从左列内嵌移到**页面底部通栏**（主体 v_flex 最后一个
      child，宽=页面全宽；信息卡片区与进程面板改为同层并排）——
      1280 窗口下每栏图表区 ~163px、1500 下 ~215px，永不塌缩；
      ② 图表画法**恢复第一版平滑面积折线**（area_chart：canvas +
      PathBuilder 二次贝塞尔 + paint_path 渐变填充 35%→透明 + 1.5px
      描边）——用户认可的第一版视觉，M2b/M2c/M2d 柱状全部废弃；
      ③ 图表容器 min_w_0 → **min_w(40px) 保底** + overflow_hidden
      （极窄窗口宁可裁剪不归零，双保险）。

Windows 回归实测（2026-12-18，debug，KI-011 纪律零 panic）：
**1280×800**（macOS 默认宽）四色曲线渲染确认（CPU 蓝 111px x=[249
..458]/内存紫 102px x=[506..736]/磁盘橙 95px x=[762..993]/网络绿
87px x=[1019..1250]，各栏图表区约 230px 宽）；**1500×860** 同样确认
（CPU 149/内存 186/磁盘 167/网络 299px）。测试 90/90、debug 零警告、
日志零 panic、进程存活。

**macOS 复验通过（用户确认「macos也正常了」）**：第六阶段 macOS 适配
返工全部关闭（M1 红绿灯/M2e 图表/M3 拖拽/M4 苹果菜单）。

### 第五轮（M5：自动刷新时刷新按钮闪烁）

用户 macOS 验收通过后提出最后一个问题：开启自动刷新后，设备信息页
左上角「刷新」按钮不停闪烁（自动点击效果）；要求自动刷新时去掉，
手动点击时保留。

- [x] M5 **闪烁根因与修复**（device_info.rs）：`load_dynamic` 开始时
      置 `dynamic_loading=true` + `cx.notify()`，按钮
      `disabled(dynamic_loading||no_device)` 于是每个采集周期（默认
      1 秒）都经历「禁用变暗→恢复」重绘 = 闪烁。修复：`load_dynamic`
      增加 `silent` 参数区分**调用来源**（而非开关状态——用户要求
      自动刷新开启时手动点击仍保留效果）：自动循环传 `silent=true`
      （新字段 `auto_inflight` 仅供防命令堆积，不参与任何 UI 渲染、
      不发起始 notify）；手动来源（刷新按钮/进页 reload_all/切设备/
      结束进程后）传 `silent=false` 行为不变。防堆积检查同步改为
      `!auto_inflight && !dynamic_loading`（两种来源互斥，顺带修复
      手动刷新进行中自动循环可能叠加采集的边界）。

Windows 实测（2026-12-18，debug）：自动刷新开启（1 秒间隔）下按钮
区域 12 帧×300ms 采样墨迹值恒 80（distinct=1，零变化）；关闭自动
刷新后手动点击刷新按钮，按钮区域像素 diff 从 0 → 331（禁用态变化）
→ 采集完成后恢复，日志确认手动采集触发（进程 230 个）——「自动
不闪、手动保留」双向验证通过。测试 90/90、debug 零警告。

注：验证过程中 debug 构建曾出现一次 gpui `Duplicate a11y node id`
debug_assert panic（仅读屏器/UIA 客户端连入即 Accessibility activated
时触发；release 构建静默丢弃重复节点不 panic）。与 M5 改动无关
（未增删元素/未改 id），属 gpui 框架层既有问题，仅 debug 构建+辅助
功能激活的罕见组合触发，记录备查。

## 第七阶段已完成任务（2026-12-18，验收通过 2026-12-19）

- [x] 7.1 `domain/capture.rs`（纯函数+单测，无 gpui 依赖）：
      `sanitize_file_component`（文件名非法字符替换，无线序列号 172.16.14.9:5555
      的冒号必须处理）、`compact_stamp`（含秒紧凑时间戳 20261218_153045，
      自带 civil 换算——format_unix_time 只到分钟，同分钟多次截图会重名）、
      `screenshot_file_name`/`recording_file_name`/`recording_remote_path`
      （设备端临时文件固定前缀 /data/local/tmp/adbdesk_record_）、
      `is_png`（PNG 魔数 8 字节校验）、`mp4_has_moov`（MP4 顶层 box 扫描，
      含 64 位 largesize 与损坏数据护栏；moov 缺失 = 不可播放）、
      `explain_record_failure`（存储不足/编码器错误/权限/断线中文解释）
- [x] 7.2 `infra/process.rs`：新增 `BytesOutput`（stdout: Vec<u8> 原始字节）
      + `run_bytes`（与 run 同构的二进制安全一次性执行，stderr 仍转字符串）
- [x] 7.3 `services/adb/service.rs`：`run_bytes_for_device`（截图专用：
      exec-out screencap -p 输出 PNG 字节流；超时/kill/错误中文化复用，D-028）
- [x] 7.4 `services/screen_capture_service.rs`：ScreenCaptureService
      （Root 长驻 Entity，EventEmitter）——
      截图（take_screenshot：run_bytes → PNG 校验 → latest_screenshot）、
      录屏状态机（RecordPhase::Recording/Stopping/Cancelling/Pulling）：
      start_recording（pidof screenrecord 预检防双录 + spawn_streaming
      `shell screenrecord --time-limit N <临时路径>`，钳制 ≤180 秒，
      代际号防竞态）、stop/cancel_recording（SIGINT：pkill -2 -x screenrecord
      让 muxer 收尾，D-027；失败才 kill 兜底）、on_record_exit（到时 Exit(0)
      与用户停止同路径自动保存；异常退出 explain_record_failure 中文解释 +
      尽力清理）、enter_pulling（发 NeedPull 事件）、pull_finished
      （moov 完整性初检 + 删除设备端临时文件）、set_serial（录屏中拒绝切换，
      pending_serial 挂起会话结束自动应用）、Drop 即 kill（约束 3.4-5）
- [x] 7.5 `ui/pages/capture.rs`：CaptureView 实体页（D-014 形态）——
      左预览区（截图按钮 + Image::from_bytes 解码预览 + 保存到…
      （export_dir 直接落地 / 未设走 prompt_for_new_path 系统保存框，
      写盘在后台执行器）+ 重新预览/打开所在目录（explorer /select、
      open -R））、右控制区（时长下拉 30/60/180 秒 + 开始录屏 +
      录屏中红点/已录时长（1 秒展示性 tick）/停止并保存/取消
      （AlertDialog 二次确认）+ 完成后路径与打开目录 + 本次会话
      已保存历史列表（有界 20 条））；订阅服务事件（StatusChanged/
      ScreenshotTaken/NeedPull）与 TransferCenter TaskFinished（按
      task_id 识别自己发起的拉取任务）；布局 1280×800 不塌缩
      （左 flex_1+min_w(360px) 保底、右固定 400px，KI-025 纪律）
- [x] 7.6 `services/transfer.rs`：download 返回 task_id（录屏页据
      TaskFinished 识别）；TaskFinished 事件新增 task_id 字段
      （file_manager 匹配处补 `..` 兼容）
- [x] 7.7 Root 接线 + pages/mod.rs：screen_capture_service 长驻实体 +
      capture_view 懒创建（set_module 事件上下文，创建后经 sync 推入
      设备/导出目录，非构造期）；observe/select_device/set_export_dir
      三路同步；Capture 分支改占位防御
- [x] 7.8 编码前真机命令链路预采样（172.16.14.9 rk3568/Android 11）：
      pkill/pidof 可用性（toybox 自带，-2/-x 语法正确）、exec-out
      screencap 二进制流魔数完整（256755 字节）、SIGINT 收尾后 mp4
      moov 位于文件头（87589 字节完整可拉取）——避免基于假设编码

## 第七阶段真机实测记录（2026-12-18，Windows，debug + release 双构建，
172.16.14.9:5555 = rk3568/Android 11 与 172.16.14.18:5555 = yilaidun13，
全程 KI-011 验证纪律：每次交互后 Get-Process 确认存活 + grep panic 零命中）

1. **截图 + 预览 + 保存**：点击截图 → 日志「截图成功：设备 172.16.14.9:5555
   （256590 字节）」→ 预览区像素采样 34 种不同颜色（纯背景仅 1-2 种，
   图像渲染确认）→ 保存到 export_dir → 落地 PNG 字节数与日志**完全一致**
   （256590）→ PNG 魔数校验 + System.Drawing 解码成功 1280×800 →
   与设备直采截图（adb exec-out screencap 256893 字节，尺寸一致）对照。
2. **录屏到时自动结束**（用户手动操作与自动化互为印证）：上限 30 秒到时 →
   日志「录屏进程退出：code=Some(0)，阶段=Recording，已录 30.6s」→
   自动拉取「传输任务#1 完成」→「录屏保存完成（89.0 KB，moov 完整性 true）」→
   「设备端录屏临时文件已清理」→ 设备 /data/local/tmp 复查无残留。
3. **停止并保存（SIGINT 路径）**：录屏 7.7 秒时点停止 → 日志「录屏 SIGINT
   已发送」→「code=Some(0)，阶段=Stopping」→ 拉取 →「moov 完整性 true」
   → 设备端 pidof screenrecord 为空（rc=1）+ tmp 清理确认。
4. **取消（二次确认 + 资源清理）**：录屏中点取消 → AlertDialog「取消录屏？」
   （OCR 确认标题与描述）→ Escape 取消零副作用（录屏继续）→ 再点取消 →
   确认 → 日志「阶段=Cancelling，已录 9.3s」→ **不产生拉取任务、本地无
   新 mp4**（取消前 4 个文件数量不变）→ 设备端 tmp_clean。
5. **录屏中设备断开**：录屏 4.1 秒时 adb disconnect → 日志「录屏进程退出：
   code=Some(255)，阶段=Recording」→ 页面状态条「录屏中断：设备已断开」
   （OCR 确认）→ 尽力清理失败仅 WARN（device not found，设备不在属预期）；
   重连后设备端残留文件人工清理（断线时无法清理属边界，重连后新会话正常）。
6. **录屏中切设备拒绝 + pending 自动应用**：.18 录屏中切到 .9 →
   Root 日志「切换当前设备：172.16.14.9」但服务状态条「录屏进行中
   （设备 172.16.14.18），设备切换将在录屏结束后自动生效」（OCR 确认）→
   录屏在 .18 上继续（不打断）→ 停止保存完成后日志「录屏结束，应用挂起
   的设备切换：Some("172.16.14.9:5555")」——pending 机制闭环。
7. **录屏跨页面继续**：录屏中切到设备管理页再切回 → 状态栏显示同一临时
   文件仍在录制、已录时长连续（服务 Root 长驻，页面重建不影响会话）。
8. **WM_CLOSE 退出零残留**：debug 与 release 各一次正常关闭 → 应用干净
   退出 → 测试期间拉起的 adb 子进程全部消失（任务管理器对照：剩余 5 个
   adb 进程启动时间均早于测试）。
9. **release 构建复验**：截图保存（256677 字节落地一致）+ 录屏停止并保存
   （6.8 秒，Stopping 阶段，moov true，tmp_clean）全链路通过，零 panic。
10. **1280×800 布局回归**（KI-025 纪律）：窗口调至 macOS 默认尺寸 1280 宽 →
    OCR 确认左右两栏元素全部渲染（截图/保存到/开始录屏/历史列表齐全，
    按钮无重叠）→ 左预览区 ~612px > min_w(360px) 不塌缩。
11. 测试 97/97 通过（第七阶段新增 7 个：文件名非法字符/紧凑时间戳/
    命名与临时路径/PNG 魔数/mp4 moov 检测（正常+缺 moov+largesize+损坏）/
    录屏失败中文解释）；debug/release 零警告。
12. 测试产物清理：设备端两台 /data/local/tmp 无 adbdesk 残留、本地
    测试 mp4/png 全部删除、config（theme_mode=system、selected_device=.9、
    窗口 1484×801 @329,162）还原、shots 目录清空。

第七阶段未实现项：截图区域选择（screencap 全屏，无裁剪）、录屏参数
（分辨率/码率/旋转，screenrecord 支持 --size/--bit-rate，当前用默认值）、
录屏实时缩略图预览。

## 第八阶段已完成任务（2026-12-19）

- [x] 8.1 `domain/scrcpy.rs`（纯函数+单测，无 gpui 依赖）：
      `ScrcpyParams`（max_size/bit_rate_mbps/max_fps/no_control/record_path，
      全部可选=用 scrcpy 默认值）、`build_args`（argv 组装：-s 必选、
      数值参数强类型无注入面）、`window_title`（--window-title 与优雅停止
      窗口查找的单一来源，单测断言两处一致）、`params_summary`（会话列表
      中文摘要）、`parse_scrcpy_version`（"scrcpy 5.1 <url>" 首行解析）
- [x] 8.2 `services/scrcpy_locator.rs`：ScrcpyLocator 候选收集
      （用户配置 > PATH > 常见安装位置，Windows/macOS/Linux 分支；
      仿 AdbLocator 形态，纯文件系统查询）
- [x] 8.3 `infra/process.rs`：`spawn_streaming_env`（环境变量注入通道，
      原 spawn_streaming 委托实现行为不变）+ `ProcessHandle::id()`（unix）
      + `request_graceful_exit`（Windows: FindWindowW 标题查找 +
      PostMessageW(WM_CLOSE)；unix: extern 自声明 kill SIGINT，零新增依赖）
- [x] 8.4 `services/scrcpy_service.rs`：ScrcpyService（Root 长驻 Entity，
      EventEmitter）——多设备会话管理（HashMap<serial, ScrcpySession>）、
      启动（build_args + spawn_streaming_env 注入 ADB=<项目选定 adb>，
      D-029：scrcpy 5.x 无 --adb-path 参数，不注入会用自带 adb 37.0.4 与
      项目 adb 37.0.1 版本冲突触发 Server 反复重启，KI-002 红线；
      同 serial 重复启动拒绝；录屏目录预创建）、停止（WM_CLOSE 优雅退出
      D-030：会话保留等待 Exit 统一移除，stop_requested 区分「用户停止」
      与「直接关窗口」文案；失败回退 kill 并如实提示录屏可能不完整）、
      会话流消费（stderr 尾部收集 + Exit 代际号防竞态；录屏会话校验
      mp4 moov 完整性，缺失如实警示不冒充成功；异常退出中文解释+原始
      stderr 保留尾部 3 行）、on_device_disconnected（disconnect_handled
      标记幂等——observe 在设备「离线→移除」触发多次）、Drop 即 kill
      全部会话（约束 3.4-5）
- [x] 8.5 `ui/pages/scrcpy.rs`：ScrcpyView 实体页（D-014 形态）——
      scrcpy 状态行（路径/版本，未检测到时红色警示 + 「设置…」按钮跳设置页）、
      参数区（分辨率上限 不限/1920/1280/1024/720、码率 默认8M/16M/4M/2M、
      帧率 不限/60/30、只读投屏 Switch、同时录屏 Switch——用户确认的原生
      -r 形态：投屏窗口+录制同进程，落地 export_dir 命名复用
      recording_file_name；全部变更即持久化 config [scrcpy]）、
      当前设备操作区（开始投屏/停止投屏）、活跃会话列表（serial/参数摘要/
      已运行时长 1 秒展示性 tick/单独停止按钮）、状态消息条；
      布局 1280×800 实测不塌缩（KI-025 纪律）
- [x] 8.6 设置页 scrcpy 区块（复用 ADB 区块形态）：当前路径+版本、
      候选列表、手动指定输入框（keyed state）、重新自动检测、
      Apache-2.0 许可声明（仅集成官方可执行程序，© Genymobile）
- [x] 8.7 Root 接线 + config：start_scrcpy_detection（异步探测版本，
      同 ADB 检测模式）+ apply_scrcpy_detection + apply_manual_scrcpy_path
      + set_scrcpy_params；ADB 检测完成后 set_adb_path 同步给
      ScrcpyService（D-029 注入源）；DeviceService observe 回调增加
      scrcpy 断开联动清理（活跃会话中设备不再在线即兜底 kill）；
      scrcpy_view 懒创建 + select_device/set_export_dir 三路同步；
      RootSnapshot 增加 scrcpy_info/config_scrcpy_path；config 新增
      scrcpy_path + [scrcpy]（ScrcpyConfig，serde default 兼容旧配置）；
      pages/mod.rs Scrcpy 分支改占位防御
- [x] 8.8 编码前真机预采样（本机 D:\app\scrcpy-win64-v3.2\）：
      **目录名 v3.2 但实际版本 scrcpy 5.1**（SDL 3.4.22/avcodec 63）；
      --help 核对全部所用参数（-s/-m/-b/--max-fps/-r/-n/--window-title）；
      **确认无 --adb-path 参数**（开发计划记载基于旧版，v5.x 指定 adb 的
      唯一途径是 ADB 环境变量）；手动 SIGINT 收尾预采样（moov 在文件头、
      87589 字节完整）

## 第八阶段返工记录（2026-12-19，实测中发现并当日修复）

- [x] S1 **停止投屏改 WM_CLOSE 优雅退出（D-030）**：首版 stop 直接 kill
      scrcpy 进程，真机实测录屏 mp4 moov 完整性 **false**（786480 字节
      废文件）——与 D-027 screenrecord 同理，muxer 不收尾。排查中确认
      GenerateConsoleCtrlEvent 不可用（本应用是无控制台 GUI 进程，无法向
      子进程控制台投递 Ctrl+C）；改为向 scrcpy 窗口投递 WM_CLOSE
      （--window-title 指定的唯一标题 FindWindowW 查找，等同用户点窗口
      关闭按钮，SDL 走完整退出流程）。修复后实测：退出码 0、moov 完整性
      **true**（debug 1277056 字节 / release 1238906 字节两样本）。
      会话移除统一移到流消费 Exit 分支（与 TransferCenter 终态语义一致），
      stop_requested 标记区分「用户停止」与「直接关窗口」的状态文案。
- [x] S2 **断开清理幂等**：DeviceService observe 在设备「离线→移除」时
      触发两次，「设备断开，scrcpy 会话已终止」日志重复。disconnect_handled
      标记保证 kill/日志/事件只做一次（kill 本身幂等）。

## 第八阶段真机实测记录（2026-12-19，Windows，debug + release 双构建，
172.16.14.9:5555 = rk3568/Android 11 与 172.16.14.18:5555 = yilaidun13，
KI-011 验证纪律全程零 panic；实测期间前台有他人程序持续抢占焦点，
点击验证改用 TOPMOST 置顶 + WM_MOUSEWHEEL 直发窗口等抗抢占手段）

1. **检测与选定**：启动日志「已选定 scrcpy：D:\app\scrcpy-win64-v3.2\scrcpy.exe
   （版本 5.1）」；设置页 scrcpy 区块渲染（当前路径+版本/候选列表/
   手动指定输入框，OCR 确认）。
2. **启动投屏**：点击「开始投屏」→ scrcpy 进程拉起、窗口出现且标题
   「ADB Desk 投屏 - 172.16.14.9:5555」（--window-title 生效，Win32 API
   复查）→ 页面「活跃投屏会话（1）」+ 参数摘要「只读」+ 已运行时长走动
   （OCR 确认 00:05 → 04:08 连续）。
3. **ADB 环境变量生效（D-029，KI-002 红线验证）**：投屏启动前后
   adb server PID **19476 不变**（前一天 9:32 启动的 Server 未被重启），
   设备列表无扰动——scrcpy 未使用其自带的 adb 37.0.4。
4. **多设备同时投屏**：.18 与 .9 各启动一路 → 活跃会话（2）、两个
   scrcpy 进程、两个窗口标题分别带各自 serial；单独停止互不影响。
5. **停止投屏（WM_CLOSE 优雅退出）**：日志「已向窗口…投递 WM_CLOSE」→
   scrcpy 退出码 0 → 会话自动移除（流消费 Exit 驱动）→ 进程清零。
6. **同时录屏 + moov 完整性（D-030 核心验证）**：开启「同时录屏」→
   启动（参数摘要「只读 · 录屏中」）→ mp4 实时增长（524336 → 1048624
   字节）→ 停止 → 日志「录屏文件校验：…（1277056 字节，moov 完整性
   true）」→ 页面状态「投屏已停止：…（运行 115 秒，录屏已保存（文件完整））」；
   release 构建同路径复验（61.7 秒会话，1238906 字节，moov true）。
   对照：首版 kill 停止的产物 moov false（S1 返工依据）。
7. **设备断开清理**：投屏中 adb disconnect → 日志「设备断开，scrcpy
   会话已终止」→ scrcpy 退出码 1 → 中文异常消息 + 原始 stderr 尾部保留
   （"WARN: Device disconnected"）→ 录屏文件如实标记「可能不完整（缺 moov）」
   → scrcpy 进程清零、应用存活零 panic；幂等修复后日志单条。
8. **WM_CLOSE 退出零残留（约束 3.4-5）**：投屏进行中（含录屏）直接关闭
   应用 → Drop kill 全部会话 → adb-desk 与 scrcpy 进程**双双清零**
   （debug 构建实测；对照 KI-016 强杀边界不变）。
9. **1280×800 布局回归**（KI-025 纪律）：release 构建窗口调至 macOS
   默认尺寸 → 状态行/参数行/操作区/会话列表/状态消息全部正常渲染
   （OCR 逐项确认），无塌缩。
10. 测试 105/105 通过（第八阶段新增 8 个：参数组装默认/全量/多设备
    serial/参数摘要/版本解析/窗口标题与 argv 一致/路径 key 规范化/
    可执行文件名按平台）；debug/release 零警告。
11. 测试产物清理：本地 mp4/png 全部删除、设备端两台 /data/local/tmp
    无 scrcpy/adbdesk 残留、config 还原（theme_mode=system、
    selected_device=.9、窗口 1484×801 @329,162、[scrcpy] no_control=false
    record=false）、shots 目录删除。

第八阶段未实现项：投屏窗口内嵌视频流（第二阶段另行立项，见
DEVELOPMENT_PLAN「后续」）、scrcpy 其余高级参数（摄像头/OTG 等）、
--record 独立录制模式（无窗口纯录制，当前为投屏+录制同进程，
用户确认形态）。

## 第九阶段 Windows Release 性能实测记录（2026-12-19，Release 构建
`target/release/adb-desk.exe`，35.9MB，两台真机 172.16.14.9/.18 在线，
开发机 4 逻辑核；全程 KI-011 纪律：零 panic；前台被他人程序持续抢占，
交互驱动改用 PostMessage 直发窗口（KI-027 纪律，不依赖焦点））

**1. 冷启动时间（进程创建 → 主窗口可见+响应，3 次）：**
770ms / 622ms / 720ms（含 ADB 检测+scrcpy 版本探测+track-devices
启动的全部异步初始化；窗口就绪判定 = MainWindowHandle 非零且 Responding）。

**2. 空闲基线（设备管理页，两台真机在线，90 秒采样×18 点）：**
- WorkingSet 52.6MB **全程零增长**（first=last=max=52.6）；
- CPU 平均 0.28%（4 核归一）；线程 15；句柄 379；
- adb 子进程 1 个（track-devices 长驻监听，符合设计）。

**3. 10 万条日志（Logcat 页，设备端 log 命令多路并行灌入）：**
- 状态栏「接收 101098 ｜ 显示 100000 ｜ 缓存上限 100000 ｜ 溢出丢弃
  1098」——数字精确闭合（101098−1098=100000），有界缓存 Release 复核
  通过；离开页面日志「累计 113924 行，丢弃 13924 行」同样闭合；
- 灌入过程 WS 52.6 → 109.2MB（峰值 110.9MB，10 万条 Arc<LogEntry> +
  过滤/高亮结构），停止会话后回落至 65.1MB（缓存正确释放 45.8MB）；
- 10 万条满载滚动 8 轮：Responding=true、列表区像素位移确认滚动生效、
  线程 15 不变、零 panic；
- 采集期间 CPU 累计 97.8s/约 21 分钟运行（含解析+过滤+虚拟列表渲染）。

**4. 10 万文件条目列表（文件管理页本地栏）：**
- 数据源：本地构造 `D:\tmp\adbdesk_perf_100k`（10 万个 1 字节文件，
  **真机无此规模目录，本地构造数据，如实标注**；遍历路径与真机目录
  完全同构 list_local_dir → 虚拟列表）；
- 状态栏「100000 项」；加载秒级（点击跳转到列表可交互 <6s，含 10 万
  文件 stat）；WS 66.6 → 87.6MB（峰值 91.1，+24.5MB 为 10 万 LocalEntry）；
- 满载滚动 10 轮 Responding=true、零 panic。

**5. 多设备与双设备同时投屏：**
- 8 个页面全量轮巡（设备/文件/Logcat/应用/终端/截图/scrcpy/信息，
  每页停留 2s）后 WS 89.6MB、句柄 400、零 panic——各页面懒创建+
  离开清理机制下内存平稳；
- scrcpy 双设备同时投屏（.9 + .18，均含 -r 录屏）60 秒采样×12 点：
  adb-desk 自身 WS 90.9 → 90.8MB **零增长**、CPU 0.71%（投屏解码在
  scrcpy 进程侧：两进程各 44.5/53.5MB 属 scrcpy 自身开销，与本应用
  无关）；停止两路会话均 WM_CLOSE 优雅退出（退出码 0）、scrcpy 进程
  清零、录屏文件 moov 校验通过。

**6. 长时间运行（设备信息页 1 秒自动刷新 = 持续采集负载，30 分钟
采样×60 点 + 独立复核采样 14 点）：**
- WS：59.1（起点）→ 62.6MB（30 分钟终点），最大 63.4MB——**增长
  3.5MB 后平台期稳定**（12 分钟独立采样序列 61.5/61.8/62.9/62.9/
  62.6/62.8/62.6/62.6/63.0/62.1/62.2/62.2/62.5/62.7 证实无单调增长
  趋势，判定无泄漏）；
- 期间完成 911 次动态信息采集（meminfo/df/battery/net-dev/ps -A 等
  8 类命令 ×911 轮），CPU 平均 0.87%（4 核），线程 20 → 15（启动期
  临时任务收敛），句柄 399 → 389 稳定；
- 零 panic、零卡死（Responding 全程 true）。

**7. 资源释放终检：**
- WM_CLOSE 正常退出：adb-desk 进程退出、scrcpy 零残留、本次会话拉起
  的 adb 子进程（logcat/track-devices/screenrecord pull 等）全部消失；
  共享 adb server（PID 19476，前一天启动）全程未被扰动（约束 3.1-9）；
- 冷启动计时测试用 Stop-Process -Force 强杀 3 次，留下 3 个孤儿
  track-devices adb 进程——**符合 KI-016 已知边界**（外部强杀绕过
  Drop，非缺陷；正常关闭路径零残留如上）。

**基准汇总（Release/Windows/4 核/两台无线真机）：**

| 指标 | 实测值 |
|---|---|
| 冷启动（窗口可交互） | 622~770ms |
| 空闲 WS / CPU / 线程 | 52.6MB / 0.28% / 15 |
| 10 万条日志 WS 峰值 | 110.9MB（停止后释放至 65.1MB） |
| 10 万文件条目 WS 峰值 | 91.1MB |
| 双设备投屏时应用 WS/CPU | 90.8MB 零增长 / 0.71% |
| 30 分钟长跑 WS 漂移 | +3.5MB 后平台期（无泄漏趋势） |
| 长跑 CPU（1 秒采集周期） | 0.87%（4 核归一） |

macOS 跨平台验证：**待用户具备条件后执行**（本机无 macOS 环境；
第六阶段 M1~M5 适配项已双平台验收，第七/八阶段新代码的平台相关点
已在编码时按 KI-025 纪律处理：布局 1280×800 回归通过、reveal 文件
管理器/优雅退出/SIGINT 均有 macOS 分支、路径处理用 std 跨平台 API；
待真机复验项清单见 DEVELOPMENT_PLAN 第九阶段）。

测试产物清理：D:\tmp\adbdesk_perf_100k 已删除、录屏/截图测试文件已删除、
设备端 /data/local/tmp 无残留、config 还原（selected_device=.9、窗口
1484×801 @329,162、[scrcpy] record=false、theme_mode=system）。

## 第十阶段已完成任务（2026-12-21）

依赖选型（D-031，新增 3 个直接依赖——核查确认 gpui 原生 http_client 无
真实网络实现、reqwest 仅 wasm 目标编译，原生树无任何 HTTP/TLS 栈，
无法零依赖实现 HTTPS）：
- `ureq 3`（阻塞式，default-features=false + rustls-no-provider +
  rustls-webpki-roots + gzip + json）——**不引入 tokio**（D-003/总指令），
  阻塞调用跑在 gpui 后台执行器（与 Logcat 导出既有模式同构）；
- `rustls 0.23`（ring 后端显式安装）——避开 ureq 默认 rustls feature
  拉入的 aws-lc-rs（CMake/NASM 重型构建，实测后移除）；
- `serde_json`/`percent-encoding`/`url`——均已在依赖树中（gpui/url 传递
  引入），显式声明零新增编译量（D-017 先例）。
- 编码前 TLS 链路风险验证（临时 example 实测后删除）：公网 HTTPS GET 200、
  POST JSON 中文与 Authorization 头回显正确、1s 超时精准 1007ms、明文 HTTP 200。

- [x] 10.1 `domain/api_debug.rs`（纯函数+单测 21 个）：HttpMethod 七种、
      AuthKind（None/Basic/Bearer/ApiKey 含 header/query 两种位置）、
      BodyKind（None/Json/Raw/FormUrlencoded/Multipart）、KvItem（enabled
      开关）、ApiRequest、build_url（Query 追加+百分号编码+已有 query 续接+
      无 scheme 补全+中文报错）、auth_headers/auth_query_param、
      base64_encode（自实现，RFC 4648 测试向量验证）、encode_body 四形态
      （multipart 手写 RFC 7578 CRLF boundary）、validate_json、
      **format_json 保序美化**（自实现递归下降：serde_json 默认 BTreeMap
      会重排键，调试场景不可接受；数字/字符串原文拷贝保精度）、
      classify_content（Content-Type 优先+内容嗅探）、敏感头脱敏
      （9 项白名单+mask_value 首尾3字符）、EnvVar/ApiEnv+substitute_vars
      （{{name}} 未定义原样保留）、Cookie/CookieJar（Set-Cookie 解析含
      Domain/Path/Max-Age/Expires/Secure/HttpOnly、域后缀+路径前缀匹配、
      过期剔除、host-only 语义）、ApiRecord/status_group、export_har
      （HAR 1.2，脱敏头）
- [x] 10.2 `services/api_debug_service.rs`：ApiDebugService（Root 长驻
      Entity，EventEmitter）——rustls ring provider 启动安装（Once）、
      send（变量替换→JSON 校验→ApiKey query 并入→URL 组装→头组装
      （Cookie 回送+认证头防用户覆盖+Content-Type 自动补）→后台执行器
      阻塞 ureq→代际号防旧结果竞态）、软取消（D-031：丢弃结果+超时内
      自然结束，UI 立即恢复，如实标注）、http_status_as_error(false)
      （4xx/5xx 按响应展示，Postman 同语义）、超时（1~300s 钳制）/
      重定向（max_redirects 0~50）、Cookie 自动收集回送、响应体 10MB
      上限截断、错误中文化（超时/连接拒绝/重置/DNS 分类+原文保留，
      约束 3.3-5）、历史有界 100 条（头脱敏存储、Body 截断 100KB）、
      收藏（同 URL+方法去重）、环境 CRUD、持久化独立 JSON 文件
      api_debug.json（config 同目录；历史含 Body 不进 TOML）
- [x] 10.3 `ui/pages/api_debug.rs`：ApiDebugView 实体页（D-014 懒创建）——
      自有设计语言（总指令 2.3，未复制 Postman）：顶部方法下拉+URL+
      发送/取消；请求区 5 Tab（Params/Headers/Body/认证/设置）；KV 行
      启用开关；Body 编辑器 Textarea（JSON/Raw）+表单行+multipart 行
      （文件名可选）；认证四形态（密码类输入 masked+明文切换钮）；
      响应区概要行（状态码着色/分组/耗时/大小/内容类型/截断标记）+
      3 Tab（美化 JSON/原始/Headers）+复制+收藏+「显示敏感」脱敏开关
      （仅内存态）；右栏历史/收藏/环境三 Tab（点击回填编辑器、星标
      收藏、HAR 导出、清空二次确认；环境行选择+变量编辑+应用）；
      Cookie 面板（设置 Tab：条目列表+清空）；输入变更经 subscribe_in
      Change 事件同步 draft；编辑器重建只在事件回调（KI-012）；
      布局左栏 min_w(380px)+右栏固定 320px（1280 实测无塌缩）
- [x] 10.4 Root 接线 + pages/mod.rs：api_debug_service 长驻 + api_debug_view
      懒创建；ModulePage::ApiDebug（导航 8→9 项，Braces 图标青绿配色）；
      占位防御分支

## 第十阶段真机实测记录（2026-12-21，Windows，debug 构建，
本地测试服务器（HttpListener 127.0.0.1:18080，零依赖）+ 公网 httpbin.org，
KI-011 纪律全程零 panic；共用机器焦点抢占严重，交互驱动按 KI-027 纪律
改用 PostMessage 直发+剪贴板粘贴+持久化文件断言）

1. **GET + Query**：`/get?a=1&b=hello` → 200/11ms/JSON 分类，服务端回显
   query 正确；URL 输入经剪贴板粘贴链路（Ctrl+A/Ctrl+V）实测可用。
2. **POST + JSON Body（中文）**：服务端回显 `method:POST、
   contentType:application/json、Content-Length:34`——恰为
   `{"name":"测试中文","value":42}` 的 UTF-8 字节数（9+12+13），
   中文 Body 编码正确（PowerShell 控制台乱码为 GBK 显示问题，
   落盘 JSON 复核为 UTF-8 正常）。
3. **Basic 认证端到端**：user/pass → 测试服务器校验 base64 解码 →
   200 `{"authenticated":true,"user":"user"}`；存储的历史记录中
   Authorization 头为 `Bas***XNz`（**脱敏存储生效**，10.5）。
4. **Cookie 管理往返（10.3）**：`/set-cookie`（Set-Cookie: testcookie=hello123）
   → cookie_jar 持久化确认 → 后续请求自动携带 →
   `/check-cookie` 服务端回显 `{"cookie_header":"testcookie=hello123"}`；
   设置 Tab Cookie 面板渲染条目+清空按钮；POST 请求头中
   `Cookie: testcookie=hello123` 自动回送确认。
5. **404/HTML/重定向**：404 状态码如实记录（不弹错误，http_status_as_error
   语义）；`/html` 分类 Html；`/redirect`（302→/get）自动跟随返回 200。
6. **公网 HTTPS**：`https://httpbin.org/get?https=1` → 200/917ms/JSON
   （rustls+ring+webpki-roots 全链路经服务层复验）。
7. **取消（软取消语义）**：`/slow`（5s 延迟端点）发送中点击取消 →
   日志「API 请求已取消（代际 14）」→ UI 立即恢复 → 2 秒后飞行中请求
   自然完成，日志「API 请求结果已丢弃（代际不符：13）」——**不入库**，
   历史记录无该条（D-031 取舍如实落地）。
8. **环境变量替换**：创建「环境 1」+ 变量 host=127.0.0.1:18080 →
   URL 输入 `http://{{host}}/get?var=1` → 发送日志显示替换后完整 URL
   `http://127.0.0.1:18080/get?var=1`（未定义变量原样保留由单测覆盖）。
9. **历史/收藏/回填**：历史 17 条（新在前，含方法/状态码/耗时/时间戳/URL，
   失败记录含中文错误）；点击历史行 → 编辑器完整回填（方法 POST +
   URL /basic + Basic 认证字段）；星标收藏 → favorites 持久化 1 条
   （同 URL+方法去重）。
10. **持久化跨重启**：WM_CLOSE 重启 → 日志「API 调试服务创建：历史 17 条，
    收藏 1 条，环境 1 个」（api_debug.json 恢复）。
11. **1280×800 布局回归**（KI-025 纪律）：窗口调至 macOS 默认尺寸，
    左栏/右栏/Tab/按钮全部正常渲染无塌缩（OCR 逐项确认）。
12. **退出零残留**：WM_CLOSE → adb-desk 进程退出；测试服务器（独立
    PowerShell 进程）人工停止、端口释放确认；应用运行期 WS 72.8MB/
    线程 17（含 17 条历史+响应在内存，与空闲基线 52.6MB 差值合理）。
13. 测试 126/126 通过（第十阶段新增 21 个 domain 单测）；debug/release
    零警告；aws-lc-rs 已从依赖树移除（cargo tree -i 确认 ring 后端）。
14. 测试产物清理：api_debug.json（测试数据）删除、测试服务器进程终止、
    shots 目录删除、config 还原（窗口 1484×801 @329,162、selected_device=.9、
    theme_mode=system）。

第十阶段未实现项：multipart 二进制文件字段（当前仅文本值；文件上传
形态待需求明确）、请求集合/目录组织（当前扁平历史+收藏）、响应体
二进制预览（Hex/图片）、cURL 导入导出、WS/SSE。

## 第十一阶段 M1+M2 已完成任务（2026-12-21，用户确认三决策：
批准 rcgen+httparse 依赖（D-032）；Root 模式本阶段只做 tcpdump 被动
抓包（D-033）；M1+M2 一起实施验收——M1=Standard 明文 HTTP 代理、
M2=HTTPS CONNECT MITM；M3 MQTT、M4 Root tcpdump、M5 导出整合后续实施）

依赖（D-032，均经用户批准）：
- `rcgen 0.14`（default-features=false + ring + pem）——本地 CA 生成/
  持久化/按 SNI 动态签发叶子证书（ECDSA P-256，显式避开 aws-lc-rs）；
- `httparse 1`——零依赖 HTTP 头解析（请求/响应，流式累积）；
- `webpki-roots 1`、`async-channel 2`——已在依赖树中（第十阶段 D-031
  rustls 链路 / gpui smol 传递引入），显式声明零新增编译量。

- [x] 11.1 `domain/net_capture.rs`（纯函数+单测 13 个）：统一数据模型
      CaptureRecord（serde 外部标签枚举：Http/Tls/Mqtt）、HttpCapture
      （Timestamp/Method/URL/Host/Path/请求响应 Headers+Body/Status/
      Duration/大小/CaptureMode/DecryptStatus/is_https/client_addr）、
      TlsMeta（SNI/目标/时长/TLS 版本/证书主体/note——只含合法元数据）、
      MqttCapture（M3 用，模型先就位）、DecryptStatus 七分类（已解密/
      未解密/证书不受信任/Pinning 失败/未经过代理/握手失败+label()）、
      CaptureMode（代理/抓包）、httparse 解析头（REQUEST_HEAD_LIMIT
      64KB）、rebuild_url（绝对形态重建，**保留非标端口 authority**——
      集成测试发现的 502 bug 修复+回归测试）、mask_capture_headers
      （Authorization/Cookie/X-Api-Key 等敏感头「首3***尾3」脱敏，
      与第十阶段 api_debug 同规则）、CaptureFilter（keyword/method/
      status/mode/decrypt/kind 六维过滤）、导出（export_json_diagnostic
      原始记录全保真 / export_capture_har HAR 1.2 仅 HTTP 语义）
- [x] 11.2 `services/cert_authority.rs`（单测 4 个）：CertAuthority——
      load_or_create 持久化到 config 目录（adb-desk-ca.crt/.key，PEM）、
      CA 固定 CN「ADB Desk Network Monitor CA」（重启复用同一 CA）、
      sign_leaf 按 SNI 签发叶子（ECDSA P-256，缓存 256 条 LRU 防膨胀）、
      impl rustls ResolvesServerCert（TLS 服务端动态证书）、
      base64/pem 解析自实现（零新增依赖）
- [x] 11.3 `services/proxy_service.rs`（集成测试 3 个）：ProxyServer——
      **独立 std 阻塞线程**（accept + 每连接一线程，不占 gpui smol
      执行器；MAX_CONCURRENT_CONNS=64 背压）、绑定 0.0.0.0:随机端口
      （设备经局域网 IP 连入，实测核查发现绑回环设备永远连不上）、
      明文 HTTP 代理（绝对 URL 重建 origin-form 转发、逐跳头剥离、
      Content-Length/chunked/EOF 三形态读体、MAX_BODY 32MB）、
      CONNECT MITM（rustls ServerConnection+StreamOwned 阻塞流、
      CA 动态签发、keep-alive 循环、上游 rustls 客户端 webpki-roots
      验证）、握手失败按错误分类（UnknownCA/BadCertificate alert →
      证书不受信任；其余 → 握手失败）只记元数据**绝不伪装明文**、
      记录经有界 async-channel send_blocking 回传（满则阻塞代理线程=
      天然背压）、IO_TIMEOUT 30s（取消后连接自然结束）、Drop 即 stop
- [x] 11.4 `services/network_monitor_service.rs`（单测 3 个）：
      NetworkMonitorService（Root 长驻 Entity，EventEmitter Changed）——
      start：ensure_ca → local_ip_for_device（UdpSocket connect 技巧算
      本机对设备可达 IP，8.8.8.8 回退）→ ProxyServer::start → 消费任务
      （代际号防旧会话竞态）→ 异步 ADB 读原代理值+`settings put global
      http_proxy <ip:port>`；stop：代际号+停代理+**异步恢复原代理**
      （空/null 归一化为 `:0`）；on_device_disconnected 联动停止；
      probe_capability（su -c id / which tcpdump,iptables,ip6tables,nft /
      ip -o link show → DeviceCapability，为 M4 Root 模式预探测）；
      有界缓存 RECORD_BUFFER_LIMIT=5000（溢出丢最旧+计数）、
      CHANNEL_CAPACITY=512、https_decrypted/tls_not_decrypted 分类统计、
      export_ca_cert
- [x] 11.5 `ui/pages/network_monitor.rs`：NetworkMonitorView（D-014 懒
      创建）——工具栏（开始监控/停止/CA 证书引导对话框含 Android 安装
      四步+导出/导出诊断 JSON+HAR（同目录同名双文件）/清空/探测 Root
      能力/状态行）、**能力边界横幅**（总指令 5.3：仅遵循系统代理的
      HTTP 栈流量；原生 socket 不经代理；Android 7+ 应用默认不信任用户
      CA；Pinning 与 HTTP/3/QUIC 无法捕获）、过滤行（关键词+协议类型+
      解密状态下拉+统计条：共 N/缓存/溢出丢弃/活跃连接/已解密/未解密）、
      虚拟列表（ListState：图标+方法状态+URL+耗时+大小或解密状态）、
      详情面板 420px（HTTP：概要+请求/响应 Tab+Headers 带「已脱敏」
      标注+JSON 自动美化+复制；TLS：元数据视图+「加密内容不会伪装成
      明文」声明；MQTT：M3 就位）、1280 宽度布局实测无塌缩
- [x] 11.6 Root 接线 + pages/mod.rs + main.rs：ModulePage::NetworkMonitor
      （导航 9→10 项，Network 图标蓝绿配色）；设备断开联动监控停止
      （observe 回调检查在线状态）；select_device/set_export_dir 同步；
      main.rs 启动安装 rustls ring provider（先于任何 TLS 使用）
- [x] 11.7 DECISIONS：D-032（rcgen+httparse 批准理由与选型）、
      D-033（Root 模式本阶段只做 tcpdump 被动抓包——真机探测发现设备
      iptables 已有 AFWall+ 类规则链（oem_nat_pre/fw_OUTPUT），透明
      代理改规则风险高；被动抓包零侵入，M4 实施）

## 第十一阶段 M1+M2 真机实测记录（2026-12-21，Windows，debug 构建，
真机 172.16.49.95:5555（Android 11）+ 本地 HttpListener 测试服务器
127.0.0.1:18099 + 公网 www.baidu.com/qq.com/163.com，KI-011 纪律
全程零 panic；共用机器焦点抢占严重，UI 自动化按 KI-027 纪律：窗口移
副屏+TOPMOST+PostMessage 直发点击+OCR（Windows.Media.Ocr）断言）

1. **页面渲染**：导航第 10 项「网络监控」进入；能力边界横幅、工具栏
   五按钮、过滤行（关键词+协议+解密状态）、统计条（共 0/缓存 0/溢出
   丢弃 0/活跃 0/已解密 0/未解密 0）、空态提示、详情面板全部 OCR 确认。
2. **启动监控 → 设备代理设置**：点「开始监控」→ `adb shell settings get
   global http_proxy` = `172.16.14.212:62937`（本机局域网 IP+随机端口）；
   `netstat` 确认 `0.0.0.0:62937 LISTENING`（PID=应用）；UI 状态行
   「监控中：设备 … 全局代理已指向 …（原值将在停止时恢复）」。
3. **M1 明文 HTTP**：桌面 curl `-x http://127.0.0.1:62937` GET/POST
   经代理 → 200 透传；UI 列表 3 条记录（方法/状态/URL/耗时/大小）；
   详情面板：Headers 全列+Body 区+「采集：代理 解密：已解密 客户端
   127.0.0.1:53045」。POST 中文 JSON 请求体由集成测试覆盖（字节级
   相等断言）。
4. **敏感头脱敏**：带 Authorization/Cookie/X-Api-Key 的请求 → 详情与
   导出中均为 `Bea***ure`/`ses***min`/`my-***123` 带「已脱敏」标注
   （总指令 5.9）。
5. **设备端真实流量**：设备内 `printf … | nc 172.16.14.212 62937` 经
   全局代理发 HTTP 请求 → 200 响应回传；UI 记录客户端地址
   `172.16.49.95:34102`（真实设备 IP）——**设备→代理→上游全链路通**。
6. **M2 MITM 解密**：openssl s_client 经代理 CONNECT www.baidu.com，
   `-CAfile` 信任导出的 CA → 证书链 `depth=1 CN=ADB Desk Network
   Monitor CA`（CA 动态签发 www.baidu.com 叶子）→ 200 OK 17143 字节
   真实响应回传；UI 记录 `https://www.baidu.com/` 已解密（74ms/请求
   18B/响应 167KB），统计「已解密 1」。qq.com 经代理响应与直连逐字节
   对照一致（Server: tRPC-Gateway + code:403 为腾讯真实网关行为，排除
   串流误判）。
7. **M2 不信任 CA → 分类修复**：openssl `-verify_return_error` 收到代理
   证书即中止（error 19 self-signed）→ 代理捕获 TLS 元数据记录（SNI/
   目标/TLSv1.3/4ms/note「received fatal alert: UnknownCA」）+详情
   「加密内容不会伪装成明文」声明；统计「未解密 1」。**实测暴露分类
   bug**：rustls alert 文本 `UnknownCA` 无空格，旧 `contains("unknown
   ca")` 永不匹配 → 误归「握手失败」；修复 is_cert_trust_error 匹配
   `unknownca/badcertificate/certificateunknown`（归一化去空格）+
   回归测试（tls错误分类_未知ca_alert归为证书不受信任）；重建后复验：
   www.163.com 同场景 → 详情解密状态「证书不受信任」、note「客户端
   拒绝代理证书（可能未安装 CA 或证书校验失败）」——七分类如实落地。
8. **CA 证书导出**：引导对话框四步安装说明+「本 CA 仅在本机生成与使用，
   私钥不会离开这台电脑」；导出文件与持久化 CA 字节级一致（openssl
   x509 验证 subject/issuer=CN=ADB Desk Network Monitor CA）。
9. **诊断导出**：「导出诊断」→ 系统另存为对话框（应用模态，pid=应用
   进程）→ 保存 nm_export_ok.json（29557B）+同名 .har（33131B）双文件；
   JSON 为原始记录全保真（serde 标签枚举），HAR 7 entries 含
   `_captureMode=代理`/`_decryptStatus=已解密` 扩展字段；敏感头在两种
   导出中均脱敏。
10. **探测 Root 能力**：状态栏显示 `Root 能力（172.16.49.95:5555）：
    su✓ tcpdump✓ iptables✓ ip6tables✓ nft✗ 接口[dummy0,eth0]`——与
    手动 adb 探测结果完全一致（Magisk uid=0 / tcpdump 4.9.2 /
    iptables 存在 AFWall+ 类规则链），M4 被动抓包前提确认。
11. **停止监控 → 代理恢复**：点「停止」→ `settings get global
    http_proxy` = `:0`（设备默认无代理态，原值 null 归一化）；netstat
    确认监听端口释放（仅 TIME_WAIT 自然消退）；UI 状态「监控已停止，
    设备 … 代理已恢复」；已捕获记录保留可查（共 8 条，已解密 2/
    未解密 1——统计与明细一致）。
12. **1280×800 布局回归**（KI-025）：窗口调至 1280×800，工具栏/过滤行/
    列表/详情面板/统计条全部正常渲染无塌缩（OCR 逐项确认）。
13. **退出零残留**（两轮）：WM_CLOSE → 进程退出、无残留监听端口、
    设备代理 `:0`；第二轮带监控中记录退出同样零残留（ProxyServer Drop
    即 stop + 设备断开联动双保险）。
14. 测试 149/149 通过（第十一阶段新增 23 个：domain 13 + CA 4 +
    proxy 集成 3 + monitor 服务 3）；debug 构建零警告。
15. 测试产物清理：shots/ 截图与脚本删除、mini 服务器进程终止、
    Downloads 导出证书删除、target/debug 测试导出文件删除、config
    还原（selected_device=172.16.49.95:5555 保留用户现状）。

第十一阶段 M1+M2 未实现项（后续里程碑）：M3 MQTT 代理与报文解析
（模型/类型已就位）、M4 Root tcpdump 被动抓包（能力探测已就位，
D-033）、M5 过滤导出打磨与第十/十一阶段基础设施整合（第十二阶段）。
已知边界（非缺陷，UI 已明示）：全局代理不保证所有 App 遵循；原生
socket/直连 TCP 不经代理；Android 7+ 生产应用大多不信任用户 CA →
HTTPS 只记元数据；Pinning/HTTP3/QUIC 无法捕获。
macOS 验证待用户具备条件后合并执行（与第八/九/十阶段遗留一致）。

## 第十一阶段返工 R1（2026-12-22，用户真机使用反馈两点）

**反馈 1：详情 Body 乱码（最关心的响应体不可读）。** 定位四个叠加根因：
① chunked 分帧字节（十六进制块长行）直接混进记录文本，旧「字节模式找
终止块」判定会被 body 内恰好出现的 `\r\n0\r\n\r\n` 误判提前截断；
② `Content-Encoding: gzip` 压缩体未解压（此前 curl/openssl 手工测试不带
Accept-Encoding 故未暴露，真实 App 请求普遍带 gzip——M1+M2 验收漏测项）；
③ `charset=GBK` 页面按 UTF-8 有损转换即乱码；④ 二进制体（图片等）伪装
成文本。修复（D-034，flate2+encoding_rs 均已在依赖树显式声明，零新增
编译量；**依赖批准询问已发出但用户未答复，按既有 D-017 先例自主决策，
验收时可否决回退**）：
- domain/net_capture.rs：`ChunkedDecoder` 增量帧解析（O(n)，块长驱动，
  内容不影响判定）+ `decode_http_body` 解码链（解帧→gzip/deflate 解压
  （Brotli 不支持则如实标注）→声明 charset/UTF-8/GBK 回退解码→二进制
  诚实标注「不以文本展示」）；HttpCapture 新增 request/response_body_note
  字段（serde default 兼容）；HAR 导出补 `_requestBodyNote/_responseBodyNote`
- proxy_service.rs：记录路径改用解码结果；**转发路径全程原始 wire 字节
  不改写**（回写客户端字节与上游一致）；chunked 请求体转发解帧后以
  Content-Length 重发（Transfer-Encoding 逐跳头不转发——旧实现透传解码
  文本会损坏压缩/二进制请求体，连带修复）；响应读取支持 EOF 界定
  （HTTP/1.0 无长度声明语义）
- 新增 6 个单测：chunked 基本/增量/chunk-ext/trailer/大写块长/非法块长、
  体内伪终止序列回归、gzip 与 chunked+gzip 组合、GBK 声明与无声明回退、
  PNG 二进制标注+Brotli 不支持标注、UTF-8 透传

**反馈 2：列表左侧 URL 显示不完整、右侧详情也截断且不能复制；Body 最
重要但被 Headers 挤占，其它信息希望默认隐藏。** 修复（UI 布局返工）：
- 列表行悬停 tooltip 显示完整 URL/Topic（gpui Tooltip 组件，行 div 已有
  .id() 满足 StatefulInteractiveElement）
- 详情概要 URL 从单行 truncate 改为**换行全显**（flex_1+min_w_0 自然
  折行）+ 独立「复制完整 URL」按钮（剪贴板实证 `http://127.0.0.1:18099/
  gbk-html` 精确复制）
- 详情面板重排：**Body 区优先**（占满剩余高度、独立复制按钮、muted 底色
  代码块、解码说明标注 gzip/GBK/截断）；**Headers 默认折叠**（点击展开，
  显示条数，换记录自动收回）；默认 Tab 从「请求」改为「**响应**」
  （用户最关心响应 Body）

**返工真机复验（2026-12-22，Windows，debug 构建，真机 172.16.14.18:5555
+ 172.16.14.9:5555（SM-T500），KI-011/KI-027 纪律，进程按 PID 锁定
避免误操作用户自开实例）：**
1. 本地 HttpListener 测试服务器五类端点经代理：/gzip-json（gzip JSON
   → 详情 Body 美化显示 `"msg":"gzip-ok"` 与 items 数组）、/chunked-text
   （纯分帧 → `chunked-line-1/2` 无帧字节）、/chunked-gzip（组合 →
   `"mode":"chunked+gzip"` + 2000 字符正文完整）、/gbk-html（→「按声明
   字符集 GBK 解码」标注 + 中文标题正常显示）、/binary-png（→「二进制
   内容（image/png），72 字节，不以文本展示」诚实标注）；/plain 对照正常。
2. **真实 App 流量实证**（比模拟更有说服力）：设备 172.16.14.9 上医护
   App 的 HTTPS 请求被 MITM 解密——完整 URL 跨 4 行全显
   `https://172.16.14.10/api24/patient/...bedPreviewNursingLevelCount?
   data=%7B...%7D&deviceName=TH-E100R&sign=...`，Body 解码出
   `"result":200,"msg":"请求成功"` 中文正常；doubao App 的
   log.doubao.com/api0-normal-gl.doubao.com CONNECT 拒绝代理 CA →
   「证书不受信任」分类 + note `received fatal alert: CertificateUnknown`
   （M2 分类修复在真机真实 App 上的独立验证）。
3. Headers 折叠→点击展开（Content-Length/Content-Type charset=GBK/
   Server/Date 四头）→ 换记录自动收回；URL 复制与 Body 复制剪贴板
   字节级实证（GBK 中文 HTML 精确复制）。
4. 1280×800 布局回归（KI-025）：列表 URL 省略号截断+tooltip 补全、
   详情面板 Body 优先区/折叠 Headers/复制按钮全部正常渲染无塌缩。
5. 停止监控 → 设备代理恢复 `:0`；WM_CLOSE → 测试实例退出、监听端口
   释放、用户自开实例全程未受影响（PID 锁定纪律）。
6. 测试 155/155 通过（新增 6 个解码单测）；debug 构建零警告；新文件
   clippy 清零（matches! 宏化 + io::Error::other）。
7. 测试产物清理：shots/ 删除、mini 服务器终止、config 窗口坐标还原
   （用户实例退出会写盘，两次还原）、无 Downloads/target 残留。

**遗留说明：** tooltip 依赖真实鼠标悬停，自动化无法触发截图验证——
代码用组件库标准 Tooltip::new().build()（与 Button.tooltip 同机制），
完整 URL 的可达性已由详情换行全显+复制按钮双保险实证。

## 第十一阶段返工 R2（2026-12-22，用户真机使用反馈两点）

**反馈 1：请求 URL 的参数部分疑似乱码**（实例：`getBedNums?data=%7B%22
partition_id%22%3A4%7D&company=BL&...`）。**定性：不是乱码，是 URL 百分号
编码**（`%7B%22partition_id%22%3A4%7D` 解码即 `{"partition_id":4}`）——
但可读性诉求合理，按显示层解码处理：
- domain/net_capture.rs 新增 `decode_url_for_display`（仅 query 部分解码；
  path 不解码——`%2F` 是路径分隔语义，解码会误导；`+` 不转空格——表单
  编码语义会破坏 base64 签名等含 `+` 的值；非法 `%` 序列宽容保留）与
  `split_query_params`（拆为解码后键值对）；2 个单测（含用户实例 URL、
  中文参数、空 query、`+` 保留、path `%2F` 不解码、非法序列）
- UI 三处接入：列表行与 tooltip 显示解码 URL；详情 URL 换行全显解码版；
  **新增 Query 参数表**（逐行 `键 → 解码值`，等宽字体）；复制按钮保留
  **原始编码** URL（tooltip 明示「可直接重放」）；导出 JSON/HAR 仍存
  原始编码（保真，重放/对账不受显示层影响）

**反馈 2：只有少数接口能抓到，同一个 App 的大部分接口抓不到。** 真机
诊断（设备 172.16.14.9:5555，前台 App = com.itc.medicalcare，PID 12750，
运行于 uid=1000）：经 `/proc/12750/fd` 的 socket inode 与 `/proc/net/tcp*`、
`/proc/net/udp*` 交叉映射，**inode 级确认归属该 App** 的连接共三类：
1. **MQTT**：`172.16.14.170:1883` ESTABLISHED（inode 26270436）——MQTT
   走独立 TCP，**结构上不可能经 HTTP 全局代理**，代理模式永远看不到；
   属 M3 范围（模型与 14 类报文枚举已就位，线上解析未实现）；
2. **直连明文 HTTP**：`172.16.14.170:80` ESTABLISHED（inode 26291433）——
   **该 App 存在绕过全局代理的 HTTP 请求**（原生 socket / 显式 NO_PROXY /
   连接池复用在代理生效前建立），这正是「大部分接口抓不到」的直接证据；
   代理模式无法覆盖，只有 **M4 Root tcpdump 被动抓包**能看到（该设备
   su ✓ + tcpdump ✓，D-033 前置条件已具备）；
3. **UDP SIP 5060**（inode 26270522，LISTEN）——医护对讲语音信令，UDP
   不经 HTTP 代理，且非 HTTP/MQTT 协议，本工具当前范围外（如需支持须
   另立需求，不在第十一阶段范围）。
   另注：能抓到的部分是走标准 HTTP 栈且遵循系统代理的 HTTPS——返工 R1
   已实证该 App 的 `getBedNums` 等接口被 MITM 成功解密（URL/Body 中文
   正常），说明代理链路本身工作正常，缺的是覆盖面而非功能正确性。
   诊断时另发现该设备全局代理被第三方工具占用（172.16.13.124:57740）：
   ADB Desk 启动会覆盖、停止会**还原为该原值**（非 `:0`）——多抓包工具
   共存时行为正确，但用户需知悉两者会互相接管。

**结论与里程碑顺序建议（待用户确认）：** 按诊断证据，覆盖面缺口的两个
来源（MQTT + 绕过代理的直连 HTTP）**都能由 M4 tcpdump 被动抓包一并解决**
（M4 抓到 MQTT 字节后由 M3 解析报文），故建议**调整为 M4 先于 M3**：
M4（tcpdump 捕获 + TCP 流重组 + 明文 HTTP 解析）→ M3（MQTT 报文解析，
消费 M4 的重组流）→ M5（导出整合）。原计划 M3→M4 会让 MQTT 解析在
无数据来源的情况下先行开发（代理模式收不到 MQTT，M3 单独无法真机验收）。

**R2 真机复验（2026-12-22，debug 构建，设备 172.16.14.18:5555，KI-011/
KI-027 纪律，按 PID 锁定测试实例）：** 经代理发送与用户反馈同形态的编码
URL（`?data=%7B%22partition_id%22%3A4%7D&company=BL&device_name=TH-3100R
&sign=SIG&actioncode=ACTIONCODE`）→ 列表行/tooltip 显示解码后 URL；详情
URL 跨 4 行全显解码版；**参数表逐项解码**（data → `{"partition_id":4}`、
company → BL、device_name → TH-3100R、sign → SIG、actioncode →
ACTIONCODE）；Body 回显仍为原始编码（转发未被显示层改动，正确）；停止
监控 → 代理还原 `:0`；WM_CLOSE 零残留；157/157 测试通过、零警告。
测试期间设备真实流量并发到达导致列表行位移，改为「停止监控冻结列表后
再选中」完成验证（记录停止后保留可查，符合设计）。

**R2 追加取证（2026-12-22 下午，用户关闭其它抓包工具后复测仍抓不到
`getVisitorRecords`，root tcpdump 被动抓包实锤根因）：**
- `ss -tnp`（root）：com.itc.medicalcare（pid 12750）持有
  `172.16.14.9:56418 → 172.16.14.170:80` **ESTABLISHED 直连长连接**
  （fd=46）与 `:50866 → 172.16.14.170:1883`（MQTT，fd=88）；设备全局
  代理指向 172.16.14.212:63994 期间该直连**持续存活且复用**。
- `tcpdump -i eth0 -A "tcp port 80 and host 172.16.14.170"` 45 秒被动
  抓包（零防火墙改动，D-033 纪律）：捕获 4 条
  `GET /api/v24/device/getMissedCallsNum?data=%7B...%7D&company=BL&...`
  完整请求行与 `HTTP/1.1 200 OK` 响应（1334 字节），**全部走
  172.16.14.9.56418 → 172.16.14.170.http 直连，seq 连续递增（733→1466）
  = keep-alive 同一条 TCP 复用**；抓包中 172.16.14.212/63994 出现次数
  为 **0**——该 App 的 :80 API 流量完全不经全局代理。
- **根因定性：** Android 全局 HTTP 代理只对**新建**的遵循系统代理栈的
  连接生效；该 App 在代理设置前（或绕过代理的 socket 路径上）已建立
  直连长连接，后续请求全部在旧连接上 keep-alive 复用，代理永远看不到。
  getBedNums 能抓到、getVisitorRecords/getMissedCallsNum 抓不到的差异
  即「哪条请求恰好走了新建的代理遵循连接」。这属于代理模式的结构性
  边界（能力边界横幅第 2 条「原生 socket/直连 TCP 不经代理」），
  **修复路径唯一：M4 Root tcpdump 被动抓包**——本次取证的 tcpdump
  命令形态（含 -A ASCII、host/port 过滤、su -c 包装）即 M4 实现的
  技术预演，抓包内容（完整请求行+响应）证明 M4 落地后这类流量
  100% 可见。
- 佐证：R2 诊断时该 App 的直连 :80 连接（inode 26291433）与 MQTT
  1883（inode 26270436）即已存在，与本次 ss/tcpdump 结果一致。

## 第十一阶段 M4+M3 已完成任务（2026-12-22，Root tcpdump 被动抓包 +
MQTT 报文解析——用户「MQTT 无法监听（未加密）」反馈驱动，里程碑顺序
调整为 M4→M3（R2 诊断结论：两类覆盖面缺口都由 M4 解决，M3 消费 M4
的重组流），零新增依赖）

- [x] 11.8 `domain/pcap.rs`（纯函数+单测 8 个）：PcapStreamParser 增量
      解析经典 pcap 字节流（真机 tcpdump 实测形态：magic d4c3b2a1、
      DLT=1 Ethernet；大小端 magic 均支持）→ IpPacket（IPv4 头+载荷）；
      链路层 Ethernet/RawIP/LinuxSLL/Null；TCP 段解析（选项头跳过）；
      异常 incl_len 清空缓冲如实计数（污染流不静默）
- [x] 11.9 `domain/tcp_stream.rs`（单测 9 个）：TcpFlowTable 五元组流
      重组——**中途接入**（真机取证核心场景：tcpdump 启动时连接早已
      建立，首见 seq 任意值即基准）、乱序缓存+连锁冲刷、重传/重叠去重、
      seq u32 回绕 wrapping 算术、方向判定（SYN 权威/首见载荷段启发）、
      双向独立、有界（段数 512/字节 2MB 每方向，超限丢最旧+计数）；
      **单测抓到真 bug**：FlowKey 规范化交换分支端口写错（双向流会哈希
      到不同 key）
- [x] 11.10 `domain/mqtt.rs`（单测 10 个）：MqttStreamParser 14 类报文
      解析（CONNECT/CONNACK/PUBLISH/PUBACK/PUBREC/PUBREL/PUBCOMP/
      SUBSCRIBE/SUBACK/UNSUBSCRIBE/UNSUBACK/PINGREQ/PINGRESP/DISCONNECT
      +Unknown 宽容）；粘包（一次多报文）/分片（逐字节喂入）；
      remaining length 变长解码+32MB 上限；中途接入垃圾前缀逐字节
      重同步（malformed_skips 如实计数）；CONNECT 的 will/username/
      password 刻意不解析不落记录（凭据红线同敏感头脱敏原则）；
      CONNACK 返回码/SUBACK 结果中文化
- [x] 11.11 `domain/http_stream.rs`（单测 9 个）：HttpStreamParser 被动
      方向增量解析（上行=请求/下行=响应，keep-alive 多报文+分片+
      **中途接入重同步**：扫描方法前缀/"HTTP/1." 特征）；EOF 界定响应
      finish() 冲刷；204/304/1xx 无体；复用 net_capture 的 httparse 头
      解析与 ChunkedDecoder（单一实现）；chunked 消费用精确 consumed_len
      （pipelined 报文不被吞，回归测试）
- [x] 11.12 `domain/tls_hello.rs`（单测 3 个）：ClientHello 明文握手探测
      ——SNI/ALPN 解析（TLS 流只记元数据 decrypt=NotViaProxy，不解密，
      红线「加密数据不伪装明文」；直连 HTTPS 是代理模式看不见的部分，
      Root 模式下如实可见）
- [x] 11.13 `domain/root_capture.rs`（单测 11 个）：RootCapturePipeline
      字节→记录管线（pcap→流重组→按流协议分派：MQTT 端口→MqttParser、
      TLS 特征→ClientHello 元数据、其余→HTTP 流解析请求响应顺序配对）；
      CaptureMode::Tcpdump 统一模型（UI 不分裂，总指令 5.7）；孤立响应
      （中途接入只抓到半边）如实标注；统计（ip/tcp/mqtt/http/tls/
      malformed/重同步字节/活跃流/丢段）
- [x] 11.14 服务层 Root 模式（network_monitor_service.rs）：
      start(serial, **mode**) 双模式分派；能力前置检查（su/tcpdump 现场
      探测）；接口自动选择 `ip -o -4 addr show`（**只取有 IPv4 的数据
      接口**——实测踩坑修复：link show 下 dummy0 排 eth0 前被误选抓到
      零流量）；BPF `tcp and not port 5555`（adb 反馈环排除，真机验证
      0 条 5555 流量）；spawn_streaming `adb exec-out su -c 'tcpdump -U
      -w - -s 0 ... 2>/dev/null'`（**设备端 2>/dev/null 必须**——实测
      stderr 文本污染 stdout 二进制流，pcap 解析器拒收）；消费任务
      （代际号+pcap 损坏提示）；MQTT 自定义端口（set_mqtt_ports，
      1883 恒在判定集）；**pidfile 三重清理**（D-035）：正常停止按
      pidfile 精确 kill+差集兜底、Drop 同步有界清理（3 秒上限）、
      下次启动 cleanup_stale_pidfile 回收崩溃孤儿
- [x] 11.15 UI：工具栏监控模式下拉（代理 Standard/抓包 Root，运行中
      锁定）+ MQTT 端口输入（Root 模式显示）；CA 按钮仅代理模式显示
      （抓包不做 MITM，1280 宽度工具栏不溢出）；MQTT 详情面板
      （Broker/ClientID/方向/报文类型/Topic/QoS/Retain/DUP/Payload
      美化+复制）与列表行（报文类型+方向箭头/Topic/耗时）此前已就位，
      本轮实装数据源
- [x] 11.16 DECISIONS：D-035（pidfile 清理三重保险，真机实验实证
      杀本地 adb 不杀设备端 tcpdump、SIGPIPE 不触发）

## 第十一阶段 M4+M3 真机实测记录（2026-12-22，Windows，debug 构建，
真机 172.16.14.9:5555（rk3568/Magisk root/tcpdump 4.9.2），前台 App
com.itc.visitationsystem（探视系统）与 com.itc.medicalcare（医护），
KI-011 纪律全程零 panic；测试实例独立 target-dir 构建+PID 锁定，
用户实例全程未受影响）

1. **管线级验证（实际发布代码跑真实字节流）**：设备端 tcpdump 抓 20 秒
   （37KB pcap）喂 RootCapturePipeline → **MQTT 24 条**（Pingreq/Pingresp
   心跳，「明文 TCP 被动捕获」）+ **直连 HTTP 11 条**（`GET http://
   172.16.13.28/api/v2/kin/getIcuVisitHistory?...` → 200、
   `getSickbedDayVolumeConfig` → 500/1803B 体完整）+ 103 TCP 段、
   0 malformed、0 重同步、0 丢段——**R2 诊断「代理模式结构性抓不到」
   的两类流量全部捕获**。
2. **早期真机 pcap 全链路**（开发中期验证）：CONNECT（协议 MQTT v4/
   keepalive 10s/CleanSession）、CONNACK（连接已接受）、PUBLISH（主题
   /device/icu_sickbed/42-4C-45-cf-e7-89/set/config，427B 载荷）、
   SUBSCRIBE（QoS2）、SUBACK、PINGREQ/PINGRESP；直连 HTTP
   accessToken/getIcuDeviceInfoByMac 请求行+200/505 响应。
3. **UI 端到端**：模式下拉（代理/抓包切换，Root 模式 MQTT 端口输入与
   CA 按钮隐藏）→ 开始监控 → 状态栏「Root 抓包中：172.16.14.9:5555
   接口 eth0（被动捕获，不改防火墙；MQTT 端口 1883）」→ 设备端确认
   **仅 1 个** tcpdump（`-i eth0` 正确接口）且 pidfile PID 一致 →
   MQTT 记录实时进列表（PINGREQ/PINGRESP 行）→ 详情面板（Broker
   172.16.13.28:1883/报文类型/QoS/Retain-DUP/Payload/「明文 TCP 被动
   捕获」说明）→ 共 101 条缓存。
4. **零残留三场景（D-035 验证）**：① 正常停止 → 设备端 tcpdump 0、
   pidfile 已删、.9 代理保持 `:0`（抓包模式不碰代理设置）；
   ② WM_CLOSE 抓包中退出 → Drop 同步清理，设备端 0 残留、本地
   exec-out adb 0 残留；③ taskkill /F 模拟崩溃 → 孤儿 tcpdump 25986
   残留（崩溃无法清理，如实）+ pidfile 保留 → **重启应用再启动抓包 →
   日志「已清理上次抓包残留进程：[25986]」stale 回收成功**，新会话
   pidfile 换新 PID。
5. **接口选择回归**：修复前 dummy0 被误选（抓零流量）；修复后
   `ip -o -4 addr show` 解析出 eth0（172.16.14.9）/wlan0，自动选 eth0
   抓到真实流量（单测+真机双验证）。
6. **反馈环排除**：BPF `not port 5555` 真机验证——45 秒抓包 0 条
   adb 流量；抓包期间 adb 命令（pidof/settings）不受影响。
7. 1280×800 布局回归（KI-025）：Root 模式工具栏（模式下拉+MQTT 端口
   输入+开始/停止+导出/清空+探测）无塌缩无溢出。
8. 测试 211/211 通过（M4+M3 新增 50：pcap 8 + tcp_stream 9 + mqtt 10 +
   http_stream 9 + tls_hello 3 + root_capture 11）；debug 构建零警告；
   测试产物清理（shots/m4test 目录/pcap 文件/实验孤儿进程/配置还原，
   设备端 tcpdump 与 pidfile 0 残留）。

M4+M3 未实现项（M5 范围）：导出选中记录/时间范围过滤、pcap 文件回放、
MQTT over TLS 代理解密评估、非 Root MQTT TCP 代理（需 App 显式连代理，
适用面窄）。已知边界（UI 已明示）：被动抓包不改任何设备配置，但
UDP（SIP 语音等）与 TLS 内容仍不解密不展示（只记元数据）。
macOS 验证待用户具备条件后合并执行。

## 第十一阶段返工 R3（2026-12-22，用户真机使用 M4 抓包后反馈三点）

**反馈 1：MQTT 详情 Client ID/Topic/QoS 显示「—」、Retain/DUP 显示「✗/✗」、
无复制按钮。** 定性：不是解析缺失——PINGREQ/PINGRESP/CONNACK 等报文
**本就没有**这些字段（协议如此），旧 UI 把所有字段无差别铺出来，导致
心跳报文详情整排「—」与「✗/✗」，是**误导而非缺数据**。修复：
- 新增 `mqtt_detail_rows`（ui/pages/network_monitor.rs）按报文类型只列
  有意义的字段：Broker/采集恒在；Client ID 仅 CONNECT；Topic/QoS/
  Retain/DUP 仅 PUBLISH（且 Retain/DUP 只在置位时列——✗ 无信息量）；
  Subscribe/Unsubscribe 列首个订阅/退订主题；CONNACK/SUBACK 等细节全在
  status_note（返回码中文/包 ID）；4 个单测锁定过滤行为
- 详情改为概要（类型+方向大字）+ Payload 优先大区 + 字段表（按类型过滤后）

**反馈 2：Payload 太靠下、太小、无复制按钮。** 修复：Payload 提到概要
正下方成为**占满剩余高度的优先大区**（min_h 120，muted 底色代码块，
等宽字体，JSON 自动美化）；新增两个复制按钮——Payload 行内「复制 Payload」
+ 详情右上角「复制整条报文」（类型+方向+字段+Payload 全文）；Payload
标题带字节数。

**反馈 3：顶部端口输入提示文本显示不全。** 定性：旧版把整句
「MQTT 端口（可选，默认 1883）」塞进 170px 输入框的 placeholder，必然
截断。修复：改为**固定标签「MQTT 端口」（Label，始终完整可见）+ 输入框
短占位「默认 1883」**（h_flex 组合，输入框 110px）；标签不随输入消失。

**连带修复（真机复验时发现）：** copy_text 构造重复了 Broker（硬编码一行
+ mqtt_detail_rows 又返回一行）→ 去掉硬编码，Broker 只由 rows 提供；
剪贴板实证「复制整条报文」输出 Broker 恰好 1 次。

**R3 真机复验（2026-12-22，debug 构建，真机 172.16.14.9:5555，
Magisk+tcpdump 4.9.2，KI-011/KI-027 纪律，测试实例独立 target-dir +
PID 锁定，用户实例全程未受影响）：**
1. Root 抓包启动（设备端仅 1 个 `-i eth0` tcpdump，pidfile 一致）→
   探视/医护 App 明文 MQTT 心跳实时进列表（PINGREQ/PINGRESP）。
2. **PINGRESP 详情**：概要「PINGRESP 接收 ←」+ Payload 大区（无载荷
   显示「（无 Payload）」）+ 字段表仅 Broker/采集/说明——**无 Topic/QoS/
   Retain/DUP 的「—」「✗/✗」排**（反馈 1 达成）。
3. **双复制按钮剪贴板实证**：「复制整条报文」→ `PINGRESP 接收 ←\n
   Broker: 172.16.13.28:1883\n采集: 抓包\n说明: 明文 TCP 被动捕获`
   （Broker 仅 1 次，去重修复生效）；「复制 Payload」→ `（无 Payload）`
   （PINGRESP 无载荷，正确）。PUBLISH 分支（Topic/QoS/Retain 显示、
   DUP=false 不列）由单测覆盖。
4. **端口标签**：Root 模式工具栏「MQTT 端口」标签 + 短占位「默认 1883」
   完整可见（反馈 3 达成）。
5. 1280×800 布局回归（KI-025）：Root 模式工具栏（模式下拉+端口标签
   输入+开始/停止+导出/清空+探测）无塌缩无溢出。
6. 零残留：停止抓包 → 设备端 tcpdump 0、pidfile 已删、.9/.18 代理均
   `:0`（抓包模式不碰代理）；WM_CLOSE 退出 → 本地 exec-out adb 0 残留；
   215/215 测试（R3 新增 4 个 mqtt_detail_rows 单测）；debug 构建零警告；
   测试产物清理（shots/r3test/配置窗口坐标还原，设备端零残留）。

## 第十一阶段返工 R4（2026-12-23，用户真机使用反馈三点）

**反馈 1：选中的记录会「内容漂移」**——选中第一条后新记录持续涌入，
列表整体前移，详情面板跟着变成别的记录。根因：选中按 visible 下标存储
（`selected: Option<usize>`），而新记录 push_front 使同一下标指向不同
记录。修复（seq 身份锚定）：
- 服务层：记录缓存改 `VecDeque<(u64, CaptureRecord)>`，入库分配单调
  递增 seq（清空记录不回绕，防旧选中误匹配）；
- UI 层：`selected: Option<usize>` → `selected_seq: Option<u64>`；
  rebuild_visible 时按 seq 存在性校验（被过滤/溢出缓存才清除选中）；
  行点击/高亮/详情全部按 seq 定位。新记录到达只让列表前移，详情
  内容不再漂移。

**反馈 2：记录列不能左右拖拽调整大小。** 修复：
- 列表新增表头行（26px：图标占位/方法/状态/URL/耗时/大小 六列标题，
  与数据行同列结构同宽度状态）；
- 三条可调列（方法/耗时/大小）的表头右缘挂 4px 分隔条热区
  （col-resize 光标，`mx(-2)` 居中在列边界不吃相邻点击）；
  on_drag 起点记录（构造回调携带起始 Point + 起始列宽入
  view.col_resize），on_drag_move 按「当前 x − 起点 x」算增量
  （gpui 语义：拖拽自本元素发起后鼠标移出仍触发；起点固定无累积
  漂移）；钳制范围 method 60~300 / duration 48~160 / size 56~200；
- URL/Topic 列 flex_1 占余量（不可调，随其它列此消彼长）；
  列宽会话内生效，跨重启持久化列入 M5。

**反馈 3：部分设备有 root 但探测失败、启动不了抓包（172.16.14.18）。**
根因（真机取证）：该设备是 **AOSP 简单 su**（/system/xbin/su），
不认 Magisk 语法 `su -c id`（报 `invalid uid/gid '-c'`——把 -c 当 uid
解析）；M4 全链路写死 `su -c` 故探测/启动全失败。修复（D-036）：
统一改 **`su 0 sh -c '<cmd>'`**（显式目标 uid=0 + 内层 sh 执行）——
真机双验证 Magisk（.9）与 AOSP su（.18）都返回 uid=0，一套语法通吃，
无需分设备探测形态。收口到 `infra::process::su_root_cmd()` 单一实现
（+单测），替换网络监控全部 6 处设备端 root 命令（探测 su/which
tcpdump、stale pidfile 清理、pidof 快照、tcpdump 启动、停止清理、
Drop 同步清理）。**同源修复**：第三阶段文件管理器的 root 回退
（file_service.rs 的 su_available 探测与 run_shell 提权重试，D-016）
也写死 `su -c`——在 .18 这类设备上同样静默失效（root 探测 false，
访问 /sdcard/Android/data 等目录失败）。属同根因最小修复（非重写
已验收功能），一并改用 su_root_cmd（Magisk 设备行为不变）。

**R4 真机复验（2026-12-23，Windows debug 构建，真机 172.16.14.18:5555
——正是反馈中探测失败的 AOSP su 设备，KI-011/KI-027 纪律，PID 锁定）：**
1. **③ 最强验证**：.18 探测显示 su✓ tcpdump✓（此前 su✗）；抓包模式
   启动成功——设备端仅 1 个 `-i eth0` tcpdump、pidfile PID 一致、
   状态栏「Root 抓包中：172.16.14.18:5555 接口 eth0」；**捕获 107 条
   记录**（直连 HTTP GET + MQTT PINGREQ/PINGRESP 实时进列表）。
2. **① 选中锚定**：点开一条 PINGRESP 记录后等 12 秒（记录 99→107，
   8 条新记录涌入列表前移）→ 详情面板仍是同一条 PINGRESP
   （Broker 172.16.13.28:1883），未漂移到新记录。
3. **② 列宽拖拽**：合成拖拽（PostMessage 按下→8 步移动→抬起）方法列
   分隔条 → URL/Host/TOPIC 表头 x 从 382 右移至 586、大小列 1239→1275，
   数据行对齐无错位（合成拖拽像素增量与真实鼠标非严格 1:1，方向与
   生效确认）。
4. 1280×800 布局回归：新增表头行后工具栏/过滤行/列表/详情无塌缩溢出。
5. 零残留：停止抓包 → .18 设备端 tcpdump 0、pidfile 删除、.9/.18 代理
   均 `:0`；WM_CLOSE 退出正常；216/216 测试（R4 新增 su_root_cmd 单测）；
   debug/release 双构建零警告、改动文件 clippy 清零；测试产物清理
   （shots 删除、配置窗口坐标还原）。
6. file_service 同源修复真机验证：.18 上 `su 0 sh -c 'id'` 返回 uid=0、
   `ls /data/data` 正常（旧形态 `su -c id` 同机报 invalid uid/gid）。

## 第十一阶段 M5（2026-12-23，导出打磨 + pcap 回放 + 列宽持久化 + MQTT over TLS 评估）

用户确认先做 M5 收尾第十一阶段（而非直接进第十二阶段）。计划经用户批准，
零新增依赖，7 个源文件改动 + 3 份文档。

**① 导出选中记录/导出范围（ui/pages/network_monitor.rs）：** 工具栏「导出诊断」
按钮改为下拉菜单三项（沿用 prompt_for_new_path 弹框 + 脱敏导出链路，只换
记录集合——domain 导出函数本就接受任意 `&[&CaptureRecord]` 切片）：
导出当前可见（N 条）/ 导出选中记录（1 条，未选中时禁用）/ 导出全部缓存（N 条）。
用户已确认单选 + 导出菜单形态（不加复选框多选列）。

**② 时间范围过滤（domain/net_capture.rs + UI）：** CaptureRecord 新增
`timestamp_unix()` 访问器；CaptureFilter 新增 `time_start`/`time_end`
（UNIX 秒闭区间，matches 首部判断）；过滤行新增「时间范围」下拉
（全部/最近 1·5·15·30 分钟/1 小时）。「最近 X」在 rebuild_visible 时以
当时系统时间换算 time_start——数据到达/过滤变更驱动重算，无定时器轮询
（约束 3.2/3.4）；静止时窗口不滑动，导出范围以列表可见为准。

**③ pcap 文件回放（服务层 + domain）：** RootCapturePipeline 增
`with_mode(mqtt_ports, mode)` 构造；CaptureMode 新增 **FileReplay**
（label「文件回放」，serde `file_replay`）——回放记录在列表/详情/导出中
诚实标注来源。服务层 `replay_pcap(path)`：魔数预检（经典 pcap 四种变体；
pcapng 明确拒绝并提示 Wireshark 另存）→ 后台执行器 256KB 分块读 →
`pipeline.feed/finish_all`（与实时抓包完全同构的纯 domain 入口）→ 主线程
批量入库（复用 push_record 有界/统计逻辑）→ ReplayDone 事件（UI 弹通知）。
回放与监控可并存；replaying 标志防并发重复回放（按钮禁用+「回放中…」）。
UI 工具栏「清空」旁新增「回放 pcap」按钮（prompt_for_paths 单选，apps.rs 先例）。

**④ 列宽跨重启持久化（config/root/main/view）：** config.toml 新增
`[network_monitor]` 段（method/duration/size_width）；NetworkMonitorView::new
增 col_widths 入参（Root 懒创建时从配置读入并 clamped）+ `col_widths()` 读回
访问器；保存沿用 bottom_panel_height 高频拖拽先例——**拖拽只改内存，
窗口关闭 save_on_close 统一落盘**（Root::save_on_close 签名扩 cx 参数，
main.rs 单点同步；read 在事件回调非 render，KI-011 合规）。

**⑤ MQTT over TLS 解密评估（D-037，评估结论：不实施）：** Standard 代理
路径——Android 全局代理只影响 HTTP 栈，MQTT over TLS 是裸 TCP Socket 不经
代理，MITM 无流量入口；Root 路径——被动抓包无会话密钥不可解密，透明代理
重定向被 D-033 红线排除。维持「只记元数据不伪装明文」。红线内小增强：
root_capture 记录 TLS 元数据时，目标端口 8883 或 ALPN 含 "mqtt" → note 追加
「疑似 MQTT over TLS（加密，未解密）」（2 个单测锁定）。

**验证过程发现并修复（KI-029）：** PopupMenuItem handler 里 `weak.update_in`
对**非窗口根实体**静默失败（gpui `with_window` 只对 window root 注册）——
导出菜单项点击零反应零日志。修复：菜单项 handler 直接用外层 `window` 捕获
（`on_click(move |_, window, cx| weak.update(...))`，CA 按钮同款先例）。

**M5 真机实测（2026-12-23，Windows debug 构建，独立 target/m5check +
PID 锁定 + 副屏 TOPMOST + PostMessage 直发 + OCR 断言，KI-027 纪律；
用户 release 实例 PID 17040 全程未受影响；回放素材 = .9 真机 tcpdump
实抓 75 秒 10KB pcap）：**
1. **回放**：「回放 pcap」→ 系统文件框选 replay_sample2.pcap → 通知
   「pcap 回放完成：解析出 48 条记录（来源标注「文件回放」）」；列表
   24×PINGREQ + 24×PINGRESP 实时进列；详情面板「采集：文件回放」
   Broker 172.16.13.28:1883；记录时间戳 = 文件内抓包时刻（1797998483）。
2. **导出三范围**：选中 1 条 → 「导出选中记录」JSON 恰 1 条
   `"mode": "file_replay"`（HAR entries 空正确——MQTT 不进 HAR）；
   「导出全部缓存」48 条全部 file_replay；「导出当前可见」48 条。
3. **时间过滤**：「最近 1 分钟」→ 缓存显示 0（样本是 ~25 分钟前抓的，
   全部落窗外，符合预期）；恢复「全部时间」→ 48 条回列。
4. **列宽持久化**：合成拖拽方法列分隔条 → URL 表头 382→586；WM_CLOSE →
   config `method_width = 300.0`；重启 → 表头仍 586（跨重启保持）；
   手改 config 9999/-50 极端值 → 加载钳制 300/56，save_on_close 回写
   钳制值（1280 布局下 URL 表头 x=586 未飞屏）。
5. **1280×800 布局回归**（KI-025）：工具栏（模式/开始监控/CA/导出/清空/
   回放 pcap/探测 Root）+ 过滤行（关键词/协议/状态/时间范围/统计）
   无塌缩无溢出。
6. **零残留**：.9/.18 代理均 `:0`；设备端 tcpdump 0、pidfile 0
   （实测清掉了我早间手工取证遗留的 2 个孤儿 tcpdump——正是 D-035
   「杀本地 adb 不杀设备端」结论的再次实证）；本地无测试实例残留，
   我 kill 测试实例遗留的 3 个孤儿 track-devices adb 已按「父进程已死」
   判据清理（用户实例的 adb 与 8:54 的既有 adb shell 未动）。
7. 223/223 测试（M5 新增 7 个：时间过滤边界/FileReplay 标签与 serde/
   8883 标注双分支/回放合法·魔数·缺失·空文件 4 分支/管线 FileReplay 模式）；
   debug/release 双构建零警告；改动文件 clippy 清零（顺手修了触及文件的
   3 条存量警告：ScrcpyConfig Default 可派生、or_insert_with→or_default、
   未用 import）；测试产物清理（shots/、target/m5check 删除，config 窗口
   坐标与列宽还原默认值）。

## 第十一阶段返工 R5（2026-12-23，用户验收反馈九点）

用户反馈「基本上验收通过了，处理细节问题再进第十二阶段」，提出九点。
规划阶段经 AskUserQuestion 确认四项取舍（快捷操作独立模块+设备信息也可调 /
Logcat 换行开关+横向滚动都做 / tools 压缩包 build.rs 解压+新增构建依赖 /
导出对话框四处全统一），计划批准后实施。改动 23 个既有文件 + 4 个新文件
（domain/services/ui 各层的 device_control、export_flow、quick_actions），
零运行时新增依赖（构建期 zip/tar/flate2，见 D-039）。

**① 配置目录迁移到程序运行目录（第 7 点，D-038）：**
`AppConfig::config_path()` 从用户目录（ProjectDirs）改为
`exe 目录/config/config.toml`；load 前一次性迁移旧位置的 4 个持久化文件
（config.toml、CA 证书 crt/key、api_debug.json），旧文件保留不删。
CA 一起搬是硬需求（丢了要逐台设备重装）。known 边界记 KI-030
（exe 在 Program Files 等只读位置时保存失败，只记日志不崩）。

**② 自带 adb/scrcpy（第 8 点，D-039）：** build.rs 按宿主平台解压
tools/ 压缩包到 `<target>/<profile>/tools/`（platform-tools/ 与 scrcpy/，
exe 同级随应用分发）；构建期依赖 zip 9 + tar 0.4 + flate2 1（不进产品
二进制）；幂等 + rerun-if-changed + zip-slip 防护 + Unix 可执行位；
压缩包缺失警告跳过不阻断。补下载 scrcpy-win64-v5.2.zip（官方 GitHub
Release，Apache-2.0 随包保留 LICENSE）。检测优先级：用户配置 > PATH >
SDK 环境变量 > 常见位置 > **程序自带（最后兜底）**，两个 locator 同改，
root.rs 候选探测上限 adb 5→6 / scrcpy 3→4 保证兜底可被探测到。

**③ Logcat 包名下拉默认第三方（第 1 点）：** load_packages 改两条命令
并发（`pm list packages` 全量 + `-3` 第三方），PackageDelegate 空查询只列
第三方、输入子串从全量过滤（系统应用仍可搜到）。

**④ Logcat 过滤实时生效（第 5 点后半）：** 五个过滤输入订阅 Change →
300ms 防抖（代际号：新输入重置计时，只有最后一次输入后的任务应用过滤，
数据驱动无轮询）；移除「应用过滤」按钮（回车立即生效保留）；PID/正则
错误仍显示在错误行。

**⑤ Logcat 换行开关 + 横向滚动（第 5 点前半）：** 工具栏加「换行」开关
（TextWrap 图标，[logcat_view] wrap_message 持久化）。开=行高动态
（ListState::reset 替代 reset_with_uniform_height，gpui 逐行测量），
消息用**单 Label** 承载换行（多分段 Label 在 h_flex 里不会跨段换行）+
Label 内建 highlights 子串高亮；关（默认）=统一 22px 行高 + 列表容器
overflow_x_scrollbar（KI-014 显式限高 + KI-015 带 id），内容宽按可见行
最长消息估算（est_msg_px：ASCII 7.2px/字符、宽字符 12px/字符，增量追加
O(1) 维护、全量重建重扫，钳制上限 20000 防拖爆）。

**⑥ Logcat 导出 TXT 统一（第 6 点之一）：** 已设 export_dir 直接落地 +
通知；未设弹 Root 级自绘 DirPickerView（记住默认勾选）——不再用系统
prompt_for_new_path。

**⑦ 应用管理展示前台 Activity（第 2 点）：** app_service 新增
`foreground_activity`（`dumpsys activity activities` 设备端 grep
mResumedActivity/mFocusedApp，回退顺序；解析在 domain::apk 的
`parse_foreground_activity`——相对类名展开、包名提取，2 个单测用真机
采样锁定）；apps 页工具栏下加前台横幅（包名 + Activity + 在列表中时
「查看此应用」快捷选中）；进页/刷新/切设备时更新（按需，无轮询）。

**⑧ 设备管理页改造（第 9 点）：** 顶部工具栏改为**常驻 IP 输入框 +
「连接」primary 按钮**（use_keyed_state 跨渲染保留输入，settings.rs
先例，render/paint 阶段调用 KI-010 合规；只填 IP 自动补 :5555），删除原
「无线连接」对话框；「无线配对」保留二级入口。无线设备卡片新增「断开」
按钮（WifiOff 图标，danger）：DeviceService 新增 disconnect_wireless
（AdbService.disconnect 原为 dead_code 待接入，本次接线），成功后由
track-devices 自动推送移除，无需手动删行；非破坏性不加确认。

**⑨ 快捷操作模块 + 亮度/音量（第 3、4 点，D-040）：** 新增
DeviceControlService（无状态 Clone）+ domain/device_control.rs 解析层
+ ui/pages/quick_actions.rs（ModulePage::QuickActions，第 11 导航项，
Zap 图标金黄）：导航与前台（HOME/BACK/关闭前台应用）、媒体音量与屏幕
亮度（当前值 + 步进）、启动/关闭应用（第三方包名下拉 + 输入）、电源
（重启/关机，AlertDialog Danger 二次确认）。设备信息页第四行原空占位卡
替换为「亮度 / 音量」可调卡片（亮度 + 五路音量各一行 [−][+]，与快捷
操作页共用服务层）。真机校准：**media volume --get 在 rk3568 不可用**
→ 读取走 dumpsys audio 解析 streamVolume（设备端 grep 28KB→6KB）；
写入 `cmd media_session volume --stream N --set V`（.9 实测 12→10→还原）；
自动亮度开启时先切手动再写值；关闭前台应用遇 Launcher 拒绝执行。
亮度/音量不并入 1 秒自动刷新（不会自变 + dumpsys audio 偏重），只在
进页/切设备/手动刷新/调节后回读。

**⑩ 导出对话框统一其余三处（第 6 点收尾）：** 新增共享辅助
ui/export_flow.rs `resolve_export_dir`（封装「export_dir 直落 / 未设弹
DirPicker + 记住默认回写」，泛型页面实体 + on_dir 闭包），network_monitor
诊断 JSON+HAR、api_debug HAR、capture 截图保存三处统一接入（Logcat 在
⑥ 已改）。三页新增 root: WeakEntity<Root> 与（api_debug）export_dir
字段；api_debug 的 export_har 补 window 参数与通知（原来只 tracing）。
回调纪律同 KI-029：DirPicker 回调用 this.update（非 update_in），
写盘通知在 cx.spawn + update_in 内弹（异步上下文窗口有效）。

**R5 验证（2026-12-23）：**
- 236/236 测试（R5 新增 13 个：配置路径在程序目录/迁移清单含 CA、
  locator 用户配置排首位/自带兜底最后、前台 activity 真机形态与回退、
  音量五路解析/缺字段跳过/枚举一致性、亮度与自动模式解析、launcher
  包名判定、logcat 包名下拉过滤 2）；debug/release 双构建零 rustc 警告；
  clippy 相对基线**新增警告清零**（本次引入 7 条全部修复：复杂类型别名化、
  trim 冗余、map().flatten()→and_then、空行 doc、too_many_arguments 打包
  payload、useless format!；剩余 29 条为 HEAD 基线存量，分布未触及文件）。
- **配置迁移真实验证**（启动测试实例触发）：日志「已从旧用户目录迁移
  4 个持久化文件到 ...config（旧文件保留...）」，exe 目录 config/ 四文件
  齐全且时间戳与源一致（复制非重建）；用户 APPDATA 原 config.toml
  diff 确认未被修改。
- **自带工具优先级真实验证**（同次启动日志）：ADB 候选 3 个——系统
  PATH 两个在前、自带 `tools\platform-tools\adb.exe（程序自带，版本
  37.0.3）`排最后；scrcpy 选定系统路径。系统优先、自带兜底成立。
- build.rs 解压产物验证：`target/debug/tools/platform-tools/adb.exe`、
  `tools/scrcpy/scrcpy.exe` + LICENSE.txt 齐全；OUT_DIR 层级实测校准
  （`<profile>/build/<pkg>/<hash>/out` 上溯四级）。

**R5 UI 交互真机实测（2026-12-23，Windows debug 构建 target/r5check，
KI-027 纪律：独立 target-dir + PID 锁定 + 副屏 1920,0 TOPMOST +
PostMessage 直发点击 + WM_CHAR 文本注入 + Windows.Media.Ocr 断言 +
日志断言双重确认；用户 release 实例全程未受影响；设备 172.16.14.9:5555）：**

1. **③ Logcat 包名下拉（B1）**：真机日志断言「已加载 169 个包名（第三方
   14 个）」——全量与第三方子集正确分离；下拉过滤行为（空查询列第三方/
   输入子串搜全量）抽为纯函数 `filter_package_candidates` + 2 个单测锁定
   （弹窗渲染需真实焦点，PostMessage 环境无法模拟弹出，如实说明验证方式）。
2. **④ Logcat 实时过滤（B2）**：Tag 框 WM_CHAR 注入 `ADBDeskR5Test` 后
   **未点任何按钮**列表即从 47 条过滤到 4 条目标日志（防抖 300ms 生效）；
   反向证据：中途误注入乱码 `aaVV` 时列表立即归 0（显示 0/接收 47），
   证明 Change 驱动过滤无需确认按钮；「应用过滤」按钮已移除。
3. **⑤ Logcat 换行+横向滚动（B3）**：设备注入 300+ 字符长日志
   （LONG-LINE-MARKER/LONG-LINE-MARKER2）——换行开：单行变两行（第二行
   尾部 TAIL-SECTION 可见、缩进对齐消息列）；换行关：恢复单行截断，
   拖动列表底部横向滚动条后原被截断的尾部 `REPEAT-SE[TIO]-TWO-...DEFGH`
   完整滚出（x 起点 597→522）。
4. **⑥ Logcat 导出统一（B4）**：已设 export_dir → 点「导出 TXT」直接落地
   `exports/logcat_20261223_0959.txt`（751 字节，内容与列表显示逐行一致，
   含长日志全文——threadtime 原格式）。
5. **⑦ 前台 Activity（C1）**：apps 页横幅显示 `com.android.launcher3 /
   .uioverrides.QuickstepLauncher`；adb 启动 Settings 后点「刷新」→ 横幅
   联动为 `com.android.settings/.Settings`（与设备端 mFocusedApp 一致）——
   真实数据驱动非缓存。
6. **⑧ 设备管理（C2）**：常驻 IP 输入框 + 「连接」primary 按钮 + 「无线
   配对」二级入口确认（旧「无线连接」对话框已移除）；无线卡片「断开」
   按钮实测：断开 .9 → adb devices 3 台 → 消息条 `disconnected 172.16.14.9:5555`；
   常驻输入框键入 `172.16.14.9:5555` + 点连接 → adb devices 4 台 + 消息条
   `connected to 172.16.14.9:5555`——断开→重连闭环。
7. **⑨ 快捷操作（D2）**：页面四分区完整渲染；**返回桌面**：前台从
   settings 变回 launcher3（设备端 mFocusedApp 确认）；**媒体音量 ±**：
   9→10→11（设备端 dumpsys streamVolume 回读）；**亮度 +25**：240→255
   （触顶钳制）→ −25 → 230；**关闭前台应用**：settings（PID 18951）被
   force-stop、前台变 null、日志「已关闭前台应用：com.android.settings」；
   桌面前台时拒绝执行（服务层 launcher 判定）；**启动应用**：输入
   com.android.settings 点启动 → PID 空→7299；**重启确认框**：AlertDialog
   Danger 弹出（标题/目标设备/中断警告/取消+确认重启），点取消 →
   uptime 连续（534204→534211 秒）设备未重启零副作用。
8. **⑨ 设备信息亮度/音量卡片（D3）**：占位卡已替换——亮度 230/255 +
   五路音量（通话 8/15、系统/铃声/闹钟 9/15、媒体 12/15）与 adb 直查
   逐项一致；卡片 [+] 230→255、[−] 255→230 真机生效（按钮在卡片右缘，
   布局 flex_1 弹簧所致，OCR 定位后实测）；不随 1 秒自动刷新（按需读取）。
9. **⑩ 导出统一其余三处（E）**：api_debug HAR 直落（4512 字节含迁移来的
   2 条历史）；network_monitor 经 M5 回放灌入 6 条 MQTT 后「导出全部缓存」
   → JSON 2710 字节（6 条全 file_replay，3 PINGREQ+3 PINGRESP）+ HAR
   146 字节（MQTT 不进 HAR 正确）；capture 截图保存直落（5916 字节 PNG
   与截图日志字节数一致）；**None 分支**（清空 export_dir 重启）→ 点导出
   HAR 弹**自绘 DirPicker**（「选择 HAR 导出目录」标题+程序目录/桌面/文档/
   下载/C盘/D盘快捷入口+目录列表+「选择此目录」按钮，非系统对话框）→
   选 D:\ 确认 → 日志「默认导出目录已更新」+「HAR 已导出 D:\...」+
   4512 字节落地——记住默认回写闭环。
10. **1280×800 布局回归（KI-025）**：快捷操作（max_x=1248）/设备管理
    （1256）/Logcat（1269）/设备信息（1256）/应用管理（1255）五页全部
    < 1280 无塌缩无溢出；快捷操作四分区与应用管理前台横幅在 1280 下
    完整渲染。
11. **零残留**：设备端 .9/.18 代理均 `:0`、tcpdump 0、pidfile 0（实测
    清掉了我 timeout 抓 pcap 遗留的 1 组孤儿 tcpdump 29042/29043——
    D-035「杀本地 adb 不杀设备端」结论再次实证）；.9 亮度 230/媒体音量
    12 还原测试前原值；本地 5 个孤儿 track-devices adb 按「父进程已死」
    判据清理（adb server 2960 与 8:54 既有 adb shell 5812 未动）；测试
    产物全清理（shots/、target/r5check 删除；用户 APPDATA config diff
    确认未变；D:\ 测试 HAR 删除）。
12. 236/236 测试（R5 新增 13 个：配置路径/迁移清单、locator 优先级 2、
    前台 activity 2、音量解析 3、亮度解析、launcher 判定、logcat 下拉
    过滤 2）；debug/release 双构建零 rustc 警告；clippy 相对基线新增清零
    （本次引入 7 条全修：type_complexity 别名化、trim 冗余、map().flatten()、
    空行 doc、too_many_arguments 打包 DiagnosticPayload、useless format!；
    剩余 29 条为 HEAD 存量，未触及文件不动）。

**验证中发现并修复（KI-031，严重崩溃）：** 首次真机点「导出 HAR」（直落
分支）时**进程直接闪退**（无 panic 堆栈，GPUI 实体重入借用冲突典型形态）
——共享辅助 `export_flow::resolve_export_dir` 的 Some(dir) 分支在页面实体
自身的 `&mut Context<T>` 里又调 `this.update(cx, ...)` = 对同一实体二次
lease。修复：签名改收 `view: &mut T`（直落分支直接调用零重入），仅
None 分支的延迟 DirPicker 回调（调用栈已退出、lease 已释放）才用
WeakEntity::update；三处调用点同步修正并复验（HAR 直落成功、进程存活）。
Logcat 的 B4 因当时直接调 `self.do_export_text` 未踩此坑——同一功能
两种写法的差异正是崩溃根因，教训固化 KI-031。

## 返工 R6 阶段 1（2026-12-24，用户新反馈十点的快速项：②④⑤⑧⑩①）

用户对 R5 提出十项新反馈。规划阶段经 AskUserQuestion 确认四项决策：
①分 4 阶段先易后难（阶段1=快速项 ②④⑤⑧⑩①；阶段2=第3+6 投屏合并宫格；
阶段3=第7 文件管理；阶段4=第9 自带工具精简）；②全平台只自带 scrcpy
（用户亲自确认三平台包都含 adb——阶段 4 实施时仍先解包核验，不盲从）；
③宫格自动刷新默认开+可暂停；④fps 默认「不限制」（scrcpy --max-fps 实测
无默认值，不传=跟随设备刷新率）加 60/30/20/15 档。本章节为阶段 1。

**② 设备信息 CPU 去重：** 删除静态 CPU 卡片（核心数/最大频率/ABI 与底部
监控条 CPU 栏辅助小字重复）；ABI 并入监控条 CPU 栏 sub_text2（monitor_column
既有参数零签名改动）；卡片网格重排（设备+系统/屏幕+内存/存储+电池/
亮度音量通栏）。

**④ 网络监控 Header 复制：** Headers 区从整块 mono 文本改为逐行
name+value 渲染（仿 Query 参数表），敏感头行尾「已脱敏」黄字标注；
每行 hover 复制按钮（单条 `Name: Value`）+ 详情右上角「复制 Headers」
（当前 Tab 全部，与「复制 Body」并排）。

**⑤ 选中请求填入 API 调试：** domain 纯函数 `http_capture_to_api_request`
（method→HttpMethod match 兜底 GET / url 原始编码整串 / HeaderList→KvItem /
body 按 Content-Type 与 JSON 形态判定 Json|Raw|None）+ 3 单测；**脱敏头
跳过并计数**（掩码值填入必坏，通知提示手动补全）——*此处后被用户验收反馈
推翻：敏感头改为原值明文填入，见下节「反馈修正」与 D-041*；HTTP 详情按钮组新增
「填入 API 调试」——Root::fill_api_debug（服务 draft → set_module 跳页 →
view.apply_draft_after_external_load 重建编辑器；KI-029 纪律：事件回调
捕获外层 window，不 update_in）。

**⑧ 设备管理改造：** IP 框拆成 IP（190px）+ 端口（80px，default_value
5555）两个 use_keyed_state；在线设备卡片新增快捷操作行（is_online 门控）：
**桌面**（绿 House→HOME）/**投屏**（蓝 Cast→Root::start_mirroring_device
组参+跳投屏页）/**关前台**（紫 CircleX→stop_foreground_app，桌面拒绝）/
分隔线/**重启**（橙 RotateCw）/**关机**（红 Power）——危险两项 AlertDialog
Danger 二次确认（confirm_power，文案同快捷操作页）；执行经 Root 代理方法
（device_quick_home/stop_foreground/power，函数页无 window 的 cx.spawn
弹不了通知 → Root 是窗口根实体 update_in 有效）。

**⑩ 设置页手动路径 bug 修复 + 文件选择器：**
- **根因（探索确认）**：渲染期同步块每帧把配置值 set_value 回写输入框，
  而 use_keyed_state 每次按键 notify → Root 重渲染 → 逐键抹掉用户输入，
  「应用」提交的始终是旧值（=点了没反应）。修复：PathInputState 包装
  （input + synced_from），只在配置**真的变化**时回写一次，打字零干扰；
  apply_manual_* 补 tracing 日志。
- **静默回退不再静默**：AdbInfo/ScrcpyInfo 增 manual_rejected 字段
  （配置有值但选定结果不是它 = 探测失败），设置页红色警告条显示
  「手动指定的 X 路径不可用，已回退自动检测：<路径>（文件不存在/无法执行）」。
- **DirPickerView 扩展文件模式**：new_file(allowed_names)（文件名精确匹配
  大小写不敏感）、文件行单击选中（accent 高亮）、底部提示「已选择：X」、
  确认按钮「选择此文件」（未选中禁用）、文件模式隐藏「记住默认」勾选；
  Root::open_file_picker(title, start, allowed_names, on_done)。设置页
  ADB/scrcpy 输入框旁加「浏览…」——选中即自动应用（写输入框 synced_from
  同步 + apply_manual_*）。

**① Linux 支持补齐：**
- `reveal_in_file_manager` Linux 分支从空实现补为 `xdg-open <父目录>`
  （先试 FileManager1.ShowItems 精确选中，但 dbus-send .output() 会阻塞
  最长 25s 违反约束 3.4-1，改为纯 spawn xdg-open 打开父目录）；
- **标题栏窗口按钮 Linux 失效修复**：核对 gpui-pre-linux 0.3.16 源码，
  X11/Wayland 的 on_hit_test_window_control **均为空实现**——原 window_button
  只挂 window_control_area（NC 命中测试）在 Linux 上是死按钮。补 on_click
  兜底（minimize_window/zoom_window/close）；**关闭先显式 save_on_close 再
  remove_window**（remove_window 不触发 on_window_should_close，直接调会
  绕过 KI-006 配置保存）。Windows 不受影响（NC 命中测试拦截，普通 click
  事件不派发，无双执行——gpui-pre-windows events.rs HTCLOSE/HTMINBUTTON
  处理路径核实）；
- locator/scrcpy_locator 补 Linux 常见路径（/opt/android-sdk、
  /usr/local/lib/android-sdk、snap、flatpak exports/bin）；
- local_quick_roots 补 Linux 挂载点（/media、/mnt、/run/media）。
- **验证方式如实说明**：本机无 Linux 链接器与 C 交叉工具链（cc-rs 需要
  x86_64-linux-gnu-gcc），无法 cargo check 整包；改为抽取全部 4 处
  cfg(target_os="linux") 代码做 rustc --target 交叉类型检查（exit 0），
  并用「故意注入类型错误应报错」反向验证确证分支真被编译。**运行时行为
  （标题栏按钮/xdg-open/窗口装饰）待用户在 Linux 实测**。

**阶段 1 验证（2026-12-24）：**
- 239/239 测试（新增 3：http_capture_to_api_request 的方法与 url 与 body/
  脱敏头跳过并计数/未知方法兜底 GET）；debug/release 双构建零 rustc
  警告；clippy 相对 R5 基线新增清零（引入 2 条 let_unit_value 当轮修复）；
  Linux 交叉类型检查通过（含反向验证）。
- 真机实测（KI-027 纪律，target/r6check 独立构建 + PID 24776 锁定 +
  副屏 TOPMOST + PostMessage/WM_CHAR + OCR/剪贴板/config/adb 四重断言；
  用户 release 实例全程未受影响）：
  1. ⑧ IP/端口双框确认（占位「如 192.168.1.100」+「5555」）；五快捷按钮
     渲染；**重启**：Danger 确认框（标题/目标设备 GEY6R20521019554/中断
     警告）→ 取消 → uptime 865240→865246 连续零副作用；**桌面**：.9 前台
     从 medicalcare → launcher3（mFocusedApp 断言）；**关前台**：桌面前台
     拒绝（launcher3 PID 920 存活 + 通知「当前前台是桌面…无需关闭」）、
     settings 前台真关（PID 5468→空 + 通知「已关闭前台应用」）；**投屏**：
     scrcpy 进程启动（窗口标题「ADB Desk 投屏 - 172.16.14.9:5555」）+
     自动跳投屏页 + 停止后进程 0 残留。
  2. ⑩ 手输新路径不被抹除（config adb_path 真实写入 = 旧代码此处必为空）；
     无效路径 → 红色警告条「文件不存在…已回退自动检测」（消除静默）；
     「浏览…」→ 自绘文件选择器（标题「选择 adb 可执行文件」/快捷入口/
     多级目录导航/**文件行 adb.exe 列出**）→ 单击选中（底部「已选择：
     adb.exe」+ 按钮变「选择此文件」）→ 确认自动应用（config 写入所选
     路径）；「重新自动检测」清空恢复。
  3. ④ 网络监控：pcap 回放 15 条 HTTP → 详情「复制 Headers」剪贴板实证
     1182 字符逐行 `Name: Value`；Headers 展开逐行渲染（X-Frame-Options
     SAMEORIGIN 等）；单条复制剪贴板实证 `Content-Type: application/json;
     charset=utf-8`（恰 45 字符）。
  4. ⑤「填入 API 调试」：跳转 + URL 原始百分号编码整串回填 + Headers Tab
     Host/Accept-Encoding/User-Agent/Keep-Alive 四头回填 + 通知「跳过 1 个
     脱敏头（Authorization/Cookie 等）请手动补全」。
  5. ② 设备信息页：静态 CPU 卡已删；监控条 CPU 栏三行 8%/4.19 GHz/
     arm64-v8a（ABI 并入生效）。
  6. 1280×800 布局回归：网络监控 max_x=1263 / 设备管理 1256 / 设备信息
     1256 / 快捷操作 1248，全部 <1280 无溢出。
  7. 零残留：测试实例优雅关闭；scrcpy 进程 0；设备端 .9/.18 代理均 `:0`、
     tcpdump 0（清掉我手动抓包遗留的 1 个孤儿 PID 6853）、tmpfile 0；
     .9 前台恢复 com.itc.medicalcare（测试曾关闭 settings/回桌面）；
     shots/ 与 target/r6check 删除；用户 release 实例配置未被触碰。
- 阶段 1 遗留：Linux **运行时**行为待用户 Linux 环境实测（类型检查已过）。

## 返工 R6 阶段 1 反馈修正（2026-12-24，用户反馈第⑤点：填入 API 调试
应复制敏感头原值明文，D-041）

用户验收阶段 1 时反馈：「填入 API 调试」跳过 Authorization/Cookie 等敏感头
导致填入不可直接使用，要求复制重要信息、明文不乱码。

**根因：** HttpCapture「存储即脱敏」（两处采集点在构造记录时就把敏感头
变掩码，原值当场丢弃），跳过是被迫行为。

**修正（D-041 分层隐私模型：展示/导出仍脱敏，跨模块重放用原值）：**
- HttpCapture 增**仅内存**字段 `raw_sensitive_headers`（`#[serde(skip)]`，
  不进导出 JSON/HAR、不持久化）；`extract_sensitive_headers` 在脱敏前保留
  原值（proxy_service::record_http 与 root_capture::build_http_record 两处
  采集点 + 孤立响应构造点补空）；
- `http_capture_to_api_request` 返回改 (请求, 原值填入数, 缺原值跳过数)：
  敏感头按头名（大小写不敏感）从 raw_sensitive_headers 还原原值填入；
  原值不可得（旧版导出文件回读）才跳过计数——诚实降级不静默；
- UI：按钮 tooltip 改「敏感头以捕获原值填入，可直接发送（列表展示仍脱敏）」；
  通知三分支（含 N 个敏感头原值/N 个无原值请手动补全/常规）。
- **明文无乱码依据：** 原值与展示值同一解析链（httparse+from_utf8_lossy），
  ASCII 值经编辑器（UTF-8）与 ureq 发送无二次编码；真机实证回显服务器收到
  字节与捕获原值逐字符一致。

**验证（2026-12-24）：**
- 240/240 测试（改写 2：敏感头以原值填入/未知方法兜底；新增 1：原值不可得
  跳过并计数；代理端到端测试补 3 断言：展示侧掩码 Bea***890、raw 字段原值
  完整、导出 JSON 不含原值只含掩码）；debug/release 双构建零 rustc 警告；
  clippy 相对基线零新增（触及文件零警告）。
- 真机实测（KI-027 纪律：target/r6fix 独立构建 + PID 22256 锁定 + 副屏
  TOPMOST + PostMessage + OCR/剪贴板/日志/回显服务器四重断言）：
  1. 构造 pcap（GET /api/v1/patient/list?ward=3，Authorization: Bearer
     TOK-PLAIN-7788XYZ + Cookie: sid=abc-session-token; theme=dark）→
     「回放 pcap」系统文件框自动填路径 → 日志「解析完成 → 1 条记录」；
  2. **展示侧仍脱敏**：详情请求 Tab Headers 5 条；「复制 Headers」剪贴板
     实证 `Authorization: Bea***XYZ（已脱敏）`、`Cookie: sid***ark（已脱敏）`；
  3. **填入原值明文**：「填入 API 调试」→ 日志「5 个头」（此前 2 个）→
     通知「已填入 API 调试（含 2 个敏感头原值，可直接发送）」→ Headers Tab
     OCR 实证 `Bearer TOK-PLAlN-7788XYZ`（OCR 字形误差 I→l）与
     `sid=abc-session-token; theme=dark` 完整回填；
  4. **端到端可发送**：点「发送」→ 宿主机 18099 回显服务器记录实际字节
     `authorization: Bearer TOK-PLAIN-7788XYZ`、`cookie: sid=abc-session-token;
     theme=dark`（与捕获原值逐字符一致，无掩码无乱码）→ 响应 200/ECHO-OK/
     13ms 正确渲染；
  5. **隐私边界确认**：api_debug.json 历史里 `request_headers` 仍是掩码
     `Bea***XYZ`；`request` 完整定义含原值属**既有行为**（「收藏后可原样
     重发」设计，用户手输敏感头同样落盘），非本次引入，已在 D-041 如实标注。
- 零残留：测试实例优雅关闭、回显服务器停止、4 个孤儿 track-devices adb
  清理（adb server 2960 与既有 shell 5812 不动）、shots/ 与 target/r6fix、
  target/m5check 删除；用户 release 实例未运行（本轮开始时已自行关闭）。
- 环境插曲如实记录：测试初期副屏 TOPMOST 窗口被杂散输入连点 12 次页面切换
  （KI-027 同族），停止受扰后才开始断言；PowerShell Start-Process 重定向的
  日志文件在实例死后仍被句柄占用（孤儿 adb 继承），按「父进程已死」判据
  清理后删除成功。

## 第十三阶段 N1 协议验证记录（2026-12-24，真机脚本验证，未写产品代码）

用户提出「设备发现」新需求后，按验证优先纪律**先脚本证明协议可用再写
Rust/UI**。验证方式：PowerShell `System.Net.Sockets.UdpClient` 独立脚本
（置于系统临时目录 `Temp/itc_verify/`，**不进项目、不触碰任何项目代码**，
验证完成后连同日志一并删除）。环境：桌面 172.16.14.212（以太网）↔ 设备
172.16.14.9:5555（rk3568，前台 com.itc.medicalcare，system uid=1000）。
全程只用 adb 命令与临时脚本，未执行 cargo（用户另一窗口正在改 R6 阶段 2
代码，避免抢占 target 锁）。

**验证前预检（只读）：**
1. `medicalcare` 进程存活（PID 11579）；
2. **UDP 16666 确在监听**——首次按十六进制 4116 误查为空（16666 实为
   **0x411A**），更正后在 `/proc/net/udp6` 找到全零地址（通配）:411A、
   uid=1000、状态 07（未连接=监听态）；经 `su 0 sh -c 'ls -l /proc/11579/fd'`
   确认 inode 43751125 → `fd 105 -> socket:[43751125]`，**归属 medicalcare
   进程**；
3. adb 基线：`adb_enabled=1`、`service.adb.tcp.port=5555`、`uptime=613272s`；
4. 桌面与设备 eth0 同 /24 网段（172.16.14.212 ↔ 172.16.14.9）。

**① FIND_DEVICE 发现流程 — 通过。** 发送 85 字节发现包（首行占位
`ITC/1.1 200 OK` + `ACTIONCODE: MedicalRequestNet` + `CMD: MedicalServer`
+ `DEVICE_TYPE: ANY`）单播至 `172.16.14.9:16666` → 收到 **383 字节完整
响应**，字段全部解析成功：`DEVICE_NAME: dev`、`DEVICE_TYPE: slave`、
`CHIP_INFORMATION: rk3568_11`、`IP_0: 172.16.14.9`、
`MASK_0: 255.255.255.0`、`GATEWAY_0: 172.16.15.254`、
`PHYSICAL_ADDRESS_0: 42-4C-45-fc-23-63`、`DNS_0: 8.8.8.8`、
`IP_1`~`DNS_1` 为 0、`Content-Length: 1`、`END`。

**② OPEN_ADB 远程开 adb — 通过。** 把响应里的 `PHYSICAL_ADDRESS_0`
**原样回传**（不做冒号/短横线转换）作为 `PHYSICAL_ADDRESS` 单播下发 →
设备回执 76 字节：`ITC/1.1 200 OK` / `ACTIONCODE: MedicalRequestOpenAdb`
/ `CMD: MedicalClient` / `END`（与源码 `openADB()` 拼装格式逐行一致）。
**设备端 logcat 决定性证据**：`开启adb 111` → **`开启adb 222`**——源码中
222 这行只在 `physical_add_send.equals(SystemApi.get().getMac())` 通过后才
打印，故证明 **MAC 比对成功、`openADB()` 与 `ADBManager.openADBStartTimer()`
均已执行**。发包前后 `adb shell echo ALIVE` 正常、`adb_enabled=1`、
`tcp.port=5555` 均未变化（该设备 adb 本就开启，故未受干扰）。

**③ 包格式正确性 — 实证。** 设备端 logcat 全程 `while port:16666` +
`receive 等待信息，阻塞中:DExecutor-1` 循环未中断。若报文缺必需字段会
NPE → `exit()` → 重启线程并出现约 2 秒空窗，实测无空窗，说明两种包
都被完整正确解析。

**④ 规划中两个未知已解：**
- `UdpBroadcastThread` **确实 App 启动即常驻**（见预检 2 的 socket 归属
  证明）——救援前提成立，但 App 未装/未启动/被杀时全部失效，须写进界面
  能力边界；
- `appType` **不为 null**——若为 null 则 `appType.equals(deviceType)` 会
  NPE 导致无响应，实测 `DEVICE_TYPE: ANY` 正常命中并应答。

**⑤ 三个新发现（原规划未涵盖，已写入 DEVELOPMENT_PLAN 实现要求）：**
1. **子网定向广播无效**：发往 `172.16.14.255:16666` **无任何响应**；发往
   `255.255.255.255:16666` 才有响应。故发现流程须用受限广播，已知 IP 时
   优先单播（最干净、无回环干扰）。
2. **自身回环必须过滤**：桌面 bind 16666 后向 16666 广播，会收到来自
   **桌面自身 IP**（172.16.14.212:16666）的包，其 `CMD: MedicalServer`
   （即我们发出的命令本身）。**必须按 `CMD: MedicalClient` 过滤**，否则
   设备列表会混入"桌面机"幽灵条目——实证了规划中该条判断。设备端自身
   也收到了自己回发的 `MedicalClient` 响应包（logcat 可见 `port:58674`），
   但因 `cmd != MedicalServer` 未二次触发，**设备不会自激**。
3. **协议生态含非 Android 设备**：广播扫到 `172.16.13.165`——
   `CHIP_INFORMATION: ESP32-3.2.3-12222`、`DEVICE_TYPE: switch_new`、
   `DEVICE_NAME: Controller_0000`、`PHYSICAL_ADDRESS_0: 30-3a-ba-11-79-cc`、
   掩码 `255.255.248.0`（/21）。该 ESP32 单片机**同样实现了本 UDP 协议并
   正常应答**，但没有 adb。其网段（172.16.13.x）与桌面（172.16.14.x/24）
   因 /21 掩码实为同一大网段，故广播可达——**发现结果可能跨子网，列表
   不能假设同 /24**。此发现直接催生用户两条新需求（非 Android 展示灰显、
   批量操作），决策见 D-043。

**⑥ `DEVICE_TYPE` 不可枚举校验：** 实测出现 `slave`、`switch_new`，两者
均不在源码 `typeList`（Doorway/Nurse/Host/BedExtension/Bbs/
DutyRoomExtension/NurseAuxiliaryTerminal）内 → 响应中的类型是自由字符串，
解析须原样保留、**不得用枚举白名单校验**（否则未知类型被静默丢弃）。

**⑦ 附带观察（设备端 App 自身小 bug，不影响功能，如实记录）：**
- logcat 中 `ip:` 字段恒为乱码——源码 `new String(address, UTF_8)` 把 IP
  字节数组当 UTF-8 字符串（应为点分十进制转换）；
- `PLATFORMIP` 判断用 `contains("PLATFORMIP")` 而截值用
  `"PLATFIRMIP: ".length()`（拼写不一致，两串等长故无害）——实现时
  **不得"修正"成 PLATFIRMIP**，否则 contains 判断不过。

**⑧ 仍未测出的一项（须在 adb 关闭的设备上补测）：**
`openADBStartTimer` 方法名中的 "StartTimer" 暗示可能"开 adb + 起定时器
（到点自动关闭）"。验证时该设备 adb 本就开启，发包后连续监控 3 分钟
（6 次采样，16:18:12~16:19:58）`adb_enabled` 与 `tcp.port` 均无变化，
**无法判定是否存在限时关闭**。该项影响救援窗口 UX（是否需倒计时提示、
是否开完立刻自动 `adb connect`），须在 adb 处于关闭状态的设备上实测。

**⑨ 清理与边界：** 临时脚本与 logcat 文件全部删除；设备 adb 状态未改变
（仍 enabled=1、port=5555，与验证前一致）；未发送 UPDATE_IP /
RESTART_DEVICE / SEND_INFORMATION（会改设备网络配置或重启医疗终端，
须用户在场时实测）；未触碰项目代码（工作区 R6 阶段 2 在制文件原样保留）；
未执行 cargo（避免与用户构建抢 target 锁）。

## 返工 R6 阶段 2（2026-12-24，第 3+6 点：截图录屏并入投屏页 + 多设备宫格，D-044）

用户验收阶段 1 通过后开始。四决策沿用规划阶段确认结果（③宫格自动刷新
默认开+可暂停；④fps 默认「不限制」加 60/30/20/15 档）。

**⑥ 合并单页：** 删除「截图与录屏」导航项（nav_items 11→10）与
ui/pages/capture.rs；CaptureView 全部能力迁入 ScrcpyView：截图预览+保存
（export_flow 统一导出）、screenrecord 录屏（时长 30/60/180 下拉+SIGINT
收尾+moov 校验+NeedPull→TransferCenter 拉取闭环+设备端临时文件清理）、
历史 20 条（截图入列可重新预览；录屏走 last_result 面板与原页一致）、
取消录屏 AlertDialog 二次确认。screen_capture_service 实体保留（长驻）。
root.rs 六处 capture_view 同步点全删；set_module 离开投屏页 deactivate
宫格循环（约束 3.4-9）。

**③ 多设备宫格：** 页面注入 Entity<DeviceService>（在线设备列表）+
AdbService Clone（共享路径 Arc）；每格 screencap 缩略图（页面层直调
run_bytes_for_device(serial, exec-out screencap -p, 30s)，D-028 二进制
安全通道 + is_png 校验，不经 ScreenCaptureService——其 latest_screenshot
只存一份绑定单 serial）+ 复选框 + 单卡投屏/停止按钮 + 点卡片设为当前设备
（root.update 直调 select_device，KI-031：不经页面实体中转防二次 lease）；
定时刷新 3/5/10 秒（默认 5）+ 自动刷新默认开 + 页内暂停开关 + 立即刷新，
复用 device_info 代际号+inflight 防堆积模式；离页 deactivate；设备离线
自动清理格子与勾选（订阅 DevicesChanged）；缩略图仅内存不落盘。

**多选/单选投屏：** 「投屏所选设备」对勾选集合循环调 ScrcpyService::start
（本就按 serial 独立会话）；已在投屏自动跳过并计数；「停止全部」批量收尾。

**投屏参数移设置模块：** 设置页新增「scrcpy 投屏参数」区块（分辨率上限/
码率/帧率[不限制,60,30,20,15 默认不限制]/只读/静音/同时录屏/宫格自动刷新/
宫格刷新间隔）；ScrcpyConfig 增 no_audio/grid_auto_refresh/grid_refresh_secs
（serde(default) 旧配置兼容）；domain build_args 增 --no-audio（scrcpy 5.1
--help 实测存在）；设置页变更经 Root::set_scrcpy_params 持久化+推投屏页
（apply_params 实时生效）；投屏页宫格设置走 persist_scrcpy_params（仅落盘
不推回，防 KI-031 重入）。

**验证（2026-12-24）：**
- 242/242 测试（新增 3：--no-audio 组装/默认参数不传 --no-audio 与
  --max-fps/config 默认值与旧文件兼容）；debug/release 双构建零 rustc
  警告；clippy 相对阶段 1 基线零新增（顺带把 capture.rs 迁移带来的 2 条
  ptr_arg 修掉，总数 41→39）。
- 真机实测（KI-027 纪律：target/r6stage2 独立构建 + PID 14492 锁定 +
  副屏 TOPMOST + PostMessage + OCR/日志/进程/设备端四重断言；6 台在线
  设备——GEY6R20521019554/R9WNB0MKQ5J/.9/.18/49.92/49.97）：
  1. 导航 10 项（「截图与录屏」已消失，scrcpy 投屏上移到原位置）；
  2. **宫格**：6 台设备卡全部渲染（复选框+名称+缩略图+更新时间戳）；
     定时刷新实证（7 秒间隔两次截图时间戳推进 17:26:2x→17:27:3x）；
     暂停后 13 秒时间戳冻结；暂停态「立即刷新」时间戳恢复推进 17:29:00；
  3. **多选投屏**：勾选 2 台 →「投屏所选设备」→ 日志两会话独立启动
     （代际 1/代际 2）→ scrcpy 进程 2 个窗口标题正确；「停止全部」→
     两会话 code=0 优雅退出（WM_CLOSE），scrcpy 进程零残留；
  4. **投屏中 screencap 无冲突**（用户要求核验项）：两会话投屏进行中
     宫格时间戳持续推进（17:31:37）零失败文案——adb server 并发实证无互斥；
  5. **截图回归**：右栏「截图」→ 日志「截图成功：GEY6R20521019554
     （10197 字节）」→ 预览渲染；
  6. **录屏闭环回归**：切当前设备（点宫格卡片 → 日志「切换当前设备：
     R9WNB0MKQ5J」实证 KI-031 路径安全）→ 开始录屏 → 60 秒上限自然结束
     （screenrecord 2000x1200 编码器拒绝自动降 1280x720 如实记录）→
     NeedPull → TransferCenter 拉取 → **moov 完整性 true** → 设备端临时
     文件清理 → 底部任务进度面板显示完成；GEY 设备无 screenrecord 二进制
     时服务中文报错+临时文件清理（既有行为回归正常）；
  7. **设置页参数区**：「scrcpy 投屏参数」区块渲染（三下拉+四开关）；
     fps 下拉五档齐全；选 30fps → config.toml `max_fps = 30` 落盘；
     开静音 → `no_audio = true` 落盘；
  8. **参数生效端到端**：回投屏页启动投屏 → scrcpy 进程命令行实证
     `--max-fps 30 --no-audio`（设置页参数经 apply_params 推页生效）；
  9. 1280×800 布局回归：投屏页 max_x=1248、设备管理页 1248，无溢出；
  10. 零残留：测试实例 WM_CLOSE 优雅关闭；孤儿 track-devices adb 按
     「父进程已死」判据清理 1 个（adb server 与用户实例 13860 的 adb
     不动）；设备端录屏临时文件零残留；.9 前台仍 com.itc.medicalcare、
     两设备代理 :0；shots/ 与 target/r6stage2 删除；测试 mp4 产物删除；
     用户实例（target/debug PID 13860）全程未受影响。
- **环境插曲如实记录**：实测期间用户自己的一个 scrcpy 会话（49.97，
  PID 22700）退出——核查 device_service 日志为 49.97 设备 17:37 自行
  「离线」导致流自然结束，与本测试实例的 stop_all 无关（stop_all 只遍历
  本实例会话表；第一次停止全部后该进程仍存活，其后设备掉线才退出）。
- 阶段 2 无遗留问题。

## 返工 R6 阶段 3：文件管理改造（2026-12-24）

按用户反馈第 7 点（D-045）：隐藏本地栏 / 列表↔宫格 / 左右栏宽拖拽 /
txt 预览编辑+搜索+保存回写 / 记住样式。

**实现：**
- **配置段 `[file_manager]`**：`FileManagerConfig { show_local_pane,
  view_mode(list/grid), local_pane_width }`，serde(default) 旧配置兼容；
  UI 层钳制 240~720，渲染再按可用宽度钳制（设备栏保底 280）。
- **隐藏本地栏**：顶部工具条「隐藏本地栏/显示本地栏」按钮，隐藏后设备栏
  占满整页（分隔条与本地栏不渲染）。
- **列表 ↔ 宫格**：顶部「宫格视图/列表视图」按钮，设备栏与本地栏同时生效；
  宫格复用虚拟 ListState 按「行 × 列」渲染（行高 92+8），列数按栏宽估算
  （最小格 96 + 间距 8，扣侧栏 220/折叠 48 与页内边距 32），末行补空位
  保持等宽；点击/选中/多选拖拽与列表一致；布局键变化才重置列表。
- **左右栏宽拖拽**：本地栏与设备栏之间 6px 分隔条（复用 network_monitor
  col_resize_handle 模式：on_drag 记起点，on_drag_move 只改内存宽度），
  Root::save_on_close 读 FileBrowser::style() 写 config.file_manager 落盘。
- **txt 预览编辑+搜索+保存回写**：TextareaState + searchable(true)
  （gpui-kit 0.13.0 实际 API 核对；Ctrl+F/Cmd+F 或「搜索」按钮
  open_search 打开内建搜索面板）；含 NUL 回退只读；不截断内容（防保存
  丢数据）；订阅 InputEvent::Change 维护 dirty；本地保存 background
  executor 写文件，设备端写临时文件 → 新增 `file_service::push_oneshot`
  （adb push argv 直传 60s 超时，仿 pull_oneshot）→ 删临时文件；覆盖设备
  文件前 AlertDialog Danger 二次确认；有未保存修改关闭时二次确认。
- **Root 接线**：FileBrowser::new 传入样式与 sidebar_collapsed；
  save_on_close 落盘；toggle_sidebar 同步（宫格列数估算用）。

**修改文件：**
- crates/adb-desk/src/config.rs（FileManagerConfig/FileViewMode + 单测）
- crates/adb-desk/src/services/file_service.rs（push_oneshot）
- crates/adb-desk/src/ui/pages/file_manager.rs（样式/双视图/拖拽/编辑器）
- crates/adb-desk/src/ui/root.rs（传参/save_on_close/侧栏同步）
- docs/DECISIONS.md（D-045）、docs/DEVELOPMENT_PLAN.md、docs/PROGRESS.md

**验证（2026-12-24，本机 macOS；界面/真机验证按新分工由用户执行）：**
- `cargo check --all-targets`、`cargo test`：**246/246 通过**（新增 4：
  文件管理配置默认值与旧文件兼容 / 本地栏宽度钳制 / 宫格列数计算 /
  栏宽拖拽增量与钳制）；
- debug/release 双构建成功（零 rustc 警告；release 仅既有 build.rs
  解压自带工具提示）；clippy 本次改动文件零新增警告；
- 启动实测：应用在 macOS 正常启动，退出落盘 config.toml 出现
  `[file_manager]` 默认段（show_local_pane=true / view_mode="list" /
  local_pane_width=480.0），旧配置兼容与序列化实证；
- **界面/真机验证由用户执行**（用户指示 2026-12-24，已写入 AGENTS.md
  第 5 节第 10 条与第 6 节汇报格式）：AI 不再做截图/界面自动化；请用户
  按「用户验证清单」测试：隐藏本地栏布局、宫格/列表切换与多选拖拽、
  分隔条拖拽与 save_on_close 落盘、设备端 txt 编辑保存回写（push_oneshot
  + 二次确认）、本地 txt 编辑保存与内建搜索面板。

**阶段 3 用户反馈修正（2026-12-24）：**
- **① 左右栏拖拽失败且非实时**：根因 = gpui `on_drag` 构造回调第二参
  是「光标相对元素原点的偏移」（cursor_offset）而非窗口绝对坐标；旧公式
  `start_w + (mouse_x − 小偏移)` 恒为巨大值 → 每次都被钳到 720（表现为
  拖不动/不跟手）。修复：记录 `cursor_offset_x`，首次 `on_drag_move` 用
  handle 的 `bounds.origin.x + 偏移` 补算绝对起点，之后按固定起点 +
  当前鼠标 x 实时算宽（`pane_width_from_drag` 纯函数 + 单测）；
- **② 宫格文件名左对齐**：宫格卡片的名称与大小两行 Label 加
  `.text_center()` 居中显示（设备栏/本地栏一致）；
- **③ 验证分工**：按用户指示写入 AGENTS.md（AI 只写并跑单元测试，
  界面/真机/截图类验证由用户执行，汇报附「用户验证清单」）。
- **同源隐患（未改，待用户决定）**：network_monitor.rs 的
  `col_resize_handle` 使用同样的 `on_drag` 起点写法（M5 列宽拖拽可能
  同样一跳即到钳制上限），本次未在需求范围内，如需一并修复请告知。

## 返工 R6 阶段 4：自带工具精简（2026-12-24）

按用户决策 ②（D-039 修订）：全平台只自带 scrcpy、去掉 platform-tools。

**第一步解包核验（实证）：** tools/ 下四个 scrcpy 包均含真实 adb：
- `scrcpy-linux-x86_64-v5.2.tar.gz`：`adb`（ELF 64-bit x86-64 可执行）
  与 `scrcpy`；
- `scrcpy-macos-aarch64-v5.2.tar.gz` / `scrcpy-macos-x86_64-v5.2.tar.gz`：
  `adb` 为 Mach-O universal（x86_64+arm64，实测 `adb version` =
  37.0.4-17106620 可运行）与对应架构 `scrcpy`；
- `scrcpy-win64-v5.2.zip`：`adb.exe`（PE32）与 `scrcpy.exe`（PE32+）。
结论：全平台可去掉 platform-tools，自带 scrcpy 包内 adb 作最后兜底。

**实现：**
- build.rs：删除 platform-tools 解压分支，只解压 scrcpy 到 exe 旁
  `tools/scrcpy/`；解压后若目录内缺 adb 输出 `cargo:warning` 提示；
  头部注释同步（D-039 修订）；
- AdbLocator：最后兜底候选改为 `tools/scrcpy/` 内 adb（仍排全部系统
  候选之后，source「程序自带」）；删除 `bundled_platform_tools_dir()`；
  `bundled_scrcpy_dir()` 抽 `scrcpy_dir_beside(exe)` 纯函数便于单测；
- 文档：AGENTS.md 3.1-2/3、DECISIONS.md D-039 修订、DEVELOPMENT_PLAN.md；
- `tools/platform-tools-*.zip` 不再被构建使用（本地文件未删；tools/ 本就
  .gitignore 不入库）。

**验证（本机 macOS；界面/真机验证按新分工由用户执行）：**
- `cargo test`：**247/247 通过**（新增 1：自带 scrcpy 目录解析含 adb 路径）；
- 清空 target/debug/tools 后强制重跑构建脚本：产物只有 `tools/scrcpy/`
  （含 `adb` 与 `scrcpy`），无 platform-tools 目录；
- `cargo build`（debug）通过。

## 第十三阶段 N1 实现：设备发现（模块 M，2026-12-24）

用户确认 R6 阶段 4 后指示「先启动第十三阶段」。按 DEVELOPMENT_PLAN.md 里程碑
拆分（N1 发现 / N2 开 adb / N3 改 IP+重启 / N4 平台信息默认不做），本次落地
**N1 协议验证后的 Rust 服务 + UI 发现列表**（D-042/D-043，决策见 D-046）。
N2/N3 未开工（等 N1 真机验收后继续；N3 批量改 IP 方案须先与用户确认）。

**新增/修改文件：**
- 新增 `domain/udp_rescue.rs`：协议常量（UDP_PORT=16666、五个 ACTIONCODE、
  CMD 方向常量、HEADER_LINE）；`parse_itc_message`（ITC 开头校验/键值解析/
  END 终止/空值容错/首键保留）；`build_message` + `build_find_device_packet`
  （与 N1 真机实证 85 字节逐字节一致）；`parse_device_response`（ACTIONCODE=
  MedicalRequestNet + **CMD=MedicalClient 方向过滤**——丢弃自身广播回环与
  其它命令回执 + 必需 MAC/IP）；`upsert_device`（按 MAC 归一去重、保留首次
  顺序、以最新为准）；`classify_chip`（非 Android 前缀 ESP32/ESP8266/STM32 等
  →灰显；Android SoC 前缀 rk/msm 等；未知→默认可操作）；`DEVICE_TYPE` 自由
  字符串原样保留不白名单校验。
- 新增 `services/device_discovery.rs`：`DeviceDiscoveryService`（无状态 Clone）
  ——`discover`（阻塞 socket 操作经 `background_executor().spawn`，D-031 先例）
  / `discover_blocking`（bind 0.0.0.0:16666 → set_broadcast → read_timeout 100ms
  → 发送 → 2.5s 收集窗口内 recv_from 解析去重 → socket 释放）/ 软取消
  `Arc<AtomicBool>`（最多 100ms 响应）/ `broadcast_target()` 受限广播
  255.255.255.255:16666（N1 实证子网定向广播无效）/ `unicast_target(ip)`；
  `DiscoveryError` 中文错误（绑定失败说明端口被占用可能）。
- 新增 `ui/pages/device_discovery.rs`：`DeviceDiscoveryView` 实体页面——
  能力边界与风险常驻横幅（ITC 专用协议/App 未运行无效/协议无鉴权/广播仅
  同子网/Windows 防火墙 16666 入站/非 Android 如实展示但不可操作）；「开始
  发现」/「取消发现」+ 可选单播 IP 输入（留空=受限广播，非法 IP 中文警告）；
  发现列表（名称/芯片+类型标签/类型/ADB 已在线辅助标记/IP/MAC/掩码/网关/DNS/
  来源 IP）；非 Android 行灰显 + 复选框禁用 + tooltip「非 Android 设备，
  不支持 ADB 操作」；批量选择条（全选可操作设备/清空勾选/已选 N 台/已跳过
  M 台非 Android 设备提示，复用应用管理页批量卸载交互模式）；代际号丢弃旧
  结果 + 离页 `deactivate` 取消；扫描开始/结果写 operation_log（record）；
  进页不自动发送（合规：绝不静默发送）。
- `ui/pages/mod.rs`：新增 `ModulePage::DeviceDiscovery`（标题「设备发现」、
  图标 Radar、玫红色相）；`nav_items` 10→11（排在设备管理之后）；render 占位分支。
- `ui/root.rs`：`device_discovery_view` 字段 + set_module 懒创建（KI-012）+
  离开页 deactivate + render 分发。
- `domain/mod.rs` / `services/mod.rs`：模块声明。
- `docs/ARCHITECTURE.md`：核心原则第 2 条按通路限定修订（ADB 通路只由
  DeviceService；模块 M UDP 发现通路独立，仅 adb connect 后汇合）；目录树、
  状态管理、3.4j 数据流、服务依赖关系同步。
- `docs/DEVELOPMENT_PLAN.md`：第十三阶段 N1 标记编码完成待验证；D-046 记录。
- `docs/DECISIONS.md`：新增 D-046。

**验证（本机 macOS arm64，无 ADB 真机；界面/真机验证按新分工由用户执行）：**
- `cargo test --offline`：**258/258 通过**（新增 11：domain 8 个——发现包
  85 字节逐字节一致/真机 Android 响应解析/ESP32 响应类型保留与灰显/方向过滤
  自身回环与非发现报文/畸形报文与缺 MAC、IP 忽略/通用报文容错/按 MAC 去重/
  芯片类型判定；service 3 个——本地回环模拟设备端到端收集过滤回环并按 MAC
  去重且 ESP32 不可操作/取消标志立即结束/广播与单播目标端口一致）。
- `cargo build --offline`（debug）与 `cargo build --offline --release`：均通过、
  rustc 零警告。
- `cargo clippy --offline --all-targets`：本次新增代码零警告（顺带修正初版
  2 条 question_mark / enum_variant_names）；总数 39（与 R6 阶段 2 基线一致）。
- **未做真机与界面验证**（本机 macOS 无设备，且按 AGENTS.md 5.10 验证分工
  由用户执行）——真机发现列表、非 Android 灰显、Windows 防火墙入站 16666
  等见汇报中的「用户验证清单」。

## 第十三阶段 N1 修正（2026-12-24，用户反馈：连续点击两次「开始发现」第二次报端口占用）

**用户反馈：** 第一次发现完成（发现 0 台，2.5s）约 4.6 秒后再次点击「开始发现」，
日志报 `绑定本地 UDP 端口 16666 失败：Address already in use (os error 48)`，
后续点击持续失败。

**定位（本机 macOS 核查）：**
- 原实现每轮发现都独立 `bind 0.0.0.0:16666` → 发送 → 收集 → Drop；纯 Rust
  最小复现（bind/广播/300ms 收集/Drop 连续三轮）三次均正常，且实测 Rust std
  套接字带 CLOEXEC（子进程 `/bin/sleep` 不继承 UDP fd）。
- 现场核查：本机 UDP 16666 存在一个残留套接字（netstat 显示 pid 20516，
  但进程表中已无该 PID；发包后其 Recv-Q 会增加，说明套接字仍在接收），
  `lsof -nP -iUDP` 无法归属到任何存活进程——疑为旧实例异常退出后内核未及时
  回收的残留。因此无法把该次报错完全归因于应用代码，但「每轮重新 bind 固定
  端口」的设计本身脆弱（任何释放延迟/残留占用都会直接报错），必须修正。

**修复：**
- `services/device_discovery.rs`：`DeviceDiscoveryService` 改为内部持有
  `Arc<Mutex<Option<Arc<UdpSocket>>>>`（Clone 共享）；首次发现绑定一次
  0.0.0.0:16666 并缓存，后续轮次复用同一 socket，不再重新 bind；每轮发送前
  `drain_pending`（1ms 读超时读空）清空积压旧报文，防陈旧设备混入；绑定失败
  不缓存失败态，下次点击可重试；错误文案补充「若是上次异常退出残留的套接字，
  重启系统后可释放」。
- `ui/pages/device_discovery.rs`：扫描中状态更明确——状态行显示 Spinner
  （主色）+「正在发现设备（目标，最多等待 2.5 秒）…」主色文字；空态列表同时
  显示 Spinner +「正在搜索网段内应答设备…」；扫描中按钮为「取消发现」，完成
  后恢复「开始发现」，再次点击直接复用套接字发起新一轮（不再报错）。
- `docs/DECISIONS.md` D-046 第 2 条同步修订（单次独立 socket → 跨轮次复用）。

**验证：**
- `cargo test --offline`：**260/260 通过**（新增 2：`复用套接字发送前清空积压旧报文`、
  `复用同一套接字连续两轮发现均正常`）。
- `cargo build --offline`：通过，rustc 零警告；`cargo clippy --all-targets`：
  新增代码零警告（总数 39 与基线一致，顺带修正 1 条 while_let_loop）。
- **本机环境提示（需用户处理）：** 当前 macOS 上 UDP 16666 仍被上述残留套接字
  占用（pid 20516 已不存在，无法 kill），新构建首次绑定仍会失败；需重启系统
  释放该残留后再验证（重启后首次点击即可绑定成功，后续重复点击复用 socket）。

## 返工 R7：用户反馈四项修正（2026-12-24）

用户反馈：0. 第十三阶段当前无设备可被发现，**先挂起、明天继续**（N1 保持
「编码完成待真机验证」状态，不继续 N2）；2. 设备管理重命名弹窗未保留上次
输入的名字；3. 设备管理 IP 输入框连接失败后切换模块再回来内容丢失；4. 文件
管理、Logcat、应用管理、设备信息进程列表、网络监控可滚动但无滚动条。

**修正内容：**
- **重命名回填**（`ui/pages/devices.rs`）：`device_card` 取 `device.alias`
  传入 `open_alias_dialog`，对话框创建 `InputState` 时以当前别名
  `default_value` 回填（留空清除语义不变，再次编辑在原名基础上修改）。
- **IP/端口输入保留**（`config.rs`、`ui/pages/mod.rs` RootSnapshot、
  `ui/root.rs`、`ui/pages/devices.rs`）：`AppConfig` 新增
  `wireless_connect_ip`（默认空）/ `wireless_connect_port`（默认 "5555"，
  `#[serde(default)]` 容器兼容旧配置）；Root 新增 `set_wireless_connect_input`
  在点击「连接」时写回配置并保存（连接失败同样保留，重启后也在）；
  `RootSnapshot` 透传，devices 页创建 `InputState` 时按上次内容回填
  （`use_keyed_state` 随页面卸载释放的根因已确认）。
- **虚拟列表滚动条**（`file_manager.rs` / `logcat.rs` / `apps.rs` /
  `device_info.rs` / `network_monitor.rs`）：gpui `ListState` 未自带滚动条，
  统一在列表容器加 `.relative()` 并叠加
  `Scrollbar::vertical(&list_state).id(...).viewport_from_layout()`
  （gpui-base 已为 ListState 实现 ScrollbarHandle）。文件管理设备/本地两栏
  （列表与宫格共用 ListState）各一条；Logcat 换行/非换行两分支均加，非换行
  外层再包一层横向滚动容器，避免纵向滚动条随横向内容滚出视口；应用管理、
  设备信息进程列表、网络监控各一条。

**验证：** `cargo test --offline` 260/260 通过；`cargo build --offline`
通过且 rustc 零警告；`cargo clippy --all-targets` 总数 39（与基线一致，
本次改动零新增）。界面行为由用户验证（见汇报用户验证清单）。

## 返工 R7 追加修正（2026-12-25，用户反馈三点）

1. **重命名回填光标在末尾**：`open_alias_dialog` 创建 `InputState` 改用
   `set_value`（单行输入光标落在文本末尾；`default_value` 会停在最左），
   再次编辑可在原名基础上继续输入。
2. **IP/端口输入框回车直接连接**：无线连接两个输入框从 `use_keyed_state`
   改为 **Root 长驻实体**（`Root::new` 接收 `window` 创建 `devices_ip_input`
   / `devices_port_input`，按配置回填并用 `set_value` 光标末尾；`main.rs`
   调用处同步传 `window`）；`Root::new` 用 `cx.subscribe_in` 订阅两个输入框
   的 `InputEvent::PressEnter` → `Root::trigger_wireless_connect`（与「连接」
   按钮共用：校验 IP → 记录输入 → 拼 host:port → connect_wireless）；
   `PageContext` 传入两个实体，`RootSnapshot` 移除 wireless 字段（配置字段
   `wireless_connect_ip/port` 保留用于持久化）。跨模块切换内容保留不再依赖
   页面重建回填。
3. **侧栏底部设置整行可点**：`sidebar.rs` 外层加
   `div().id("sidebar-settings-item").w_full().on_click(...)` 覆盖整行，
   内层 `Button` 保留原外观与点击（点文本与点空白处都能进入设置页）。

**验证：** `cargo test --offline` 260/260 通过；`cargo build --offline`
通过且 rustc 零警告；`cargo clippy --all-targets` 总数 39（与基线一致，
本次改动零新增）。界面行为由用户验证。

## 返工 R7 二次修正（2026-12-25，用户反馈三点）

1. **虚拟列表滚动条常驻显示**：gpui-base 默认 `ScrollbarMode::Scrolling`
   （仅滚动时短暂显示、2 秒后淡出；macOS 系统设为「始终显示滚动条」时主题
   还会投影为 `Hover`，只在悬停滚动条区域才显示），因此用户滚动时几乎看不到。
   七处 `Scrollbar::vertical(...)`（应用管理、设备信息进程、网络监控、Logcat
   换行/非换行、文件管理设备/本地）显式加 `.mode(ScrollbarMode::Always)`，
   内容超出视口即常驻显示（内容未超出时 Scrollbar 自身仍不绘制）。
2. **侧栏设置项左对齐 + 整行可点**：上一轮外层 div 包 Button 的方案，因 gpui
   div 默认 flex 且 align-items: stretch 会把 Button 拉满整行，Button 内部
   `justify_center` 导致文字居中。改为自绘行：外层
   `div().id("sidebar-settings-item").w_full().rounded(...).text_sm()` 绑定
   hover/active 样式与 on_click，内层 `h_flex` 左对齐图标 + 文本（折叠时仅图标
   居中），配色/尺寸对齐上方 `SidebarMenuItem`；`sidebar::render` 增加
   `cx: &App` 参数取主题色。
3. **无线连接超时定位与错误提示**：
   - 排查结论：应用 `config.toml` 保存的是 `wireless_connect_ip = "192.168.1.100"`
     （占位示例地址），而本机 `adb devices` 实际设备为 `192.168.1.110:5555`；
     `adb connect` 连不可达局域网 IP 会等 TCP 超时（实测 >16s），应用 15 秒
     强杀并报 `ADB 命令超时（15000ms）：connect 192.168.1.100:5555`。两者用的是
     同一个 adb 与同一个 ADB Server，终端用正确 IP 可立即连上。
   - 改进：`AdbService::connect` 显式 15 秒超时（`CONNECT_TIMEOUT_SECS`）；新增
     `connect_failure_explain` 按输出判定失败（`adb connect` 失败时退出码仍可能
     为 0，如 `failed to connect ... Connection refused/timed out`），按拒绝连接/
     超时/认证失败给出中文解释；`DeviceService::connect_wireless` 超时映射为含
     目标地址的中文提示（建议先用终端 `adb connect <目标>` 验证）；设备管理页
     新增红色错误条优先展示 `last_error`（原先仅空列表时显示错误，连接失败时
     只有蓝色信息条，目标 IP 容易被忽略）。

**验证：** `cargo test --offline` 261/261 通过（新增 `连接失败输出判定` 单测）；
`cargo build --offline` 通过且 rustc 零警告；`cargo clippy --all-targets` 总数
39（与基线一致，本次改动零新增）。界面行为由用户验证。

## 返工 R7 三次修正（2026-12-25，用户反馈：滚动条显示在右下角底部、一滑就消失）

根因：七处虚拟列表把 `Scrollbar` 直接作为裸 `div()` 容器的子元素。gpui-pre 的
`Scrollbar` 元素自身是 `position: absolute` + 宽高 100% 且无 inset；gpui 中裸
`div()` 默认 `display: Block`（非 flex），block 布局下绝对定位子元素的静态
位置落在前一个占满高度的列表之后（容器底部），滚动时滑块移出可视区被裁掉。
gpui-component 的滚动容器用 `div().absolute().inset_0()` 包裹 `Scrollbar`
（`scrollable.rs` 的 `render_scrollbar`）即为规避此问题；`List` 能直接放是因为
其外层是 `v_flex().relative().size_full()`。

修正：`file_manager.rs`（设备/本地两栏）、`apps.rs`、`device_info.rs`、
`logcat.rs`（换行/非换行两分支）、`network_monitor.rs` 共七处统一改为
`div().absolute().inset_0().child(Scrollbar::vertical(...))`。已记录 KI-034。

**验证：** `cargo test --offline` 261/261 通过；`cargo build --offline` 通过且
rustc 零警告；`cargo clippy --offline --all-targets` 警告数与基线一致（本次
改动零新增）。界面行为由用户验证。

## 返工 R7 四次修正：scrcpy 投屏页内存无界增长（2026-12-25，用户反馈严重问题）

用户反馈：scrcpy 投屏模块连接设备后，APP 内存从 <40MB 飙升到 400MB 甚至
越来越多。优先排查结论见 KNOWN_ISSUES.md KI-035：

- **根因：** 宫格缩略图自动刷新（默认开，5 秒/轮）每轮对每台在线设备执行
  `adb exec-out screencap -p` 并 `Image::from_bytes` 生成新图。gpui-pre 的
  `Image::from_bytes` 以字节哈希为 `ImageId`，每次截图内容不同都是新 id；
  而 `img(Arc<Image>)` 走 `window.use_asset` 把解码后的全分辨率
  `RenderImage`（1080p ≈ 8MB、2K ≈ 16MB）永久缓存进 `App.loading_assets`，
  **只有显式 `remove_asset` 才移除**；窗口 sprite atlas 靠 `Weak<RenderImage>`
  判断释放，强引用一直留在 App 缓存里导致纹理也滞留。每 5 秒 × 设备数新增
  8–16MB，几分钟即 400MB+ 并持续上涨。截图预览/历史预览替换、文件管理图片
  预览替换存在同一泄漏路径（触发频率低）。
- **修复：**
  - `ui/mod.rs` 新增 `release_image_asset(&Arc<Image>, &mut App)`：
    `gpui::ImageSource::Image(old).remove_asset(cx)`；
  - `scrcpy.rs`：`refresh_grid` 替换 `cell.image` 前释放旧图（`out.stdout`
    改为 move，去掉多余 clone）；`prune_grid` 移除离线设备单元时释放；
    新增 `replace_preview` 统一替换截图/历史预览并释放旧图；
  - `file_manager.rs`：新增 `FileBrowser::replace_preview`，所有预览状态赋值
    （含 Loading/Text/Error/Editor/Image/None，共 17 处）统一走它释放旧图；
    `set_image_preview` 增加 `cx` 参数。
- 已记录 KI-035（含 gpui-pre 源码依据条款）。

**验证：** `cargo test --offline` 261/261 通过；`cargo build --offline` 通过且
rustc 零警告；`cargo clippy --offline --all-targets` 警告数与基线一致（本次
改动零新增）。内存实际占用需用户真机验证（见用户验证清单）。

## 第十三阶段 N1 修正：设备类型展示与平台判定改按 DEVICE_TYPE（2026-12-25，用户恢复阶段并给清单）

用户指示第十三阶段恢复（Windows 开发机），并要求发现列表按设备类型展示：
「ss_state 是手术状态屏，展示成 手术状态屏（ss_state）」；并明确规则：
「除了明确标明非安卓的都是安卓设备，包括 pda 也是安卓」（决策见 D-047，
已同步修订 DEVELOPMENT_PLAN.md 判定方式/验收标准/风险⑦）。

- **类型映射**（`domain/udp_rescue.rs` `DEVICE_TYPE_NAMES`，25 项）：用户
  清单 19 项 + AppType 枚举补齐 6 项（`ss_state` 手术状态屏、`ss_bbs` 手术
  公告屏、`ss_assist` 手术协同分机、`ss_guest` 手术室分机、`ss_host` 手术
  医护主机、`guard` 门禁）；`doorway` 等重叠项以用户清单中文名为准
  （如 JSON 的 `slave`=医生主机 优先于枚举注释 医护副机）。新增
  `device_type_name` / `device_type_label`：已知 →「中文名（device_type）」，
  未收录 →「未知类型（原值）」，空 →「未知类型」；忽略大小写匹配、展示保留
  原值、不丢弃设备。
- **平台判定**：新增 `PlatformKind { Android, NonAndroid }`、
  `classify_platform(device_type, chip_information)`；明确非 Android 类型
  集合 `NON_ANDROID_TYPES` = `switch`/`switch_new`/`passageway`/
  `mcu_sickbed`/`mcu_doorway`/`mcu_btn_sickbed`/`sickbed`/`poe_speaker`/
  `guard`；其余已收录类型一律 Android（含 `pda`、`bedside`、`icu_guard`）；
  未收录类型回退 `CHIP_INFORMATION` 前缀启发式（ESP32 等 → 非 Android），
  仍未知默认 Android 可操作。移除原 `ChipKind::Android` 判定与
  `ANDROID_PREFIXES`，`classify_chip` 仅作未收录类型兜底。`is_operable()`
  改为 `platform() == Android`；新增 `DiscoveredDevice::type_label()`。
- **UI**（`ui/pages/device_discovery.rs`）：行内「类型：手术状态屏（ss_state）」
  按类型中文名展示（可操作行用正常前景色，非 Android 灰显）；「芯片：」仅
  显示原始 `CHIP_INFORMATION`；删除原「类型未知，默认按可操作处理」标签；
  边界提示/空态文案中的非 Android 示例改为「音频交换机、控制器、走廊屏等」。
- **测试**：新增 `设备类型展示_中文名加原类型码`（25 项映射逐项 + 空值 +
  未收录 + 大小写）与 `平台判定_按设备类型区分且pda属于android`（9 项非
  Android、16 项 Android 含 pda、未收录类型回退芯片兜底）；原芯片启发式测试
  改为`芯片前缀仅作未登记类型的兜底判断`；service 测试改断言 `platform()`。

**验证：** `cargo test --offline` 263/263 通过；`cargo build --offline` 通过且
rustc 零警告；`cargo clippy --offline --all-targets` 警告数与基线一致（本次
改动零新增）。N1 真机验证（含新类型展示与 pda 勾选）由用户执行。

### 补充（2026-12-25，用户补充手术病区/ICU病区/养老系统设备清单）

- 手术病区更正/确认（全为 Android）：`ss_host` **手术室主机**（原名`手术医护主机`）、
  `ss_guest` **手术室对讲分机**（原名`手术室分机`）、`ss_assist` **手术室协同分机**
  （原名`手术协同分机`）、`ss_state` 手术状态屏、`ss_bbs` 手术公告屏。
- ICU 病区新增（均为 Android）：`icu_family` 探视家属分机、`icu_host` 探视医护主机、
  `icu_sickbed` 探视病床分机（`icu_guard`/`nurse`/`duty` 原已有）。
- 养老系统新增（均为 Android）：`screen` 监护大屏、`bedhead` 床位分机；
  `host` 医护主机与普通病区主机同名同包名，统一展示「医护主机（host）」。
- `DEVICE_TYPE_NAMES` 由 25 项扩为 32 项；未新增非 Android 类型
  （`NON_ANDROID_TYPES` 不变）。单测补全新类型展示与 Android 判定断言。
  同步修订 `docs/DECISIONS.md` D-047 与 `docs/DEVELOPMENT_PLAN.md` 映射清单。

**验证（补充后）：** `cargo test --offline` 263/263 通过；`cargo build --offline`
通过且 rustc 零警告；`cargo clippy --offline --all-targets` 警告数与基线一致。

## 第十三阶段 N2 实现：打开 ADB + 自动连接（2026-12-25，D-048）

用户确认设备类型映射后指示「开始 N2 阶段」。按 DEVELOPMENT_PLAN.md 第十三阶段
N2 范围落地 **OPEN_ADB（单个 + 批量）+ 收到回执后自动 `adb connect <IP>:5555`**。

- **domain（`domain/udp_rescue.rs`）**：
  - `ADB_DEFAULT_PORT = 5555`、`adb_connect_addr(ip)` 拼 `<IP>:5555`；
  - `build_open_adb_packet(mac) -> Option<Vec<u8>>`：构造
    `ACTIONCODE: MedicalRequestOpenAdb` / `CMD: MedicalServer` /
    `PHYSICAL_ADDRESS: <MAC>`（真机行数核对 108 字节），MAC 原样回传不转换
    冒号/短横线；MAC 为空/仅空白/含空白或控制字符返回 None 拒绝构造
    （硬性安全规则：绝不发送空 MAC 写报文）；
  - `is_open_adb_receipt(text)`：仅 `ACTIONCODE=MedicalRequestOpenAdb` +
    `CMD=MedicalClient` 视为回执（过滤命令回环与其它命令回执；真机 76 字节
    回执单测锁定）；移除 `action::OPEN_ADB` 的 `#[allow(dead_code)]`。
- **service（`services/device_discovery.rs`）**：
  - 新增 `OpenAdbStatus { Receipt, Timeout, Cancelled }` 与
    `DiscoveryError::{EmptyMac, InvalidIp}`（Send 错误文案改为通用「发送 UDP
    报文失败」）；
  - `open_adb`（异步）/`open_adb_blocking`（同步，先校验并组包：空 MAC 与
    非法 IP 在触碰 socket 前拒绝；单播设备 `ip:16666`，复用 UDP 16666
    socket）；`run_open_adb`（可注入 socket 便于本地回环单测）：
    每次尝试发送前清空积压旧报文 → 等待回执 1.5 秒（
    `OPEN_ADB_ATTEMPT_WAIT`）→ 未收到则保证相邻发送间隔 ≥2 秒（
    `OPEN_ADB_RETRY_INTERVAL`）再重试，最多 3 次（`OPEN_ADB_MAX_ATTEMPTS`）
    → `Timeout`；收到回执立即 `Receipt` 不重发；等待期间 100ms 读超时循环
    检查取消标志；新增 `BATCH_DEVICE_INTERVAL = 300ms` 供页面批量串行间隔。
- **UI（`ui/pages/device_discovery.rs`）**：
  - 行内新增「打开 ADB」按钮（非 Android 灰显 + tooltip「非 Android 设备，
    不支持 ADB 操作」；发现中/操作中禁用并 tooltip 说明）；批量条新增
    「打开 ADB（N）」（`danger`，仅已勾选 Android 设备，已自动跳过非 Android
    台数提示）；
  - 两者均经 AlertDialog `ButtonVariant::Danger` 二次确认：回显全部目标
    （名称/类型/IP/MAC）与全部参数（ACTIONCODE / CMD / PHYSICAL_ADDRESS /
    自动连接地址）及重试节奏；确认后串行逐台执行（相邻间隔 300ms）；
  - 收到回执后经 `AdbService::connect` 自动连接 `<IP>:5555`（最多 3 次、
    间隔 1 秒；失败保留 ADB 原始输出并附中文解释）；逐台结果回写列表行
    （打开中 / 连接中 / 已打开并连接 / 失败原因 / 已取消 + 转圈），发送、
    逐台结果与汇总全部写 operation_log；
  - 发现与打开 ADB 共用 UDP socket 故互斥（一方进行中禁用另一方）；
    「取消操作」与离页 `deactivate` 均置位取消标志并按代际号丢弃旧结果；
  - `ui/root.rs` 创建页面时传入 `self.adb.clone()`。
- **测试**：新增 8 个单测（总 271/271）：报文格式与空 MAC 拒绝、回执判定与
  方向过滤、连接地址固定 5555、回执成功不重发、首次超时按间隔重试第二次
  成功、重试耗尽超时且恰好 3 次、空 MAC/非法 IP 在触碰 socket 前拒绝、
  取消置位立即结束且不发送。
- **验证：** `cargo test --offline` 271/271 通过（3 条既有 non_snake_case
  测试名警告与基线一致）；`cargo build --offline` 通过且 rustc 零警告；
  `cargo clippy --offline --all-targets` 警告数 23 bin / 38 test 与基线一致
  （本次改动零新增）。N2 真机验证（需 adb 关闭状态的设备）由用户执行。

## 第十三阶段 N1/N2 验证通过与多端口修正：养老系统 26666（2026-12-25，D-049）

用户反馈「十三阶段的 N1 和 N2 都通过了」，并新增要求「N1 需要新增一个端口
搜索，养老系统是 26666 其他的是 16666 端口」。

- **验证结论**：第十三阶段 N1（设备发现、类型中文名展示、非 Android 灰显、
  批量选择条）与 N2（OPEN_ADB 单个/批量 + 自动 adb connect）均经用户真机
  验证通过。
- **多端口改动**：
  - domain：新增 `UDP_PORT_ELDERLY = 26666`、`UDP_PORTS = [16666, 26666]`；
    `DiscoveredDevice` 新增 `protocol_port` 字段（记录收到响应的桌面监听
    端口），`parse_device_response` 增加端口参数；
  - service：`DeviceDiscoveryService` 改为按端口复用 socket
    （`HashMap<u16, Arc<UdpSocket>>`，绑定 0.0.0.0:16666 与 26666）；
    `broadcast_targets()` / `unicast_targets(ip)` 返回两端口目标；
    `run_discovery` 改为多端点（每端口只向本端口目标发送、轮询两端口收取）；
    `open_adb`/`open_adb_blocking` 增加 `protocol_port` 参数，单播设备
    `ip:protocol_port` 并在同端口等回执；
  - UI：开始发现同时搜索两个端口（受限广播/单播）；行内展示
    「UDP 端口：xxx」；单个/批量确认框回显 UDP 端口与单播目标；
    `execute_open_adb` 按设备 `protocol_port` 下发；标题/边界横幅/空态/
    提示文案更新为 16666/26666；防火墙提示改为 16666 与 26666 入站。
- **测试**：新增 2 个单测（domain 养老系统端口 26666 记录到设备协议端口；
  service 双端口发现分别记录 protocol_port，且养老 `host` 可借端口区分），
  并适配既有发现/N2 测试；总 273/273。
- **验证**：`cargo test --offline` 273/273 通过（3 条既有 non_snake_case
  测试名警告与基线一致）；`cargo build --offline` 通过且 rustc 零警告；
  `cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致零新增。
- **待用户真机验证**：养老系统设备（26666）可被发现并打开 ADB；若养老设备
  的发现响应/OPEN_ADB 回执发往的不是 26666 端口，需按实测结果调整。

## 第十三阶段 N1 增强：分组 Tab、过滤输入框、非 Android 排底（2026-12-25，D-050）

用户确认多端口修正「可以了」后提出：「最好做个分组，以及过滤，分组使用 tab
分组，第一个默认显示所有，还需要做个输入框根据 ip 或者设备名称类型过滤设备，
并且把非安卓设备排序放到底部」。分组维度与重叠归属经 AskUserQuestion 与用户
确认：按病区/系统分组，`nurse`/`duty` 归普通病区。

- **domain（`domain/udp_rescue.rs`）**：
  - 新增 `DeviceGroup`（General/Surgery/Icu/Elderly/Other，带中文 `label`）、
    `classify_group(device_type, protocol_port)` 与 `DiscoveredDevice::group()`：
    26666 端口设备一律归养老系统（`host` 靠端口区分）；`ss_*` → 手术病区；
    `icu_*` → ICU 病区；`screen`/`bedhead` → 养老系统；普通病区 19 项（含
    nurse/duty）→ 普通病区；未收录/空 → 其他；
  - 新增 `device_matches_filter(device, query)`：按 IP、设备名称、原始
    device_type、类型展示文案（中文名+原始类型）过滤，忽略大小写与首尾空白，
    空查询恒匹配；
  - 新增 `select_visible_devices(devices, group, query)`：分组 + 过滤后
    `sort_by_key(!is_operable)` 稳定排序，非 Android 排底部、组内保持发现顺序。
- **UI（`ui/pages/device_discovery.rs`）**：
  - 设备非空时在状态行下方显示分组 `TabBar/Tab`：全部（默认选中）/ 普通病区 /
    手术病区 / ICU 病区 / 养老系统 / 其他，标签带数量并随过滤词联动；
  - 右侧过滤输入框（`按 IP / 设备名称 / 设备类型过滤…`，可清空），`InputEvent::Change`
    订阅触发重渲染，不重新发起发现；
  - 列表按当前分组 + 过滤词渲染并按非 Android 排底；无匹配时显示空态提示
    （区分「尚未发现设备」与「当前条件下无匹配」）；
  - 批量条改为按当前可见列表统计；「全选当前列表/取消全选当前列表」仅作用于
    当前可见的可操作 Android 设备（已勾选但隐藏的设备保留勾选），「清空勾选」
    清全部；批量打开 ADB 仍按全部已勾选设备执行。
- **测试**：新增 3 个单测（分组判定、过滤匹配、分组过滤与非安卓排底），
  总 276/276。
- **验证**：`cargo test --offline` 276/276 通过（3 条既有 non_snake_case
  测试名警告与基线一致）；`cargo build --offline` 通过且 rustc 零警告；
  `cargo clippy --offline --all-targets` 23 bin / 38 test 与基线一致零新增。
  界面交互由用户真机验证。

## 第十三阶段 N1 增强调整：分组 Tab 顺序与命名（2026-12-25，D-051）

用户反馈分组/过滤/排序改版「没啥问题了」，并要求「排序改一下，改为：全部，
普通病区，icu病区，手术室病区，养老病区」。

- 分组 Tab 顺序改为：**全部（默认）/ 普通病区 / ICU 病区 / 手术室病区 /
  养老病区 / 其他**（「其他」保留末尾兜底未收录设备）；
- 标签名称更新：`手术病区` → `手术室病区`、`养老系统` → `养老病区`；
- 新增 `domain::udp_rescue::DEVICE_GROUPS` 作为 Tab 顺序唯一来源，UI 按其
  生成（全部在首位），domain 单测同步断言顺序与标签；
- **验证**：`cargo test --offline` 276/276 通过；`cargo build --offline`
  通过且 rustc 零警告；`cargo clippy --offline --all-targets` 23 bin /
  38 test 与基线一致零新增。界面验证由用户执行。

## 第十三阶段 N3 实现：改 IP（UPDATE_IP）与重启设备（RESTART_DEVICE）（2026-12-25，D-052）

用户确认 D-051「好了，可以进入 N3 了」；按规划先确认 UPDATE_IP 批量方案，
用户选定 **「基准 IP + 自动递增」**（确认框逐台预览新 IP，发送前校验唯一/
网段合法）。

- **domain（`domain/udp_rescue.rs`）**：
  - `UpdateIpConfig::parse`：严格四段 IPv4、连续非零掩码、排除网络/广播
    地址、IP≠网关（**同网段校验已按 D-053 放宽为提示不阻断**：真机现网
    存在 172.16.14.9 / 255.255.255.0 / 网关 172.16.15.254 的配置）；
    `plan_incremental_ip_batch`（基准 IP 逐台 +1，任一台非法整批拒绝并指明
    第几台）；`ip_conflicts_with_other_device`（不得与其它已发现设备当前 IP
    冲突）；`subnet_warning`（跨段网关提示，确认框与操作日志明示）；
  - `build_update_ip_packet`：`MedicalModifyNet` + `PHYSICAL_ADDRESS_0`（带
    `_0`）+ `IP_0/MASK_0/GATEWAY_0/DNS_0` + 回显 `DEVICE_NAME/DEVICE_TYPE`，
    缺失/空/控制字符返回中文错误拒绝构造；
  - `build_restart_device_packet`：`MedicalRequestReboot` +
    `PHYSICAL_ADDRESS`；**空/空白/含控制字符 MAC 返回 None 拒绝构造**
    （D-043：空 MAC 会重启全网，单测锁定）；
  - 回执判定泛化 `is_command_receipt`（CMD=MedicalClient + ACTIONCODE），
    新增 `is_update_ip_receipt` / `is_restart_device_receipt`。
- **service（`services/device_discovery.rs`）**：
  - `OpenAdbStatus` → `CommandStatus`；重试常量更名 `COMMAND_MAX_ATTEMPTS`
    / `COMMAND_ATTEMPT_WAIT` / `COMMAND_RETRY_INTERVAL`（三种写命令共用）；
  - `run_open_adb` → `run_udp_command`（统一发送/重试/回执/取消）；新增
    `update_ip(_blocking)` 与 `restart_device(_blocking)`；非法参数在触碰
    socket 前拒绝（新增 `DiscoveryError::InvalidPayload`）；`Timeout` 在 N3
    语义为「已发送未收到回执（设备可能已重启）」。
- **UI（`ui/pages/device_discovery.rs`）**：
  - 行内「改 IP」「重启」+ 批量条「改 IP（N）」「重启（N）」；非 Android
    禁用，与发现/打开 ADB 互斥；
  - 改 IP 页内内联表单（单台预填当前配置；批量填基准 IP + 预填首台掩码/
    网关/DNS）→ 校验（失败就地显示中文原因）→ AlertDialog Danger 二次确认
    （单台回显旧/新配置与全部参数含回滚用旧配置；批量逐台预览原 IP → 新 IP）
    → 串行下发；确认后提示原 adb 连接失效、按新 IP 重新发现；
  - 重启：行内/批量 AlertDialog Danger（批量逐台列出名称/类型/IP/UDP 端口/
    MAC 与台数）；空 MAC 整批拒绝；
  - `execute_n3_batch`：串行逐台、相邻 ≥300ms、可取消、代际号防陈旧；
    发送前记录完整旧/新配置到 operation_log，逐台结果（已确认/已发送未确认/
    失败/取消）回写列表行并写 operation_log；`DeviceOpenState` 扩展 N3 状态。
- **测试**：新增 10 个单测（domain 5：配置校验、批量递增计划、冲突检查、
  改 IP 报文与拒绝、重启报文与空 MAC 及回执；service 3：改 IP 回执与字段
  回显、改 IP 非法参数拒绝、重启空 MAC 拒绝与回执）+ 既有测试适配，总
  **284/284**；同时把既有 OPEN_ADB 重试间隔测试容差由 20ms 放宽至 100ms
  （线程调度抖动曾导致 224ms 偶发误报）。
- **验证**：`cargo test --offline` 284/284 通过；`cargo build --offline`
  通过且 rustc 零警告；`cargo clippy --offline --all-targets` 23 bin /
  38 test 与基线一致零新增。**用户 2026-12-25 真机验证反馈：改 IP
  （UPDATE_IP，含批量基准 IP 递增与 D-053 跨段网关放宽）已通过验证；
  重启设备（RESTART_DEVICE）分支尚未见用户单独验收反馈，标记待补验**；
  UPDATE_IP/RESTART_DEVICE 的回执报文按协议对称假设实现（N1 脚本未实测过
  这两条命令的回执）。

## N3 真机反馈修复：跨段网关改 IP 不再误报（2026-12-25，D-053）

用户反馈当前 IP 172.16.14.9、网关一直为 172.16.15.254，改为
172.16.14.10 时报错「与网关 172.16.15.254 不在同一网段（掩码
255.255.255.0）」。确认真机 `MASK_0=255.255.255.0` 与网关 172.16.15.254
是现网既有配置，原同网段硬校验误拦正常改 IP。

- `UpdateIpConfig::parse`：不同网段不再返回 Err（保留四段 IPv4、连续掩码、
  网络/广播地址、IP≠网关、同网段时网关非网络/广播地址等校验）；
- 新增 `UpdateIpConfig::subnet_warning()`，确认框以提示色展示
  「网段提示（不影响下发，请自行确认网关可达）…」并写入操作日志开始记录；
  批量「基准 IP + 自动递增」同样不阻断；
- 单测更新并新增现网回归用例（172.16.14.9→172.16.14.10 / 255.255.255.0 /
  网关 172.16.15.254 必须通过且给出提示；批量同场景递增通过）；service
  非法配置拒绝用例改为「与网关相同」；
- **验证**：`cargo test --offline` 284/284 通过；`cargo build --offline`
  通过且 rustc 零警告；`cargo clippy --offline --all-targets` 23 bin /
  38 test 与基线一致零新增。**用户 2026-12-25 真机验证通过**（172.16.14.9 →
  172.16.14.10、掩码 255.255.255.0、网关 172.16.15.254 跨段网关正常下发并生效）。

## N3 挂起与体验问题三项修复（2026-12-25，D-054）

用户指示 N3 先挂起，提出 3 个问题并已完成编码：

1. **scrcpy 刷新截图闪烁 → 已实现无感替换**：根因是 `img(Arc<Image>)` 走
   `Window::use_asset` 异步解码（完成前返回 None → 空白帧）+ 旧资源立即释放。
   改为后台执行器 `Image::to_image_data()` 预解码为 `RenderImage` 后主线程
   原子替换、同步绘制（`img(Arc<RenderImage>)`）；旧纹理 `cx.drop_image`
   回收；解码失败保留旧图。覆盖宫格刷新、截图预览、历史重新预览。
2. **投屏模块多设备无法区分**：`Device::address_label()`：无线 5555 显示 IP、
   非 5555 显示 `IP:端口`、USB/模拟器显示序列号；宫格卡片显示「名称 + 地址」
   两行；会话行显示「设备名 · 地址」。
3. **设置页黄色 ADB 提示不换行**：版本冲突警告、手动路径被拒、scrcpy 手动
   被拒均改为设备发现页同款 `v_flex(w_full)` 标题行 + 说明行结构，说明行自动
   换行（`whitespace_normal()`）。
- **验证**：`cargo test --offline` 285/285 通过（新增 `address_label` 单测）；
  `cargo build --offline` 通过且 rustc 零警告；`cargo clippy --offline
  --all-targets` 23 bin / 38 test 与基线一致零新增。**用户 2026-12-25 验证
  通过：投屏无闪烁、投屏设备地址展示、设置页提示换行均通过**。

## gpui-kit 升级 1.1.0 与 macOS 打包修复（2026-12-26，D-060）

- **依赖升级（用户批准并已试运行确认无界面问题）：**
  - `crates/adb-desk/Cargo.toml`：`gpui-kit = "0.13.0"` → `"1.1.0"`，更新
    `Cargo.lock`；默认后端由 `gpui-pre 0.3.16` 快照切换为官方 `gpui 0.3.0`
    家族，`gpui-base`/`gpui-component`/`gpui-kit-assets` 同步 1.1.0。
  - 项目仅依赖 gpui-kit 一处且 `extern crate gpui_kit as gpui;`，1.0 列出的
    源码破坏项均未命中，**零源码适配**编译通过；Windows 图标/版本资源复核正常。
  - 试运行基线：`cargo build --offline` 通过（首次切后端全量重编约 10m40s）、
    `cargo test --offline` 290/290；本轮新增单测后 292/292。
- **macOS 打包 codesign 报错修复（用户 Mac 日志）：**
  - 报错：`Contents/MacOS/adb-desk: code object is not signed at all;
    In subcomponent: .../Contents/MacOS/tools/scrcpy/scrcpy-server`。
  - 根因：`scrcpy-server` 是 JAR/ZIP 数据文件，位于 `Contents/MacOS/tools`
    时被 codesign 当作主程序的嵌套代码对象；旧脚本只签 Mach-O 导致整包签名失败。
  - 修复：
    1. `scripts/package_macos.sh` 将 tools 复制到 `Contents/Resources/tools/`，
       仅为其中 Mach-O（adb/scrcpy）单独 ad-hoc 签名；
    2. `adb/locator.rs::scrcpy_dir_beside` 在 `.app` 结构下增加
       `Contents/Resources/tools/scrcpy` 回退查找（新增单测 `macOS应用包从Resources目录查找自带tools`）；
    3. `config.rs`：macOS `.app` 包内运行（`Contents/MacOS/<exe>` 且存在
       `Contents/Info.plist`）时配置目录改用 `~/Library/Application Support/adb-desk`，
       避免写签名包内部破坏签名或只读位置无法保存；普通 exe/便携目录保持
       `exe旁/config/`（新增单测 `macOS应用包配置目录使用用户应用支持目录`）。
- **验证：** `cargo build --offline` 零 rustc 警告；`cargo test --offline`
  292/292；`cargo clippy --offline --all-targets` 23 bin / 38 test 与升级前基线
  一致零新增；macOS 重新打包、安装启动与双平台界面回归待用户实测。
- **验收结果（2026-12-26）：** 用户确认 **macOS 打包通过**（D-060 修复验收通过）。
- **验收补充：** 用户确认设备发现黄色提示换行问题已解决；mac 打包问题转入本轮
  D-060 修复；D-056 三项、D-057 macOS、D-058 设置候选均已通过。

## macOS 打包签名修复与设备发现提示换行（2026-12-25，D-059）

- **macOS 打包「文件已损坏」**：`scripts/package_macos.sh` 原来的 codesign
  失败被 `|| true` 静默吞掉，且 `--deep` 对 `Contents/MacOS/tools` 下嵌套
  `adb`/`scrcpy` 可能漏签；现改为先清 xattr、逐个签名 tools 内所有 Mach-O、
  再签主程序与 bundle（失败不吞错）、`codesign --verify --deep --strict`
  校验失败即退出，并补充 `PkgInfo` 与跨机 quarantine 处理提示
  （`xattr -dr com.apple.quarantine "/Applications/ADB Desk.app"`）。
- **设备发现黄色提示首行不换行**：`device_discovery.rs` 中位于 `h_flex` 内的
  第一条 `Label` 补齐 `.flex_1().min_w_0().whitespace_normal()`，长文案可正常
  换行，不再横向溢出。
- **验证**：`cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290；clippy 23/38 零新增。macOS 脚本与界面换行待用户复验。
- **Mac 实测追加（2026-12-25）**：真正导致「已损坏或不完整」的是
  `sips -z ... icon.jpg --out *.png` 缺少 `-s format png`，导出内容实为
  JPEG，`iconutil` 失败退出，留下无 Info.plist/未签名的残缺 `.app`。
  已补 `-s format png`、iconutil 失败明确报错、改用暂存目录全部成功后再
  替换正式 `.app`（并先清旧包）；另将 `embed-resource` 改为 Windows 目标
  专属 build-dependencies 消除 mac 构建 `unused dependency` 警告。

## 侧栏品牌行非交互样式修正（2026-12-25，D-058 追加）

- 用户反馈：侧栏版本号距设置太近，且因包在 `SidebarFooter` 内继承了整块
  hover 高亮，看起来像可点击的第二个 item。
- 修正 `ui/sidebar.rs`：移除 `SidebarFooter`，footer 改为自建普通 `v_flex`
  （`gap_2` + `pt_1`）；「设置」项保留原 hover/点击；品牌行不绑定交互
  （无 id/on_click/hover），文字改为 `text_xs` + 弱化色，与设置项留出间距。
- 验证：`cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290；clippy 23/38 与基线一致。待用户界面复验。
- 验收回填：D-057 macOS 闪退修复验收通过；D-058 设置候选点击选择验收通过。

## 设置候选选择 / 侧栏品牌区 / 应用图标与打包增强（2026-12-25，D-058）

用户要求 D-057 验收先挂起，先处理三项体验问题：

1. **设置页 ADB / scrcpy 多候选可点击选择**：候选行整行可点击（hover 高亮 +
   手型光标），点击未选中的有效候选即调用对应 `apply_manual_*_path` 持久化并
   应用；已选中或版本未知的候选不可点。
2. **左侧栏顶部品牌区移到底部**：移除顶部「图标 + ADB Desk」，在底部设置项
   下方新增品牌行：图标改为 `icon.jpg` 编译期内嵌的应用图标（20px），文本为
   `V1.0.0`（workspace 版本提升至 `1.0.0`，由 `CARGO_PKG_VERSION` 动态拼接）；
   折叠状态只显示居中图标。
3. **应用图标与 macOS 正式版打包**：
   - Windows：由 `icon.jpg` 生成多尺寸 `crates/adb-desk/assets/icon.ico`；
     新增构建期依赖 `embed-resource` + `assets/app.rc`（图标 + 1.0.0 版本信息），
     build.rs 在 Windows 构建时嵌入 exe；`scripts/package_windows.ps1` 生成
     `dist/ADB Desk/ADB Desk.exe` + `tools/`。
   - macOS：新增 `scripts/package_macos.sh`，生成标准 `dist/ADB Desk.app`：
     真实二进制直接放 `Contents/MacOS/adb-desk`（不用 shell 脚本包装，避免
     Finder 启动带终端窗口）、`sips + iconutil` 由 `icon.jpg` 生成
     `AppIcon.icns`、Info.plist 配置 `CFBundleExecutable/IconFile/Identifier/
     Version` 等、复制 `tools/`、ad-hoc 签名与 `xattr -cr`。
- **验证**：`cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290；clippy 23/38 零新增；Windows exe 图标（32x32）与版本资源 1.0.0
  已实测读取成功。界面与 macOS 脚本需用户实机验证。

## 正式版投屏页闪退/卡死修复（2026-12-25，D-057）

- **现象**：`cargo build --release` 下，macOS Intel（14.8.9）进入投屏页 100% 闪退
  （lldb 带符号复现时卡死），Windows release 进入投屏页卡死；debug 正常。
- **根因**：lldb 崩溃堆栈停在 `scrcpy.rs:494 cx.notify()` → `App::notify` 的
  `window_invalidators_by_entity.entry`（map 指针被破坏）。调用链上方刚执行
  `operation_log::local_timestamp()`；其非 Windows 分支自声明的 `struct Tm`
  只有 9 个 int（36 字节），而 macOS/Linux `localtime_r` 会写入 `tm_gmtoff`/
  `tm_zone` 等尾部字段（多 16 字节），造成栈缓冲区越界写，覆盖相邻栈变量
  （release 布局下破坏了 App/上下文引用）。
- **修复**：
  - `operation_log.rs` 非 Windows 分支改用对齐 128 字节零初始化缓冲区传给
    `localtime_r`（只读取前 9 个 int），消除越界写；Windows `GetLocalTime`
    结构体布局一致无需改动。
  - `scrcpy.rs` / `apps.rs` 移除更新回调中主动 `cx.drop_image(..., None)`，
    只释放 `Arc<RenderImage>`，由 gpui-pre 帧边界 `reap_dropped_images` 自动
    回收纹理（避免立即移除大尺寸独立纹理与在途帧/二次 pending drop 的竞态）。
- **验证**：`cargo build --offline` 零 rustc 警告；`cargo test --offline`
  290/290 通过；`cargo clippy --offline --all-targets` 23/38 与基线一致。
  待用户在 macOS/Windows 重新 `cargo build --release` 后复验投屏页。

## 三项体验增强（2026-12-25，D-056）

用户反馈 D-055 验证通过后提出三项需求，已完成编码：

1. **网络监控新增「隐藏 MQTT 心跳」开关（默认开启）**：`CaptureFilter` 新增
   `hide_mqtt_heartbeat`（UI 默认 `true`），过滤 `PINGREQ` / `PINGRESP`；
   普通 PUBLISH 不受影响；只影响列表与「导出当前可见」，全部缓存导出不变。
2. **CA 证书改为导出本地 + 自动导入设备 `/sdcard/Download`**：点击「CA 证书」
   确认框 → 导出本地下载目录 `adb-desk-ca.crt` → `adb push` 到设备
   `/sdcard/Download/adb-desk-ca.crt` → 通知显示本地/设备路径与设备端安装入口；
   未启动监控也可先生成 CA；无在线设备时提示不弹框。
3. **应用管理列表真实图标**：新增 `domain/apk_icon.rs`（ZIP EOCD/中央目录、
   二进制 AXML 清单、resources.arsc 多密度候选解析、图标格式识别）与
   `ApkManagerService::app_icon`（`tail`/`dd` 只读少量字节，不整包下载 APK）；
   UI 3 个并发 worker 后台提取并预解码 `RenderImage` 渐进展示，失败/自适应
   XML 图标/解析异常继续使用原有兜底图标；切设备与卸载后 `drop_image` 回收纹理。
- **验证**：`cargo test --offline` 290/290 通过（新增 4 个 `apk_icon` 单测与
  MQTT 心跳过滤断言）；`cargo build --offline` 零 rustc 警告；
  `cargo clippy --offline --all-targets` 23/38 与基线一致零新增。界面/真机
  效果待用户验证（真实图标覆盖度、CA 推送、心跳开关）。

## network_monitor 列宽拖拽同源隐患修复（2026-12-25，D-055）

用户指示处理阶段 3 记录的「同源隐患」：`network_monitor.rs` 的
`col_resize_handle` 与 file_manager 修复前列宽拖拽使用相同的 `on_drag`
起点写法（把相对元素原点的偏移当绝对坐标，首次 move 即被钳到上限）。已对齐
file_manager 方案：`ColResizeDragState` 记录 `start_x: Option<f32>` +
`cursor_offset_x`，首次 `on_drag_move` 用 handle 的 `bounds.origin.x + 偏移`
补算绝对起点，再经纯函数 `col_width_from_drag` 计算增量并 `clamped()` 钳制；
新增单测 `列宽拖拽_绝对起点补算与钳制`。`cargo test` 286/286、
`cargo build --offline` 零 rustc 警告、clippy 与基线一致零新增。**用户
2026-12-25 反馈界面验证通过**。

## 验证收尾记录（2026-12-25）

- **已通过用户真机验证**：N3 改 IP（UPDATE_IP，含批量「基准 IP + 自动递增」
  与 D-053 跨段网关放宽）；D-054 三项（投屏刷新无闪烁、投屏设备名称+地址、
  设置页提示换行）；D-055 network_monitor 列宽拖拽修复。
- **仍未单独反馈**：N3 重启设备（RESTART_DEVICE）的行内重启 / 批量重启分支
  （代码与单测已完成，待用户方便时补验；不影响已通过的改 IP）。
- **待验证新需求**：D-056 三项（隐藏 MQTT 心跳开关、CA 证书导出并导入设备、
  应用列表真实图标）。
- **后续待用户选择**：N4 下发平台信息（默认不做，需先确认范围并真机验证
  协议）；第十二阶段「功能整合与稳定性优化」（未开工）；模块 H / scrcpy
  第二阶段内嵌视频流（后续不排期）；macOS / Linux 环境遗留复验。
- **同源隐患已处理**：network_monitor.rs 列宽拖拽起点写法已按 file_manager
  方案修复（D-055，2026-12-25，待用户界面验证）。

## 已知问题

见 KNOWN_ISSUES.md。无阻塞项。
KI-012（主线程栈溢出）/ KI-013（h_flex 高度塌缩）为第三阶段实测发现并修复的
重要踩坑，规则已固化到 AGENTS.md 第 4 节第 5/6 条。
KI-019（异步 update_in 中 open_alert_dialog 不重绘）为第五阶段返工实测发现，
对话框一律在同步事件回调中打开。
KI-028（设备端 su 语法不统一：Magisk `su -c` 在 AOSP 简单 su 上静默失效）
为返工 R4 用户反馈实测发现，规则：设备端 root 命令一律经
`infra::process::su_root_cmd()`（`su 0 sh -c`），禁止手写 su 形态（D-036）。
KI-029（PopupMenuItem handler 里 `weak.update_in` 对非窗口根实体静默失败）
为 M5 真机实测发现，规则：菜单项/按钮 handler 需要 window 时直接用外层
捕获的 `&mut Window`，禁止对子页面实体调 update_in。
KI-030（配置便携化后 exe 在只读目录保存失败）为返工 R5 引入 D-038 的
已知边界，已规避（save 失败只记日志不崩；便携目录无此问题）。
KI-031（共享辅助函数在页面实体自身 Context 里再 weak.update 同一实体 =
GPUI 重入借用冲突闪退）为返工 R5 真机导出验证发现——规则：页面方法内
对 self 的操作直接用 `&mut self`（已是 lease），WeakEntity::update 只用于
**跨实体**或**延迟回调**（调用栈已退出）场景；helper 需要「同步直调 +
延迟回调」两分支时，签名收 `view: &mut T` + `this: WeakEntity<T>` 各用其所。
KI-032（Linux 下自绘窗口按钮失效：gpui-pre-linux 的
on_hit_test_window_control 是空实现）为返工 R6 补 Linux 支持时核对源码
发现——规则：依赖 NC 命中测试的自绘窗口控件在 Linux 必须有 on_click
兜底；`Window::remove_window()` 不触发 on_window_should_close，手动关闭
前必须自己调 save_on_close。
KI-033（use_keyed_state 输入框被渲染期同步块逐键抹除）为返工 R6 修复
设置页「手动路径应用无效」时定位——规则：渲染期禁止无条件回写输入框，
必须记住「上次同步值」只在源真变化时写一次；用户显式操作后必须有可见
反馈，静默回退等于 bug。

## 下一步（唯一）

**当前无进行中的开发任务。** 第十三阶段「设备发现与 UDP 救援」（模块 M）已完成
全部已批准范围并通过用户验证：N1 发现、N2 打开 ADB、D-049 养老系统 26666
多端口、D-050 分组/过滤/非 Android 排底、D-051 Tab 顺序命名、N3 改 IP
（D-052 + D-053 跨段网关提示不阻断）以及 D-054 三项体验修复（投屏刷新无闪烁、
投屏设备名称+地址、设置页提示换行）均于 2026-12-25 通过用户真机验证。

- **唯一未补验的小项**：N3 的 RESTART_DEVICE 分支（行内重启 / 批量重启）尚未
  见用户单独验收反馈，待用户方便时补验（代码与单测已完成，空 MAC 单测锁定）。
- **刚完成待验证**：D-056 三项体验增强（隐藏 MQTT 心跳开关、CA 证书导出本地
  并自动导入设备 `/sdcard/Download`、应用列表真实图标 + 兜底）已于 2026-12-25
  编码完成，待用户界面/真机验证。
- **N4 下发平台信息（SEND_INFORMATION）**：默认不做；若用户明确要求，须先
  确认范围/批量限制并在场做真机协议验证后再编码。
- **下一阶段候选（等待用户选择，未获确认不开始）**：
  1. 第十二阶段「功能整合与稳定性优化」（计划已写、未开工）；
  2. 模块 H（Android Studio 项目关联）/ scrcpy 第二阶段内嵌视频流（后续暂不排期）；
  3. 环境允许时补 macOS 跨平台复验（第八/九/十阶段遗留）与 Linux 运行时实测。
- 已知环境提示：此前 macOS 机器 UDP 16666 被僵尸套接字占用；Windows 机器需
  确认防火墙允许 UDP 16666 与 26666 入站。

- 返工 R6 阶段 1~4 已全部完成（阶段 4 由用户验收通过后启动第十三阶段）。
- 第十三阶段里程碑（D-042）：N1 设备发现（**已通过用户真机验证**）→ N2
  打开 ADB + 自动连接（**已通过用户真机验证**）→ D-049 多端口修正（养老
  系统 26666，**已通过用户真机验证**）→ D-050 分组/过滤/非 Android 排底
  （**已通过用户真机验证**）→ D-051 Tab 顺序与命名调整（**已通过用户
  验证**）→ N3 改 IP（**已通过用户真机验证**，D-052 + D-053；批量采用
  用户选定的「基准 IP + 自动递增」）→ N3 重启设备（代码与单测完成，
  **待用户补验**）→ N4 下发平台信息默认不做（待用户明确要求）。
- 返工 R7 四次修正（滚动条包裹层、内存泄漏修复等）均已完成，滚动条用户已
  确认正常；D-054 后 scrcpy 改用预解码 `RenderImage` + `drop_image` 回收。
- 仍待观察的协议项：`openADBStartTimer` 是否限时自动关闭 adb（N2 收到回执
  后立即自动 `adb connect`；若实测存在限时自动关 adb 需再评估 UX）。
- 用户验证清单与结果已回填 N1/N2、D-049、D-050、D-051、D-052/D-053 改 IP、
  D-054 及 D-055 通过结论；N3 RESTART_DEVICE 分支待补验；D-056 待验证。

- 历史进度：R5 九点已验收通过；返工 R6 四个阶段全部完成（阶段 1 验收通过，
  阶段 2~4 已完成并验收，用户随后指示启动第十三阶段）。
- 第十三阶段协议规格、五命令 ACTIONCODE 常量、各命令必需字段与副作用、
  方向判别（CMD 区分）、四里程碑拆分（N1 发现 / N2 开 adb / N3 改 IP+重启 /
  N4 平台信息默认不做）、合规与风险提示见 DEVELOPMENT_PLAN.md 第十三阶段；
  模块归属 D-042、非 Android 灰显与批量操作安全规则 D-043、N1 实现决策
  D-046、类型展示与 Android 判定修订 D-047、N2 实现决策 D-048、养老系统
  26666 多端口修正 D-049、分组 Tab/过滤/非 Android 排底 D-050、Tab 顺序
  命名调整 D-051、N3 实现 D-052、改 IP 跨段网关提示放宽 D-053、投屏无闪烁/
  地址展示/设置提示换行 D-054、network_monitor 列宽拖拽起点修正 D-055。
  **N1 协议验证完整实测记录见本文件上方「第十三阶段 N1 协议验证记录」章节**
  （FIND_DEVICE/OPEN_ADB 双通过、三个新发现、仍未测出项）。
- N3 改 IP 已于 2026-12-25 通过用户真机验证（UPDATE_IP 回执/生效正常）；
  RESTART_DEVICE 分支待用户补验，其回执按协议对称假设实现，若真机不回执则
  UI 按「已发送未收到回执（设备可能已重启）」记录，需据实测反馈调整文案
  或策略。D-049 养老系统 26666 端口对称实现已通过用户真机验证。
- Linux 运行时行为（R6 阶段 1 遗留）与 macOS 跨平台验证（第八/九/十阶段
  遗留）待用户具备条件后执行。

红线全程有效：绝不修改目标 App/不注入/不 Hook/不绕过证书锁定；加密
数据不伪装明文；停止恢复设备原代理；被动抓包零防火墙改动（D-033）、
设备端进程只删自建（D-035 pidfile）。macOS 跨平台验证（第八/九/十阶段
遗留）待用户具备条件后合并执行。串行执行，未经用户确认不得跳过/合并阶段。


  - **闪退修复（2026-12-26）：** 用户 Windows 切换 XP 主题闪退且重启持续闪退，
    日志 `panicked at gpui-0.3.0/src/elements/div.rs:866: hover style already set`。
    根因是 XP 标题栏设备选择器在 Button 外部重复 `.hover(...)`（gpui 0.3.0 div
    仅允许设置一次 hover）；已移除外层 `.hover`（保留白字白图标，hover 用 ghost
    的 accent 蓝），构建/295 单测/clippy 复核通过，待用户重新 `cargo run` 验证。

- **D-069 Logcat 排查增强与换行修复（2026-12-26，待用户验证）：** 新增包名手动下拉
  （复用设备包名列表，未输入即可选应用）、预设过滤方案（保存/应用/删除并持久化）、
  默认崩溃关键词 `Exception/Fatal/Crash` 自动标红（可编辑）、一键抓取现场 `.zip`
  （Logcat + 截图 + 网络抓包记录 + 设备信息，标准库 STORED ZIP 零新增运行时依赖）；
  同时修复网络监控能力边界提示所有主题下不换行、设备发现提示 XP 主题下被裁剪隐藏。
  `cargo build --offline` 零警告、`cargo test --offline` 301/301、`cargo clippy
  --offline --all-targets` 22 bin / 37 test 与基线一致。界面与真机效果待用户验收。

- **D-070 快捷操作精简与设备卡片操作行合并（2026-12-26，待用户验证）：** 快捷操作
  页移除一键截图到电脑、媒体音量与屏幕亮度面板（设备信息页相关能力保留）；设备管理
  卡片把重命名与断开并入桌面/投屏/关闭前台/重启/关机同一操作行，节省卡片高度。
  `cargo build --offline` 零警告、`cargo test --offline` 301/301、`cargo clippy
  --offline --all-targets` 22 bin / 37 test 与基线一致。
