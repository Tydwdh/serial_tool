//! 插件市场客户端：拉取 registry.json、下载并安装插件。
//!
//! 复用 `tool-download` 的安全/下载/解压/验签能力（域白名单 + https + SHA256 + 扩展名黑名单），
//! 不再反向依赖 `tool-updater`。
//!
//! 安装目标：`install_dir/<plugin_id>/`（跟随 exe，卸载干净）。
//! 不持久化"已安装列表"——由 PluginManager::discover_roots 扫描决定。

use std::path::{Path, PathBuf};
pub use tool_download::{NetworkDiagnostics, NetworkSettings};

/// 默认市场 registry URL。
pub const DEFAULT_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/registry.json";

// ── 数据模型（对应 registry.json schema） ──

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Registry {
    pub version: u32,
    pub updated: String,
    pub plugins: Vec<RegistryPlugin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

impl Registry {
    /// 规范签名载荷：不含 `signature` 字段本身的紧凑 JSON。
    pub fn signing_payload(&self) -> Result<Vec<u8>, String> {
        #[derive(serde::Serialize)]
        struct UnsignedRegistry<'a> {
            version: u32,
            updated: &'a str,
            plugins: &'a [RegistryPlugin],
        }
        serde_json::to_vec(&UnsignedRegistry {
            version: self.version,
            updated: &self.updated,
            plugins: &self.plugins,
        })
        .map_err(|error| format!("序列化市场签名载荷失败：{error}"))
    }
}

/// 一次市场索引刷新结果，含实际成功的网络路径。
pub struct RegistryFetch {
    pub registry: Registry,
    pub network_diagnostics: NetworkDiagnostics,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct RegistryPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    /// 图标 URL（当前 registry 固定为 null，保留字段以兼容）。
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub download_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub published: Option<String>,
}

// ── 拉取 registry ──

/// 拉取并解析 registry.json。
///
/// 复用 updater 的多路径 HTTP 客户端（系统/自定义代理、TLS 回退、HTTP/2）。
/// 必须在 tokio runtime 上下文中调用。
pub async fn fetch_registry(url: &str, network: &NetworkSettings) -> Result<RegistryFetch, String> {
    // 安全：registry 源 URL 同样要走域白名单 + https 校验（纵深防御，与 download_url 一致）。
    tool_download::validate_download_url(url)?;

    let network_response = tool_download::send_update_get_with_network_settings(url, network)
        .await
        .map_err(|e| format!("拉取市场索引失败：{e}"))?;
    let resp = network_response.response;
    if !resp.status().is_success() {
        return Err(format!("拉取市场索引返回状态码 {}", resp.status()));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("读取市场索引失败：{e}"))?;
    let registry: Registry =
        serde_json::from_str(&text).map_err(|e| format!("解析市场索引失败：{e}"))?;
    let signing_payload = registry.signing_payload()?;
    tool_download::verify_optional_manifest_signature(
        option_env!("HARDWARE_WORKBENCH_MARKETPLACE_PUBLIC_KEY"),
        &signing_payload,
        registry.signature.as_deref(),
        "registry.json",
    )?;
    Ok(RegistryFetch {
        registry,
        network_diagnostics: network_response.diagnostics,
    })
}

/// 校验插件 id 是否可作为安全的文件系统路径片段。
///
/// id 直接拼进 `install_dir/<id>/` 等路径，必须禁止路径穿越（`/`、`\`、`..`、
/// 绝对路径前缀、以 `.` 开头等）。合法 id 形如 `gcode-sender`。
pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("插件 id 不能为空".to_owned());
    }
    if id.starts_with('.') {
        return Err(format!("插件 id 不能以点开头：{id}"));
    }
    // 禁止任何路径分隔符与父目录引用。
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(format!("插件 id 含非法路径字符：{id}"));
    }
    // 禁止 Windows 驱动器/UNC 前缀（如 C:、\\host）。
    if id.len() >= 2 && id.as_bytes()[1] == b':' {
        return Err(format!("插件 id 形似驱动器路径：{id}"));
    }
    // 仅允许字母、数字、点、连字符、下划线（与常见插件 id 规范一致）。
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(format!("插件 id 含非法字符（仅允许字母数字 . - _）：{id}"));
    }
    Ok(())
}

