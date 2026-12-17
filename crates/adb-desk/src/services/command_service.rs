// CommandService：ADB 终端命令服务（第六阶段）。
//
// 职责（约束 3.1-5：所有 ADB 操作统一经服务封装，UI 不直接执行命令）：
// - 命令行拆分：按空白拆分为 adb 参数数组，支持双引号包裹含空格参数
//   （拆出的每个参数经 argv 直传 adb，绝不拼接本地 Shell，约束 3.1-5/3.5-1）；
// - 变量替换：${device_serial} / ${package_name} / ${output_directory}；
// - 危险命令识别：reboot/rm -r|f/dd/mkfs/wipe/uninstall/format 等 →
//   返回中文原因，UI 二次确认后才执行（约束 3.5-2）；
// - 流式执行：spawn_streaming 启动 `adb [-s serial] <args>`，
//   stdout/stderr 实时推给消费方（终端页），句柄可取消（kill）。
//
// 用户输入的命令**参数**直接进入 argv 数组（adb 可执行文件的参数），
// 不经过任何本地 Shell 解释——本地注入面为零；设备端命令
// （adb shell <cmd>）的注入风险由 adb 自身的设备端 shell 边界约束，
// 危险设备端命令由识别器兜底提示（约束 3.5-1 语义）。

use crate::services::adb::{AdbError, AdbService};

/// 变量替换上下文（终端页组装）。
#[derive(Debug, Clone, Default)]
pub struct CommandVars {
    /// ${device_serial}：当前全局选中设备
    pub device_serial: String,
    /// ${package_name}：终端页变量输入框的值（可空）
    pub package_name: String,
    /// ${output_directory}：默认导出目录（未配置为空）
    pub output_directory: String,
}

/// 命令识别结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRisk {
    /// 普通命令
    Normal,
    /// 破坏性命令（reason 为中文说明；UI 必须二次确认，约束 3.5-2）
    Destructive { reason: String },
    /// 直接禁止的命令（违反 AGENTS.md 约束 3.1-9：不得擅自 kill-server）
    Forbidden { reason: String },
}

/// ADB 终端命令服务。无状态可 Clone。
#[derive(Clone)]
pub struct CommandService {
    adb: AdbService,
}

impl CommandService {
    pub fn new(adb: AdbService) -> Self {
        Self { adb }
    }

    /// 当前 adb 路径文本（终端页启动前检查是否已完成 ADB 检测）。
    pub fn adb_path_text(&self) -> Option<String> {
        self.adb.adb_path().map(|p| p.to_string_lossy().to_string())
    }

    /// 变量替换（替换发生在拆分前；变量值含空格时替换结果仍按引号规则拆分）。
    pub fn substitute(input: &str, vars: &CommandVars) -> String {
        input
            .replace("${device_serial}", &vars.device_serial)
            .replace("${package_name}", &vars.package_name)
            .replace("${output_directory}", &vars.output_directory)
    }

