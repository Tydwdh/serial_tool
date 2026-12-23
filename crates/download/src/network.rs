//! 网络层：代理判定、HTTP 客户端缓存与下载域白名单。
//!
//! 输入：`NetworkSettings` 与目标 URL。
//! 输出：复用的 `reqwest::Client` 与 `NetworkResponse`，附带本次实际网络路径诊断。
//! 不变量：回环/字面 IP 目标必须真直连（连 reqwest 自己的环境代理探测一起关掉）；
//! 下载与重定向目标都必须属于 `DOWNLOAD_HOST_WHITELIST` 或 `.githubusercontent.com`。

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const DOWNLOAD_USER_AGENT: &str = "HardwareWorkbench-Updater";
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_REQUEST_TIMEOUT: Duration = Duration::from_secs(180);
const NETWORK_RETRY_COUNT: u8 = 2;
const NETWORK_RETRY_DELAY: Duration = Duration::from_millis(350);

/// 网络设置。`proxy_url` 非空时强制使用该代理；为空时使用环境与系统代理探测，
/// 但回环/字面 IP 目标一律直连（见 `NetworkSettings::route_for_url`）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkSettings {
    pub proxy_url: Option<String>,
}

impl NetworkSettings {
    pub fn with_proxy(proxy_url: Option<String>) -> Self {
        Self {
            proxy_url: proxy_url
                .filter(|value| !value.trim().is_empty())
                .map(normalize_proxy_url),
        }
    }

    /// 该 URL 实际走哪条网络路径。
    fn route_for_url(&self, url: &str) -> ProxyRoute {
        self.route_for_url_with_env_proxy(url, explicit_proxy_url())
    }

    /// [`NetworkSettings::route_for_url`] 的纯函数部分：环境代理的探测结果由参数注入。
    fn route_for_url_with_env_proxy(&self, url: &str, env_proxy: Option<String>) -> ProxyRoute {
        if let Some(proxy_url) = &self.proxy_url {
            return ProxyRoute {
                proxy_url: Some(proxy_url.clone()),
                force_direct: false,
            };
        }
        // 回环 / 字面 IP 目标交给环境代理通常会被吞掉或失败，且一旦挂上 `Proxy::all`
        // reqwest 便不再检查 `NO_PROXY`，因此必须在路由判定阶段强制直连。
        if is_direct_route_url(url) {
            return ProxyRoute {
                proxy_url: None,
                force_direct: true,
            };
        }
        ProxyRoute {
            proxy_url: env_proxy,
            force_direct: false,
        }
    }

    fn route_label(&self, route: &ProxyRoute) -> &'static str {
        if self.proxy_url.is_some() {
            "自定义代理"
        } else if route.force_direct {
            "直连"
        } else if route.proxy_url.is_some() {
            "环境代理"
        } else {
            "系统代理或直连"
        }
    }
}

/// 一次请求的代理决策：用哪个代理，以及是否必须直连。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProxyRoute {
    proxy_url: Option<String>,
    force_direct: bool,
}

fn is_direct_route_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok()
}

/// 一次成功请求使用的网络路径，用于 UI 状态与日志诊断。
#[derive(Clone, Debug)]
pub struct NetworkDiagnostics {
    route: &'static str,
    tls: &'static str,
    http: &'static str,
    attempts: u8,
}

impl NetworkDiagnostics {
    pub fn summary(&self) -> String {
        format!(
            "{} · {} · {} · 第 {} 次尝试",
            self.route, self.tls, self.http, self.attempts
        )
    }
}

pub struct NetworkResponse {
    pub response: reqwest::Response,
    pub diagnostics: NetworkDiagnostics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TlsBackend {
    Native,
    Rustls,
}

impl TlsBackend {
    fn label(self) -> &'static str {
        match self {
            Self::Native => "Windows TLS",
            Self::Rustls => "Rustls TLS",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ClientKey {
    proxy_url: Option<String>,
    tls: TlsBackend,
    force_direct: bool,
}

static HTTP_CLIENTS: OnceLock<Mutex<std::collections::HashMap<ClientKey, reqwest::Client>>> =
    OnceLock::new();

fn build_http_client(key: &ClientKey) -> Result<reqwest::Client, String> {
    let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
        let host = attempt.url().host_str().unwrap_or("");
        if is_allowed_download_host(host) {
            attempt.follow()
        } else {
            log::warn!("download: 拒绝重定向到非白名单域 {host}");
            attempt.stop()
        }
    });

    let mut builder = reqwest::Client::builder()
        .user_agent(DOWNLOAD_USER_AGENT)
        .connect_timeout(DOWNLOAD_CONNECT_TIMEOUT)
        .timeout(DOWNLOAD_REQUEST_TIMEOUT)
        .redirect(redirect_policy);

    builder = match key.tls {
        TlsBackend::Native => builder.use_native_tls(),
        TlsBackend::Rustls => builder.use_rustls_tls(),
    };

