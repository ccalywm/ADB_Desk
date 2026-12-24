// ADB 集成服务：可执行文件定位（locator）与统一命令封装（service）。
// 所有 ADB 操作的唯一出口（约束 3.1-5）。
pub mod locator;
pub mod service;

pub use locator::{AdbCandidate, AdbLocator};
pub use service::{AdbError, AdbService, CONNECT_TIMEOUT_SECS, connect_failure_explain};
