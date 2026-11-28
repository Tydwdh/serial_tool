# 锁定产品行为与兼容契约

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: -
Blocks: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [确定大爆炸切换、回滚与发布策略](06-choose-cutover-strategy.md), [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

全仓重写不得静默改变什么？逐项给出「保持 / 允许变化 / 需要迁移」三态，并说明验证方式。至少覆盖：

- 插件契约：`api_version` 0.1、`plugin.json` schema、权限白名单、`contributes`、`live`、Lua `ctx.*` 行为。
- 配置契约：`workspace.json` schema v2、插件配置、profile、损坏隔离与备份。
- 发布契约：`update.json`、pinned SHA256、marketplace `registry.json` 与版本化 zip URL、安装器、`.deb`。
- 产品行为：单窗口单活动连接、切换端口清空接收区、自动重连、网络串口（Moonraker/Klipper）、终端/日志/发送器/设备面板。
- 用户可见文案：被测试钉住的中文错误串、诊断、状态栏通知。
- CLI 与平台：`--check-update-once`、`--apply-pending-update`、Windows/Linux 路径与数据目录。
- 内部 API：crate 公开类型、DTO、命令/任务/事件名；哪些可以随重写改变。

产出：兼容性矩阵 + 「禁止回归」清单 + 每项的验证命令或测试归属。

## Acceptance

- 每个用户可见契约都有明确三态，没有“到时候再说”。
- 允许变化项有迁移/通知方案。
- 兼容性矩阵能直接约束[确定目标 workspace 架构](04-choose-target-architecture.md)与[确定重写测试与验证策略](05-choose-test-strategy.md)。

## Comments

-

## Resolution

关闭于 2026-11-28。兼容性矩阵写入 `docs/compatibility.md`。

决定：

- 插件 API 0.1、`plugin.json` 字段、权限与 `ctx.*` 全部保持；内部宿主实现允许重写。
- `workspace.json` schema v2 保持；`version` 历史键、`custom_theme_path` 迁移、损坏隔离、未来版本只读全部保留；删除/重命名字段必须升版本并迁移。
- `update.json`、pinned SHA256、市场 registry 字段与下载 URL 形状保持；重写可发 3.0.0。
- 单窗口单活动连接、自动重连、本地/网络/虚拟串口、终端/日志/发送器/设备行为保持；视觉与内部命令名可变化。
- CLI `--check-update-once`、`--apply-pending-update <exe>`、app_id `hardware-workbench` 保持；Windows/Linux 继续支持。
- 被测试逐字钉住的错误串与插件诊断 code 保持；内部日志文案可变化。
- 内部 crate API 明确不承诺兼容。
