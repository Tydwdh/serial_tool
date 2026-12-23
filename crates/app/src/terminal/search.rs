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

    pub(crate) fn find_ranges(&self, haystack: &str) -> Vec<(usize, usize)> {
        match self {
            Self::Literal {
                needle,
                case_sensitive,
                ..
            } => {
                if needle.is_empty() {
                    return Vec::new();
                }
                if *case_sensitive {
                    haystack
                        .match_indices(needle.as_str())
                        .map(|(start, text)| (start, start + text.len()))
                        .collect()
                } else if haystack.is_ascii() && needle.is_ascii() {
                    let lowered = haystack.to_ascii_lowercase();
                    lowered
                        .match_indices(needle.as_str())
                        .map(|(start, text)| (start, start + text.len()))
                        .collect()
                } else {
                    lowercase_match_ranges(haystack, needle)
                }
            }
            Self::Regex(regex) => regex
                .find_iter(haystack)
                .filter(|matched| matched.end() > matched.start())
                .map(|matched| (matched.start(), matched.end()))
                .collect(),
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

fn lowercase_match_ranges(haystack: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut lowered = String::with_capacity(haystack.len());
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (orig_start, ch) in haystack.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lower in ch.to_lowercase() {
            let low_start = lowered.len();
            lowered.push(lower);
            spans.push((low_start, lowered.len(), orig_start, orig_end));
        }
    }
    lowered
        .match_indices(needle)
        .filter_map(|(start, text)| {
            let end = start + text.len();
            let first = spans.iter().find(|(low_start, ..)| *low_start == start)?;
            let last = spans
                .iter()
                .rev()
                .find(|(low_start, low_end, ..)| *low_start < end && *low_end >= end)?;
            Some((first.2, last.3))
        })
        .collect()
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
        assert_eq!(
            SearchQuery::new("g1 X", false).find_ranges("n1 G1 X10"),
            vec![(3, 7)]
        );
        assert_eq!(
            SearchQuery::new("re:ok\\d+", false).find_ranges("OK12 ok3"),
            vec![(0, 4), (5, 8)]
        );
        let unicode = SearchQuery::new("ÄBC", false);
        assert!(unicode.matches("xx äbc"));
        assert_eq!(unicode.find_ranges("xx äbc"), vec![(3, 7)]);
    }

    #[test]
    fn invalid_regex_falls_back_to_literal() {
        let query = SearchQuery::new("re:[", false);
        assert!(query.used_invalid_regex_fallback());
        assert!(query.matches("literal re:[ match"));
        assert!(!query.is_empty());
    }
}