    /// 命令行 → adb 参数数组。
    ///
    /// 规则：空白分隔；双引号包裹的段视为单个参数（引号剥离，内部空白保留）；
    /// 不支持转义嵌套（终端场景够用，复杂参数提示用户用引号）。
    /// 返回 Err 时为中文原因（引号未闭合/空命令）。
    pub fn split_args(input: &str) -> Result<Vec<String>, String> {
        let mut args: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        let mut has_token = false;
        for ch in input.chars() {
            match ch {
                '"' => {
                    in_quotes = !in_quotes;
                    has_token = true;
                }
                c if c.is_whitespace() && !in_quotes => {
                    if has_token {
                        args.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                c => {
                    current.push(c);
                    has_token = true;
                }
            }
        }
        if in_quotes {
            return Err("命令中的双引号未闭合".to_string());
        }
        if has_token {
            args.push(current);
        }
        if args.is_empty() {
            return Err("命令为空".to_string());
        }
        Ok(args)
    }

    /// 危险命令识别（对拆分后的 adb 参数判定）。
    ///
    /// 判定基于**参数词元**（而非整串子串），避免 "perform" 含 "rm" 之类误报：
    /// - 独立词元命中（rm/dd/reboot/uninstall/mkfs/wipe/flash/format/factory-reset）；
    /// - 相邻词元对命中（pm clear / pm disable-user / fastboot flash 等）。
    pub fn assess_risk(args: &[String]) -> CommandRisk {
        // 词元展开：引号包裹的设备端命令整体是一个参数（如 shell "rm -rf /x"），
        // 按空白再拆一层，保证嵌套形态也能识别（宁可多提示不可漏提示）
        let tokens: Vec<String> = args
            .iter()
            .flat_map(|a| {
                a.split_whitespace()
                    .map(|w| w.to_lowercase())
                    .collect::<Vec<_>>()
            })
            .collect();

        // 禁止类：kill-server 会重启共享的 ADB Server，影响 Android Studio
        // 等工具（约束 3.1-9：只有设备管理页显式二次确认入口才允许）
        if tokens.iter().any(|t| t == "kill-server") {
            return CommandRisk::Forbidden {
                reason: "kill-server 会中断共享 ADB Server 的其他工具（如 Android Studio），\
请改用「设备管理」页的重启 Server 功能（带完整风险提示）"
                    .to_string(),
            };
        }

        // 单词元破坏性命令
        const SINGLE_DESTRUCTIVE: &[(&str, &str)] = &[
            ("rm", "删除设备文件（rm）不可恢复"),
            ("rmdir", "删除设备目录（rmdir）不可恢复"),
            ("dd", "dd 磁盘写入可能损坏设备"),
            ("reboot", "重启设备（reboot）将中断设备上的全部操作"),
            ("uninstall", "卸载应用将删除其全部数据"),
            ("mkfs", "格式化分区（mkfs）将清除全部数据"),
            ("wipe", "wipe 将清除设备数据"),
            ("flash", "刷写分区（flash）有变砖风险"),
            ("format", "格式化操作将清除全部数据"),
            ("shutdown", "关机（shutdown）将中断设备"),
        ];
        for (token, reason) in SINGLE_DESTRUCTIVE {
            if tokens.iter().any(|t| t == token) {
                return CommandRisk::Destructive {
                    reason: (*reason).to_string(),
                };
            }
        }

        // 相邻词元对（pm clear / pm disable-user / am force-stop 不算危险，
        // 但 pm clear 清数据不可恢复）
        for pair in tokens.windows(2) {
            match (pair[0].as_str(), pair[1].as_str()) {
                ("pm", "clear") => {
                    return CommandRisk::Destructive {
                        reason: "清除应用数据（pm clear）不可恢复".to_string(),
                    }
                }
                ("pm", "disable-user") | ("pm", "disable") => {
                    return CommandRisk::Destructive {
                        reason: "停用应用（pm disable-user）将使其不可运行".to_string(),
                    }
                }
                ("svc", "data") | ("svc", "wifi") => {
                    return CommandRisk::Destructive {
                        reason: "开关数据/Wi-Fi（svc）将改变设备网络状态".to_string(),
                    }
                }
                _ => {}
            }
        }

        // 词元内部前缀形态：reboot bootloader / fastboot -w 等由单词元已覆盖；
        // 恢复出厂（--wipe-data 参数形态）
        if tokens.iter().any(|t| t.contains("wipe-data") || t.contains("factory-reset")) {
            return CommandRisk::Destructive {
                reason: "恢复出厂设置将清除全部数据".to_string(),
            };
        }

        CommandRisk::Normal
    }

    /// 流式执行 adb 命令（终端页调用；实时输出经 channel 推回）。
    /// args 为 adb 子命令及参数（不含程序名；-s <serial> 由调用方决定——
    /// 终端允许用户显式写 -s 或不带设备执行 devices/version 等全局命令）。
    pub fn spawn(
        &self,
        args: &[String],
    ) -> Result<
        (
            crate::infra::process::ProcessHandle,
            futures::channel::mpsc::UnboundedReceiver<crate::infra::process::StreamChunk>,
        ),
        AdbError,
    > {
        let Some(adb_path) = self.adb.adb_path() else {
            return Err(AdbError::NoAdbPath);
        };
        let program = adb_path.to_string_lossy().to_string();
        let argv: Vec<String> = args.to_vec();
        let streaming = crate::infra::process::spawn_streaming(&program, &argv, &self.adb.executor())?;
        Ok((streaming.handle, streaming.receiver))
    }
}

// 终端不设硬超时：长任务由用户显式「取消」kill 进程（约束 3.4-2：
// 所有长任务必须有明确生命周期，支持取消）。

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 命令行拆分() {
        assert_eq!(
            CommandService::split_args("shell pm list packages -3").unwrap(),
            vec!["shell", "pm", "list", "packages", "-3"]
        );
        // 引号包裹含空格参数
        assert_eq!(
            CommandService::split_args(r#"shell input text "hello world""#).unwrap(),
            vec!["shell", "input", "text", "hello world"]
        );
        // 多空格与首尾空白
        assert_eq!(
            CommandService::split_args("  devices   -l ").unwrap(),
            vec!["devices", "-l"]
        );
        // 引号未闭合
        assert!(CommandService::split_args(r#"shell "abc"#).is_err());
        // 空命令
        assert!(CommandService::split_args("   ").is_err());
    }

    #[test]
    fn 变量替换() {
        let vars = CommandVars {
            device_serial: "172.16.14.7:5555".to_string(),
            package_name: "com.foo.bar".to_string(),
            output_directory: "D:/export".to_string(),
        };
        assert_eq!(
            CommandService::substitute("-s ${device_serial} shell pm path ${package_name}", &vars),
            "-s 172.16.14.7:5555 shell pm path com.foo.bar"
        );
        assert_eq!(
            CommandService::substitute("pull /sdcard/a.txt ${output_directory}", &vars),
            "pull /sdcard/a.txt D:/export"
        );
        // 未提供的变量原样保留（用户可见，便于发现拼写错误）
        assert_eq!(
            CommandService::substitute("shell ${unknown_var}", &vars),
            "shell ${unknown_var}"
        );
    }

    #[test]
    fn 危险命令识别() {
        // 普通命令
        assert_eq!(
            CommandService::assess_risk(&["devices".to_string(), "-l".to_string()]),
            CommandRisk::Normal
        );
        assert_eq!(
            CommandService::assess_risk(
                &["shell".to_string(), "pm".to_string(), "list".to_string(), "packages".to_string()]
            ),
            CommandRisk::Normal
        );
        // kill-server 禁止
        assert!(matches!(
            CommandService::assess_risk(&["kill-server".to_string()]),
            CommandRisk::Forbidden { .. }
        ));
        // reboot 破坏性
        assert!(matches!(
            CommandService::assess_risk(&["reboot".to_string(), "bootloader".to_string()]),
            CommandRisk::Destructive { .. }
        ));
        // rm 独立参数判定（perform 不误报）
        assert!(matches!(
            CommandService::assess_risk(
                &["shell".to_string(), "rm".to_string(), "-rf".to_string(), "/sdcard/x".to_string()]
            ),
            CommandRisk::Destructive { .. }
        ));
        assert_eq!(
            CommandService::assess_risk(
                &["shell".to_string(), "perform".to_string(), "task".to_string()]
            ),
            CommandRisk::Normal
        );
        // uninstall / pm clear / dd / mkfs
        assert!(matches!(
            CommandService::assess_risk(&["uninstall".to_string(), "com.foo".to_string()]),
            CommandRisk::Destructive { .. }
        ));
        assert!(matches!(
            CommandService::assess_risk(
                &["shell".to_string(), "pm".to_string(), "clear".to_string(), "com.foo".to_string()]
            ),
            CommandRisk::Destructive { .. }
        ));
        assert!(matches!(
            CommandService::assess_risk(
                &["shell".to_string(), "dd".to_string(), "if=/dev/zero".to_string()]
            ),
            CommandRisk::Destructive { .. }
        ));
        assert!(matches!(
            CommandService::assess_risk(&["shell".to_string(), "mkfs".to_string()]),
            CommandRisk::Destructive { .. }
        ));
        // shell reboot（嵌套在 shell 后也识别）
        assert!(matches!(
            CommandService::assess_risk(&["shell".to_string(), "reboot".to_string()]),
            CommandRisk::Destructive { .. }
        ));
    }
}
