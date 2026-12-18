# 硬件调试工作台 (Hardware Workbench)

基于 Rust + egui 的桌面串口调试工具，面向硬件调试、串口数据观察和 Lua 插件扩展。

项目仓库：https://github.com/Tydwdh/serial_tool

## 主要功能

- **串口通信**：可自定义波特率（含 1M/2M/3M 高速档）、数据位、停止位、校验位、DTR/RTS 控制；自动重连（拔插后自动恢复，可一键取消）。
- **网络串口**：通过 WebSocket + JSON-RPC 连接 Nexus Prime 等 Klipper/Moonraker 系服务器（默认 7125 端口），把发送内容作为 gcode 命令执行、响应回传终端，体验与本地串口一致（终端/发送器/设备列表全部复用）。
- **实时终端**：文本/HEX 显示、时间戳、跨包按行拼接、搜索过滤和日志导出。
- **设备面板**：同一窗口只保持一个活动连接；连接新端口会自动关闭旧端口。需要同时监控多个端口时，启动多个应用实例即可。
- **发送器**：文本/HEX 发送、换行符配置、发送历史（搜索/单条删除/清空）、周期发送（间隔校验阻止非法启用）。
- **Lua 插件**：协议解析、数据转换、动态面板、工具栏动作和图表面板；插件市场一键安装/卸载。
- **工作区持久化**：窗口布局、串口配置、插件状态、终端/日志参数自动保存。

应用运行时从可执行文件同级的 `assets\` 目录加载只读资源；用户配置写入系统配置目录。
Ubuntu `.deb` 安装中，插件、主题和日志文件写入当前用户的
`~/.local/share/HardwareWorkbench/`，不会写入 `/usr/lib`。

## 配置

配置文件位于：`%APPDATA%\HardwareWorkbench\workspace.json`。

可配置项（部分通过设置面板暴露，也可直接编辑 JSON）：

- 串口参数（波特率/数据位/停止位/校验位）、网络串口列表（主机 + 端口）
- 等宽字体大小（10–24px）
- 终端合并阈值（0–100ms，同端口同方向间隔 ≤ 此值且不含换行符的连续包合并）
- 终端/日志保留条数（500–50000）
- 自动重连开关

配置采用原子写入（先写临时文件再 rename），崩溃时不会留下半写文件，旧文件备份为 `.backup`。

运行日志写入应用数据目录的 `logs\workbench.log`（Windows 为可执行文件所在目录，
Linux 为 `~/.local/share/HardwareWorkbench/logs/workbench.log`；目录不可写时回退到
系统配置目录或临时目录）。单文件上限 4 MiB，保留一份 `.1` 备份；级别用环境变量
`HARDWARE_WORKBENCH_LOG`（`off`/`error`/`warn`/`info`/`debug`/`trace`）调整，默认 `info`。
多实例共享同一 `workbench.log`（追加写）；轮转在并发写入时是尽力而为。

同一窗口同一时刻只保持一个活动连接；切换端口会先关闭旧连接，终端在切换时清空。多端口并行监控请启动多个实例。

## 构建

环境要求：

- Rust 1.92+
- Windows / Linux
- Windows 安装器需要 Inno Setup 6

暂不支持 macOS：仓库没有 macOS 专用代码、CI 任务和发布包。

```powershell
git clone https://github.com/Tydwdh/serial_tool.git
Set-Location serial_tool
cargo run
```

默认入口是 GPUI 组合根（`hardware-workbench-gpui`）。旧 eframe/egui 壳在兼容期保留：
`cargo build -p hardware-workbench-app` / `cargo run -p hardware-workbench-app` 仍可显式构建。
GPUI 版配置与布局保存到平台配置目录的 `HardwareWorkbench\gpui-workspace.json`（首次启动读取旧
`workspace.json` 的可迁移字段与 Dock 布局），可用 `HARDWARE_WORKBENCH_GPUI_LAYOUT` 覆盖，
不覆盖既有 `workspace.json`。

生成 Windows 便携包：

```powershell
.\package.bat
```

打包结果在 `dist\hardware-workbench-app\` 与 `dist\hardware-workbench-app.zip`。

## 发布形态

桌面端正式发布提供以下包：

- **Portable zip**：解压后直接运行，适合临时调试和免安装使用。
- **Windows installer**：安装 Inno Setup 6 后执行 `installer\build-installer.ps1`；安装器使用同一 Rust 便携输出。
- **Ubuntu `.deb`**：在 Ubuntu/Debian 环境执行 `installer/linux/build-deb.sh`，支持 Ubuntu 22.04+ x86_64。

发布包默认不预装个人脚本或测试脚本。应用会创建空的 `plugins\` 目录，用户可从插件市场安装或手动放入 `plugins\<plugin-id>\`。源码仓库中的模板插件仅用于开发参考，不作为默认启用功能。

## 项目结构

```text
crates/
  app/           egui 应用壳：eframe 生命周期、dock、对话框、主题
  application/   UI 无关的应用核心：Workbench + AppCommand/Query/Event
  core/          核心类型：Event、Payload、LogLevel
  databus/       发布/订阅事件总线（唯一 EventBus）
  platform/      平台抽象：存储、native 端点
  transport/     串口抽象层（本地 / 网络 / 虚拟串口）
  panels/        egui 面板（终端/日志/图表/发送器/设备，纯 View）
  extension/     插件发现、加载、权限控制
  lua_host/      Lua 运行时、沙箱和 API 绑定
  plugin_api/    插件契约：PluginValue / 权限 / ctx 规则
  marketplace/   插件市场索引与 SHA256 校验安装
  updater/       自动更新
  testing/       测试辅助
docs/            文档（架构/插件/发布）
plugins/         开发期插件模板与本地脚本
plugin-marketplace/ 插件市场索引、发布脚本与版本化安装包
scripts/         质量度量与发布辅助脚本（update.json 生成）
vendor/          egui_tiles 0.16.0 fork（见 PATCHES.md）
installer/       Windows 安装器与 Ubuntu .deb
```

架构与已知缺口见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 与 [docs/known-gaps.md](docs/known-gaps.md)。

## 插件开发

参见 [docs/plugins/README.md](docs/plugins/README.md)。

## 发布与变更

- [变更记录](CHANGELOG.md)
- [历史发布说明](https://github.com/Tydwdh/serial_tool/releases)
- [发布流程](docs/RELEASE.md)
- [安装器说明](docs/INSTALLER.md)

## License

[MIT](LICENSE)。第三方组件与字体许可见
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 和
[assets/FONT_LICENSES.md](assets/FONT_LICENSES.md)。
