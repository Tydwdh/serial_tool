# 规划文档、ADR 与 AOCI 重建

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [定义 10/10 评分卡与术语](01-define-scorecard.md), [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [决定 egui_tiles 的最终归属](08-decide-egui-tiles.md)
Blocks: [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

重写后如何让文档描述新 workspace，而不是旧结构？决定：

- `GLOSSARY.md`：新术语、废弃术语、评分术语。
- `docs/ARCHITECTURE.md`：目标分层、命令/数据流、线程模型、测试策略。
- `docs/known-gaps.md`：哪些条目关闭、哪些保留、哪些随重写失效。
- ADR：保留 0001-0004；新增/替代哪些决策；何时写。
- AOCI：何时重新 bootstrap/生成，旧索引如何失效，`.aoci` 资产如何迁移。
- `CHANGELOG.md`、`docs/releases/`、`docs/plugins/`、README 的更新顺序。
- 文档与代码的同步门禁：如何防止再次出现“文档描述旧 workspace”。

产出：文档重建清单、责任顺序、cutover 前后各做什么、验收命令。

## Acceptance

- 每份现有文档有“保留/重写/删除”归属。
- AOCI 索引已于 2026-11-28 移除，不再纳入门禁。
- 文档门禁能进入 10/10 评分卡。

## Comments

-

## Resolution

关闭于 2026-11-28。计划写入 [`docs-rebuild.md`](../docs-rebuild.md)。

- 代码稳定后统一改文档：README、ARCHITECTURE、GLOSSARY、known-gaps、compatibility、quality-scorecard、插件文档、RELEASE/INSTALLER/performance。
- 修正已确认漂移：schema v1→v2、`.backup` 承诺与实现、性能日志无 sink、recorder 残留、marketplace README 的 Web 叙述、crate/测试计数、lua-api `args`、`enabled_plugins` 语义。
- 7 条 known-gaps 逐条关闭/保留；补登 baseline §7.2 #8-#12；改名同步源码/CI。
- ADR-0001..0004 保持；ADR-0005 已新增；不重写历史。
- AOCI 索引已于 2026-11-28 移除；`vendor/` 继续排除，补丁由 `PATCHES.md` 登记。
- 文档门禁：链接可开、无过期 Web/Recorder 叙述、Cargo/schema/测试命令一致、生成物同步测试通过。
