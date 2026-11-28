# 已知差异与残余工作（登记册）

本文登记**已知且刻意保留**的差异、构建/测试缺口与未闭合工作。源码注释与 CI 注释会按条目名引用本文——**改条目名要同步改引用处**。每条都给出代码位置；行号会漂移，按符号与文件名核对。每条保留项必须写状态、owner 与关闭条件；已关闭条目保留一行历史。

## 发送路径的残留差异

`tool_application::send_plan` 收敛了**判定**与编码（`crates/application/src/send_plan.rs`），但没有收敛判定的**输入**与披露方式。以下三项是实测后刻意保留的。

### 错误文案

- 状态：保留（兼容契约）。Owner：`tool-application`。关闭条件：兼容契约允许改文案时，连同 `headless` 逐字断言一起更新。
- `AppError` 逐层加中文分类前缀（`传输错误：` `存储错误：` `插件错误：` 等，`crates/application/src/error.rs`）。
  非法 HEX 的完整渲染串被
  `crates/application/tests/headless.rs::send_routing_dispatches_by_port_kind_and_rejects_invalid_hex`
  逐字钉住：
  `传输错误：HEX 解析失败：严格模式: "C" 规范化后为 1 个字符，必须恰为 2（偶数 hex 长度），请补0或关闭严格模式`。
- 用户可见站点：发送红字标签（`crates/app/src/ui/bottom_panel.rs` 写 `SendView.error`，
  由 `crates/panels/src/sender.rs` 的 `colored_label` 渲染）；状态栏的活错误站点只来自 DTR/RTS。

### 已关闭：预检的规则来源

2026-11-28 关闭：`sender::normalize_hex_token` 改为与 `tool_core::normalize_hex_token` 相同的
反复剥 `0x` 规则；`"0x0xAB"` 在门禁与 `dispatch` 两侧都接受并解出 `AB`。
`gate_and_decoder_agree_on_repeated_0x_prefix` 钉住一致性，防止任何一侧退回单层剥。

### `is_network` 的计算规则

- 状态：保留（候选重构）。Owner：`tool-application` + `tool-platform`。关闭条件：`plan_send` 收类型化 `SendTarget`，端口不存在不再折叠成串口。
- 唯一路由输入 `is_network: bool`（`plan_send(command, is_network)`）由 native 组合根计算：
  比对 `app_config.network_ports` 字符串（同时认 `display_name()` 与 `port_id()` 两种形态）。
- 两种形态**都被持久化**（`workspace.json`），统一命名会打断已存工作区，故不统一。
- **候选（下一轮）**：`plan_send` 改收类型化目标 `SendTarget::{Serial, Network}`（来源
  `tool_platform::PortDescriptor::kind`），让"端口根本不存在"不再被折叠成"串口"。

## 平台与构建

### Linux clippy 的 `-D warnings` 缺口

- 状态：保留（CI 缺口）。Owner：`hardware-workbench-app` + CI。关闭条件：给更新链路补 cfg 或让 Linux 真正启用更新器后，删掉 CI 的 `--exclude`。
- Linux 作业对 `hardware-workbench-app` **不加** `-D warnings`（`.github/workflows/ci.yml` 的 `linux-deb`）：
  自动更新链路被 `cfg(not(target_os = "linux"))` 关掉后，`crates/app` 留 9 处死代码/死读诊断：
  - `runtime/update.rs`：`start_update_check` / `start_update_download` / `force_check_update` never used；
  - `state.rs`：`UpdateState` 多字段、`CheckResult` 的 `version`/`download_url`/`sha256`/`cached`/`changelog`、
    `pinned_update_sha256`、`cached_check_result` never used / never read；
  - `ui/status_bar.rs`：`clippy::needless_return`（Linux 早返回块）、`draw_update_icon` never used；
  - `workbench_app.rs`：`update_state` never read。
