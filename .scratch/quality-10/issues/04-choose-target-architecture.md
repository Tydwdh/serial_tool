# 确定目标 workspace 架构

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [定义 10/10 评分卡与术语](01-define-scorecard.md), [锁定产品行为与兼容契约](02-lock-product-contract.md), [盘点当前行为、测试与资产基线](03-baseline-inventory.md)
Blocks: [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [决定 egui_tiles 的最终归属](08-decide-egui-tiles.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

在[定义 10/10 评分卡与术语](01-define-scorecard.md)、[锁定产品行为与兼容契约](02-lock-product-contract.md)、[盘点当前行为、测试与资产基线](03-baseline-inventory.md)的约束下，定义新 workspace 的 crate 拓扑、依赖方向、模块边界与数据流。必须回答：

- 保留 13 个 crate，还是拆分/合并？每个 crate 的一句话职责是什么？
- `panels` 20.7k 行如何拆？UI kit、内置面板、动态面板、dock 模型、主题、表格/虚拟列表各归哪里？
- `application` 与 `app` 的边界如何重画？`Workbench` 宽 facade 如何收窄为命令/查询/服务入口？
- `transport` 如何拆 manager、network、windows overlapped IO、virtual serial、错误翻译、事件构造？
- `lua_host` 如何拆 runtime、sandbox、event loop、timers、tasks、`ctx.*`、convert？
- `extension` / `marketplace` / `updater` 如何拆，才能各自 ≤800 行文件？
- 单一真相源如何保持：`AppCommand`、`send_plan`、`DataBus`、`TransportView`、插件权限表。
- 目标架构的允许/禁止依赖表，以及对应的架构守卫测试放在哪里。

产出：目标模块图、crate 职责表、依赖规则、现状→目标映射、需要新增/替代的 ADR。不要直接写实现。

## Acceptance

- 每个现状模块都有目标归属，没有“其它”垃圾抽屉。
- 依赖规则可写成自动化测试。
- 目标架构能直接指导 bootstrap 与移植顺序。
- 与 ADR-0001..0004 的冲突已显式处理。

## Comments

-

## Resolution

关闭于 2026-11-28。目标架构写入 [`target-architecture.md`](../target-architecture.md)，决策记录为 [ADR-0005](../../../docs/adr/0005-in-place-module-rewrite.md)。

决定：

- 保留现有 13 个 crate 的拓扑与依赖方向；不新建 workspace。
- 模块级重写：按 `target-architecture.md` 拆分 11 个 >800 行生产文件、提取 44 个 ≥80 行自有函数；公共 `pub use` 路径尽量保持。
- 不制造 pass-through 模块；每个新模块保持小而深的接口，调用方仍经 `Workbench`/`PanelManager`/`PluginManager`/`TransportManager` 等现有入口。
- 最终一次大爆炸切换发布；拆分、测试、兼容验证在长分支完成。
- 原始“全仓重写”选择被 ADR-0005 取代：基线显示 crate 边界无环、问题集中在文件/函数规模，全仓重写会丢 686 个测试、4 份 ADR、AOCI 与兼容资产。
- `vendor/egui_tiles` 保留 0.16.0 fork；补丁登记与 P1 删除已由[决定 egui_tiles 的最终归属](08-decide-egui-tiles.md)完成。
