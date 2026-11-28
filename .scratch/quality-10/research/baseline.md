# 当前仓库重写基线（03 盘点）

Status: research complete（只陈述事实，不做决策）
Read date: 2026-11-28
Scope: 仓库自有代码、测试、文档、插件/配置/发布契约、`vendor/egui_tiles`、AOCI。
Method: 只读文件与静态统计。**未运行** `cargo build/test/fmt/clippy`，**未运行** git 命令，**未构建**安装包。
Related authoritative inputs already closed:

- `docs/quality-scorecard.md`（01 的输出：3×10 门禁与“生产代码”口径）
- `docs/compatibility.md`（02 的输出：保持 / 迁移 / 允许变化三态）
- `.scratch/quality-10/research/egui-tiles.md`（07 的 egui_tiles 上游/补丁事实报告）

证据标记：

- `[V]` 直接读文件/静态统计得到。
- `[D]` 由已验证事实推导（写明推导式）。
- `[U]` 本轮无法验证；不填推测。

> 本文件中的“ticket 04/05/06/09”只表示该资产需要在这些票里做迁移/替换决策；本文件不替它们决策。

---

## 0. 先纠正地图中的四个数字

`map.md` 的“当前证据”与静态实测有偏差。按 `docs/quality-scorecard.md:13-19` 的定义（生产代码 = `crates/*/src/**/*.rs` 中 `#[cfg(test)]` 之前；不含 `tests/`、`vendor/`、生成文件）：

| 项 | map 数字 | 实测 | 说明 |
|---|---:|---:|---|
| 生产行 | 约 52.7k | **34,754** | 52,516 是 `crates/*/src` 全部物理行（含内联测试 17,762 行）；52.7k 与“src 总行数”同量级，不是评分卡口径。`[V]` |
| 生产文件 >800 行 | 19 | **11** | 19 是“文件总行数 >800”的数量。`[V]` |
| 生产函数 ≥80 行 | 44 | **48**（启发式） | 见 §1.4 的计数方法；44 未复现。`[D]` |
| 测试数 | 约 680 | **686 个 `#[test]`/`#[tokio::test]` 属性** | 581 单元 + 105 集成；其中 7 个 `#[ignore]`。见 §6。`[V]` |

其他可核对的总量：

- 13 个 `crates/*` 目录；工作区 14 个成员（含 `vendor/egui_tiles`）；根 `[workspace.dependencies]` 17 条。`Cargo.toml:1-16,18-37`。`[V]`
- `crates/*/src/**/*.rs`：52,516 行；生产 34,754；内联测试代码 17,762。`[V]`
- `crates/*/tests/*.rs`：16 个文件、5,855 行、105 个测试。`[V]`
- `vendor/egui_tiles/src`：4,537 行；生产 4,150；7 个测试。`[V]`
- 全部 `.rs`（crates + vendor）：63,082 行。`[V]`

---

## 1. 工作区拓扑与热点

### 1.1 crate 职责、规模、入口

行数口径：`prod` = 生产行；`src` = 该 crate `src` 全部行；`tests` = 该 crate 的 `#[test]` 属性数（含集成测试）。

| crate / package | 路径 | prod / src / tests | 一句话职责 | 主要入口 |
|---|---|---:|---|---|
| `hardware-workbench-app` | `crates/app` | 6,115 / 7,500 / 70 | eframe 二进制壳：组合根、dock、主题、配置、运行时 tick | `crates/app/src/main.rs`；`app::WorkbenchApp::new` `crates/app/src/app/mod.rs:31` |
| `tool-application` | `crates/application` | 3,290 / 3,869 / 49 | UI 无关的应用核心：命令、查询、任务、发送计划、DTO、`Workbench` | `crates/application/src/lib.rs`；`workbench.rs:60` |
| `tool-core` | `crates/core` | 551 / 925 / 30 | 共享基础类型/主题常量/HEX 与 G-code 解析/原子写/时间 | `crates/core/src/lib.rs` |
| `tool-databus` | `crates/databus` | 572 / 788 / 14 | 唯一事件总线：历史、订阅、背压、性能计数 | `crates/databus/src/lib.rs` |
| `tool-extension` | `crates/extension` | 1,906 / 3,419 / 47 | `plugin.json` 扫描/校验/权限/生命周期/场景运行器 | `crates/extension/src/manager.rs:48` |
| `tool-lua-host` | `crates/lua_host` | 5,108 / 7,504 / 124 | mlua 运行时、沙箱、事件循环、协程任务、`ctx.*` | `crates/lua_host/src/lib.rs`；`api/*.rs` |
| `tool-marketplace` | `crates/marketplace` | 343 / 537 / 10 | 拉取 `registry.json`、下载/校验/解压/安装插件 | `crates/marketplace/src/lib.rs` |
| `tool-panels` | `crates/panels` | 11,451 / 20,677 / 222 | egui 面板（View→Action）、dock 布局模型、主题、虚拟列表 | `crates/panels/src/lib.rs`；`manager.rs` |
| `tool-platform` | `crates/platform` | 710 / 710 / 25 | 平台 DTO（`PortId`/`FileId`/`SerialSettings`）、存储能力、`TransportBackend` trait、native 适配 | `crates/platform/src/lib.rs`；`storage.rs`；`native.rs` |
| `tool-plugin-api` | `crates/plugin_api` | 365 / 425 / 6 | 插件值/权限/ctx 纯规则（无 mlua/egui/fs） | `crates/plugin_api/src/lib.rs` |
| `tool-testing` | `crates/testing` | 299 / 340 / 1 | 测试报告模型、场景 DSL 数据模型、`UnopenablePath` 夹具 | `crates/testing/src/lib.rs` |
| `tool-transport` | `crates/transport` | 2,679 / 3,879 / 50 | 本地串口/网络串口/虚拟串口 worker、事件、错误翻译 | `crates/transport/src/lib.rs`；`network.rs`；`windows_native.rs` |
| `tool-updater` | `crates/updater` | 1,365 / 1,943 / 31 | 更新检查/下载/SHA256/解压/helper/回滚/24h 缓存 | `crates/updater/src/lib.rs`；`update_info.rs` |
| `vendor/egui_tiles` | `vendor/egui_tiles` | 4,150 / 4,537 / 7 | 打补丁的 dock 布局引擎（crates.io 0.16.0 fork） | `vendor/egui_tiles/src/lib.rs` |

### 1.2 依赖方向（Cargo 清单实测）

只列工作区内边；外部依赖见各 `Cargo.toml`。

| crate | 依赖的工作区 crate |
|---|---|
| `core` | — |
| `databus` | core |
| `plugin_api` | core |
| `testing` | core, databus |
| `transport` | core, databus |
| `updater` | — |
| `marketplace` | updater |
| `platform` | core, transport |
| `lua_host` | core, databus, testing, plugin_api, transport |
| `extension` | core, databus, lua_host, transport, testing |
| `application` | core, databus, platform, extension, marketplace, lua_host, transport |
| `panels` | application, core, databus, platform（+ egui/egui_tiles） |
| `app` | application, core, databus, platform, panels, lua_host, marketplace, transport, updater（+ eframe/egui/egui_tiles/rfd） |
| `vendor/egui_tiles` | —（只依赖 egui） |

可直接引用的边界事实：

- 无循环依赖。`[V]`
- `extension` 与 `lua_host` 都把 `tool-testing` 作为**生产依赖**（场景模型/测试 API），不是 dev-dependency。`crates/extension/Cargo.toml`、`crates/lua_host/Cargo.toml`。`[V]`
- `platform -> transport`：`platform` 并非位于 `transport` 之下的纯基础层；它是“平台 DTO + 存储 + 对 transport 的 native 适配”。`crates/platform/Cargo.toml`、`crates/platform/src/native.rs:64`。`[V]`
- `app` 不直接依赖 `tool-extension` 与 `tool-testing`；`panels` 不依赖 5 个领域 crate（transport/extension/marketplace/lua_host/updater）。`[V]`（守卫见 §1.3）

### 1.3 自动化边界守卫

两个架构测试共用一份依赖解析实现：`crates/application/tests/architecture.rs:14` 用 `#[path = "../../app/tests/manifest_deps.rs"]` 引入 `crates/app/tests/manifest_deps.rs`。

禁用语（唯一真相）：

- `UI_BANS`（9）：`egui`, `eframe`, `egui_tiles`, `egui_extras`, `egui_kittest`, `egui_material_icons`, `rfd`, `winit`, `softbuffer` — `crates/app/tests/manifest_deps.rs:290-300`
- `DOMAIN_CRATES`（5）：`tool-transport`, `tool-extension`, `tool-marketplace`, `tool-lua-host`, `tool-updater` — `manifest_deps.rs:281-288`
- `PRESENTATION_CRATES`（2）：`tool-panels`, `hardware-workbench-app` — `manifest_deps.rs:304`

守卫与防空转下限：

| 测试 | 断言 | 位置 |
|---|---|---|
| `no_non_presentation_crate_depends_on_ui` | 非 presentation 不得含 `UI_BANS`，也不得反向依赖 presentation；跳过集必须恰为两个 presentation | `crates/application/tests/architecture.rs:78-122` |
| `tool_platform_is_ui_free_so_the_boundary_rests_on_it` | `tool-platform` 不得含 `UI_BANS` | 同文件 `:124-139` |
| `application_manifest_has_no_ui_or_presentation_dependencies` | application 自身清单 | 同文件 `:145-163` |
| `root_workspace_dependencies_do_not_rename_to_banned_crates` | 根 `[workspace.dependencies]` 不得把别名指向禁用语 | 同文件 `:179-200` |
| `every_workspace_member_is_covered_by_the_scan` | 扫描覆盖全部成员（`vendor/egui_tiles` 显式登记） | 同文件 `:205+` |
| `panels_manifest_has_no_domain_dependencies` | panels 不得直连 5 个领域 crate，且必须显式依赖 application | `crates/app/tests/architecture.rs:57-70` |
| `app_manifest_keeps_the_application_boundary` | app 必须依赖 application+panels；不得直连 extension/testing | 同文件 `:79-96` |
| `app_manifest_does_not_redeclare_pruned_dependencies` | app 不得重新声明已裁剪的 `crossbeam-channel` | 同文件 `:101-107` |
| `native_port_item_projection_exists_exactly_once` | 源码形状：native 端口投影只在 `src/ui/mod.rs` | 同文件 `:125-159` |
| `no_wasm_target_in_production_sources` | 生产源码/清单不得出现拼接后的 `wasm32` | 同文件 `:177+` |

下限常量：`WORKSPACE_MEMBER_FLOOR=14`、`CRATE_MANIFEST_FLOOR=13`、`CHECKED_MANIFEST_FLOOR=11`、`WORKSPACE_DEPENDENCY_FLOOR=15`（`crates/application/tests/architecture.rs:32-35`）。实际工作区成员 14、`crates/*` 目录 13、根依赖 17。`[V]`

其他全局守卫：

- `lint_exemptions.rs`：把 `#[allow]`/`cfg_attr(...allow...)` 钉成 3 条（2 clippy + 1 dead_code），并扫描成员清单的 `[lints]` 与 rustflags 的 `-A/--allow/--cap-lints`；不扫 `vendor/egui_tiles/Cargo.toml`。`crates/app/tests/lint_exemptions.rs:15-33,130,200-263`。`[V]`
- `installer_uninstall_scope.rs`：从 `main.rs` 读出 `app_id`，再到 `.iss` 找对应卸载项；含 `guard_is_not_vacuous` 反向自检。`crates/app/tests/installer_uninstall_scope.rs:64-163`。`[V]`
- `startup_order.rs`：按字面顺序钉住 `WorkbenchApp::new` 的 15 个步骤。`crates/app/tests/startup_order.rs:8-30`。`[V]`
- `reconnect_wiring.rs`：钉住帧循环唯一驱动、唯一断开消费者、退避公式单一定义、epoch 秒时钟。`crates/app/tests/reconnect_wiring.rs:22-108`。`[V]`
- `plugin_restart_handoff.rs`：钉住重启交接问 `plugin_is_stopping`、不匹配错误文案。`crates/app/tests/plugin_restart_handoff.rs:40-69`。`[V]`
- `transport_error_sites.rs`：钉住 3 个运行时驱动不出来的传输错误出口仍走中文映射器。`crates/application/tests/transport_error_sites.rs:16-25,80+`。`[V]`

### 1.4 热点文件与函数

生产行 >800 的文件（11 个）：

| 生产行 | 文件 |
|---:|---|
| 1,557 | `crates/transport/src/lib.rs` |
| 1,286 | `crates/updater/src/lib.rs` |
| 1,175 | `crates/application/src/workbench.rs` |
| 1,157 | `crates/panels/src/manager.rs` |
| 1,006 | `crates/lua_host/src/lib.rs` |
| 980 | `crates/panels/src/plugins.rs` |
| 930 | `crates/extension/src/manager.rs` |
| 929 | `crates/panels/src/serial.rs` |
| 893 | `crates/lua_host/src/api/serial.rs` |
| 890 | `crates/lua_host/src/api/task.rs` |
| 877 | `crates/transport/src/windows_native.rs` |

文件**总行** >800 的 19 个（额外 8 个，均含大量内联测试）：`panels/terminal.rs` 3,477；`panels/log.rs` 2,480；`panels/table.rs` 1,325；`panels/sender.rs` 1,223；`panels/theme.rs` 1,089；`lua_host/api/serial.rs` 已列；`core/src/lib.rs` 925；`panels/dynamic/mod.rs` 843；`panels/gauge.rs` 808。`[V]`

生产函数 ≥80 行：启发式按 `fn` 签名行到匹配 `}`（跳过整行注释、从首个 `#[cfg(test)]` 起停止）统计为 **48** 个。前 12：

| 行数 | 位置 |
|---:|---|
| 200 | `crates/panels/src/sender.rs:467 history_popup` |
| 189 | `crates/lua_host/src/lib.rs:815 install_ctx` |
| 181 | `crates/transport/src/network.rs:64 network_worker_loop` |
| 176 | `crates/panels/src/serial.rs:145 top_bar_contents_ui` |
| 175 | `crates/panels/src/plugins.rs:438 marketplace_tab` |
| 166 | `crates/panels/src/plugins.rs:269 installed_tab_inner` |
| 163 | `crates/lua_host/src/lib.rs:305 plugin_event_loop` |
| 158 | `vendor/egui_tiles/src/container/tabs.rs:215 tab_bar_ui` |
| 148 | `crates/panels/src/plugin_settings.rs:57 plugin_setting_field_ui` |
| 148 | `crates/lua_host/src/api/serial.rs:350 register_expect_apis` |
| 143 | `crates/panels/src/gauge.rs:176 paint` |
| 142 | `crates/transport/src/lib.rs:597 open_serial` |

计数边界：该脚本不解析字符串内的花括号；`[D]`，误差可能来自 `match` 表/闭包被计入外层 `fn`。无论 44 还是 48，结论都是“>80 行函数是批量问题，不是个例”。

### 1.5 热点文件的逐项归属（保留 / 替代 / unknown）

口径说明：map 写“19 个生产文件 >800”；按评分卡口径实测 **11 个生产文件 >800**、**19 个文件总行 >800**。下表覆盖全部 11 个生产热点；随后 8 个“仅总行 >800”也单列。处置中的“替代”指文件/函数形态会被重写替换（目标归属由 04 决定），不等于删除其行为；行为契约由 §9 与 `docs/compatibility.md` 约束。

