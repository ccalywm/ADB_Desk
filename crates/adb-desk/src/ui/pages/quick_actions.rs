// 模块 L：快捷操作（返工 R5，D-040）。
//
// 形态与 Logcat/设备信息一致（D-014）：实体页面，Root 在 set_module 事件
// 上下文懒创建（KI-012）。自有设计语言（总指令 2.3）：大按钮分区面板。
//
// 功能分区：
// - 导航与前台：返回桌面（HOME）/ 返回上一级（BACK）/ 关闭前台应用；
// - 媒体音量与屏幕亮度：当前值展示 + 步进调节（数据来自 dumpsys audio /
//   settings get，调节走 DeviceControlService）；
// - 启动/关闭应用：第三方包名下拉搜索（同 Logcat 补全形态）+ 启动/关闭；
// - 电源：重启设备/关机——AlertDialog Danger 二次确认（约束 3.5-2），
//   确认后经服务执行；无设备时全部按钮禁用。
//
// 渲染纪律（KI-010/011/012/019/029）：状态查询在进页/切设备/操作后按需
// 触发（无轮询，约束 3.4-6）；对话框在同步事件回调打开；异步任务通知走
// update_in（spawn 上下文有效，KI-029）。

use gpui::{
    AnyElement, App, AppContext as _, BoxShadow, Context, Entity, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Task, WeakEntity, Window, div, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::list::{
    ListDelegate, ListItem, ListState as PopupListState,
};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, StyledExt as _,
    WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::domain::apk::{ForegroundApp, PackageScope};
use crate::domain::device_control::{keyevent, AudioStream, StreamVolume};
use crate::services::app_service::ApkManagerService;
use crate::services::device_control::{BrightnessState, DeviceControlService};
use crate::ui::root::Root;
use crate::ui::theme;

/// 亮度步进值（0~255 量程，10% 一档手感适中）。
const BRIGHTNESS_STEP: u8 = 25;
/// 音量步进（媒体流实测 max=15，±1 与实体键一致）。
const VOLUME_STEP: i16 = 1;

/// 包名选择 delegate（第三方包名列表；空查询列全部，输入子串过滤——
/// 与 Logcat 进程名补全同形态，返工 R5 B1 数据源模式）。
struct PackagePickDelegate {
    /// 补全目标输入框（confirm 时写入选中包名）
    input: Entity<InputState>,
    /// 第三方包名（加载后整体替换）
    all: Vec<String>,
    /// 当前查询命中的包名
    items: Vec<String>,
    /// 弹窗中高亮的行
    selected: Option<IndexPath>,
}

impl PackagePickDelegate {
    fn new(input: Entity<InputState>) -> Self {
        Self {
            input,
            all: Vec::new(),
            items: Vec::new(),
            selected: None,
        }
    }
}

impl ListDelegate for PackagePickDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _window: &mut Window,
        _cx: &mut Context<PopupListState<Self>>,
    ) -> Task<()> {
        let q = query.trim().to_lowercase();
        self.items = if q.is_empty() {
            self.all.clone()
        } else {
            self.all
                .iter()
                .filter(|p| p.to_lowercase().contains(&q))
                .cloned()
                .collect()
        };
        Task::ready(())
    }

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.items.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<PopupListState<Self>>,
    ) -> Option<ListItem> {
        let item = self.items.get(ix.row)?;
        let selected = self.selected == Some(ix);
        let primary = cx.theme().primary;
        let muted = cx.theme().muted_foreground;
        Some(
            ListItem::new(ix.row)
                .selected(selected)
                .child(
                    Label::new(item.clone())
                        .text_xs()
                        .truncate()
                        .text_color(if selected { primary } else { muted })
                        .when(selected, |l| l.font_semibold()),
                ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<PopupListState<Self>>,
    ) {
        self.selected = ix;
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        window: &mut Window,
        cx: &mut Context<PopupListState<Self>>,
    ) {
        let Some(item) = self
            .selected
            .and_then(|ix| self.items.get(ix.row))
            .cloned()
        else {
            return;
        };
        self.input
            .update(cx, |input, cx| input.replace_all(item, window, cx));
    }
}

/// 页面实体：快捷操作。
pub struct QuickActionsView {
    /// 设备控制服务（无状态 Clone）
    control: DeviceControlService,
    /// 应用管理服务（启动/关闭应用与包名列表）
    app_service: ApkManagerService,
    /// Root 弱引用（当前未用写回；保留形态与其它实体页一致）
    #[allow(dead_code)]
    root: WeakEntity<Root>,
    /// 目标设备（跟随全局选择）
    serial: Option<String>,

    /// 当前亮度状态（进页/操作后刷新）
    brightness: Option<BrightnessState>,
    /// 五路音量（进页/操作后刷新）
    volumes: Vec<StreamVolume>,
    /// 当前前台应用
    foreground: Option<ForegroundApp>,
    /// 状态查询进行中
    loading: bool,

    /// 应用包名输入（启动/关闭目标）
    package_input: Entity<InputState>,
    /// 包名补全弹窗（第三方应用）
    package_list: Entity<PopupListState<PackagePickDelegate>>,
    /// 第三方包名缓存（按设备）
    packages_serial: Option<String>,

    _subs: Vec<Subscription>,
}

impl QuickActionsView {
    /// 创建页面（Root 在 set_module 事件上下文懒创建，KI-012）。
    pub fn new(
        control: DeviceControlService,
        app_service: ApkManagerService,
        root: WeakEntity<Root>,
        serial: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tracing::info!("快捷操作页创建：目标设备={serial:?}");
        let package_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("输入或下拉选择包名…")
        });
        let package_list = {
            let input = package_input.clone();
            cx.new(|cx| PopupListState::new(PackagePickDelegate::new(input), window, cx))
        };

        let mut view = Self {
            control,
            app_service,
            root,
            serial,
            brightness: None,
            volumes: Vec::new(),
            foreground: None,
            loading: false,
            package_input,
            package_list,
            packages_serial: None,
            _subs: Vec::new(),
        };
        view.refresh_state(cx);
        view.load_packages(cx);
        view
    }

    /// 全局设备切换跟随（Root observe/select_device 回调，非渲染期）。
    pub fn sync_serial(&mut self, serial: Option<String>, cx: &mut Context<Self>) {
        if self.serial == serial {
            return;
        }
        self.serial = serial;
        self.brightness = None;
        self.volumes.clear();
        self.foreground = None;
        self.refresh_state(cx);
        self.load_packages(cx);
    }

    // ---- 状态查询（按需：进页/切设备/操作后；无轮询，约束 3.4-6） ----

    /// 刷新亮度/音量/前台应用（三项并发，单项失败不阻塞其它）。
    fn refresh_state(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            self.loading = false;
            cx.notify();
            return;
        };
        let control = self.control.clone();
        let app_service = self.app_service.clone();
        self.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (brightness, volumes, foreground) = futures::join!(
                control.get_brightness(&serial),
                control.get_volumes(&serial),
                app_service.foreground_activity(&serial),
            );
            let _ = this.update(cx, |view, cx| {
                view.loading = false;
                view.brightness = Some(brightness);
                view.volumes = volumes.unwrap_or_else(|err| {
                    tracing::warn!("读取设备音量失败：{err}");
                    Vec::new()
                });
                view.foreground = foreground;
                cx.notify();
            });
        })
        .detach();
    }

    /// 拉取第三方包名列表（启动/关闭应用的下拉数据源；按设备缓存）。
    fn load_packages(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.serial.clone() else {
            return;
        };
        if self.packages_serial.as_deref() == Some(serial.as_str()) {
            return;
        }
        let app_service = self.app_service.clone();
        cx.spawn(async move |this, cx| {
            let packages = match app_service.list_packages(&serial, PackageScope::ThirdParty).await {
                Ok(list) => list.into_iter().map(|p| p.package).collect::<Vec<_>>(),
                Err(err) => {
                    tracing::warn!("拉取第三方包名失败（下拉为空，可手动输入）：{err}");
                    Vec::new()
                }
            };
            let _ = this.update(cx, |view, cx| {
                view.packages_serial = Some(serial);
                view.package_list.update(cx, |list, cx| {
                    let delegate = list.delegate_mut();
                    delegate.all = packages;
                    cx.notify();
                });
            });
        })
        .detach();
    }

    // ---- 操作 ----

    /// 发送 keyevent（返回桌面/返回上一级），完成后刷新前台应用。
    fn send_keyevent(&mut self, code: u8, what: &'static str, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.keyevent(&serial, code).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => {
                        crate::services::operation_log::record(
                            cx,
                            crate::services::operation_log::OpLogLevel::Info,
                            format!("快捷操作：{what}（{serial}）"),
                        );
                    }
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("{what}失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 媒体音量步进（+/-；当前值从缓存读取展示，调节经设备端钳制）。
    fn adjust_music_volume(&mut self, delta: i16, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.adjust_volume(&serial, AudioStream::Music, delta).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(value) => {
                        tracing::info!("媒体音量已调节：{value}（{serial}）");
                    }
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("调节媒体音量失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 屏幕亮度步进（+/-，0~255 钳制；自动亮度开启时服务先切手动）。
    fn adjust_brightness(&mut self, delta: i16, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let Some(current) = self.brightness.and_then(|b| b.value) else {
            // 当前值未知（读取失败/首次加载未完成）：不盲调
            return;
        };
        let target =
            ((current as i16 + delta).clamp(0, 255)) as u8;
        if target == current {
            return;
        }
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.set_brightness(&serial, target).await;
            let _ = this.update_in(cx, |view, window, cx| {
                if let Err(err) = result {
                    crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("调节亮度失败：{err}"),
                    );
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 关闭当前前台应用（先查前台再 force-stop；桌面前台拒绝，服务判定）。
    fn stop_foreground_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial_window(window, cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.stop_foreground_app(&serial).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(package) => crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("已关闭前台应用：{package}"),
                    ),
                    Err(err) => crate::services::operation_log::notify_warn(
                        window,
                        cx,
                        format!("关闭前台应用未执行：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 启动输入框中的包名对应应用。
    fn launch_input_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial_window(window, cx) else {
            return;
        };
        let package = self.package_input.read(cx).value().trim().to_string();
        if package.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "请先输入或选择包名");
            return;
        }
        let app_service = self.app_service.clone();
        cx.spawn(async move |this, cx| {
            let result = app_service.launch(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("已启动应用：{package}"),
                    ),
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("启动应用失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 关闭输入框中的包名对应应用（am force-stop；非卸载无数据丢失，
    /// 不在 3.5-2 危险操作列举内，不加确认——与应用管理页「停止」一致）。
    fn stop_input_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial_window(window, cx) else {
            return;
        };
        let package = self.package_input.read(cx).value().trim().to_string();
        if package.is_empty() {
            crate::services::operation_log::notify_warn(window, cx, "请先输入或选择包名");
            return;
        }
        let app_service = self.app_service.clone();
        cx.spawn(async move |this, cx| {
            let result = app_service.force_stop(&serial, &package).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("已关闭应用：{package}"),
                    ),
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("关闭应用失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 重启设备二次确认（约束 3.5-2；Danger 对话框，KI-019 同步回调打开）。
    fn confirm_reboot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial_window(window, cx) else {
            return;
        };
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let serial = serial.clone();
            alert
                .title("重启设备？")
                .width(px(460.))
                .child(
                    Label::new("重启将中断设备上的全部操作（未保存数据可能丢失），设备断开约 1~2 分钟。")
                        .text_sm()
                        .text_color(danger),
                )
                .description(format!("目标设备：{serial}"))
                .show_cancel(true)
                .ok_text("确认重启")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let serial = serial.clone();
                    let _ = this.update(cx, |view, cx| view.do_reboot(serial, cx));
                    true
                })
        });
    }

    fn do_reboot(&mut self, serial: String, cx: &mut Context<Self>) {
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.reboot(&serial).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("重启命令已发送：{serial}"),
                    ),
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("重启失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    /// 关机二次确认（adb reboot -p；部分设备进入充电模式而非完全断电，如实说明）。
    fn confirm_shutdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial_window(window, cx) else {
            return;
        };
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, cx| {
            let danger = cx.theme().danger;
            let this = this.clone();
            let serial = serial.clone();
            alert
                .title("关闭设备？")
                .width(px(460.))
                .child(
                    Label::new("关机将中断设备上的全部操作（未保存数据可能丢失）。部分设备关机后进入充电模式而非完全断电，属正常现象。关机后无线连接将断开，需要设备端重新开机才能再连接。")
                        .text_sm()
                        .text_color(danger),
                )
                .description(format!("目标设备：{serial}"))
                .show_cancel(true)
                .ok_text("确认关机")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("取消")
                .on_ok(move |_, _, cx| {
                    let this = this.clone();
                    let serial = serial.clone();
                    let _ = this.update(cx, |view, cx| view.do_shutdown(serial, cx));
                    true
                })
        });
    }

    fn do_shutdown(&mut self, serial: String, cx: &mut Context<Self>) {
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.shutdown(&serial).await;
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => crate::services::operation_log::notify_success(
                        window,
                        cx,
                        format!("关机命令已发送：{serial}"),
                    ),
                    Err(err) => crate::services::operation_log::notify_error(
                        window,
                        cx,
                        format!("关机失败：{err}"),
                    ),
                }
                view.refresh_state(cx);
            });
        })
        .detach();
    }

    // ---- 屏幕与系统快捷操作（D-067） ----

    fn notify_action_result(
        window: &mut Window,
        cx: &mut App,
        result: Result<&str, String>,
    ) {
        match result {
            Ok(msg) => crate::services::operation_log::notify_success(window, cx, msg),
            Err(err) => crate::services::operation_log::notify_error(window, cx, err),
        }
    }

    /// 点亮屏幕（KEYCODE_WAKEUP）。
    fn wake_screen(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.wake_screen(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| {
                match result {
                    Ok(()) => Self::notify_action_result(window, cx, Ok("已点亮屏幕")),
                    Err(err) => {
                        Self::notify_action_result(window, cx, Err(format!("点亮屏幕失败：{err}")))
                    }
                }
            });
        })
        .detach();
    }

    /// 熄屏锁屏（KEYCODE_SLEEP）。
    fn sleep_screen(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.sleep_screen(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| {
                match result {
                    Ok(()) => Self::notify_action_result(window, cx, Ok("已熄屏锁屏")),
                    Err(err) => {
                        Self::notify_action_result(window, cx, Err(format!("熄屏锁屏失败：{err}")))
                    }
                }
            });
        })
        .detach();
    }

    /// 切换横竖屏（关闭自动旋转后竖/横互换）。
    fn toggle_orientation(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.toggle_orientation(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| match result {
                Ok(landscape) => {
                    let msg = if landscape {
                        "已切换为横屏"
                    } else {
                        "已切换为竖屏"
                    };
                    Self::notify_action_result(window, cx, Ok(msg));
                }
                Err(err) => {
                    Self::notify_action_result(window, cx, Err(format!("切换横竖屏失败：{err}")))
                }
            });
        })
        .detach();
    }

    /// 打开系统设置。
    fn open_system_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.open_system_settings(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| {
                match result {
                    Ok(()) => Self::notify_action_result(window, cx, Ok("已打开系统设置")),
                    Err(err) => Self::notify_action_result(
                        window,
                        cx,
                        Err(format!("打开系统设置失败：{err}")),
                    ),
                }
            });
        })
        .detach();
    }

    /// 打开开发者选项。
    fn open_developer_options(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.open_developer_options(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| {
                match result {
                    Ok(()) => Self::notify_action_result(window, cx, Ok("已打开开发者选项")),
                    Err(err) => Self::notify_action_result(
                        window,
                        cx,
                        Err(format!("打开开发者选项失败：{err}")),
                    ),
                }
            });
        })
        .detach();
    }

    /// 一键截图到电脑图片目录。
    fn screenshot_to_host(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(serial) = self.require_serial(cx) else {
            return;
        };
        let control = self.control.clone();
        cx.spawn(async move |this, cx| {
            let result = control.screenshot_to_host(&serial).await;
            let _ = this.update_in(cx, |_view, window, cx| match result {
                Ok(path) => {
                    let msg: SharedString =
                        format!("截图已保存到电脑：{}", path.display()).into();
                    crate::services::operation_log::notify_success(window, cx, msg);
                }
                Err(err) => {
                    Self::notify_action_result(window, cx, Err(format!("截图失败：{err}")))
                }
            });
        })
        .detach();
    }

    /// 取当前设备（异步操作入口；无设备时弹警告并返回 None）。
    fn require_serial(&mut self, _cx: &mut Context<Self>) -> Option<String> {
        self.serial.clone()
    }

    fn require_serial_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        if self.serial.is_none() {
            crate::services::operation_log::notify_warn(window, cx, "没有可用的在线设备");
        }
        self.serial.clone()
    }
}

