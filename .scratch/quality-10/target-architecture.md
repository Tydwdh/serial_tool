# 目标架构（10/10 结构轴）

状态：已采纳（2026-11-28）。依据[盘点当前行为、测试与资产基线](../issues/03-baseline-inventory.md)：生产 34,754 行、686 个测试、11 个生产文件 >800 行、44 个自有函数 ≥80 行、依赖方向无环。完整事实见 `research/baseline.md`。

## 决策摘要

- **不新建 workspace，保留现有 13 个 crate 的拓扑。** 当前 crate 边界已有测试守卫，问题集中在文件/函数规模与宽 facade；全仓重写会丢掉 680 个测试、4 份 ADR、AOCI 与兼容资产，收益不足以抵消风险。
- **模块级重写。** 允许重写文件内部、拆分模块、调整内部类型；crate 的职责与依赖方向不变。
- **接口保持深。** 拆分只移动实现，不制造 pass-through 模块；每个模块的外部接口保持小而稳定，调用方继续通过现有 `pub use` 路径使用。
- **最终一次切换。** 所有拆分、测试与兼容验证在长分支完成，最后合并；不逐文件向用户发布半成品。

## Crate 职责（不变）

| crate | 一句话职责 | 关键接口 |
|---|---|---|
| `tool-core` | 共享事件、topic、配置原子写、HEX/时间工具 | `Event`/`Payload`/`LogLevel`、config helpers |
| `tool-databus` | 唯一事件总线 | `DataBus`、`Subscription`、`TopicFilter` |
| `tool-platform` | 平台存储与传输抽象 | `TransportBackend`、`SettingsStore`、`FileService` |
| `tool-transport` | 端口 worker 生命周期 | `TransportManager`、`SerialConfig`、`TransportStatus` |
| `tool-application` | UI 无关应用核心 | `Workbench`、`AppCommand`、`TaskManager`、DTO |
| `tool-panels` | egui View + dock 布局 | `PanelManager`、各 Panel、`Action` |
| `tool-extension` | 插件发现/清单/生命周期 | `PluginManager`、`PluginManifest`、scenario |
| `tool-lua-host` | Lua 运行时与 `ctx.*` | `LuaPluginRuntime`、`run_plugin` |
| `tool-plugin-api` | 插件契约 | `PluginValue`、权限、`ctx` 规则 |
| `tool-marketplace` | 市场索引与安装 | `MarketplaceClient` |
| `tool-updater` | 自动更新 | check/download/apply helper |
| `tool-testing` | 测试报告与场景 DTO | `TestReport`、fixtures |
| `hardware-workbench-app` | eframe 组合根 | `WorkbenchApp`、`main` |

依赖方向不变：

```
app -> panels -> application -> {transport, extension+lua_host, marketplace, updater}
        |              |
        +--------------+-> core / databus / platform
```

## 模块拆分

### `tool-application`

`workbench.rs` 1175 → `workbench/`：

| 模块 | 职责 |
|---|---|
| `workbench/mod.rs` | 结构体、构造、配置、状态字段、公共 `Workbench` 外观 |
| `workbench/query.rs` | `query_transport`、`query_plugins`、`task_snapshots`、只读 DTO 转换 |
| `workbench/command.rs` | `dispatch`、`CommandEffects` 实现、命令执行副作用 |
| `workbench/plugin.rs` | 插件启用/禁用/设置/诊断/生命周期 tick |
| `workbench/task.rs` | `poll_tasks`、任务事件落账、取消、完成结果处理 |
| `workbench/export.rs` | 文件导出任务与 handle |
| `workbench/events.rs` | UI 订阅、`EventSink`、`TransportEndpoint` |

`service/terminal_store.rs` 拆分：`ingest` 只保留编排，行/块切分、裁剪、导出游标分别私有无状态函数。

### `tool-panels`

| 现有 | 目标 |
|---|---|
| `manager.rs` 1157 | `manager/mod.rs`（`PanelManager` 外观）、`manager/dock_layout.rs`（`DockLayout`）、`manager/tiles_layout.rs`（`TilesLayout` + 持久化）、`manager/region.rs`（`RegionSlot`/恢复） |
| `plugins.rs` 980 | `plugins/mod.rs`、`plugins/installed.rs`、`plugins/marketplace.rs` |
| `serial.rs` 929 | `serial/mod.rs`、`serial/top_bar.rs`、`serial/port_list.rs`、`serial/form.rs` |
| `terminal.rs` | `terminal/mod.rs`、`terminal/filter.rs`、`terminal/export.rs`、`terminal/virtual_index.rs`、`terminal/view.rs` |
| `log.rs` | `log/mod.rs`、`log/export.rs`、`log/view.rs`、`log/filter.rs` |
| `sender.rs` | `sender/mod.rs`、`sender/render.rs`、`sender/history.rs`、`sender/actions.rs` |
| `table.rs` / `gauge.rs` / `chart.rs` | 按渲染、状态、交互拆分；共享行为继续放 `table.rs`/`scrollback.rs` |

