// muse-desktop —— Rust + Tauri 包装 muse.ai 为独立 Linux 桌面窗口
// 渲染引擎：系统 WebKitGTK
//
// 模块划分：
//   config     —— 从环境变量读取配置
//   clipboard  —— 读系统剪贴板图片（补 WebKit 粘贴图片的短板）
//   patch_js   —— 注入页面的 JS 补丁（含闪退根因说明）
//   navigation —— 导航 / 外链拦截的纯逻辑
//   window     —— 窗口创建与装配

mod clipboard;
mod config;
mod navigation;
mod patch_js;
mod window;

fn main() {
    let config = config::Config::from_env();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![clipboard::read_clipboard_image])
        .setup(move |app| Ok(window::build(app, &config)?))
        .run(tauri::generate_context!())
        .expect("error while running muse-desktop");
}