// ── 安装 ──

struct TempGuard {
    paths: Vec<PathBuf>,
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        for path in &self.paths {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// 安装一个市场插件到 `install_dir/<id>/`。
///
/// 流程：id 校验 → URL 校验 → 下载到临时 zip → SHA256 校验 → 解压到临时目录
///      → 定位 `<id>/` 顶层目录 → 原子替换 `install_dir/<id>/`（旧版本改名留待清理）→ 清理临时文件。
///
/// `on_progress(downloaded, total)` 用于进度反馈（total=0 表示未知长度）。
/// 若 `install_dir/<id>/` 已存在（重装/升级），将旧目录同卷 rename 到
/// `<id>.old.<pid>/` 而非直接删除——避免 Windows 下文件被占用导致删除失败
/// （同卷 rename 仅需目录本身可写，不要求逐个文件未被打开）。
pub async fn install_plugin(
    entry: &RegistryPlugin,
    install_dir: &Path,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
) -> Result<(), String> {
    // 防止恶意 registry 用 `../` 之类 id 写到 install_dir 之外。
    validate_plugin_id(&entry.id)?;

    // 与 download_url 同一条安全路径：域白名单 + https。
    tool_download::validate_download_url(&entry.download_url)?;

    std::fs::create_dir_all(install_dir).map_err(|e| format!("创建插件目录失败：{e}"))?;

    // 复用通用下载：含原子 rename + 流式 SHA256，返回实际摘要。
    let tmp_zip = install_dir.join(format!("{}.download.zip", entry.id));
    let actual_sha = tool_download::download_to_file_with_network_settings(
        &entry.download_url,
        &tmp_zip,
        network,
        on_progress,
    )
    .await?;

    if !actual_sha.eq_ignore_ascii_case(&entry.sha256) {
        let _ = std::fs::remove_file(&tmp_zip);
        return Err(format!(
            "插件 {} 校验失败：SHA256 不匹配（期望 {}，实际 {}）",
            entry.id, entry.sha256, actual_sha
        ));
    }

    let extract_dir = install_dir.join(format!("{}.extract_tmp", entry.id));
    if extract_dir.exists() {
        // 进程被强杀时下面的 TempGuard 不会跑，可能残留上次解压内容；不清空会把新旧文件混在一起。
        std::fs::remove_dir_all(&extract_dir).map_err(|e| format!("清理旧解压目录失败：{e}"))?;
    }
    std::fs::create_dir_all(&extract_dir).map_err(|e| format!("创建解压目录失败：{e}"))?;

    // RAII：无论后续成败都清理临时解压目录与下载 zip。
    let _guard = TempGuard {
        paths: vec![tmp_zip.clone(), extract_dir.clone()],
    };

    // 安全：解压时拒绝危险可执行扩展名（纵深防御）。
    tool_download::extract_zip_filtered(&tmp_zip, &extract_dir)?;

    let plugin_root = find_plugin_root_in_extracted(&extract_dir, &entry.id).ok_or_else(|| {
        format!(
            "插件包结构异常：解压后未找到顶层目录 {}/（含 plugin.json）",
            entry.id
        )
    })?;

    // registry 校验的是 entry.id；包内 manifest 可以声明另一个 id（例如 `..`），
    // 而安装/卸载都以 manifest.id 为记录键。两者必须一致，否则拒绝安装。
    verify_manifest_id(&plugin_root, &entry.id)?;

    // 原子替换 install_dir/<id>/：若旧版本存在，先同卷 rename 到 <id>.old.<pid>/（不删，避免文件锁失败），
    // 再把新版本 rename 到位。旧目录留待下次启动清理（retire_old_plugin_dirs）。
    let dest = replace_plugin_dir(install_dir, entry, &plugin_root)?;
    log::info!(
        "marketplace: 插件 {} v{} 已安装到 {}",
        entry.id,
        entry.version,
        dest.display()
    );
    Ok(())
}

fn verify_manifest_id(plugin_root: &Path, entry_id: &str) -> Result<(), String> {
    let manifest_path = plugin_root.join("plugin.json");
    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .map_err(|error| format!("读取插件清单失败：{error}"))?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw)
        .map_err(|error| format!("解析插件清单失败：{error}"))?;
    let manifest_id = manifest
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "插件清单缺少 id".to_owned())?;
    if manifest_id != entry_id {
        return Err(format!(
            "插件包 id 不一致：registry 为 '{entry_id}'，plugin.json 为 '{manifest_id}'"
        ));
    }
    Ok(())
}

