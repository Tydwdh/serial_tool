# 拆分 tool-lua-host

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: lua-host-split
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B5：

- `crates/lua_host/src/lib.rs`（1006 生产行）→ `lib.rs`（导出/类型）+ `runtime.rs` + `sandbox.rs` + `event_loop.rs` + `scheduler.rs` + `ctx.rs` + `command.rs`。
- `crates/lua_host/src/api/serial.rs`（900 生产行）→ `api/serial/mod.rs` + `enumeration.rs` + `lifecycle.rs` + `send.rs` + `expect.rs`。
- `crates/lua_host/src/api/task.rs`（890 生产行）→ `api/task/mod.rs` + `table.rs` + `wait.rs`。
- 提取 >80 行函数：`plugin_event_loop`、`handle_plugin_command_event`、`install_ctx`、`create_bus_api`、`create_commands_api`、`create_config_api`、`register_expect_apis`、`register_read_line_apis`、`register_write_line_and_expect_apis`、`create_task_methods_table`、`install_test_api`、`create_codec_table`、`create_utils_table`。
- 保持 `tool_lua_host::*` 公共路径、`ctx.*` 行为、沙箱、定时器/任务语义与 124 个测试。

## Acceptance

- 所有生产文件 ≤800 行；函数 ≤80 行。
- `cargo test -p tool-lua-host` 通过；插件场景测试通过。
- `cargo check --workspace` 通过；调用方无需改导入。
- `scripts/quality_metrics` 对 lua_host 的 FILE/FN 违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

拆分完成（2026-11-28），公共路径与行为不变，124 个测试全部保留并通过。

文件拆分（生产行数，均 ≤800）：

- `lib.rs` 1006 → 94：只留导出/错误/`LuaRunConfig`/`LuaRunState`/`TEST_BOOTSTRAP` 与 `pub use`。
- 新增 `runtime.rs` 189（`LuaPluginRuntime`/`run_plugin`/`run_script_for_test`/阻塞执行）、
  `event_loop.rs` 362、`sandbox.rs` 101、`scheduler.rs` 143、`ctx.rs` 280、`command.rs` 145。
- `api/serial.rs` 900 → `api/serial/mod.rs` 90 + `enumeration.rs` 55 + `lifecycle.rs` 105 +
  `send.rs` 84 + `expect.rs` 703。
- `api/task.rs` 891 → `api/task/mod.rs` 307 + `table.rs` 247 + `wait.rs` 406。
- 13 个长函数全部降到 ≤80 行：`plugin_event_loop`（改为 `PluginEventLoop` 方法集）、
  `handle_plugin_command_event`、`install_ctx`、`create_bus_api`、`create_commands_api`、
  `create_config_api`、`register_expect_apis`、`register_read_line_apis`、
  `register_write_line_and_expect_apis`、`create_task_methods_table`、`install_test_api`、
  `create_codec_table`、`create_utils_table`。
- 删除了 `lib.rs` 的 `#[allow(clippy::too_many_arguments)]`：`plugin_event_loop` 的入参收进
  私有 `PluginEventLoop` 结构体，由 `run_plugin` 用结构体字面量装配。

测试随代码迁移：`sandbox_*` 4 个 + 静态守卫进 `sandbox.rs`，事件循环沙箱背垫进
`event_loop.rs`，阻塞执行 3 个进 `runtime.rs`，`next_task_wait` 进 `scheduler.rs`，其余
facade 级用例留在 `lib.rs`。测试名与断言未改。

验证：

- `cargo test -p tool-lua-host` → `124 passed; 0 failed`。
- `cargo check --workspace --all-targets` → 通过（调用方导入未改）。
- `./target/quality_metrics`（`rustc scripts/quality_metrics.rs`）→ 全仓
  `violations=0`，lua_host 无 FILE/FN/PANIC/DEBT 项。
- `cargo fmt -p tool-lua-host -- --check` → 通过。
- `cargo clippy -p tool-lua-host --all-targets` → lua_host 零警告。
  注：`-- -D warnings` 在 `tool-transport`（他人范围）先失败：
  `crates/transport/src/worker.rs:59 empty line after doc comment`，已上报 Main。

