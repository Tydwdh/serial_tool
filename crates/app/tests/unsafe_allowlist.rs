//! `unsafe` 登记守卫：生产代码里的 `unsafe` 只准出现在已登记的文件，数量只准按登记变化。
//!
//! 为什么需要它：`cargo audit` 管依赖漏洞，管不了本仓自己的 `unsafe`；而本仓的
//! `unsafe` 集中在 Windows 串口 FFI、更新 helper 与计时器 FFI。新加一块 `unsafe`
//! 而不登记，评审时很容易漏掉——这条守卫把「加 `unsafe` 必须留下痕迹」变成机器判定。
//! 扫描范围是 `crates/**/*.rs` 与 `vendor/**/*.rs`（fork 的代码同样受管）。
//!
//! 计数口径：注释与字符串字面量里的 `unsafe` 不算；其余按单词边界计数。同一文件
//! 新增一条、同时删掉另一条时计数不变，这是本条守卫的已知取舍（与 `lint_exemptions`
//! 的「路径 + 次数」口径一致）；评审仍要看 diff。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 已登记的 `unsafe` 分布：路径 → 关键字出现次数。
///
/// 每一条都必须是**必要**的 FFI/平台代码；扫描器忽略注释与字符串字面量里的
/// `unsafe`（包括测试夹具中以字符串形式出现的示例源码）。
const EXPECTED: &[(&str, usize)] = &[
    ("crates/app/build.rs", 1),
    ("crates/app/src/runtime/timing.rs", 2),
    ("crates/transport/src/windows_native/io.rs", 30),
    ("crates/transport/src/windows_native/mod.rs", 2),
    ("crates/transport/src/windows_native/probe.rs", 2),
    ("crates/transport/src/windows_native/state.rs", 1),
    ("crates/updater/src/helper.rs", 1),
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(PathBuf::from)
        .expect("crates/app 的上一级应当是工作区根")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("读取 {dir:?} 失败：{error}"))
    {
        let path = entry
            .unwrap_or_else(|error| panic!("读取 {dir:?} 目录项失败：{error}"))
            .path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// 返回去掉注释与字符串字面量后的源码。
///
/// 不追求完整 Rust 词法（宏里的字符串、字符字面量等），只保证本仓现有写法下判定
/// 稳定：块注释支持嵌套；行注释到行尾；普通字符串支持转义；`r#"…"#` 原始字符串按
/// `#` 数量闭合。所有分支都是确定性的，扫描结果与 OS/编译器无关。
fn code_without_comments_and_strings(source: &str) -> String {
    #[derive(Clone, Copy)]
    enum State {
        Code,
        LineComment,
        BlockComment(usize),
        String,
        RawString(usize),
    }

    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut state = State::Code;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        match state {
            State::Code => {
                if ch == '/' && chars.get(index + 1) == Some(&'/') {
                    state = State::LineComment;
                    index += 2;
                } else if ch == '/' && chars.get(index + 1) == Some(&'*') {
                    state = State::BlockComment(1);
                    index += 2;
                } else if ch == '"' {
                    state = State::String;
                    index += 1;
                } else if ch == '\'' {
                    // 字符字面量整体跳过：`'"'` 不能把后面的代码当成字符串。
                    // 生命周期（`'a`）没有闭合引号，char_literal_len 返回 None。
                    if let Some(len) = char_literal_len(&chars, index) {
                        index += len;
                    } else {
                        out.push(ch);
                        index += 1;
                    }
                } else if let Some(hashes) = raw_string_hashes(&chars, index) {
                    state = State::RawString(hashes);
                    index += 1 + hashes + 1;
                } else {
                    out.push(ch);
                    index += 1;
                }
            }
            State::LineComment => {
                if ch == '\n' {
                    out.push('\n');
                    state = State::Code;
                }
                index += 1;
            }
            State::BlockComment(depth) => {
                if ch == '/' && chars.get(index + 1) == Some(&'*') {
                    state = State::BlockComment(depth + 1);
                    index += 2;
                } else if ch == '*' && chars.get(index + 1) == Some(&'/') {
                    index += 2;
                    state = if depth == 1 {
                        State::Code
                    } else {
                        State::BlockComment(depth - 1)
                    };
                } else {
                    if ch == '\n' {
                        out.push('\n');
                    }
                    index += 1;
                }
            }
            State::String => {
                if ch == '\\' {
                    index += 2;
                } else if ch == '"' {
                    state = State::Code;
                    index += 1;
                } else {
                    if ch == '\n' {
                        out.push('\n');
                    }
                    index += 1;
                }
            }
            State::RawString(hashes) => {
                if ch == '"' && raw_string_closes(&chars, index, hashes) {
                    index += 1 + hashes;
                    state = State::Code;
                } else {
                    if ch == '\n' {
                        out.push('\n');
                    }
                    index += 1;
                }
            }
        }
    }
    out
}

