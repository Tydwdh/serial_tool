# 质量 10/10 改造地图

Labels: wayfinder:map
Status: open
Created: 2026-11-28
Tracker: local-markdown

## Destination

在现有 13-crate workspace 内完成模块级重写，最终用一次大爆炸切换发布 10/10 版本；产品行为、插件 API 0.1、`workspace.json` v2、marketplace/update 契约不回归。三轴评分卡（结构、局部可读性、整体）全部达到 10/10：每轴 10 条二元门禁全过，按最弱轴计分。

## Notes

- 本 effort 明确包含执行，覆盖 wayfinder 默认的“只决策”；地图最终要产出可执行的执行票与切换计划。
- 用户已锁定：
  - 硬预算：生产文件 ≤800 行、函数 ≤80 行（精确口径由[定义 10/10 评分卡与术语](issues/01-define-scorecard.md)定义）。
  - 三轴评分卡，按最弱轴计分；三轴都 10 才算 10/10。
  - 全范围：仓库自有代码、known-gaps、`vendor/egui_tiles` 都纳入。
  - 允许模块级重写，并接受最终大爆炸切换。原始选择是全仓重写；基线后改为模块级重写（ADR-0005），质量目标与兼容契约不变。
- 风险已登记：模块级重写仍可能改变公共路径、线程时序或 UI 帧预算。每个决策/执行票必须显式处理测试、ADR、AOCI 与兼容迁移，不允许静默丢失。
- 既有约束：ADR-0001（删除 Web 版）、ADR-0002（单一 native 组合根）、ADR-0003（保留市场与模板）、ADR-0004（删除录制/回放、单端口）仍然有效；ADR-0005 决定保留 crate 拓扑、做模块级重写。
- 当前证据（基线实测）：生产代码 34,754 行 / 13 个 crate + `vendor/egui_tiles`；11 个生产文件 >800 行；44 个自有函数 ≥80 行；686 个测试；`panels` 生产 11,451 行；依赖方向无环。`vendor/egui_tiles` 4,150 生产行，补丁登记在 `PATCHES.md`。
- 本仓 tracker 没有原生 label/blocking/assignee。本地图约定：
  - `Labels:` 表达 `wayfinder:*` 标签。
  - `Status: open|claimed|closed`；`Assignee:` 即 claim。
  - `Blocked by:` 用同目录相对路径表达 blocking；`Blocks:` 是反向索引。
  - frontier = `issues/*.md` 中 `Status: open`、`Assignee` 为空、且所有 blocker 已 `closed` 的票。
- 每 session 只处理一个非 research 票；research 票可并行。
- 研究产物放 `.scratch/quality-10/research/`；未获远程写授权，不建 `research/*` 分支、不 push。
- 相关技能：`grilling`、`domain-modeling`、`codebase-design`、`tdd`、`writing-for-agents`。
- 评分术语“结构”“局部可读性”“整体”在[定义 10/10 评分卡与术语](issues/01-define-scorecard.md)关闭前没有权威定义，不得用主观感觉代替。

## Decisions so far

- [定义 10/10 评分卡与术语](issues/01-define-scorecard.md)：三轴各 10 条二元门禁，按最弱轴计分；口径落入 `docs/quality-scorecard.md` 与 `GLOSSARY.md`。
- [锁定产品行为与兼容契约](issues/02-lock-product-contract.md)：插件 API 0.1、配置 v2、发布/市场/CLI 与核心产品行为保持；矩阵见 `docs/compatibility.md`，内部 crate API 不承诺兼容。
- [盘点当前行为、测试与资产基线](issues/03-baseline-inventory.md)：生产 34,754 行、686 测试、11 个 >800 文件、44 个自有 ≥80 函数、7 条 known-gaps + 5 条未登记缺口。
- [研究 egui_tiles 上游与本地补丁](issues/07-research-egui-tiles.md)：P0-P6、338+/43-、上游四个版本均无；P1 是死钩子。
- [确定目标 workspace 架构](issues/04-choose-target-architecture.md)：保留 13-crate 拓扑，做模块级重写；目标模块图见 `target-architecture.md`，决策见 ADR-0005。
- [决定 egui_tiles 的最终归属](issues/08-decide-egui-tiles.md)：保留 0.16.0 fork，删除 P1，补丁登记进 `vendor/egui_tiles/PATCHES.md`；不升级 0.18、不换 dock 库。
- [确定重写测试与验证策略](issues/05-choose-test-strategy.md)：686 测试全保留；`ExpectNoTx` 改事件 id + 终止标记；CI 加质量门禁；形状守卫重写不删。
- [确定大爆炸切换、回滚与发布策略](issues/06-choose-cutover-strategy.md)：3.0.0、`quality-10` 长分支、最终一次合并；保留 v2.0.0 回滚；Go/No-Go 绑定 30 条门禁。
- [规划文档、ADR 与 AOCI 重建](issues/09-plan-docs-adr-aoci.md)：代码稳定后统一修正文档漂移；7+5 条缺口逐条归属；cutover 后重生成 AOCI。
- [定义大爆炸执行切片与 go/no-go](issues/10-define-execution-slices.md)：B1 application/app → panels → transport → lua_host → extension/updater → gaps/docs → 全量 cutover。

## Not yet specified

- Linux app clippy 的 `-D warnings` 缺口（O2）：需要补 updater cfg 或让 Linux 启用更新器。
- AOCI 索引重建（O5）：本会话无 AOCI 工具，cutover 后重生成。
- Inno Setup 安装器与 Ubuntu `.deb` 构建（O8）；release 二进制已构建。
- 外部依赖漏洞扫描（O9）；`cargo audit` 未运行。
- `vendor/egui_tiles` 的 P0/P3/P4/P6 回归测试具体形态；P2/P5 已有测试。
- 3.0.0 发布说明与用户通知的最终措辞。

## Out of scope

- 新增产品功能；只有为保持现有行为所必需的改动才进入范围。
- macOS 支持。
- 除 `vendor/egui_tiles` 外的第三方依赖重写。
- 与可读性/结构无关的视觉重设计。
- 改变既定产品决策：单一 native 组合根、单窗口单活动连接、保留插件市场与模板插件。
- 重写 git 历史或删除 `v1.3.2` 等历史 tag。
