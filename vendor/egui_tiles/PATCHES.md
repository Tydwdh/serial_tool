# egui_tiles 本地补丁登记

基线：crates.io `egui_tiles 0.16.0`（SHA-256 `9eb8fef6130bd04fcb7bb3584845605e57c56fed249bc3ca5a568e696cc0a174`）。  
本地目录：`vendor/egui_tiles`，workspace 通过 `[patch.crates-io]` 指向这里。  
完整事实报告：`.scratch/quality-10/research/egui-tiles.md`。

## 补丁清单

| ID | 位置 | 作用 | 上游状态 | 备注 |
|---|---|---|---|---|
| P0 | `behavior.rs`、`tree.rs`、`lib.rs` | `DragPreview` 携带目标 tile、插入种类、原始矩形，供应用绘制拆分/合并徽标 | 0.16–0.18 均无 | 首次导入 `cd3196c` 即存在；不能等价地在应用侧实现 |
| P2 | `lib.rs`、`container/linear.rs` | 垂直投放带从半块面板缩成上下 12pt 边缘条，`DROP_ZONE_THICKNESS` 单一常数 | 无 | 有 `lib.rs` / `tiles.rs` 单测 |
| P3 | `container/tabs.rs` | 拖拽经过标签组不切换 active，不触发 `TabSelected` 持久化 | 上游故意保留相反行为 | 有行为风险；升级时需保留或重新评估 |
| P4 | `tree.rs` | 松手/Esc 后清理所有 tile 的平滑预览矩形 | 上游只在 `any_released` 清理 | 小型 bug fix |
| P5 | `lib.rs` | 投放候选距光标 >16pt 时放弃，不吸附最近目标 | 无 | 有 `drop_candidate_requires_the_cursor_to_stay_close` |
| P6 | `behavior.rs` | active tab 下划线钩子（默认零宽度） | 无 | 应用在 `shared_shell.rs` 覆盖 |
| P7 | `behavior.rs`、`container/linear.rs` | `Behavior::min_size_for(tile_id)`：拖动分屏时按被缩小的具体 tile 取最小尺寸（默认回落 `min_size`） | 无 | 应用用它把发送器的下限设为内容高度；有 `shrink_shares_honours_per_tile_min_size` |

已删除：P1 `Behavior::is_container_kind_allowed`。该钩子在应用侧从未有覆盖，默认恒 `true`；删除不改变行为，旧 `docs/ARCHITECTURE.md` 的登记已过期。

## 不变量

- 本地补丁不修改 serde 结构；`workspace.json` v2 的 dock 布局无需迁移。
- P0/P2/P3/P4/P5/P7 无法用应用侧 wrapper 等价实现；P6 可用 `tab_ui` 复制实现但成本更高。
- 升级上游必须逐条重打并跑：`cargo test -p egui_tiles`、`cargo test -p tool-panels`、`cargo test -p hardware-workbench-app`、`cargo test --workspace --all-targets`。

## 升级流程

1. 取目标上游版本，先替换 `vendor/egui_tiles` 源码，不保留本地改动。
2. 按 P0 → P2 → P6 → P4 → P5 → P3 → P7 顺序重打；P3 需要产品确认。
3. 对照 `crates/app/src/shared_shell.rs` 的 `DragPreview` 用法、`crates/panels/src/manager.rs` 的布局持久化与区域恢复测试。
4. 跑上面四条测试命令；手工验证拖拽、标签切换、Esc 取消、区域隐藏/恢复。
5. 更新本文件的基线与补丁表；若上游已吸收某条补丁，删除对应行。
