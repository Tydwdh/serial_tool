# 定义大爆炸执行切片与 go/no-go

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [决定 egui_tiles 的最终归属](08-decide-egui-tiles.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md)
Blocks: -
Created: 2026-11-28

## Question

把目标架构落成可执行的大爆炸计划。决定：

- 工作流/分支：长期分支、子分支、并行 workstream 的写权限与合并顺序。
- 执行顺序：bootstrap → core/databus → transport → application → panels → plugins → marketplace/updater → app shell → cutover。
- 每个阶段的输入/输出、绿门禁、回滚点、可并行的切片。
- 谁在何时做 go/no-go；判据如何引用[定义 10/10 评分卡与术语](01-define-scorecard.md)与[确定重写测试与验证策略](05-choose-test-strategy.md)的证据。
- 需要新建哪些 `wayfinder:task` 执行票；每票的验收与依赖。
- 大爆炸当天/之后的观察窗口、回滚触发条件、用户通知。

产出：执行票清单与依赖图、关键路径、冻结窗口、go/no-go 检查表。本票不直接写代码。

## Acceptance

- 执行票可被不同 session 独立领取，不产生共享文件冲突。
- 每个阶段都有可观察的绿门禁与回滚点。
- go/no-go 判据与 10/10 评分卡一致。

## Comments

-

## Resolution

关闭于 2026-11-28。执行计划写入 [`execution-plan.md`](../execution-plan.md)。

- B1 先做 `tool-application` + app 长函数；B2/B3 拆 panels；B4 transport；B5 lua_host；B6 extension/updater；B7 known-gaps/文档；B8 全量验证/cutover。
- 每批只改自己的文件；公共路径用 `pub use` 保持；跨 crate 接口变化由主 session 合并验证。
- 每批门禁：check、该 crate + 调用方测试、quality_metrics 违规下降、fmt、无新增 panic/TODO/allow。
- 最终 Go/No-Go 与 30 条评分卡、CI、安装器/.deb、update.json、AOCI、手工 smoke 绑定。
- 第一批执行票：[拆分 tool-application 与 app 长函数](11-split-tool-application.md)。
