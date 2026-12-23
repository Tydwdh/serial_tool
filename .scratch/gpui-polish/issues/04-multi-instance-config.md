# 04: GPUI 多实例配置槽位隔离与字段级合并

Status: closed
Assignee: assistant

## 目标

- 为 `gpui-workspace.json` 引入多实例配置会话（`config_instances`）：
  - 通过 `std::fs::File::try_lock` 在 `gpui-workspace.instance.<slot>.lock` 上分配槽位（单实例默认回到槽位 1）。
  - 将实例私有状态（窗口几何、Dock 布局、选中端口/连接模式/SSH 配置、串口参数、发送历史/模式/周期、每端口档案、终端/日志限流参数）持久化到 `gpui-workspace.instance.<slot>.json`。
  - 写入共享文件 `gpui-workspace.json` 时与磁盘最新值做共享偏好字段级合并，避免多实例相互覆盖。
  - 保留 `HARDWARE_WORKBENCH_GPUI_LAYOUT` 覆盖（单文件隔离测试路径）及首次从旧 `workspace.json` 迁移的语义。
- 更新 Windows 卸载器与 `release_assets` 守卫以覆盖实例文件。

## 验收标准

- 覆盖槽位分配、并发多实例不互盖、共享偏好字段级合并、损坏隔离与高版本只读保护的单元测试全部通过。

## Comments

- 实现 `crates/app/src/config_instances.rs`（`ConfigSession` 槽位文件锁 + `InstanceConfig` + `SharedPreferences` 字段级合并），保留 `HARDWARE_WORKBENCH_GPUI_LAYOUT` 单文件覆盖；在设置面板展示共享配置与活跃实例路径；更新 Windows NSIS/Inno 卸载脚本与 `release_assets` 测试。
- 已通过 `./target/quality_metrics.exe --check`（51176 行，0 违规）、`cargo clippy --workspace --all-targets -- -D warnings` 及 `cargo test -p hardware-workbench-app --all-targets`（130 单元测试 + 6 release_assets + 1 unsafe_allowlist）。
