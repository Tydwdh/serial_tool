# Ticket 01: 移除插件动态面板（chart/gauge/attitude/table/form/terminal）与冗余插件

Status: closed
Assignee: Antigravity
Blocked by: none

## 目标

移除所有插件动态面板状态、渲染、协议枚举与仅服务于动态面板/文件 Shell 的插件，仅保留 `gcode-sender` 所需插件能力（commands / settings / ui contributions / serial / task / dialog / fs / config / bus / log / commands）。

## 范围

1. `crates/app`: 删除 `src/dynamic/`，移除 `PanelKind::Plugin(u64)`、`PendingFileDialog::Form`、`try_file_browse` 与相关 Dock/焦点代码，并确保历史布局迁移与 `DockTree::sanitized()` 安全跳过旧配置里的 `"plugin"` 条目。
2. `crates/core` / `crates/application`: 清理 `UI_PANEL_*`、`UI_FORM_*`、`UI_TABLE_*`、`UI_TERMINAL_*`、`PROTOCOL_PID_SAMPLE`、`PROTOCOL_IMU_ATTITUDE`、`PluginPanelContributionView` 与 `UiEventSubscriptions::file_browse`。
3. `crates/extension` / `crates/lua_host`: 清理 `contributes.panels`、`PANEL_KINDS`、`api/shell*` 及 `create_*`/`table_*`/`form*`/`terminal_*` 等面板 API；保留 `set_contribution_value`、`set_status` 与 `SerialPluginScenarioRunner`。
4. `plugins/` & `plugin-marketplace/`: 保留 `gcode-sender`，删除 `demo.widget-showcase`、`template.serial-chart`、`template.hello`、`template.file-tool`、`serial-shell` 及 `registry.json` 对应过期条目；让 `bundled_plugins.rs` 与 `serial_scenario.rs` 覆盖 `gcode-sender`！

## 验收

- `cargo test --workspace --all-targets` 绿，`gcode-sender` 全部菜单/进度/设置/命令功能工作正常。

## Comments
