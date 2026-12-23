# 02: 清理 `crates/platform` 与 `crates/application` 中的 Web Serial 残留抽象

Status: closed
Assignee: assistant

## 目标

- 按 `ADR-0001` 与 `ADR-0002` 移除已无调用方的 Web Serial 遗留接口与字段：
  - `PortDescriptor.authorized`、`TransportCapabilities.request_port`、`TransportError::NoPortAvailable` / `PermissionDenied`、`TransportBackend::request_port`
  - `AppCommand::RequestPort`、`CommandEffects::request_port`、`TaskKind::RequestPort`、`spawn_request_port`
- 同步更新 `crates/platform/tests/*`、`crates/application/tests/*` 与相关注释，保持既有中文错误文案契约不受影响。

## 验收标准

- 全仓不再存在 `request_port` 或浏览器串口授权字段/枚举。
- `cargo test -p tool-platform -p tool-application` 全部通过。

## Comments
