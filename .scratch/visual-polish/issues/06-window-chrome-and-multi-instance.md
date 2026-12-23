# Ticket 06: 窗口外壳、双端自绘标题栏、材质与多实例视觉区分

Status: closed
Assignee: Antigravity
Blocked by: [05-motion-and-dock-previews.md](05-motion-and-dock-previews.md)

## 目标

打造跨平台统一质感窗口外壳，并让并行多实例调试一眼可辨。

## 范围

1. 抽离 `crates/app/src/app/titlebar.rs`（从 `app/render.rs` 拆分以保留充分行预算）：
   - Windows 与 Linux 统一启用自绘客户端标题栏与清晰可控的拖拽/最大化还原/关闭按钮（Linux 同时配置 `WindowDecorations::Client` 与顶部高光边框）；
   - 标题栏双击切换最大化/还原；
   - 支持窗口背景材质选择（如深色实体表面与 Windows 11 Mica/柔和透明兼容层，若平台不支持或深浅不兼容自动回退实体表面）。
2. 多实例视觉辨识：
   - 标题栏展示实例槽位彩色徽章（`#1`、`#2`...按槽位确定性着区分色）与当前连接摘要（已连接端口或待连接标签）。

## 验收

- `render.rs` 与 `titlebar.rs` 行数远低于 800；双平台编译及窗口 chrome 测试通过。

## Comments
