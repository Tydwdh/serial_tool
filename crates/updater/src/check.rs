//! update.json 的远端地址与 24 小时检查缓存。
//!
//! 输入：上一次检查结果（版本、是否有更新、pinned 摘要）。
//! 输出：本机 update 目录下的 `check_cache.json`；时效由 [`is_cache_valid`] 判定。
//! 不变量：缓存只是可丢弃的加速层，不是信任根；空/非法 `sha256` 一律视为未命中。

use crate::install::update_dir;
use crate::unix_now_ms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 远端 update.json 的 URL。
pub const UPDATE_JSON_URL: &str =
    "https://raw.githubusercontent.com/Tydwdh/serial_tool/main/update.json";

/// 本地缓存：记录上次检查时间和结果，24 小时内不重复请求。
#[derive(Debug, Serialize, Deserialize)]
pub struct CheckCache {
    /// 上次检查时间（Unix 时间戳，毫秒）
    pub last_check_time: u64,
    /// 上次检查到的最新版本号
    pub latest_version: String,
    /// 上次检查时是否有更新
    pub had_update: bool,
    /// 上次检查时 `update.json` 携带的 pinned 摘要。
    ///
    /// 缓存是本机可丢弃数据、不是信任根，故允许 `default`：老缓存或被人改空的
    /// 记录会拿到 `""`，调用方据此当作未命中并重新拉取 `update.json`。
    #[serde(default)]
    pub sha256: String,
}

/// 缓存有效期：24 小时（毫秒）。
const CACHE_TTL_MS: u64 = 24 * 60 * 60 * 1000;

/// 返回缓存文件路径。
pub fn check_cache_path() -> PathBuf {
    update_dir().join("check_cache.json")
}

/// 读取缓存记录本身。**不做时效判断**：读不到文件或反序列化失败才返回 `None`，
/// 返回 `Some` 只说明"磁盘上有一条能解析的记录"，可能已经过期。
/// 时效由 [`is_cache_valid`] 单独判定，调用方两步都要走。
pub fn read_check_cache() -> Option<CheckCache> {
    let path = check_cache_path();
    let data = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&data).ok()
}

/// 检查缓存是否仍然有效（24 小时内）。
pub fn is_cache_valid(cache: &CheckCache) -> bool {
    unix_now_ms().saturating_sub(cache.last_check_time) < CACHE_TTL_MS
}

/// 写入缓存。`sha256` 为本次 `update.json` 的 pinned 摘要，供缓存命中时复用。
pub fn write_check_cache(
    latest_version: &str,
    had_update: bool,
    sha256: &str,
) -> Result<(), String> {
    let cache = CheckCache {
        last_check_time: unix_now_ms(),
        latest_version: latest_version.to_owned(),
        had_update,
        sha256: sha256.to_owned(),
    };
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let data = serde_json::to_string_pretty(&cache).map_err(|e| format!("序列化缓存失败：{e}"))?;
    std::fs::write(check_cache_path(), data).map_err(|e| format!("写入缓存失败：{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_info::is_pinned_sha256;

    #[test]
    fn check_cache_serialization() {
        let cache = CheckCache {
            last_check_time: 1719300000000,
            latest_version: "0.3.0".into(),
            had_update: true,
            sha256: "0123456789abcdef".repeat(4),
        };
        let json = serde_json::to_string_pretty(&cache).unwrap();
        let parsed: CheckCache = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.last_check_time, 1719300000000);
        assert_eq!(parsed.latest_version, "0.3.0");
        assert!(parsed.had_update);
        assert!(is_pinned_sha256(&parsed.sha256));

        // 旧缓存文件没有 sha256 字段：必须仍能解析，且空值不被当作 pinned 值，
        // 调用方据此重新拉取 update.json（缓存命中不得放行未固定的下载）。
        let legacy: CheckCache = serde_json::from_str(
            r#"{"last_check_time":1719300000000,"latest_version":"0.3.0","had_update":true}"#,
        )
        .unwrap();
        assert!(legacy.sha256.is_empty());
        assert!(!is_pinned_sha256(&legacy.sha256));
    }

    #[test]
    fn is_cache_valid_within_24h() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let cache = CheckCache {
            last_check_time: now - 1000, // 1 秒前
            latest_version: "0.3.0".into(),
            had_update: false,
            sha256: String::new(),
        };
        assert!(is_cache_valid(&cache));
    }

    #[test]
    fn is_cache_valid_expired() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let cache = CheckCache {
            last_check_time: now - CACHE_TTL_MS - 1, // 过期 1ms
            latest_version: "0.3.0".into(),
            had_update: false,
            sha256: String::new(),
        };
        assert!(!is_cache_valid(&cache));
    }
}
