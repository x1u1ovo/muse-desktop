//! 窗口创建与装配。

use crate::config::{Config, DEFAULT_URL};
use crate::navigation;
use crate::patch_js::{NAV_SHIM_JS, PATCH_JS};
use std::time::Duration;
use tauri::{App, Manager, Runtime, WebviewWindowBuilder};
use url::Url;

/// 创建并构建主窗口。
///
/// - 加载 `config.start_url`
/// - 注入 `PATCH_JS`
/// - 装配导航 / 新窗口拦截
/// - 若配置了代理则显式注入
pub fn build<R: Runtime>(app: &App<R>, config: &Config) -> tauri::Result<()> {
    let start_url = match Url::parse(&config.start_url) {
        Ok(url) => url,
        Err(e) => {
            eprintln!(
                "MUSE_URL『{}』不是合法 URL: {e}，回退到默认地址",
                config.start_url
            );
            Url::parse(DEFAULT_URL).expect("默认地址必须合法")
        }
    };

    let app_handle = app.handle().clone();
    let fallback_url = start_url.clone();

    let mut builder =
        WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(start_url))
            .title("Muse")
            .inner_size(1280.0, 860.0)
            .min_inner_size(800.0, 600.0)
            .center()
            .initialization_script(PATCH_JS)
            .initialization_script_for_all_frames(NAV_SHIM_JS)
            // 导航拦截：站内放行，外链交系统浏览器；被拒绝的外链随后回退到起始页。
            .on_navigation(move |url| -> bool {
                if navigation::allow_navigation(url) {
                    true
                } else {
                    // 外链已在外部浏览器打开，把 Muse 窗口带回 muse.ai，避免卡在引导页。
                    let handle = app_handle.clone();
                    let fallback = fallback_url.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(300));
                        if let Some(win) = handle.get_webview_window("main") {
                            let _ = win.navigate(fallback);
                        }
                    });
                    false
                }
            })
            // 新窗口拦截：绝不新建 WebView，外链交系统浏览器
            .on_new_window(|url, _features| {
                navigation::handle_new_window_url(&url);
                tauri::webview::NewWindowResponse::<R>::Deny
            });

    if config.proxy.is_empty() {
        // 空字符串表示不显式设置代理，沿用系统设置
    } else if let Ok(proxy_url) = Url::parse(&config.proxy) {
        builder = builder.proxy_url(proxy_url);
    } else {
        eprintln!("MUSE_PROXY『{}』不是合法 URL，已忽略", config.proxy);
    }

    builder.build()?;
    Ok(())
}
