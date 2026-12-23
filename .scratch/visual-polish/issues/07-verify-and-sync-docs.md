# Ticket 07: 双平台全量验证、文档同步与质量门禁收口

Status: closed
Assignee: Antigravity
Blocked by: [06-window-chrome-and-multi-instance.md](06-window-chrome-and-multi-instance.md)

## 目标

确保重构和全部视觉升级在 Windows 与 Linux（WSL Ubuntu）下全量绿灯、无 doc/clippy/metrics 违规并完成文档同步。

## 范围

1. Windows 与 WSL Ubuntu 下执行：`cargo fmt --all --check`、`quality_metrics --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`、`cargo test -p tool-databus -- --ignored`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`。
2. WSL Ubuntu 下验证实际启动与 `xvfb-run` 渲染无 panic、字体正常加载。
3. 同步更新 `GLOSSARY.md`、`docs/ARCHITECTURE.md`、`docs/compatibility.md`、`docs/known-gaps.md`、`docs/plugins/*` 等，关闭全部 tickets。

## 验收

- 全部测试、lint、doc、metrics、smoke 检查通过。

## Comments

- Windows 验证通过：`cargo fmt --all --check`、`quality_metrics --check`（`files=198 production_lines=49397 violations=0`）、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`（全 0 失败）、`cargo test -p tool-databus -- --ignored`（`1 passed`）、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`。
- WSL Ubuntu 验证通过：`quality_metrics --check`（`files=198 production_lines=49397 violations=0`）、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`（全 0 失败）、`cargo test -p tool-databus -- --ignored`（`1 passed`）、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、`xvfb-run` 渲染冒烟（`SMOKE_STATUS=124`，字体加载正常，`x11: no compositor present, falling back to server-side window decorations` 时 `effective_titlebar_height(window)` 自动退回 `0.0` 并设置 WM 标题）。
- 已修复 `crates/extension/src/manager/mod.rs` 测试循环中残留的 `builtin.pid-tuner` 插件 ID，已同步 `GLOSSARY.md`、`README.md`、`package.bat` 及 `docs/`、`docs/plugins/*`。
