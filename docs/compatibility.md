# 兼容契约

本文件锁定全仓重写不得静默改变的用户可见契约。内部 crate API、模块路径与实现可以重写；本文件列出的表面必须保持，或按「迁移」列执行。

状态定义：

- **保持**：行为、格式或标识不变；重写后必须通过同一契约测试。
- **允许变化**：不承诺兼容，但必须在变更说明中列出。
- **迁移**：允许改变，但必须提供旧数据/旧客户端的迁移路径。

## 1. 插件契约

| 项 | 状态 | 说明与证据 |
|---|---|---|
| `api_version` 0.1 | 保持 | 当前唯一支持版本；`crates/extension/src/manifest.rs` 的 `SUPPORTED_PLUGIN_API_VERSIONS`。 |
| `plugin.json` 顶层字段 | 保持 | `id`、`name`、`version`、`api_version`、`runtime`、`main`、`permissions`、市场元数据、`contributes`、`live`；见 `docs/plugins/manifest.md`。 |
| `runtime` | 保持 | 仅 `lua`；见 `crates/extension/src/spec.rs`。 |
| 权限名 | 保持 | `bus`、`log`、`serial`、`ui`、`storage`、`timer`、`testing`、`dialog`、`fs.read.user_selected`、`task`、`config`。 |
| `ctx.*` API | 保持 | `ctx.plugin`、`ctx.now_ms`、`ctx.commands`、`ctx.log`、`ctx.bus`、`ctx.serial`、`ctx.ui`、`ctx.timer`、`ctx.session`、`ctx.dialog`、`ctx.fs`、`ctx.task`、`ctx.config`、`ctx.test`；见 `docs/plugins/lua-api.md`。 |
| `contributes` 协议 | 迁移 | commands / ui 插槽 / settings 枚举与校验保持；动态插件面板 `contributes.panels` 与 `create_chart/form/attitude/gauge/table` API 已按 ADR-0006 移除，`UI_SLOTS`、`UI_KINDS`、`SETTING_KINDS` 见 `spec.rs`。 |
| `live` 回退 | 保持 | 缺少 `live.main`/`live.permissions` 时回退到顶层 `main`/`permissions`。 |
| 场景 DSL | 保持 | `crates/extension/src/scenario.rs` 与 `docs/plugins/scenarios.md` 的步骤/断言兼容。 |
| 插件安装目录 | 保持 | `<数据目录>/plugins/<plugin-id>/`；插件 id 仍是安全路径片段。 |
| 插件配置 | 迁移 | 现有 `plugin-config/` 文件必须可读；如需改布局，提供一次性迁移并保留原件。 |
| 内部宿主实现 | 允许变化 | `lua_host`/`extension` 的内部类型、线程模型、crate 路径可重写。 |

## 2. 配置与持久化

| 项 | 状态 | 说明与证据 |
|---|---|---|
| `workspace.json` schema v2 | 保持 | 旧版读入兼容与迁移映射见 `crates/app/src/config/mod.rs::AppSettings` 与 `crates/app/src/config/layout.rs`。 |
| 历史 `version` 键 | 迁移 | 仍按版本键读取；不得在升级后把旧配置当损坏文件隔离。 |
| `custom_theme_path` → `theme_path` | 迁移 | v0 配置继续迁移；不得丢失主题。 |
| 原子写 + `.backup` | 保持 | 先临时文件再 rename；旧文件保留 `.backup`；`workspace_save_creates_backup_before_overwrite` 钉住。 |
| 损坏隔离 | 保持 | 解析失败时隔离为 `.corrupt-*.backup`，不静默覆盖。 |
| 未来版本只读 | 保持 | `schema_version` 高于当前程序时只读，不写回。 |
| 配置路径 | 保持 | 旧版 `HardwareWorkbench/workspace.json` 只读迁移；GPUI 共享配置为 `HardwareWorkbench/gpui-workspace.json`，并发多实例使用 `gpui-workspace.instance.<slot>.json`/`.lock` 与 `gpui-workspace.shared.lock` 隔离独占状态并对共享偏好做字段级合并（`HARDWARE_WORKBENCH_GPUI_LAYOUT` 覆盖走单文件隔离模式）。 |
| 新增可选字段 | 允许变化 | 必须 `#[serde(default)]`，旧客户端忽略未知字段。 |
| 删除/重命名字段 | 迁移 | 必须升 schema 版本并提供迁移；不得让旧版把新配置当损坏。 |
| 布局/主题/发送历史 | 迁移 | 现有字段继续读取；布局版本迁移保留。 |
| 内部配置类型 | 允许变化 | `AppSettings` / `LayoutState` / `InstanceConfig` 的模块位置与序列化实现可重写，JSON 形状与迁移契约不变。 |

## 3. 发布与更新

