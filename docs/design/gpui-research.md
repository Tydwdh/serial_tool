# GPUI 调研：成熟度、生态、迁移映射与建议

> 调研日期：2026-12-17。范围：`zed-industries/gpui`、`gpui.rs`、`crates.io`、`longbridge/gpui-kit`（原 `gpui-component`）、`awesome-gpui` 及实际基于 GPUI 的项目。
> 证据约定：版本号与发布日期来自 `crates.io` API/版本页；API 行为来自 `gpui.rs` 官方文档、`docs.rs` 0.3.0 rustdoc 与仓库源码；项目实践来自其仓库 README / `Cargo.toml` / 作者博客。凡未直接验证的结论标注 **⚠️ 未验证** 或 **【推断】**。

---

## 0. 结论摘要（TL;DR）

- **GPUI 本身已具备独立发布与完整文档**：`gpui` 0.3.0 于 2026-12-09 发布，平台后端拆分为 `gpui_platform`（同日发布）；Apache-2.0；支持 macOS / Windows / Linux / FreeBSD / Web（iOS 实验性）。来源：[crates.io gpui versions](https://crates.io/crates/gpui/versions)、[gpui README](https://github.com/zed-industries/gpui)、[Versioning 文档](https://gpui.rs/docs/reference/versioning/)。
- **生态的核心底座 `gpui-kit` 刚在 2026-12-14 发布 1.0.0**：由 longbridge 的 `gpui-component` 演进而来，包含 dock、DataTable、VirtualList、Input/Editor、Dialog、Theme/Icons、Chart/Plot 等 75+ 组件；Apache-2.0；已在商用桌面应用 Longbridge Pro 中使用。来源：[gpui-kit README](https://github.com/longbridge/gpui-kit)、[crates.io gpui-kit](https://crates.io/crates/gpui-kit)、[Dock 文档](https://gpui-kit.com/component/dock)。
- **已有与串口/终端高度相近的生产项目**：Baudrun（串口终端，GPUI Kit + `alacritty_terminal`）、OxideTerm（SSH/串口/多面板）、Paneflow（终端复用器，dock/文件树/编辑器）、Athas（Tauri 重写为 GPUI，有公开启动/内存/安装包对比）。这些项目证明 GPUI 能承载高刷新终端、虚拟化列表、多窗口和 dock 布局；但也暴露了文本编辑长尾、无障碍、Linux Vulkan、API 变动等成本。来源见 [§3](#3-参考项目与经验教训)。
- **不建议现在就全量切换主界面**。核心业务层（`core/databus/transport/application/plugin_api/lua_host`）与 UI 解耦，是迁移的有利条件；但 `tool-panels` 与 `crates/app` 是完整的 egui 立即模式代码（含 vendored `egui_tiles` 补丁），迁移等于**重写整个表现层**，且要承接 0.3.0 / gpui-kit 1.0.0 刚发布期的不稳定性。
- **建议（2026-12-18 修订：视觉优先）**：不做全量迁移；先做限时、独立的垂直切片原型，**采用裸 `gpui = "=0.3.0"` + `gpui_platform = "=0.3.0"` + 自研设计系统/组件层**，不套用 gpui-kit 默认皮肤（仅可选择性借用其无样式行为层或参考其实现）。原型需验证前端级视觉质量（设计令牌、排版、动效、SVG 图标、自绘控件）与 Windows/Linux 构建与打包、中文输入法/字体、dock 功能对齐、大日志列表与曲线性能、测试与无障碍后，再决定是否立项迁移。详见 [§6.0](#60-方案修订2026-12-18视觉优先采用裸-gpui--自研设计系统)。
- **RustDesk 未发现使用 GPUI 的一手证据**（见 [§3.3](#33-未证实或排除的项目)），不计入参考项目。

### 0.1 视觉原型落地（2026-12-18）

- 位置：`spikes/gpui-showcase/`（独立 workspace，不修改主工程依赖与 lockfile），精确锁定 `gpui = "=0.3.0"`、`gpui_platform = "=0.3.0"`。
- 布局对齐原工作台（`docs/design/ui-review-v2.html`）：顶栏（品牌 / 连接胶囊 / 断开 / 重连 / 更多）→ Dock（接收、日志 + 底部发送器）→ 右侧「设备与连接」抽屉 → 状态栏。
- 自研设计系统：`src/theme.rs` 语义令牌、`src/icons.rs` 内联 SVG 图标、`src/components.rs` 自绘控件（chip、tab、checkbox、输入框、按钮），无 gpui-kit 皮肤依赖。
- Dock 多窗格骨架（`src/layout.rs`、`src/dock.rs`）：主区域/发送器竖向拖拽分割（比例 0.35..0.82，对齐原默认 0.72）、发送器折叠/展开、激活标签与设备抽屉持久化到 JSON（`%APPDATA%/HardwareWorkbench/gpui-showcase-layout.json`；可用 `GPUI_SHOWCASE_LAYOUT` 覆盖）；多窗格树支持标签拖拽（拖到另一窗格中心合并、拖到左/右/上/下边缘二分拆分）、空窗格自动折叠、拆分条拖拽（比例 0.15..0.85）、面板全局唯一与越界清洗；「重置布局」恢复默认；重启后恢复水平/垂直拆分及比例。
- 性能切片（`src/perf.rs`）：10 万行环形日志种子 + 后台生产线程（2k/10k/40k 行/s 三档，10ms 批次，有界通道满则整批丢弃并计入 `dropped`）；`uniform_list` 只渲染可见行；140 采样 `canvas` 波形 60Hz 自绘（实测 paused 后速率回落 0）；支持跟随尾部/暂停继续/清空。实测 40k 档显示约 40.4k 行/s、丢弃 0、环形缓冲约 10.2 MB。
- 已实测交互：接收/日志/性能标签、RX/TX/全部过滤、HEX/原始切换、暂停跟随、周期发送/DTR/RTS、抽屉开关、连接/断开、设备参数与端口列表、发送器分割条拖拽、发送器折叠、标签拖拽合并与水平/垂直拆分、拆分条拖拽、重启恢复布局、性能面板速率切换/暂停/清空/滚动。
- 单元测试：17 个纯逻辑用例（Dock 树操作与清洗、布局几何/持久化、环形缓冲/速率计量/生产线程行为）。
- 视觉基线截图：`spikes/gpui-showcase/showcase.png`（1320×850）。
- 运行：`cd spikes/gpui-showcase && cargo run`（Windows；需要 MSVC + Windows SDK）；测试：`cargo test`。

### 0.2 真实 GPUI 组合根落地（2026-12-18）

- 主工作区 crate：`crates/ui`（`tool-ui`，设计系统/图标/组件）与 `crates/app`（`hardware-workbench-app`，GPUI 组合根）；默认且唯一交付入口已切换到 GPUI，旧 egui/eframe crate 已删除。
- 真实集成：`Workbench::new(DataBus)` + 旧 `workspace.json` 读取 → `RefreshPorts` / `Connect` / `Disconnect` / `SendText` / `SendHex` / `SetDtr` / `SetRts`；订阅 `transport.serial.default.rx|tx` 与 `log.system`，`tick` 轮询任务与事件；退出 `shutdown_serial`。
- 面板：接收（RX/TX/全部、HEX、跟随、清空、虚拟列表）、日志（级别过滤/跟随/清空，读取真实系统日志）、设备（真实端口、当前连接、波特率编辑、数据位/停止位/校验循环、DTR/RTS、自动重连开关）、发送器（文本/HEX、CRLF、Enter/按钮发送）。
- Dock 与持久化：同原型多窗格行为（拖拽合并/水平/垂直拆分、拆分条拖拽、折叠、重置布局），独立保存 `HardwareWorkbench/gpui-workspace.json`，重启恢复；不覆盖 egui `workspace.json`。
- 实机验证：虚拟串口对 COM2↔COM3，将波特率编辑为 115200 后连接 COM2；COM3 发送 `HELLO-REAL-RX` 显示在接收区；GPUI 输入 `ping` 回车后 COM3 收到 `ping\r\n`；连接/断开状态提示与计数正确；日志页显示 `已打开 COM2 @ 115200` / `已关闭 COM2 @ 115200`；拖拽日志到右侧生成水平双窗格并重启恢复。
- 验证命令：`cargo test -p hardware-workbench-gpui`（14 passed）、两份架构守卫（各 18 passed）、`cargo clippy -p hardware-workbench-gpui -p tool-ui --all-targets -- -D warnings`。
- 截图基线：`docs/design/gpui-app-preview.png`。
- 已完成（2026-12-18 第二轮）：支持 IME/选区/剪贴板的 `tool-ui::TextInput`；终端/日志搜索、方向/级别过滤、跟随与 TXT/CSV/JSON 导出；周期发送、发送历史、行尾符（无/LF/CR/CRLF）；设置浮层（工作区路径、内置+用户主题切换与恢复、字体大小、代理、数据上限、插件设置动态表单、关于/恢复默认、更新检查/下载/重启）；插件管理浮层（启停/重载/卸载确认/命令/诊断）、插件市场（真实索引刷新/安装进度/已安装标记）；插件 UI contribution（`top_bar.*`、`status_bar.*`、`send.toolbar`）；真实网络端口注册/移除；自动重连状态机；旧 `workspace.json` 配置与 Dock 可见性迁移；默认 cargo 入口切到 GPUI。
- 动态插件面板已迁入：`crates/app/src/dynamic` 消费 `ui.panel.create`、`ui.panel.remove`、`ui.form.*` 与 `ui.table.*` 事件，支持表单（文本/数值/布尔/选项/滑条/按钮/文件/进度/状态/标签/分隔线/串口选择）、图表、仪表盘、姿态与表格，并接入插件文件选择与授权桥。
- 最终切换（2026-12-18）：删除 `crates/panels`、`vendor/egui_tiles` 与旧 eframe 壳；`crates/app` 现为 GPUI 二进制 `hardware-workbench-app`；`crates/app/src` 已按职责拆分为多模块，`quality_metrics --check` 0 violations，全工作区测试/ fmt / clippy 通过。

---

## 1. GPUI 当前状态（2026-12）

### 1.1 仓库、版本与发布节奏

GPUI 已从 Zed 仓库独立为 [zed-industries/gpui](https://github.com/zed-industries/gpui)，官网 [gpui.rs](https://gpui.rs/) 明确写有 “GPUI now stands on its own repository, separate from Zed”。主要 crate（2026-12-17 时点）：

| crate | 最新版本 | 首次/最近发布 | 说明 |
| --- | --- | --- | --- |
| `gpui` | **0.3.0** | 2026-12-09 | UI 类型、Entity/Context、元素、渲染抽象；Apache-2.0（[crates.io](https://crates.io/crates/gpui/versions)、[版本页](https://crates.io/crates/gpui/0.3.0)） |
| `gpui_platform` | **0.3.0** | 2026-12-09 | 按目标 OS 选择平台后端；来自 [gpui README](https://github.com/zed-industries/gpui)、[crates.io](https://crates.io/crates/gpui_platform) |
| `gpui_renderer_metal` / `gpui_renderer_d3d11` / `gpui_renderer_wgpu` | 0.3.0 | 随 0.3.0 | 平台渲染后端，见 [workspace Cargo.toml](https://github.com/zed-industries/gpui/blob/main/Cargo.toml) |
| `gpui_platform_macos/windows/linux/web/ios` | 0.3.0 | 随 0.3.0 | 平台窗口/输入/文本后端（[workspace 成员](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)） |

历史版本（crates.io）：`0.2.0`（2025-10-09）、`0.2.1`（2025-10-14）、`0.2.2`（2025-10-22）、`0.3.0`（2026-12-09）；0.3.0 之前没有单独的 `gpui_platform` crate（其 crates.io 版本列表只有 0.3.0）。来源：[crates.io gpui versions](https://crates.io/crates/gpui/versions)、[gpui_platform versions](https://crates.io/crates/gpui_platform/versions)。

发布节奏上，**没有固定周期的承诺**：0.2.x 在 2025-10 有两周内的小步迭代，之后间隔约 13.5 个月才到 0.3.0；`RELEASE_NOTES.md` 与 Unreleased 段说明变更建立在 `main` 上并持续产生破坏性修改（[RELEASE_NOTES.md](https://github.com/zed-industries/gpui/blob/main/RELEASE_NOTES.md)、[Release Notes](https://gpui.rs/docs/reference/release-notes/)）。**0.3.0 在调研时仅发布 8 天**（2026-12-09 → 12-17），其 “Unreleased” 已列出多条 breaking changes（包括 `links = \"gpui\"`、平台 crate 重命名、移除 screen-capture 等，见 [Release Notes](https://gpui.rs/docs/reference/release-notes/)）。

版本语义：[Versioning 文档](https://gpui.rs/docs/reference/versioning/) 明确说明 GPUI 是 pre-1.0，0.x 的 minor 版本按 Cargo 语义互不兼容（0.2 与 0.3 不能混用）；`gpui` 与 `gpui_platform` 必须**成对升级到同一版本**，否则可能出现两个 `App` 类型；`gpui` 0.3.0 起声明 `links = \"gpui\"`，Cargo 会拒绝依赖图中存在多份 `gpui`（[Release Notes: Unreleased](https://gpui.rs/docs/reference/release-notes/)、[gpui Cargo.toml](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/Cargo.toml)）。

### 1.2 平台支持与渲染后端

| 平台 | 窗口/输入后端 | 渲染后端 | 状态与备注 |
| --- | --- | --- | --- |
| macOS | AppKit（`gpui_platform_macos`） | Metal（`gpui_renderer_metal`） | 官方支持；Release 构建需要 Xcode Metal shader 工具；`font-kit` 特性必需（[Installation](https://gpui.rs/docs/installation/)） |
| Windows | Win32（`gpui_platform_windows`） | Direct3D 11（`gpui_renderer_d3d11`，Cargo 中带 `d3d11` 特性） | 官方支持；文本用 DirectWrite；**release 构建用 Windows SDK 的 `fxc.exe` 编译并内嵌 shader，debug 默认不需要**（[Windows 平台文档](https://gpui.rs/docs/platforms/windows/)、[gpui_platform Cargo.toml](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform/Cargo.toml)） |
| Linux | Wayland + X11（`gpui_platform_linux`） | **wgpu**（Vulkan/OpenGL，`gpui_renderer_wgpu`） | 官方支持；`gpui_platform` 的 `wayland`/`x11` 特性默认都关，需显式开启；同时启用时优先 Wayland（`WAYLAND_DISPLAY` 非空），否则 X11；**选中的显示服务不可达时不会回退到另一个**（[Linux 平台文档](https://gpui.rs/docs/platforms/linux/)） |
| FreeBSD | Wayland + X11 | wgpu | 与 Linux 共用后端（[Linux and FreeBSD 文档](https://gpui.rs/docs/platforms/linux/)） |
| Web（WASM） | `gpui_platform_web` | WebGPU / WebGL2 | 官方支持；`gpui_platform` 在 web 上默认启用 `multithreaded`，**需要 nightly Rust**；单线程稳定版需关默认特性并用 `single_threaded_web()`；字体需手动注册（[Web 平台文档](https://gpui.rs/docs/platforms/web/)） |
| iOS | `gpui_platform_ios` | Metal | 实验性（[gpui README](https://github.com/zed-industries/gpui)） |
| Android | 未在 README 平台列表中承诺 | — | **⚠️ 未验证/未承诺** |

渲染能力总览（[gpui README](https://github.com/zed-industries/gpui)）：目标 120fps，直接绘制到 Metal / DirectX 11 / wgpu / WebAssembly；使用 Taffy 做 flexbox 布局，样式为 Rust 方法链（类似 Tailwind）；声明式视图 + 显式状态（修改普通 Rust struct → `cx.notify()` → 下一帧重绘）。

### 1.3 MSRV 与本仓库 Rust 工具链

- GPUI 官方立场：**不承诺 MSRV，跟踪最新 stable Rust**；web 多线程构建需要 nightly（[gpui README](https://github.com/zed-industries/gpui)、[Web 文档](https://gpui.rs/docs/platforms/web/)）。`gpui` 0.3.0 的 `Cargo.toml` 使用 `edition = 2024`，且没有 `rust-version` 字段（[workspace Cargo.toml](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)、[gpui 0.3.0 Cargo.toml](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/Cargo.toml)）。
- 本仓库现状：`rust-toolchain` 为 `channel = \"stable\"`、`profile = \"minimal\"`；根 `Cargo.toml` 声明 `rust-version = \"1.92\"`（本地 `rust-toolchain`、`Cargo.toml`）。这意味着日常构建走 rustup 当前 stable，但**声明的 MSRV 下限 1.92 与 GPUI 的“跟踪最新 stable”不一致**。参考项目 Paneflow 在 `rust-toolchain.toml` 固定 **Rust 1.100.0**（[Paneflow README](https://github.com/arthjean/paneflow)）。
- **【推断】** 若引入 GPUI 0.3.0，应把 `rust-version` 提升到实际验证通过的最新 stable（并在 CI 中固定该版本），否则 1.92 的 MSRV 声明不可信；`profile = \"minimal\"` 不影响运行，但需确认 GPUI 构建脚本所需工具链组件（如 `rust-src` 仅 web 多线程需要）。**⚠️ 未验证**：1.92 是否能编译 `gpui` 0.3.0 及其依赖（`wgpu 31`、`skrifa 0.50`、`icu_segmenter 2.3` 等，见 [workspace Cargo.toml](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)）。

### 1.4 许可证

- GPUI：**Apache-2.0**（[README License](https://github.com/zed-industries/gpui#license)、[LICENSE-APACHE](https://github.com/zed-industries/gpui/blob/main/LICENSE-APACHE)）；内置字体各自保留许可证（README 说明）。
- Zed 编辑器本身：主要为 **GPL-3.0-or-later**，部分组件 Apache-2.0（[Zed README Licensing](https://github.com/zed-industries/zed#licensing)）。**注意**：可参考 Zed 的设计与公开文档，但不能把 Zed 的 GPL 源码复制进本仓库（本仓库为 MIT，见根 `Cargo.toml`）。
- 社区/厂商分支：`gpui-ce` 为 Apache-2.0（[repo](https://github.com/gpui-ce/gpui-ce)）；`gpui-fast` 声明 “Forked from Zed's GPUI; distributed under Apache-2.0”（[README](https://github.com/longbridge/gpui-fast)）。

### 1.5 社区分支 / 变体

| 项目 | 状态 | 说明 | 来源 |
| --- | --- | --- | --- |
| `gpui-ce`（Community Edition） | crates.io 最新 **0.3.0**（2026-10-20）；repo main workspace 已到 `0.4.0`（未发布） | Zed GPUI 的社区 fork，README 称“mostly API compatible with upstream, but that is changing”；使用 `parley`/`fontique` 文本栈、自带 tokio 集成；Apache-2.0；定位广谱应用与稳定性 | [crates.io](https://crates.io/crates/gpui-ce)、[repo](https://github.com/gpui-ce/gpui-ce)、[Cargo.toml](https://github.com/gpui-ce/gpui-ce/blob/main/Cargo.toml) |
| `gpui-fast`（longbridge） | crates.io 最新 **0.1.23**（2026-12-14） | Longbridge 维护的 GPUI 渲染/布局优化 fork，作为 `gpui-kit` 的可选后端（`gpui-fast` 特性）；不是上游替代品，使用别名方式 `gpui = { package = \"gpui-fast\" }`；Apache-2.0 | [crates.io](https://crates.io/crates/gpui-fast)、[repo](https://github.com/longbridge/gpui-fast)、[gpui-kit README](https://github.com/longbridge/gpui-kit) |

**结论**：主路线应跟随官方 `zed-industries/gpui`，暂不引入 `gpui-ce` / `gpui-fast`：前者与上游 API 正在分叉，后者与 gpui-kit 绑定，都会让版本约束更复杂。

---

## 2. 成熟生态组件

### 2.1 longbridge：`gpui-component` → `gpui-kit`

2026-12 时点，longbridge 的组件库已从 `gpui-component` 演进为 **GPUI Kit**（GitHub 仓库 `longbridge/gpui-component` 重定向到 `longbridge/gpui-kit`；`crates.io` 上 `gpui-kit` 的 repository 也指向 `longbridge/gpui-kit`）。结构（[gpui-kit README](https://github.com/longbridge/gpui-kit)、[ARCHITECTURE.md](https://github.com/longbridge/gpui-kit/blob/main/docs/ARCHITECTURE.md)）：

```text
gpui-kit             应用只依赖这一个 crate（re-export GPUI、base、component、assets）
├── gpui-base        无样式行为/状态/基础设施（含 Dock 数据模型、VirtualList、EditorState 等）
└── gpui-component   完整样式组件库（Dock、DataTable、Input、Theme、Icon 等）
    └── gpui-kit-assets  Lucide 图标集（可替换）
gpui-shell           可选：JS 扩展运行时（基于 gpui-base）
```

| 维度 | 事实 | 来源 |
| --- | --- | --- |
| 版本与节奏 | `gpui-kit` / `gpui-base` / `gpui-component` 均 **1.0.0**，发布于 2026-12-14；此前 0.8.1（10-26）→ 0.13.0（12-07）基本按周发布 | [crates.io gpui-kit versions](https://crates.io/crates/gpui-kit/versions)、[gpui-component versions](https://crates.io/crates/gpui-component/versions) |
| 维护背景 | Longbridge 团队维护；README 称其从公开商用桌面应用 Longbridge Pro 的第一天起使用 | [gpui-kit README](https://github.com/longbridge/gpui-kit) |
| 许可证 | 代码 Apache-2.0；文档散文/插图 CC BY 4.0（复制文档需署名）；图标 Lucide | [gpui-kit README License](https://github.com/longbridge/gpui-kit#license) |
| 组件规模 | 75+ documented components/primitives（README/对比页）；覆盖表单、导航、浮层、数据展示、编辑、反馈、布局 | [gpui-kit README](https://github.com/longbridge/gpui-kit)、[Comparison](https://gpui-kit.com/docs/comparison) |
| 与上游版本关系 | 默认后端固定官方 `gpui = \"=0.3.0\"`；`gpui-pre` 是保留的旧特性名，默认特性 `gpui-pre` 实际拉入官方 GPUI + `gpui_platform` + `gpui_web`；`gpui-fast` 为可选替代后端 | [crates/kit/Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/crates/kit/Cargo.toml)、[workspace Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml) |
| 下载量（采用信号） | `gpui-component` 约 132 万次、`gpui-kit` 约 98 万次、`gpui-base` 约 117 万次（crates.io 累计，含依赖树拉取，不等于应用数） | [crates.io](https://crates.io/crates/gpui-component)、[crates.io](https://crates.io/crates/gpui-kit) |

**关键能力与本仓库相关性**：

- **Dock 布局**：`gpui_kit::component::dock` 提供 `DockArea`（`Entity<DockArea>`）、`DockSkin`、`BasePanel` / `Panel` trait、`DockLayout`（`h_split`/`v_split`/`tabs`，可自由嵌套）、`DockPlacement`（左右下边缘 dock）、`DockEvent::LayoutChanged`、`DockAreaState`（Serde 序列化持久化）与 `register_panel` 恢复工厂；支持拖拽标签、嵌套分割、可调整大小、运行时增删/移动/缩放面板（[Dock 文档](https://gpui-kit.com/component/dock)）。**功能面上可覆盖 `egui_tiles` 的核心 dock/tab/split/持久化**。
- **DataTable**：虚拟滚动、列宽调整/移动/固定列、排序、过滤、行/列/单元格选择、键盘导航、右键菜单、无限加载、冻结行；需要实现 `TableDelegate`（[DataTable 文档](https://gpui-kit.com/component/data-table)）。
- **VirtualList / List**：只渲染可见范围，支持不等高项（[gpui-kit README](https://github.com/longbridge/gpui-kit)）。
- **Input / Textarea / Editor**：基于 `Entity<InputState>` / `TextareaState` / `EditorState` 的受控状态；Editor 使用 Rope，支持 tree-sitter 高亮、LSP 诊断/补全/hover（[ARCHITECTURE.md](https://github.com/longbridge/gpui-kit/blob/main/docs/ARCHITECTURE.md)、[Comparison](https://gpui-kit.com/docs/comparison)）。
- **图表**：`Chart` 高阶组件 + `Plot` 低阶绘图原语（ScaleLinear/Band/Point/Ordinal，Line/Area/Bar/Pie/Arc 等，可自定义绘制）；另有 `system_monitor` 示例演示实时 CPU/内存图表（[Plot 文档](https://gpui-kit.com/component/plot)、[gpui-kit README](https://github.com/longbridge/gpui-kit)）。
- **其他**：Dialog/Sheet/Popover/Select/Combobox、Tree、Tabs、Sidebar、StatusBar、Tooltip、Theme（38 套主题预设）、I18N（内置 `zh-CN`/`zh-TW`/`zh-HK` 组件文案，基于 `rust-i18n`）、AccessKit 无障碍语义、UI 集成测试辅助（headless 窗口 + click/input/press/find）（[I18N 文档](https://gpui-kit.com/docs/i18n)、[Accessibility 文档](https://gpui-kit.com/docs/accessibility)）。
- **测试/自动化**：`gpui-kit` 的 `test-support` 特性提供 GPUI 测试 harness、平台渲染与 Kit UI 测试辅助；`driver` 特性可在 debug 构建中由脚本/本地 socket 驱动真实窗口（输入、截图、录制），需显式设置 `GPUI_KIT_DRIVER`，有 `driver-in-release` 安全开关（[crates/kit/Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/crates/kit/Cargo.toml)）。

**能否替代 `egui_tiles`**：能力清单上可以，但**不是 drop-in**。本仓库 `vendor/egui_tiles` 带了 P0/P2/P3/P4/P5/P6 补丁（[docs/ARCHITECTURE.md §12](docs/ARCHITECTURE.md)），且 `crates/app/src/shared_shell.rs` 实现了 sender 行映射、`fit_sender_deficit`、区域面板记忆、插件分组合并等自定义行为（`crates/app/src/shared_shell.rs`）。迁到 GPUI Dock 必须重新实现这些行为，并设计 `DockAreaState` 与现有 `DockLayout` 持久化 JSON 的兼容/迁移。

### 2.2 其他生态组件（awesome-gpui）

官方目录：[awesome-gpui](https://zed-industries.github.io/awesome-gpui/)（仓库：[zed-industries/awesome-gpui](https://github.com/zed-industries/awesome-gpui)，CC0-1.0）。目录按 `projects/*.json` 组织，本次抽样确认存在以下类别：

| 项目/类型 | 作用 | 成熟度判断 | 来源 |
| --- | --- | --- | --- |
| `gpui-component` / `gpui-kit` | 完整组件体系 | 见 §2.1；本生态最成熟的一站式方案 | [awesome 条目](https://github.com/zed-industries/awesome-gpui/blob/main/projects/gpui-component.json) |
| `adabraka-ui` | 通用桌面 UI 组件 | 社区项目；本次未核查 API/维护频率，**⚠️ 成熟度未验证** | [条目](https://github.com/zed-industries/awesome-gpui/blob/main/projects/adabraka-ui.json) |
| `gpui-flow` | 节点编辑器（类似 React Flow） | 社区项目；适合流程图，不覆盖 dock/表格 | [条目](https://github.com/zed-industries/awesome-gpui/blob/main/projects/gpui-flow.json) |
| `plotters-gpui` | `plotters` 的 GPUI 后端 | 社区项目；若需要旧有 plotters 绘图生态可评估 | [条目](https://github.com/zed-industries/awesome-gpui/blob/main/projects/plotters-gpui.json) |
| `gpui-kit-canvas` | 浏览器端画布，用于生成 gpui-kit 窗口代码/prompt | **Tooling**，不是运行时组件库 | [条目](https://github.com/zed-industries/awesome-gpui/blob/main/projects/gpui-kit-canvas.json) |
| `gpui-ce` / `gpui-fast` | 框架 fork | 见 §1.5 | [gpui-ce](https://github.com/gpui-ce/gpui-ce)、[gpui-fast](https://github.com/longbridge/gpui-fast) |

**判断**：除 `gpui-kit` 外，awesome-gpui 中多数库是个人/小团队项目，缺少独立的生产验证与兼容性承诺；本次调研不把它们列为依赖候选。`gpui-kit` 本身也存在**单一厂商依赖**（Longbridge 同时维护 `gpui-kit` 与 `gpui-fast`），其长期节奏与上游 GPUI 的 breaking change 需要持续跟踪。

---

## 3. 参考项目与经验教训

### 3.1 项目对照表

| 项目 | 用 GPUI 做什么 | 技术栈/架构要点 | 许可证 | 来源 |
| --- | --- | --- | --- | --- |
| **Zed** | GPUI 的诞生地；代码编辑器 | 高刷新编辑器、多面板、LSP、协作；GPUI 从 Zed 抽离，Zed 是 GPUI 的主要用户 | GPL-3.0-or-later（部分 Apache-2.0） | [Zed](https://github.com/zed-industries/zed)、[gpui README](https://github.com/zed-industries/gpui)、[gpui.rs](https://gpui.rs/) |
| **Delta** | 桌面/浏览器代码托管平台 | 官方称与 Zed 一起在生产中驱动 GPUI | 未核查 | [gpui.rs](https://gpui.rs/)、[gpui README](https://github.com/zed-industries/gpui) |
| **Longbridge Pro** | 证券交易桌面客户端 | 使用 GPUI Kit（原 gpui-component）；Dock 布局在 Longbridge 生产使用 | 应用闭源/未核查；库 Apache-2.0 | [gpui-kit README](https://github.com/longbridge/gpui-kit)、[Dock 文档](https://gpui-kit.com/component/dock) |
| **Baudrun**（**串口终端**） | 面向网络工程师的跨平台串口终端：profiles、多窗口、自动重连、XMODEM/YMODEM、16 终端主题、语法高亮 | `gpui-kit = \"=0.13.0\"`；`alacritty_terminal 0.26` 只取 VT 解析与网格（**不用其渲染器**）；`serialport 4` 在**专用 OS 线程**读写，经 `flume` 通道、在 GPUI 前台任务里 `recv_async`；支持多窗口/把会话拖到新窗口；内置 i18n（`rust-i18n`）；README 承认**终端网格的屏幕阅读器输出仍是缺口**；Linux 需要 Vulkan GPU；deb 显式声明 `libxkbcommon`/Wayland/X11/xcb/fontconfig/freetype/udev 依赖 | GPL-3.0-or-later | [repo](https://github.com/packetThrower/Baudrun)、[Cargo.toml](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml)、[README](https://github.com/packetThrower/Baudrun/blob/main/README.md) |
| **OxideTerm** | SSH/终端客户端，含 Serial、Telnet、SFTP、端口转发、内置编辑器、RDP/VNC；最多 16 分屏、标签可拆成独立窗口 | 基于 GPUI（README 链接到 Zed 仓库版 GPUI）；从 Tauri 1.x 重写为 2.0 原生 GPUI；报告空闲内存 macOS 81.3 MB（原 318.7 MB）、Windows 23.5 MB（原 182.4 MB）；使用 `alacritty-terminal` 变体做 scrollback/网格 | GPL-3.0 | [repo](https://github.com/AnalyseDeCircuit/oxideterm) |
| **Paneflow** | 终端复用器：标签/分屏/项目、Changes/Files/Terminal dock、内置编辑器、diff、agent 会话 | 直接使用上游 GPUI；终端引擎用 Ghostty `libghostty-vt`；会话放在独立 host 进程；`rust-toolchain.toml` 固定 **Rust 1.100.0**；Linux 构建需 Vulkan 与 Wayland/X11 开发库 | GPL-3.0-or-later | [repo](https://github.com/arthjean/paneflow) |
| **Athas** | 原 React+Tauri 的 agent 工作台/IDE，重写为 GPUI 原生应用 | 同一台 Mac、同一项目测量：打开项目 UI 2.61 s → **1.07 s**；内存 243 MB → **88 MB**；macOS 安装包 29.8 MB → **44.1 MB**，Windows 安装包 21.8 MB → **30.8 MB**（GPUI 自带渲染器/文本系统/终端，包体变大）；作者同时指出 Windows 安装包当时未签名 | AGPL-3.0 | [Athas 博客](https://athas.dev/blog/athas-on-gpui) |
| **Shuffle** | macOS 文件管理器（双栏、标签、模糊命令面板、终端模式） | 2026-05 的实践，早于 GPUI 独立发布；经验：列表全部窗口化（只构建可视范围）；后台索引 + 任务被新输入取代（drop 旧 Task）；先出文件名再异步补齐元数据；**文本框/IME/选区/撤销被描述为最费力的部分**；拖放跨应用到 Finder 复杂；当时“几乎没有文档，只能读 Zed 源码” | MIT | [Shuffle 博客](https://www.shuffleapp.co/blog/building-shuffle-rust-gpui) |
| **Cap** | 录屏与视频编辑 | gpui.rs 展示的 Built with GPUI 项目 | 未核查 | [gpui.rs](https://gpui.rs/) |

### 3.2 共性架构模式

从上述项目的 README / 官方文档可归纳出与 GPUI 匹配的模式：

1. **状态在 `Entity<T>`，渲染是函数**：复杂状态（编辑器/表格/输入框）用 `Entity<State>` 持有，视图实现 `Render`，修改后 `cx.notify()` 触发下一帧；组件用 `RenderOnce` 做无状态组合（[Entities](https://gpui.rs/docs/concepts/entities/)、[Views and Elements](https://gpui.rs/docs/concepts/views-elements/)）。这与本仓库 `Workbench`/`PanelManager` 的数据归属可以一一映射，但渲染函数要从 `fn ui(&mut self, ui: &mut egui::Ui)` 改为 `impl Render`。
2. **后台 I/O 走 OS 线程/后台执行器 + 通道，回前台用 `cx.spawn`**：`cx.background_spawn` 执行 `Send + 'static` 工作；`cx.spawn` 在前台 async 任务里 await 结果再 `this.update(...)` + `cx.notify()`；丢弃 `Task` 在下一个 `.await` 点取消（已运行的同步代码不会被抢占）。Baudrun 用专用 OS 线程读串口 + `flume::recv_async` 正是此模式（[Async 文档](https://gpui.rs/docs/concepts/async/)、[Baudrun Cargo.toml 注释](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml)）。
3. **焦点 + 动作驱动快捷键**：`FocusHandle` + `.track_focus` + `.key_context` + `actions!` + `cx.bind_keys` + `.on_action`/`cx.listener`，动作沿焦点路径 capture/bubble 分发；全局 `cx.on_action` 仅在前景路径未处理时运行（[Focus](https://gpui.rs/docs/concepts/focus/)、[Actions](https://gpui.rs/docs/concepts/actions/)）。对串口工作台而言，这比 egui 的即时 `consume_key` 更适合做可配置快捷键、命令面板。
4. **终端/大日志 = VT 解析 + 虚拟化 + 自绘**：Baudrun/OxideTerm 用 `alacritty_terminal` 只取解析与网格，Paneflow 用 `libghostty-vt`；渲染层由 GPUI 的自定义绘制/元素完成。列表只构建可视范围。
5. **多窗口/拆分是 GPUI 一等能力**：`App::open_window`、`WindowHandle`；Baudrun 支持把正在连接的会话拖到新窗口继续；OxideTerm 支持标签拆成独立窗口；GPUI 官方示例也包括 `move_entity_between_windows`（[gpui Cargo.toml examples](https://github.com/zed-industries/gpui/blob/main/crates/gpui/Cargo.toml)）。
6. **配置/布局持久化用 Serde 值模型**：gpui-kit Dock 的 `DockLayout` 是可序列化值，`DockAreaState` 可直接 JSON 存取（[Dock 文档](https://gpui-kit.com/component/dock)）；本仓库已有 `DockLayout` 序列化，迁移时可做 schema 转换。

### 3.3 未证实或排除的项目

- **RustDesk**：通过定向搜索 `site:github.com/rustdesk/rustdesk gpui` 未发现任何 GPUI 相关一手源码/文档（仅返回无关的 Windows 7 构建讨论）。**结论：本次调研未找到 RustDesk 使用 GPUI 的证据，不应作为参考项目**；若需要可另行核查其主仓库依赖。
- 其他搜索到的社区案例（Ardia、FluxDown、GPUIFileManager、gpui-starter 文件管理器等）来自搜索摘要，未逐一读源码，仅作为“GPUI 正被更多桌面工具采用”的旁证，**⚠️ 未验证**。

---

## 4. 关键 API 与 egui → GPUI 迁移映射

### 4.1 模型对照

| egui / 本仓库现状 | GPUI 对应 | 说明与来源 |
| --- | --- | --- |
| `eframe::App::update(&mut self, ctx, frame)` 每帧全量执行 | `Application::run(|cx: &mut App| ...)` + 根视图 `Entity<T>` 实现 `Render`；仅 `cx.notify()` 后重建该视图元素树 | [Views and Elements](https://gpui.rs/docs/concepts/views-elements/)、[gpui.rs 首页示例](https://gpui.rs/) |
| 面板状态散落在 `WorkbenchApp` + `PanelManager`，每帧读写 | `Entity<T>` 句柄 + `Context<T>`；`cx.new` 创建、`entity.read(cx)`/`update(cx, ...)`、`cx.notify()`、`cx.observe`/`cx.subscribe`/`cx.emit`；`WeakEntity` 断环 | [Entities and Data Flow](https://gpui.rs/docs/concepts/entities/)、[Contexts](https://gpui.rs/docs/concepts/contexts/) |
| `ui(&mut self, ui: &mut egui::Ui)` 立即模式绘制 | `impl Render for Panel { fn render(&mut self, window, cx) -> impl IntoElement }`；无状态组件 `RenderOnce` | [Views and Elements](https://gpui.rs/docs/concepts/views-elements/) |
| `egui::Window`/overlay（本仓库 `config_overlay`） | 应用内窗口（`open_window`）或 `deferred`/`anchored`/`occlude` 浮层；gpui-kit 的 `Dialog`/`Sheet`/`Root` 管理 overlay | [gpui-kit Dock/无障碍文档](https://gpui-kit.com/docs/accessibility)、[gpui native_view 示例中的 deferred/anchored](https://github.com/zed-industries/gpui/blob/main/crates/gpui/examples/native_view.rs) |
| `egui_tiles::Tree<PanelId>` + `Behavior` | `gpui-kit` `DockArea` + `BasePanel`/`Panel` + `DockLayout` + `DockAreaState`；或自写布局 | [Dock 文档](https://gpui-kit.com/component/dock) |
| `egui_tiles` 布局持久化（本仓库 `DockLayout` JSON） | `DockAreaState`（Serde），`DockEvent::LayoutChanged` 触发保存；需写旧 JSON → 新模型的迁移/回退 | [Dock 文档](https://gpui-kit.com/component/dock) |
| `ui.input(...)` / `consume_key` / 自定义快捷键 | `actions!` / `#[derive(Action)]` + `cx.bind_keys` + `.key_context(...)` + `.track_focus(...)` + `.on_action(...)`；`FocusHandle`/`window.focus_next` | [Focus](https://gpui.rs/docs/concepts/focus/)、[Actions](https://gpui.rs/docs/concepts/actions/) |
| `egui::ScrollArea::show_rows` / 自研 `virtual_list`（Fenwick 行高索引） | 等行高：`uniform_list(id, count, range_fn)`；不等高：`list(ListState, |index, window, cx| ...)`（`ListState::new(count, ListAlignment::Bottom, ...)`，示例有底部对齐）；gpui-kit `VirtualList`/`DataTable` | [uniform_list 示例](https://github.com/zed-industries/gpui/blob/main/crates/gpui/examples/uniform_list.rs)、[list 示例](https://github.com/zed-industries/gpui/blob/main/crates/gpui/examples/list_example.rs)、[uniform_list 源码注释](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/elements/uniform_list.rs) |
| `egui::Painter` / `allocate_exact_size` 自绘（`crates/panels/src/chart.rs` 的 `draw_grid`、`painter` 调用） | `canvas(prepaint, paint)` 闭包；在 paint 中调用 `window.paint_quad`/`paint_path`/`paint_glyph`/`paint_svg`/`paint_image` 等；复杂控件实现 `Element` trait（`request_layout`/`prepaint`/`paint`） | [canvas.rs](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/elements/canvas.rs)、[Window 方法列表（docs.rs 0.3.0）](https://docs.rs/gpui/0.3.0/gpui/struct.Window.html)、[Views and Elements：何时写自定义 Element](https://gpui.rs/docs/concepts/views-elements/) |
| `egui::TextEdit` / 自定义文本输入 | gpui-kit `Input`/`Textarea`/`Editor`（`Entity<InputState>` 等）；或实现 `EntityInputHandler`（`marked_text_range`、`replace_and_mark_text_in_range`、`unmark_text`、`bounds_for_range` 用于 IME 候选窗定位）并 `window.handle_input` | [gpui-kit Accessibility 文档](https://gpui-kit.com/docs/accessibility)、[EntityInputHandler](https://docs.rs/gpui/0.3.0/gpui/trait.EntityInputHandler.html)、[InputHandler](https://docs.rs/gpui/0.3.0/gpui/trait.InputHandler.html)、[input 示例](https://github.com/zed-industries/gpui/blob/main/crates/gpui/examples/input.rs) |
| `rfd::FileDialog`（本仓库 `crates/app/src/commands.rs`） | `App::prompt_for_paths` / `prompt_for_new_path`（Linux 需 `xdg-desktop-portal`） | [App rustdoc](https://docs.rs/gpui/0.3.0/gpui/struct.App.html)、[Linux 平台文档](https://gpui.rs/docs/platforms/linux/) |
| 后台 worker → `RepaintWaker` 唤醒 egui | `async-channel`/`flume` 等通道 + 前台 `cx.spawn(async move |this, cx| { ...recv_async().await...; this.update(cx, |s, cx| { ...; cx.notify(); }) })`；`cx.background_spawn` 做 CPU/阻塞任务 | [Async 文档](https://gpui.rs/docs/concepts/async/)、[Baudrun Cargo.toml](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml) |
| 每帧 `Workbench::poll_tasks`（`docs/ARCHITECTURE.md §2`） | 任务完成时在前台任务/回调中更新对应 `Entity` 并 `cx.notify()`；必要时用 `cx.observe`/`cx.subscribe` 解耦 UI 与 manager | [Entities](https://gpui.rs/docs/concepts/entities/)、[Async](https://gpui.rs/docs/concepts/async/) |
| 主题样式（`crates/panels/src/theme.rs`） | Tailwind 风格方法链（`.flex().gap_3().px_3().py_2().bg(rgb(...)).rounded_md()`）+ `Styled` trait；gpui-kit `Theme::update` 全局字体/尺寸/颜色 | [gpui.rs 首页](https://gpui.rs/)、[gpui-kit Fonts 文档](https://gpui-kit.com/docs/fonts) |
| 本仓库 i18n/中文字符串 | `rust-i18n` 可与 gpui-kit 组件本地化整合（`gpui_component` 命名空间、`set_locale` + `cx.notify()`/`refresh_windows`） | [gpui-kit I18N 文档](https://gpui-kit.com/docs/i18n) |

### 4.2 高频控件（串口监视器 / 波形 / 大日志 / 终端）

- **列表虚拟化**：GPUI 自带 `uniform_list`（统一行高，`uniform_list(src/elements/uniform_list.rs)` 注释：“optimized for large lists … measures the first element and lays out remaining elements in a line”）与 `list`（不等高、`ListState`，示例使用 `ListAlignment::Bottom` 和按索引变化高度）。本仓库现有 `crates/panels/src/virtual_list.rs` 用 Fenwick 树维护行高，可改造成 `ListState`/gpui-kit `VirtualList` 的数据源；但**必须原型验证** 100k+ 行、行内富文本/高亮与 CPU 占用。
- **自绘**：波形、仪表、姿态、坐标网格可用 `canvas`（`prepaint` 拿到 `Bounds`，`paint` 里 `window.paint_quad`/`paint_path`/`paint_glyph`，见 [canvas.rs](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/elements/canvas.rs)）或 gpui-kit `Plot`（Scale/Line/Area 等，[Plot 文档](https://gpui-kit.com/component/plot)）。GPUI 仅在有变更/动画时重绘；持续刷新（波形滚动、光标闪烁）需要 `cx.notify()` 或 `window.request_animation_frame()`（`Window` rustdoc 列有该方法，见 [Window](https://docs.rs/gpui/0.3.0/gpui/struct.Window.html)）；应做帧率/功耗测量。
- **大日志批量摄入**：建议保留现有 DataBus/环形缓冲的批量摄入与丢包语义；前台任务每次只取一批（避免单帧构建过多元素），用 `cx.notify()` 合并重绘；真正热路径（终端网格）用 `alacritty_terminal` / `libghostty-vt` 解析 + 自定义 `Element`，不要为每个字符建 `div`。Baudrun/OxideTerm 的实践见 [§3.1](#31-项目对照表)。
- **终端文本渲染**：GPUI 提供 `Window::paint_glyph` 与文字 shaping（`TextSystem`/`ShapedLine`），但终端行需要自己管理光标、选区、复制、主题色；Shuffle 的教训表明文本编辑/输入的长尾成本高（[Shuffle 博客](https://www.shuffleapp.co/blog/building-shuffle-rust-gpui)）。

### 4.3 对本仓库分层的影响

本仓库目前 `presentation = tool-panels + hardware-workbench-app`，非表现层不得依赖 UI 库；架构测试用“禁止清单”约束（`docs/ARCHITECTURE.md`、`crates/app/tests/manifest_deps.rs` 中列出 `egui`/`eframe`/`egui_tiles`/`egui_extras`/`egui_kittest`/`egui_material_icons`/`rfd`）。迁移时：

- `core`/`databus`/`transport`/`application`/`extension`/`lua_host`/`marketplace`/`updater` 原则上**不动**（`application` 已通过 `AppCommand`/DTO/查询与 UI 解耦）。
- `tool-panels` 里所有 `fn ui(&mut self, ui: &mut egui::Ui)`、`RichText`、`Painter`、`egui::ScrollArea` 等需要重写为 GPUI 视图/元素；纯逻辑（格式化、虚拟列表索引、搜索、状态机）可保留。
- `crates/app` 的 eframe 壳、主题、`egui_tiles` 宿主、`rfd` 调用、`RepaintWaker` 需替换；架构守卫需加入 `gpui`/`gpui-kit`/`gpui_platform` 等名称，避免非表现层误依赖。

---

## 5. 风险与缺口

| 风险/缺口 | 证据 | 影响 | 缓解/验证 |
| --- | --- | --- | --- |
| **API 不稳定（pre-1.0）** | GPUI 明确 pre-1.0，发布可含 breaking changes；0.2→0.3 平台 crate 重命名、`links` 约束、移除上批特性等（[README Pre-1.0](https://github.com/zed-industries/gpui#pre-10-status)、[Migration Guide](https://gpui.rs/docs/reference/migrations/)、[Release Notes](https://gpui.rs/docs/reference/release-notes/)）；Shuffle 记录“升级是一次移植项目”（[博客](https://www.shuffleapp.co/blog/building-shuffle-rust-gpui)） | 升级成本周期性出现；生态库版本锁定严格 | 精确 pin（`=0.3.0`/`=1.0.0`）；把 GPUI 依赖收敛到单个 crate/模块，隔离升级半径；订阅 release notes 与 migration guide |
| **0.3.0 / gpui-kit 1.0.0 发布时间极短** | `gpui` 0.3.0 于 2026-12-09、`gpui-kit` 1.0.0 于 2026-12-14 发布（[crates.io](https://crates.io/crates/gpui/versions)、[crates.io](https://crates.io/crates/gpui-kit/versions)）；Baudrun 仍 pin `gpui-kit =0.13.0`（[Cargo.toml](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml)） | 新版本早期缺陷、生态系统尚未完全跟进 | 原型在 0.3.0/1.0.0 上跑；生产迁移至少等待 0.3.x 补丁/社区反馈；保留 `gpui-kit` 0.13.x 回退评估 |
| **`gpui` 与 `gpui_platform` 版本绑定 + `links = \"gpui\"`** | Versioning 要求成对升级；`links` 禁止依赖图多份 gpui（[Versioning](https://gpui.rs/docs/reference/versioning/)、[Release Notes](https://gpui.rs/docs/reference/release-notes/)） | 与其它依赖（或 gpui-kit 的 `gpui-pre` 快照）版本冲突时无法编译 | 统一由 `gpui-kit` 传递或显式使用完全相同版本；CI 跑 `cargo tree -d`；避免同时引入 `gpui-ce`/`gpui-fast` |
| **Rust 版本/MSRV** | GPUI 不承诺 MSRV、跟踪最新 stable；本仓库 `rust-version = \"1.92\"`；Paneflow 固定 Rust 1.100.0（[gpui README](https://github.com/zed-industries/gpui)、本地 `Cargo.toml`、[Paneflow](https://github.com/arthjean/paneflow)） | 旧工具链 CI/开发者机器可能编译失败 | 升级并固定 CI/`rust-version` 到实测通过的最新 stable；原型先验证 |
| **Windows 构建依赖** | 需 MSVC “Desktop development with C++” + Windows 10/11 SDK；**release 构建调用 `fxc.exe` 编译 D3D11 shader**，debug 默认不走；找不到时设 `GPUI_FXC_PATH`（[Windows 文档](https://gpui.rs/docs/platforms/windows/)）；文档未提及 CMake 依赖 | CI/打包机需安装 VS Build Tools 与 SDK；release 与 debug 构建路径不同 | 更新构建文档/CI；在无 VS 的干净机器验证 release 打包；显式验证 `fxc.exe` |
| **Linux 打包与渲染** | 编译依赖 `build-essential pkg-config libfontconfig-dev libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1`；运行需兼容 Vulkan 或 OpenGL 的 GPU 驱动；Wayland/X11 同时启用时按环境变量二选一、**不可达不回退**；原生文件对话框需 `xdg-desktop-portal`（[Linux 文档](https://gpui.rs/docs/platforms/linux/)）；Baudrun README 称 Linux 需 Vulkan-capable GPU/新 Mesa；其 deb 声明 `libxkbcommon0`/`libxkbcommon-x11-0`/Wayland/xcb/fontconfig/freetype/udev（[Baudrun Cargo.toml](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml)） | 无 Vulkan/旧 Mesa 的机器无法运行；打包依赖增加；Wayland 下全局窗口定位受限（`Window::set_bounds` 在 Wayland/Web/iOS 只能 resize，见 [Release Notes](https://gpui.rs/docs/reference/release-notes/)） | 在目标最老发行版与 Wayland/X11 上跑原型；打包依赖对齐；做好 GPU 不满足时的错误提示 |
| **Web/WASM**（若继续保留 Web 版本） | Web 需 WebGPU 或 WebGL2；`gpui_platform` 在 web 默认多线程 → **nightly**，多线程需 COOP/COEP 与 SharedArrayBuffer；单线程稳定构建需关默认特性；Web 端不会枚举浏览器已装字体，必须内置/注册字体（[Web 文档](https://gpui.rs/docs/platforms/web/)、[gpui-kit Fonts](https://gpui-kit.com/docs/fonts)） | 现有 Web/共享 shell 路径迁移成本高、字体体积增加 | 评估是否放弃 Web 或单独维护；若保留需单独立项 |
| **中文/CJK 字体** | 桌面端从系统解析字体（macOS CoreText、Windows DirectWrite、Linux fontconfig）；`Font::fallbacks` 只控制缺字回退、不保证主字体存在；缺字可能回退到其它字体并改变换行/控件高度；可用 `TextSystem::add_fonts` 内置字体；gpui-kit 画廊只内置了约 42KB 的 Noto Sans SC 子集（界面固定文案），任意用户输入需另配字体（[gpui-kit Fonts 文档](https://gpui-kit.com/docs/fonts)、[I18N 文档](https://gpui-kit.com/docs/i18n)）；GPUI 0.3 新增缺失字形报告/回退分类（[Release Notes](https://gpui.rs/docs/reference/release-notes/)） | 某些系统缺中文回退字体时显示方框/布局跳动；内置字体会增大包体 | 在 Windows/Linux/macOS 用真实中英混排、长文本、16 主题测；决定是否随包分发 Noto Sans SC 并验证许可证 |
| **中文 IME** | GPUI 通过 `InputHandler`/`EntityInputHandler` 暴露 IME 组合（marked text）、选区、候选窗定位；`prefers_ime_for_printable_keys` 明确针对中/日/韩 IME 防止多键快捷键抢占输入，终端默认应为 `false`（[InputHandler](https://docs.rs/gpui/0.3.0/gpui/trait.InputHandler.html)、[EntityInputHandler](https://docs.rs/gpui/0.3.0/gpui/trait.EntityInputHandler.html)）；Release Notes 含 macOS CJK 输入源快捷键修复（[Release Notes](https://gpui.rs/docs/reference/release-notes/)） | 输入框/搜索框/设置页在微软拼音、fcitx5/ibus、macOS 输入法下可能出现组合态/候选窗/按键路由问题；Shuffle 的经验说明文本编辑长尾很费力（[Shuffle 博客](https://www.shuffleapp.co/blog/building-shuffle-rust-gpui)） | 优先使用 gpui-kit `Input`/`Textarea`/`Editor`，不自造文本框；在 Windows 微软拼音、Linux Wayland/X11 的 fcitx5/ibus、macOS 上做原型实测（**⚠️ Linux IME 未验证**） |
| **无障碍（Accessibility）** | GPUI 通过 AccessKit 向 macOS/Windows UIA/Linux AT-SPI 暴露语义；元素必须有稳定 `ElementId` + `Role` 才有节点；自定义 `Element` 可实现 `a11y_synthetic_children`；**role 不自动提供键盘行为**；测试需真屏幕阅读器（[Accessibility 文档](https://gpui.rs/docs/app/accessibility/)）；Baudrun README 承认终端网格的屏幕阅读器输出仍是缺口 | 自绘的日志/终端/波形需要额外语义设计；本仓库现有 egui AccessKit 集成（`rust-version` 注释中提及 accesskit_unix）经验可复用但 API 不同 | 给控件加 role/label/state/action；大列表按需暴露节点；逐平台用 Narrator/Orca/VoiceOver 验收；把终端网格无障碍列为已知缺口跟踪 |
| **自定义原生子窗口 / 插件面板** | GPUI `NativeView` **仅 macOS 支持**，其余平台 `NativeView::new` 失败（[NativeView rustdoc](https://docs.rs/gpui/0.3.0/gpui/struct.NativeView.html)）；gpui-kit 的 `gpui-webview` 为实验性：macOS/Windows 可用、Linux GTK 未完成、Wayland 不支持嵌入；同一矩形内 GPUI 弹层无法可靠覆盖原生视图；`NativeMenu` 在 Linux 回退为 GPUI PopupMenu（[Native Extensions 文档](https://gpui-kit.com/docs/native-extension)） | 若未来要嵌入原生控件/浏览器或做原生插件面板，Windows/Linux 能力受限；跨平台组合层叠复杂 | 本仓库插件面板目前是 Lua 驱动的 egui 面板，不是原生子窗口；迁到 GPUI 后应继续用 GPUI 元素/组件渲染插件 UI，不依赖 `NativeView`；若未来需要 WebView，单独评估 |
| **Dock 迁移复杂度** | `egui_tiles` 被 fork 并打了 P0/P2–P6 补丁，且壳层有 sender 行/缺口回填/区域记忆/插件分组合并逻辑（本地 `docs/ARCHITECTURE.md`、`crates/app/src/shared_shell.rs`）；gpui-kit Dock 的数据模型/API 完全不同且 1.0.0 刚发布 | 不是换依赖，而是重写 dock 宿主并回归现有布局行为；既有用户布局 JSON 需迁移 | 原型逐项对齐现有行为清单；设计 `DockAreaState` ↔ `DockLayout` 迁移与版本字段（`DockSkin::dock_area` 支持 schema version，见 [Dock 文档](https://gpui-kit.com/component/dock)） |
| **测试体系重构** | GPUI 提供 `#[gpui::test]`、`TestAppContext`、`VisualTestContext`、`simulate_click`/`simulate_keystrokes`/`simulate_input`、`run_until_parked`、确定性时钟 `advance_clock`、属性测试 `#[gpui::property_test]`、泄漏检测 `leak_detection`（[Testing 文档](https://gpui.rs/docs/concepts/testing/)）；但模拟输入“不覆盖原生输入/屏幕阅读器”；gpui-kit 有 headless `find/click/input/press` 测试辅助（[Accessibility 文档](https://gpui-kit.com/docs/accessibility)） | 现有面板/壳层测试需重写；原生 IME/拖放/无障碍只能在真机验证 | 把纯逻辑测试留在 `tool-panels` 非 UI 函数；UI 交互用 `#[gpui::test]` + `VisualTestContext`/gpui-kit UI 测试；CI 保留 Windows + Linux headless 渲染测试（Windows 的 headless renderer 为 D3D11，见 [Release Notes](https://gpui.rs/docs/reference/release-notes/)） |
| **包体与启动开销** | Athas 实测：GPUI 版 macOS 安装包 44.1 MB（原 Tauri 29.8 MB）、Windows 30.8 MB（原 21.8 MB），启动更快 1.07s vs 2.61s、内存 88 MB vs 243 MB（[Athas 博客](https://athas.dev/blog/athas-on-gpui)）；gpui-kit 对比页给的最小二进制约 12 MB（**厂商估算，方法条件不同，⚠️ 未验证**）；gpui-kit Cargo.toml 注释称 `gpui-shell` 剥离符号后 Linux 78 MB（[Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml)）；本仓库 release 配置为 `opt-level = \"s\"` + `lto = true` + `strip = true`（本地 `Cargo.toml`） | 自带渲染器/文本栈导致包体可能明显增加；`opt-level=\"s\"` 可能牺牲渲染性能，需要重新调参；启动收益依赖功能集 | 原型测 release 包体、冷启动、空闲内存、CPU；比较 `opt-level = 3` vs `\"s\"`；按需裁剪 gpui-kit 特性（不启用 `tree-sitter`/`speech`/`driver` 等） |
| **许可证/合规** | GPUI/gpui-kit/gpui-ce Apache-2.0；gpui-kit 文档 CC BY 4.0；Lucide 图标；Zed、Baudrun、Paneflow、OxideTerm 为 GPL，Athas 为 AGPL（见各项目来源） | 复制代码/文档可能引入不兼容许可；Apache-2.0 需保留声明/NOTICE | 只依赖 crates 而不复制 GPL 项目源码；若复制 gpui-kit 文档需按 CC BY 4.0 署名；发布前做许可证扫描 |
| **生态绑定/单一维护方** | `gpui-kit` 由 Longbridge 维护并固定官方 GPUI 版本；其 `gpui-fast` 为可选 fork；`gpui-shell` 下载量仅约 4.8k（[crates.io](https://crates.io/crates/gpui-shell)） | 上游 GPUI 破坏性变更时需等 gpui-kit 跟进；`gpui-shell` 生态尚早 | 关键 UI 组件（Dock、表格、输入）优先复用 gpui-kit 以减少自研；同时保留 thin wrapper，必要时可降级到 `gpui` + `gpui_platform` 自研组件（成本高） |

---

## 6. 建议与最小垂直切片

### 6.0 方案修订（2026-12-18）：视觉优先，采用裸 GPUI + 自研设计系统

**决策输入**：产品目标是做出接近现代前端（Web/原生精品桌面应用）的视觉与交互质感；Arke（`Koimsurai/Arke`）证明裸 GPUI 可以做到（其 `crates/ui` 自建全套组件与设计系统，不依赖组件库），而 gpui-kit/gpui-component 默认皮肤偏 shadcn/Tailwind 后台风格、辨识度有限。

**采用路线**：

1. **依赖**：仅 `gpui = "=0.3.0"`、`gpui_platform = "=0.3.0"`（启用 `font-kit`、`wayland`、`x11`、`windows-manifest` 等所需特性），精确 pin；不引入 `gpui-kit`/`gpui-component` 的默认组件皮肤，不引入 `gpui-ce`/`gpui-fast`。
2. **新增表现层内部 crate（建议 `tool-ui`）**：自研设计系统与基础组件，供 `tool-panels`/`app` 使用：
   - 设计令牌：颜色（表面层级、描边、accent、语义色、终端主题）、字体/字号/行高/字重、间距刻度、圆角、阴影/发光、动效时长与缓动曲线；
   - 排版：中文优先字体栈 + CJK 回退，统一标题/正文/标签/等宽字体层级；
   - 图标：SVG（如 Lucide 或自绘），禁止字体图标混用；
   - 基础组件：Button/IconButton/Input/Select/Menu/Tab/Tooltip/Toast/ScrollArea/SplitPane/Dialog/ContextMenu 等，每个组件带 hover/active/focus-visible/disabled 状态与过渡；
   - 动效：GPUI 的 `with_animation`/`request_animation_frame` 实现面板切换、菜单浮入、hover 过渡；遵循“快、短、可关闭”，不做装饰性长动画。
3. **行为层复用原则**：Dock、文本编辑、虚拟列表、IME 等长尾逻辑优先自研或移植最小实现；若评估 gpui-kit 的 `gpui-base`（无样式行为层）能显著省时，仅可引入其无皮肤行为代码/思路，并隔离在 `tool-ui` 内部，避免默认样式泄漏。
4. **视觉验收**：每个面板先在独立 showcase/demo 页面出静态截图，按视觉清单评审（间距一致性、对齐、层级、对比度、状态完整性、中文排版、空状态/加载态/错误态、窗口缩放表现）；用 GPUI headless/截图测试做回归基线。
5. **许可**：Arke 为 AGPL-3.0，只可借鉴其设计思路与交互模式，不得复制源码/资源；图标与字体核对许可证并写入 `THIRD_PARTY_NOTICES.md`。

### 6.1 结论：有条件采纳，先原型后决策

**不建议直接全量迁移主壳**；建议批准一个**独立、限时的垂直切片原型**，用可量化门槛决定是否立项。理由：

1. **有利面已足够强**：GPUI 有官方 0.3.0 发布、完整文档、活跃生产用户（Zed/Delta/Longbridge Pro/Baudrun/OxideTerm/Paneflow/Arke），以及与串口工作台高度同构的 Baudrun；本仓库业务核心与 UI 已解耦，理论上可只重写 `tool-panels` + `app`。
2. **不利面仍未收敛**：0.3.0 刚发布不久；pre-1.0 API 变动、Rust 版本要求、Linux Vulkan/Wayland、中文 IME、无障碍、Dock 行为对齐、包体/启动均需在**本仓库功能集**上实测；自研组件（输入框、文本编辑、IME、Dock、列表）长尾成本高，Shuffle/Arke 的经验都说明不能低估。
3. **触发条件**：如果原型通过 §6.4 的门槛（并满足 §6.0 的视觉验收），则可立项迁移；否则继续 egui/eframe，等 GPUI 更稳定后再评估。

### 6.2 依赖与版本 pin（若做原型）

采用方案 B（视觉优先，按 §6.0 决策）：

```toml
# 仅原型 crate / 独立分支使用；主工作区暂不改
gpui = "=0.3.0"
gpui_platform = "=0.3.0"
# 平台特性按 gpui_platform 文档启用（font-kit / wayland / x11 / windows-manifest 等）
```

在 Linux 上确认同时启用 `wayland` 与 `x11`；Windows 上确认 MSVC/SDK/fxc 可用。不要引入 `gpui-fast`、`gpui-ce`，避免 `links = \"gpui\"`/类型重复与生态分叉。

成本对照（若后续评估后妥协采用 gpui-kit 一站式方案）：`gpui-kit = "=1.0.0"` 可快速获得 Dock/表格/输入等组件，但默认皮肤与组件结构受其约束，视觉辨识度需大量主题覆盖，且引入更多上游耦合。

配套：

- **Rust 工具链**：将原型与主仓库的 `rust-version` 提升/固定到实测通过的最新 stable（参考 Paneflow 固定 1.100.0），并统一 CI 版本；不要沿用 `rust-version = \"1.92\"` 的声明。 
- **特性裁剪**：只启用需要的平台/文本特性，记录各特性对编译时间/包体的影响；不引入未使用的组件库依赖。
- **锁文件与检查**：提交 `Cargo.lock`；CI 执行 `cargo tree -d` 确认不存在重复 `gpui` 版本；固定 GPUI 版本，升级作为独立 PR。

### 6.3 最小垂直切片（建议一个独立 `spike` crate 或分支）

目标：用**一个窗口 + 3 个面板 + 模拟串口数据**覆盖本仓库最关键风险，不触碰现有 egui 主壳。

1. **Dock 宿主 + 面板迁移样例**：`DockArea` 中放 `Terminal/Log`、`Chart`、`Settings` 三个 `BasePanel` 实现；验证 `h_split`/`v_split`/`tabs`、拖拽/调整大小、窗口关闭/重启后 `DockAreaState` 持久化；试做旧 `DockLayout` JSON → 新状态的最小转换。对照清单包括现有 sender 行布局/区域记忆/插件分组等行为。
2. **高吞吐大日志**：后台线程以突发速率（如 1–5 MB/s 或 100k 行）向通道写入，前台任务批量摄入到一个虚拟化日志列表（优先 `List`/`ListState` 不等高 + 底部跟随；另测 `uniform_list` 与 gpui-kit `VirtualList`/`DataTable`），支持搜索/过滤/自动滚动/清空；对比现有 egui 版本的帧率、内存、CPU、滚动流畅度与丢包语义。
3. **实时曲线/波形**：用 `canvas` 自绘（或 gpui-kit `Plot`）绘制 1k–10k 点、60Hz 刷新的模拟波形，验证 `request_animation_frame`/`cx.notify()` 的 CPU/GPU 与空闲功耗；对比现有 `crates/panels/src/chart.rs` 的 Painter 路径。
4. **中文/IME/输入**：设置页表单使用 gpui-kit `Input`/`Select`/`Button`；用中文标签/提示/长文本验证 CJK 字体回退与布局；在 Windows 微软拼音、Linux（Wayland + X11，fcitx5 或 ibus）、macOS 输入法下验证组合输入、候选窗、快捷键不抢占；同时验证 `prefers_ime_for_printable_keys` 语义。
5. **测试与无障碍**：
   - 为状态/命令/日志批处理写 `#[gpui::test]`（`TestAppContext`/`VisualTestContext`、`simulate_click`/`simulate_keystrokes`/`simulate_input`、`run_until_parked`、确定性时钟）；
   - 用 gpui-kit headless UI 测试辅助断言控件角色/名称/值；
   - 至少做一次 Windows Narrator / Linux Orca 冒烟测试，确认自绘日志/曲线的语义缺口与补救方式。
6. **构建、打包与度量**：
   - Windows x64：MSVC + SDK，验证 debug 与 release（`fxc.exe`）构建；产出一个安装包（Inno Setup 或现有打包方式）并测安装包大小、冷启动、空闲内存；
   - Linux x64：按官方依赖安装并构建，分别在 Wayland 与 X11 会话启动；生成 `.deb`/tar 包并列出运行时依赖（参考 Baudrun 的 deb `depends` 表）；记录 Vulkan/GL 回退与无 GPU 环境行为；
   - 对比基线：记录当前 egui 版本相同场景的启动时间、内存、CPU、安装包大小，用 Athas 的方法（多次启动取中位数、区分 UI 进程/辅助进程）。
   - （可选）Web 单线程构建，确认现有 Web 路径是否必须保留；若不需要，明确不迁移 Web。

### 6.4 原型通过门槛（建议写入后续 ADR）

只有全部满足才建议立项全量迁移：

- Windows x64 与 Linux（Wayland + X11）均可构建、打包、启动（release），安装包/冷启动/空闲内存相较 egui 基线无不可接受回退（例如包体与启动时间由团队按产品定位定阈值）。
- 大日志（≥100k 行、持续摄入）与 60Hz 波形在目标机器上保持流畅（无持续掉帧/线性内存增长）；现有丢包/批处理语义可复现。
- 中文显示、中文 IME（至少目标平台常用输入法）通过手工验收；无缺字/候选窗错位/快捷键抢占问题。
- Dock 功能对齐现有清单（tabs/split/边缘/拖拽/持久化/插件面板），旧布局可迁移或有明确回退方案。
- `#[gpui::test]` + headless UI 测试可覆盖核心交互；无障碍角色/名称/动作可验证，自绘区域缺口有明确计划。
- 许可证扫描通过；团队接受 pre-1.0 升级节奏与工具链要求（最新 stable，web 多线程 nightly）。

### 6.5 若决定迁移，推荐路径

1. 保持 `core/application/databus/transport/...` 不变，先在独立 crate/binary 中完成 GPUI 壳与 dock 宿主，复用 `Workbench`/DTO/查询 API。
2. 按“纯逻辑可测 → 简单面板（Settings/Devices/Sender）→ 复杂面板（Terminal/Log/Chart/Plugins）”顺序迁移；每个面板保留逻辑层单测。
3. 现有 `egui_tiles` 补丁行为逐条转化为 GPUI dock 测试用例（可先以 `tool-panels` 的布局决策函数做纯逻辑测试，再接 GPUI 渲染）。
4. 双轨期通过不同 binary/feature 并存，默认仍交付 egui 版本，直到全部门槛与回归通过；最后移除 `vendor/egui_tiles`、eframe 依赖及架构守卫中的旧名单。

---

## 7. 主要来源

**GPUI 官方**

- 仓库：<https://github.com/zed-industries/gpui>（README、`RELEASE_NOTES.md`、`Cargo.toml`、`crates/gpui/Cargo.toml`、`crates/gpui/examples/*`、`crates/gpui/src/elements/canvas.rs`、`uniform_list.rs`）
- 官网与文档：<https://gpui.rs/>、<https://gpui.rs/docs/>、[Versioning](https://gpui.rs/docs/reference/versioning/)、[Release Notes](https://gpui.rs/docs/reference/release-notes/)、[Migration Guide](https://gpui.rs/docs/reference/migrations/)、[Installation](https://gpui.rs/docs/installation/)、[Windows](https://gpui.rs/docs/platforms/windows/)、[Linux and FreeBSD](https://gpui.rs/docs/platforms/linux/)、[Web](https://gpui.rs/docs/platforms/web/)、[Entities](https://gpui.rs/docs/concepts/entities/)、[Contexts](https://gpui.rs/docs/concepts/contexts/)、[Views and Elements](https://gpui.rs/docs/concepts/views-elements/)、[Focus](https://gpui.rs/docs/concepts/focus/)、[Actions](https://gpui.rs/docs/concepts/actions/)、[Async](https://gpui.rs/docs/concepts/async/)、[Testing](https://gpui.rs/docs/concepts/testing/)、[Accessibility](https://gpui.rs/docs/app/accessibility/)
- API 文档：<https://docs.rs/gpui/0.3.0/gpui/>（`App`、`Window`、`InputHandler`、`EntityInputHandler`、`NativeView` 等页面）
- crates.io：<https://crates.io/crates/gpui/versions>、<https://crates.io/crates/gpui_platform/versions>

**生态**

- GPUI Kit（原 gpui-component）：<https://github.com/longbridge/gpui-kit>、[README](https://github.com/longbridge/gpui-kit/blob/main/README.md)、[ARCHITECTURE.md](https://github.com/longbridge/gpui-kit/blob/main/docs/ARCHITECTURE.md)、[crates/kit/Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/crates/kit/Cargo.toml)、[workspace Cargo.toml](https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml)
- GPUI Kit 文档：<https://gpui-kit.com/docs/>、[Dock](https://gpui-kit.com/component/dock)、[DataTable](https://gpui-kit.com/component/data-table)、[Plot](https://gpui-kit.com/component/plot)、[Fonts](https://gpui-kit.com/docs/fonts)、[I18N](https://gpui-kit.com/docs/i18n)、[Accessibility](https://gpui-kit.com/docs/accessibility)、[Native Extensions](https://gpui-kit.com/docs/native-extension)、[Packaging](https://gpui-kit.com/docs/packaging)、[Comparison](https://gpui-kit.com/docs/comparison)
- crates.io：<https://crates.io/crates/gpui-kit>、<https://crates.io/crates/gpui-component>、<https://crates.io/crates/gpui-base>、<https://crates.io/crates/gpui-shell>、<https://crates.io/crates/gpui-fast>、<https://crates.io/crates/gpui-ce>
- 分支：<https://github.com/gpui-ce/gpui-ce>、<https://github.com/longbridge/gpui-fast>
- Awesome GPUI：<https://zed-industries.github.io/awesome-gpui/>、<https://github.com/zed-industries/awesome-gpui>（`projects/*.json` 条目）

**参考项目**

- Zed：<https://github.com/zed-industries/zed>
- Baudrun：<https://github.com/packetThrower/Baudrun>、[Cargo.toml](https://github.com/packetThrower/Baudrun/blob/main/Cargo.toml)、[README](https://github.com/packetThrower/Baudrun/blob/main/README.md)
- OxideTerm：<https://github.com/AnalyseDeCircuit/oxideterm>
- Paneflow：<https://github.com/arthjean/paneflow>
- Athas：<https://athas.dev/blog/athas-on-gpui>
- Shuffle：<https://www.shuffleapp.co/blog/building-shuffle-rust-gpui>
- GPUI 展示项目（官网）：<https://gpui.rs/>

**本仓库相关文件**

- `Cargo.toml`、`rust-toolchain`、`docs/ARCHITECTURE.md`
- `crates/app/Cargo.toml`、`crates/app/src/shared_shell.rs`、`crates/app/src/ui/tiles.rs`、`crates/app/tests/manifest_deps.rs`
- `crates/panels/src/lib.rs`、`crates/panels/src/log.rs`、`crates/panels/src/terminal.rs`、`crates/panels/src/chart.rs`、`crates/panels/src/virtual_list.rs`

---

## 8. 仍需原型验证的未知项

- `gpui` 0.3.0 / `gpui-kit` 1.0.0 在**本仓库 Rust 工具链与代码规模**下的实际编译/链接时间、内存、二进制大小、启动时间。
- Linux Wayland/X11 下中文 IME（fcitx5/ibus）与字体回退；本仓库若继续保留 Web 目标，其字体与 nightly 约束。
- gpui-kit Dock 与本仓库 vendored `egui_tiles` 补丁行为（sender 行、缺口回填、插件分组、布局迁移）的逐项等价性。
- 自绘日志/终端/波形在 AccessKit 下的语义覆盖与屏幕阅读器可用性。
- 长日志虚拟列表在高亮、选择、复制、搜索下的性能与内存；本仓库现有 Fenwick 行高索引能否无损映射到 `ListState`/gpui-kit `VirtualList`。
- 目标平台最低 OS 版本（GPUI Windows 文档要求用户自测最早支持版本，未声明最低 Windows 版本；Release Notes 提及 Windows 10 1809–1909 标题栏修复）。
