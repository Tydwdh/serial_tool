# 文档、ADR 与 AOCI 重建

状态：09 决策。依据 `research/baseline.md` §7.1、§7.2、§7.4、§8.6。

## 顺序

1. 代码拆分与 known-gaps 关闭先完成，避免文档反复改。
2. 更新长期文档：README、ARCHITECTURE、GLOSSARY、known-gaps、compatibility、quality-scorecard、插件文档、RELEASE/INSTALLER/performance。
3. 追加 ADR-0005（模块级重写）与必要的后续 ADR；不重写 0001-0004。
4. Cutover 合并后重新生成 AOCI；旧 baseline 作废。

## 文档处置

| 文档 | 处置 | 必须修正 |
|---|---|---|
| `README.md` | 更新 | 构建/测试/发布命令与新模块一致；无 Web 叙述。 |
| `docs/ARCHITECTURE.md` | 重写相关章节 | schema v2（当前写 v1）；`.backup` 真实行为；性能日志 sink；recorder 残留；crate 计数；vendor 补丁指针。 |
| `docs/GLOSSARY.md` | 保留 + 质量术语 | 已加结构/局部可读性/整体/10/10/生产代码/热点文件。 |
| `docs/compatibility.md` | 保持 | 重写后逐项复核；`.backup` 事实与承诺对齐。 |
| `docs/quality-scorecard.md` | 保持 | 门禁证据随新模块更新。 |
| `docs/known-gaps.md` | 重写 | 7 条逐条关闭/保留；补登 baseline §7.2 #8-#12；改名同步源码/CI 引用。 |
| `docs/performance.md` | 更新 | 删除 recorder；说明无 logger sink 或补 sink；保留压力门禁。 |
| `docs/plugins/*` | 更新 | `lua-api.md` 命令 payload 的 `args` 与代码对齐；manifest/scenarios/spec 重新生成。 |
| `plugin-marketplace/README.md` | 更新 | 删除 Web/浏览器 Lua VM 叙述。 |
| `docs/RELEASE.md` / `INSTALLER.md` | 更新 | 3.0.0 流程、SHA 对账、回滚。 |
| `CHANGELOG.md` / `docs/releases/` | 追加 | 3.0.0 小节与发布说明；不重写历史。 |
| ADR-0001..0004 | 保持 | 不替代。 |
| ADR-0005 | 已新增 | 模块级重写与 crate 拓扑。 |
| `vendor/egui_tiles/PATCHES.md` | 已新增 | P0-P6；P1 删除；升级流程。 |

## known-gaps 关闭归属

| 条目 | 动作 |
|---|---|
| 发送路径错误文案 | 保持文案；测试同步；不改语义。 |
| 预检规则来源 | 统一 `hex_error` 与 `send_plan` 的 `0x` 处理；两侧测试都保留。 |
| `is_network` 计算 | 改为类型化 `SendTarget::{Serial, Network}`（内部 API 可变化），保留两种端口命名兼容。 |
| Linux clippy 缺口 | 补 updater 的 cfg 或让 Linux 启用更新器；删除 CI `--exclude`。 |
| Linux 死代码/豁免 | 清到 `lint_exemptions` 只留必要项，或全部删除。 |
| Serial 权限错误 | 按 POSIX/Windows 两套形状区分“占用/不存在”；补测试。 |
| `ExpectNoTx` | 按 test-strategy：事件 id + 终止标记 + Drain。 |
| vendor lint 扫描缺口 | `lint_exemptions` 扫描包含 `vendor/egui_tiles`，或显式登记不适用。 |
| updater 越界条目 | 决定硬失败；补 zip 测试。 |
| LuaHostError::AlreadyRunning / ExtensionError::Lua | 删除零生产者变体或补真实路径；更新测试。 |
| `workspace.json.backup` | 要么生产保存产生 `.backup`，要么文档改为只承诺临时文件 + 损坏隔离。 |
| 无 logger sink | 加最小 logger 或把性能诊断改为可注入 sink；更新 performance 文档。 |
| AOCI 缺口 | 新文档与 `.scratch/quality-10` 不纳入长期索引；vendor 仍排除；cutover 后重生成。 |

## AOCI

- 当前 233 条目、baseline 269 文件，早于 2026-11-28 且缺 `docs/compatibility.md`、`docs/quality-scorecard.md`。
- Cutover 后运行完整 overview/维护流程，重新 baseline；不把 `.scratch/quality-10` 纳入长期索引。
- `vendor/` 继续在 `exclude_root_dirs`；补丁登记由 `PATCHES.md` + ADR 承担。
- AOCI 重建后，文档门禁才算通过。

## 文档门禁

- `docs/README.md` 链接全部可打开。
- 无 `Recorder`/`Web 版` 过期叙述（历史 CHANGELOG/ADR/GLOSSARY 除外）。
- 架构文档中的 schema、crate 数、测试命令与代码一致。
- `cargo test` 中的 `spec.generated.md` 同步测试通过。
- AOCI 概述与当前 workspace 匹配。