    if key.force_direct {
        builder = builder.no_proxy();
    } else if let Some(proxy_url) = &key.proxy_url {
        log::info!("download: 使用代理 {}", redact_proxy_url(proxy_url));
        let proxy = reqwest::Proxy::all(proxy_url)
            .map_err(|e| format!("解析代理地址失败：{}", describe_reqwest_error(&e)))?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|e| format!("构建 HTTP 客户端失败：{}", describe_reqwest_error(&e)))
}

fn shared_http_client(key: ClientKey) -> Result<reqwest::Client, String> {
    let clients = HTTP_CLIENTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut clients = clients
        .lock()
        .map_err(|_| "HTTP 客户端缓存锁已损坏".to_owned())?;
    if let Some(client) = clients.get(&key) {
        return Ok(client.clone());
    }
    let client = build_http_client(&key)?;
    clients.insert(key, client.clone());
    Ok(client)
}

/// 下载允许的 host 白名单：下载与每次重定向都必须命中。
const DOWNLOAD_HOST_WHITELIST: &[&str] = &[
    "raw.githubusercontent.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// 判断 host 是否在下载白名单内（供 redirect Policy 与 validate_download_url 共用）。
fn is_allowed_download_host(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    DOWNLOAD_HOST_WHITELIST.contains(&host) || host.ends_with(".githubusercontent.com")
}

/// 校验下载 URL：必须 https 且 host 在白名单内。
pub fn validate_download_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|_| format!("下载 URL 格式无效：{url}"))?;
    if parsed.scheme() != "https" {
        return Err(format!(
            "下载 URL 必须为 https，实际为 {}：{url}",
            parsed.scheme()
        ));
    }
    let host = parsed.host_str().unwrap_or("");
    if !is_allowed_download_host(host) {
        return Err(format!(
            "下载 URL 的域名 {host} 不在允许列表内，疑似被篡改的更新源"
        ));
    }
    Ok(())
}

/// 按 `settings` 与目标 URL 决定的代理路径，用 native TLS 与 Rustls TLS 依次尝试请求。
pub async fn send_update_get_with_network_settings(
    url: &str,
    settings: &NetworkSettings,
) -> Result<NetworkResponse, String> {
    let route = settings.route_for_url(url);
    let mut failures = Vec::new();

    for tls in [TlsBackend::Native, TlsBackend::Rustls] {
        let client = shared_http_client(ClientKey {
            proxy_url: route.proxy_url.clone(),
            tls,
            force_direct: route.force_direct,
        })?;
        for attempt in 1..=NETWORK_RETRY_COUNT {
            match client.get(url).send().await {
                Ok(response) => {
                    let http = match response.version() {
                        reqwest::Version::HTTP_2 => "HTTP/2",
                        reqwest::Version::HTTP_3 => "HTTP/3",
                        _ => "HTTP/1.1",
                    };
                    return Ok(NetworkResponse {
                        response,
                        diagnostics: NetworkDiagnostics {
                            route: settings.route_label(&route),
                            tls: tls.label(),
                            http,
                            attempts: attempt,
                        },
                    });
                }
                Err(error) => {
                    let retryable = error.is_connect() || error.is_timeout();
                    failures.push(format!(
                        "{} 第 {} 次：{}",
                        tls.label(),
                        attempt,
                        describe_reqwest_error(&error)
                    ));
                    if retryable && attempt < NETWORK_RETRY_COUNT {
                        tokio::time::sleep(NETWORK_RETRY_DELAY * u32::from(attempt)).await;
                    } else {
                        break;
                    }
                }
            }
        }
    }

    Err(format!(
        "网络请求失败（{}）：{}",
        settings.route_label(&route),
        failures.join("；")
    ))
}

pub fn describe_reqwest_error(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(err) = source {
        message.push_str("；原因：");
        message.push_str(&err.to_string());
        source = err.source();
    }
    message
}

fn explicit_proxy_url() -> Option<String> {
    [
        "HW_UPDATER_PROXY",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ]
    .into_iter()
    .filter_map(|name| std::env::var(name).ok())
    .map(|value| value.trim().to_owned())
    .find(|value| !value.is_empty())
    .map(normalize_proxy_url)
}

fn normalize_proxy_url(proxy: String) -> String {
    if proxy.contains("://") {
        proxy
    } else {
        format!("http://{proxy}")
    }
}

