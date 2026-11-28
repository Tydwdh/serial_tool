# 提取 app 长函数

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: app-functions
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B1 的 app 部分：

- 提取 8 个 >80 行函数：`sync_ports_from_workbench`、`observe_application`、`tick_periodic_send`、`tick_update_desktop`、`shared_send_panel_body`、`ui_contribution_item`、`draw_update_icon`、`top_bar`。
- 只拆私有函数/小结构，不新增公共 API；保持 UI 顺序、事件时序、错误文案与现有测试。
- 不修改 `main.rs`、`build.rs`、`config.rs` 的 panic 修复；不修改 `crates/application` / `crates/panels`。

## Acceptance

- 上述函数 ≤80 行；文件生产行不增加。
- `cargo test -p hardware-workbench-app` 通过。
- `scripts/quality_metrics` 对 app 的 FN 违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

8 个长函数全部提取为私有辅助函数，未新增公共 API，未改 UI 顺序、事件时序、错误文案或测试断言：

| 原函数 | 行数 | 私有辅助 |
|---|---:|---|
| `sync_ports_from_workbench` | 68 | `merge_workbench_ports` (31) |
| `observe_application` | 56 | `bus_rates` (29) |
| `tick_periodic_send` | 54 | `spawn_periodic_send` (68) |
| `tick_update_desktop` | 29 | `restart_for_update` (45)、`harvest_update_results` (65) |
| `shared_send_panel_body` | 68 | `apply_send_actions` (54) |
| `ui_contribution_item` | 62 | `ui_contribution_progress` (46) |
| `draw_update_icon` | 37 | `draw_update_available` (51) |
| `top_bar` | 69 | `top_bar_reconnect_status` (28)、`handle_serial_top_bar_action` (34) |

验证：

- `crates/app/src` 内 FN>80 为 0；8 个文件生产行均 ≤ 基线（commands 737、perf 196、periodic_send 153、update 274、bottom_panel 200、contributions 344、status_bar 371、top_bar 154）。
- 编辑文件 `rustfmt --check` 通过；未新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、`#[allow]`。
- `cargo test -p hardware-workbench-app --no-fail-fast` 全绿：29 单测 + 18 架构 + 6 安装器 + 3 lint + 13 manifest + 2 插件重启 + 5 重连 + 2 启动顺序。

