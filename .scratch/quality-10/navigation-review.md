# 导航演练（O10）

目标：从用户功能在 5 分钟内定位到代码、测试与文档。以下路径按 2026-11-28 的模块拆分后结构。

## 1. 发送文本 / HEX

| 层 | 位置 |
|---|---|
| 面板输入与按钮 | `crates/panels/src/sender.rs`（拆出的 `sender/` 子模块） |
| 应用动作 | `crates/app/src/ui/bottom_panel.rs` → `crates/app/src/commands.rs` |
| 命令定义 | `crates/application/src/command/mod.rs` |
| 唯一决策 | `crates/application/src/command/execute.rs` |
| 编码/路由 | `crates/application/src/send_plan.rs` |
| 投递 | `crates/application/src/workbench/command.rs` → `crates/transport/src/manager.rs` |
| 契约测试 | `crates/application/tests/headless.rs`（send routing / 错误文案） |
| 单元测试 | `crates/panels/src/sender.rs`（HEX 门禁、`gate_and_decoder_agree_on_repeated_0x_prefix`） |

## 2. 插件市场安装

| 层 | 位置 |
|---|---|
| 市场 UI | `crates/panels/src/plugins/marketplace.rs` |
| 应用运行时 | `crates/app/src/runtime/marketplace.rs` |
| 下载/校验/解压 | `crates/marketplace/src/lib.rs` → `crates/updater/src/{download,install}.rs` |
| 安装后扫描 | `crates/extension/src/manager/scan.rs` |
| 插件运行时 | `crates/lua_host/src/runtime.rs` / `event_loop.rs` / `ctx.rs` |
| 测试 | `crates/marketplace/src/lib.rs`、`crates/extension/tests/serial_scenario.rs`、`gcode_file_dialog.rs` |
| 文档 | `docs/plugins/README.md`、`docs/plugins/manifest.md`、`docs/plugins/lua-api.md` |

## 3. 串口连接 / 自动重连

| 层 | 位置 |
|---|---|
| 顶栏/设备面板 | `crates/panels/src/serial/top_bar.rs`、`crates/app/src/ui/device_panel.rs` |
| 应用命令 | `crates/application/src/command/execute.rs` |
| Workbench 副作用 | `crates/application/src/workbench/command.rs` |
| 端口 worker | `crates/transport/src/manager.rs`、`worker.rs`、`windows_native/` |
| 自动重连状态机 | `crates/app/src/reconnect.rs`、`crates/app/src/runtime/port_refresh.rs` |
| 测试 | `crates/application/tests/headless.rs`（重连/中文错误）、`crates/app/tests/reconnect_wiring.rs`、`crates/transport` 单元测试 |
| 文档 | `docs/ARCHITECTURE.md` §5/§6、`GLOSSARY.md`「单端口窗口」 |

## 4. Dock 布局持久化

| 层 | 位置 |
|---|---|
| 布局模型 | `crates/panels/src/manager/tiles_layout.rs` |
| 默认布局 | `TilesLayout::current_default` |
| 区域恢复 | `crates/panels/src/manager/region.rs` |
| 持久化 | `crates/panels/src/manager/mod.rs` + `workspace.json` |
| 测试 | `crates/panels/src/manager` 内联测试（round-trip、区域恢复） |
| 文档 | `docs/ARCHITECTURE.md` §9、`docs/adr/0004-remove-recording-and-replay.md` |

## 结论

四个功能都能从 UI 入口沿单一命令/窗口路径定位到实现与测试；没有跨 crate 的隐式跳转。
