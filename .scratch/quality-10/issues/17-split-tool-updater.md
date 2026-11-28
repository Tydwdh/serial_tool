# 拆分 tool-updater

Labels: wayfinder:task
Status: closed
Type: wayfinder:task
Assignee: updater-split
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [确定重写测试与验证策略](05-choose-test-strategy.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Blocks: -
Created: 2026-11-28

## Question

按 `target-architecture.md` 执行 B6 的 updater 部分：

- `crates/updater/src/lib.rs`（1286 生产行）拆为 `lib.rs`（公共导出）+ `network.rs`（代理/HTTP client/下载 URL 白名单）+ `check.rs`（update.json/缓存/版本比较）+ `download.rs`（流式下载/SHA）+ `install.rs`（zip/解压/资源复制/清理）+ `helper.rs`（提权 helper/启动/等待）+ `pending.rs`（待更新标记/apply）。
- 保持 `tool_updater::*` 现有公共路径（`pub use`），不改变行为、错误文案、SHA/zip 安全规则。
- 保留当前 zip 越界硬失败与 `extract_zip_rejects_traversal_entries` / `extract_zip_filtered_rejects_traversal_entries` 测试。

## Acceptance

- 所有生产文件 ≤800 行；相关函数 ≤80 行。
- `cargo test -p tool-updater` 通过。
- `cargo check --workspace` 通过；调用方无需改导入。
- `scripts/quality_metrics` 对 updater 的 FILE/FN 违规清零。
- 不新增 `unwrap`/`expect`/`panic!`、TODO/FIXME、allow。

## Comments

- 

## Resolution

完成 B6 updater 拆分，`crates/updater/src/` 现为：

| 文件 | 生产行 | 职责 |
|---|---:|---|
| `lib.rs` | 58 | 模块声明、公共 `pub use`、共享 `unix_now_ms` |
| `network.rs` | 348 | 代理判定、HTTP 客户端缓存、TLS 回退、下载域白名单与 URL 校验 |
| `check.rs` | 73 | `UPDATE_JSON_URL`、`CheckCache` 与 24 小时缓存读写 |
| `download.rs` | 230 | 流式下载、`.part` 原子 rename、pinned SHA256 校验、`sha256_file` |
| `install.rs` | 226 | 更新目录、zip 解压（含越界硬失败）、资源复制与扩展名过滤 |
| `helper.rs` | 285 | helper 复制/启动/提权与等待替换循环 |
| `pending.rs` | 195 | 待更新标记、SHA 校验、解压替换与备份恢复 |
| `update_info.rs` | 79 | 未改动 |

- 公共 `tool_updater::*` 路径全部经 `lib.rs` 重导出；`pub mod update_info` 不变。
- 行为、错误文案、SHA/zip 安全规则未改；`extract_zip` / `extract_zip_filtered` 越界条目仍硬失败。
- 原 25 个 lib 测试随代码迁入 `check` / `download` / `install` / `network` 的测试模块，`update_info` 8 个测试不动；共 33 个测试通过。
- 超长函数 `launch_update_helper`（98 行）与 `apply_pending_update_impl`（105 行）按阶段提取私有函数，均在 80 行内。
- `cargo test -p tool-updater`：33 passed, 0 failed。
- `quality_metrics`：updater 无 FILE/FN/PANIC 违规（全部生产文件 ≤348 行）。