- 复现配方（Windows 宿主即可，无需交叉编译）：把源码里 `#[cfg(windows)]` / `#[cfg(target_os = "windows")]`
  换成 `#[cfg(target_os = "none")]`（本机为假），`#[cfg(not(windows))]` / `#[cfg(target_os = "linux")]`
  换成 `#[cfg(not(target_os = "none"))]`（本机为真），然后跑
  `cargo clippy --workspace --all-targets -- -D warnings`——报错只会落在 `hardware-workbench-app`。
  复刻完用 `git checkout -- crates/` 还原。
- 收口条件：给更新链路补 cfg 或让 Linux 真正启用更新器后，删掉 CI 里的 `--exclude`，本条目随之关闭。

### Linux 死代码与豁免

- `#[allow]` 清单的**唯一真相**是 `crates/app/tests/lint_exemptions.rs` 里钉住的 `EXPECTED`
  （当前为空）。本文不重复维护逐条清单；加一条豁免必须显式改那份清单，测试会红。
- 「豁免是不是空转」：把 `crates/` 下的豁免一次摘光，跑 native clippy（去掉 `-D warnings`
  收集全量），仍报的就是需要的。

### 串口权限错误的逐平台修法（`Serial` 臂）

- 状态：保留（依赖限制）。Owner：`tool-transport`。关闭条件：serialport 暴露权限 kind，或把 POSIX/Windows 两套错误形状写进用例后分叉。
- `tool_transport::translate_error` 的 `Io` 臂已按 kind 判定（权限格并进 `match e.kind()`，OS 原话留在冒号后）。
- 仍未闭合的是 `Serial` 臂：serialport 的 Windows 后端把 `ERROR_ACCESS_DENIED` 折进
  `ErrorKind::NoDevice`（与 FILE/PATH_NOT_FOUND 共用），权限信息在依赖内部就已销毁——
  Windows 半边按 kind 分不出「端口被占用」与「设备不存在」。
- 逐平台修法需要先把 `serialport::Error` 的 POSIX / Windows 两套形状写进用例，再做分叉。
  位置：`crates/transport/src/lib.rs::is_permission_denied` 附近。

## 测试

### 已关闭：场景 `ExpectNoTx` 窗口

2026-11-28 关闭：`ExpectNoTx` 只统计步骤开始之后发布的 TX；取消 fixture 改为永不自行结束的循环，
退出后发布 `scenario.stopped`，再用 80ms 缺席检查证明没有后续 TX。见
`.scratch/quality-10/issues/19-close-expect-no-tx.md`。

### 已关闭：`workspace.json` 备份

2026-11-28 关闭：`write_native_json` 在覆盖保存前把旧文件复制为 `workspace.json.backup`，
与 `tool_core::atomic_write_json` 的备份语义一致；`workspace_save_creates_backup_before_overwrite`
钉住首次不备份、覆盖产生旧内容。

### 已关闭：updater zip 越界条目

2026-11-28 关闭：`extract_zip` 与 `extract_zip_filtered` 对 `enclosed_name == None` 从 warn/skip
改为硬失败；`extract_zip_rejects_traversal_entries` 与
`extract_zip_filtered_rejects_traversal_entries` 钉住。

## 已登记保留

### `vendor/egui_tiles/Cargo.toml` 不在 lint 豁免扫描

- 状态：保留（工具范围）。Owner：`vendor/egui_tiles` + `lint_exemptions` 测试。关闭条件：扫描器覆盖 vendor 清单，或显式登记“不适用”并说明理由。

### `LuaHostError::AlreadyRunning` 零生产者

- 状态：保留（错误面兼容）。Owner：`tool-lua-host` + `tool-extension`。关闭条件：删除变体并同步 `ExtensionError::Lua` 映射，或补上真实的“已在运行”路径与测试。

### 无 `log` logger sink

- 状态：保留（可观测性）。Owner：`hardware-workbench-app`。关闭条件：启动时安装最小 logger，或把性能诊断改为可注入 sink；`docs/performance.md` 已注明当前行为。

