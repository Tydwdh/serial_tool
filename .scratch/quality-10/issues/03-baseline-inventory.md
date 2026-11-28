# 盘点当前行为、测试与资产基线

Labels: wayfinder:research
Status: closed
Type: wayfinder:research
Assignee: research
Blocked by: -
Blocks: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md)
Created: 2026-11-28

## Question

为重写建立事实基线，不改代码、不替维护者做决策。产出：

- 13 个 crate 的职责、公开 API、依赖方向、模块入口。
- `AppCommand` / `TaskKind` / `AppEvent` / `DataBus` topic / DTO 的完整清单。
- 插件契约：`plugin.json` 字段、权限、`ctx.*` API、场景 DSL、市场索引。
- 配置与持久化：`workspace.json` v2、插件配置、布局/主题、更新缓存。
- 测试资产：680 个测试的分布、架构守卫、headless 契约、场景测试、UI smoke、性能压力。
- 4 份 ADR、`docs/known-gaps.md`、`CHANGELOG` 中仍未关闭的行为约束。
- 发布链路：CI、安装器、`.deb`、`update.json`、vendor 补丁、AOCI 索引。
- 每个文件/函数热点与目标重写时需要保留或替代的资产。

输出到 `.scratch/quality-10/research/baseline.md`。本地 tracker 未授权远程写：不建 `research/*` 分支、不 push。研究结论只陈述事实，不写“应该怎么改”。

## Acceptance

- [确定目标 workspace 架构](04-choose-target-architecture.md)、[确定重写测试与验证策略](05-choose-test-strategy.md)、[确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md)、[规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md)可以直接引用该清单，不需要重新翻全仓。
- 每个现有测试、ADR、known-gap 都有归属或明确标记为“待决策”。
- 插件、配置、发布三类契约不遗漏。

## Resolution

关闭于 2026-11-28。事实基线写入 [research/baseline.md](../research/baseline.md)。

关键实测：13 个 crate + `vendor/egui_tiles`；`crates/*/src` 52,516 行，其中生产 34,754 行（评分卡口径）、内联测试 17,762 行；集成测试 5,855 行。测试属性 **686**（581 单元 + 105 集成；7 个 `#[ignore]`），按 crate 与集成文件逐一归属到 ticket 05；4 份 ADR 全部保留、无替代；known-gaps 7 条逐条给出归属/未关闭状态，另登记 5 条未入册缺口。插件 API 0.1 / `plugin.json` / 11 项权限 / `ctx.*` / 场景 DSL / 市场索引、`workspace.json` v2 / 布局 / 主题 / 更新缓存、CI / 便携包 / Inno / `.deb` / `update.json` / vendor 补丁 / AOCI 均已覆盖。

热点按评分卡口径为 11 个生产文件 >800 行（19 个文件总行 >800），生产函数 ≥80 行为 48 个（其中 4 个属 vendor，44 个为自有代码），每个热点已标「替代 / unknown(08)」。与 map 的偏差（52.7k/19/44/680）已在报告 §0 纠正；未核项（当前测试全绿、CI 状态、发布 zip 的 pinned SHA、实际性能、Windows 运行时行为）集中列在 §10 标为 unknown。

## Comments

-
