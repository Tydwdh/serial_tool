# Ticket 02: 统一 UI 控件体系、专业表单组件与精细滚动条

Status: closed
Assignee: Antigravity
Blocked by: [01-remove-dynamic-plugin-panels.md](01-remove-dynamic-plugin-panels.md)

## 目标

完善 `tool-ui` 组件库并统一全应用高频率表单控件与滚动条体验，替换零散拼接按钮。

## 范围

1. `crates/ui`: 新增 `segmented_control`、`toggle_switch`、`stepper`、`slider`（可拖拽/点击滑块）与 `empty_state_with_action`；拆分模块控制每个文件 ≤800 生产行。
2. `crates/app`:
   - 抽取共享精细滚动条组件 `app/scrollbar.rs`：静止 4px、悬停/拖拽 7px、轨道背板、以及 Terminal/Logs 搜索命中刻度标记（tick markers），统一替换 Terminal、Logs、SSH Terminal 与 Sender History 滚动条；
   - 在插件弹层、Terminal 模式/筛选条与设置数值项应用 `segmented_control`、`toggle_switch`、`stepper` 与 `slider`。

## 验收

- 所有新组件带单测，且 `quality_metrics --check` 0 违规。

## Comments
