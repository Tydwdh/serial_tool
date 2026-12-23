//! `unsafe` 登记守卫：扫描 `crates/` 的生产代码（不含测试），忽略注释和字符串，
//! 把每文件 `unsafe` 行数与下方 `EXPECTED` 对账；新增或消失都会让测试失败并要求显式更新登记。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 生产代码中允许出现 `unsafe` 的文件及其行数（2026-12-20 登记）。
const EXPECTED: &[(&str, usize)] = &[
    ("app/src/app/window_chrome.rs", 1),
    ("transport/src/windows_native/io.rs", 30),
    ("transport/src/windows_native/mod.rs", 2),
    ("transport/src/windows_native/probe.rs", 1),
    ("transport/src/windows_native/state.rs", 1),
    ("updater/src/helper.rs", 1),
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/app 之上应恰好两级到仓库根")
        .to_path_buf()
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => panic!("读取 {} 失败：{error}", dir.display()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path
                .components()
                .any(|part| part.as_os_str() == "tests" || part.as_os_str() == "target")
            {
                collect_rs(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn production_end(lines: &[&str]) -> usize {
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let is_test_attr = trimmed.starts_with("#[cfg(test)]")
            || trimmed.starts_with("#[cfg(all(test")
            || trimmed.starts_with("#[cfg(any(test");
        if !is_test_attr {
            continue;
        }
        if trimmed.contains("mod ") {
            return index;
        }
        let next = lines
            .get(index + 1..)
            .and_then(|rest| rest.iter().find(|line| !line.trim().is_empty()));
        if next.is_some_and(|line| line.trim_start().starts_with("mod ")) {
            return index;
        }
    }
    lines.len()
}

/// 去掉字符串字面量与行注释，避免把测试夹具、注释里的 `unsafe` 当成真实使用。
fn strip_noise(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            out.push(' ');
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(' ');
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        out.push(ch);
    }
    out
}

fn has_unsafe_token(code: &str) -> bool {
    code.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|token| token == "unsafe")
}

#[test]
fn production_unsafe_usage_matches_allowlist() {
    let crates_dir = repo_root().join("crates");
    let mut files = Vec::new();
    collect_rs(&crates_dir, &mut files);
    files.sort();

    let mut actual = BTreeMap::new();
    for path in files {
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("读取 {} 失败：{error}", path.display()));
        let lines: Vec<&str> = text.lines().collect();
        let production = &lines[..production_end(&lines)];
        let count = production
            .iter()
            .filter(|line| has_unsafe_token(&strip_noise(line)))
            .count();
        if count > 0 {
            let relative = path
                .strip_prefix(&crates_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            actual.insert(relative, count);
        }
    }
    let expected: BTreeMap<String, usize> = EXPECTED
        .iter()
        .map(|(path, count)| ((*path).to_owned(), *count))
        .collect();
    assert_eq!(
        actual, expected,
        "生产代码 unsafe 使用发生变化；请评审新/删的 unsafe 块并更新 EXPECTED 登记"
    );
}
