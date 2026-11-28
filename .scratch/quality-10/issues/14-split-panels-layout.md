# 拆分 tool-panels 布局与管理

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: panels-layout
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B2：

- `crates/panels/src/manager.rs`（1157 生产行）→ `manager/mod.rs`（`PanelManager` 外观）+ `dock_layout.rs` + `tiles_layout.rs` + `region.rs`。
- `crates/panels/src/plugins.rs`（980 生产行）→ `plugins/mod.rs` + `installed.rs` + `marketplace.rs`。
- `crates/panels/src/serial.rs`（929 生产行）→ `serial/mod.rs` + `top_bar.rs` + `port_list.rs` + `form.rs`。
- 不修改 `crates/panels/src/lib.rs` 的模块声明；用 `manager/mod.rs` 等替换同名文件即可。公共 `PanelManager`/`TilesLayout`/`DockLayout`/`PluginsPanel`/`SerialPanel` 路径保持不变。

## Acceptance

- 所有生产文件 ≤800 行；相关函数 ≤80 行。
- `cargo test -p tool-panels` 通过；启动/dock smoke 不回归。
- `scripts/quality_metrics` 对这三个文件的 FILE/FN 违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

关闭于 2026-11-28，Assignee `panels-layout`。

- `manager.rs` → `manager/{mod,dock_layout,tiles_layout,region}.rs`：`PanelManager` 与
  `PanelId`/内置 ID 在 `mod.rs`，`DockArea`/`DockStack`/`DockLayout` 在 `dock_layout.rs`，
  `TilesLayout` 与持久化/插件分组在 `tiles_layout.rs`，`RegionSlot` 在 `region.rs`。
- `plugins.rs` → `plugins/{mod,installed,marketplace}.rs`：面板状态/setter/tab 外壳在
  `mod.rs`，“已安装”与“市场”分别拆出；`installed_tab_inner`、`marketplace_tab`、
  `market_plugin_row` 提取私有小块后均 ≤80 行。
- `serial.rs` → `serial/{mod,top_bar,port_list,form}.rs`：类型与 `SerialPanel::ui` 在
  `mod.rs`，顶部栏在 `top_bar.rs`（chip/展开控件/连接按钮分开），分组端口列表与
  编辑器形状守卫在 `port_list.rs`，参数/发送/DTR-RTS 在 `form.rs`。
- 未改 `lib.rs`；`lib.rs` 原有的 `pub use manager::…` / `plugins::…` / `serial::…`
  路径全部照旧，仅实现换模块。测试随实现迁移，断言未削弱：`serial/port_list.rs`
  的形状守卫继续扫描 `render_port_editor` 与两处 `PortEditorInputs` 调用点。
- 验证：`cargo test -p tool-panels --lib` → `221 passed; 0 failed; 1 ignored`。
- `scripts/quality_metrics`：三个原文件对应的新模块无 FILE/FN/PANIC/TODO 违规
  （生产行最大 `tiles_layout.rs` 594；函数均 ≤80）。
- 期间 `tool-transport`、`dynamic/ingest/events.rs`、`tool-updater` 的 in-flight
  编译错误已转交各自 owner；未修改任何非本 ticket 文件。
