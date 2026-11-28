# 拆分 tool-extension manager

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: extension-split
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B6 的 extension 部分：

- `crates/extension/src/manager.rs`（930 生产行）→ `manager/mod.rs` + `manager/scan.rs`。
- 把 `scan_roots` / `apply_scan` / `load_manifest` 移入 `scan.rs`，并提取 `scan_plugin_dir`、`reap_missing_records`、`apply_candidate`，让函数 ≤80 行。
- 公共 `PluginManager`/`PluginScan`/`PluginScanCandidate` 路径保持不变。

## Resolution

关闭于 2026-11-28。

- `manager.rs` → `manager/mod.rs`（约 750 生产行）+ `manager/scan.rs`（扫描、应用、孤儿清理）。
- `scan_roots` 拆为 `scan_plugin_dir`；`apply_scan` 拆为 `reap_missing_records` + `apply_candidate`。
- 公共路径不变；`lib.rs` 未改。
- `cargo test -p tool-extension` → 47 passed, 0 failed。
- 未新增 `unwrap`/`expect`/`panic!`/TODO/allow。

## Comments

-
