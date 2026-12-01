//! 有界正则编译缓存。
//!
//! UI 搜索框每帧、日志/终端每条消息、插件 `ctx.serial.expect*` 每行响应都会
//! 用同一个模式做匹配。`regex` 的编译成本远高于匹配，模式不变时没有理由
//! 反复编译；两条高频路径共用这一份缓存，规则（含非法模式）只实现一次。

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use regex::{Regex, RegexBuilder};

/// 单个缓存表的条目上限；满后整体清空，避免无界增长。
const REGEX_CACHE_MAX_ENTRIES: usize = 256;

/// 编译并缓存正则；非法模式返回 `None` 并记录一条 warning。
///
/// `case_insensitive` 是编译选项，因此与模式一起决定缓存表
/// （大小写敏感与不敏感各有一张表，同一模式互不覆盖）。
pub fn cached_regex(pattern: &str, case_insensitive: bool) -> Option<Arc<Regex>> {
    let cache = if case_insensitive {
        &CASE_INSENSITIVE
    } else {
        &CASE_SENSITIVE
    };
    let mut map = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(entry) = map.get(pattern) {
        return entry.clone();
    }
    // 先查命中、后判容量：若先判容量，缓存满 256 条后每次调用（包括命中）
    // 都会清空，缓存会退化成"每次重新编译"。
    if map.len() >= REGEX_CACHE_MAX_ENTRIES {
        map.clear();
    }
    let compiled = match RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .build()
    {
        Ok(regex) => Some(Arc::new(regex)),
        Err(error) => {
            log::warn!("invalid regex pattern {pattern:?}: {error}");
            None
        }
    };
    map.insert(pattern.to_owned(), compiled.clone());
    compiled
}

static CASE_SENSITIVE: LazyLock<Mutex<HashMap<String, Option<Arc<Regex>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static CASE_INSENSITIVE: LazyLock<Mutex<HashMap<String, Option<Arc<Regex>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_are_split_by_case_sensitivity() {
        let sensitive = cached_regex("^split-test$", false).expect("valid regex");
        assert!(sensitive.is_match("split-test"));
        assert!(!sensitive.is_match("SPLIT-TEST"));

        let insensitive = cached_regex("^split-test$", true).expect("valid regex");
        assert!(insensitive.is_match("SPLIT-TEST"));
    }

    #[test]
    fn hit_returns_the_cached_compilation() {
        let first = cached_regex("^cache-hit-test$", false).expect("valid regex");
        let second = cached_regex("^cache-hit-test$", false).expect("valid regex");
        assert!(Arc::ptr_eq(&first, &second), "同一模式必须复用缓存");
    }

    #[test]
    fn invalid_patterns_are_cached_as_none() {
        // 第二次调用命中缓存的 `None`，不重新编译也不重复记日志。
        assert!(cached_regex("[", false).is_none());
        assert!(cached_regex("[", false).is_none());
        // 大小写是另一张缓存表，也必须给出同样的判定。
        assert!(cached_regex("[", true).is_none());
    }
}
