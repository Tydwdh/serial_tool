# 硬件调试工作台 (Hardware Workbench)

基于 Rust + GPUI 的桌面串口调试工具，面向硬件调试、串口数据观察和 Lua 插件扩展。

项目仓库：https://github.com/Tydwdh/serial_tool

## 主要功能

- **串口通信**：自定义波特率（含 1M/2M/3M 高速档）、数据位、停止位、校验位、DTR/RTS 控制；自动重连（拔插后自动恢复，可一键取消）。
- **网络串口**：通过 WebSocket + JSON-RPC 连接 Nexus Prime 等 Klipper/Moonraker 系服务器（默认 7125 端口），TX 映射到 `printer.gcode.script`，RX 取 `notify_gcode_response`。
- **内嵌 SSH / 串口终端面板**：通过端口选择菜单的「新建 SSH / 串口连接」打开并聚焦 Dock 中的 SSH 面板，可与接收/日志/设备/发送一样拆分、合并、拖拽排序、隐藏与随布局持久化；保存多个连接配置（网络 SSH：名称、主机、端口、用户名、登录密码/私钥/Agent、远程命令；串口控制台：名称、串口端口、波特率），侧栏双击已保存配置可直接连接，密码默认以掩码显示并可在表单内切换显示/隐藏，保存在本机工作区配置中；密码留空时仍可连接，OpenSSH 会在内嵌终端中交互提示输入密码或密钥口令；串口控制台模式使用同一 VT100 终端打开 COM/Linux 串口设备，固定 8N1、无流控，连接后由设备输出登录提示并在终端内手动输入用户名与密码（不要求在配置中保存凭据），支持 `COM10 @ 3000000` 等高速控制台。顶栏端口菜单统一列出 SSH 配置与串口/网络端口，连接/断开、跟随/复制/清空、底部状态栏 RX/TX 与终端行列数共用同一套连接 UI；SSH 面板本身不再有第二套顶栏/底栏。本地真实 PTY 启动系统 OpenSSH（按面板实际尺寸透传远程 `window-change`），输出由 `vt100` 终端仿真引擎处理（光标定位、备用屏、ANSI 16/256/真彩色、宽字符、滚动回退、应用光标键），按等宽字符网格渲染；支持直接键入、鼠标拖选高亮、`Ctrl+Shift+C` 复制、右键复制/粘贴、`Ctrl+Shift+V` 粘贴、`Ctrl+Shift+X` 断开、跟随末尾/滚轮回看与清空。
- **SSH 终端进阶交互**：双击按空白分词（支持中文宽字符列对齐）、三击整行、`Shift+PageUp/PageDown` 历史翻页与「回到底部 · 历史 -N 行」入口；`Ctrl+Shift+F` 或顶栏「搜索」对完整滚动历史进行搜索与高亮跳转（支持 `re:` 正则、`Aa` 大小写开关、`Ctrl+Z` 撤销和 `↑`/`↓` 切换搜索历史，`Enter` 或命中按钮切换匹配）；顶栏「导出」或 `Ctrl+Shift+S` 可将完整滚动历史保存为 TXT；连接中可取消；字号跟随全局等宽字体设置并实时重排 PTY。
- **实时终端**：文本/HEX/原始显示、接收区与日志/历史列表统一的渐细悬停滚动条（带搜索命中位置刻度标）、HEX 视图 8 字节微距分组与 HEX 字节 ↔ 右列 UTF-8/ASCII 字符双向悬停联动高亮（不改变选中复制与导出文本格式）、自适应换行、时间戳、跨包按行拼接；时间、端口、方向徽标与正文使用同一等宽字号并随全局字号缩放；搜索过滤仅匹配内容与 HEX 内容（不含时间/端口；含 `re:` 正则与 `Aa` 大小写），搜索框支持 `Ctrl+Z`/重做撤销编辑、`↑`/`↓` 召回历史搜索词（不滚动接收区），`Enter` 将当前查询记入历史；双击跳转选中目标行并滚动居中；「清空」仅清空数据，不移除搜索词与筛选条件；行选择/字符选择复制、右键菜单与 TXT/CSV/JSON 导出；`Ctrl+F` 聚焦搜索框，`Esc` 先关闭右键菜单、再清空查询、再次退出搜索焦点；无选区按 `Ctrl+C` 会提示先选择行或文本。
- **系统日志**：级别/来源筛选、搜索（含正则与大小写）、`Ctrl+Z` 编辑撤销、`↑`/`↓` 历史搜索词切换、双击跳转选中行并居中、字符级选择、拖选文本后右键可复制所选文本并保留选区、整行/全部复制与导出；「清空」保留搜索词与来源筛选；`Ctrl+F` 聚焦搜索框，`Esc` 逐级关闭菜单、清空查询与退出搜索焦点；终端与日志满额截断、订阅丢包均通过通知队列提示。
- **设备面板**：串口参数、端口别名与分组、网络串口表单、连接状态脉冲与自动重连；同一窗口同一时刻保持一个活动连接。
- **发送器**：可停靠的 Dock 面板，支持标签合并、边缘拆分、移动与关闭；文本/HEX 发送、严格模式、Enter 换行、Ctrl+Enter 发送、换行符配置、周期发送、可搜索/删除/清空的发送历史（`Ctrl+F` 打开并聚焦搜索，`Enter` 填入首条匹配，`Esc` 关闭并恢复发送框焦点）；输入区高度随所在窗格调整，超出后内部滚动；底部状态栏集成 RX/TX 实时字节速率（B/s）与收发活动指示灯，空闲后自动归零休眠。
- **多窗格 Dock**：接收、日志、设备、SSH、发送器面板的标签合并、四向定向幽灵半区预览拆分、比例调整与布局持久化；同一标题栏内拖动标签可重排顺序（拖到标题栏空白处追加到末尾）；顶栏「布局」菜单可显隐面板或恢复默认布局。
- **文本编辑**：所有输入框统一支持中文 IME、选区、剪贴板、Ctrl+Z 撤销、Ctrl+Y / Ctrl+Shift+Z 重做（连续输入与退格按组撤销）、右键编辑菜单（撤销/重做/剪切/复制/粘贴/全选，`Esc` 关闭菜单且不丢焦点）、双击选词与三击选行；密码等掩码输入的无障碍值与剪贴板不暴露明文；拖选移出窗口后仍会延伸并正确结束。
- **通知与状态**：状态栏多来源通知队列、错误提示卡、右键/快捷键反馈与自动过期。
- **Lua 插件**：面向命令与工具栏/顶栏/底栏插槽扩展（官方内置与市场分发插件 `gcode-sender`），支持设置页配置与用户文件选择授权；插件市场支持已安装版本检测、更新/重装与进度条，更新时保留并自动恢复启用状态；已安装列表支持排序、元数据与设置快捷跳转。
- **外观与窗口外壳**：默认深色与浅色主题色卡预览网格（含自定义 JSON 主题），内置分段控件/滑块/步进器/开关与界面字号（11–16px）、排版密度（宽松/紧凑）、`reduce_motion` 减弱动态效果与窗口背景材质（实体表面 / Windows 深色云母透光，不支持平台与浅色主题自动回退实体表面）；Windows 与 Linux 统一启用自绘 CSD 标题栏，支持双击最大化/还原、#1/#2 多实例彩色槽位徽章及标题栏活动连接摘要；`Ctrl + 鼠标滚轮` 可在窗口任意位置调整等宽字体大小（10–24px），触控板精确滚动会累积到整步后再调整；设置/插件浮层、菜单、发送历史、Toast 与 Tooltip 使用平滑入场动效并遵循「减弱动态效果」设置。
- **更新**：每天自动检查一次（可在设置 → 关于关闭），显式状态机管理可用/下载中/失败/已就绪/安装中；下载支持进度条、取消、重试与 pinned SHA-256 校验，更新卡片展示版本、更新日志与发布页链接，下载完成后可一键重启安装；顶栏显示更新状态入口。
- **工作区持久化**：Dock 布局（含发送器与 SSH 面板停靠位置及拆分比例）、串口/网络与 SSH 连接配置、自动检查更新偏好、主题、插件状态与终端参数自动保存。

