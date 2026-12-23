# 精简插件面板与 GPUI 视觉/交互全面升级 (`visual-polish`)

## 背景与目标

根据维护者明确的产品聚焦决定（只保留 `gcode-sender` 工具栏/命令/设置插件生态与原生工作台核心，移除多余的插件动态面板系统并全面打磨 GPUI 视觉与交互品质）：

1. **彻底精简插件动态面板（Ticket 01）**：
   - 移除 `chart` / `gauge` / `attitude` / `table` / `form` / `terminal` 动态面板、`PanelKind::Plugin`、未接线的 `lua_host/src/api/shell*`、`serial-shell` 与演示/模板插件及对应市场产物，保留 `gcode-sender` 全套能力。
   - 按 `docs/agents/domain.md` 新增 `ADR-0006` 显式说明对 `ADR-0003` / `ADR-0004` 的更新，并同步 `compatibility.md`。
2. **统一控件体系与精细滚动条（Ticket 02）**：
   - 在 `tool-ui` 补齐 `segmented_control`、`toggle_switch`、`stepper`、`slider` 与带引导动作的 `empty_state_with_action`；
   - 统一 Terminal / Logs / SSH / Sender 历史四处滚动条实现，支持悬停加宽与搜索命中刻度条。
3. **主题深度与可视化预览（Ticket 03）**：
   - 扩展 `tool-ui::theme` 的明暗自适应表面/高光/阴影/滚动条语义令牌；
   - 新增 UI 界面字号缩放与排版密度（紧凑/标准）；
   - 设置页外观改用内置配色缩略预览卡（色块 + 亮暗标识 + 状态点）。
4. **微动效、减弱动态偏好与 Dock 交互质感（Ticket 04）**：
   - 接入 `reduce_motion` 偏好（同步 GPUI `cx.set_reduce_motion`）并开放设置开关；
   - 为连接中指示点、导航高亮淡出、Dock 拖拽幽灵分区预览及活动标签条增加细腻反馈。
5. **HEX 分组联动接收视图与底栏实时状态指标（Ticket 05）**：
   - Terminal HEX 模式增加 8/16 字节视觉分组与「HEX 字节 ↔ UTF-8/ASCII 预览」双向悬停高亮；
   - 状态栏新增实时 RX/TX 吞吐速率（字节/秒）与活动闪烁微指示（空闲零额外唤醒）。
6. **窗口外壳、跨平台 CSD 标题栏与多实例视觉区分（Ticket 06）**：
   - Windows/Linux 统一自绘客户端标题栏（含双端可控窗口按钮、双击缩放、1px 顶部高光、Windows Mica/深色材质支持）；
   - 标题栏显示多实例彩色 `#slot` 徽章与当前活动端口徽标。
7. **全量验证与文档同步（Ticket 07）**：
   - 守住 `quality_metrics`（0 违规、单文件 ≤800 生产行、单函数 ≤80 行）与 `architecture` 测试；
   - 在 Windows 与 WSL Ubuntu 跑通全量检查 + `xvfb-run` 冒烟，同步全部文档。
