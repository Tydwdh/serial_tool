# Ticket 04: 补全微动效、`reduce_motion` 支持与 Dock 幽灵预览

Status: closed
Assignee: Antigravity
Blocked by: [03-theme-cards-and-density.md](03-theme-cards-and-density.md)

## 目标

在不破坏 `WakeSignal` 空闲低功耗的前提下，完善微动效反馈、严格接入 GPUI `reduce_motion` 并升级 Dock 拖拽体验。

## 范围

1. `AppSettings` 新增 `reduce_motion`（默认 false，可在设置 -> 外观切换，并同步到 `cx.set_reduce_motion`）；所有 GPUI 过渡封装遵循减弱动效设置。
2. 连接中状态圆点增加柔和脉冲动画（仅在 `connecting` 时触发重绘，完成后停帧）；Terminal/Logs 搜索跳转行保留平滑淡出曲线。
3. 升级 `crates/app/src/dock/view.rs` 标签拖拽放置覆盖层为定向幽灵区域预览，优化活动标签指示条与分栏手柄悬停反馈。

## 验收

- 动效 helper 与 Dock 布局逻辑测试全绿，空闲态不会恢复 16ms 忙轮询。

## Comments
