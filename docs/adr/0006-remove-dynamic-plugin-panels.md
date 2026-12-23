# 移除插件动态面板、文件 Shell 与演示/图表模板，仅保留命令行工具扩展

日期：2026-12-24

## 决策

- 移除全部插件动态面板系统（`chart` / `gauge` / `attitude` / `table` / `form` / `terminal`），包括：
  - `crates/app/src/dynamic/` 与 `PanelKind::Plugin(u64)`；
  - `crates/core` 的 `UI_PANEL_*` / `UI_FORM_*` / `UI_TABLE_*` / `UI_TERMINAL_*` / `PROTOCOL_PID_SAMPLE` / `PROTOCOL_IMU_ATTITUDE` 常量；
  - `crates/extension` 的 `contributes.panels` 校验与发布逻辑、`PANEL_KINDS` 枚举、`plugins/plugin.schema.json` 中的 `panelContribution`；
  - `crates/lua_host` 的面板创建/表单/表格/动态终端 API（保留 `ctx.ui.set_contribution_value` 与 `ctx.ui.set_status`）以及未接入的孤立 `src/api/shell*` 实现；
  - 已弃用的插件包：`plugins/demo.widget-showcase`、`plugins/template.serial-chart`、`plugins/template.hello`、`plugins/template.file-tool`、`plugins/serial-shell`，以及市场中除 `gcode-sender` 外的对应条目与 zip 产物。
- 保留 `gcode-sender` 及全部非面板插件能力：`contributes.commands`、`contributes.settings`、`contributes.ui`（`send.toolbar` / `top_bar.*` / `status_bar.*`）、`ctx.bus` / `ctx.serial` / `ctx.task` / `ctx.config` / `ctx.dialog` / `ctx.fs` / `ctx.commands` / `ctx.ui.set_contribution_value` / `ctx.ui.set_status`、`SerialPluginScenarioRunner`。
- 原生串口控制台需求由内置一等 Dock 面板 `PanelKind::Ssh`（含串口控制台模式）统一承担。

## 与既有 ADR 的关系

- 本决定经维护者明确确认，部分替代 [0003-keep-marketplace-and-templates.md](0003-keep-marketplace-and-templates.md) 中“保留 `plugins/template.*` 与演示市场条目”的约定，并替代 [0004-remove-recording-and-replay.md](0004-remove-recording-and-replay.md) 中“保留 `ChartPanel` 供 Lua 插件使用”的条款。

## 后果

- 历史 `workspace.json` / `gpui-workspace.json` 中若残留 `PanelKind::Plugin` 标签，读取清理逻辑自动忽略并保持启动不报错。
- 若第三方插件声明 `contributes.panels`，需从协议层面明确同步更新 `docs/compatibility.md`（已从协议与架构契约中下线）。
