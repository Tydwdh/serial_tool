//! 网络层：代理判定、HTTP 客户端缓存与下载域白名单。
//!
//! 输入：`NetworkSettings` 与目标 URL。
//! 输出：复用的 `reqwest::Client` 与 `NetworkResponse`，附带本次实际网络路径诊断。
//! 不变量：回环/字面 IP 目标必须真直连（连 reqwest 自己的环境代理探测一起关掉）；
//! 下载与重定向目标都必须属于 [`DOWNLOAD_HOST_WHITELIST`]。

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const UPDATE_USER_AGENT: &str = "HardwareWorkbench-Updater";
const UPDATE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const UPDATE_REQUEST_TIMEOUT: Duration = Duration::from_secs(180);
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
    ///
    /// 拆开是为了能单测 —— edition 2024 下 `std::env::set_var` 是 `unsafe`，
    /// 而测试默认并行跑，用例无法可靠地把 `HTTP_PROXY` 摆成想要的样子。
    fn route_for_url_with_env_proxy(&self, url: &str, env_proxy: Option<String>) -> ProxyRoute {
        // 用户在设置里手填的代理是显式决定，任何目标都照走。
        if let Some(proxy_url) = &self.proxy_url {
            return ProxyRoute {
                proxy_url: Some(proxy_url.clone()),
                force_direct: false,
            };
        }
        // 回环 / 字面 IP 目标交给环境代理基本只会失败：代理进程不一定转发 loopback，
        // 而这里一旦显式装上 `Proxy::all`，reqwest 连 `NO_PROXY` 都不再看，
        // 设了例外也救不回来。所以这类目标必须真直连（见 `update_http_client`）。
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
    /// `true` 表示目标是回环/字面 IP：连 reqwest 自己的环境/系统代理探测一起关掉。
    force_direct: bool,
}

/// 目标是不是「该直连」的地址：`localhost`、回环地址或字面 IP。
///
/// 这两类都不属于"要翻墙/要出网"的范畴，环境代理（`HTTP_PROXY` 等）是为公网域名
/// 设的，套到它们身上只会把请求送到一个不认识目标的代理进程里。
/// URL 解析失败时返回 `false`：判定不吞掉任何真实请求的代理行为，
/// 报错的活儿留给各调用点（`validate_download_url` 等）。
fn is_direct_route_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    // IPv6 在 URL 里带方括号，`parse::<IpAddr>()` 只认裸地址。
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
    /// 目标为回环/字面 IP：必须直连，见 `NetworkSettings::route_for_url`。
    force_direct: bool,
}

static HTTP_CLIENTS: OnceLock<Mutex<std::collections::HashMap<ClientKey, reqwest::Client>>> =
    OnceLock::new();

fn update_http_client(key: &ClientKey) -> Result<reqwest::Client, String> {
    // 安全：自定义重定向策略——每次跳转前重新校验目标 host 在下载白名单内。
    // 默认 Policy 会无差别跟随最多 10 次重定向，可被「初始 URL 过白名单 + 302 跳到攻击者域」绕过。
    // 此处放行 GitHub raw→objects.githubusercontent.com 这类正常跳转，拒绝跳到白名单外域。
    let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
        let host = attempt.url().host_str().unwrap_or("");
        if is_allowed_download_host(host) {
            attempt.follow()
        } else {
            log::warn!("updater: 拒绝重定向到非白名单域 {host}");
            attempt.stop()
        }
    });

    let mut builder = reqwest::Client::builder()
        .user_agent(UPDATE_USER_AGENT)
        .connect_timeout(UPDATE_CONNECT_TIMEOUT)
        .timeout(UPDATE_REQUEST_TIMEOUT)
        .redirect(redirect_policy);

    builder = match key.tls {
        TlsBackend::Native => builder.use_native_tls(),
        TlsBackend::Rustls => builder.use_rustls_tls(),
    };

    if key.force_direct {
        // 光是"不传代理"还不够：`proxy_url = None` 时 reqwest 会自己再挂一个
        // 环境/系统代理探测器，而它只认 `NO_PROXY`。`no_proxy()` 同时清空代理列表
        // 并关掉那个自动探测，是保证真的直连本地端口的唯一写法。
        builder = builder.no_proxy();
    } else if let Some(proxy_url) = &key.proxy_url {
        log::info!("updater: 使用代理 {}", redact_proxy_url(proxy_url));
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
    let client = update_http_client(&key)?;
    clients.insert(key, client.clone());
    Ok(client)
}

