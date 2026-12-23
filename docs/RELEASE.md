# 发布与维护

本文说明 Hardware Workbench 的版本号约定、发布准备、`v*` 标签触发的 CI 自动流程、`update.json`
清单以及插件发布链。发布包的打包与安装细节见 [INSTALLER.md](INSTALLER.md)。

## 支持平台

- Windows x64：主开发与发布平台。
- Linux x86_64（Ubuntu 22.04+）：`.deb` 打包并经 CI 冒烟测试。
- macOS **不受支持**：仓库没有 `target_os = "macos"` 的代码分支（全仓 grep 无命中），CI 不构建
  macOS，也没有对应发布包；`transport` 在该平台只会落到未经验证的非 Windows `serialport` 路径。

## 版本号与提交约定

版本号唯一权威来源是根 `Cargo.toml` 的 `[workspace.package].version`（当前 `4.0.5`）。
发布时四者必须一致：

| 载体 | 约定 |
|------|------|
| Git tag | `v<version>`，例如 `v2.0.0` |
| `Cargo.toml` `[workspace.package].version` | 去掉 tag 的 `v` 前缀后的版本号 |
| `CHANGELOG.md` 版本标题 | `## [<version>] - YYYY-MM-DD` |
| `docs/releases/<tag>.md` | 与 tag 同名的发布说明，作为 GitHub Release 正文 |

CI 的 `test` 作业在推送 `v*` 标签时校验前两者一致，并校验 `docs/releases/<tag>.md` 存在
（`.github/workflows/ci.yml:52`，退出码非 0 即失败）。

CHANGELOG 的版本条目用 `- ` 列表记录变更；CI 生成 `update.json` 时从该版本的 `- ` 行抽取
`changelog` 数组（`.github/workflows/ci.yml:337`）。条目为空会让发布作业失败。

发布说明正文可参照 `docs/releases/TEMPLATE.md`。

## 发布准备

1. 修改 `Cargo.toml` 的 `[workspace.package].version`。
2. 在 `CHANGELOG.md` 新增 `## [<version>] - <日期>` 一节，列出变更。
3. 新建 `docs/releases/v<version>.md`（发布说明正文）。
4. 本地跑一遍 CI 等价检查：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test -p tool-databus -- --ignored
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo audit --ignore RUSTSEC-2026-0194 --ignore RUSTSEC-2026-0195
```

`cargo audit` 的两条 ignore 是 E1（Linux 辅助功能链的 quick-xml），原因与关闭条件见
[known-gaps.md](known-gaps.md)「依赖审计」与 [quality-scorecard.md](quality-scorecard.md)。

5. 提交准备变更并打标签，推送 `main` 与标签：

```bash
git add -A
git commit -m "release: v4.0.5"
git tag -a v4.0.5 -m "v4.0.5"
git push origin main
git push origin v4.0.5
```

## CI 自动流程

工作流定义在 `.github/workflows/ci.yml`，触发条件为 `workflow_dispatch`、推送到 `main`、
推送 `v*` 标签或针对 `main` 的 PR（`.github/workflows/ci.yml:3`）。共 4 个作业：

| 作业 | Runner | 作用 |
|------|--------|------|
| `test`（Test & Lint） | `windows-latest` | 格式、clippy、质量指标、文档、测试、压力门禁；标签上再打包并构建安装器 |
| `linux-deb`（Ubuntu .deb） | `ubuntu-22.04` | Linux 检查/文档/测试，构建 `.deb` 并通过 `xvfb-run` 无头启动冒烟 |
| `audit`（Dependency audit） | `ubuntu-latest` | `rustsec/audit-check`；只忽略 E1 两条 advisory |
| `release`（GitHub Release） | `windows-latest` | 仅在标签上运行，依赖前三个作业 |

### `test`

始终执行：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
质量指标 `./target/quality_metrics --check`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、
`cargo test --workspace --all-targets`、压力门禁 `cargo test -p tool-databus -- --ignored`，以及
`scripts/generate-update-json.ps1` 的 1 MiB 合成产物正/负用例。

推送 `v*` 标签时追加：

1. **校验发布元数据**：tag 版本 == `hardware-workbench-app` 包版本，且 `docs/releases/<tag>.md` 存在。
2. **便携包**：运行 `.\package.bat`。
3. **安装器**：`choco install innosetup`，再 `.\installer\build-installer.ps1 -SkipPackage`。
4. **校验和**：为 `dist/hardware-workbench-app.zip` 与 `dist/HardwareWorkbenchSetup.exe` 生成
   `dist/SHA256SUMS.txt`。
5. 上传 `hardware-workbench-windows` artifact（zip、安装器、`SHA256SUMS.txt`）。

### `linux-deb`

安装 `libgl1-mesa-dev`、`libgl1-mesa-dri`、`libssl-dev`、`libudev-dev`、`libwayland-dev`、`libx11-dev`、
`libxkbcommon-dev`、`pkg-config`、`mesa-vulkan-drivers`、`xvfb` 等构建与无头运行库，然后 `cargo check --workspace`、全 workspace
`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets` 与
`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`。

随后构建 `.deb`（`bash ./installer/linux/build-deb.sh`），校验包元数据，在
`/usr/lib/hardware-workbench/`、桌面项、图标与字体上做安装检查，并通过 `xvfb-run` 启动已安装二进制验证无头启动与随包字体加载；标签上再生成
`dist/SHA256SUMS-linux.txt` 并上传 `hardware-workbench-linux` artifact。

### `audit`

`rustsec/audit-check@v2` 对 `Cargo.lock` 做依赖漏洞审计，只忽略 E1 的两条
`RUSTSEC-2026-0194` / `RUSTSEC-2026-0195`；其余漏洞会让作业变红，`release` 依赖本作业。

### `release`

仅在 `v*` 标签上运行。步骤：

1. 下载两个 artifact。
2. **记录将要上传的 zip 摘要**——必须在创建 Release 之前，哈希的对象就是即将上传的那一份。
3. 创建 Release：正文取 `docs/releases/<tag>.md`，附件为 zip、安装器、`.deb`、`SHA256SUMS.txt`、
   `SHA256SUMS-linux.txt`，并 `generate_release_notes: true`。
4. 切回默认分支，重新下载 zip 只为计算摘要。
5. 生成 `update.json` 并提交回默认分支：调用
   `scripts/generate-update-json.ps1`（zip 字节下限、SHA256SUMS 交叉校验、已上传
   摘要比对、CHANGELOG 抽取都在脚本内），验证通过后提交 `update.json`。

## update.json

桌面端启动时读取 `https://raw.githubusercontent.com/Tydwdh/serial_tool/main/update.json`，结构见
`crates/updater/src/update_info.rs:9`：

