// 文件类型图标调色板（返工 G3：图标彩色化，参考现代文件管理器/IDE）。
//
// 设计原则：
// - 固定 HSL 色相，深浅主题下均清晰可辨（亮度取中段 0.5~0.6）；
// - 只用于**装饰性**图标着色，状态语义色（成功/警告/危险）仍走主题语义色；
// - 按扩展名分类：目录/文本代码/图片/音视频/压缩包/安装包/可执行/其他。
// 不引入第三方图标库或主题库（依赖纪律）。

use gpui::{Hsla, hsla};

/// 目录（蓝）
pub const FOLDER: Hsla = hsla_const(0.58, 0.72, 0.55);
/// 文本/代码/配置（绿）
pub const TEXT: Hsla = hsla_const(0.35, 0.62, 0.48);
/// 图片（粉）
pub const IMAGE: Hsla = hsla_const(0.9, 0.62, 0.58);
/// 音频/视频（紫）
pub const MEDIA: Hsla = hsla_const(0.76, 0.58, 0.58);
/// 压缩包（橙）
pub const ARCHIVE: Hsla = hsla_const(0.07, 0.78, 0.52);
/// APK/安装包（青绿）
pub const APK: Hsla = hsla_const(0.45, 0.7, 0.45);
/// 可执行/库（红棕）
pub const EXEC: Hsla = hsla_const(0.02, 0.6, 0.5);

/// const 上下文的 hsla 构造（gpui::hsla 是 const fn，此处仅取别名统一写法）。
const fn hsla_const(h: f32, s: f32, l: f32) -> Hsla {
    hsla(h, s, l, 1.0)
}

/// 按文件扩展名分类取色（小写比较；未知扩展用中性灰由调用方决定）。
pub fn color_for_extension(ext: &str) -> Option<Hsla> {
    let ext = ext.to_ascii_lowercase();
    let color = match ext.as_str() {
        // 文本/代码/配置
        "txt" | "md" | "log" | "json" | "xml" | "toml" | "yaml" | "yml" | "ini" | "cfg"
        | "conf" | "csv" | "rs" | "java" | "kt" | "c" | "h" | "cpp" | "py" | "js" | "ts"
        | "sh" | "bat" | "ps1" | "gradle" | "properties" => TEXT,
        // 图片
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "heic" => IMAGE,
        // 音视频
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "mp4" | "mkv" | "avi" | "mov" | "webm"
        | "3gp" | "m4a" => MEDIA,
        // 压缩包
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" => ARCHIVE,
        // 安装包
        "apk" | "apks" | "aab" | "xapk" => APK,
        // 可执行/库
        "exe" | "dll" | "so" | "bin" | "img" => EXEC,
        _ => return None,
    };
    Some(color)
}
