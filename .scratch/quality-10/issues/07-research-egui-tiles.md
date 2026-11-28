# 研究 egui_tiles 上游与本地补丁

Labels: wayfinder:research
Status: closed
Type: wayfinder:research
Assignee: research
Blocked by: -
Blocks: [决定 egui_tiles 的最终归属](08-decide-egui-tiles.md)
Created: 2026-11-28

## Question

对照 crates.io `egui_tiles 0.16.0` 与 `vendor/egui_tiles`，建立事实报告：

- 逐条列出本地补丁：`Behavior::is_container_kind_allowed`、`DROP_ZONE_THICKNESS`、拖拽不切换标签、拖拽结束清理预览、`MAX_DROP_DISTANCE` 等。
- 每个补丁在上游是否已存在、能否上游化、能否用配置/包装层替代。
- 继续 fork、回到上游、抽独立 crate、替换 dock 库四种路径的维护成本与行为风险。
- 对 dock 布局持久化、拖拽、标签页、测试的影响。
- 升级上游时需要重打的补丁清单与验证命令。

输出到 `.scratch/quality-10/research/egui-tiles.md`。只陈述事实与选项，不做最终决策；未授权远程写，不建分支、不 push。

## Acceptance

- 每个本地补丁都有 upstream/keep/rewrite 的事实判断。
- 08 能基于报告直接做决策，不需要重新比对源码。
- 报告包含可复现的 diff 或提交引用。

## Comments

-

## Resolution

报告完成：[egui-tiles.md](../research/egui-tiles.md)。

事实摘要：

- 相对 crates.io `0.16.0`，`vendor/egui_tiles` 有 P0-P6 七组生产补丁、5 个本地测试和一组打包裁剪；总差异 338+/43-，跨 6 个源码文件。
- 首次导入 `cd3196c` 的 vendor 快照本身已含 `DragPreview`（P0）；`docs/ARCHITECTURE.md:185-198` 的补丁清单漏了 P0 与 `2688df3` 的下划线补丁。
- P0-P6 在 0.16.0、0.17.0、0.18.0、main 均不存在；上游 0.18 仍保留被 P3 删除的“拖拽悬停切标签”和 P2 替换的半块垂直投放区。
- P1 `is_container_kind_allowed` 当前在应用侧没有覆盖，是默认恒真的死钩子；删除不改变行为。
- P0/P2/P3/P4/P5 无法用应用侧 wrapper 等价实现；P6 可用应用侧覆盖 `tab_ui` 复制实现但代价更高。其余选择是继续 fork/独立 crate、上游化或换 dock 库。
- 本地补丁不改 serde 结构，`workspace.json` v2 无需因这些补丁迁移；升级到上游 0.18 还叠加 egui 0.35→0.37、MSRV 1.92→1.95 与 1,314+/176- 上游源码变化。
- 报告含逐提交 diff 引用、上游标签/包哈希、四种路径的成本项、重打顺序与验证命令、人工回归清单，以及未验证/未知边界。
