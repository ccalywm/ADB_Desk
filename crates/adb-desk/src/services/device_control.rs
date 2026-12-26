// DeviceControlService：设备快捷控制服务（返工 R5，D-040）。
//
// 职责（约束 3.1-5：所有 ADB 操作统一经服务封装，UI 不直接执行命令）：
// - 按键：返回桌面/返回上一级/音量加减（input keyevent，固定码无注入面）；
// - 亮度：读取（settings get）与设置（settings put system screen_brightness；
//   自动亮度开启时先切手动，否则系统会覆盖设置值）；
// - 音量：读取（dumpsys audio 解析，真机实证 `media volume --get` 在部分
//   设备不可用）与设置（cmd media_session volume --stream N --set V，
//   真机 .9/.18 双验证可用）；
// - 电源：重启（reboot）/关机（reboot -p）——**危险操作**，UI 必须
//   AlertDialog 二次确认后才调用（约束 3.5-2）；
// - 关闭前台应用：查前台 Activity（复用 app_service 解析）→ am force-stop。
//
// 全部为一次性命令，无长驻进程、无轮询（约束 3.4-6）。
// 无状态可 Clone（同 DeviceInfoService/ApkManagerService 形态）。

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::domain::device_control::{
    parse_brightness, parse_brightness_auto, parse_dumpsys_audio_volumes, AudioStream,
    StreamVolume,
};
use crate::services::adb::{AdbError, AdbService};

/// 控制命令超时（均为轻量一次性命令）。
const CONTROL_TIMEOUT: Duration = Duration::from_secs(15);

/// 设备控制操作错误。Display 为中文提示，保留 ADB 原始输出（约束 3.3-5）。
#[derive(Debug, Error)]
pub enum ControlError {
    #[error("{0}")]
    Adb(#[from] AdbError),
    /// 命令已执行但业务失败（设备端报错文本）
    #[error("{explain}（ADB 原始输出：{raw}）")]
    OperationFailed { explain: String, raw: String },
}

/// 当前亮度状态。
#[derive(Debug, Clone, Copy)]
pub struct BrightnessState {
    /// 亮度值（0~255；读取失败为 None）
    pub value: Option<u8>,
    /// 自动亮度是否开启（开启时手动设置无效，UI 应提示）
    pub auto: bool,
}

/// 设备快捷控制服务。
#[derive(Clone)]
pub struct DeviceControlService {
    adb: AdbService,
}

impl DeviceControlService {
    pub fn new(adb: AdbService) -> Self {
        Self { adb }
    }

    /// 执行单条设备端 shell 命令（服务内固定字符串，无用户输入拼接，约束 3.5-1）。
    async fn shell(&self, serial: &str, command: &str) -> Result<String, AdbError> {
        let output = self
            .adb
            .run_with(Some(serial), &["shell", command], CONTROL_TIMEOUT)
            .await?;
        Ok(output.stdout)
    }

    // ---- 按键 ----

    /// 发送 keyevent（HOME/BACK/音量加减等，码值来自 domain::device_control::keyevent）。
    pub async fn keyevent(&self, serial: &str, code: u8) -> Result<(), ControlError> {
        self.shell(serial, &format!("input keyevent {code}")).await?;
        Ok(())
    }

    // ---- 屏幕与系统（快捷操作，D-067） ----

    /// 点亮屏幕（KEYCODE_WAKEUP = 224）。
    pub async fn wake_screen(&self, serial: &str) -> Result<(), ControlError> {
        self.keyevent(serial, 224).await
    }

    /// 熄屏锁屏（KEYCODE_SLEEP = 223；API 19+，旧设备可能无效由命令报错如实反馈）。
    pub async fn sleep_screen(&self, serial: &str) -> Result<(), ControlError> {
        self.keyevent(serial, 223).await
    }

    /// 切换横竖屏：关闭自动旋转后按 0（竖屏）/1（横屏）互切，返回切换后是否横屏。
    pub async fn toggle_orientation(&self, serial: &str) -> Result<bool, ControlError> {
        let raw = self
            .shell(serial, "settings get system user_rotation")
            .await?;
        let current = raw.trim().parse::<i32>().unwrap_or(0);
        let next = if current == 1 || current == 3 { 0 } else { 1 };
        self.shell(serial, "settings put system accelerometer_rotation 0")
            .await?;
        self.shell(serial, &format!("settings put system user_rotation {next}"))
            .await?;
        Ok(next == 1 || next == 3)
    }