fn replace_plugin_dir(
    install_dir: &Path,
    entry: &RegistryPlugin,
    plugin_root: &Path,
) -> Result<PathBuf, String> {
    let dest = install_dir.join(&entry.id);
    let retired = if dest.exists() {
        let old_dir = install_dir.join(format!("{}.old.{}", entry.id, std::process::id()));
        // 若上次残留同名 .old 目录，先尝试清理（失败则换名）。
        let old_dir = ensure_unique_dir(&old_dir);
        std::fs::rename(&dest, &old_dir).map_err(|e| {
            format!(
                "暂存旧版本插件 {} 失败（{} → {}）：{e}。请先在「已安装」tab 禁用该插件后重试",
                entry.id,
                dest.display(),
                old_dir.display()
            )
        })?;
        Some(old_dir)
    } else {
        None
    };
    // 移动而非复制：插件包通常不大，且避免重复 IO。
    if let Err(e) = std::fs::rename(plugin_root, &dest) {
        // 新版本就位失败：若已暂存旧版本，回滚——把旧目录 rename 回 dest。
        if let Some(old_dir) = retired.as_ref() {
            let _ = std::fs::rename(old_dir, &dest);
        }
        return Err(format!(
            "安装插件 {} 失败（{} → {}）：{e}",
            entry.id,
            plugin_root.display(),
            dest.display()
        ));
    }
    // 新版本就位成功：尽力清理暂存的旧版本（失败也无伤大雅，下次启动会清）。
    if let Some(old_dir) = retired {
        let _ = std::fs::remove_dir_all(&old_dir);
    }
    Ok(dest)
}

