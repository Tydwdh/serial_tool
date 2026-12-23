# Ticket 05: HEX 分组联动接收视图与底栏实时状态/吞吐指标

Status: closed
Assignee: Antigravity
Blocked by: [04-motion-and-dock-previews.md](04-motion-and-dock-previews.md)

## 目标

增强二进制协议排障可读性与底栏实时通信感知。

## 范围

1. `crates/app/src/terminal/`:
   - 在 HEX 视图模式下为行渲染引入清晰的字节分组（每 8 字节加大微距/分隔提示）并建立 HEX 字节索引与 UTF-8/ASCII 字符映射；
   - 悬停某 HEX 字节或右列字符时双向高亮对应段落（不影响导出与选中复制纯文本格式）。
2. `crates/app/src/runtime/` & `crates/app/src/sender/mod.rs`:
   - 增加轻量级 RX/TX 滑动吞吐统计（B/s）与最近活动时间戳；仅在有近期收发时更新显示与轻亮活动灯，完全空闲时休眠；
   - 在底部状态栏展示实时速率与 TX/RX 活动灯。

## 验收

- HEX 分组/字符映射逻辑与吞吐率滑窗计算均有确定性单测覆盖；导出文本与复制行为不退化。

## Comments
