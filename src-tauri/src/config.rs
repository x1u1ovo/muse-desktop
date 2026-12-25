//! 应用配置：从环境变量读取代理与起始 URL。

/// 默认代理 URL。
pub(crate) const DEFAULT_PROXY: &str = "socks5://127.0.0.1:7897";
/// 默认起始 URL。
pub(crate) const DEFAULT_URL: &str = "https://muse.ai/";

/// 运行时配置。
#[derive(Debug, Clone)]
pub struct Config {
    /// 显式注入 WebView 的代理 URL（空字符串表示不设置）。
    pub proxy: String,
    /// 启动时加载的 URL。
    pub start_url: String,
}

impl Config {
    /// 从环境变量读取配置，带默认值。
    ///
    /// - `MUSE_PROXY` 默认 `socks5://127.0.0.1:7897`
    /// - `MUSE_URL`   默认 `https://muse.ai/`
    pub fn from_env() -> Self {
        Self {
            proxy: std::env::var("MUSE_PROXY").unwrap_or_else(|_| DEFAULT_PROXY.to_string()),
            start_url: std::env::var("MUSE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_urls() {
        assert!(url::Url::parse(DEFAULT_PROXY).is_ok());
        assert!(url::Url::parse(DEFAULT_URL).is_ok());
    }
}