/// 若目录已存在，追加数字后缀直到不冲突（用于 `.old` 暂存目录命名）。
///
/// `pub` 是给 `crates/app` 的卸载回退路径用的：那里此前养着一份**逐字节相同**的私有副本，
/// 理由写在它自己的注释里 —— "避免跨 crate 暴露"。这个理由在本仓不成立：workspace 是
/// `publish = false`，工作区外没有任何 Rust 消费者（`plugins/` 全是 Lua），而 `crates/app`
/// 本来就依赖本 crate，所以这里的 `pub` 只意味着"工作区内可链接"，正是想要的共享。
/// 两份副本会在同一个地方出错：后缀用尽时返回**仍冲突**的原路径，改一份忘一份就会去覆盖
/// 一个已经存在的目录。
pub fn ensure_unique_dir(base: &Path) -> PathBuf {
    if !base.exists() {
        return base.to_path_buf();
    }
    let parent = base.parent().unwrap_or_else(|| Path::new(""));
    let stem = base.file_name().and_then(|n| n.to_str()).unwrap_or("old");
    for i in 1..1000 {
        let candidate = parent.join(format!("{stem}.{i}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base.to_path_buf()
}

/// 清理安装目录下残留的 `<id>.old.<pid>/` 暂存目录。
///
/// 在应用启动时调用：上次安装若在「新版本就位后、旧目录删除前」退出，会留下 .old 目录。
/// 仅清理形如 `<前缀>.old.<纯数字>` 的目录，避免误删用户手动放置的合法插件目录。
pub fn retire_old_plugin_dirs(install_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(install_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // 形如 <id>.old.<pid>：split 出 `.old.` 后必须是非空纯数字后缀。
        let Some(suffix) = name.split(".old.").nth(1) else {
            continue;
        };
        if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
            // 尽力清理；失败则保留（不影响功能，仅占少量磁盘）。
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// 在解压目录中查找 `<id>/` 顶层目录（须含 `plugin.json`）。
///
/// 支持两种布局：
/// - 直接：`<extract_dir>/<id>/plugin.json`
/// - 单层包裹：`<extract_dir>/<任意目录>/<id>/plugin.json`（发布脚本不应产生，但容错）
pub fn find_plugin_root_in_extracted(extract_dir: &Path, plugin_id: &str) -> Option<PathBuf> {
    // 直接在根目录查找 <id>/plugin.json
    let direct = extract_dir.join(plugin_id);
    if direct.join("plugin.json").exists() {
        return Some(direct);
    }
    // 单层包裹容错
    let Ok(entries) = std::fs::read_dir(extract_dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let wrapped = entry.path();
        if !wrapped.is_dir() {
            continue;
        }
        let candidate = wrapped.join(plugin_id);
        if candidate.join("plugin.json").exists() {
            return Some(candidate);
        }
    }
    None
}

/// Parse a dotted numeric plugin version with an optional pre-release suffix.
fn parse_version(version: &str) -> Option<(Vec<u64>, Option<String>)> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let (core, prerelease) = match trimmed.split_once(['-', '+']) {
        Some((core, suffix)) => (core, (!suffix.is_empty()).then(|| suffix.to_owned())),
        None => (trimmed, None),
    };
    let numbers = core
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    (!numbers.is_empty()).then_some((numbers, prerelease))
}

/// Whether `candidate` (a marketplace version) should be offered as an update over `installed`.
///
/// Numeric segments compare numerically (`0.10.0 > 0.9.0`); missing segments are zero;
/// a release version beats a pre-release of the same numeric core.
pub fn is_newer_version(candidate: &str, installed: &str) -> bool {
    let Some((mut candidate_numbers, candidate_pre)) = parse_version(candidate) else {
        return candidate.trim().trim_start_matches(['v', 'V'])
            > installed.trim().trim_start_matches(['v', 'V']);
    };
    let Some((mut installed_numbers, installed_pre)) = parse_version(installed) else {
        return candidate.trim().trim_start_matches(['v', 'V'])
            > installed.trim().trim_start_matches(['v', 'V']);
    };
    let length = candidate_numbers.len().max(installed_numbers.len());
    candidate_numbers.resize(length, 0);
    installed_numbers.resize(length, 0);
    match candidate_numbers.cmp(&installed_numbers) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (candidate_pre, installed_pre) {
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (Some(candidate), Some(installed)) => candidate > installed,
            (None, None) => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_REGISTRY: &str = r#"{
        "version": 1,
        "updated": "2026-07-02T04:47:12Z",
        "plugins": [
            {
                "id": "gcode-sender",
                "name": "G-code Sender",
                "version": "0.1.0",
                "api_version": "0.1",
                "description": "面向 Marlin 的 G-code 发送器",
                "author": "Tydwdh",
                "homepage": "https://github.com/Tydwdh/serial_tool",
                "repository": "https://github.com/Tydwdh/serial_tool",
                "license": "MIT",
                "category": "gcode",
                "icon": null,
                "permissions": ["bus", "log", "serial"],
                "download_url": "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/plugins/gcode-sender/0.1.0/gcode-sender-0.1.0.zip",
                "sha256": "c05822f7ae52f42b5e0f2b55c51d0b9203fa355a49cd5a9b5b0cd3df5f27bc66",
                "size": 7940,
                "published": "2026-07-02T04:45:26Z"
            }
        ]
    }"#;

    #[test]
    fn version_comparison_drives_update_detection() {
        assert!(is_newer_version("0.10.0", "0.9.0"));
        assert!(is_newer_version("v2.0.0", "1.9.9"));
        assert!(is_newer_version("1.2", "1.1.9"));
        assert!(is_newer_version("1.0.0", "1.0.0-rc1"));
        assert!(!is_newer_version("0.9.0", "0.9.0"));
        assert!(!is_newer_version("1.0", "1.0.0"));
        assert!(!is_newer_version("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer_version("0.9.0", "0.10.0"));
    }

    fn sample_gcode_entry() -> RegistryPlugin {
        serde_json::from_str::<Registry>(SAMPLE_REGISTRY)
            .unwrap()
            .plugins
            .into_iter()
            .next()
            .unwrap()
    }

    #[test]
    fn replace_plugin_dir_swaps_existing_install_and_cleans_old_copy() {
        let dir = tempfile::tempdir().unwrap();
        let install_dir = dir.path().join("plugins");
        let dest = install_dir.join("gcode-sender");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(
            dest.join("plugin.json"),
            r#"{"id":"gcode-sender","version":"0.0.9"}"#,
        )
        .unwrap();
        let extracted = dir.path().join("extract").join("gcode-sender");
        std::fs::create_dir_all(&extracted).unwrap();
        std::fs::write(
            extracted.join("plugin.json"),
            r#"{"id":"gcode-sender","version":"0.1.0"}"#,
        )
        .unwrap();

        let entry = sample_gcode_entry();
        let replaced = replace_plugin_dir(&install_dir, &entry, &extracted).unwrap();
        assert_eq!(replaced, dest);
        assert!(!extracted.exists(), "新版本目录应当被移动而不是复制");
        let manifest = std::fs::read_to_string(dest.join("plugin.json")).unwrap();
        assert!(
            manifest.contains("0.1.0"),
            "目录应替换为市场版本：{manifest}"
        );
        let leftover_old = install_dir.join(format!("gcode-sender.old.{}", std::process::id()));
        assert!(!leftover_old.exists(), "旧版本目录应尽力清理");
    }

    #[test]
    fn replace_plugin_dir_rolls_back_old_version_when_new_root_missing() {
        let dir = tempfile::tempdir().unwrap();
        let install_dir = dir.path().join("plugins");
        let dest = install_dir.join("gcode-sender");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(
            dest.join("plugin.json"),
            r#"{"id":"gcode-sender","version":"0.0.9"}"#,
        )
        .unwrap();
        let missing = dir.path().join("extract").join("gcode-sender");
        let entry = sample_gcode_entry();

        let error = replace_plugin_dir(&install_dir, &entry, &missing).unwrap_err();
        assert!(error.contains("安装插件 gcode-sender 失败"), "{error}");
        let manifest = std::fs::read_to_string(dest.join("plugin.json")).unwrap();
        assert!(
            manifest.contains("0.0.9"),
            "回滚后旧版本必须仍在：{manifest}"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&install_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".old."))
            .collect();
        assert!(leftovers.is_empty(), "回滚后不应残留 .old 目录");
    }

    #[test]
    fn parse_registry_sample() {
        let reg: Registry = serde_json::from_str(SAMPLE_REGISTRY).unwrap();
        assert_eq!(reg.version, 1);
        assert_eq!(reg.plugins.len(), 1);
        let p = &reg.plugins[0];
        assert_eq!(p.id, "gcode-sender");
        assert_eq!(p.name, "G-code Sender");
        assert_eq!(p.permissions, vec!["bus", "log", "serial"]);
        assert_eq!(p.size, 7940);
        assert!(p.icon.is_none());
    }

    #[test]
    fn parse_registry_tolerates_missing_optional_fields() {
        let minimal = r#"{
            "version": 1,
            "updated": "",
            "plugins": [{
                "id": "x", "name": "X", "version": "1", "api_version": "0.1",
                "download_url": "https://raw.githubusercontent.com/a/b/c.zip",
                "sha256": "abc"
            }]
        }"#;
        let reg: Registry = serde_json::from_str(minimal).unwrap();
        let p = &reg.plugins[0];
        assert!(p.description.is_none());
        assert!(p.permissions.is_empty());
        assert_eq!(p.size, 0);
    }

    #[test]
    fn find_plugin_root_direct() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("gcode-sender");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("plugin.json"), b"{}").unwrap();
        let found = find_plugin_root_in_extracted(dir.path(), "gcode-sender").unwrap();
        assert_eq!(found, root);
    }

    #[test]
    fn find_plugin_root_wrapped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("wrapper").join("gcode-sender");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("plugin.json"), b"{}").unwrap();
        let found = find_plugin_root_in_extracted(dir.path(), "gcode-sender").unwrap();
        assert_eq!(found, root);
    }

    #[test]
    fn find_plugin_root_missing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("other")).unwrap();
        assert!(find_plugin_root_in_extracted(dir.path(), "gcode-sender").is_none());
    }

    #[test]
    fn validate_download_url_reused_from_download_crate() {
        assert!(
            tool_download::validate_download_url(
                "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/registry.json"
            )
            .is_ok()
        );
        assert!(tool_download::validate_download_url("https://evil.example.com/x.zip").is_err());
        assert!(tool_download::validate_download_url("http://github.com/x.zip").is_err());
    }

    #[test]
    fn validate_plugin_id_accepts_normal() {
        assert!(validate_plugin_id("gcode-sender").is_ok());
        assert!(validate_plugin_id("template.hello").is_ok());
        assert!(validate_plugin_id("a_b-c.d").is_ok());
    }

    #[test]
    fn validate_plugin_id_rejects_traversal() {
        assert!(validate_plugin_id("").is_err());
        assert!(validate_plugin_id("..").is_err());
        assert!(validate_plugin_id(".hidden").is_err());
        assert!(validate_plugin_id("a/b").is_err());
        assert!(validate_plugin_id("a\\b").is_err());
        assert!(validate_plugin_id("../evil").is_err());
        assert!(validate_plugin_id("C:evil").is_err());
        // 含空格 / 中文等非法字符
        assert!(validate_plugin_id("a b").is_err());
        assert!(validate_plugin_id("插件").is_err());
    }

    #[test]
    fn repository_marketplace_artifacts_match_registry() {
        let marketplace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("plugin-marketplace");
        let registry_text = std::fs::read_to_string(marketplace_root.join("registry.json"))
            .expect("read plugin-marketplace/registry.json");
        let registry: Registry = serde_json::from_str(&registry_text).expect("parse registry.json");

        assert!(
            !registry.plugins.is_empty(),
            "marketplace registry is empty"
        );
        for plugin in registry.plugins {
            validate_plugin_id(&plugin.id).expect("valid plugin id");
            let version_dir = marketplace_root
                .join("plugins")
                .join(&plugin.id)
                .join(&plugin.version);
            let zip_name = format!("{}-{}.zip", plugin.id, plugin.version);
            let zip_path = version_dir.join(&zip_name);
            let expected_url = format!(
                "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/plugins/{}/{}/{}",
                plugin.id, plugin.version, zip_name
            );

            assert_eq!(plugin.download_url, expected_url);
            assert_eq!(
                std::fs::metadata(&zip_path)
                    .expect("plugin zip metadata")
                    .len(),
                plugin.size,
                "size mismatch for {}",
                plugin.id
            );
            assert_eq!(
                tool_download::sha256_file(&zip_path).expect("hash plugin zip"),
                plugin.sha256,
                "SHA256 mismatch for {}",
                plugin.id
            );

            let manifest_text = std::fs::read_to_string(version_dir.join("plugin.json"))
                .expect("read published plugin manifest");
            let manifest: serde_json::Value =
                serde_json::from_str(&manifest_text).expect("parse published plugin manifest");
            assert_eq!(manifest["id"], plugin.id);
            assert_eq!(manifest["version"], plugin.version);
        }
    }

    /// `ensure_unique_dir` 此前**没有任何测试**（原生与 app 两份副本各 14 行，一起零覆盖）。
    /// 它服务的是卸载失败时的 rename 暂存：算错名字不会崩，只会把已经存在的目录覆盖掉，
    /// 所以这三条钉的是"避开已存在的目录"与"只算名字、不碰文件系统"。
    #[test]
    fn stash_dir_name_avoids_existing_directories_without_creating_one() {
        let root = tempfile::tempdir().expect("tempdir");
        let taken = root.path().join("plug.old.1");
        std::fs::create_dir(&taken).expect("create taken dir");

        // ① 不冲突时原样返回，并且不顺手把目录建出来。
        let free = root.path().join("plug.old.2");
        assert_eq!(ensure_unique_dir(&free), free);
        assert!(!free.exists(), "只该算名字，不该创建目录");

        // ② 被占用时加 .1 后缀。
        assert_eq!(ensure_unique_dir(&taken), root.path().join("plug.old.1.1"));

        // ③ .1 也被占用时往后走一位（后缀从 1 起算，且沿用同一个父目录）。
        std::fs::create_dir(root.path().join("plug.old.1.1")).expect("create .1");
        assert_eq!(ensure_unique_dir(&taken), root.path().join("plug.old.1.2"));
    }
}
