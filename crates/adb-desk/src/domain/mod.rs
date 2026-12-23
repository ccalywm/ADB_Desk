// Domain 层：纯业务模型与解析规则，不依赖 gpui，可独立单元测试。
pub mod api_debug;
pub mod apk;
pub mod capture;
pub mod device;
pub mod device_control;
pub mod device_info;
pub mod file;
pub mod http_stream;
pub mod log;
pub mod log_filter;
pub mod mqtt;
pub mod net_capture;
pub mod pcap;
pub mod root_capture;
pub mod scrcpy;
pub mod tcp_stream;
pub mod tls_hello;
