# 拆分 terminal/log/theme 并清零预算

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: panels-data
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

修正质量工具后暴露出的 B3 遗留项：

- `crates/panels/src/terminal.rs` 2376 生产行、`log.rs` 2017、`theme.rs` 860，均 >800。
- 长函数：`terminal::ui` 171、`begin_rows_interaction` 88、`render_rows_view` 173；`log::render_log_rows` 92、`show_log_context_menu` 84。
- 生产 `expect`：`terminal.rs:597`、`terminal.rs:2307`。
- 目标：按 `target-architecture.md` 拆为 `terminal/`、`log/`、`theme/` 子模块；提取长函数；消除 expect；公共面板/主题路径不变；222 个 panels 测试保留。

## Acceptance

- `cargo test -p tool-panels` 通过。
- `scripts/quality_metrics --check` 中 panels 的 FILE/FN/PANIC 清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

按职责拆为子模块，公共面板/主题路径不变，测试全部保留：

| 原文件 | 生产行 | 拆分后 |
|---|---|---|
| `terminal.rs` | 2376 | `terminal.rs` 698 + `terminal/{view,rows,export,screen}.rs`（778/578/332/187） |
| `log.rs` | 2017 | `log.rs` 783 + `log/{rows,actions}.rs`（719/560） |
| `theme.rs` | 860 | `theme.rs` 532 + `theme/custom.rs` 341 |

长函数拆分（均 ≤80 行）：

| 函数 | 之前 | 之后 |
|---|---|---|
| `terminal::ui` | 171 | 3（委托 `screen::terminal_ui` 44） |
| `terminal::begin_rows_interaction` | 88 | 66（字符选区/框选拆成两个 helper） |
| `terminal::render_rows_view` | 173 | 54（`render_rows_contents` 67 + `paint_rows` 49 + `finish_rows` 73） |
| `log::render_log_rows` | 92 | 44（`render_scroll_contents` 67） |
| `log::show_log_context_menu` | 84 | 55（`show_all_rows_menu_items` 53） |

两处生产 `expect` 消除：`export_cursor_chunk` 的 peek 后 `next()` 改为 `let Some(item) = ... else { break }`；
`format_hex` 的 `write!` 改为 `let _ = write!(...)`（写入 `String` 本就不可失败）。

验证：

- `cargo test -p tool-panels` → `221 passed; 0 failed; 1 ignored`（共 222 个测试，与拆分前一致）。
- 重新编译 `scripts/quality_metrics` 后 `./target/quality_metrics --check` → `files=176 production_lines=40858 violations=0`（退出码 0）。
- 未新增 `unwrap`/`expect`/`panic!`、TODO/FIXME 或 `allow`。
