// 构建脚本：Windows 下增大主线程栈（默认 1MB 不足以承载 gpui 深递归渲染，KI-012）。
fn main() {
    // MSVC 链接器 /STACK 设置：保留 16MB，提交 4MB
    #[cfg(target_os = "windows")]
    println!("cargo:rustc-link-arg=/STACK:16777216,4194304");
}