/// 屏幕与系统快捷按钮构造（XP 用自绘 XP 立体按钮，其他主题用组件库 outline 按钮）。
#[allow(clippy::too_many_arguments)]
fn quick_action_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    tip: &'static str,
    xp: bool,
    disabled: bool,
    weak: WeakEntity<QuickActionsView>,
    action: fn(&mut QuickActionsView, &mut Window, &mut Context<QuickActionsView>),
) -> AnyElement {
    if xp {
        theme::xp_button(id, icon, label, tip, disabled, move |_, window, cx| {
            let _ = weak.update(cx, |view, cx| action(view, window, cx));
        })
        .into_any_element()
    } else {
        Button::new(id)
            .outline()
            .icon(icon)
            .label(label)
            .disabled(disabled)
            .tooltip(tip)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |view, cx| action(view, window, cx));
            })
            .into_any_element()
    }
}

impl Render for QuickActionsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let xp = theme::is_xp_active(cx);
        let theme_bg = cx.theme().background;
        // XP 主题统一表面层级：一级分组卡片象牙奶黄 #F6F4EA、暖灰边框
        // #ACA899、正文 #111111 / 次要 #555555（修复蓝底黑字/红字，D-061）。
        let border: gpui::Hsla = if xp {
            rgb(0xD0D0BF).into()
        } else {
            cx.theme().border
        };
        let muted_fg: gpui::Hsla = if xp {
            rgb(0x555555).into()
        } else {
            cx.theme().muted_foreground
        };
        let foreground: gpui::Hsla = if xp {
            rgb(0x111111).into()
        } else {
            cx.theme().foreground
        };
        let card_bg: gpui::Hsla = if xp {
            rgb(0xF9F8F3).into()
        } else {
            cx.theme().group_box
        };
        let title_color: gpui::Hsla = if xp {
            rgb(0x0046D5).into()
        } else {
            foreground
        };

        let weak = cx.weak_entity();
        let no_device = self.serial.is_none();
        let serial_text = self.serial.clone().unwrap_or_else(|| "无设备".to_string());

        // 状态快照（渲染期只读自身字段）
        let brightness = self.brightness;
        let music_vol = self
            .volumes
            .iter()
            .find(|v| v.stream == AudioStream::Music)
            .copied();
        let fg_package = self
            .foreground
            .as_ref()
            .map(|f| f.package.clone())
            .unwrap_or_else(|| "—".to_string());
        let fg_activity = self
            .foreground
            .as_ref()
            .map(|f| f.activity.clone())
            .unwrap_or_else(|| "未检测到".to_string());
        let loading = self.loading;

        // 分区卡片构造闭包（自有设计语言：标题行 + 内容区，浅底圆角）
        let section = |title: &'static str,
                       icon: IconName,
                       content: gpui::AnyElement| {
            v_flex()
                .w_full()
                .p_3()
                .gap_2()
                .when(xp, |this| {
                    this.rounded(px(4.)).shadow(vec![
                        BoxShadow::new(px(0.), px(1.), rgb(0xFFFFFF).into()).inset(),
                    ])
                })
                .when(!xp, |this| this.rounded_lg())
                .border_1()
                .border_color(border)
                .bg(card_bg)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(Icon::new(icon).small().text_color(title_color))
                        .child(
                            Label::new(title)
                                .when(xp, |l| l.text_size(px(13.)))
                                .when(!xp, |l| l.text_sm())
                                .font_semibold()
                                .text_color(title_color),
                        ),
                )
                .child(content)
        };

        // ---- 导航区：返回桌面 / 返回上一级 / 关闭前台应用 ----
        let weak_nav1 = weak.clone();
        let weak_nav2 = weak.clone();
        let weak_fg = weak.clone();
        let nav_section = section(
            "导航与前台",
            IconName::Compass,
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(Label::new("前台：").text_xs().text_color(muted_fg).flex_none())
                        .child(
                            Label::new(fg_package.clone())
                                .text_xs()
                                .text_color(foreground)
                                .font_semibold()
                                .flex_none(),
                        )
                        .child(
                            Label::new(fg_activity)
                                .text_xs()
                                .text_color(muted_fg)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("qa-home")
                                .outline()
                                .icon(IconName::House)
                                .label("返回桌面")
                                .disabled(no_device)
                                .on_click(move |_, _, cx| {
                                    let _ = weak_nav1.update(cx, |view, cx| {
                                        view.send_keyevent(keyevent::HOME, "返回桌面", cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("qa-back")
                                .outline()
                                .icon(IconName::ArrowLeft)
                                .label("返回上一级")
                                .disabled(no_device)
                                .on_click(move |_, _, cx| {
                                    let _ = weak_nav2.update(cx, |view, cx| {
                                        view.send_keyevent(keyevent::BACK, "返回上一级", cx)
                                    });
                                }),
                        )
                        .child(if xp {
                            theme::xp_tinted_button_md(
                                "qa-stop-fg",
                                IconName::CircleX,
                                "关闭前台应用",
                                rgb(0xB81D13),
                                no_device,
                                Some(SharedString::from(
                                    "查询当前前台应用并 am force-stop（桌面前台时拒绝执行）",
                                )),
                                move |_, window, cx| {
                                    let _ = weak_fg.update(cx, |view, cx| {
                                        view.stop_foreground_app(window, cx)
                                    });
                                },
                            )
                            .into_any_element()
                        } else {
                            Button::new("qa-stop-fg")
                                .outline()
                                .danger()
                                .icon(IconName::CircleX)
                                .label("关闭前台应用")
                                .disabled(no_device)
                                .tooltip("查询当前前台应用并 am force-stop（桌面前台时拒绝执行）")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_fg.update(cx, |view, cx| {
                                        view.stop_foreground_app(window, cx)
                                    });
                                })
                                .into_any_element()
                        }),
                )
                .into_any_element(),
        );

        // ---- 屏幕与系统快捷操作区（D-067：点亮/熄屏/横竖屏/系统设置/开发者/截图） ----
        let screen_section = section(
            "屏幕与系统",
            IconName::Smartphone,
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(quick_action_button(
                            "qa-wake",
                            IconName::Sun,
                            "点亮屏幕",
                            "发送 KEYCODE_WAKEUP 点亮屏幕",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::wake_screen,
                        ))
                        .child(quick_action_button(
                            "qa-sleep",
                            IconName::Moon,
                            "熄屏锁屏",
                            "发送 KEYCODE_SLEEP 熄屏锁屏",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::sleep_screen,
                        ))
                        .child(quick_action_button(
                            "qa-orientation",
                            IconName::RotateCw,
                            "切换横竖屏",
                            "关闭自动旋转并在竖屏/横屏间切换",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::toggle_orientation,
                        )),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(quick_action_button(
                            "qa-open-settings",
                            IconName::Settings,
                            "打开系统设置",
                            "am start -a android.settings.SETTINGS",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::open_system_settings,
                        ))
                        .child(quick_action_button(
                            "qa-open-dev",
                            IconName::Code,
                            "打开开发者选项",
                            "am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::open_developer_options,
                        ))
                        .child(quick_action_button(
                            "qa-screenshot",
                            IconName::Camera,
                            "一键截图到电脑",
                            "exec-out screencap -p 并保存到电脑图片目录",
                            xp,
                            no_device,
                            weak.clone(),
                            QuickActionsView::screenshot_to_host,
                        )),
                )
                .into_any_element(),
        );

        // ---- 音量与亮度区 ----
        let weak_vol_d = weak.clone();
        let weak_vol_u = weak.clone();
        let weak_bri_d = weak.clone();
        let weak_bri_u = weak.clone();
        let vol_text = match music_vol {
            Some(v) => format!("{} / {}", v.current, v.max),
            None => "—".to_string(),
        };
        let bri_text = match brightness {
            Some(b) => match b.value {
                Some(v) => {
                    if b.auto {
                        format!("{v} / 255（自动亮度）")
                    } else {
                        format!("{v} / 255")
                    }
                }
                None => "—".to_string(),
            },
            None => "—".to_string(),
        };
        let av_section = section(
            "媒体音量与亮度",
            IconName::SlidersHorizontal,
            v_flex()
                .w_full()
                .gap_3()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(IconName::Volume2).small().text_color(muted_fg).flex_none())
                        .child(Label::new("媒体音量").text_xs().flex_none())
                        .child(
                            Label::new(vol_text)
                                .text_xs()
                                .text_color(muted_fg)
                                .w(px(70.))
                                .flex_none(),
                        )
                        .child(
                            Button::new("qa-vol-down")
                                .outline()
                                .small()
                                .icon(IconName::Minus)
                                .disabled(no_device || music_vol.is_none())
                                .tooltip("媒体音量 -1")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_vol_d.update(cx, |view, cx| {
                                        view.adjust_music_volume(-VOLUME_STEP, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("qa-vol-up")
                                .outline()
                                .small()
                                .icon(IconName::Plus)
                                .disabled(no_device || music_vol.is_none())
                                .tooltip("媒体音量 +1")
                                .on_click(move |_, _, cx| {
                                    let _ = weak_vol_u.update(cx, |view, cx| {
                                        view.adjust_music_volume(VOLUME_STEP, cx)
                                    });
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(IconName::Sun).small().text_color(muted_fg).flex_none())
                        .child(Label::new("屏幕亮度").text_xs().flex_none())
                        .child(
                            Label::new(bri_text)
                                .text_xs()
                                .text_color(muted_fg)
                                .w(px(120.))
                                .flex_none(),
                        )
                        .child(
                            Button::new("qa-bri-down")
                                .outline()
                                .small()
                                .icon(IconName::Minus)
                                .disabled(no_device)
                                .tooltip(format!("亮度 -{BRIGHTNESS_STEP}（自动亮度开启时先切手动）"))
                                .on_click(move |_, _, cx| {
                                    let _ = weak_bri_d.update(cx, |view, cx| {
                                        view.adjust_brightness(-(BRIGHTNESS_STEP as i16), cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("qa-bri-up")
                                .outline()
                                .small()
                                .icon(IconName::Plus)
                                .disabled(no_device)
                                .tooltip(format!("亮度 +{BRIGHTNESS_STEP}（自动亮度开启时先切手动）"))
                                .on_click(move |_, _, cx| {
                                    let _ = weak_bri_u.update(cx, |view, cx| {
                                        view.adjust_brightness(BRIGHTNESS_STEP as i16, cx)
                                    });
                                }),
                        ),
                )
                .into_any_element(),
        );

        // ---- 应用启动/关闭区 ----
        let weak_launch = weak.clone();
        let weak_stop_app = weak.clone();
        let app_section = section(
            "启动 / 关闭应用",
            IconName::AppWindow,
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    crate::ui::theme::xp_input(Input::new(&self.package_input), cx)
                                        .small()
                                        .list(&self.package_list),
                                ),
                        )
                        .child(
                            Button::new("qa-launch")
                                .primary()
                                .small()
                                .icon(IconName::Play)
                                .label("启动")
                                .disabled(no_device)
                                .on_click(move |_, window, cx| {
                                    let _ = weak_launch.update(cx, |view, cx| {
                                        view.launch_input_app(window, cx)
                                    });
                                }),
                        )
                        .child(if xp {
                            theme::xp_tinted_button(
                                "qa-stop-app",
                                IconName::Square,
                                "关闭",
                                rgb(0xB81D13),
                                no_device,
                                Some(SharedString::from(
                                    "am force-stop（不删数据；卸载请到应用管理页）",
                                )),
                                move |_, window, cx| {
                                    let _ = weak_stop_app.update(cx, |view, cx| {
                                        view.stop_input_app(window, cx)
                                    });
                                },
                            )
                            .into_any_element()
                        } else {
                            Button::new("qa-stop-app")
                                .outline()
                                .small()
                                .danger()
                                .icon(IconName::Square)
                                .label("关闭")
                                .disabled(no_device)
                                .tooltip("am force-stop（不删数据；卸载请到应用管理页）")
                                .on_click(move |_, window, cx| {
                                    let _ = weak_stop_app.update(cx, |view, cx| {
                                        view.stop_input_app(window, cx)
                                    });
                                })
                                .into_any_element()
                        }),
                )
                .child(
                    Label::new("下拉默认列出第三方应用；系统应用可直接输入包名。")
                        .text_xs()
                        .text_color(muted_fg),
                )
                .into_any_element(),
        );

        // ---- 电源区 ----
        let weak_reboot = weak.clone();
        let weak_shutdown = weak.clone();
        let power_section = section(
            "电源（危险操作，需二次确认）",
            IconName::Power,
            h_flex()
                .gap_2()
                .child(if xp {
                    theme::xp_tinted_button_md(
                        "qa-reboot",
                        IconName::RotateCw,
                        "重启设备",
                        rgb(0xB81D13),
                        no_device,
                        None,
                        move |_, window, cx| {
                            let _ = weak_reboot.update(cx, |view, cx| {
                                view.confirm_reboot(window, cx)
                            });
                        },
                    )
                    .into_any_element()
                } else {
                    Button::new("qa-reboot")
                        .outline()
                        .danger()
                        .icon(IconName::RotateCw)
                        .label("重启设备")
                        .disabled(no_device)
                        .on_click(move |_, window, cx| {
                            let _ = weak_reboot.update(cx, |view, cx| {
                                view.confirm_reboot(window, cx)
                            });
                        })
                        .into_any_element()
                })
                .child(if xp {
                    theme::xp_tinted_button_md(
                        "qa-shutdown",
                        IconName::Power,
                        "关机",
                        rgb(0xB81D13),
                        no_device,
                        None,
                        move |_, window, cx| {
                            let _ = weak_shutdown.update(cx, |view, cx| {
                                view.confirm_shutdown(window, cx)
                            });
                        },
                    )
                    .into_any_element()
                } else {
                    Button::new("qa-shutdown")
                        .outline()
                        .danger()
                        .icon(IconName::Power)
                        .label("关机")
                        .disabled(no_device)
                        .on_click(move |_, window, cx| {
                            let _ = weak_shutdown.update(cx, |view, cx| {
                                view.confirm_shutdown(window, cx)
                            });
                        })
                        .into_any_element()
                })
                .into_any_element(),
        );

        // ---- 顶栏：设备 + 刷新 ----
        let weak_refresh = weak.clone();
        let header = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .child(Label::new("快捷操作").text_xl().font_semibold())
            .child(div().flex_1())
            .child(
                Label::new(if loading {
                    format!("查询状态中…（{serial_text}）")
                } else {
                    format!("目标设备：{serial_text}")
                })
                .text_xs()
                .text_color(muted_fg),
            )
            .child(
                Button::new("qa-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label("刷新状态")
                    .disabled(no_device)
                    .tooltip("重新读取亮度/音量/前台应用（按需查询，无后台轮询）")
                    .on_click(move |_, _, cx| {
                        let _ = weak_refresh.update(cx, |view, cx| view.refresh_state(cx));
                    }),
            );

        v_flex()
            .size_full()
            .bg(theme_bg)
            .p_4()
            .gap_3()
            .child(header)
            // 无设备提示
            .when(no_device, |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .rounded_md()
                        .bg(gpui::hsla(0.09, 0.85, 0.5, 0.12))
                        .child(Icon::new(IconName::CircleAlert).small().text_color(cx.theme().warning))
                        .child(
                            Label::new("没有可用的在线设备：请先在设备管理页连接设备。")
                                .text_xs(),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .gap_3()
                            .child(nav_section)
                            .child(screen_section)
                            .child(av_section)
                            .child(app_section)
                            .child(power_section),
                    ),
            )
    }
}
