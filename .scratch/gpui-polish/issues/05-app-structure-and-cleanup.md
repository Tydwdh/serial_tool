# 05: `crates/app` 目录分层、命名收口与删除原型目录

Status: closed
Assignee: assistant

## 目标

- 将根视图结构体 `Showcase` 重命名为 `WorkbenchApp`，把隔离坏配置的文件名前缀 `"gpui-showcase-"` 改为 `"gpui-workspace-"`。
- 将 `crates/app/src/` 下 58 个平铺文件按职责归入清晰子目录（如 `app/`、`config/`、`dock/`、`dynamic/`、`logs/`、`plugins/`、`runtime/`、`serial/`、`ssh/`、`terminal/`、`update/`），收敛隐式 `use super::*;`。
- 同步更新 `crates/app/tests/unsafe_allowlist.rs`（若涉及 `window_chrome.rs` 路径）与 `docs/ARCHITECTURE.md`。
- 删除已废弃的原型目录 `spikes/gpui-showcase/`。

## 验收标准

- `spikes/gpui-showcase/` 已移除，仓库无残留无效引用。
- `./target/quality_metrics.exe --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --all-targets` 全部通过。

## Comments

- 已将根视图结构体 `Showcase` 全面重命名为 `WorkbenchApp`，把损坏布局备份前缀 `"gpui-showcase-"` 改为 `"gpui-workspace-"`，并删除旧原型目录 `spikes/gpui-showcase/`。
- 将 `crates/app/src/` 原平铺模块重组为 13 个职责子目录（`app/`、`config/`、`devices/`、`dock/`、`dynamic/`、`logs/`、`plugins/`、`runtime/`、`sender/`、`serial/`、`ssh/`、`terminal/`、`update/`）与精简 `main.rs`，全部生产代码收敛 `use super::*;` / `use crate::*;` 为显式导入。
- 同步更新 `crates/app/tests/release_assets.rs` 与 `crates/app/tests/unsafe_allowlist.rs` 中的移动路径；全工作区 `cargo fmt --all --check`、`./target/quality_metrics.exe --check`（202 文件 / 51833 行 / 0 违规）、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --all-targets` 全部通过。
