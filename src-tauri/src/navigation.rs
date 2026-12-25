//! 导航与新窗口拦截逻辑（纯逻辑，不含 Runtime 泛型）。
//!
//! 站内导航放行，外链交给系统默认浏览器（用 `xdg-open`），
//! 从 Rust 层杜绝 WebKit 创建新 WebView。
//! 具体的 Tauri 回调闭包在 `window` 模块里构造。

use url::Url;

/// 允许在当前窗口内导航的域名（含其子域名）。
///
/// `metaaiusercontent.com` 是 muse.ai 页面内嵌的 HTML 预览域
/// （如 `htmlpreview.s.metaaiusercontent.com`）。这类内容属于页面的一部分，
/// 必须在 Muse 窗口内打开；若当成外链交给 `xdg-open`，会拉起 Firefox 新实例
/// 并与其 profile 锁冲突，弹出 "Firefox is already running... not responding"。
const INTERNAL_HOSTS: &[&str] = &[
    "muse.ai",
    "meta.com",
    "facebook.com",
    "metaaiusercontent.com",
];

/// 判断 URL 是否属于站内（含子域名）。
pub fn is_internal(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        INTERNAL_HOSTS.iter().any(|base| {
            host.eq_ignore_ascii_case(base)
                || host
                    .strip_suffix(base)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    })
}

/// 必须用 Chrome（而非系统默认浏览器 Firefox）打开的域名。
///
/// Chrome Web Store 链接若交给 xdg-open，会拉起 Firefox 新实例；
/// 已运行的 Firefox 单实例交接 socket 失效时，就会弹出
/// "Firefox is already running... not responding"，把 Muse 卡在 Opening 页。
fn needs_chrome(url: &Url) -> bool {
    url.host_str().is_some_and(|h| {
        h.eq_ignore_ascii_case("chromewebstore.google.com")
            || h.eq_ignore_ascii_case("chrome.google.com")
    })
}

/// 找到可用于打开 Chrome Web Store 的 Chrome 可执行文件。
/// 优先用正式版 Google Chrome（/usr/bin/google-chrome），不用测试版/Playwright 的 chrome。
fn chrome_binary() -> Option<String> {
    let candidates = [
        "/usr/bin/google-chrome".to_string(),
        "/usr/bin/google-chrome-stable".to_string(),
        "/opt/google/chrome/chrome".to_string(),
    ];
    candidates
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
}

/// Chrome 走代理：读 MUSE_PROXY，缺省用 config 里的 DEFAULT_PROXY。
/// Muse 用 env -i 启动，没有继承 http_proxy 等变量，必须显式传 --proxy-server。
/// 7897 是 Clash mixed 端口；Chrome 走 socks5 会有证书/握手问题，改用 http 协议。
fn chrome_proxy() -> Option<String> {
    let proxy = std::env::var("MUSE_PROXY")
        .unwrap_or_else(|_| crate::config::DEFAULT_PROXY.to_string());
    if proxy.is_empty() {
        return None;
    }
    // socks5://host:port -> http://host:port（mixed 端口同时支持 http）
    let converted = if let Some(rest) = proxy.strip_prefix("socks5h://") {
        format!("http://{rest}")
    } else if let Some(rest) = proxy.strip_prefix("socks5://") {
        format!("http://{rest}")
    } else {
        proxy.clone()
    };
    Some(converted)
}

/// 用系统默认浏览器打开外链（不经过 WebKit）。
pub fn open_external(url: &Url) {
    let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":1".into());

    if needs_chrome(url) {
        // 只交给 Chrome，绝不回退到 xdg-open（=Firefox），避免重现 profile 锁冲突弹窗。
        if let Some(chrome) = chrome_binary() {
            let mut cmd = std::process::Command::new(&chrome);
            cmd.arg("--no-first-run")
                .arg("--no-default-browser-check")
                // 界面设为中文（Chrome for Testing 自带 zh-CN 语言包）。
                .arg("--lang=zh-CN")
                // 代理做 MITM，Chrome 不信任证书会报 net_error -101，需忽略证书校验。
                .arg("--ignore-certificate-errors");
            // 用默认 Chrome profile（~/.config/google-chrome），里面有 Muse 扩展。
            // 不再用独立 user-data-dir，这样默认的「Muse from Meta」扩展能随 Chrome 一起启动。
            if let Some(proxy) = chrome_proxy() {
                cmd.arg(format!("--proxy-server={proxy}"));
                // 本地 127.0.0.1 不经过代理（否则 3088 等本地页面打不开）。
                cmd.arg("--proxy-bypass-list=<-loopback>");
            }
            match cmd.arg(url.as_str())
                .env("DISPLAY", &display)
                .spawn()
            {
                Ok(mut child) => {
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                }
                Err(e) => eprintln!("用 Chrome 打开『{}』失败: {e}", url.as_str()),
            }
        } else {
            eprintln!("未找到 Chrome，无法打开 Chrome Web Store 链接『{}』", url.as_str());
        }
        return;
    }

    // 其余外链交给系统默认浏览器。
    if let Ok(mut child) = std::process::Command::new("xdg-open")
        .arg(url.as_str())
        .env("DISPLAY", display)
        .spawn()
    {
        // 回收子进程，避免长期运行后僵尸进程堆积
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// 导航决策：站内放行；外链则交给系统浏览器并拒绝。
pub fn allow_navigation(url: &Url) -> bool {
    if is_internal(url) {
        true
    } else {
        open_external(url);
        false
    }
}

/// 新窗口决策：一律拒绝新建 WebView；若是外链则交给系统浏览器。
/// 返回 `true` 表示这是需要外部打开的外链。
pub fn handle_new_window_url(url: &Url) -> bool {
    let external = !is_internal(url);
    if external {
        open_external(url);
    }
    external
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn internal_and_external_hosts() {
        for u in [
            "https://muse.ai/",
            "https://sub.muse.ai/feed",
            "https://htmlpreview.s.metaaiusercontent.com/x",
        ] {
            assert!(is_internal(&Url::parse(u).unwrap()), "{u}");
        }
        for u in [
            "https://js.stripe.com/v3/controller.html",
            "https://notmuse.ai.evil.example/",
            "https://muse.ai.evil.com/",
        ] {
            assert!(!is_internal(&Url::parse(u).unwrap()), "{u}");
        }
    }

    #[test]
    fn chrome_store_links_are_detected() {
        for u in [
            "https://chromewebstore.google.com/detail/muse-from-meta/jnakhhjmpmoohbjgfccbccfoifnmbdjd",
            "https://chrome.google.com/webstore/detail/abc",
        ] {
            assert!(needs_chrome(&Url::parse(u).unwrap()), "{u}");
        }
        for u in [
            "https://muse.ai/",
            "https://chromewebstore.google.com.evil.example/x",
        ] {
            assert!(!needs_chrome(&Url::parse(u).unwrap()), "{u}");
        }
    }
}