| 生产热点文件 | 生产行 | 归属 crate | 处置 |
|---|---:|---|---|
| `crates/transport/src/lib.rs` | 1,557 | transport | 替代（拆 manager/后端/错误翻译/事件） |
| `crates/updater/src/lib.rs` | 1,286 | updater | 替代（拆检查/下载/helper/zip） |
| `crates/application/src/workbench.rs` | 1,175 | application | 替代（收窄 facade 为命令/查询/服务） |
| `crates/panels/src/manager.rs` | 1,157 | panels | 替代（拆 dock 模型/区域记忆/插件分组） |
| `crates/lua_host/src/lib.rs` | 1,006 | lua_host | 替代（拆 runtime/sandbox/event loop） |
| `crates/panels/src/plugins.rs` | 980 | panels | 替代（拆已安装/市场/卡片） |
| `crates/extension/src/manager.rs` | 930 | extension | 替代（拆扫描/生命周期/事件泵） |
| `crates/panels/src/serial.rs` | 929 | panels | 替代（拆顶栏/端口行/编辑器） |
| `crates/lua_host/src/api/serial.rs` | 893 | lua_host | 替代（拆 ctx.serial 子域） |
| `crates/lua_host/src/api/task.rs` | 890 | lua_host | 替代（拆任务/协程/expect 调度） |
| `crates/transport/src/windows_native.rs` | 877 | transport | 替代（拆 Windows 后端/FFI 包装） |

仅“文件总行 >800”的 8 个（含大量内联测试）：

| 文件 | 总行 | 归属 | 处置 |
|---|---:|---|---|
| `crates/panels/src/terminal.rs` | 3,477 | panels | 替代（拆分；34 个测试重写/移植） |
| `crates/panels/src/log.rs` | 2,480 | panels | 替代（拆分；13 个测试） |
| `crates/panels/src/table.rs` | 1,325 | panels | 替代（拆分；21 个测试） |
| `crates/panels/src/sender.rs` | 1,223 | panels | 替代（拆分；9 个测试） |
| `crates/panels/src/theme.rs` | 1,089 | panels | 替代（拆主题模型/内置表/取色） |
| `crates/core/src/lib.rs` | 925 | core | 替代（拆 config/topics/类型/HEX；30 个测试） |
| `crates/panels/src/dynamic/mod.rs` | 843 | panels | 替代（拆动态面板/ingest/schema） |
| `crates/panels/src/gauge.rs` | 808 | panels | 替代（拆分；16 个测试） |

生产函数 ≥80 行的 48 个逐项归属（计数为启发式，见 §1.4）：

```text
替代  crates/panels/src/sender.rs:467 history_popup
替代  crates/lua_host/src/lib.rs:815 install_ctx
替代  crates/transport/src/network.rs:64 network_worker_loop
替代  crates/panels/src/serial.rs:145 top_bar_contents_ui
替代  crates/panels/src/plugins.rs:438 marketplace_tab
替代  crates/panels/src/plugins.rs:269 installed_tab_inner
替代  crates/lua_host/src/lib.rs:305 plugin_event_loop
unknown(08, vendor/egui_tiles) vendor/egui_tiles/src/container/tabs.rs:215 tab_bar_ui
替代  crates/panels/src/plugin_settings.rs:57 plugin_setting_field_ui
替代  crates/lua_host/src/api/serial.rs:350 register_expect_apis
替代  crates/panels/src/gauge.rs:176 paint
替代  crates/panels/src/sender.rs:311 render_actions
替代  crates/transport/src/lib.rs:597 open_serial
替代  crates/panels/src/dynamic/ingest.rs:271 create_from_event
替代  crates/application/src/service/terminal_store.rs:232 ingest
替代  crates/app/src/runtime/update.rs:13 tick_update_desktop
替代  crates/app/src/ui/top_bar.rs:22 top_bar
替代  crates/marketplace/src/lib.rs:134 install_plugin
替代  crates/extension/src/scenario.rs:39 run
替代  crates/app/src/runtime/periodic_send.rs:30 tick_periodic_send
替代  crates/app/src/ui/bottom_panel.rs:52 shared_send_panel_body
替代  crates/lua_host/src/api/bus.rs:18 create_bus_api
unknown(08, vendor/egui_tiles) vendor/egui_tiles/src/behavior.rs:113 tab_ui
替代  crates/lua_host/src/api/config.rs:10 create_config_api
替代  crates/lua_host/src/api/task.rs:425 create_task_methods_table
替代  crates/extension/src/manifest.rs:68 validate
替代  crates/transport/src/windows_native.rs:206 run_loop
替代  crates/app/src/ui/contributions.rs:164 ui_contribution_item
unknown(08, vendor/egui_tiles) vendor/egui_tiles/src/container/grid.rs:137 layout
替代  crates/lua_host/src/api/serial.rs:634 register_write_line_and_expect_apis
替代  crates/panels/src/dynamic/schema.rs:62 parse_fields
替代  crates/updater/src/lib.rs:703 apply_pending_update_impl
替代  crates/lua_host/src/codec.rs:11 create_codec_table
替代  crates/lua_host/src/api/commands.rs:11 create_commands_api
替代  crates/app/src/commands.rs:248 sync_ports_from_workbench
替代  crates/updater/src/lib.rs:556 launch_update_helper
替代  crates/lua_host/src/codec.rs:123 create_utils_table
替代  crates/extension/src/manager.rs:150 scan_roots
替代  crates/panels/src/dynamic/ingest.rs:42 ingest
unknown(08, vendor/egui_tiles) vendor/egui_tiles/src/tiles.rs:428 simplify
替代  crates/lua_host/src/api/serial.rs:542 register_read_line_apis
替代  crates/app/src/ui/status_bar.rs:199 draw_update_icon
替代  crates/lua_host/src/api/test.rs:11 install_test_api
替代  crates/lua_host/src/lib.rs:494 handle_plugin_command_event
替代  crates/panels/src/chart.rs:433 paint_hover
替代  crates/app/src/perf.rs:114 observe_application
替代  crates/extension/src/manager.rs:245 apply_scan
替代  crates/panels/src/plugins.rs:614 market_plugin_row
```

unknown 仅限 vendor 的 4 个函数与“目标架构是否保留同文件/同函数名”；其余 44 个均已有明确目标 crate，函数体/文件边界由 04 重画。

其他可量化事实：

- `unsafe` 出现 43 次，集中在 5 个文件：`app/build.rs`、`app/src/runtime/timing.rs`、`lua_host/src/lib.rs`（仅测试里的 `Lua::unsafe_new`）、`transport/src/windows_native.rs`（全部 Windows FFI）、`updater/src/lib.rs`（提权）。`[V]`
- `#[allow]` 生产条目恰为 3：`app/config.rs:107`、`lua_host/lib.rs:304`、`app/state.rs:97`。`[V]`
- 生产源码中仍有大量 “Web/wasm” 注释：至少 20 个 `crates/*/src` 文件出现；`send_plan.rs` 11 处、`apply`/`transport` 多处。ADR-0001 已删除 Web，这些是**注释层面的旧叙述**，不是编译目标。`[V]`

---

## 2. 各 crate 公开 API（按 `lib.rs`/模块实测）

### 2.1 `tool-core`

入口 `crates/core/src/lib.rs`。

- `pub mod config`：`CURRENT_SCHEMA_VERSION=1`（`:13`）、`declared_schema_version`（`:26`）、`atomic_write_text`（`:37`）、`atomic_write_json`（`:71`）、`quarantine_corrupt_file`（`:78`）。
- `pub mod topics`：28 个 topic 常量（`:106-135`，清单见 §3.4）。
- 类型：`Direction`（`:139`）、`LogLevel`（`:147`，`as_str/parse_name/FromStr/Display`）、`Payload`（`:194`，`Empty/Bytes/Text/Json`，`as_bytes/text_lossy`）、`Event`（`:219`，字段 `id,timestamp_ms,topic,source,direction,payload,metadata`；构造 `new/with_timestamp/with_metadata/system_log/json`；`payload_len/meta_get/meta_bool/meta_str/meta_set`）、`NetworkSerialConfig`（`:355`，`host,port,api_key`，默认 `port=7125`，`display_name()`）、`LineEnding`（`:398`，`None/Lf/Cr/Crlf`，持久化为裸变体名）。
- 函数：`now_timestamp_ms`（`:330`，epoch 前返回 1）、`monotonic_now_nanos`（`:343`）、`topic_matches`（`:378`，仅 `*` 后缀前缀）、`parse_hex`/`parse_hex_strict`（`:443/:470`）、`parse_gcode_response`（`:539`）。

### 2.2 `tool-databus`

- `DEFAULT_HISTORY_LIMIT = 20_000`（`:13`）。
- `TopicFilter`：`All/Exact/Prefix/And/MetadataEq`（`:17-23`）；`matches` 只看 topic，`matches_event` 含 metadata（`:46-69`）。
- `DataBus`（`:71`）：`new/with_history_limit`、`publish`（`:378`）、`subscribe_lossless`、`subscribe`（丢新有界）、`subscribe_lossy_bounded`、`subscribe_ring_bounded`、`history/clear_history/history_len`、`published_count`、`perf_snapshot`。
- `Subscription`（`:108`）：`try_recv/recv_timeout/drain/drain_limited/try_recv_arc/receiver_arc/drain_arc/drain_limited_arc`、`dropped_count/take_dropped_count`、`queued_len/queued_bytes/backlog/clear`。
- `RingSubscription`（`:219`）：`try_recv/drain_limited/clear/len/is_empty/dropped_count/take_dropped_count/backlog`。
- `SubscriptionBacklog`（`:119`）：`queued_events/queued_bytes/seconds_behind`。
- `DataBusPerfSnapshot`（`:144`）：`publish_count/publish_bytes/publish_nanos/rx_bytes/tx_bytes/subscriber_queued_events/subscriber_queued_bytes/subscriber_dropped`。
- `trait EventPublisher { fn publish_event(&self, Event) }`（`:211`）。

语义（`publish`, `:378-450`）：`id==0` 时分配单调 id；事件进 history（环形裁剪）；每个匹配订阅者收到 `Arc<Event>`；channel 满则丢新并计数；ring 满则弹最旧并计数；更新发布/字节/方向/耗时计数。

### 2.3 `tool-plugin-api`

- `PluginCapability`：`Bus, Config, Dialog, Filesystem, Log, Process, Serial, Storage, Task, Timer, Testing, Ui`；`as_str`/`from_permission`（`capability.rs:8-61`）。
- `PluginPermissions`：`new/contains/from_permission_names/iter/allows_ctx/missing_from`（`:64-110`）。
- `CTX_DOMAINS`（11 项）：log, bus, serial, ui, timer, storage, dialog, fs, task, config, testing（`ctx.rs:16-61`）。
- `ctx::parse_hex`、`ctx::topic_matches`、`ctx::match_pattern`（`ctx.rs:71-107`）；有界正则缓存上限 256（`:114`）。
- `PluginValue`（JSON 兼容值）、`PluginError`（5 变体）、`PluginResult<T>`。

### 2.4 `tool-platform`

入口 `crates/platform/src/lib.rs`。

- `PortId`（新类型，有序）、`PortDescriptor{id,label,kind,vendor_id,product_id,authorized}`、`PortKind{Serial,Network,Unknown}`。
- `network_port_id` = `network://host:port`；`network_descriptor`。
- `SerialSettings{baud_rate,data_bits,stop_bits,parity}`，默认 115200/8/1/none；`SerialParity{None,Odd,Even}`。
- `TransportCapabilities{list_known_ports,request_port,connect,disconnect,send,set_dtr,set_rts}`；常量 `NATIVE_SERIAL`、`WEB_SERIAL`、`WEB_NETWORK`（Web 常量仍保留）。
- `TransportError{Unsupported,NoPortAvailable,PortNotKnown,PortNotConnected,PermissionDenied,Operation}` + `translate_error`。
- `serial_rx_event/serial_tx_event`（source 自动加 `serial:` 前缀，metadata `port`）。
- `TransportBackend` trait：`capabilities/list_known_ports/request_port/connect/disconnect/send/set_dtr/set_rts`，全部返回 `TransportFuture`。
- `storage`：`FileId`、`FileHandle{named,from_native_path,id,name,native_path}`、`FileBlob{name,mime,bytes}`、`StorageError{Unsupported,NotFound,Operation}` + `translate_error`、`SettingsStore`、`FileService`、`native::NativeSettingsStore`、`native::NativeFileService`。
- `native::TransportManager` 实现 `TransportBackend`；`block_on_transport`。

### 2.5 `tool-transport`

入口 `crates/transport/src/lib.rs`。

- `RepaintWaker` trait（`:55`）；`serial_topics::{SERIAL_RX,SERIAL_TX}`（`:66-69`，字符串同 core）；`serial_rx_event/serial_tx_event`（`:90/:95`）。
- `TransportError{NoOpenPort,PortNotOpen(String),InvalidHex,String,Serial(serialport::Error),Io(io::Error),WorkerClosed,QueueFull}`；`translate_error`（`:1474`）。
- 配置枚举/结构：`DataBits{Five..Eight}`、`StopBits{One,Two}`、`Parity{None,Odd,Even}`、`parse_*`、`SerialConfig{port_name,baud_rate,data_bits,stop_bits,parity}`（默认 115200/8/1/none）。
- `PortType{Usb(String),Bluetooth,Pci,Network,Unknown}`、`SerialPortDescriptor{port_name,port_type}`、`TransportStatus{open,port_name,baud_rate,connecting}`。
- `TransportManager`（`:280`）：`new`、`set_repaint_waker`、`canonical_open_port_name`、`list_serial_ports`、`open_serial`、`open_virtual_serial`、`open_network_serial`、`close_serial`、`close_port`、`close_port_blocking`、`send_to`、`send_to_blocking`、`send`、`send_text_to`、`send_hex_to`、`status_port`、`status_all`、`open_ports`、`set_dtr/rts(_blocking)`、`reap_dead_ports`、`natural_sort_key`。
- `VirtualSerialPort{port_name,inject_rx}`；`CloseReason{UserClose,DeviceLost}`、`SerialClosed{port,baud_rate,reason}`、`serial_closed_from_event`。
- 网络串口协议：WebSocket `ws://host:port/websocket`；握手 `server.connection.identify`（含 `access_token` 若配置）；TX = `printer.gcode.script`；RX = `notify_gcode_response`；无 DTR/RTS（返回错误）；连接/TCP 2s、握手读 5s、读轮询 100ms。`crates/transport/src/network.rs:64-180+`。
- Windows：`windows_native.rs` 用 `CreateFileW/ReadFile/WriteFile/OVERLAPPED/WaitForMultipleObjects/ClearCommError/EscapeCommFunction` 等；`WakeEvent` 可取消；`unsafe impl Send/Sync`。`[V]`
- 所有权：`TransportManager` 刻意无 `Drop`；唯一安全关闭点是 `WorkbenchApp::drop → Workbench::shutdown_serial`。`crates/transport/src/lib.rs:280-294`。

### 2.6 `tool-application`

入口 `crates/application/src/lib.rs`。

- 命令：`AppCommand`（25 变体，§3.1）、`CommandOutcome`、`CommandError`（5 变体）、`trait CommandEffects`、`execute`（唯一 match）。
- 任务：`TaskId`、`TaskState`、`TaskKind`（22）、`TaskSnapshot`、`TaskManager`、`TaskContext`、`TaskCancelled`、`TaskResult`（11）、`AppEvent`（4）。
- 应用核心：`Workbench`、`ApplicationConfig`、`EventSink`、`TransportEndpoint`、`UiEventSubscriptions`。
- 发送：`send_plan::{PlannedSend, SendPlanError, decode_hex, send_command, plan_send}`。
- 服务：`service::terminal_store::{TerminalStore, TerminalAssembler, TerminalItem, TerminalRecord, LiveTail, Continuation, MAX_TERMINAL_BLOCK_BYTES=4096}`。
- 视图 DTO：`transport::{PortTypeView, PortView, SerialConfigView, PortStatusView, TransportView}`；`plugin::{PluginStateView, PluginDiagnosticSeverityView, PluginDiagnosticView, PluginCommandView, PluginUiContributionView, PluginPanelContributionView, PluginSettingView, PluginContributesView, PluginSummaryView, PluginView, PluginCommand}`；`marketplace::{MarketplacePluginView, MarketplaceView, MarketplaceStatusView}`；`updater::{UpdateInfoView, UpdateStatusView}`；`perf::ApplicationPerfSnapshot{databus}`。
- `Workbench` 公共入口（节选）：
  - 生命周期：`new`、`with_config`、`tick(now_secs)`、`shutdown_serial`、`set_transport_repaint_waker`。
  - 命令/任务：`dispatch`、`cancel_task`、`task_snapshots`、`has_active_task_kind`、`spawn_file_export`。
  - 查询：`query_transport`、`query_plugins`、`query_enabled_plugin_ids`、`transport_status`、`serial_settings`、`open_port_names`、`plugin_state`、`plugin_ids`、`plugin_settings`、`plugin_setting_value/keys`、`set_plugin_setting`、`perf_snapshot`。
  - 事件：`publish_event`、`event_sink`、`subscribe_ui_events`、`transport_endpoint`。
  - 插件：`process_plugin_lifecycle`、`take_plugin_cleanup_requests`、`plugin_is_stopping`、`authorize_plugin_file`、`clear_plugin_file_authorization`、`try_dialog_request`。