/// 下载允许的 host 白名单：下载与每次重定向都必须命中。
///
/// 防止被篡改的远端 update.json 把下载指向攻击者控制的域（即使 zip 的 SHA256
/// 与 manifest 一致，manifest 本身也来自同一被篡改的 update.json，无法提供保护）。
/// 这是最廉价的一层劫持面拦截；真正的端到端保护需要二进制签名校验。
const DOWNLOAD_HOST_WHITELIST: &[&str] = &[
    "raw.githubusercontent.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com", // GitHub Release 资产当前跳转域
    "github-releases.githubusercontent.com", // GitHub Release 历史资产域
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
///
/// 代理是**逐 URL** 决定的：回环/字面 IP 目标直连，不吃环境代理
/// （`NetworkSettings::route_for_url`）。
/// 不强制 IPv4，保留系统 DNS 的正常地址选择与回退能力。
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

pub(crate) fn describe_reqwest_error(error: &dyn std::error::Error) -> String {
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

    // ── 代理的逐 URL 判定 ──
    //
    // 反向自检（必须能失败，改完请还原）：把 `route_for_url_with_env_proxy` 里
    // `if is_direct_route_url(url) { ... }` 那一段删掉（= 回环目标重新吃环境代理）
    // → `env_proxy_never_applies_to_loopback_or_literal_ip_targets` 变红。
    //
    // 环境代理的探测结果一律用参数注入：edition 2024 下 `std::env::set_var` 是
    // unsafe，测试又并行跑，改进程环境既不安全也不可靠。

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
            assert_eq!(
                route.proxy_url, None,
                "{url} 不该吃到环境代理 {env_proxy}（那会让本地请求被代理吞掉）"
            );
        }

        // 真实域名：保持原有语义，环境代理照旧生效。
        for url in [
            "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/update.json",
            "https://github.com/Tydwdh/serial_tool/releases/download/v1.3.0/a.zip",
        ] {
            let route = direct.route_for_url_with_env_proxy(url, Some(env_proxy.clone()));
            assert!(!route.force_direct, "{url} 是公网域名，不该被改成强制直连");
            assert_eq!(
                route.proxy_url.as_deref(),
                Some(env_proxy.as_str()),
                "{url} 应继续走环境代理"
            );
        }

        // 没有环境代理时，回环目标依然是强制直连（reqwest 自己的探测器也要被关掉）。
        let route = direct.route_for_url_with_env_proxy("http://127.0.0.1:9/x", None);
        assert!(route.force_direct);
        assert_eq!(route.proxy_url, None);

        // 诊断标签不得对着直连请求谎报"环境代理"。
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
        // 用户在设置里手填的代理是显式决定，新判定不吞掉它（哪怕目标是本机端口）。
        let settings = NetworkSettings::with_proxy(Some("172.18.88.90:3128".to_owned()));
        let route = settings.route_for_url_with_env_proxy("http://127.0.0.1:9/x", None);
        assert_eq!(route.proxy_url.as_deref(), Some("http://172.18.88.90:3128"));
        assert!(!route.force_direct);
    }

    #[test]
    fn unparsable_url_keeps_the_env_proxy_route() {
        // 判定失败时保持原行为：不去改这条请求的代理路径，报错交给各调用点。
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

    // ── #2: 下载 URL 域白名单 + https 强制 ──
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