应用运行时从可执行文件同级的 `assets/` 目录加载字体与图标；内置主题编译进二进制。Windows 的插件、主题与日志位于程序目录（便携包可整体搬移）；Linux 写入当前用户的
`~/.local/share/HardwareWorkbench/`，不会写入 `/usr/lib`。

## 配置

主配置（Dock 布局、主题、串口配置、发送历史）位于：

- Windows：`%APPDATA%\HardwareWorkbench\gpui-workspace.json`
- Linux：`~/.config/HardwareWorkbench/gpui-workspace.json`

可用 `HARDWARE_WORKBENCH_GPUI_LAYOUT` 覆盖路径。首次启动且该文件不存在时，会从旧版
`workspace.json` 迁移可识别字段和 Dock 布局，不覆盖旧文件。

可配置项（部分通过设置面板暴露，也可直接编辑 JSON）：

- 串口参数（波特率/数据位/停止位/校验位）、网络串口列表（主机 + 端口）、SSH 终端连接列表（名称、主机、端口、用户名、私钥、远程命令、掩码登录密码；密码保存于本机工作区 JSON，Debug 输出脱敏）、端口别名
- 等宽字体大小（10–24px）、界面字号（11–16px）、排版密度（宽松/紧凑）、减弱动态效果与窗口背景材质（`Solid`/`Mica`）
- 终端合并阈值（0–100ms）与终端/日志保留条数
- 自动重连开关、网络代理、主题路径
- Dock 树（标签、拆分方向与比例，发送器作为可停靠面板参与）；旧版 `sender_visible` / `main_ratio` 字段自动迁移

