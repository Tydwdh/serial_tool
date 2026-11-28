# 确定大爆炸切换、回滚与发布策略

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [锁定产品行为与兼容契约](02-lock-product-contract.md), [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md)
Blocks: [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

一次切换如何不把现有用户置于不可恢复状态？决定：

- 分支与冻结：长期重写分支、`main` 冻结范围、并行 session 的写权限。
- 版本与渠道：是否升 3.0.0、portable/installer/.deb 的发布顺序、beta/预览渠道。
- `update.json` 与 pinned SHA256：旧客户端如何收到新版本，失败如何回滚。
- 配置与数据迁移：`workspace.json` v2、插件配置、主题、布局、更新缓存。
- 插件兼容：API 0.1 是否保持；不兼容插件的诊断与市场版本策略。
- 安装器与卸载范围：`hardware-workbench` 与 `HardwareWorkbench` 两个目录、Linux 数据目录。
- 回滚：保留旧二进制/旧包、回滚触发条件、用户通知模板。
- Windows/Linux 验证矩阵与 cutover 当天的 go/no-go 检查表。

产出：cutover checklist、回滚剧本、发布/版本决策、用户通知草案。

## Acceptance

- 每一步都有可执行的验证命令与失败处理。
- 旧版本用户能升级；升级失败能回到可用版本。
- 安装器、更新器、市场 URL 的契约不变或已有迁移方案。

## Comments

-

## Resolution

关闭于 2026-11-28。策略写入 [`cutover.md`](../cutover.md)。

- 目标版本 3.0.0；长分支 `quality-10`，`main` 保持可发布；最终一次合并。
- `workspace.json` v2、插件 API 0.1、市场/更新 URL、app_id、Windows/Linux 支持保持；不新增必填配置。
- Cutover：全量 Windows/Linux 门禁 → 手工 smoke → 合并 → tag `v3.0.0` → CI 打包 → 用上传 zip 生成 `update.json` 并双重 SHA 对账 → 发布后 24h 观察。
- 回滚：保留 `v2.0.0` tag/zip；优先 3.0.1 修复；必要时 `update.json` 回指 v2.0.0。
- Go/No-Go：30 条评分卡 + CI + 安装器/.deb + 兼容禁止回归清单；任一红即不发布。
