# Hardware Workbench

Rust + GPUI 的串口调试工作台。本文件只定义项目内特有、容易混淆的词；实现细节见 `docs/ARCHITECTURE.md`。

## 运行形态

**Native / 桌面版**:
Windows/Linux 上由 `crates/app` 的 GPUI 组合根（`WorkbenchApp`）+ `Workbench` 组成的唯一运行形态。
_Avoid_: 本地版、客户端

**Web 版 / 在线模式**:
通过 wasm32 + Trunk 构建、由 GitHub Pages 提供的浏览器运行形态；v1.3.2 是最后一个包含它的版本。
_Avoid_: 网页端、浏览器版（除非明确指同一物）

**组合根 (Composition root)**:
把平台实现、应用核心与 UI 壳装配成一个可运行程序的入口；本仓曾有两个（native / web），现在只有 native。
_Avoid_: 入口、main

## 应用层

**Workbench**:
native 的应用核心与组合根，拥有 transport/plugins，并实现命令执行所需的副作用。
_Avoid_: 应用、后端

**面板 (Panel)**:
`crates/app/src/dock/` 中由 `PanelKind` 标识的 Dock 窗格视图（内置接收/日志/设备/SSH/发送器面板），界面原语来自 `tool-ui`；不直接依赖底层传输实现（动态插件面板已按 ADR-0006 移除）。
_Avoid_: 控件、组件

**能力门控 (Capability gate)**:
按运行形态声明某项能力是否可用的开关；web 删除后 native 全部可用，门控已移除。
_Avoid_: 权限（插件权限是另一概念）

**命令 (AppCommand) / 任务 (Task)**:
UI 动作先变成 `AppCommand`，由唯一 `execute` 决策，异步工作交给 `TaskManager`，结果经 `AppEvent` 回到 `Workbench`。
_Avoid_: 请求、作业

## 界面

**接收区**:
主窗口中持续显示串口收发数据的面板。
_Avoid_: 终端、接收窗口

**发送器**:
主窗口底部用于编辑并发送串口数据的面板。
_Avoid_: 发送区、发送面板

**监视模式**:
默认界面形态：接收区常驻主区，低频面板不占默认布局。
_Avoid_: 简单模式、串口模式

**单端口窗口**:
一个应用窗口同一时间只保持一个串口或网络端口连接；打开另一个端口会断开当前连接。
_Avoid_: 多端口、串口标签页

**多实例**:
通过启动多个应用进程同时监视多个端口；窗口本身不并列多个端口。各进程通过 `crates/app/src/config/instances.rs` 占用 `gpui-workspace.instance.<slot>.json`（`.lock` 文件锁）隔离连接、布局与发送状态，并在写回共享偏好 `gpui-workspace.json` 时做字段级合并。
_Avoid_: 多开标签、多端口窗口

## 传输与数据

**网络串口 (Network serial)**:
通过 WebSocket + JSON-RPC 连接 Moonraker/Klipper 的端口形态；native 与 web 曾各自实现，native 实现保留。
_Avoid_: Web 串口（Web Serial 是浏览器 API，不是这个）

**Web Serial**:
浏览器提供的串口 API，只属于已删除的 Web 版；不要与网络串口混淆。
_Avoid_: 串口（太泛）

**虚拟串口 (Virtual serial)**:
内存中的端口实现，供插件场景测试与 CI 使用。
_Avoid_: 模拟串口、假串口

**DataBus**:
全仓唯一的事件总线；发布者发布 `Arc<Event>`，订阅模式决定背压策略。
_Avoid_: 消息队列、事件系统

**View / DTO**:
`tool-application` 暴露给 UI 组合根（`hardware-workbench-app`）的只读快照（如 `TransportView`、`PortView`）；跨界数据只走这些类型。
_Avoid_: 模型、状态

## 插件

**插件 (Plugin)**:
放在 `<数据目录>/plugins/<id>/` 下、由 `plugin.json` 声明的 Lua 扩展；运行在 native `lua_host`（mlua）中。
_Avoid_: 扩展、脚本

**插件市场 (Marketplace)**:
`plugin-marketplace/registry.json` 及其指向的版本化 zip；安装时校验 SHA256。
_Avoid_: 商店、仓库

**随仓插件 (Bundled plugin)**:
`plugins/gcode-sender/` 下的官方内置参考插件，同时由插件市场分发；历史示例与模板插件（`demo.*`、`template.*`、`serial-shell`）已按 ADR-0006 移除。
_Avoid_: 示例、模板插件

## 质量评审

**结构 (Structure)**:
crate/模块边界、依赖方向、职责内聚与单一真相源的总和；回答“改动会不会跨层扩散”。
_Avoid_: 架构分、分层感觉

**局部可读性 (Local readability)**:
在不读全仓的前提下理解一个文件/函数的能力；由文件与函数规模、命名、控制流、注释和测试邻近度决定。
_Avoid_: 代码风格、格式

**整体质量 (Overall quality)**:
结构、局部可读性与交付证据（测试、文档、兼容、性能、发布、安全）共同支撑的可维护性结论。
_Avoid_: 平均分、综合感觉

**10/10**:
三轴各 10 条二元门禁全部通过；总分取最弱轴，不允许用平均分抵消短板。
_Avoid_: 满分、差不多

**评分卡 (Scorecard)**:
`docs/quality-scorecard.md` 中可重复执行的 3×10 条门禁、证据与例外登记。
_Avoid_: 检查清单（本项目的评分卡有计分与例外规则）

**生产代码 (Production code)**:
`crates/*/src/**/*.rs` 中 `#[cfg(test)]` 模块之前的代码；不含 `tests/`、`vendor/` 与生成文件。
_Avoid_: 业务代码（范围过窄）

**热点文件 (Hotspot file)**:
生产行 >800 的文件，或同时承担两个以上可命名职责的文件。
_Avoid_: 大文件（不含职责判断）
