//! 接收区的文本构造：CSV/JSONL、整行/纯数据文本、HEX 与可见化格式化。

use super::*;

pub(super) fn terminal_layout_key(
    show_hex: bool,
    show_raw: bool,
    font_size: f32,
    content_width_px: i32,
    preview_width_px: i32,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    show_hex.hash(&mut hasher);
    show_raw.hash(&mut hasher);
    ((font_size * 1000.0).round() as i32).hash(&mut hasher);
    content_width_px.hash(&mut hasher);
    preview_width_px.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TerminalTableWidths {
    pub(super) label: f32,
    pub(super) hex: f32,
    pub(super) preview: f32,
}

pub(super) fn terminal_table_widths(
    full_width: f32,
    desired_label_width: f32,
    show_hex: bool,
) -> TerminalTableWidths {
    let full_width = full_width.max(0.0);
    let label = desired_label_width.min(full_width);
    let content = (full_width - label).max(0.0);
    let preview = if show_hex {
        (content * 0.3).max(PREVIEW_COL_MIN_WIDTH).min(content)
    } else {
        0.0
    };
    let hex = (content - preview).max(0.0);

    TerminalTableWidths {
        label,
        hex,
        preview,
    }
}

/// 右键菜单「复制全部可见为 CSV」的行文本。与导出文件的 CSV 不同：
/// 内容取原始列并把换行压成空格，方向沿用界面短名（Internal 为 `IN`）。
pub(super) fn build_csv(rows: &[VisibleRow<'_>], show_hex: bool, show_raw: bool) -> String {
    let mut out = String::from("time,port,direction,content\n");
    for row in rows {
        let content = row_content_text(row, show_hex, show_raw).replace('\n', " ");
        out.push_str(&format!(
            "{},{},{},{}\n",
            csv_cell(&row.timestamp_label),
            csv_cell(row.port.as_deref().unwrap_or("")),
            direction_label(row.direction).0,
            csv_cell(&content),
        ));
    }
    out
}

/// 右键菜单「复制全部可见为 JSONL」：每行一个 JSON 对象。
/// HEX 模式导出 `hex`，其余模式导出原始字节文本 `text`（不剥末尾换行）。
pub(super) fn build_jsonl(rows: &[VisibleRow<'_>], show_hex: bool) -> String {
    let mut out = String::new();
    for row in rows {
        let (content_key, content): (&str, &str) = if show_hex {
            ("hex", row.hex_text.as_ref())
        } else {
            ("text", row.raw_text.as_ref())
        };
        let mut obj = serde_json::Map::new();
        obj.insert("time".into(), json_str(row.timestamp_label.as_ref()));
        if let Some(port) = row.port.as_deref() {
            obj.insert("port".into(), json_str(port));
        }
        obj.insert(
            "direction".into(),
            json_str(direction_export_label(row.direction)),
        );
        obj.insert(content_key.into(), json_str(content));
        out.push_str(
            &serde_json::to_string(&serde_json::Value::Object(obj))
                .unwrap_or_else(|_| "{}".to_owned()),
        );
        out.push('\n');
    }
    out
}

/// JSON 字符串值，省掉到处重复的 `serde_json::Value::String(..)` 包裹。
pub(super) fn json_str(value: &str) -> serde_json::Value {
    serde_json::Value::String(value.to_owned())
}

/// Returns the content text for a row based on display priority: hex > raw > display.
pub(super) fn row_content_text<'a>(
    row: &'a VisibleRow<'a>,
    show_hex: bool,
    show_raw: bool,
) -> &'a str {
    if show_hex {
        row.hex_text.as_ref()
    } else if show_raw {
        row.raw_text.as_ref()
    } else {
        row.display_text.as_ref()
    }
}

pub(super) fn strip_terminal_trailing_line_ending(content: &str) -> &str {
    content
        .strip_suffix("\r\n")
        .or_else(|| content.strip_suffix('\n'))
        .or_else(|| content.strip_suffix('\r'))
        .unwrap_or(content)
}

/// 接收区每个条目已经独占显示行，因此隐藏一个末尾行结束符；内部换行仍保留。
///
/// 原始模式（show_raw）例外：用户开启原始模式正是为了看到原始字节（含末尾换行），
/// 因此不剥末尾行结束符，并把所有 `\n` 转义为字面 `\n` 以便可见。
pub(super) fn visible_row_content(row: &VisibleRow<'_>, show_hex: bool, show_raw: bool) -> String {
    let content = row_content_text(row, show_hex, show_raw);
    if show_hex {
        return content.to_owned();
    }

    if show_raw {
        // 原始模式：转义所有控制字符为可见字面（\n, \r, \t 等）
        return format_raw_visible(content);
    }

    // 普通显示模式：隐藏末尾一个行结束符，内部换行保留
    strip_terminal_trailing_line_ending(content).to_owned()
}

pub(super) fn entry_visible(direction: Direction, show_rx: bool, show_tx: bool) -> bool {
    match direction {
        Direction::Rx => show_rx,
        Direction::Tx => show_tx,
        Direction::Internal => false,
    }
}

/// 一行的整行文本：`时间 端口 方向 内容`，用于复制（方向沿用界面短名）。
pub(super) fn visible_row_full_line(
    row: &VisibleRow<'_>,
    show_hex: bool,
    show_raw: bool,
) -> String {
    format!(
        "{} {} {} {}",
        row.timestamp_label,
        row.port.as_deref().unwrap_or(""),
        direction_label(row.direction).0,
        visible_row_content(row, show_hex, show_raw)
    )
}

/// 按可见顺序取回全部行（右键菜单「复制全部可见…」）。
pub(super) fn visible_rows_for_ids(
    store: &TerminalStore,
    row_ids: &[u64],
) -> Vec<VisibleRow<'static>> {
    row_ids
        .iter()
        .filter_map(|id| store.get(*id))
        .map(VisibleRow::from_item)
        .collect()
}

