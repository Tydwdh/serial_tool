# 06: CI 门禁补强、文档同步与全量回归验证

Status: closed
Assignee: assistant

## 目标

- 在 `.github/workflows/ci.yml` 中补齐 `cargo doc --workspace --no-deps` 检查。
- 在 WSL Ubuntu 实测 Linux 构建、打包与无头冒烟可行性，将可靠通过的 Linux 冒烟检查接入 `.github/workflows/ci.yml`。
- 同步更新 `GLOSSARY.md`（修正过时的 egui/eframe/tool-panels 表述）、`docs/ARCHITECTURE.md`、`docs/performance.md`、`docs/RELEASE.md`、`docs/known-gaps.md` 与 `docs/compatibility.md`。
- 完成全量 fmt / quality_metrics / clippy / test / pressure / doc 验证，并关闭 `.scratch/gpui-polish/` 全部工单。

## 验收标准

- Windows 本机与 WSL Ubuntu 验证均通过。
- 所有工单标记 `Status: closed`，全部门禁为绿色。

## Comments

- 已在 `.github/workflows/ci.yml` 的 `test` 与 `linux-deb` 作业补齐 `RUSTDOCFLAGS: -D warnings` `cargo doc --workspace --no-deps`；在 WSL Ubuntu 实测完成 `libfontconfig1-dev`/`libvulkan-dev` 等依赖下全工作区 `clippy`、`cargo test --workspace --all-targets`（含修复 Unix-only `crates/transport/src/ssh.rs` 测试调用缺少的第 6 个唤醒参数及 Linux 条件编译引入）、`cargo doc` 与 `xvfb-run` 无头启动验证（`status=124`，成功加载随包字体 `NotoSansSC-VF.ttf` 与 `JetBrainsMonoNerdFontMono-Regular.ttf`），并将对应 `.deb` 安装后无头启动冒烟测试接入 `linux-deb`。
- 已同步更新 `GLOSSARY.md` 与 `docs/{ARCHITECTURE,performance,compatibility,known-gaps,INSTALLER,quality-scorecard,RELEASE}.md`，移除过时 `egui`/`eframe`/`tool-panels`/`Showcase`/`crates/app/src/reconnect.rs` 等引用。
- 全工作区 Windows 本机 final gate（`cargo fmt --all --check`、`./target/quality_metrics.exe --check` 0 违规、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`、`cargo test -p tool-databus -- --ignored`、`cargo doc --workspace --no-deps`）全部通过。