| 字段 | 必填 | 说明 |
|------|------|------|
| `version` | 是 | 最新版本号 |
| `date` | 是 | 发布日期（CI 用中国标准时间，格式 `yyyy-MM-dd`） |
| `tag` | 否 | 发布标签（缺省按 `v<version>` 生成发布页链接；CI 写入 `v<version>`） |
| `download_url` | 是 | 指向 GitHub Release 中 `hardware-workbench-app.zip` 的 URL |
| `sha256` | 是 | 发布产物的 SHA256，恰好 64 位十六进制 |
| `changelog` | 否 | 该版本 CHANGELOG 的 `- ` 条目 |

`sha256` 为**必填**：缺失或不满足 64 位十六进制时，客户端直接拒绝并报「解析更新信息失败：…」，
不会静默接受（`crates/updater/src/update_info.rs`）。下载流哈希与外置固定值一致前不
落最终名，apply 前再与磁盘文件比对一次。`crates/download/src/signing.rs` 额外提供可选
`signature` 字段的 Ed25519 验签（分别由编译期 `HARDWARE_WORKBENCH_UPDATE_PUBLIC_KEY` 与
`HARDWARE_WORKBENCH_MARKETPLACE_PUBLIC_KEY` 控制是否强制验签）；默认构建未配置公钥时，信任根仍为
GitHub 仓库写权限 + TLS 域白名单 + pinned SHA256。当前无 Windows/macOS 代码签名。

发布作业调用 `scripts/generate-update-json.ps1` 写入摘要，并做双重校核：

1. **与 artifact 自带清单比对**：同一份 artifact 里的 `SHA256SUMS.txt` 必须对
   `hardware-workbench-app.zip` 恰好声明 1 行，且与该摘要一致。
2. **与已上传 Release 的 zip 比对**：拿创建 Release 之前记录的摘要再对一次，避免「pin 描述的
   不是用户拿到的字节」。

此外有下限把关：待发布 zip 小于 1 MiB 时拒绝使用其摘要，因为截断的 zip 同样能算出
格式合法的 SHA256。

2026-12-05 已用真实 portable zip 本地验证该脚本：正常路径生成 9 条 changelog；错误上传
摘要、过小 zip、清单不一致、缺 changelog 四条失败路径均按预期报错。CI 的 `test` 作业
另外用 1 MiB 合成产物跑一遍正常路径与“错误上传摘要必须失败”的用例。

该更新流程用于 **Windows 便携版**；Ubuntu `.deb` 用户下载新版本 `.deb` 后用系统包管理器升级。

## 发布插件

插件源码、市场索引与版本化 ZIP 均在仓库内维护。发布脚本为
`plugin-marketplace/scripts/publish.ps1`：

```powershell
.\plugin-marketplace\scripts\publish.ps1 `
  -PluginId gcode-sender `
  -Version 0.4.0
```

脚本默认从 `plugins/<plugin-id>/` 读取源码，把产物写入 `plugin-marketplace/`，并更新
`registry.json` 的版本、下载 URL、SHA256 与文件大小。完整流程见
[../plugin-marketplace/README.md](../plugin-marketplace/README.md)。

## 常见问题

### Windows 上构建报找不到 `windows-sys`

`windows-sys` 属于 `transport` crate 的 Windows 专用实现。`transport` 的 `windows_native`
模块以 `#[cfg(windows)]` 编译（`crates/transport/src/lib.rs:19`），因此该路径只应在 Windows 上
构建；跨平台构建时不应触发该依赖。

### 改了插件脚本但运行时仍是旧版

`crates/app/build.rs` 负责把仓库 `plugins/`（以及 `assets/themes/`）同步到
`target/<profile>/plugins`（`crates/app/build.rs`）。构建脚本报错时先确认 `plugins/` 目录存在。

### macOS 上能构建吗

不能作为受支持场景对待。判定依据与替代路径见本文开头「支持平台」一节。
