# 大爆炸切换、回滚与发布

状态：06 决策。依据 `research/baseline.md` §5、§7.1、§8、§9 与 `docs/compatibility.md`。

## 版本与分支

- 目标版本：**3.0.0**。当前 Unreleased 已有破坏性变更（移除录制/回放、命令面板、单端口、监视布局），全仓质量改造再叠一层，2.x 不承载。
- 长分支：`quality-10`；`main` 保持可发布。最终全量绿后一次合并，不做半成品发布。
- 提交粒度：每个模块拆分/known-gap 关闭一个可独立回退的提交；不混入无关功能。

## 数据与兼容

- `workspace.json` 保持 schema v2；不删除/重命名字段。新增字段必须 `#[serde(default)]`。
- 历史 `version` 键、`custom_theme_path`、损坏隔离、未来版本只读继续保留。
- 插件 API 0.1、`plugin.json`、权限、`ctx.*`、场景 DSL、安装目录不变。
- 市场 registry/zip URL、`update.json` 字段与 pinned SHA 不变。
- 安装器卸载范围继续覆盖 `hardware-workbench` 与 `HardwareWorkbench`。
- eframe app_id `hardware-workbench` 不变。

## Cutover 顺序

1. 长分支完成全部拆分、known-gaps、文档与质量门禁。
2. 跑 Windows 全量：fmt、clippy `-D warnings`、test、ignored 压力、`quality_metrics --check`。
3. 跑 Linux：check、clippy `-D warnings`（关闭 updater cfg 缺口后）、test、`.deb` 构建 + 安装冒烟。
4. 手工 UI smoke：启动、虚拟/网络串口、终端/日志/发送器、插件、主题、dock 持久化。
5. 合并 `main`；确认 `Cargo.toml` 版本 3.0.0、`CHANGELOG` 有 3.0.0 小节、`docs/releases/v3.0.0.md` 存在。
6. 打 tag `v3.0.0`；CI 生成便携 zip、Inno 安装器、`.deb`、`SHA256SUMS`。
7. 用上传后的 zip 生成 `update.json`（version/date/download_url/sha256/changelog）；双重 SHA 对账。
8. 验证旧 2.0.0 客户端能读到 3.0.0 更新；验证新包能启动。
9. 发布后 24h 观察：启动失败、更新失败、插件加载、串口连接。

## 回滚

- 保留 `v2.0.0` tag 与 Release zip；`v3.0.0` 出严重问题时：
  - 优先发 `3.0.1` 修复；`update.json` 指向新 zip。
  - 若无法快速修复，把 `update.json` 回指 `v2.0.0` 的 zip（保持 sha256 正确），并在 Release 说明降级步骤。
- 配置无需回滚：3.0.0 不升 schema；2.0.0 读到 3.0.0 配置仍按 v2 解析。
- 本地回滚：保留旧 exe/zip；安装器用户可重装 2.0.0；数据目录不被卸载器以外的东西清空。

## Go / No-Go

Go 需要全部满足：

- `docs/quality-scorecard.md` 三轴 10/10，30 条全过。
- Windows/Linux CI 绿；7 个 ignored 已按计划跑或登记。
- 安装器、`.deb`、便携包、`update.json` 校验通过。
- 兼容契约 `docs/compatibility.md` §7 禁止回归清单逐项通过。
- 没有未关闭的 P0/P1 缺陷；已知问题写入 `known-gaps` 并有 owner。

No-Go 任一：clippy/fmt/test 红、插件场景红、配置迁移丢数据、更新 SHA 不一致、安装器/`.deb` 启动失败、性能回退超过 `docs/performance.md` 预算。

## 用户通知

- `CHANGELOG` 3.0.0：质量改造、模块拆分、known-gaps 关闭、无用户数据迁移。
- Release note：强调插件 API/配置/市场 URL 不变；列出已修复的稳定性问题；给回滚说明。
