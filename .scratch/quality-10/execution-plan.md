# 执行计划与 go/no-go

状态：10 决策。目标：按批次把当前 workspace 改到 10/10，最终一次切换。

## 批次

| 批次 | 范围 | 主要产出 | 门禁 |
|---|---|---|---|
| B0 | 质量工具与基线 | `scripts/quality_metrics.rs` 可重复运行；当前 70 条违规清单 | 工具编译、报告可读 |
| B1 | `tool-application` + `app` 长函数 | `workbench/` 六模块；`terminal_store` 拆分；app 8 个 >80 函数提取 | `cargo test -p tool-application`、`cargo test -p hardware-workbench-app`、headless、architecture |
| B2 | `tool-panels` 布局与管理 | `manager/`、`plugins/`、`serial/` | `cargo test -p tool-panels`、启动/dock smoke |
| B3 | `tool-panels` 数据面板 | `terminal/`、`log/`、`sender/`、`table`/`gauge`/`chart` 长函数 | `cargo test -p tool-panels`、UI smoke、性能诊断 |
| B4 | `tool-transport` | `lib.rs` + `manager`/`descriptor`/`config`/`virtual_port`/`close`/`error`/`events`；`windows_native/` | `cargo test -p tool-transport`、错误文案、虚拟串口 |
| B5 | `tool-lua-host` | `runtime`/`sandbox`/`event_loop`/`scheduler`/`ctx`/`command`；`api/serial`、`api/task`、`codec` | `cargo test -p tool-lua-host`、场景测试 |
| B6 | `tool-extension` + `tool-updater` | `manager/`、`manifest/`；updater 五模块 | 各自测试、G-code/场景、SHA/zip |
| B7 | known-gaps + 文档 | 7 条关闭/登记；5 条补登；ARCHITECTURE/README/plugins/performance 修正 | 文档链接、文案测试 |
| B8 | 全量验证 + cutover | 30 条评分卡、Windows/Linux CI、安装器/.deb、update.json、AOCI | 全部 Go 条件 |

## 依赖

- B1 先做：`Workbench` 是 app/panels 的依赖，先稳定其模块边界。
- B2/B3 可并行（不同文件），但都以 B1 的 DTO/查询为输入。
- B4/B5/B6 可并行；B6 的 updater 与其它无共享文件。
- B7 在代码稳定后做，避免文档反复改。
- B8 最后，不可提前宣称 10/10。

## 执行票

- 第一批：`11-split-tool-application.md`（task）。
- 后续批次按上表逐批创建；不预先切成过细的施工单。
- 每票只改自己的文件；跨 crate 接口变化由主 session 合并后统一验证。

## 每批门禁

1. `cargo check` 通过。
2. 该 crate 全部测试 + 直接调用方测试。
3. `scripts/quality_metrics` 的对应违规数下降；不新增。
4. `cargo fmt --all --check` 对该批文件。
5. 不引入新 `unwrap`/`expect`/`panic!`、新 TODO/FIXME、新 allow。
6. 公共 `pub use` 路径不破坏；破坏必须同步所有调用方。

## 最终 Go/No-Go

- 三轴 30 条门禁全过。
- `quality_metrics --check` 零违规。
- fmt/clippy/test/ignored/架构/安装器/场景/配置迁移全绿。
- Windows/Linux 打包与 `update.json` SHA 校验通过。
- 兼容契约 §7 禁止回归清单全过。
- AOCI 重建完成，文档无旧结构叙述。
- 手工 UI smoke 通过。

任一不满足：不合并、不打 tag、不更新 `update.json`。
