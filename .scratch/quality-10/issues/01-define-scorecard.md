# 定义 10/10 评分卡与术语

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: -
Blocks: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [决定 egui_tiles 的最终归属](08-decide-egui-tiles.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

把「结构」「局部可读性」「整体」变成可重复评审的项目术语，并产出 3×10 条二元门禁。必须锁定：

- 生产文件行数上限：默认 ≤800 行；明确排除项（`tests/`、`vendor/`、生成文件、纯数据文件）。
- 函数行数上限：默认 ≤80 行；明确如何计数，是否排除 UI 渲染闭包与 `match` 表。
- 生产代码 `unwrap`/`expect`/`panic!` 策略：允许的 invariant 例外、注释要求、检测命令。
- `TODO`/`FIXME`/`#[allow]` 策略：是否允许、上限、登记位置。
- crate 边界、依赖方向、单一真相源、架构守卫的验收方式。
- 文档、ADR、AOCI、GLOSSARY、CI/平台矩阵、性能与 UI 帧预算如何计分。
- 每条门禁的证据与复现命令；评审时如何在 30 分钟内独立打分。
- 计分规则：三轴各 10 条门禁，全部通过才是 10；总分取最弱轴，不允许平均分掩盖短板。

产出：`GLOSSARY.md` 术语条目 + 一份评分卡（建议 `docs/quality-scorecard.md`）+ 可复制的评分模板。

## Acceptance

- 每条门禁都有检查命令或明确的人工检查步骤。
- 维护者能在 30 分钟内独立给三轴打分，结果可复现。
- 术语进入 `GLOSSARY.md`，后续评审不再使用主观“感觉”分。
- 评分卡能同时用于当前 workspace 与新 workspace。

## Comments

-

## Resolution

关闭于 2026-11-28。采用 3×10 二元门禁，按最弱轴计分，不允许平均分抵消短板。门禁与证据写入 `docs/quality-scorecard.md`；术语写入 `GLOSSARY.md` 的「质量评审」节。

关键口径：

- 生产代码 = `crates/*/src/**/*.rs` 中 `#[cfg(test)]` 模块之前的代码；排除 `tests/`、`vendor/`、生成文件。
- 生产文件 ≤800 生产行；生产函数 ≤80 行；嵌套 ≤4 层。
- 生产代码零 `unwrap`/`expect`/`panic!`，例外必须登记并引用 id。
- `TODO`/`FIXME` 零；`#[allow]` 只允许 `lint_exemptions` 清单中的条目。
- 结构、局部可读性、整体各 10 条；综合取最弱轴。
- 例外登记在评分卡「例外登记」表；有未关闭例外时对应门禁为 Fail。

后续：S4/S5 的自动测量脚本由[确定重写测试与验证策略](05-choose-test-strategy.md)产出；在脚本落地前用评审记录 + 等价静态检查作为证据。