fn redact_proxy_url(proxy: &str) -> String {
    let Some((scheme, rest)) = proxy.split_once("://") else {
        return proxy.to_owned();
    };
    let Some(at) = rest.rfind('@') else {
        return proxy.to_owned();
    };
    format!("{scheme}://***@{}", &rest[at + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_proxy_url_adds_http_scheme() {
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7890".to_owned()),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            normalize_proxy_url("socks5://127.0.0.1:7890".to_owned()),
            "socks5://127.0.0.1:7890"
        );
    }

    #[test]
    fn redact_proxy_url_hides_credentials() {
        assert_eq!(
            redact_proxy_url("http://user:pass@127.0.0.1:7890"),
            "http://***@127.0.0.1:7890"
        );
        assert_eq!(
            redact_proxy_url("http://127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
    }

    #[test]
    fn network_settings_normalizes_custom_proxy() {
        assert_eq!(
            NetworkSettings::with_proxy(Some("172.18.88.90:3128".to_owned()))
                .proxy_url
                .as_deref(),
            Some("http://172.18.88.90:3128")
        );
    }

    #[test]
    fn env_proxy_never_applies_to_loopback_or_literal_ip_targets() {
        let env_proxy = "http://proxy.invalid:7890".to_owned();
        let direct = NetworkSettings::default();

        for url in [
            "http://127.0.0.1:4567/payload.zip",
            "http://localhost:4567/payload.zip",
            "http://LOCALHOST:4567/payload.zip",
            "http://[::1]:4567/payload.zip",
            "https://192.168.1.10/api",
            "http://172.18.88.90:3128/probe",
        ] {
            let route = direct.route_for_url_with_env_proxy(url, Some(env_proxy.clone()));
            assert!(
                route.force_direct,
                "{url} 是回环/字面 IP 目标，必须走强制直连"
            );
            assert_eq!(route.proxy_url, None);
        }

        for url in [
            "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/update.json",
            "https://github.com/Tydwdh/serial_tool/releases/download/v1.3.0/a.zip",
        ] {
            let route = direct.route_for_url_with_env_proxy(url, Some(env_proxy.clone()));
            assert!(!route.force_direct);
            assert_eq!(route.proxy_url.as_deref(), Some(env_proxy.as_str()));
        }

        let route = direct.route_for_url_with_env_proxy("http://127.0.0.1:9/x", None);
        assert!(route.force_direct);
        assert_eq!(direct.route_label(&route), "直连");
        let public = direct
            .route_for_url_with_env_proxy("https://github.com/x/y.zip", Some(env_proxy.clone()));
        assert_eq!(direct.route_label(&public), "环境代理");
        assert_eq!(
            direct.route_label(
                &direct.route_for_url_with_env_proxy("https://github.com/x/y.zip", None)
            ),
            "系统代理或直连"
        );
        let custom = NetworkSettings::with_proxy(Some("10.0.0.1:3128".to_owned()));
        assert_eq!(
            custom.route_label(&custom.route_for_url_with_env_proxy("http://127.0.0.1:9/x", None)),
            "自定义代理"
        );
    }

    #[test]
    fn explicit_proxy_setting_still_applies_to_loopback_targets() {
        let settings = NetworkSettings::with_proxy(Some("172.18.88.90:3128".to_owned()));
        let route = settings.route_for_url_with_env_proxy("http://127.0.0.1:9/x", None);
        assert_eq!(route.proxy_url.as_deref(), Some("http://172.18.88.90:3128"));
        assert!(!route.force_direct);
    }

    #[test]
    fn unparsable_url_keeps_the_env_proxy_route() {
        let route = NetworkSettings::default()
            .route_for_url_with_env_proxy("not a url", Some("http://p:1".to_owned()));
        assert!(!route.force_direct);
        assert_eq!(route.proxy_url.as_deref(), Some("http://p:1"));
        assert!(!is_direct_route_url(""));
        assert!(!is_direct_route_url(
            "https://raw.githubusercontent.com/a/b"
        ));
        assert!(is_direct_route_url("http://127.0.0.1:1/"));
    }

    #[test]
    fn validate_download_url_accepts_github_https() {
        assert!(
            validate_download_url(
                "https://github.com/Tydwdh/serial_tool/releases/download/v0.4.2/app.zip"
            )
            .is_ok()
        );
        assert!(validate_download_url("https://objects.githubusercontent.com/abc/pkg.zip").is_ok());
        assert!(validate_download_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r"
        )
        .is_ok());
        assert!(
            validate_download_url(
                "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/update.json"
            )
            .is_ok()
        );
    }

    #[test]
    fn validate_download_url_rejects_http() {
        let err = validate_download_url("http://github.com/x.zip").unwrap_err();
        assert!(err.contains("https"), "got: {err}");
    }

    #[test]
    fn validate_download_url_rejects_off_domain() {
        assert!(validate_download_url("https://evil.example.com/x.zip").is_err());
        assert!(validate_download_url("https://github.com.evil.com/x.zip").is_err());
        assert!(validate_download_url("https://evilgithubusercontent.com/x.zip").is_err());
        assert!(validate_download_url("https://githubusercontent.com.evil.com/x.zip").is_err());
    }

    #[test]
    fn validate_download_url_rejects_malformed() {
        assert!(validate_download_url("not a url").is_err());
        assert!(validate_download_url("").is_err());
    }
}
