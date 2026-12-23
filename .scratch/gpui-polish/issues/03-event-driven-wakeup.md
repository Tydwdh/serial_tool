# 03: 事件驱动唤醒替代固定 16ms 全量轮询

Status: closed
Assignee: assistant

## 目标

- 引入轻量线程安全唤醒原语 `WakeSignal`（`parking_lot` `Mutex` + `Condvar`），零忙等、零 `unsafe`。
- 将唤醒接入：
  1. `Workbench::set_transport_repaint_waker`（串口 RX/TX/关闭立即唤醒）
  2. `DataBus` 与 `TaskManager` 唤醒回调（插件事件、日志、UI 事件、后台任务完成立即唤醒）
  3. `SshTerminalSession`（PTY/串口输出与进程退出立即唤醒 `SshTerminalPanel`）
  4. UI 侧操作（按键、鼠标、命令派发、确认/动画激活）
- 用基于最近到期截止时间的自适应等待替代固定 16ms 轮询：仅在行拼接窗口、周期发送、自动重连、动画/提示渐隐或确认倒计时期间短间隔唤醒，空闲时休眠到下次端口扫描或外部事件唤醒。

## 验收标准

- `WakeSignal` 与截止时间计算具备确定性单测。
- `cargo test --workspace --all-targets` 全部通过。

## Comments