- 错误：`AppError` 5 分类（中文前缀），与 `CommandError` 双向 `From`。

`send_plan` 契约：

- `decode_hex(strict)` → `tool_core::parse_hex_strict` / `parse_hex`。
- `send_command(port,input,hex_mode,suffix,strict)` → `SendText{text=input+suffix}` 或 `SendHex{hex,strict}`；HEX 从不追加换行。
- `plan_send(command,is_network)` → `TaskKind::SendSerial|SendNetwork` + 字节；`SendText` 文本、`SendHex` 解码、`SendRaw` 原字节；其他命令 `NotASend`。
- 错误文案 `HEX 解析失败：…` / `该命令不是发送类命令`。
- 已知分叉：面板按钮门禁用 `panels::sender::hex_error`（只剥一层 `0x`），`dispatch` 用 core（反复剥），`"0x0xAB"` 按钮灰但命令可发；`docs/known-gaps.md:19-25` + `crates/panels/src/sender.rs` 测试钉住。

### 2.7 `tool-extension`

- `PluginManager`（`manager.rs:48`）：`new(bus, transport)`、`config_root`、`config_store`、`plugin_settings`、`set_host_services`、`discover_roots`、`refresh`、`scan_roots`（静态）、`apply_scan`、`enable`、`disable`、`is_stopping`、`reap_finished`、`summaries`、`diagnostics`、`roots`、`count`、`plugin_ids`、`plugin_state`、`process_pending`、`process_event`、`take_cleanup_requests`。
- `PluginScan{roots,candidates,diagnostics}`、`PluginScanCandidate{manifest,root}`。
- `PluginManifest` 及关联类型（§4）、`PluginDiagnostic`、`PluginState`、`PluginSummary`。
- `PermissionManager{new,check}`，默认白名单 = `spec::LIVE_PERMISSIONS`。
- `SerialPluginScenarioRunner{new,run}`。
- `ExtensionError` 8 变体 + `translate_error` 纯函数（逐变体中文，无 `_` 兜底）。
- `spec`：`RUNTIMES=["lua"]`、`LIVE_PERMISSIONS`（11）、`PANEL_KINDS`（5）、`UI_SLOTS`（5）、`UI_KINDS`（7）、`SETTING_KINDS`（8）；`generated_reference`、`synchronize_repository`（同步 schema 枚举与 `spec.generated.md`）。

### 2.8 `tool-lua-host`

- `LuaPluginRuntime{on_event,stop,is_alive,outcome}`；`run_plugin(source,config,bus,transport,host_services) -> LuaHostResult<LuaPluginRuntime>`；`run_script_for_test`。
- `LuaRunConfig{script_name,timeout_ms,source,context,permissions}`；默认超时 5,000ms、默认权限 7 个（bus/log/serial/ui/storage/timer/testing）。
- `LuaRunState{Idle,Running,Finished,Failed,Stopped}`；`LuaHostError{AlreadyRunning,Lua(mlua::Error)}`。
- `ConfigStore`（§4.10）；`host_services::{LuaHostServices,DialogRequest,FileFilter,FileAccessBroker,LineBuffer,LineBufferMap,FeedStats}`。
- 公开模块：`api`、`codec`、`config`、`convert`、`globals`、`host_services`。
- 运行时上限：插件事件队列 4,096；内部串口 RX 队列 4,096 / 每 tick drain 512；每 tick 最多 resume 50 个协程；插槽脚本最大 4 MiB；`join` 超时 500ms 后 detach。`[V]`

### 2.9 `tool-marketplace`

- 常量 `DEFAULT_REGISTRY_URL`（`raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/registry.json`）。
- `Registry{version,updated,plugins}`、`RegistryPlugin{id,name,version,api_version,description,author,homepage,repository,license,category,icon,permissions,download_url,sha256,size,published}`、`RegistryFetch{registry,network_diagnostics}`。
- `fetch_registry(url,network)`：URL 需通过 updater 白名单 + https。
- `validate_plugin_id`（禁止空、`.` 开头、`/ \ ..`、Windows 盘符；仅 `[A-Za-z0-9._-]`）。
- `install_plugin(entry,install_dir,network,on_progress)`：下载 → SHA256 比对 → 解压（拒绝危险扩展名）→ 包内 `manifest.id == registry.id` → 同卷 rename 旧目录 → rename 新目录 → 清理 `.old`。
- `ensure_unique_dir`、`retire_old_plugin_dirs`、`find_plugin_root_in_extracted`（直接 `<id>/` 或单层包裹）。

### 2.10 `tool-updater`

- `UPDATE_JSON_URL`（`raw.githubusercontent.com/.../main/update.json`）；`APP_EXE_NAME=hardware-workbench-app.exe`。
- `NetworkSettings{proxy_url}`；`NetworkDiagnostics`；`NetworkResponse`；`send_update_get_with_network_settings`。
- `UpdateManifest{version,sha256,downloaded_at}`（本地待更新标记）。
- `CheckCache{last_check_time,latest_version,had_update,sha256}`；`read_check_cache`、`is_cache_valid`、`write_check_cache`；TTL 24h；路径 `update/check_cache.json`。
- 路径：`update_dir()`、`update_manifest_path()`、`downloaded_zip_path()`、`update_helper_dir()`、`update_helper_log_path()`。
- 更新流程：`launch_update_helper`、`run_update_helper`、`apply_pending_update`；`extract_zip`、`extract_zip_filtered`；`validate_download_url`；`download_update(_with_network_settings)`、`download_to_file(_with_network_settings)`；`write_update_manifest`；`verify_stream_sha256`；`sha256_file`。
- 白名单：`raw.githubusercontent.com`、`github.com`、`objects.githubusercontent.com`；强制 https。
- `update_info::{UpdateInfo{version,date,download_url,sha256,changelog}, fetch_update_info(_with_network_settings), is_newer_version, is_pinned_sha256}`；`sha256` 必须 64 位十六进制。

### 2.11 `tool-testing`

- `TestStatus{Passed,Failed,Skipped,Timeout}`、`TestPacketLog`、`TestCaseResult`、`TestRunReport`（`passed_count/failed_count/duration_ms`）。
- `TestReportStore{new,ingest,reports,latest,last_error,save_latest_json}`（订阅 `test.result`，环形上限 `max_reports`）。
- 场景模型：`SerialPluginScenario{name,plugin_id,port="TEST",timeout_ms=1000,steps}`、`SerialScenarioStep`（§4.11）、`ScenarioData{text,hex}` + `bytes()`。
- `UnopenablePath`：跨平台“打开必失败”的测试夹具（Windows 目录 / Unix socket；`Drop` 清理）。

### 2.12 `tool-panels`

入口 `crates/panels/src/lib.rs`。所有面板是 `View + Action`，不持有 `Workbench`。

公开面板/模型（`lib.rs:28-63`）：

- `AttitudePanel`、`ChartPanel`、`GaugePanel`、`LogPanel`、`TerminalPanel`、`DataTablePanel`、`SerialPanel`、`PluginsPanel`。
- `PanelManager`、`PanelId`、`DockArea`、`DockStack`、`DockLayout`、`TilesLayout`、`PANEL_*` 常量（devices/plugins/settings/terminal/sender/logs）。
- `DynamicPanels`、`DynamicField`、`DynamicFieldKind`、`parse_fields`、`FieldFilter`、`FieldOption`、`PortItem`、`dynamic_form_ui`。
- `SendView`/`SendAction`/`SendToolbarButton`/`SendLayout`/`SendLineEnding`/`PortItem`、`sender_ui`、`record_history`、`send_layout_for_width`。
- `SerialView`/`SerialAction`/`SerialTopBarView`/`SerialTopBarAction`/`SerialPortItem`、`serial_ui`。
- `StatusBarView`/`StatusBarAction`、`status_bar_contents_ui`。
- `SearchQuery`、`RowSelection`、`copy_text_with_feedback`、`take_copy_feedback`。
- `MarketplaceState`、`PluginTab`、`PluginPanelEvent`、`PluginPanelOptions`。
- `design::{FieldRow, fitted_label, toolbar, ...}`；`theme`（§5.3）。
- `fmt_ts`、`level_color`、`row_height`。

常量：`MAX_INGEST_PER_FRAME=500`、`MESSAGE_EVENT_BUFFER_CAPACITY=65_536`、`DROP_EPISODE_QUIET_MS=3_000`（`panels/src/lib.rs:12-18`）。

### 2.13 `hardware-workbench-app`

二进制，无 `lib.rs`。模块：

- `app`（`WorkbenchApp::new`、`eframe::App::ui`、Drop）、`bootstrap`（字体/主题/数据目录）、`commands`（UI→命令接线、导出对话框）、`config`（`PersistedConfig`）、`panel_registry`（内置面板元数据）、`perf`（帧/ingest 采样）、`reconnect`（纯状态机）、`runtime/{autosave,marketplace,periodic_send,plugin,port_refresh,timing,update}`、`shared_settings`、`shared_shell`（dock/顶栏/状态栏分发）、`state`、`ui/{bottom_panel,contributions,device_panel,dialogs,settings_panel,status_bar,tiles,toast,top_bar}`、`workbench_app`。

CLI/启动事实：

- `--apply-pending-update <exe>`：仅 Windows；在 eframe 启动前运行 helper。`crates/app/src/main.rs:30-48`。
- `--check-update-once`：拉取 `update.json`，成功打印 `version/date/download_url`，失败非零退出。`:50-69`。
- 启动时 `apply_pending_update`（Windows）。`:72-85`。
- `eframe::NativeOptions`：app_id `hardware-workbench`、初始 1280×820、`persist_window=true`、阻止 `with_maximized(false)`、Glow。`:87-102`。
- 启动顺序（测试钉住）：`apply_theme → setup_fonts → DataBus → waker → startup_config → theme_dir → activate_startup_theme → startup_panel_manager → startup_ui_state → startup_workbench → Self → apply_persisted_panel_settings → refresh_ports → rewrite_config_if_migrated`。`crates/app/tests/startup_order.rs:8-30`。
- `Drop`：保存配置 + `shutdown_serial`。`crates/app/src/app/mod.rs:380-388`。

---

## 3. 控制面 / 数据面契约

### 3.1 `AppCommand`（25 个，`crates/application/src/command/mod.rs:31-137`）

```text
RefreshPorts
RequestPort
RegisterNetworkPort { config: NetworkSerialConfig }
RemoveNetworkPort { port: PortId }
Connect { port: PortId, settings: SerialSettings }
SetSerialSettings { settings: SerialSettings }
Disconnect { port: PortId }
Reconnect { port: PortId }
CancelReconnect { port: PortId }
CancelTask { task_id: TaskId }
SendText { port: PortId, text: String }
SendHex { port: PortId, hex: String, strict: bool }
SendRaw { port: PortId, bytes: Vec<u8> }
SetDtr { port: PortId, value: bool }
SetRts { port: PortId, value: bool }
EnablePlugin { plugin_id: String }
DisablePlugin { plugin_id: String }
ReloadPlugins
RefreshMarketplace { url: String }
CheckForUpdate
DiscoverPlugins { roots: Vec<PathBuf> }
ExecutePluginCommand { plugin_id, command_id, context: serde_json::Value }
ClearTerminal
SetTerminalMergeWindow { ms: u64 }
SetTerminalMaxEntries { max: usize }
```

- 唯一 match：`command::execute`（`command/execute.rs:87-160`）。发送类命令统一走 `execute_send`：`is_network_port` → `plan_send` → `send_planned`（`:162-177`）。
- `CommandEffects`（`execute.rs:20-80`）是平台差异 seam：`refresh_ports/request_port/register_network_port/remove_network_port/connect/apply_serial_settings/disconnect/reconnect/cancel_reconnect/cancel_task/is_network_port/send_planned/set_signal/enable_plugin/disable_plugin/reload_plugins/discover_plugins/execute_plugin_command/refresh_marketplace/check_for_update/clear_terminal/set_terminal_merge_window/set_terminal_max_entries`。
- 默认实现：`discover_plugins`、`refresh_marketplace`、`check_for_update` 返回“不支持/由桌面组合根负责”；`clear_terminal` 默认 Ok。
- `CommandOutcome::{Done, Pending{task_id,message}}`（`command/mod.rs:142-151`）。
- `CommandError::{Transport,Storage,Plugin,InvalidState,InvalidCommand}`（`:16-28`）；`AppError` 加中文分类前缀（`error.rs:12-27`）。

### 3.2 任务模型

`TaskKind`（22，`task_model.rs:29-52`）+ 字符串（`:54-110`）：

```text
refresh_ports, request_port, connect_serial, connect_network,
reconnect_serial, reconnect_network, disconnect_serial, disconnect_network,
cancel_reconnect, set_dtr, set_rts, send_serial, send_network,
reload_plugins, discover_plugins, export_terminal, export_log, plugin_load,
marketplace_refresh, marketplace_install, update_check, remove_network_port
```

- `TaskState::{Pending,Running,Completed,Failed,Cancelled}`（`:14-22`）。
- `TaskSnapshot{id,kind:String,state,message}`（`:124-129`）。
- `TaskManager`（`task.rs:136-310`）：
  - `spawn(kind, work)`：每个任务一个线程。
  - `spawn_ordered(key, kind, work)`：每个 key 一条 FIFO runner 线程；传输命令用 `serial:<port>` 作 key，保证同端口顺序。
  - `cancel(id)` 置原子取消位；worker 在开始时/结束时检查。
  - `drain_events()` 把 `AppEvent` 应用到快照；`prune_finished` 保留上限 256，只淘汰终态，按 id 升序。
  - `active_task_id(kind)` 只返回 Pending/Running。
- `TaskResult`（11）：`PortsRefreshed`、`PlatformPortsRefreshed`、`Connected`、`Disconnected`、`Reconnected`、`TransportConnected`、`TransportDisconnected`、`TransportSent`、`TransportSignalChanged`、`PluginsDiscovered`、`FileExported`（`task.rs:24-36`）。
- `AppEvent`（4）：`TaskStateChanged{snapshot}`、`TaskCompleted{id,result}`、`TaskFailed{id,error}`、`TaskCancelled{id}`（`task.rs:39-45`）。

### 3.3 `AppEvent` 与 UI 查询

- `Workbench::tick(now)` → `poll_tasks`（`workbench.rs:191-193,934+`）；结果落到 transport/ports/plugins/reconnect 状态。
- UI 读侧：`query_transport` 返回 `TransportView`；`query_plugins` 返回 `PluginView`；`task_snapshots`。
- `UiEventSubscriptions` 只暴露 4 条 UI 事件流：`file_browse`、`contribution_set_value`、`set_status`、`serial_closed`（`workbench.rs:106-137`）。
- `EventSink`/`TransportEndpoint` 是窄能力，不暴露 `Workbench` 内部（`workbench.rs:80-160`）。

### 3.4 DataBus topic（28 个常量，`crates/core/src/lib.rs:106-135`）

