# 决定 egui_tiles 的最终归属

Labels: wayfinder:grilling
Status: closed
Type: wayfinder:grilling
Assignee: -
Blocked by: [确定目标 workspace 架构](04-choose-target-architecture.md), [研究 egui_tiles 上游与本地补丁](07-research-egui-tiles.md)
Blocks: [规划文档、ADR 与 AOCI 重建](09-plan-docs-adr-aoci.md), [定义大爆炸执行切片与 go/no-go](10-define-execution-slices.md)
Created: 2026-11-28

## Question

基于[研究 egui_tiles 上游与本地补丁](07-research-egui-tiles.md)的事实，决定 dock 布局库的最终形态：

- 继续维护 `vendor/egui_tiles` fork；
- 回到上游并放弃/绕过本地补丁；
- 把补丁抽成独立 crate 或包装层；
- 替换为其它 dock 方案。

同时决定：补丁登记方式、升级流程、测试范围、是否允许在重写中改变 dock 交互。

## Acceptance

- vendor 策略明确，且不再有未登记的本地补丁。
- 升级/替换的测试与回滚路径明确。
- 与 04 的目标 crate 拓扑一致。

## Comments

-

## Resolution

关闭于 2026-11-28。决定继续保留 `vendor/egui_tiles` fork，基线固定在 0.16.0。

- 删除 P1 `Behavior::is_container_kind_allowed`：应用侧没有覆盖，默认恒真；删除不改变行为。
- 保留 P0（`DragPreview`）、P2（12pt 垂直边缘带）、P3（拖拽不切 active）、P4（拖拽结束清理预览）、P5（16pt 投放距离上限）、P6（active tab 下划线）。
- 完整补丁登记写入 `vendor/egui_tiles/PATCHES.md`，`docs/ARCHITECTURE.md` §12 同步修正；不再依赖遗漏 P0/P6 的旧说明。
- 不升级到上游 0.18：需要 egui 0.37、MSRV 1.95，并吸收 1,314+/176− 上游变化；P0/P2/P3/P4/P5 无法用应用侧 wrapper 等价替代，升级收益不足。
- 不替换 dock 库、不抽独立 crate：当前 fork 已是局部补丁，移动位置不降低维护成本。
- 后续执行需补齐 P0/P3/P4/P6 的回归测试；P2/P5 已有 vendor 单测。