    /// 打开系统设置首页。
    pub async fn open_system_settings(&self, serial: &str) -> Result<(), ControlError> {
        self.shell(serial, "am start -a android.settings.SETTINGS")
            .await?;
        Ok(())
    }

    /// 打开开发者选项界面。
    pub async fn open_developer_options(&self, serial: &str) -> Result<(), ControlError> {
        self.shell(
            serial,
            "am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS",
        )
        .await?;
        Ok(())
    }

    /// 抓取设备当前屏幕为 PNG 字节（校验 PNG 魔数；截图到电脑与现场包共用）。
    pub async fn screenshot_png(&self, serial: &str) -> Result<Vec<u8>, ControlError> {
        let out = self
            .adb
            .run_bytes_for_device(
                serial,
                &["exec-out", "screencap", "-p"],
                Duration::from_secs(20),
            )
            .await?;
        if out.stdout.len() < 8 || &out.stdout[..8] != b"\x89PNG\r\n\x1a\n" {
            let head = String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(120)]);
            return Err(ControlError::OperationFailed {
                explain: "截图失败：设备端输出不是有效的 PNG 图片".to_string(),
                raw: head.to_string(),
            });
        }
        Ok(out.stdout)
    }

    /// 一键截图保存到电脑图片目录（用户图片目录，回退桌面/临时目录）。
    /// 路径由程序固定生成，不接收用户输入；PNG 字节经二进制通道传输。
    pub async fn screenshot_to_host(&self, serial: &str) -> Result<PathBuf, ControlError> {
        let bytes = self.screenshot_png(serial).await?;
        let dir = host_picture_dir();
        std::fs::create_dir_all(&dir).map_err(|err| ControlError::OperationFailed {
            explain: format!("无法创建截图目录 {}", dir.display()),
            raw: err.to_string(),
        })?;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("adb_desk_{secs}.png"));
        std::fs::write(&path, &bytes).map_err(|err| ControlError::OperationFailed {
            explain: format!("写入截图文件失败 {}", path.display()),
            raw: err.to_string(),
        })?;
        tracing::info!("截图已保存到电脑：{}（{serial}）", path.display());
        Ok(path)
    }

    // ---- 亮度 ----

    /// 读取当前亮度与自动亮度模式。
    pub async fn get_brightness(&self, serial: &str) -> BrightnessState {
        // 两个值一条命令取回（减少 adb 往返；输出两行）
        let out = self
            .shell(
                serial,
                "settings get system screen_brightness; settings get system screen_brightness_mode",
            )
            .await
            .unwrap_or_default();
        let mut lines = out.lines();
        let value = lines.next().and_then(parse_brightness);
        let auto = lines.next().map(parse_brightness_auto).unwrap_or(false);
        BrightnessState { value, auto }
    }

    /// 设置亮度（0~255）。自动亮度开启时先切手动模式（否则系统立即覆盖
    /// 设置值，用户会看到「调了没反应」）。
    pub async fn set_brightness(&self, serial: &str, value: u8) -> Result<(), ControlError> {
        self.shell(serial, "settings put system screen_brightness_mode 0")
            .await?;
        self.shell(serial, &format!("settings put system screen_brightness {value}"))
            .await?;
        Ok(())
    }

    // ---- 音量 ----

    /// 读取五路音量（dumpsys audio 设备端 grep 精简后解析——全量 28KB
    /// 精简到 ~6KB，SurfaceFlinger 同先例；真机实证 media volume --get
    /// 在部分设备不可用，读取一律走 dumpsys）。
    pub async fn get_volumes(&self, serial: &str) -> Result<Vec<StreamVolume>, ControlError> {
        let out = self
            .shell(
                serial,
                "dumpsys audio | grep -E 'STREAM_|Min:|Max:|streamVolume:'",
            )
            .await?;
        Ok(parse_dumpsys_audio_volumes(&out))
    }

    /// 设置指定流音量（cmd media_session volume；值域按流 Max 钳制由调用方
    /// 结合 get_volumes 完成，本方法透传设备端校验）。
    pub async fn set_volume(
        &self,
        serial: &str,
        stream: AudioStream,
        value: u8,
    ) -> Result<(), ControlError> {
        let index = stream.index();
        self.shell(
            serial,
            &format!("cmd media_session volume --stream {index} --set {value}"),
        )
        .await?;
        Ok(())
    }

    /// 音量步进调节（+/- delta，按当前值钳制到 [min, max]）。
    /// 当前值从 get_volumes 取；读取失败时报错（不盲调）。
    pub async fn adjust_volume(
        &self,
        serial: &str,
        stream: AudioStream,
        delta: i16,
    ) -> Result<u8, ControlError> {
        let vols = self.get_volumes(serial).await?;
        let Some(cur) = vols.iter().find(|v| v.stream == stream) else {
            return Err(ControlError::OperationFailed {
                explain: format!("未找到{}音量信息", stream.label()),
                raw: "dumpsys audio 缺少该流段".to_string(),
            });
        };
        let target = (cur.current as i16 + delta).clamp(cur.min as i16, cur.max as i16) as u8;
        if target != cur.current {
            self.set_volume(serial, stream, target).await?;
        }
        Ok(target)
    }

    // ---- 电源（危险操作：UI 必须二次确认后调用，约束 3.5-2） ----

    /// 重启设备（adb reboot）。
    pub async fn reboot(&self, serial: &str) -> Result<(), ControlError> {
        self.adb
            .run_with(Some(serial), &["reboot"], CONTROL_TIMEOUT)
            .await?;
        tracing::info!("设备重启命令已发送：{serial}");
        Ok(())
    }

    /// 关机（adb reboot -p；部分设备会进入充电模式而非完全断电，如实说明）。
    pub async fn shutdown(&self, serial: &str) -> Result<(), ControlError> {
        self.adb
            .run_with(Some(serial), &["reboot", "-p"], CONTROL_TIMEOUT)
            .await?;
        tracing::info!("设备关机命令已发送：{serial}");
        Ok(())
    }

    // ---- 前台应用 ----

    /// 关闭当前前台应用：查前台包名 → am force-stop。
    /// 返回被停止的包名（UI 通知展示）；无前台（锁屏/Launcher）时如实报错。
    pub async fn stop_foreground_app(&self, serial: &str) -> Result<String, ControlError> {
        let out = self
            .shell(
                serial,
                "dumpsys activity activities | grep -E 'mResumedActivity|mFocusedApp'",
            )
            .await?;
        let Some(fg) = crate::domain::apk::parse_foreground_activity(&out) else {
            return Err(ControlError::OperationFailed {
                explain: "未检测到前台应用（可能处于锁屏或桌面）".to_string(),
                raw: out.trim().to_string(),
            });
        };
        // 桌面本身不作为「前台应用」停止（停 Launcher 体验破坏大，如实拒绝）
        if is_launcher_package(&fg.package) {
            return Err(ControlError::OperationFailed {
                explain: format!("当前前台是桌面（{}），无需关闭", fg.package),
                raw: fg.component.clone(),
            });
        }
        self.shell(serial, &format!("am force-stop {}", crate::infra::process::quote_device_arg(&fg.package)))
            .await?;
        tracing::info!("已关闭前台应用：{}（{serial}）", fg.package);
        Ok(fg.package)
    }
}