| 组 | topic |
|---|---|
| 传输 | `transport.serial.default.rx`, `transport.serial.default.tx`, `transport.serial.opened`, `transport.serial.closed` |
| 协议 | `protocol.pid.sample`, `protocol.imu.attitude` |
| 日志 | `log.system` |
| 面板 | `ui.panel.create`, `ui.panel.remove`, `ui.panel.set_values` |
| 表单 | `ui.form.changed`, `ui.form.action`, `ui.form.set_value`, `ui.form.set_enabled`, `ui.form.set_visible`, `ui.form.file_browse`, `ui.form.file_selected` |
| 表格 | `ui.table.set_rows`, `ui.table.append_rows`, `ui.table.remove_rows`, `ui.table.clear`, `ui.table.selection_changed` |
| 贡献控件 | `ui.contribution.set_value`, `ui.set.status` |
| 插件命令 | `plugin.command.execute`, `plugin.command.registered`, `plugin.command.unregistered` |
| 测试 | `test.result` |

补充事实：

- transport 的 `serial_topics::{SERIAL_RX,SERIAL_TX}` 与 core 的 `SERIAL_RX/TX` 字符串相同（`crates/transport/src/lib.rs:66-69`）。`[V]`
- 生产代码还使用非常量 topic 字符串：`transport.serial.rx`（压力测试/旧命名）、`transport.network`（日志 source）、`ui.dynamic`（日志 source）、`protocol.gauge`（gauge 默认）、`protocol.*` 前缀（图表默认）。`[V]`
- `TopicFilter::MetadataEq` 匹配 `metadata` 字符串值；`serial.closed` 的结构化负载由 `serial_closed_from_event` 解析（`port`/`baud_rate`/`reason`，缺 reason 按 `user_close`）。`[V]`
- 插件可发布的 topic 被限制：`ctx.bus.publish` 拒绝 `ui.`、`transport.`、`log.`、`plugin.` 前缀；插件域名应使用 `protocol.*`。`[V]`（`lua_host/api/bus.rs`，文档 `docs/plugins/lua-api.md:106-136`）

### 3.5 DTO 目录

| 层 | DTO / 字段 |
|---|---|
| core | `Event{id,timestamp_ms,topic,source,direction,payload,metadata}`、`Payload{Empty,Bytes,Text,Json}`、`NetworkSerialConfig{host,port,api_key}`、`LineEnding` |
| platform | `PortId`、`PortDescriptor{id,label,kind,vendor_id,product_id,authorized}`、`SerialSettings{baud_rate,data_bits,stop_bits,parity}`、`TransportCapabilities`、`FileId`、`FileHandle`、`FileBlob{name,mime,bytes}` |
| application/transport | `PortView{id,label,kind,detail,vendor_id,product_id,authorized}`、`SerialConfigView{port_name,baud_rate,data_bits:String,stop_bits:String,parity:String}`、`PortStatusView{open,port_name,baud_rate,connecting}`、`TransportView{capabilities,ports,open_ports,statuses,connected,connecting,settings,config,auto_reconnect,status}` |
| application/task | `TaskId`、`TaskSnapshot`、`TaskState`、`TaskKind`、`TaskResult`、`AppEvent` |
| application/plugin | `PluginStateView`（6）、`PluginDiagnosticSeverityView`、`PluginDiagnosticView{severity,code,plugin_id,path,message}`、`PluginCommandView{id,title}`、`PluginUiContributionView{id,slot,kind,title,command,tooltip,order,enabled,visible,record_send_input,default}`、`PluginPanelContributionView{id,title,kind,config}`、`PluginSettingView{id,title,kind,default,options,min,max,step,rows,description}`、`PluginContributesView`、`PluginSummaryView`（含 `registered/missing/undeclared_commands`）、`PluginView{summaries,diagnostics}` |
| application/marketplace | `MarketplacePluginView`（含 `manifest_url/main_url: Option<String>`）、`MarketplaceView{version,updated,plugins}`、`MarketplaceStatusView{registry,refreshing,error,installing}` |
| application/update | `UpdateInfoView{version,date,download_url,changelog}`、`UpdateStatusView{checking,info,error}` |
| application/terminal | `TerminalRecord`/`LiveTail`（id/first-last event/time/port/direction/bytes/continuation）、`TerminalItem{Sealed,Live}`、`TerminalStoreUpdate{changed_ids,removed_ids}`、`Continuation{Complete,Start,Middle,End}` |
| extension | `PluginManifest`、`LiveConfig`、`PluginContributes`、`PluginCommand`、`PluginUiContribution`、`PluginPanelContribution`、`PluginSetting`、`PluginDiagnostic`、`PluginSummary`、`PluginState` |
| testing | `TestRunReport`、`TestCaseResult`、`TestPacketLog`、`SerialPluginScenario`、`SerialScenarioStep`、`ScenarioData` |
| panels | `SendView`/`SendAction`、`SerialView`/`SerialAction`/`SerialTopBarView`、`StatusBarView`/`StatusBarAction`、`PluginPanelEvent`、`MarketplaceState`、`DynamicField`、`DataTableColumn` 等（§2.12） |
| marketplace/updater | `Registry`/`RegistryPlugin`、`UpdateInfo`、`UpdateManifest`、`CheckCache` |

DTO 事实：

- `MarketplacePluginView.manifest_url/main_url` 字段存在，但 `From<RegistryPlugin>` 固定填 `None`（`application/marketplace.rs:42-62`）；`RegistryPlugin` 结构本身也没有这两个字段。registry JSON 里有它们（5/5 条目），serde 会忽略未知字段。
- `PluginSummaryView` 把 `PluginSummary` 的 `PathBuf` 转成 `path: String`；UI 不接触 `PathBuf`。`application/query/mod.rs:119-144`。
- `TransportView` 只有一个定义（`application/transport.rs:185-198`）。

### 3.6 单一真相源（代码位置）

| 规则 | 唯一所有者 |
|---|---|
| `AppCommand` 路由 | `crates/application/src/command/execute.rs:87` |
| 发送路由/HEX 解码 | `crates/application/src/send_plan.rs` |
| 事件总线/背压 | `crates/databus/src/lib.rs` |
| `TransportView` | `crates/application/src/transport.rs` |
| 平台能力 DTO | `crates/platform/src/lib.rs` |
| 插件权限/ctx 域 | `crates/plugin_api/src/{capability,ctx}.rs` + `extension/src/spec.rs` |
| `workspace.json` schema | `crates/app/src/config.rs` |
| 布局模型 | `crates/panels/src/manager.rs` |
| 主题 | `crates/panels/src/theme.rs` |
| 插件清单模型/校验 | `crates/extension/src/manifest.rs` |

---

## 4. 插件契约

### 4.1 `plugin.json` 字段

模型 `crates/extension/src/manifest.rs:17-66`；文档 `docs/plugins/manifest.md:13-37`；schema `plugins/plugin.schema.json`（`required = id,name,version,runtime,main`）。

| 字段 | 必填 | 默认/说明 |
|---|---|---|
| `id` | 是 | 非空；安全路径片段：仅字母数字 `.-_`，不以 `.` 开头/结尾，不含 `..` |
| `name` | 是 | 非空 |
| `version` | 是 | 非空（不校验 semver） |
| `api_version` | 否 | 默认 `"0.1"`；当前唯一支持 `0.1` |
| `runtime` | 是 | 仅 `"lua"` |
| `main` | 是 | 实时入口回退；必须是非空、插件根内相对路径；拒绝绝对路径、`..`、盘符、`\` |
| `permissions` | 否 | 顶层权限回退 |
| `description/author/homepage/repository/license/category/icon` | 否 | 市场元数据 |
| `contributes` | 否 | 默认空：commands/ui/panels/settings |
| `live` | 否 | `{main?,permissions?,subscriptions[]}`；缺失字段回退顶层 |
| `$schema` | 否 | 仅编辑器使用；宿主忽略（`docs/plugins/manifest.md:5-11`） |

校验（`manifest.rs:68-176`）：

- id/name/version/runtime 非空；runtime ∈ `RUNTIMES`；id 安全；`live_main` 非空且安全相对路径。
- `commands[].id` 非空且唯一。
- `ui[].id` 非空且唯一；`slot ∈ UI_SLOTS`；`kind ∈ UI_KINDS`；`command` 若填写必须指向已声明命令。
- `panels[].id` 非空且唯一；`kind ∈ PANEL_KINDS`。
- `settings[].kind ∈ SETTING_KINDS`。
- 不校验 `settings[].id/title` 非空、不校验版本格式、不校验 `contributes` 之外的未知字段（schema 的 `additionalProperties` 不等同于运行时）。

扫描/加载顺序（`manager.rs:150-245`）：

1. 只读根目录的直接子目录；没有 `plugin.json` 跳过。
2. JSON 解析失败 → `manifest_parse_error` 诊断（Error），跳过。
3. `api_version` 不支持 → `unsupported_api_version` 诊断（Warning），跳过。
4. `manifest.validate()` 失败 → `manifest_validation_error`（Error），跳过。
5. 权限超白名单 → `permission_denied`（Error），跳过。
6. 通过者成为候选；`apply_scan` 应用，目录消失的插件停止运行时并清记录；重复 id 时运行中的保留、另一个跳过并推 `duplicate_plugin_id` 诊断。

### 4.2 API 版本 / runtime

- `CURRENT_PLUGIN_API_VERSION="0.1"`、`SUPPORTED_PLUGIN_API_VERSIONS=["0.1"]`（`manifest.rs:9-10`）。
- `RUNTIMES=["lua"]`（`extension/src/spec.rs:6`）。
- 内部宿主实现可重写（`docs/compatibility.md:11-25`）。

### 4.3 权限

白名单 `LIVE_PERMISSIONS`（`extension/src/spec.rs:7-19`），11 个：

```text
bus, log, serial, ui, storage, timer, testing, dialog,
fs.read.user_selected, task, config
```

`live.permissions` 覆盖顶层 `permissions`（`manifest.rs:183-189`）；任一权限不在白名单即 `PermissionDenied`（`permission.rs:20-31`）。

权限 → `ctx` 域（`plugin_api/src/ctx.rs:16-61` + `lua_host/lib.rs` 安装处）：

| 权限 | `ctx` 域 | 说明 |
|---|---|---|
| 无 | `ctx.plugin`, `ctx.now_ms()`, `on_disable`, `ctx.commands` | 总是安装 |
| `log` | `ctx.log` | 5 级日志 → `log.system` |
| `bus` | `ctx.bus` | publish/history/wait/subscribe/on/off |
| `serial` | `ctx.serial` | open/close/send/expect/read_line 等 |
| `ui` | `ctx.ui` | 动态面板/值/表格/状态 |
| `timer` | `ctx.timer` | after/every/cancel |
| `storage` | `ctx.session` | 运行期内存 KV |
| `dialog` | `ctx.dialog` | open_file |
| `fs.read.user_selected` | `ctx.fs` | 仅读对话框授权路径 |
| `task` | `ctx.task` | 协程任务 |
| `config` | `ctx.config` | 持久化 KV + profile |
| `testing` | `ctx.test` | 测试辅助 |

事实性不一致：

- `PluginCapability::Process` 与 `from_permission("process")` 存在（`plugin_api/src/capability.rs:13,45`），但 `LIVE_PERMISSIONS` 不含 `process`，清单声明 `process` 会被权限白名单拒绝。`[V]`
- `LuaRunConfig::default()` 的默认权限是 7 个（`bus,log,serial,ui,storage,timer,testing`），不含 `dialog/fs/task/config`；只用于测试脚本等默认路径，不是清单默认。`[V]`
- `ExtensionError::PermissionDenied` 的文案是“声明了白名单外权限”，与浏览器串口授权拒绝是两件事；测试专门防止撞句（`crates/extension/tests/error_wording.rs:234-252`）。`[V]`

### 4.4 `contributes` 枚举（`spec.rs:20-40`）

- `PANEL_KINDS`：`chart, form, attitude, gauge, table`。
- `UI_SLOTS`：`send.toolbar, top_bar.left, top_bar.right, status_bar.left, status_bar.right`。
- `UI_KINDS`：`button, small_button, separator, label, status, toggle, progress`。
- `SETTING_KINDS`：`text, number, boolean, checkbox, select, slider, textarea, serial`。
- `panels[].config` 是 `#[serde(flatten)] BTreeMap`；宿主把额外字段原样并入 `ui.panel.create`，与动态面板同一协议（`manifest.rs:334-354`；`manager.rs:700-715`）。
- 生成物：`plugins/plugin.schema.json` 与 `docs/plugins/spec.generated.md` 由 `cargo run -p tool-extension --example sync_plugin_spec` 从 `spec.rs` 常量覆写（`spec.rs:41-116`）。

### 4.5 `ctx.*` API 与语义

完整参考 `docs/plugins/lua-api.md`。重写必须保留的行为摘要：

通用：

- `ctx.plugin{id,name,version,api_version,runtime,root,permissions,contributes}` 只读。
- `ctx.now_ms()` 整数毫秒。
- `ctx.commands.register/unregister/list/execute`；无权限；`register` 广播 `plugin.command.registered`，`unregister` 广播 `unregistered`。
- `on_disable(callback)`：停用时先取消任务再调用；回调抛错只记 warn。

`ctx.bus`：

- `publish(topic,payload)` 拒绝 `ui./transport./log./plugin.` 前缀。
- `history(topic_prefix?)` 最多 100 条，返回事件表**不含 metadata**。
- `wait(topic,timeout_ms=1000)` 精确；`subscribe(prefix,timeout_ms=1000)` 前缀；顶层同步等待，超时 nil。
- `on(topic,callback)`/`off(topic)`：显式 `*` 后缀才前缀匹配；回调存在即插件保持运行。
- 事件表：`id,timestamp_ms,topic,source,direction("internal"/"rx"/"tx"),payload(空→nil,bytes/text→string,json→table),metadata`。

`ctx.serial`：

- 端口名比较大小写不敏感。
- `list()`, `devices()`, `open(config)`, `close()`, `close_port(port)`；`open` 字段别名 `port/port_id`、`baud`；data/stop/parity 只接受特定字符串。
- `send_to`, `send_hex_to`, `write_line`（缺 `\n` 自动补）, `status_port`, `open_ports`, `flush_rx`, `read_line`。
- `expect/expect_from/request` 默认 1000ms；`read_line` 默认 5000ms；`write_line_and_expect` 默认 300000ms。
- 模式：`re:<regex>`（Rust regex、大小写敏感、支持 `(?i)`）、`^prefix`、其他子串；`re:`/`^` 先跳过行首 `(...)` 固件前缀；非法正则不匹配并 warn；编译缓存上限 256。
- `read_line`/`write_line_and_expect` 必须在 `ctx.task.start` 协程内；否则报“必须在 ctx.task 协程内调用”。
- 顶层 `expect` 同步阻塞并订阅事件，不消费行缓冲；协程内逐行消费未命中行（丢弃）。
- 超时/取消：`err="timeout"`/`"cancelled"`；`write_line_and_expect` 的 `resp.result={name,line,elapsed_ms}`，`elapsed_ms` 当前恒 0。
- `patterns` 项 `{name?,pattern,action?}`，`action` 为 `return`（默认）或 `continue`；`continue_resets_timeout`、`delimiter`（仅 `\n`）、`flush_before_send`（默认 true）。
- 每 tick 最多扫描 64 行候选（`lua_host/api/task.rs` `drain_expect_candidates`）；每 tick 最多 resume 50 协程。

`ctx.ui`：

