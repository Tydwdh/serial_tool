# 关闭 ExpectNoTx 与 updater zip 越界缺口

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: main
Blocked by: [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

关闭 baseline 登记的两个未入册/待定缺口：

1. `ExpectNoTx` 的 80ms 窗口：改为只统计步骤开始后的事件 id；取消用例改为正向 `scenario.stopped` 终止标记 + 80ms 缺席检查。
2. updater zip 越界条目：`extract_zip` 与 `extract_zip_filtered` 从 warn/skip 改为硬失败；新增两个 traversal 回归测试。

## Resolution

关闭于 2026-11-28。

- `crates/extension/src/scenario.rs`：新增 `expect_event_after` / `latest_seen_id`；`ExpectNoTx` 先建立步骤边界，忽略步骤前 backlog；取消 fixture 改为无限循环 + `scenario.stopped` 标记。
- `cargo test -p tool-extension` → 47 passed。
- `crates/updater/src/lib.rs`：两条解压路径对 `enclosed_name == None` 返回 `zip 条目越界`；新增 `extract_zip_rejects_traversal_entries` 与 `extract_zip_filtered_rejects_traversal_entries`。
- updater 拆分由[拆分 tool-updater](17-split-tool-updater.md)接手；拆分完成后跑 `cargo test -p tool-updater` 复核。