### `tool-transport`

`lib.rs` 1557 → `lib.rs`（导出与 trait）+ `manager.rs` + `descriptor.rs` + `config.rs` + `virtual_port.rs` + `close.rs` + `error.rs` + `events.rs`。
`windows_native.rs` → `windows_native/mod.rs` + `windows_native/io.rs` + `windows_native/probe.rs` + `windows_native/state.rs`。

### `tool-lua-host`

`lib.rs` 1006 → `lib.rs`（导出/类型）+ `runtime.rs`（`run_plugin`/生命周期）+ `sandbox.rs` + `event_loop.rs` + `scheduler.rs`（timer/task）+ `ctx.rs`（`install_ctx` 编排）+ `command.rs`。
`api/serial.rs` → `api/serial/mod.rs` + `enumeration.rs` + `lifecycle.rs` + `send.rs` + `expect.rs`。
`api/task.rs` → `api/task/mod.rs` + `table.rs` + `wait.rs`。
`codec.rs` → `codec/mod.rs` + `format.rs` + `checksum.rs`。

### `tool-extension`

`manager.rs` 930 → `manager/mod.rs` + `scan.rs` + `lifecycle.rs` + `events.rs` + `settings.rs` + `diagnostics.rs`。
`manifest.rs` → `manifest/mod.rs` + `validate.rs` + `contributes.rs`。

### `tool-updater`

`lib.rs` 1286 → `lib.rs`（导出）+ `check.rs` + `download.rs` + `install.rs` + `helper.rs` + `pending.rs`。

### `hardware-workbench-app`

文件规模大多已达标；主要处理 44 个 >80 行函数：

- `commands.rs`、`runtime/*`：按“收集输入 / 决策 / 副作用 / 状态回写”拆。
- `ui/top_bar.rs`、`ui/bottom_panel.rs`、`ui/contributions.rs`、`ui/status_bar.rs`：按控件区块拆私有函数。
- `perf.rs`：报告构造与日志格式化分离。

## 单一真相源

拆分后仍保持：

- `AppCommand` 路由只在 `command::execute`。
- 发送编码只在 `send_plan`。
- 事件总线只有 `DataBus`。
- 传输视图只有 `TransportView`。
- 插件权限/ctx 规则只有 `plugin_api::ctx` 与 `extension::spec`。
- dock 持久化只有 `manager::tiles_layout`。
- 布局默认值只有 `TilesLayout::current_default`。

## 质量门禁

1. `rustc scripts/quality_metrics.rs -o target/quality_metrics && ./target/quality_metrics --check`
2. `cargo fmt --all --check`
3. `cargo clippy --workspace --all-targets -- -D warnings`
4. `cargo test --workspace --all-targets`
5. `cargo test -p egui_tiles`
6. `cargo test -p tool-application --test architecture` + `cargo test -p hardware-workbench-app --test architecture`
7. 插件场景、配置迁移、安装器/更新器契约测试
8. 手工 UI smoke：启动、连接虚拟/网络串口、终端/日志/发送器、插件面板、主题、布局持久化

## 迁移映射

| 现状 | 目标 |
|---|---|
| `Workbench` 宽 facade | 保留 facade；查询/命令/插件/任务实现分模块，公共路径不变 |
| `PanelManager` + `TilesLayout` 混在 `manager.rs` | 拆为 `manager/`，`PanelManager` 仍是唯一入口 |
| `PluginManager` 单文件 | `manager/` 拆分，`PluginManager` 接口不变 |
| `TransportManager` 单文件 | `lib.rs` 重导出，内部模块化；`TransportManager` 接口不变 |
| `LuaPluginRuntime` 单文件 | `runtime`/`sandbox`/`event_loop` 拆分；`run_plugin` 接口不变 |
| `updater` 单文件 | 按阶段拆分；公共函数签名不变 |
| 44 个长函数 | 提取私有函数，不新增公共接口 |

## 风险与回滚

- 风险：拆分过程中公共路径改变导致调用方编译失败；用 `pub use` 保持旧路径，逐步迁移。
- 风险：egui 渲染拆分导致帧预算回退；每批拆完跑 UI smoke 与性能诊断。
- 风险：插件/传输线程拆分改变时序；每批跑 `tool-extension` 场景与 `tool-transport` 测试。
- 回滚：每批一个可独立回退的提交；最终切换前保留旧分支/tag。
