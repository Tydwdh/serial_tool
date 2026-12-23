# 01: 提取 `crates/download` 解耦 `tool-marketplace` 与 `tool-updater`

Status: closed
Assignee: assistant

## 目标

- 新增工作区成员 `crates/download`（`tool-download`），承接代理客户端、HTTPS/域白名单校验、流式 SHA256 下载（含取消令牌）、zip 安全解压与可选 Ed25519 清单验签。
- 让 `tool-marketplace` 直接依赖 `tool-download`，移除对 `tool-updater` 的反向借用依赖。
- 保留 `v4.0.5` 的全部更新修复：`DOWNLOAD_CANCELLED`、`.githubusercontent.com` / `release-assets.githubusercontent.com` 白名单、`UpdateInfo.tag` 等，并保持 `tool_updater::*` 公共路径兼容。

## 验收标准

- `crates/marketplace/Cargo.toml` 不再依赖 `tool-updater`。
- `cargo test -p tool-download -p tool-updater -p tool-marketplace` 全部通过。
- `crates/application/tests/architecture.rs` 与 `scripts/quality_metrics.rs --check` 全部通过。

## Comments
