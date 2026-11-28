# 测试与验证策略

状态：05 决策。依据 `research/baseline.md` §6、§7.2、§6.12。

## 原则

- **测试是资产，不是重构的牺牲品。** 现有 686 个测试全部保留；移动文件/改名时同步更新路径，不删除断言。
- **行为优先于形状。** 契约测试钉行为；源码形状守卫（startup_order、reconnect_wiring、plugin_restart_handoff、transport_error_sites、端口投影）在模块拆分后重写等价断言，不直接删除。
- **确定性优先。** 不用“等待 N 毫秒”当同步手段；取消/超时用事件 id、排空步或终止标记。
- **每批拆分必须可验证。** 单 crate 测试 → 相关契约 → 全工作区；最终一次全量。

## 资产处置

| 资产 | 处置 |
|---|---|
| 581 个内联单元测试 | 随模块移动；测试模块可拆到同目录子模块；测试名保持行为描述。 |
| 105 个集成测试 | 保留；只更新路径/导入；架构守卫按新模块重写。 |
| 22 个 headless 契约 | 保留全部；`Workbench` 公共入口不变，断言不改语义。 |
| 16 个架构/安装器/启动/重连/交接测试 | 重写形状断言以指向新文件/符号；覆盖范围不得缩水。 |
| 12 + 8 + 6 个文案测试 | 逐字保留；错误串改动必须同步测试与兼容契约。 |
| 8 个 UI smoke | 保留；新增启动、dock 持久化、插件面板 3 个最小 smoke。 |
| 2 个结构压力 + 5 个计时 | 结构压力进 CI；计时保持 `#[ignore]`，单独记录。 |
| 7 个 `#[ignore]` | 保持显式；CI 的 `--ignored` 只跑 2 个结构压力；计时单独跑。 |
| 插件场景/G-code 端到端 | 保留；真实 Lua + 虚拟串口。 |

## `ExpectNoTx` 决议

当前 80ms 窗口不可靠：取消派发最坏 ≈3.3s，且步骤前 backlog 的 TX 也算违规。

决定：

1. `ExpectNoTx` 改为**只统计本步开始之后发布的 TX**：步骤开始时记录 `latest_event_id`，只检查 id 更大的匹配事件。
2. 取消用例改为正向断言：fixture 使用不会自行结束的循环；取消后写一条终止标记，断言标记出现而不是“等待窗口内没有 TX”。
3. 需要排空时增加显式 `Drain` 步，不用固定 sleep。
4. 保留一个短窗口只作为“没有新 TX”的快速失败，不作为唯一证据。

## 新增门禁

- `scripts/quality_metrics.rs --check`：生产文件 ≤800、函数 ≤80、零 `unwrap`/`expect`/`panic!`、零 TODO/FIXME、allow 清单。
- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`（Windows；Linux 在关闭 updater cfg 缺口后同样加 `-D warnings`）
- `cargo test --workspace --all-targets`
- `cargo test -p tool-panels -p tool-databus -- --ignored`
- `cargo test -p egui_tiles`
- 架构守卫、安装器范围、配置迁移、插件场景、市场 SHA、更新器 SHA。
- 手工 UI smoke：启动、连接虚拟/网络串口、终端/日志/发送器、插件面板、主题、布局持久化。

## 分阶段验证

| 阶段 | 必跑 |
|---|---|
| 拆分单个 crate | 该 crate 全部测试 + 相关契约测试 + `cargo check` |
| 跨 crate 接口变化 | 调用方测试 + 架构测试 + headless |
| 全部拆分完成 | `quality_metrics --check` + fmt + clippy + 全工作区测试 + ignored 压力 |
| 发布前 | Windows/Linux CI、安装器、`.deb`、`update.json` SHA、插件场景、手工 smoke |
| cutover 后 | AOCI 重生成 + 文档链接检查 + 30 条评分卡 |

## 不做什么

- 不为过门禁删除测试或缩小断言。
- 不把源码形状守卫替换成“文件存在”这类恒绿检查。
- 不用更长 sleep 修 `ExpectNoTx`。
- 不在拆分中途跑全量 clippy/test（按批跑）。