- `create_chart/form/attitude/gauge/table`；`remove_panel/get_panel/set_value/set_values/set_enabled/set_visible/set_contribution_value/set_status`；`table_set_rows/append_rows/remove_rows/clear`。
- 创建配置必须表且含 `id`；`title` 缺省为 id；已声明面板由宿主托管，`create_*`/`remove_panel` 报错。
- 默认：chart 未给 topic 时 `topic_prefix="protocol."`；attitude 默认 `protocol.imu.attitude`；gauge 默认 `protocol.gauge`；form fields 默认空。
- `create_form` 字段 kind：`text,number,boolean/bool/checkbox,select/choice/enum/dropdown,slider/range,button,textarea,file,progress,status,label,serial/serial_port/comport,separator`（大小写不敏感）。
- `ui.form.changed` payload `{panel_id,values}`；`ui.form.action` payload `{panel_id,field_id,kind:"button_clicked",action,values}`。
- gauge `set_value(panel,"value",f64)` / `set_value(panel,"status",text)`；颜色名 `green/yellow/red/blue/cyan/purple|magenta/orange`。

`ctx.timer`：`after(ms,cb)`、`every(ms,cb)`（间隔 `max(ms,1)`）、`cancel(id)`；定时器存在即保持运行。

`ctx.task`：

- `start(config,fn)`（同 id 在跑报错）、`cancel/pause/resume/list`。
- config：`id` 必填；`title` 默认 id；`cancellable/pausable` 默认 true。
- task 方法：`is_cancelled/is_paused/sleep_ms/wait_if_paused/set_progress/set_progress_percent/set_status/log`。
- 任务对象元表暴露 state 字段；`list()` 摘要含 id/title/cancelled/paused/finished/progress_*/status/error。

`ctx.dialog`：`open_file(config?)`，可选 `title/filters[{name,extensions}]`，空 filters 用“所有文件”；宿主 100ms 轮询，插件停止返回 nil；选中路径授权给该插件。

`ctx.fs`：只读 `ctx.dialog.open_file` 授权路径。`read_text`（上限 16 MiB）、`read_lines`（整本读入）、`read_lines_stream`（流式、去 `\r\n`）。

`ctx.config`（权限 `config`）：

- `get(key,default?)`/`set`/`remove`/`keys`。
- `profile_list/load/save/delete`；profile 存在 `$profiles` 对象下，列表过滤系统保留键。
- 持久化到 `<config_dir>/HardwareWorkbench/plugin-config/<sanitized-id>.json`。

`ctx.session`（权限 `storage`）：内存 `get/set/keys`，值必须字符串，停止即丢。

`hw.codec` / `hw.utils`：宿主预注册，插件可 `require`；`package.preload` 冻结只读，不能注入新模块。

### 4.6 沙箱与线程

`crates/lua_host/src/lib.rs`：

- 移除 `dofile`、`loadfile`、`load`、`package.searchpath`（`:246-260`）。
- `package.searchers` 只保留 preload（`:252-258`）。
- `package.preload` 替换为只读副本（`:950-981`）。
- 指令 hook 每 10,000 条（`:329`、`:799`），用于 stop/超时。
- 每个插件一个线程 + mlua + 事件队列；`LuaPluginRuntime::Drop` 置 stop 并最多等 500ms，超时 detach（`:163-177`）。
- live 插件 `LuaRunConfig.timeout_ms=0`（无脚本总超时；由 stop/hook 控制）；测试默认 5,000ms。
- 插件入口脚本最大 4 MiB，且 canonical path 必须仍在插件根内（`extension/manager.rs:910-929`）。

### 4.7 插件生命周期 / 事件泵

状态：`Discovered → Enabled/Running → Finished/Failed/Disabled`（`manifest.rs:386-394`）。

- `enable`：先收割停止线程；已在运行 → `AlreadyEnabled`；停机窗口 → `Stopping`；未知 → `NotFound`；runtime 非 lua → `UnsupportedRuntime`；成功读脚本、组装 `LuaRunConfig`、`run_plugin`、状态 Running、发布声明面板、日志“插件已启用”。
- `disable`：未知 → NotFound；先置 Disabled 防新面板；设 stop 并移入 `stopping_plugins`（不 join）；清注册命令；请求清理（面板/文件授权/行缓冲）。
- `is_stopping`：唯一权威停机谓词；回答前先收割。
- `summaries`：Running 时对账 `declared` vs `registered`，给出 `registered_commands/missing_commands/undeclared_commands`。
- `process_event`：
  - `plugin.command.registered/unregistered` 只更新管理表，不转发 Lua。
  - `ui.contribution.set_value` 不转发 Lua。
  - `plugin.command.execute` 先检查命令是否注册（未注册推 `command_not_found` 诊断），再转发。
  - `ui.form.changed` 若 `panel_id` 以 `.settings` 结尾，把 `values` 逐键写入 `ConfigStore`（插件设置自动持久化）。
  - 每个插件只收 `live.subscriptions` 匹配的事件；`ui.*`、`log.*`、`plugin.command.execute` 总是转发。
  - 每帧最多 500 条管理面事件；运行时队列 4096，满则丢并累计告警（每 1000 条一条系统日志）。

插件命令 payload（宿主 → Lua）：

- 固定：`plugin_id`、`command`、`origin`（宿主派发为 `host.command`；`ctx.commands.execute` 为 `lua.commands.execute`）。
- UI contribution 点击额外：`contribution_id`、`slot`、`kind`、`command`、`context`；toggle 再加 `state`。
- `context`：非 `send.*` 只有 `{slot}`；`send.*` 含 `send{input,target_port,target_port_open,hex_mode,line_ending{label,suffix},periodic_enabled,periodic_interval_ms}` 与 `serial{selected_port,open_ports}`。
- 文档里提到的 `args` 字段不在当前宿主构造的 payload 中（`docs/plugins/lua-api.md:137-160` vs `crates/app/src/ui/contributions.rs:238-290`）。`[V]`

插件声明面板：`enable` 时对每个 `contributes.panels` 发 `ui.panel.create`，payload = `{id,title,kind}` + flatten 的 `config`，source `plugin:<id>`；清理时按声明发 `ui.panel.remove`（`manager.rs:700-750`）。

### 4.8 插件配置

`crates/lua_host/src/config.rs`：

- 路径：`<系统配置目录>/HardwareWorkbench/plugin-config/<sanitized_plugin_id>.json`（`manager.rs:69-77`）。
- 文件名清洗：非 `[A-Za-z0-9._-]` → `_`（`config.rs:269-279`）。
- 文档形状：`{ "schema_version": 1, "values": { ... } }`（`PluginConfigDocument`，`config.rs:10-16`）。
- v0：键直接在根对象 → 读取后立即写回 v1。
- 未来版本 > `CURRENT_SCHEMA_VERSION`（=1）：只读，`set/remove/profile_*` 返回错误；不覆盖。
- 损坏 JSON/非对象：隔离为 `.corrupt-*.backup` 后按空配置继续。
- 原子写走 `tool_core::config::atomic_write_json`（临时文件 + `.json.backup` + rename）。
- profile：`$profiles` 对象下的命名子对象；`profile_list` 不返回 `$profiles` 本身。

### 4.9 场景 DSL

模型 `crates/testing/src/lib.rs:84-168`；运行器 `crates/extension/src/scenario.rs:14-234`；文档 `docs/plugins/scenarios.md`。

- 场景：`{name, plugin_id, port="TEST", timeout_ms=1000, steps[]}`。
- 步骤（`action`）：
  - `rx {text|hex}`：向内存虚拟串口注入。
  - `execute {command, input?, payload?}`：发布 `plugin.command.execute`，context 含 `send{input,target_port,target_port_open}`。
  - `expect_tx {text|hex, timeout_ms?}`：精确匹配 topic/端口/字节。
  - `expect_no_tx {timeout_ms?}`：窗口内该端口不得有 TX。
  - `expect_event {topic, payload?, timeout_ms?}`：topic 精确；payload 对象子集匹配。
  - `wait {ms}`。
  - `cancel {command}`：执行取消命令。
- 超时：步骤缺省回退场景 `timeout_ms`；任一步失败记录 `step N: ...` 并立即停止，整个场景 Failed。
- 运行器使用真实 `PluginManager`、Lua、DataBus、`TransportManager` + 内存虚拟串口；开始发现插件、开虚拟口、启用插件；结束停用并关口。
- 报告：`TestRunReport{cases[{name,status,duration_ms,logs,assertions,error,raw_packets}]}`。
- 手工入口：`cargo run -p tool-extension --example plugin_scenario -- plugins <scenario.json>`；非全 Passed 非零退出。
- 已接入 `cargo test`：`crates/extension/tests/serial_scenario.rs` 跑 `plugins/template.serial-chart/tests/serial.scenario.json`。

### 4.10 市场索引

- 客户端默认 URL：`https://raw.githubusercontent.com/Tydwdh/serial_tool/main/plugin-marketplace/registry.json`。
- `registry.json` 当前：`version=1`、`updated=2026-10-15T09:30:11Z`、5 个插件条目（见下）；每条含 `manifest_url`/`main_url`。
- schema `plugin-marketplace/registry.schema.json`：`additionalProperties:false`；必填 `id,name,version,api_version,description,download_url,sha256,size`；`api_version` enum `["0.1"]`；`download_url` https；`sha256` 64 hex。
- 发布脚本 `plugin-marketplace/scripts/publish.ps1`：校验 manifest id/version → 以 `<id>/` 为 zip 根打包（排除 `.git`、`.tmp/.bak`）→ 拒绝危险扩展名 → 算 SHA256/size → 复制 manifest → 更新/新增 registry 条目（含 `manifest_url/main_url`）→ 写回 UTF-8 无 BOM。
- 当前 registry 5 条：[V]

| id | version | permissions | size | zip SHA256/大小与 registry |
|---|---|---|---:|---|
| `demo.widget-showcase` | 0.1.0 | bus,log,ui,timer | 2490 | 一致 |
| `template.file-tool` | 0.2.0 | bus,log,ui,storage,dialog,fs.read.user_selected | 2667 | 一致 |
| `template.hello` | 0.1.0 | bus,log,ui,storage | 2386 | 一致 |
| `template.serial-chart` | 0.1.0 | bus,log,serial,ui,storage | 3218 | 一致 |
| `gcode-sender` | 0.9.0 | bus,log,serial,ui,dialog,fs.read.user_selected,task,config | 15927 | 一致 |

- 磁盘另有 5 个历史 zip：`demo.gcode-sender/0.1.0,0.2.0`、`gcode-sender/0.6.0,0.7.0,0.8.0`；共 10 个 zip。`[V]`
- 安装目标：`<用户数据目录>/plugins/<plugin-id>/`；市场安装调用 `tool_marketplace::install_plugin`（`app/runtime/marketplace.rs:185-215`）。
- 客户端 `RegistryPlugin` 不反序列化 `manifest_url/main_url`；`MarketplacePluginView` 这两个字段恒 None。`[V]`

---

## 5. 配置与持久化

### 5.1 `workspace.json` v2

- 版本常量：`CONFIG_SCHEMA_VERSION = 2`（`crates/app/src/config.rs:22-25`）。
- 结构：`PersistedConfig`（`:28-77`）：

| 字段 | 类型 | 默认/说明 |
|---|---|---|
| `schema_version` | u32 | `alias="version"`；缺失按 v0 |
| `panels` | `PanelManager` | 布局（§5.2） |
| `selected_port` | `Option<String>` | |
| `baud_rate` | String | `"115200"` |
| `data_bits` | String | `"8"` |
| `stop_bits` | String | `"1"` |
| `parity` | String | `"none"` |
| `enabled_plugins` | `Vec<String>` | 启动时对 `Discovered` 状态逐个尝试启用 |
| `port_aliases` | `HashMap<String,String>` | |
| `port_groups` | `HashMap<String,String>` | |
| `send_history` | `Vec<String>` | UI 上限 `MAX_SEND_HISTORY=200`（`app/state.rs:244`） |
| `line_ending` | `LineEnding` | `None/Lf/Cr/Crlf`，裸变体名 |
| `port_profiles` | `HashMap<String,PortProfile>` | `PortProfile{baud_rate,data_bits,stop_bits,parity}` 都是 String |
| `auto_reconnect` | bool | 默认 true |
| `monospace_font_size` | f32 | 默认 13.0；启动 clamp 10..24 |
| `ui_theme` | `AppTheme` | 旧字段；`skip_serializing`，仅迁移 |
| `theme_path` | `Option<String>` | `alias="custom_theme_path"`；相对 theme_dir 或绝对 |
| `terminal_merge_window_ms` | u64 | 默认 5（注释写 5；文档一致） |
| `terminal_max_entries` | usize | 默认 **50_000**（注释写“默认 2000”，`config.rs:63-67`） |
| `log_max_entries` | usize | 默认 **50_000**（注释写“默认 2000”） |
| `network_proxy_url` | `Option<String>` | 市场/更新代理 |
| `network_ports` | `Vec<NetworkSerialConfig>` | 网络串口 |

- 版本规则（`:137-177`）：
  - `schema_version` 优先，历史 `version` 兜底；非整数不算声明。
  - 未声明按 v0：迁移 `custom_theme_path → theme_path`，删除 `version`，写入 `schema_version=2`。
  - `version > 2`：返回 `FutureVersion`，本次只读/默认，不写回。
  - 解析失败：隔离为 `workspace.json.corrupt-<ms>[-n].backup`，回退默认。
- 加载（`:179-226`）：先读主路径；不存在时尝试旧路径 `CWD/workspace.json`，成功则写主路径；否则 NotFound。
- 物理路径：`dirs_next::config_dir()/HardwareWorkbench/workspace.json`（`:228-236`）；Windows `%APPDATA%\HardwareWorkbench\`，Linux `~/.config/HardwareWorkbench/`。
- 保存：`build_config_snapshot` + `write_native_json`（`:280-342`）；`NativeSettingsStore` 以“根目录 + 文件名”寻址。
- 写入时机：启动迁移回写、60 秒 autosave（`app/runtime/autosave.rs:6-14`）、Drop。

**原子性/备份实测（与文档矛盾）**：

- `NativeSettingsStore::save`：创建根目录 → 写 `workspace.<pid>.tmp` → `rename`；Windows `AlreadyExists` 时 `remove_file(dest)` 再 rename。**没有 `.backup` 拷贝**。`crates/platform/src/storage.rs:213-234`。`[V]`
- `tool_core::config::atomic_write_text` 才做“先写 temp、fsync、若目标存在则复制到 `.json.backup`、再 rename”；workspace 生产保存路径不使用它（`atomic_write_json` 在 `app/config.rs` 仅 `#[cfg(test)]` 导入）。`crates/core/src/lib.rs:37-68`、`crates/app/src/config.rs:5-6`。`[V]`
- `docs/compatibility.md:27-41` 与 `README.md` 写“原子写 + 旧文件 `.backup` 保持”；当前 workspace 代码只满足“原子替换”，不产生 `.backup`。卸载器仍清理 `workspace.json.backup`（历史兼容）。`[V]`
- 插件配置与主题走 core 的 atomic write，**会**产生 `.json.backup`。`[V]`

### 5.2 布局持久化

`PanelManager`（`crates/panels/src/manager.rs:933-957`）：

```text
active_tab: PanelId
layout_version: u32        // 当前 1；<1 时重置为默认监视布局
dock: DockLayout           // 旧布局，保留读取/迁移
tiles: Option<TilesLayout> // 新布局；None 表示从 dock 迁移
```

`DockLayout`（`:208-224`）：`bottom_visible(default true)`, `right_visible(default false)`, `bottom_size(420.0)`, `right_size(320.0)`, `center/bottom/right: DockStack{tabs,active}`。旧默认：center = terminal+logs，bottom = sender，right = devices。`[V]`

`TilesLayout`（`:273-320`）：

```text
tree: egui_tiles::Tree<PanelId>
main_tabs / bottom_tabs / right_tabs: TileId
plugin_panel_owners: BTreeMap<String,String>   // 动态面板 -> 插件 id
plugin_groups: BTreeMap<String,TileId>         // 插件 -> 父标签容器
bottom_panes / right_panes: Vec<PanelId>       // 区域被剪掉后重建用
```

