//! 统一搜索词语义：字面子串（可切换大小写）与 `re:` 正则（带缓存与非法回退）。

use regex::Regex;
use std::sync::Arc;

pub(crate) enum SearchQuery {
    Literal {
        needle: String,
        case_sensitive: bool,
        invalid_regex: bool,
    },
    Regex(Arc<Regex>),
}

impl SearchQuery {
    pub(crate) fn new(query: &str, case_sensitive: bool) -> Self {
        let trimmed_start = query.trim_start();
        if let Some(pattern) = trimmed_start.strip_prefix("re:") {
            if let Some(regex) = tool_core::cached_regex(pattern, !case_sensitive) {
                return Self::Regex(regex);
            }
            return Self::literal(query.trim(), case_sensitive, true);
        }
        Self::literal(query.trim(), case_sensitive, false)
    }

    fn literal(needle: &str, case_sensitive: bool, invalid_regex: bool) -> Self {
        Self::Literal {
            needle: if case_sensitive {
                needle.to_owned()
            } else {
                needle.to_lowercase()
            },
            case_sensitive,
            invalid_regex,
        }
    }

    pub(crate) fn used_invalid_regex_fallback(&self) -> bool {
        matches!(
            self,
            Self::Literal {
                invalid_regex: true,
                ..
            }
        )
    }

    pub(crate) fn hover_hint(fell_back: bool) -> &'static str {
        if fell_back {
            "正则表达式非法，已按字面量搜索：去掉 `re:` 前缀或修正写法"
        } else {
            "支持正则：以 re: 开头（如 re:^ok\\d+）；否则按字面量搜索"
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Literal { needle, .. } => needle.is_empty(),
            Self::Regex(_) => false,
        }
    }

    pub(crate) fn matches(&self, haystack: &str) -> bool {
        match self {
            Self::Literal {
                needle,
                case_sensitive,
                ..
            } => {
                if *case_sensitive {
                    haystack.contains(needle.as_str())
                } else {
                    haystack.to_lowercase().contains(needle.as_str())
                }
            }
            Self::Regex(regex) => regex.is_match(haystack),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_and_regex_search_share_default_case_insensitive_semantics() {
        assert!(SearchQuery::new("  G1 X ", false).matches("n1 g1 x10"));
        assert!(!SearchQuery::new("G1", true).matches("g1"));
        let regex = SearchQuery::new("re:^ok\\d+$", false);
        assert!(regex.matches("OK123"));
        assert!(!regex.matches("okay"));
    }

    #[test]
    fn invalid_regex_falls_back_to_literal() {
        let query = SearchQuery::new("re:[", false);
        assert!(query.used_invalid_regex_fallback());
        assert!(query.matches("literal re:[ match"));
        assert!(!query.is_empty());
    }
}
