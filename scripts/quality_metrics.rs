//! Static quality metrics for the workspace.
//!
//! This is a standalone tool, not part of the cargo workspace:
//!
//! ```text
//! rustc scripts/quality_metrics.rs -o target/quality_metrics
//! ./target/quality_metrics            # report only
//! ./target/quality_metrics --check    # exit 1 on budget violations
//! ```
//!
//! The parser is intentionally conservative: it counts braces after stripping
//! line comments and string literals, and treats the first `#[cfg(test)]` line
//! as the start of test-only code.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_FILE_LINES: usize = 800;
const MAX_FUNCTION_LINES: usize = 80;

#[derive(Default)]
struct FileMetrics {
    path: PathBuf,
    production_lines: usize,
    functions_over: Vec<(String, usize, usize)>, // name, start line, length
    unwraps: Vec<usize>,
    expects: Vec<usize>,
    panics: Vec<usize>,
    todos: Vec<usize>,
    allows: Vec<usize>,
}

fn main() {
    let check = env::args().any(|arg| arg == "--check");
    let root = env::current_dir().expect("current dir");
    let mut files = Vec::new();
    collect_rs(&root.join("crates"), &mut files);
    files.sort();

    let mut metrics = Vec::new();
    for path in files {
        if is_test_path(&path) {
            continue;
        }
        metrics.push(analyze(&path, &root));
    }

    let mut violations = 0usize;
    for file in &metrics {
        let rel = file.path.strip_prefix(&root).unwrap_or(&file.path);
        if file.production_lines > MAX_FILE_LINES {
            violations += 1;
            println!(
                "FILE  {:>4} > {:>3}  {}",
                file.production_lines, MAX_FILE_LINES, rel.display()
            );
        }
        for (name, start, length) in &file.functions_over {
            violations += 1;
            println!(
                "FN    {:>4} > {:>3}  {}:{}  {}",
                length,
                MAX_FUNCTION_LINES,
                rel.display(),
                start,
                name
            );
        }
        for line in &file.unwraps {
            violations += 1;
            println!("PANIC unwrap   {}:{}", rel.display(), line);
        }
        for line in &file.expects {
            violations += 1;
            println!("PANIC expect   {}:{}", rel.display(), line);
        }
        for line in &file.panics {
            violations += 1;
            println!("PANIC panic!   {}:{}", rel.display(), line);
        }
        for line in &file.todos {
            violations += 1;
            println!("DEBT  TODO     {}:{}", rel.display(), line);
        }
        for line in &file.allows {
            violations += 1;
            println!("DEBT  allow    {}:{}", rel.display(), line);
        }
    }

    let total_files = metrics.len();
    let total_lines: usize = metrics.iter().map(|m| m.production_lines).sum();
    println!(
        "\nfiles={} production_lines={} violations={}",
        total_files, total_lines, violations
    );
    if check && violations > 0 {
        std::process::exit(1);
    }
}

fn is_test_path(path: &Path) -> bool {
    path.components().any(|component| component.as_os_str() == "tests")
        || path
            .components()
            .any(|component| component.as_os_str() == "testing")
            && path
                .components()
                .any(|component| component.as_os_str() == "crates")
}

fn is_test_gate(lines: &[&str], index: usize) -> bool {
    let trimmed = lines[index].trim_start();
    let is_test_attr = trimmed.starts_with("#[cfg(test)]")
        || trimmed.starts_with("#[cfg(all(test")
        || trimmed.starts_with("#[cfg(any(test");
    if !is_test_attr {
        return false;
    }
    // `#[cfg(test)] use ...` or `#[cfg(test)] fn ...` is an item, not the
    // inline test module that marks the end of production code.
    if trimmed.contains("mod ") {
        return true;
    }
    lines[index + 1..]
        .iter()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.trim_start().starts_with("mod "))
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn analyze(path: &Path, root: &Path) -> FileMetrics {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let production_end = (0..lines.len())
        .find(|&index| is_test_gate(&lines, index))
        .unwrap_or(lines.len());
    let production = &lines[..production_end];

    let mut metrics = FileMetrics {
        path: path.to_path_buf(),
        production_lines: production.len(),
        ..FileMetrics::default()
    };

    for (idx, line) in production.iter().enumerate() {
        let line_no = idx + 1;
        let code = strip_noise(line);
        if code.contains(".unwrap()") {
            metrics.unwraps.push(line_no);
        }
        if code.contains(".expect(") {
            metrics.expects.push(line_no);
        }
        if code.contains("panic!(") {
            metrics.panics.push(line_no);
        }
        if code.contains("TODO") || code.contains("FIXME") {
            metrics.todos.push(line_no);
        }
        if code.contains("#[allow(") {
            metrics.allows.push(line_no);
        }
    }

    for (name, start, end) in function_spans(production) {
        let length = end - start + 1;
        if length > MAX_FUNCTION_LINES {
            metrics.functions_over.push((name, start + 1, length));
        }
    }

    if production.len() > MAX_FILE_LINES {
        metrics.path = path.to_path_buf();
    }
    let _ = root;
    metrics
}

fn function_spans(lines: &[&str]) -> Vec<(String, usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(name) = function_name(lines[i]) else {
            i += 1;
            continue;
        };
        let start = i;
        let mut depth = 0isize;
        let mut started = false;
        let mut j = i;
        while j < lines.len() {
            let code = strip_noise(lines[j]);
            depth += code.matches('{').count() as isize;
            depth -= code.matches('}').count() as isize;
            if code.contains('{') {
                started = true;
            }
            if started && depth <= 0 {
                break;
            }
            j += 1;
        }
        spans.push((name, start, j));
        i = j + 1;
    }
    spans
}

fn function_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let fn_pos = tokens.iter().position(|token| *token == "fn")?;
    if fn_pos + 1 >= tokens.len() {
        return None;
    }
    let allowed_prefix = tokens[..fn_pos].iter().all(|token| {
        matches!(
            *token,
            "pub" | "pub(crate)" | "pub(super)" | "pub(self)" | "async" | "const" | "unsafe"
                | "extern" | "default"
        ) || token.starts_with("pub(")
            || token.starts_with('"')
    });
    if !allowed_prefix {
        return None;
    }
    let rest = tokens[fn_pos + 1];
    let name: String = rest
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

fn strip_noise(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = line.chars().peekable();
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