- `PanelId` 序列化为扁平字符串；反序列化兼容旧 `{"dynamic":"abc"}` 对象并迁移成 `"dynamic:abc"`（`:85-129`）。
- 默认 `TilesLayout::current_default`（`:375-421`）：main = terminal+logs；bottom = sender；right = devices；main/bottom 份额 0.72/0.28；root 0.76/0.24；right 隐藏。
- `ensure_tiles_layout`：`layout_version < 1` 时重置；根不存在/不可用回退默认；`layout_version` 迁移会清空旧 dock。
- 插件动态面板分组：`add_to_plugin_tabs`/`reconcile_plugin_groups`/`plugin_group_id`（`:620-844`）。
- 设置/插件页不注册进 Dock，改为“更多”浮动窗口；启动时清理旧工作区里的这两个标签（`app/src/app/mod.rs:241-253`）。

### 5.3 主题

- `AppTheme`（`panels/src/theme.rs:20-33`）：`LinearDark`（默认）、`OneDarkPro`、`OneDarkProFlat`、`OneDarkProDarker`、`OneDarkProMix`、`OneDarkProNightFlat`、`Custom`、`Latte`、`Frappe`、`Macchiato`、`Mocha`。
- `AppTheme::ALL` 10 个内置（不含 `Custom`）。
- 内置主题资源：`assets/themes/*.json` 10 个，`include_str!` 打包（`theme.rs:199-233`）。
- 用户主题：`user_themes_dir = <user_data_dir>/themes`（Windows = exe 目录；Linux = `~/.local/share/HardwareWorkbench/themes`）。
- `ThemeFile`（`:147-165`）：`schema_version`（alias `version`，默认 0，当前 `tool_core::CURRENT_SCHEMA_VERSION=1`）、`name`、`dark_mode?`、`base?`（内置主题）、`colors: BTreeMap<String,String>`、`ui: BTreeMap<String,String>`。
- v0 主题文件原地升级到 v1；未来版本拒绝加载；损坏隔离 `.corrupt-*.backup`（`:282-326`）。
- `base` 继承深度 ≤8；`Custom` 不能作为 base；缺失颜色回落到同族实色（`:328-375`）。
- 内置主题路径/标识按文件名映射（`builtin_theme_path`/`builtin_theme_for_path`）。
- 主题路径持久化在 `workspace.json.theme_path`，相对 `theme_dir` 解析（`app/config.rs:274-282`）。

### 5.4 更新缓存 / 本地待更新标记

- 更新目录：`<config_dir>/HardwareWorkbench/update/`（Windows `%APPDATA%`；Linux `~/.config`）。`crates/updater/src/lib.rs:415-421`。
- 检查缓存：`update/check_cache.json`，`CheckCache{last_check_time,latest_version,had_update,sha256}`，TTL 24h；`sha256` 允许缺省（旧缓存/被改空 → 当作未命中重新拉取）。`:356-412`。
- 待更新标记：`update/update.json`，`UpdateManifest{version,sha256,downloaded_at}`。`:343-354`。
- 下载包：`update/hardware-workbench-app.zip`；临时 `.part`；下载完成前不落最终名。
- helper：`<config_dir>/HardwareWorkbench/updater/`，复制当前 exe 为 `hardware-workbench-updater-<pid>-<ms>.exe`，日志 `updater.log`。
- helper 流程：等主程序退出（800ms grace）→ 校验标记/zip SHA256 → 解压到 `update/extract_tmp` → 找 exe → 备份 `<exe>.bak` → 替换 exe → 复制 assets/docs/licenses/examples 等资源（拒绝危险扩展名）→ 删除 `.bak` → 清理 update 目录 → 重启。30s 等待重试，失败返回错误。`:556-810`。
- `--apply-pending-update` 在 eframe 前运行；`apply_pending_update` 在 Windows 启动时先跑；Linux 的 `tick_update` 被 `cfg(not(target_os="linux"))` 关闭，即 Linux 自动更新未启用（`app/runtime/update.rs:6-12`；`docs/RELEASE.md:6-12` 与 v2 发布说明）。
- 信任根：GitHub 仓库写权限 + TLS；无代码签名（`docs/RELEASE.md:107-135`）。

### 5.5 运行时数据目录

| 用途 | Windows | Linux |
|---|---|---|
| 程序/只读资源 | 便携：解压目录；安装器：`%LOCALAPPDATA%\Programs\HardwareWorkbench` | `/usr/lib/hardware-workbench/` |
| `workspace.json` | `%APPDATA%\HardwareWorkbench\` | `~/.config/HardwareWorkbench/` |
| 插件配置 | `%APPDATA%\HardwareWorkbench\plugin-config\` | `~/.config/HardwareWorkbench/plugin-config/` |
| 插件/主题/数据 | exe 目录（`app_dir`） | `~/.local/share/HardwareWorkbench/` |
| 更新/helper | `%APPDATA%\HardwareWorkbench\{update,updater}\` | `~/.config/HardwareWorkbench/{update,updater}` |
| eframe 持久化 | `%APPDATA%\hardware-workbench\`（app_id） | `~/.local/share/hardware-workbench/` |
| 日志目录 | exe 目录 `logs\`（打包创建） | 用户数据 `logs/`（文档口径；代码无 logger，见下） |

`app_dir`/`user_data_dir` 实现：`crates/app/src/bootstrap.rs:10-53`；app_id：`crates/app/src/main.rs:90`。

### 5.6 日志事实

- 全仓没有 `log::Log` 实现、`set_logger`/`set_boxed_logger` 或 `env_logger`（grep 无命中）。`[V]`
- 因此 `log::info!/warn!/error!` 目前没有 sink（`log` crate 语义：未安装 logger 时丢弃）。`[D]`
- `docs/performance.md:9-22` 说每 5 秒通过 `log::info!` 输出诊断行；代码确实在 `crates/app/src/perf.rs:167-197` 调 `log::info!`，但无 logger 后端。`[V]/[D]`
- 用户可见日志走 DataBus `log.system` / 面板，不是 `log` crate。`[V]`
- 打包脚本创建 `logs/`（`package.bat:73`），安装器也创建（`.iss:42`）；当前没有向该目录写文件的代码。`[V]`

---

## 6. 测试资产（实测 686）

### 6.1 计数口径

- 统计 `^\s*#\[test\]` 或 `^\s*#\[tokio::test\]`；无 `tokio::test` 命中的证据（全为 `#[test]`）。
- 总数 **686**：`crates/*/src` 内联 **581** + `crates/*/tests` 集成 **105**；`vendor/egui_tiles` 的 7 个已含在 581 中。
- `#[ignore]` **7**：5 个 timing + 2 个压力。默认运行 679；CI 的 `--all-targets` 会编译全部，`--ignored` 另跑指定压力。
- 平台门控：
  - 4 个测试直接带 cfg：1 个 `target_os="linux"`、1 个 `unix`、2 个 `windows`。
  - `crates/transport/src/windows_native.rs` 整个模块由 `#[cfg(windows)]` 门控，含 4 个测试；Linux 不编译。
  - 其余 682 个无直接 cfg。`[V]`
- 由于不运行测试，**各平台实际 passed 数未知** `[U]`；静态属性共 686。

### 6.2 按 crate 分布

| crate | 测试数 | 其中集成 | 备注 |
|---|---:|---:|---|
| `tool-panels` | 222 | 0 | 全内联；终端/表格/管理器/图表/仪表/动态面板 |
| `tool-lua_host` | 124 | 0 | `convert.rs` 57、`lib.rs` 31、`codec.rs` 17、`api/serial.rs` 9 等 |
| `hardware-workbench-app` | 70 | 36 | 内联 34（config 10、timing 7、toast 6、reconnect 5、state 3、settings 2、perf 1） |
| `tool-transport` | 50 | 0 | 含 Windows FFI/worker/错误翻译/虚拟串口 |
| `tool-application` | 49 | 28 | 内联 21（terminal_store 8、send_plan 7、task 3、transport 2、task_model 1） |
| `tool-extension` | 47 | 16 | 内联 31（manager 17、lib 8、manifest 3、spec 2、scenario 1） |
| `tool-updater` | 31 | 0 | 含缓存/URL/SHA/zip/网络代理 |
| `tool-core` | 30 | 0 | Event/topic/HEX/LineEnding/schema |
| `tool-platform` | 25 | 25 | capabilities 11、storage wording 6、transport wording 8 |
| `tool-databus` | 14 | 0 | 含 1 个 ignored 压力 |
| `tool-marketplace` | 10 | 0 | registry/zip/SHA/id 校验 |
| `vendor/egui_tiles` | 7 | 0 | 库自身用例 |
| `tool-plugin-api` | 6 | 0 | value/ctx |
| `tool-testing` | 1 | 0 | 报告 store |
| **合计** | **686** | **105** | |

### 6.3 单元测试高密度文件（>5 个）

`lua_host/convert.rs` 57；`transport/lib.rs` 44；`panels/terminal.rs` 34；`lua_host/lib.rs` 31；`core/lib.rs` 30；`updater/lib.rs` 23；`panels/lib.rs` 22；`panels/table.rs` 21；`panels/manager.rs` 19；`extension/manager.rs` 17；`lua_host/codec.rs` 17；`panels/gauge.rs` 16；`databus/lib.rs` 14；`panels/dynamic/mod.rs` 14；`panels/dynamic/schema.rs` 14；`panels/log.rs` 13；`app/config.rs` 10；`marketplace/lib.rs` 10；`panels/attitude.rs` 10；`panels/search.rs` 10；`panels/theme.rs` 10；`panels/sender.rs` 9；`lua_host/api/serial.rs` 9；其余每个文件 ≤8。`[V]`

### 6.4 集成测试文件（16 个，105 个）

| 文件 | 数 | 类型 / 钉住什么 | 迁移决策 owner |
|---|---:|---|---|
| `crates/application/tests/headless.rs` | 22 | 无头契约：命令派发/查询、发送路由、网络端口两种命名、插件启停、中文错误、事件发布、网络发送、周期发送、重连、DTR/RTS、端口刷新 | 05（应用层契约） |
| `crates/app/tests/manifest_deps.rs` | 13 | Cargo 清单解析元测试：重命名/引号键/target/workspace alias/防空转 | 05 |
| `crates/app/tests/installer_uninstall_scope.rs` | 6 | 安装器卸载范围 vs 运行时写入；app_id 跨文件一致；反向自检 | 05/06 |
| `crates/platform/tests/capabilities.rs` | 11 | 平台 DTO/能力/存储文件服务 | 05 |
| `crates/platform/tests/transport_error_wording.rs` | 8 | 平台传输错误 6 变体中文 + 与 transport 重叠文案一致 | 05 |
| `crates/platform/tests/storage_error_wording.rs` | 6 | 存储错误 3 变体中文 + 单层框架 + 不与传输撞句 | 05 |
| `crates/extension/tests/error_wording.rs` | 12 | 插件错误 8 变体逐字中文 + 外来细节 + 不撞浏览器授权句 | 05 |
| `crates/app/tests/architecture.rs` | 5 | presentation/组合根边界 + 源码形状 + 无 wasm | 04/05 |
| `crates/application/tests/architecture.rs` | 5 | 非 presentation 不依赖 UI + 根清单别名 + 全成员覆盖 | 04/05 |
| `crates/app/tests/reconnect_wiring.rs` | 5 | 重连接线形状：唯一驱动/消费者/退避/时钟 | 05 |
| `crates/extension/tests/gcode_file_dialog.rs` | 3 | 真实宿主：对话框→授权→读文件→按行发送；取消 | 05 |
| `crates/app/tests/lint_exemptions.rs` | 3 | `#[allow]` 清单 + manifest `[lints]` + rustflags | 05 |
| `crates/app/tests/plugin_restart_handoff.rs` | 2 | 重启交接用类型化谓词、不看错误文案 | 05 |
| `crates/app/tests/startup_order.rs` | 2 | `WorkbenchApp::new` 15 步顺序 | 05 |
| `crates/application/tests/transport_error_sites.rs` | 1 | 3 个不可驱动错误出口仍走中文映射器 | 05 |
| `crates/extension/tests/serial_scenario.rs` | 1 | 仓库模板场景自动回归 | 05 |

### 6.5 架构守卫

见 §1.3。归属：依赖方向/根清单/无 wasm/端口投影/卸载范围/lint 棘轮属于 ticket 04（目标边界）+ 05（重写守卫）；安装器范围跨 05/06。

### 6.6 headless 契约（22 个，`crates/application/tests/headless.rs`）

| 行 | 测试 |
|---:|---|
| 16 | `headless_workbench_can_dispatch_and_query` |
| 185 | `send_routing_dispatches_by_port_kind_and_rejects_invalid_hex` |
| 315 | `network_port_ids_are_recognized_in_both_naming_forms` |
| 385 | `plugin_enable_disable_transitions_state_and_rejects_unknown_ids` |
| 577 | `plugin_failures_reach_the_user_in_chinese` |
| 728 | `file_export_failures_reach_the_user_in_chinese` |
| 801 | `plugin_restart_handoff_relies_on_the_stopping_predicate` |
| 934 | `event_emission_reaches_bus_subscribers_from_all_publishers` |
| 1236 | `send_bytes_reach_a_connected_network_port` |
| 1453 | `periodic_send_endpoint_uses_the_shared_send_plan` |
| 1546 | `sending_to_a_port_that_was_never_opened_reads_in_chinese_on_both_entry_points` |
| 1615 | `reconnect_gives_up_at_once_on_a_port_that_cannot_be_opened` |
| 1664 | `reconnect_failure_words_are_translated_before_they_reach_the_user` |
| 1707 | `network_reconnect_takes_the_network_branch` |
| 1767 | `reconnecting_the_same_port_twice_cancels_the_first_loop` |
| 2057 | `connecting_a_serial_port_reports_chinese_words_for_both_failure_shapes` |
| 2121 | `disconnecting_a_port_that_will_not_finish_closing_reports_chinese` |
| 2205 | `sending_over_a_network_port_that_was_never_connected_reads_in_chinese` |
| 2233 | `toggling_dtr_or_rts_on_a_port_that_was_never_opened_reads_in_chinese` |
| 2296 | `refreshing_and_requesting_ports_do_not_leak_the_platform_display_frame` |
| 2346 | `network_ports_connect_and_reconnect_in_both_naming_forms` |
| 2439 | `network_port_commands_in_the_id_form_share_the_canonical_port` |

### 6.7 插件 / 场景测试

- 场景单测：`crates/extension/src/scenario.rs:305 scenario_covers_retry_cancel_and_timeout`（真实插件 + 虚拟口；3 次 PING + 取消 + 80ms `expect_no_tx`）。
- 模板场景集成：`crates/extension/tests/serial_scenario.rs:13 bundled_serial_chart_scenario_passes`（仓库 JSON，`rx` + `expect_event` + `invalid` + `expect_no_tx` 50ms）。
- G 文件宿主端到端：`crates/extension/tests/gcode_file_dialog.rs` 3 个（文件、像路径的 G-code、取消）。
- 手工入口：`crates/extension/examples/plugin_scenario.rs`。
- 已知问题：`scenario_covers_retry_cancel_and_timeout` 的 `ExpectNoTx` 窗口 80ms 被 `docs/known-gaps.md:73-82` 记为**该用例头号红因**；取消派发实测最坏 ≈3.3s，步骤前已在 backlog 的 TX 也算违规。`[V]`

### 6.8 UI smoke

真正构造 `egui::Context`/`RawInput` 驱动面板的测试只有 **8 个**：

- `crates/app/src/ui/settings_panel.rs:config_location_rows_fit_the_card_at_all_widths`
- `crates/panels/src/design/layout.rs:field_row_keeps_actions_inside_and_aligns_columns`
- `crates/panels/src/design/layout.rs:field_row_stacks_below_breakpoint`
- `crates/panels/src/dynamic/form_render.rs:dynamic_form_text_row_fits_narrow_panel`
- `crates/panels/src/table.rs:latest_panel_interaction_owns_keyboard_copy`
- `crates/panels/src/table.rs:clipboard_helper_queues_one_feedback_message`
- `crates/panels/src/table.rs:injected_pointer_events_reach_the_input_reads`
- `crates/panels/src/terminal.rs:an_unsealed_long_line_is_laid_out_in_full`