| 项 | 状态 | 说明与证据 |
|---|---|---|
| `update.json` 字段 | 保持 | `version`、`date`、`download_url`、`sha256`、`changelog` 与可选 `tag`；见根目录 `update.json`。 |
| pinned SHA256 | 保持 | 客户端校验下载 zip；缺失/畸形 sha256 拒绝更新。 |
| 更新 URL 形状 | 保持 | GitHub Releases 的 `hardware-workbench-app.zip`。 |
| 市场 `registry.json` | 保持 | `version`、`plugins[]` 的 `id`/`version`/`api_version`/`download_url`/`sha256`/`size`/`manifest_url`/`main_url`/`published`。 |
| 市场下载 URL | 保持 | `main` 分支上的版本化 zip 与 `plugins/` 模板路径不变。 |
| 安装器卸载范围 | 保持 | 同时覆盖 `hardware-workbench` 与 `HardwareWorkbench` 两个目录。 |
| 版本号 | 允许变化 | 全仓重写可发布 3.0.0；`update.json` 契约不变。 |
| 发布包布局 | 迁移 | 可调整内部路径，但安装器、`.deb`、便携包必须仍能启动并找到 `assets/`、`plugins/`。 |

## 4. 产品行为

| 项 | 状态 | 说明与证据 |
|---|---|---|
| 单窗口单活动连接 | 保持 | 连接新端口先关闭旧端口；终端清空；多端口靠多实例。 |
| 自动重连 | 保持 | 设备失联/端口消失后按退避重试；可取消；手动连接清除待重连。 |
| 本地串口 | 保持 | 波特率/数据位/停止位/校验位、DTR/RTS、Windows overlapped IO、设备存活探测。 |
| 网络串口 | 保持 | WebSocket + JSON-RPC 2.0 接 Moonraker/Klipper；TX `printer.gcode.script`，RX `notify_gcode_response`；无 DTR/RTS。 |
| 虚拟串口 | 保持 | 场景测试与 CI 使用；不暴露给普通用户。 |
| 接收区/日志 | 保持 | 文本/HEX/原始显示、搜索、时间戳、跨包拼接、导出、保留上限。 |
| 发送器 | 保持 | 文本/HEX、换行、严格模式、历史、周期发送、插件按钮；作为可停靠 Dock 面板参与布局。 |
| 设备面板 | 保持 | 端口分组/别名、串口参数、网络串口表单、连接状态。 |
| 插件市场 | 保持 | 刷新、安装、卸载、SHA256 校验、已安装标记。 |
| 自动更新 | 保持 | 检查、下载、校验、提权 helper、启动时应用、回滚。 |
| 默认主题/布局 | 允许变化 | 视觉与默认布局可重设计；功能入口不得消失。 |
| 内部命令/事件名 | 允许变化 | `AppCommand`/`TaskKind`/`AppEvent`/DataBus topic 可重写；对外插件 topic 契约除外。 |

## 5. 文案与诊断

| 项 | 状态 | 说明与证据 |
|---|---|---|
| 被测试逐字钉住的错误串 | 保持 | 例如 `crates/application/tests/headless.rs` 的非法 HEX 串、`docs/known-gaps.md` 的错误文案条目。 |
| 插件诊断 code | 保持 | `unsupported_api_version`、`manifest_validation_error` 等 code 不变；文案可改进但需测试同步。 |
| 状态栏/通知语义 | 保持 | 连接失败、设备失联、更新失败等必须仍可操作；允许改文案。 |
| 内部日志文案 | 允许变化 | 不作为用户契约。 |

## 6. CLI 与平台

| 项 | 状态 | 说明与证据 |
|---|---|---|
| `--check-update-once` | 保持 | 打印更新检查结果；失败非零退出。 |
| `--apply-pending-update <exe>` | 保持 | Windows 更新 helper 入口。 |
| 旧版 eframe app_id | 迁移 | `hardware-workbench` 旧目录不再写入，Windows 卸载清理保留兼容。 |
| Windows/Linux | 保持 | 两个平台都要构建、测试、打包；不支持 macOS。 |
| 内部 crate API | 允许变化 | 不作为外部契约；插件与配置是唯一外部表面。 |

## 7. 禁止回归清单

重写后必须逐项验证：

- 安装并启用一个现有 `api_version: 0.1` 插件，`ctx.*` 回调仍工作。
- 旧 `workspace.json`（含 `version` 键、`custom_theme_path`）能加载且不隔离。
- 未来版本 `workspace.json` 只读，原文件不被覆盖。
- 网络串口能连接 Moonraker/Klipper，发送 gcode 并收到响应。
- 拔线后设备列表变灰、自动重连可取消。
- 终端/日志导出包含当前过滤条件，保留上限裁剪不漏行。
- 市场安装校验 SHA256；`update.json` 的 SHA256 与发布 zip 一致。
- Windows 安装器卸载覆盖两个数据目录；Ubuntu `.deb` 启动后资源路径正确。

## 8. 验证归属

| 契约 | 测试/命令 |
|---|---|
| 插件 API/场景 | `cargo test -p tool-extension --test serial_scenario`、`cargo test -p tool-extension` |
| 配置迁移 | `cargo test -p hardware-workbench-app config::` |
| 发送路由/错误文案 | `cargo test -p tool-application --test headless` |
| 架构边界 | `cargo test -p tool-application --test architecture` |
| 发布资产/安装器 | `cargo test -p hardware-workbench-app --test release_assets` |
| 发布/更新 | CI release 任务 + `--check-update-once` |
