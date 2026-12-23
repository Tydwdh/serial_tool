# 质量评分卡

本文件定义项目内「结构」「局部可读性」「整体」的可重复评分口径。评分卡服务于重构、评审与发布；没有通过全部门禁的代码不得声称 10/10。

## 计分规则

- 每轴 10 条二元门禁，只有 `Pass` / `Fail`，没有部分分。
- 单轴 10 分 = 该轴 10 条全部 `Pass`。
- 综合 10 分 = 三轴都为 10 分；总分取**最弱轴**，不允许用平均分掩盖短板。
- 每条门禁必须有证据：命令输出、测试名、文件链接或评审记录。
- 评审记录使用文末模板，保存到 PR 或 `.scratch/<feature>/review.md`。

## 术语

- **生产代码**：`crates/*/src/**/*.rs` 中，`#[cfg(test)]` 模块之前的代码；不含 `tests/`、`vendor/`、生成文件。
- **生产行**：生产代码的物理行数；空行和注释计入。
- **函数行**：从 `fn` 签名行到匹配的闭合 `}`，含签名、空行和注释。
- **热点文件**：生产行 >800 的文件，或同时承担两个以上可命名职责的文件。
- **证据**：可复现的命令、测试名、CI 任务、文件路径或评审记录。

## 结构轴（10 条）

| # | 门禁 | 证据 |
|---|---|---|
| S1 | 每个 crate 有一句话职责；依赖方向与 ADR/架构文档一致，无循环依赖 | `cargo metadata --no-deps` + `crates/*/tests/architecture.rs` |
| S2 | 非展示层不依赖 UI/窗口库（egui/eframe/gpui/rfd 等）；presentation 层（`tool-ui` + `hardware-workbench-app`）不反向被依赖；`hardware-workbench-app` 不直连 `tool-extension`/`tool-testing` | `cargo test -p tool-application --test architecture`、`crates/app/Cargo.toml` 依赖清单 |
| S3 | 每个生产文件只有一个可命名职责；文件头写职责与关键不变量；没有 `misc`/`util` 垃圾抽屉 | 评审记录 + 文件头 |
| S4 | 每个生产文件 ≤800 生产行 | `rustc scripts/quality_metrics.rs -o target/quality_metrics && ./target/quality_metrics --check` |
| S5 | 每个生产函数 ≤80 行 | 同上 |
| S6 | 关键规则各有一个唯一所有者：`AppCommand` 路由、`send_plan`、`DataBus`、`TransportView`、插件权限表 | 代码引用 + 架构测试 |
| S7 | 公开 API 是有意的：无 dead public surface；`cargo doc` 无 broken intra-doc link；导出项有文档 | `cargo doc --workspace --no-deps` |
| S8 | 领域错误是类型化的；UI 只在边界翻译文案；不用字符串控制流程 | 错误类型 + 评审记录 |
| S9 | 配置 schema、迁移、损坏隔离各有唯一所有者；没有重复 DTO | `crates/app/src/config/mod.rs` + 迁移测试 |
| S10 | 所有边界规则自动化：依赖方向、无 wasm 回流、单端口、无录制/回放 | 架构测试 + `no_wasm_target` 守卫 |

## 局部可读性轴（10 条）

| # | 门禁 | 证据 |
|---|---|---|
| L1 | 标识符使用 `GLOSSARY.md` 的术语；没有同义词漂移 | 评审记录 |
| L2 | 每个生产文件有职责、输入/输出、关键不变量的简短头注释 | 文件头 |
| L3 | 函数 ≤80 行、嵌套 ≤4 层、优先早返回；没有布尔参数陷阱 | 评分脚本 + 评审记录 |
| L4 | 依赖显式传递；没有隐藏全局状态；跨线程/跨模块副作用有明确入口 | 评审记录 |
| L5 | 注释解释“为什么”，不重复“做什么”；没有过期注释；公开项有 rustdoc | `cargo doc` + 评审记录 |
| L6 | 单元测试靠近模块或放 `tests/`，测试名描述行为；关键边界有确定性用例 | 测试文件 + `cargo test` |
| L7 | 用户可见中文错误可操作；不泄露内部错误；被测试钉住的文案保持稳定 | 错误文案测试 |
| L8 | DTO/View 只读；UI 不直接改领域状态，必须经命令/服务入口 | 类型签名 + 评审记录 |
| L9 | 线程归属与消息边界有文档；UI 线程不阻塞、不持锁跨帧；后台任务有取消路径 | 架构文档 + 线程测试 |
| L10 | 没有重复的领域规则实现；共享行为已抽到单一模块（如 `scrollback`、`table`、`ctx`） | 评审记录 + 代码引用 |

## 整体轴（10 条）

| # | 门禁 | 证据 |
|---|---|---|
| O1 | 结构轴与局部可读性轴均为 10/10 | 本评分卡 |
| O2 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets` 在 Windows 与 Linux 通过 | CI 任务 |
| O3 | 架构、契约、场景、UI smoke、性能压力测试均有当前绿证据；没有已知 flaky 用例 | CI + 测试报告 |
| O4 | 仓库自有 known-gaps 清零；保留项有明确 owner、理由与关闭条件 | `docs/known-gaps.md` |
| O5 | README、ARCHITECTURE、GLOSSARY、known-gaps、ADR、插件文档描述当前代码 | 文档链接检查 |
| O6 | 插件 API 0.1、`plugin.json`、`ctx.*`、`workspace.json` v2、marketplace/update 契约通过兼容测试 | 契约测试 + 场景测试 |
| O7 | 性能预算有基线、有测量、无回归；UI 帧、终端 ingest、插件回调有上限 | `docs/performance.md` + 测量记录 |
| O8 | 便携 zip、Windows 安装器、Ubuntu `.deb`、`update.json` 与 SHA256 可构建/校验；回滚路径可用 | CI release 任务 + 手工验证 |
| O9 | 插件沙箱、文件授权、路径穿越、SHA256 校验、更新器提权边界有测试；无未登记 `unsafe` | 安全测试 + `unsafe` allowlist |
| O10 | 维护者能在 5 分钟内从 3 个用户功能定位到代码、测试与文档；评审签字 | 导航演练记录 |

## 例外登记

任何例外必须写入下表，并在代码处引用例外 id。例外不是 Pass；有未关闭例外时对应门禁为 Fail。

| id | 门禁 | 文件/符号 | 理由 | owner | 关闭条件 |
|---|---|---|---|---|---|
| E1 | O9 | Linux 平台/辅助功能链 `quick-xml 0.39.4`（gpui_platform_linux → wayland-scanner / ashpd / accesskit_unix → zbus_xml 5.1.1） | 上游 `zbus_xml 5.x` / wayland-scanner 的 semver 范围不允许 `quick-xml >= 0.41`；Wayland 协议 XML 与 Linux AT-SPI 本地 XML 解析，输入非网络数据 | `hardware-workbench-app` | gpui_platform / accesskit / zbus 升级允许 `quick-xml >= 0.41` 后重跑 `cargo audit` 清零 |

E1 的完整依赖链与关闭条件见 `known-gaps.md`「依赖审计」；CI 的 audit 作业仅忽略上述两条 advisory。

## 评分模板

```markdown
## 质量评分 - <commit/日期>

| 轴 | 分数 | 失败门禁 | 证据 |
|---|---|---|---|
| 结构 | /10 | | |
| 局部可读性 | /10 | | |
| 整体 | /10 | | |

综合：/10（最弱轴）
评审人：
备注：
```