没有任何测试构造 `WorkbenchApp` 或 `eframe::CreationContext`；启动/重连/重启交接/dock 渲染改用源码形状守卫。`[V]`（`crates/app/tests/startup_order.rs:1-6`、`reconnect_wiring.rs:1-13`、`plugin_restart_handoff.rs:1-11`）

### 6.9 性能压力

- CI 压力门禁：`cargo test -p tool-panels -p tool-databus -- --ignored`（`.github/workflows/ci.yml:49-50`）。
- `pressure_3mbps_rx_publish_and_drain`（`databus/src/lib.rs:758-793`，ignored）：1,000 条 375B 文本事件，断言无损订阅 `queued=1000` 且 `drained=1000`；耗时只打印。
- `pressure_50k_rows_stays_indexed`（`panels/src/virtual_list.rs:359-421`，ignored）：50k 行、10,000 个滑动 offset，断言窗口盖住 viewport+overscan、`len=50000`、`total_height=2941*32+47059*16=847,056`；耗时只打印。
- 5 个计时测试（`app/runtime/timing.rs:101,112,123,134,145`，均 ignored）：100µs/1ms/10ms/100ms 精度与 no-drift；`spin_wait_no_drift` 调用 Windows 实时优先级。
- 运行时诊断：每 5 秒 `log::info!`（但无 logger sink，§5.6）；字段包括 frame p50/p95/p99、rx/tx、事件/秒、terminal/log ingest/render、DataBus publish、订阅 backlog/drop、plugin callback、chart render（`app/src/perf.rs:8-30,167-197`）。

### 6.10 文案/契约测试

- 插件错误：`crates/extension/tests/error_wording.rs` 12 个；8 个 `ExtensionError` 变体逐字中文，不写 `_ =>`。
- 平台传输错误：`crates/platform/tests/transport_error_wording.rs` 8 个；6 变体 + 与 transport 侧重叠文案一致。
- 存储错误：`crates/platform/tests/storage_error_wording.rs` 6 个；3 变体 + 载荷单层框架 + 不与传输撞句。
- transport 自身：`crates/transport/src/lib.rs` 内联 `translate_error_covers_all_variants` 等 3 个文案测试。
- 安装器/启动/重连/交接：见 §6.4。

### 6.11 每个测试的归属

归属按“被测子系统 / 重建时的资产所有者”给；**是否原样移植、重写或删除由 ticket 05 决策**。

| 测试组 | 数量 | 子系统所有者 | 当前形态 |
|---|---:|---|---|
| `panels` 内联（terminal/log/table/sender/serial/manager/theme/chart/gauge/attitude/dynamic/design） | 222 | `tool-panels` | 单元 + 8 个 egui 驱动 |
| `lua_host` 内联（convert/codec/api/lib/config/host_services） | 124 | `tool-lua-host` | 单元/VM 集成 |
| `application` 内联（terminal_store/send_plan/task/transport/task_model） | 21 | `tool-application` | 单元 |
| `application` headless | 22 | `tool-application` | 无头契约 |
| `application` architecture/transport_error_sites | 6 | `tool-application` + 组合根 | 边界/形状 |
| `app` 内联（config/timing/toast/reconnect/state/settings/perf） | 34 | `hardware-workbench-app` | 单元 + 5 ignored 计时 |
| `app` 集成（architecture/manifest_deps/installer/lint/restart/reconnect/startup） | 36 | `hardware-workbench-app` + 工具链 | 边界/形状/安装器 |
| `extension` 内联（manager/lib/manifest/spec/scenario） | 31 | `tool-extension` | 单元/真实 Lua |
| `extension` 集成（error_wording/gcode/serial_scenario） | 16 | `tool-extension` + 宿主 | 文案/端到端/场景 |
| `platform` 集成（capabilities/storage/transport wording） | 25 | `tool-platform` | 契约/文案 |
| `transport` 内联 | 50 | `tool-transport` | 单元/worker/FFI/文案 |
| `updater` 内联 | 31 | `tool-updater` | 单元/SHA/zip/代理 |
| `core` 内联 | 30 | `tool-core` | 单元 |
| `databus` 内联 | 14 | `tool-databus` | 单元 + 1 ignored 压力 |
| `marketplace` 内联 | 10 | `tool-marketplace` | 单元/仓库产物 |
| `plugin_api` 内联 | 6 | `tool-plugin-api` | 单元 |
| `testing` 内联 | 1 | `tool-testing` | 单元 |
| `vendor/egui_tiles` 内联 | 7 | `vendor/egui_tiles`（08） | 库单元 |

无法归属/待决策：0 个测试文件；唯一明确“待决策”的是 `scenario_covers_retry_cancel_and_timeout` 的 `ExpectNoTx` 半条契约（ticket 05，见 §7.2）。

### 6.12 测试脆弱性事实

- `ExpectNoTx`：见 §6.7；不是稳定同步手段。
- `app/runtime/timing.rs` 5 个测试依赖安静机器，已 ignore。
- `gcode_file_dialog` / `headless` 的网络/插件用例使用真实线程与真实 Lua；等待预算较大（headless 有 30s 级别的 settle）。
- 多个形状守卫依赖源码文本/函数名（startup_order、reconnect_wiring、plugin_restart_handoff、transport_error_sites、architecture 的端口投影）；重命名/搬文件会让它们失效，需要随 04/05 一起重写。

---

## 7. ADR、known-gaps、CHANGELOG

### 7.1 ADR（4 份，全部仍有效；无 0005）

| ADR | 约束 | 现状证据 | 替代状态 | owner |
|---|---|---|---|---|
| `docs/adr/0001-remove-web-edition.md` | 2.0.0 删除 Web/wasm/omniLua/Web CI；`v1.3.2` 最后含 Web；网络串口保留 | 无 wasm 目标守卫；`WEB_*` 能力常量仍在 platform 但无 Web 实现；文档/注释仍有旧 Web 叙述 | 无替代 ADR；约束仍有效 | 04（架构）/06（发布）/09（文档） |
| `docs/adr/0002-single-native-composition-root.md` | 单一 native 组合根；`AppRuntime`/`Capability` 门控删除；UI 直接持 `Workbench`；panels 只依赖 application DTO | `workbench.rs` 单一 `Workbench`；`panel_registry` 无能力过滤；`CommandEffects` 保留 | 无替代；`CommandEffects` 是否收口明确不在本 ADR 内 | 04 |
| `docs/adr/0003-keep-marketplace-and-templates.md` | 保留市场索引、版本化 zip、`plugins/template.*` | registry 5 条 + 10 zip；模板 3 个 + demo/gcode | 无替代 | 06（发布）/09（文档） |
| `docs/adr/0004-remove-recording-and-replay.md` | 删除录制/回放、命令面板、全局快捷键；单窗口单活动连接；默认监视布局；不提升版本号 | 无 recorder crate；`connect` 先关其它端口；默认布局 0.72/0.28；版本仍 2.0.0 | 无替代；约束仍有效 | 04（行为）/06（发布）/09（文档） |

### 7.2 known-gaps（7 条）

`docs/known-gaps.md` 共 82 行；条目名被源码/CI 引用，改名需同步。

| # | 条目（行） | 事实 | 归属 / 状态 |
|---:|---|---|---|
| 1 | 发送路径错误文案（9-17） | `AppError` 中文分类前缀；非法 HEX 完整串被 headless 逐字钉住；用户可见站点：发送红字与 DTR/RTS 状态栏 | 04（行为）/05（文案测试）；**未关闭** |
| 2 | 预检规则来源（19-25） | 面板按钮门禁 `hex_error` 只剥一层 `0x`，`send_plan` 反复剥；`"0x0xAB"` 按钮灰但 `dispatch` 接受；两侧行为各有测试 | 04/05；**未关闭** |
| 3 | `is_network` 计算（27-33） | 唯一输入是 bool；native 比对 `network_ports` 的 `display_name()` 与 `port_id()` 两形态；两种形态都持久化；候选改为类型化 `SendTarget` 未立项 | 04/05；**未关闭** |
| 4 | Linux clippy `-D warnings` 缺口（37-51） | Linux job 对 app 加 `--exclude`；app 有 9 处 Linux 死代码/诊断；复现配方在文档；关闭条件=补 cfg 后删 `--exclude` | 06（CI）/04（cfg 设计）；**未关闭** |
| 5 | Linux 死代码与豁免（53-60） | 唯一真相是 `lint_exemptions.rs` 的 3 条（2 clippy + 1 dead_code）；“摘光豁免”验证法 | 05/04；**未关闭**（3 条仍在） |
| 6 | Serial 权限错误逐平台修法（62-69） | Windows serialport 把 `ACCESS_DENIED` 折进 `NoDevice`；无法按 kind 区分“占用 vs 不存在”；需 POSIX/Windows 两套形状 | 04（transport）/05（测试）；**未关闭** |
| 7 | 场景 `ExpectNoTx` 半条契约（73-82） | 80ms 窗口；取消派发最坏 3.3s；旧 backlog TX 也算违规；三种关闭代价（改 DSL/加排空/换 fixture） | 05；**未关闭，明确待决策** |

另外，`docs/known-gaps.md` 未登记但代码/文档中存在的缺口（本报告补充，不改变原文件）：

| # | 事实 | 位置 | 归属 |
|---:|---|---|---|
| 8 | `vendor/egui_tiles/Cargo.toml` 不在 lint 豁免扫描路径 | `crates/app/tests/lint_exemptions.rs:130`；CHANGELOG:526 | 05/04；**未登记** |
| 9 | updater `extract_zip` 对越界条目“warn 后跳过”，是否升级为硬失败未定 | `crates/updater/src/lib.rs:819-830,864-875`；CHANGELOG:284 | 04（安全）/06；**未登记** |
| 10 | `LuaHostError::AlreadyRunning` 零生产者；`ExtensionError::Lua` 无活路径；“`run_plugin` 是否继续返回 `Result`”未决 | `lua_host/lib.rs:61-69`；`extension/lib.rs:103`；CHANGELOG:1176 | 04；**未登记** |
| 11 | `workspace.json` 文档承诺 `.backup`，生产保存路径不产生 `.backup` | `docs/compatibility.md:27-41`、`README.md` vs `platform/storage.rs:213-234`、`app/config.rs:262-271` | 06（迁移）/09（文档）；**未登记** |
| 12 | 无 `log` logger 后端，性能诊断行无 sink | `app/perf.rs:167-197`；全仓无 `set_logger` | 05（可观测性测试）/09；**未登记** |

### 7.3 CHANGELOG 中仍有效的行为约束

- `[Unreleased]`（`CHANGELOG.md:5-42`）已包含但**未发版**的破坏性变更：移除录制/回放、移除命令面板/全局快捷键、单窗口单活动连接、默认监视布局（接收+日志主区、发送器 28%、右侧设备隐藏、`layout_version` 迁移）。工作区版本仍是 `2.0.0`，`update.json` 仍是 2.0.0。`[V]`
- 插件边界加固（Unreleased 修复）：id 安全路径、main 相对路径 + 4 MiB、市场 manifest.id 一致、目录消失停运行时、裸 bus 禁止保留前缀、事件回调需 bus、定时器 id 同毫秒不冲突。`CHANGELOG.md:23-36`。`[V]`
- 配置兼容：workspace schema v2；旧版遇到更高版本只读，不隔离。`CHANGELOG.md:37-42`。`[V]`
- 发布约束：tag 版本 == Cargo 版本、`docs/releases/<tag>.md` 存在、CHANGELOG 该版本至少一条 `- `、update.json sha256 64 hex、zip ≥1 MiB、双重 SHA 对账。`.github/workflows/ci.yml:52-66,248-338`；`docs/RELEASE.md:13-31,107-135`。`[V]`
- 仍开的历史项：`extract_zip` 越界条目硬失败未定（CHANGELOG:284）；`LuaHostError::AlreadyRunning`/`ExtensionError::Lua` 是否收掉未决（CHANGELOG:1176）；`vendor/egui_tiles/Cargo.toml` 不在 lint 扫描（CHANGELOG:526）。`[V]`
- 已关闭的旧“下一轮”项（避免误报为开）：`PanelManager::select_center_panel` 与 `Workbench::query_terminal_since` 已不在当前代码中（rg 零命中）；`ExtensionError` 中文映射已落地。`[V]`

### 7.4 文档与代码不一致（给 09 的清单）

| 文档断言 | 代码事实 | 位置 |
|---|---|---|
| `workspace.json` schema_version **v1** | `CONFIG_SCHEMA_VERSION=2`，`PersistedConfig.schema_version` | `docs/ARCHITECTURE.md:149` vs `crates/app/src/config.rs:24` |
| 原子写 + 旧文件 `.backup` | workspace 生产保存无 `.backup`；只有 core atomic write（主题/插件配置）有 | `docs/compatibility.md:27-41`、`README.md` vs `platform/storage.rs:213-234` |
| 性能诊断行每 5 秒输出 | `log::info!` 无 logger sink | `docs/performance.md:9-22` vs `app/perf.rs:167-197` |
| 文档提到 Recorder backlog/组合场景 | recorder 已删除 | `docs/performance.md:19,22,41` |
| 市场 README “Native 与 Web 都安装同一个 zip…浏览器 Lua VM” | Web 已删除 | `plugin-marketplace/README.md:6` |
| 架构表 14 行 / 测试注释“14 个 crate 目录 / 15 个成员” | 13 个 `crates/*` + 1 vendor = 14 成员 | `docs/ARCHITECTURE.md:5-20`；`crates/application/tests/architecture.rs:31` |
| `docs/plugins/lua-api.md` 命令 payload 含 `args` | 宿主构造的 payload 无 `args`（只有 context/contribution_id/slot/kind/state） | `docs/plugins/lua-api.md:137-160` vs `app/ui/contributions.rs:238-290` |
| 文档称 `workspace.json` 会自动启用 `enabled_plugins` | 只对 `Discovered` 状态逐个尝试；不是持久运行状态机 | `app/runtime/plugin.rs:35-50` |

`GLOSSARY.md` 中的 Web 条目是**历史定义**（明确“v1.3.2 最后包含”），不是文档漂移。`[V]`

---

## 8. 发布链路与运维资产

### 8.1 CI（`.github/workflows/ci.yml`）

3 个 job：

| job | runner | 内容 |
|---|---|---|
| `test` | `windows-latest` | `cargo fmt --all --check`；`cargo clippy --workspace --all-targets -- -D warnings`；`cargo test --workspace --all-targets`；`cargo test -p tool-panels -p tool-databus -- --ignored`；tag 上：版本/发布说明校验 → `package.bat` → Inno Setup → `SHA256SUMS.txt` → artifact |
| `linux-deb` | `ubuntu-22.04` | 安装 `libgl1-mesa-dev libssl-dev libudev-dev libwayland-dev libx11-dev libxkbcommon-dev pkg-config`；`cargo check --workspace`；Linux clippy（`--exclude hardware-workbench-app -- -D warnings` + 不带 `-D warnings` 的全量）；`cargo test --workspace --all-targets`；`build-deb.sh`；`dpkg-deb --info`；安装冒烟（二进制/desktop/icon/字体/ldd/dpkg -L）；tag 上生成 `SHA256SUMS-linux.txt` + artifact |
| `release` | `windows-latest` | 仅 tag；下载两个 artifact；先记录待上传 zip 的 SHA；创建 GitHub Release；切回默认分支重新下载 zip；生成并提交 `update.json`（1 MiB 下限、与 artifact SHA256SUMS 对账、与已上传 zip 摘要对账） |

版本来源：根 `[workspace.package].version = "2.0.0"`；tag 必须匹配；`docs/releases/<tag>.md` 必须存在。`[V]`

### 8.2 便携包（`package.bat`）

