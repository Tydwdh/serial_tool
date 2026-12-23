# Ticket 03: 深化主题令牌、可视化主题色卡与外观定制

Status: closed
Assignee: Antigravity
Blocked by: [02-ui-controls-and-scrollbars.md](02-ui-controls-and-scrollbars.md)

## 目标

提升深浅色主题表面层次区分度，补充 UI 字号缩放与排版密度设置，并用缩略预览卡重做设置页主题选择器。

## 范围

1. `crates/ui/src/theme.rs`:
   - 补充明暗自适应语义令牌（表面高光边线、浮层投影强度、表头底纹、滚动条槽与滑块色、分段条背景等），改善浅色主题（如 `catppuccin-latte`）及深色主题卡片分离度；
   - 支持界面字号与密度参数计算；
   - 提供 `ThemePreview` 元数据供渲染微型配色预览图。
2. `crates/app`:
   - `AppSettings` 新增 `#[serde(default)]` 的 `ui_font_size` 与 `ui_density`（`Compact`/`Comfortable`），保持向后兼容；
   - 设置 -> 外观改为微型画布色卡网格 + `Slider`/`SegmentedControl` 控制界面字号、等宽字号与密度。

## 验收

- 配置序列化/迁移测试覆盖新字段，内置/默认主题与浅色主题预览数据单测通过。

## Comments
