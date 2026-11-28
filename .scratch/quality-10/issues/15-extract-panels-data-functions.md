# 提取 tool-panels 数据面板长函数

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: panels-data
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B3：

- 提取 >80 行函数：`sender::history_popup`、`sender::render_actions`、`gauge::paint`、`chart::paint_hover`、`dynamic::ingest::ingest`、`dynamic::ingest::create_from_event`、`dynamic::schema::parse_fields`、`plugin_settings::plugin_setting_field_ui`。
- 按渲染/历史/交互/解析拆分私有函数；不新增公共 API。
- 不修改 `crates/panels/src/lib.rs`；不改 `manager.rs`/`plugins.rs`/`serial.rs`（由[拆分 tool-panels 布局与管理](14-split-panels-layout.md)负责）。

## Acceptance

- 上述函数 ≤80 行；相关文件生产行不增加。
- `cargo test -p tool-panels` 通过；UI smoke/性能诊断不回归。
- `scripts/quality_metrics` 对 panel 数据文件的 FN 违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

按目标架构完成 8 个长函数的私有拆分，未新增公共 API：

| 函数 | 拆分后行数 |
|---|---|
| `sender::history_popup` | 24 |
| `sender::render_actions` | 21 |
| `gauge::GaugePanel::paint` | 11 |
| `chart::paint_hover` | 19 |
| `dynamic::ingest::ingest` | 9 |
| `dynamic::ingest::create_from_event` | 51 |
| `dynamic::schema::parse_fields` | 11 |
| `plugin_settings::plugin_setting_field_ui` | 21 |

实现放在现有文件旁边的私有子模块（`sender/actions.rs`、`sender/history.rs`、
`gauge/draw.rs`、`chart/hover.rs`、`dynamic/ingest/events.rs`、
`dynamic/schema/field.rs`、`plugin_settings/field.rs`），入口函数与公共路径保持不变；
测试留在原模块。原有文件生产行均下降：

| 文件 | 之前 | 之后 |
|---|---|---|
| `sender.rs` | 742 | 446 |
| `gauge.rs` | 490 | 360 |
| `chart.rs` | 520 | 459 |
| `dynamic/ingest.rs` | 453 | 21 |
| `dynamic/schema.rs` | 281 | 190 |
| `plugin_settings.rs` | 227 | 82 |

验证：`cargo test -p tool-panels` → `221 passed; 0 failed; 1 ignored`。
`scripts/quality_metrics` 的 FN 上限 80 与文件上限 800 对上述文件（含新子模块）均无违规；
未新增 `unwrap`/`expect`/`panic!`、TODO/FIXME 或 `allow`。