配置采用原子写入（先写临时文件再 rename），旧文件备份为 `.backup`；解析失败时隔离为
`.corrupt-*.backup`，未来 schema 版本只读不覆盖。

运行日志写入 `<数据目录>/logs/workbench.log`（Windows 为可执行文件所在目录，Linux 为
`~/.local/share/HardwareWorkbench/logs/workbench.log`；目录不可写时回退到系统配置目录或临时目录）。
单文件上限 4 MiB，保留一份 `.1` 备份；级别用 `HARDWARE_WORKBENCH_LOG`
（`off`/`error`/`warn`/`info`/`debug`/`trace`）调整，默认 `info`。多实例共享同一日志文件。

同一窗口同一时刻只保持一个活动连接；通过端口菜单切换端口、新建或选择 SSH/串口控制台配置时会先关闭旧连接，终端在切换时清空；仅打开或聚焦 SSH Dock 面板不会断开已连接的串口或网络串口。多端口并行监控请启动多个实例。

## 构建

环境要求：

- Rust 1.100+
- Windows / Linux（macOS 不受支持）
- Windows 安装器需要 Inno Setup 6
- Linux 需要 fontconfig / freetype / Wayland / X11 / xkbcommon / Vulkan 开发包（见 `.github/workflows/ci.yml`）

```powershell
git clone https://github.com/Tydwdh/serial_tool.git
Set-Location serial_tool
cargo run
```

唯一桌面入口是 GPUI 组合根（`hardware-workbench-app`，源码在 `crates/app`）。旧的 eframe/egui 壳、
`tool-panels` 与 `vendor/egui_tiles` 已移除；设计系统在 `crates/ui`。

生成 Windows 便携包：

```powershell
.\package.bat
```

打包结果在 `dist\hardware-workbench-app\` 与 `dist\hardware-workbench-app.zip`。

## 发布形态

桌面端正式发布提供以下包：

- **Portable zip**：解压后直接运行，适合临时调试和免安装使用。
- **Windows installer**：安装 Inno Setup 6 后执行 `installer\build-installer.ps1`；安装器使用同一便携输出。
- **Ubuntu `.deb`**：在 Ubuntu/Debian 环境执行 `installer/linux/build-deb.sh`，支持 Ubuntu 22.04+ x86_64。

发布包默认不预装个人脚本或测试脚本。应用会创建空的插件目录，用户可从插件市场安装或手动放入
`plugins/<plugin-id>/`。源码仓库随仓维护 `plugins/gcode-sender` 参考插件。

## 项目结构

```text
crates/
  app/           GPUI 组合根：顶栏、Dock、各面板、发送器、设置/插件浮层、配置与更新
  ui/            自研设计系统：Apple 风格令牌、SVG 图标、基础组件、IME 文本输入
  application/   UI 无关的应用核心：Workbench + AppCommand/Query/Event
  core/          核心类型：Event、Payload、LogLevel
  databus/       发布/订阅事件总线（唯一 EventBus）
  platform/      平台抽象：存储、native 端点
  transport/     串口抽象层（本地 / 网络 / SSH / 虚拟串口）
  extension/     插件发现、加载、权限控制
  lua_host/      Lua 运行时、沙箱和 API 绑定
  plugin_api/    插件契约：PluginValue / 权限 / ctx 规则
  marketplace/   插件市场索引与 SHA256 校验安装
  updater/       自动更新
  testing/       测试辅助
docs/            文档（架构/插件/发布）
plugins/         官方内置插件源码（gcode-sender）与 Lua stub / Schema
plugin-marketplace/ 插件市场索引、发布脚本与版本化安装包
scripts/         质量度量与发布辅助脚本（update.json 生成）
installer/       Windows 安装器与 Ubuntu .deb
assets/          随包字体、字体许可证、图标与主题 JSON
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
