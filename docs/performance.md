# 性能诊断与基线

当前 GPUI 版本**没有**内置的运行时性能日志或常驻统计条；性能采集通过临时探针或发布包冒烟完成，探针不留在产品代码中。

## 渲染模型

- 主循环采用事件驱动唤醒（`crates/app/src/runtime/wake.rs` 的 `WakeSignal`）：`DataBus::set_wake_hook`、`Workbench::set_wake_hook` 与 `SshTerminalSession::spawn_with_wake` 注入唤醒回调，无到期任务时阻塞等待唤醒而非固定 16ms 忙轮询；当存在防抖确认、重连退避、周期发送、串口拆行窗口或后台下载/刷新轮询时，按最早截止时间自适应缩短等待；
- UI 仅在状态变化并触发 `cx.notify()` 时重绘，空闲时不连续渲染；
- 接收区、日志区使用虚拟列表，只渲染可见行；
- 状态栏实时 RX/TX 吞吐统计（`ThroughputTracker`）与连接中状态脉冲仅在活跃或传输窗（≤2s）内按截止时间重绘，空闲或 `reduce_motion` 启用时完全休眠；
- 面板切换、浮层/菜单/Toast/Tooltip 使用 90–190ms 的 GPUI 入场动画，结束后停止渲染；
- 动画遵循应用 `reduce_motion` 设置（开启后跳过连接脉冲、入场动画，并将跳转高亮从 16ms 渐隐降为单次到期清除）。

## 固定压力用例

```text
cargo test -p tool-databus --release pressure_3mbps_rx_publish_and_drain -- --ignored --nocapture
```

| 用例 | 位置 | 覆盖内容 |
| --- | --- | --- |
| `pressure_3mbps_rx_publish_and_drain` | `crates/databus/src/lib.rs` | 向 `transport.serial.rx` 发布 1,000 条 375 字节事件，断言无损订阅收满并全部 drain |

该用例断言无损事件传递，不把耗时当作跨机器门槛。CI 只运行 `cargo test -p tool-databus -- --ignored`。

## 历史基线（2026-12-21 v4.0.0，事件驱动唤醒改造前）

环境：Windows x64，`cargo build --release`，独立工作区，临时探针采集（当时主循环为固定 16ms 轮询，早于 `WakeSignal` 事件驱动改造）：

| 场景 | 结果 |
| --- | --- |
| 空闲（预热后 10s） | 约 2.5% 单核 CPU；Working Set 96 MB；Private 115 MB |
| 持续串口行流（每 16ms 注入 8 行，约 500 行/s，持续重绘） | 60 fps；约 20.5% 单核 CPU；Working Set 104–107 MB；Private 119–122 MB |
| Debug 构建空闲 | 约 2.3% 单核 CPU；Working Set 141 MB；Private 109 MB |

说明：

- 以上是单机观测值，只用于回归对照，不是跨机器硬门槛；
- 串口压力场景使用合成行注入，帧率受当前 60Hz 显示刷新限制；
- Debug 构建用于日常开发，不作为发布性能依据；
- 100% 精确的硬件时序不适用桌面 GUI（非实时操作系统）；串口周期发送当前保持绝对时间网格，正常调度下误差在 1ms 量级。

## 历史基线

- 2026-12-05 及更早的 egui `tool-panels` / 50k 行 Fenwick 索引数据随前端迁移失效，已移除。
- DataBus 3Mbps 风格压力用例的 GPUI 迁移前耗时为 1.06–1.08ms / 1000 事件，仅作历史参考。
