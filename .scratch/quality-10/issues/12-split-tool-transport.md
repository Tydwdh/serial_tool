# 拆分 tool-transport

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: transport-split
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B4：

- `crates/transport/src/lib.rs`（1557 生产行）拆为 `lib.rs`（公共导出/`TransportManager` 外观）+ `manager.rs` + `descriptor.rs` + `config.rs` + `virtual_port.rs` + `close.rs` + `error.rs` + `events.rs`。
- `crates/transport/src/windows_native.rs`（877 生产行）拆为 `windows_native/mod.rs` + `io.rs` + `probe.rs` + `state.rs`。
- 保持 `tool_transport::*` 现有公共路径（`pub use`），不改变行为、事件 topic、错误文案、worker 时序。
- 现有 50 个测试保留；可随模块移动，测试名与断言不变。

## Acceptance

- 所有生产文件 ≤800 行；相关函数 ≤80 行。
- `cargo test -p tool-transport` 通过（Windows 上包含 windows_native 测试）。
- `cargo check --workspace` 通过；调用方无需改导入。
- `scripts/quality_metrics` 对 transport 的违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

-

## Resolution

- `lib.rs`（生产 53 行）现在只保留模块声明、`pub use` 公共导出与 `RepaintWaker` 契约；所有旧 `tool_transport::*` 路径由 `pub use` 保持不变。
- 生产实现拆入 `manager.rs`（`TransportManager` 外观、打开/发送/状态、端口表与句柄）、`close.rs`（三条关闭路径、`CloseReason`/`SerialClosed`）、`worker.rs`（`SerialCommand`、`SerialIo`、共享 worker loop、完成通道）、`virtual_port.rs`、`config.rs`、`descriptor.rs`、`error.rs`、`events.rs`；`network.rs` 的 `network_worker_loop` 提取为连接、命令排空、接收三个私有函数。
- `windows_native.rs` 拆为 `windows_native/mod.rs`（worker 与事件发布）、`io.rs`（句柄、overlapped I/O、DCB）、`probe.rs`（存活探测）、`state.rs`（`ReadState`、探测常量、取消读）。
- `open_serial`（142 行）与 Windows `run_loop`（109 行）按原顺序提取私有步骤；生产文件最大 705 行（`manager.rs`），无 >80 行生产函数，无新增 `unwrap`/`expect`/`panic!`/TODO/FIXME/allow。
- 50 个测试全部保留，测试名与断言未改（Windows 本机运行 48 个；2 个为既有 `cfg(linux)`/`cfg(unix)` 用例）。
- 验证：`cargo test -p tool-transport` → 48 passed、0 failed；`cargo check --workspace` 通过（调用方导入未改）；`scripts/quality_metrics` 对 `crates/transport` 零违规；`cargo doc -p tool-transport --no-deps` 无 transport 警告。
