//! 从系统剪贴板读取图片，供页面粘贴使用。
//!
//! WebKitGTK 2.50.4 的 paste 事件拿不到系统剪贴板里的图片，
//! 因此在 Rust 侧用 xclip 读取 image/png，base64 编码后交给 JS 注入页面。

use base64::Engine;

/// 读取剪贴板里的 PNG 图片，返回 base64 字符串（无 data: 前缀）。
/// 剪贴板没有图片时返回空字符串。
#[tauri::command]
pub fn read_clipboard_image() -> String {
    let output = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "image/png", "-o"])
        .output();

    match output {
        Ok(out) if out.status.success() && !out.stdout.is_empty() => {
            base64::engine::general_purpose::STANDARD.encode(&out.stdout)
        }
        _ => String::new(),
    }
}
