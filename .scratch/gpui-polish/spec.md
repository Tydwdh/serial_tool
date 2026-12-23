# GPUI 工程收口与性能/可靠性优化 (`gpui-polish`)

## 背景与目标

在 `v4.0.5` 完成 `egui` → `GPUI` 前端迁移后，解决以下架构、性能、并发可靠性与工程卫生短板，同时严格满足 `docs/quality-scorecard.md`、`docs/compatibility.md`、`scripts/quality_metrics.rs` 与 `crates/application/tests/architecture.rs` 门禁：

1. **事件驱动唤醒与自适应轮询**：接入 `DataBus::set_wake_hook`、`Workbench::set_wake_hook` 与 `SshTerminalSession::spawn_with_wake` 驱动 `WakeSignal`，消除空闲时 16ms 固定轮询与高频空转，按最早到期截止时间自适应唤醒。
2. **多实例配置隔离**：为 `gpui-workspace.json` 引入基于 OS 文件锁的实例槽位文件（`gpui-workspace.instance.<slot>.json`）与共享偏好字段级合并，兑现「多端口靠多实例」承诺。
3. **解耦 `tool-marketplace` 与 `tool-updater`**：提取共享下载、代理、域名白名单、SHA256 校验、安全解压与可选 Ed25519 验签至 `crates/download`，保留 `v4.0.x` 取消下载与资产域白名单修复。
4. **`crates/app` 目录分层与命名收口**：将 58 个平铺文件按职责归入子目录、减少 `use super::*;`、将 `Showcase` 重命名为 `WorkbenchApp`，并删除已过时的 `spikes/gpui-showcase/`。
5. **Web Serial 残留清理与 CI / 文档收口**：依 `ADR-0001`/`ADR-0002` 移除 `request_port`/`authorized`/`NoPortAvailable`/`PermissionDenied` 等 Web Serial 残留；在 CI 补齐 `cargo doc --workspace --no-deps` 与 Linux 冒烟检查（经 WSL Ubuntu 实测后再合入），同步 `GLOSSARY.md` 与架构/性能/发布文档。

## 不在范围内（刻意保留）

- SSH 密码按 `docs/known-gaps.md` 现行设计继续保存在工作区 JSON（不引入平台密钥链 FFI/新外部依赖）。
- 保持 `docs/compatibility.md` 锁定的全部插件 API 0.1、配置迁移与 CLI 契约不变。