/// 按可见行下标取回对应行；下标越界或条目已被裁掉时跳过。
pub(super) fn visible_rows_for_indices(
    store: &TerminalStore,
    row_ids: &[u64],
    indices: &[usize],
) -> Vec<VisibleRow<'static>> {
    indices
        .iter()
        .filter_map(|&index| row_ids.get(index).and_then(|id| store.get(*id)))
        .map(VisibleRow::from_item)
        .collect()
}

/// 构造选中行的完整文本（含时间戳、端口和方向）；无选中行时返回 None。
pub(super) fn build_selected_full_text(
    rows: &[VisibleRow<'_>],
    show_hex: bool,
    show_raw: bool,
) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    Some(
        rows.iter()
            .map(|row| visible_row_full_line(row, show_hex, show_raw))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// 构造选中行的纯数据文本；无选中行时返回 None。
pub(super) fn build_selected_data_text(
    rows: &[VisibleRow<'_>],
    show_hex: bool,
    show_raw: bool,
) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    Some(
        rows.iter()
            .map(|row| visible_row_content(row, show_hex, show_raw))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

pub(super) fn row_matches_search(
    row: &VisibleRow<'_>,
    search: &crate::search::SearchQuery,
    show_hex: bool,
    show_raw: bool,
) -> bool {
    if search.is_empty() {
        return true;
    }
    let hit = |haystack: &str| search.matches(haystack);
    // 根据显示模式搜索对应字段：
    // - HEX 模式：搜索 hex_text
    // - 原始模式：搜索 raw_text
    // - 文本模式：搜索 raw_text 和 display_text
    if show_hex {
        hit(row.hex_text.as_ref())
    } else if show_raw {
        hit(row.raw_text.as_ref())
    } else {
        hit(row.raw_text.as_ref()) || hit(row.display_text.as_ref())
    }
}

pub(super) fn csv_cell(s: &str) -> String {
    let escaped = s.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

pub(super) fn format_hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut s = String::with_capacity(bytes.len() * 3 - 1);
    use std::fmt::Write;
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        // 写入 String 不可能失败（fmt::Write for String 永不返回 Err）
        let _ = write!(s, "{byte:02X}");
    }
    s
}

pub(super) fn payload_bytes(event: &Event) -> Cow<'_, [u8]> {
    if let Some(bytes) = event.payload.as_bytes() {
        Cow::Borrowed(bytes)
    } else {
        Cow::Owned(event.payload.text_lossy().into_bytes())
    }
}

pub(super) fn format_utf8_preview(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    format_terminal_text(&text)
}

pub(super) fn format_terminal_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len());

    for ch in text.chars() {
        match ch {
            '\r' => {} // 跳过独立的 \r，\r\n 由 \n 处理
            '\t' => output.push('\t'),
            ch if ch.is_control() && ch != '\n' => output.push('\u{00B7}'), // 中间点
            ch => output.push(ch),
        }
    }

    output
}

// fmt_ts 已提取到 crate::fmt_ts

pub(super) fn format_raw_visible(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\\' => output.push_str("\\\\"),
            '\0' => output.push_str("\\0"),
            ch if ch.is_control() => output.push_str(&format!("\\x{:02x}", ch as u8)),
            ch => output.push(ch),
        }
    }
    output
}

pub(super) fn direction_label(direction: Direction) -> (&'static str, Color32) {
    match direction {
        Direction::Rx => ("RX", theme::green()),
        Direction::Tx => ("TX", theme::blue()),
        Direction::Internal => ("IN", Color32::GRAY),
    }
}

/// 导出文本（CSV / JSON / JSONL）里的方向标记。
/// 与界面用的 [`direction_label`] 对 `Internal` 的写法不同（`INTERNAL` vs `IN`），
/// 两者都不能互相替换。
pub(super) fn direction_export_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Rx => "RX",
        Direction::Tx => "TX",
        Direction::Internal => "INTERNAL",
    }
}
