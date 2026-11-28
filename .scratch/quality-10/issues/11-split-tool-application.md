# 拆分 tool-application

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: workbench-split
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B1 的 application 部分：

- 把 `crates/application/src/workbench.rs`（1175 生产行）拆为 `workbench/mod.rs`、`query.rs`、`command.rs`、`plugin.rs`、`task.rs`、`export.rs`、`events.rs`，公共 `Workbench`/`EventSink`/`TransportEndpoint`/`UiEventSubscriptions`/`ApplicationConfig` 路径保持不变。
- 把 `crates/application/src/service/terminal_store.rs` 的 `ingest`（139 行）拆为编排 + 行/块/裁剪/导出私有函数。
- 不改变行为、公共入口、测试断言；不新增公共 API。app 的长函数由[提取 app 长函数](13-extract-app-long-functions.md)负责，不在此票范围。

## Acceptance

- `workbench.rs` 与 `terminal_store.rs` 生产行 ≤800，函数 ≤80。
- `cargo test -p tool-application`、`cargo test -p tool-application --test headless`、架构测试通过。
- `scripts/quality_metrics` 对 application 的违规减少，不新增。
- 所有现有测试保留；只更新路径/导入。


## Comments

-

## Resolution

`crates/application/src/workbench.rs`（1175 行）已拆为 `workbench/`：

| 文件 | 行数 | 职责 |
|---|---|---|
| `workbench/mod.rs` | 155 | `ApplicationConfig`、`Workbench` 字段/构造、传输生命周期入口、共享 `pending`/`network_config_matches` |
| `workbench/query.rs` | 114 | 只读 DTO 投影（transport/plugins/tasks/perf） |
| `workbench/command.rs` | 581 | `dispatch`、`CommandEffects` 实现、命令副作用 |
| `workbench/plugin.rs` | 132 | 插件生命周期、设置、扫描任务、文件授权 |
| `workbench/task.rs` | 77 | 任务事件落账、完成/失败/取消处理 |
| `workbench/export.rs` | 72 | 文件导出任务与落盘 |
| `workbench/events.rs` | 147 | `EventSink`、`TransportEndpoint`、`UiEventSubscriptions`、事件发布/订阅 |

公共路径保持不变：`ApplicationConfig` 仍在 `workbench`，其余四个类型由 `mod.rs` 的
`pub use events::{EventSink, TransportEndpoint, UiEventSubscriptions}` 重导出；`lib.rs`
的 `pub use workbench::{...}` 未改。无行为、DTO 或错误文案变更；`Workbench` 字段仍为私有，
子模块通过父子模块可见性访问。`tests/transport_error_sites.rs` 只把 `include_str!` 指向
新落点 `src/workbench/command.rs`（三个被钉函数都在该模块）。

`service/terminal_store.rs::ingest`（139 行）拆为编排（约 46 行）+ 私有助手：
`continuation_for_event`、`finalize_idle_live`、`append_event_bytes`、`live_bytes_len`、
`seal_finished_block`，以及无状态的 `next_newline_at`/`block_take`；`trim_to_limit` 与
`iter_after` 保持不变。`ingest` 行为与行/块切分、裁剪、导出游标语义不变。

验证：`cargo test -p tool-application` 通过（lib 21 + architecture 18 + headless 22 +
transport_error_sites 1，共 62）。所有触及文件 ≤800 生产行，所有函数 ≤80 行，未新增
`unwrap`/`expect`/`panic!`/`TODO`/`allow`。