/// 截图保存目录：优先用户图片目录，其次桌面，最后临时目录。
fn host_picture_dir() -> PathBuf {
    if let Some(dirs) = directories::UserDirs::new() {
        if let Some(pic) = dirs.picture_dir() {
            return pic.to_path_buf();
        }
        if let Some(desktop) = dirs.desktop_dir() {
            return desktop.to_path_buf();
        }
    }
    std::env::temp_dir()
}

/// 常见 Launcher 包名特征（停止桌面无意义且体验破坏，快捷操作拒绝执行）。
/// 判定保守：包名含 launcher、或以 .home/.tui 结尾才视为桌面，宁可漏判不误判
/// （漏判的代价只是 force-stop 了桌面进程，系统会自动重启它）。
fn is_launcher_package(package: &str) -> bool {
    let p = package.to_lowercase();
    p.contains("launcher") || p.ends_with(".home") || p.ends_with(".tui")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher包名判定() {
        assert!(is_launcher_package("com.android.launcher3"));
        assert!(is_launcher_package("com.miui.home"));
        assert!(is_launcher_package("com.android.home"));
        // 普通应用不误判
        assert!(!is_launcher_package("com.itc.medicalcare"));
        assert!(!is_launcher_package("li.songe.gkd"));
        // 含 home 但非 .home 段的普通包不误判
        assert!(!is_launcher_package("com.homepage.app"));
    }
}
