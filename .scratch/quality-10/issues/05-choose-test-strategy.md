# 确定重写测试与验证策略

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [定义 10/10 评分卡与术语](01-define-scorecard.md), [锁定产品行为与兼容契约](02-lock-product-contract.md), [确定目标 workspace 架构](04-choose-target-architecture.md)
Blocks: [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

全仓重写如何重建信心？决定：

- 哪些测试原样移植、哪些按契约重写、哪些删除、哪些新增。
- 架构守卫、headless 契约、虚拟串口场景、插件场景、UI smoke、安装器/更新器测试的归属。
- Windows/Linux CI 矩阵、fmt/clippy/test 门禁、性能压力与 UI 帧预算。
- 大爆炸切换前必须存在的“行为基线”证据：命令/事件追踪、配置兼容、插件兼容、打包验证。
- 如何避免把“等待 N 毫秒后断言”当同步手段；如何证明测试会红。
- 每个执行阶段的绿门禁，以及最终 10/10 的证据包。

产出：测试金字塔/矩阵、迁移清单、CI 命令、每个阶段的门禁。

## Acceptance

- 每类现有资产都有移植/重写/删除归属。
- 不依赖不稳定的时序断言；关键契约有确定性测试。
- 大爆炸前能在旧 workspace 与新 workspace 之间做对照验证。

## Comments

-

## Resolution

关闭于 2026-11-28。策略写入 [`test-strategy.md`](../test-strategy.md)。

- 686 个测试全部保留；移动文件时只更新路径/导入，不删除断言。
- 22 个 headless 契约、16 个架构/安装器/启动/重连/交接、文案测试、场景/G-code 端到端保持。
- 8 个 UI smoke 保留，新增启动、dock 持久化、插件面板 3 个最小 smoke。
- `ExpectNoTx` 改为记录步骤开始 `latest_event_id`、只统计之后的事件；取消用例改为终止标记 + `Drain`，不用固定 sleep。
- CI 增加 `quality_metrics --check`、fmt、clippy、全量测试、ignored 压力、`cargo test -p egui_tiles`。
- 7 个 ignored 保持显式；2 个结构压力进 CI，5 个计时单独跑。
- 分阶段验证：单 crate → 调用方 → 全工作区 → 发布前；不中途跑全量。