- `cargo build -p hardware-workbench-app --release`。
- `dist/hardware-workbench-app/`：
  - exe；
  - `assets/`（2 字体、`app-icon.ico`、字体许可，存在才复制）；
  - `themes/`（来自 `assets/themes`）；
  - `docs/`（整个 docs，存在才复制）；
  - README/CHANGELOG/LICENSE/THIRD_PARTY_NOTICES；
  - `licenses/`（egui_tiles MIT、Inno 中文翻译 MIT）；
  - `plugins/plugin.schema.json`、`plugins/.lua/`、`.luarc.json`；
  - `examples/plugins/`（schema、stub、template.hello、template.serial-chart、template.file-tool）；
  - 空 `logs/`。
- 压缩为 `dist/hardware-workbench-app.zip`。`[V]`

### 8.3 Windows 安装器（`installer/hardware-workbench-app.iss`）

- AppId `{9C06F7D9-4E3B-45CF-8C3A-4373D6F83C79}`；默认 `{localappdata}\Programs\HardwareWorkbench`；`PrivilegesRequired=lowest`；`x64compatible`；英文 + 简体中文。
- 快捷方式：开始菜单始终；桌面可选（默认不勾）。
- 创建 `{app}\plugins`、`{app}\logs`（`:41-42`）。
- 卸载 `[UninstallDelete]`（`:54-88`）覆盖：
  - `%APPDATA%\HardwareWorkbench\workspace.json`、`.backup`、`*.tmp`、`*.corrupt-*.backup`；
  - `plugin-config`、`update`、`updater`、`themes`、历史 `workspace-iced.json(.backup)`；
  - `%APPDATA%\hardware-workbench`（eframe app_id 目录）；
  - `{app}\workspace.json(.backup)`、`plugin-config`、`plugins`、`themes`、`logs`；
  - `{app}\*.exe.bak`、`{app}\.hw_update_probe_*`；
  - 最后 `filesandordirs {app}` 兜底（必须在最后）。
- 构建脚本：`installer/build-installer.ps1`；版本通过 `cargo metadata` → `/DMyAppVersion`；`INNOSETUP_ISCC` 可覆盖 ISCC。`[V]`

### 8.4 Ubuntu `.deb`

- `installer/linux/build-deb.sh`：仅 `amd64`；版本默认 `cargo pkgid -p hardware-workbench-app` 解析，也接受位置参数；格式 `x.y.z`；产物 `dist/hardware-workbench_<version>_amd64.deb`。
- 包布局：二进制 `/usr/lib/hardware-workbench/hardware-workbench-app`；`/usr/bin` 符号链接；字体/图标；desktop；`/usr/share/doc`。
- `control.in`：`Package: hardware-workbench`、`Section: electronics`、`Priority: optional`、`Architecture: @ARCH@`、`Maintainer: Tydwdh <tydwdh@users.noreply.github.com>`、`Depends: libgl1, libudev1, libx11-6, libxkbcommon0, libwayland-client0`。
- 无 `prerm/postrm/conffiles`；`dpkg -r/-P` 不删用户数据（`~/.config/HardwareWorkbench`、`~/.local/share/HardwareWorkbench`、`~/.local/share/hardware-workbench`）。`[V]`

### 8.5 `update.json`（远端与根目录）

根 `update.json` 当前：`version=2.0.0`、`date=2026-10-30`、`download_url=https://github.com/Tydwdh/serial_tool/releases/download/v2.0.0/hardware-workbench-app.zip`、`sha256=734b…b852f`、`changelog` 9 条。`[V]`

字段契约（`updater/update_info.rs:9-23`）：

| 字段 | 必填 | 说明 |
|---|---|---|
| `version` | 是 | 远端最新版本 |
| `date` | 是 | `yyyy-MM-dd` |
| `download_url` | 是 | Release zip；https + 白名单 |
| `sha256` | 是 | 64 hex；否则客户端拒绝更新 |
| `changelog` | 否 | CI 从 CHANGELOG 该版本 `- ` 行抽取 |

- 下载 URL 白名单：`raw.githubusercontent.com`、`github.com`、`objects.githubusercontent.com`；`http`/域外拒绝（`updater/lib.rs:1028-1051`）。
- 本地待更新标记也叫 `update.json`（在 update 目录），不要与远端清单混淆。
- 仓库无 `dist/`，因此本工作树无法验证 2.0.0 的 pin 与 zip 字节一致 `[U]`；CI 的双重对账逻辑已读（§8.1）。

### 8.6 AOCI 索引

- 根 `aoci.txt`：`cognition-volumes/v1`，2 个 volume：`meta`（`aoci.meta.txt`）、`code`（`aoci.code.txt`）。`[V]`
- `aoci.meta.txt`：21 行，全部是 Header/标签字典，**0 条对象条目**。`[V]`
- `aoci.code.txt`：376 行，**233 条对象条目**，格式 `<path>[<tags>]: F:… | R:code:… | A:… | S:…`。`[V]`
- `.aoci/config.json`：`exclude_root_dirs` 含 `vendor`、`dist`、`target` 等；`index_path=aoci.txt`；`managed_scope` 生产 profile；AI 关闭。`[V]`
- `.aoci/baseline.json`：269 个文件哈希，`created_at=2026-11-18T16:48:27Z`、`updated_at=2026-11-18T18:36:25Z`；分布：crates 149、plugin-marketplace 26、docs 22、plugins 19、assets 16、`.scratch` 10、installer 7、根文件若干；`vendor/` **0**。`[V]`
- 索引覆盖：根文件、`.github/workflows`、`.scratch/remove-web`、assets/themes、所有 crates、docs、installer、plugin-marketplace、plugins。`[V]`
- 索引缺口/陈旧：
  - `vendor/` 被配置排除（0 条）。`[V]`
  - `docs/compatibility.md`、`docs/quality-scorecard.md` 在 `docs/README.md:18,20` 已登记，但 `aoci.code.txt`/baseline **均无条目**。`[V]`
  - `.scratch/quality-10/`（当前 effort）无条目；baseline 仍含 `.scratch/remove-web`。`[V]`
  - baseline 时间 2026-11-18 早于当前工作树（2026-11-28），且未收录上述新文档。`[V]`

### 8.7 vendored `egui_tiles`

- 基线：crates.io `0.16.0`，`vendor/egui_tiles`；`Cargo.toml` `[patch.crates-io]` 指向它。`[V]`
- `docs/ARCHITECTURE.md:185-198` 记录的 3 条本地补丁：
  1. `Behavior::is_container_kind_allowed` 钩子（按容器种类过滤新投放目标）。
  2. `DROP_ZONE_THICKNESS=12px` 统一；垂直拆分改边缘条。
  3. 拖拽经过标签栏不切换激活页；拖拽结束清理平滑预览；`MAX_DROP_DISTANCE` 上限。
- 代码证据：`vendor/egui_tiles/src/behavior.rs:301`、`lib.rs:311,328,343-394`、`container/linear.rs:491`。`[V]`
- 完整 diff/補丁清单以 `.scratch/quality-10/research/egui-tiles.md` 为准：该报告实测 HEAD 与上游 0.16.0 为 **338 insertions / 43 deletions / 6 files**，并指出首次 vendor 快照 `cd3196c` 已含 `DragPreview` 改动，`docs/ARCHITECTURE` 的 3 条不是完整清单（还缺 `2688df3` 等）。`[V]`（转引，未重复取证）

### 8.8 其他发布资产

- 主题：10 个 JSON（`assets/themes`），由 `include_str!` 内嵌 + 打包复制。
- 字体：`JetBrainsMonoNerdFontMono-Regular.ttf`、`NotoSansSC-VF.ttf`；许可 `assets/FONT_LICENSES.md`、`assets/OFL-1.1.txt`。
- 图标：`assets/app-icon-256.png`、`app-icon.ico`（build.rs 嵌入 Windows 资源）。
- 插件源码：`plugins/{demo.widget-showcase,gcode-sender,template.file-tool,template.hello,template.serial-chart}`；`.lua` stubs 3 个；`plugin.schema.json`。
- 市场：10 个 zip + 每版本 `plugin.json`；5 条 registry 当前条目哈希/大小已核对一致（§4.10）。
- `.gitattributes`：LF 统一；`.iss/.ps1/.bat` CRLF；字体/图片/zip binary。
- `rust-toolchain.toml`：`stable/minimal`；根 `rust-version=1.92`；CI 固定 `1.92.0`。

---

## 9. 资产 → 重写处置矩阵

状态取自 `docs/compatibility.md`（02 已锁定）；未覆盖的标“待决策（ticket）”。

| 资产 | 处置状态 | 说明 / 迁移点 | ticket |
|---|---|---|---|
| 13 个 crate 的公开 Rust API | 允许变化 | `docs/compatibility.md:92-103`；内部 crate API 不承诺兼容 | 04 |
| `AppCommand`/`TaskKind`/`AppEvent`/DataBus topic 名称 | 允许变化 | 内部命令/事件名可重写；**插件可见 topic/payload 除外** | 04 |
| 插件 API 0.1、`plugin.json` 字段、权限、`contributes`、`live` | 保持 | 兼容测试必须重建 | 05 |
| `ctx.*` 行为（含 serial 超时/匹配、task 协程、ui 事件、config profile） | 保持 | 见 §4.5；内部宿主可重写 | 04/05 |
| 场景 DSL 与步骤语义 | 保持 | `ExpectNoTx` 半条契约待决议 | 05 |
| 插件安装目录 `<数据目录>/plugins/<id>/` | 保持 | | 06 |
| 插件配置 `plugin-config/*.json`（v1，`$profiles`） | 迁移 | 现有文件必须可读；布局变化需一次性迁移并保留原件 | 06 |
| `workspace.json` schema v2 字段形状 | 保持 | 删除/重命名字段必须升版本 + 迁移 | 06 |
| 历史 `version` 键 / `custom_theme_path` | 迁移 | v0 继续迁移，不得隔离 | 06 |
| 原子写 + `.backup` | 保持（文档）/ 代码缺口 | 当前 workspace 无 `.backup`；见 §7.2 #11 | 06/09 |
| 布局 `PanelManager`/`TilesLayout`/`layout_version` | 迁移 | 现有字段继续读取；布局可重设计但入口不消失 | 06 |
| 主题 `ThemeFile` v1、内置 10 主题、`theme_path` | 迁移 | 用户主题继续可读；默认主题可变化 | 06/09 |
| 更新缓存 `CheckCache`、本地 `UpdateManifest` | 迁移 | 可丢弃缓存；标记/zip 布局需兼容 | 06 |
| `update.json` 字段、pinned SHA256、下载 URL 形状 | 保持 | 可发 3.0.0；契约不变 | 06 |
| 市场 `registry.json` 字段、下载 URL 形状 | 保持 | 客户端当前丢弃 `manifest_url/main_url`，是否保持为 UI 字段待 04 | 04/06 |
| 安装器卸载范围（两个目录） | 保持 | 测试必须重建 | 05/06 |
| `.deb` 包名/布局/依赖 | 保持/迁移 | 包布局可调整，但必须能启动并找到 `assets/`、`plugins/` | 06 |
| CLI `--check-update-once`、`--apply-pending-update` | 保持 | | 06 |
| eframe app_id `hardware-workbench` | 保持 | 持久化目录不迁移 | 06 |
| Windows/Linux 支持、macOS 不支持 | 保持 | | 06 |
| 被测试逐字钉住的中文错误串/诊断 code | 保持 | 文案可改进但需同步测试 | 05/09 |
| 架构守卫（依赖/无 wasm/端口投影/lint 棘轮） | 重写 | 目标边界由 04 决定；新守卫必须等价覆盖 | 04/05 |
| headless 契约（22） | 重写/移植 | 以 Workbench 新入口重建；行为必须等价 | 05 |
| 场景/插件测试（16+1） | 重写/移植 | 真实 Lua + 虚拟串口；`ExpectNoTx` 待决议 | 05 |
| UI smoke（8） | 重写/扩充 | 当前无整壳 UI 测试；是否新增由 05 决定 | 05 |
| 性能压力（2 结构 + 5 计时） | 移植/重写 | CI 只跑 2 结构；计时保持 ignored | 05 |
| 架构/安装器/启动/重连/交接形状守卫 | 重写 | 依赖当前文件/函数名；重命名需同步 | 04/05 |
| ADR-0001..0004 | 保持 | 新 ADR 只能在对应票写；当前无替代 | 04/06/09 |
| known-gaps 7 条 | 保留/关闭/替换 | 逐条见 §7.2；不得静默丢失 | 04/05/06/09 |
| CI 三 job 与门禁 | 保持/迁移 | 命令可随 crate 拓扑调整；覆盖不得缩水 | 06 |
| 便携包/安装器/`.deb` | 保持/迁移 | 包布局可变，启动/资源/卸载契约不变 | 06 |
| `vendor/egui_tiles` | 待决策（08） | 保留 fork / 上游化 / 删除；补丁清单见 07 报告 | 04/08 |
| AOCI（aoci.txt/meta/code/baseline/config） | 重写/重生成 | 当前索引陈旧；新索引必须在 cutover 后重建 | 09 |
| 文档集（README/ARCHITECTURE/GLOSSARY/known-gaps/ADR/插件文档/RELEASE/INSTALLER/performance） | 重写/更新 | 每份都要“保留/重写/删除”归属；见 §7.4 | 09 |
| `CHANGELOG.md`、`docs/releases/` | 保持/追加 | 不重写历史；新版本追加 | 06/09 |

---

## 10. 未验证 / 证据边界

1. **当前测试是否全绿、每个平台实际 passed 数**：未运行 `cargo test`；静态 686 个属性、7 ignored。`[U]`
2. **CI 当前状态**：未查询 GitHub Actions；只读到工作流定义。`[U]`
3. **`update.json` 的 pinned SHA256 是否与 2.0.0 发布 zip 一致**：工作树无 `dist/`/发布 zip，无法比对。`[U]`
4. **安装器/`.deb` 是否可构建**：未运行 Inno/`dpkg-deb`；工作树无 `dist/`。`[U]`
5. **Windows overlapped IO 的运行时正确性**：只读代码；无硬件/无 Windows 测试运行。`[U]`
6. **`workspace.json.backup` 在真实用户机器上是否存在**：当前保存路径不产生；历史版本是否产生、是否仍有遗留文件，无法从工作树判断。`[U]`
7. **性能数字**：未运行 release/ignored 压力与手工计时；只有测试断言和打印字段。`[U]`
8. **`log` 宏的实际输出**：确认无 logger 注册；是否有外部启动器/测试 harness 注入 logger，工作树内无证据。`[D]`
9. **vendor 完整 diff**：本轮未重新下载 crates.io 源码；以 07 报告为准（其已取证 338/43/6）。`[V 转引]`
10. **AOCI 重新生成后的条目数**：未运行 AOCI 工具；只能确认当前 233 条/269 baseline 文件与缺口。`[U]`
11. **`enabled_plugins` 的完整语义**：代码只在 `Discovered` 状态尝试启用；插件失败/缺失后的重试与用户通知路径未做端到端验证。`[D]`
12. **`manifest_url/main_url` 在客户端的最终用途**：结构存在但视图恒 None；是遗漏还是有意裁剪，工作树无决策记录。`[U]`

---

## 11. 给 04/05/06/09 的最短索引

- **04 架构**：§1.1 crate 职责、§1.2 依赖、§1.3 守卫、§1.4 热点、§2 全部公开 API、§3 控制/数据面、§9 处置矩阵。
- **05 测试**：§6 全量（686、105 集成、22 headless、8 UI smoke、2 压力、7 ignored、平台门控、归属表）、§7.2 known-gaps、§6.12 脆弱性。
- **06 切换/发布**：§5 配置/路径/版本/原子性、§7.1 ADR、§8 CI/安装器/.deb/update/AOCI、§9 发布契约。
- **09 文档/ADR/AOCI**：§7.1 ADR、§7.2 known-gaps、§7.4 文档漂移、§8.6 AOCI、§8.7 vendor 指针、§9 文档处置。