/// `chars[start] == '\''` 且能在一个字符字面量的闭合引号内结束时，返回其长度。
///
/// 只处理最常见的 `'x'` / `'\n'` / `'\''` / `'"'`；`'\u{...}'` 这类长转义返回
/// `None`，按普通代码处理——它们不可能包含独立的 `unsafe` 单词，且不会引入 `"`
/// 导致后续代码被误吞。
fn char_literal_len(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start + 1;
    match chars.get(index)? {
        '\\' => index += 2,
        _ => index += 1,
    }
    (chars.get(index) == Some(&'\'')).then_some(index + 1 - start)
}

/// `chars[start] == 'r'` 且后面紧跟 `#`* `"` 时，返回 `#` 的数量。
fn raw_string_hashes(chars: &[char], start: usize) -> Option<usize> {
    if chars.get(start) != Some(&'r') {
        return None;
    }
    let mut index = start + 1;
    let mut hashes = 0;
    while chars.get(index) == Some(&'#') {
        hashes += 1;
        index += 1;
    }
    (chars.get(index) == Some(&'"')).then_some(hashes)
}

/// `chars[quote] == '"'` 且后面紧跟 `hashes` 个 `#` 时，原始字符串在此闭合。
fn raw_string_closes(chars: &[char], quote: usize, hashes: usize) -> bool {
    (0..hashes).all(|offset| chars.get(quote + 1 + offset) == Some(&'#'))
}

/// 统计源码里作为独立单词出现的 `unsafe`。
fn count_unsafe(source: &str) -> usize {
    let code = code_without_comments_and_strings(source);
    code.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|token| *token == "unsafe")
        .count()
}

fn collected() -> BTreeMap<String, usize> {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    // `vendor/egui_tiles` 也是本仓维护的 fork；它今天没有 unsafe，以后加了同样要登记。
    rust_files(&root.join("vendor"), &mut files);
    assert!(
        files.len() > 50,
        "只扫到 {} 个 .rs 文件，扫描路径大概错了",
        files.len()
    );
    let mut actual = BTreeMap::new();
    for path in files {
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {path:?} 失败：{e}"));
        let count = count_unsafe(&text);
        if count > 0 {
            let relative = path
                .strip_prefix(&root)
                .unwrap_or_else(|_| panic!("{path:?} 不在工作区根下"))
                .to_string_lossy()
                .replace('\\', "/");
            actual.insert(relative, count);
        }
    }
    actual
}

#[test]
fn unsafe_occurrences_match_the_pinned_allowlist() {
    let actual = collected();
    let expected: BTreeMap<String, usize> = EXPECTED
        .iter()
        .map(|(path, count)| ((*path).to_owned(), *count))
        .collect();

    let mut added = Vec::new();
    let mut removed = Vec::new();
    for path in expected.keys().chain(actual.keys()) {
        let want = expected.get(path).copied().unwrap_or(0);
        let have = actual.get(path).copied().unwrap_or(0);
        if have > want {
            added.push(format!("{path} 多了 {} 条", have - want));
        } else if want > have {
            removed.push(format!("{path} 少了 {} 条", want - have));
        }
    }
    assert!(
        added.is_empty() && removed.is_empty(),
        "`unsafe` 分布与登记清单不一致。\n新增（必须显式登记并说明 FFI 理由）：{added:?}\n\
         已消失（很好，把 EXPECTED 收紧）：{removed:?}"
    );
}

#[test]
fn scanner_ignores_comments_and_strings() {
    let source = r####"
        // unsafe
        /* unsafe /* nested unsafe */ unsafe */
        let _ = "unsafe // not a comment";
        let _ = r#"unsafe " still raw"#;
        let quote = '"';
        unsafe { ffi() };
        unsafe impl Send for X {}
    "####;
    assert_eq!(
        count_unsafe(source),
        2,
        "注释、字符串与字符字面量里的 unsafe 不该计数，真实代码里的两处必须保留"
    );
}
