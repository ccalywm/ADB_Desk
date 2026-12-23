// Application 层：业务服务。UI 不直接执行外部命令，一律经服务接口。
pub mod adb;
pub mod command_service;
pub mod device_control;
pub mod device_info_service;
pub mod device_service;
pub mod file_service;
pub mod transfer;
pub mod logcat_service;
pub mod app_service;
pub mod operation_log;
pub mod screen_capture_service;
pub mod scrcpy_locator;
pub mod scrcpy_service;
pub mod api_debug_service;
pub mod cert_authority;
pub mod network_monitor_service;
pub mod proxy_service;
