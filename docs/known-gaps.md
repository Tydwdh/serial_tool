# 已知差异与残余工作（登记册）

本文登记**已知且刻意保留**的差异、构建/测试缺口与未闭合工作。源码注释与 CI 注释会按条目名引用本文——**改条目名要同步改引用处**。每条都给出代码位置；行号会漂移，按符号与文件名核对。每条保留项必须写状态、owner 与关闭条件；已关闭条目保留一行历史。

## 发送路径的残留差异

`tool_application::send_plan` 收敛了**判定**与编码（`crates/application/src/send_plan.rs`），
但没有收敛判定的**输入**与披露方式。错误文案是当前唯一保留项；其余两项已关闭，
保留历史记录。

### 错误文案

- 状态：保留（兼容契约）。Owner：`tool-application`。关闭条件：兼容契约允许改文案时，连同 `headless` 逐字断言一起更新。
- `AppError` 逐层加中文分类前缀（`传输错误：` `存储错误：` `插件错误：` 等，`crates/application/src/error.rs`）。
  非法 HEX 的完整渲染串被
  `crates/application/tests/headless.rs::send_routing_dispatches_by_port_kind_and_rejects_invalid_hex`
  逐字钉住：
  `传输错误：HEX 解析失败：严格模式: "C" 规范化后为 1 个字符，必须恰为 2（偶数 hex 长度），请补0或关闭严格模式`。
  用户可见站点：GPUI 发送器底部错误标签（`crates/app/src/sender/mod.rs` 渲染 `SendView.error`）；
  状态栏的活错误站点只来自 DTR/RTS。

### 已关闭：预检的规则来源

2026-11-28 关闭：`sender::normalize_hex_token` 改为与 `tool_core::normalize_hex_token` 相同的
反复剥 `0x` 规则；`"0x0xAB"` 在门禁与 `dispatch` 两侧都接受并解出 `AB`。
`gate_and_decoder_agree_on_repeated_0x_prefix` 钉住一致性，防止任何一侧退回单层剥。

### 已关闭：`is_network` 的计算规则（决定保持 bool）

2026-12-05 决定保留 `is_network: bool`，不引入 `SendTarget`：

- `crates/application/tests/headless.rs` 的
  `sending_to_a_port_that_was_never_opened_reads_in_chinese_on_both_entry_points`
  把「未注册成网络端口的名字走串口后端、以中文 `PortNotOpen` 异步失败」钉成契约；
  改成 dispatch 阶段报错属于产品语义变更。
- “端口是否存在”只有 transport 的打开状态知道；`PortDescriptor` 列表可能滞后，
  不能作为 send 阶段的前置判定而不改变既有行为。
- `network_config_matches` 已把 `display_name()` / `port_id()` 两种形态收敛到一处，
  路由输入保持 bool 是最小表示。

## SSH 终端边界（v2：Dock 面板 + 统一连接栏）

- 状态：保留。Owner：`tool-transport` / `hardware-workbench-app`。归属 Dock 内置面板 `PanelKind::Ssh`
  （单 SSH 面板单会话）：可随 Dock 合并、四向拆分、拖拽排序、隐藏/显示与持久化；不进入串口端口列表、
  发送器或插件 serial API。顶栏端口菜单统一列出已保存 SSH 配置与串口/网络端口，顶栏连接/断开、跟随/复制/清空
  与底部状态栏的 RX/TX、终端行列数共用同一套状态；面板内不再保留独立顶栏/底栏。关闭或隐藏面板时断开会话。
  关闭条件：需要多会话标签或图形终端协议时再扩展。
- 仿真：使用成熟 `vt100` crate 的 `vt100::Parser`（光标寻址、备用屏、ANSI 16/256/真彩色、粗体/斜体/
  下划线/反显、宽字符、滚动回退、应用光标键），GPUI 仅做等宽字符网格渲染；Windows ConPTY 的
  `ESC[6n` 光标位置查询由引擎回报，输入按键支持应用光标模式 `ESC O A..D`。依赖通过 `vendor/vt100`
  本地补丁修复 0.15.2 `visible_rows` 在滚动偏移超过一屏时的整数下溢，使完整多页历史回退可用。
- PTY 与缩放：`portable-pty` 创建本地真实 PTY（Windows ConPTY / Unix openpty），OpenSSH 在 PTY 内以
  `-tt -e none` 运行；按面板终端区域的实际边界计算行列并调用 `MasterPty::resize` 触发远端 `window-change`。
- 认证：SSH Agent、默认密钥、`~/.ssh/config`、`ssh -i`、保存密码，或留空密码后由 OpenSSH
  在 PTY 内交互提示输入密码/密钥口令（`BatchMode=no`、`SSH_ASKPASS_REQUIRE=never`）。保存的密码通过本程序隐藏
  `SSH_ASKPASS` 入口（`SSH_ASKPASS_REQUIRE=force`，需 OpenSSH 8.4+）传入子进程环境，不进入 argv。
- 密码按用户要求保存在本机工作区 JSON（本机明文，界面 TextInput 默认掩码显示并可切换显示/隐藏，Debug 输出脱敏；
  收起侧栏、切换标签、打开菜单/浮层、保存/连接/断开时都会自动恢复掩码，掩码输入框的无障碍值只暴露圆点，
  且掩码状态下禁止剪切/复制选中文本，点击「显示」后才可复制）；
  请按本机账户权限保护工作区配置文件。已保存密码的 Askpass 路径只提交一次密码，不适用于多轮 OTP；留空密码时由 PTY 内的 OpenSSH 交互提示处理文本式键盘验证，应用不额外解析或保存这些响应。
- 串口控制台复用 SSH 面板的终端与连接 UI，固定 8N1、无流控，波特率 1–12000000；不做自动登录，不带 XMODEM/ZMODEM 文件传输；串口链路无法协商 VT100 窗口尺寸（普通 Linux 控制台初始 80×24），宽字符全屏应用显示以设备自身设置为准。
- 连接生命周期：全局连接栏支持连接、取消连接与断开；交互式 Shell 在收到可见远端输出后标记已连接，
  远程命令模式在进程就绪后标记，串口控制台在串口端口打开后立即标记已连接；取消连接会立即终止进程
  并提示「已取消 SSH 连接」或「已取消串口控制台连接」而不等待超时。
  通过端口菜单新建或选择 SSH/串口控制台配置时会先断开串口/网络连接；仅打开或聚焦 Dock SSH 面板不会断开当前连接。
- 字号与缩放：SSH 终端跟随全局等宽字体大小设置，动态测量字符宽度与行高并重排 PTY；窗口/侧栏尺寸
  变化同样触发缩放。
- 远程命令：原样作为一个参数交给 `ssh`，适合 `picocom` / `screen` / `minicom` / Shell；留空进入交互 Shell。
- 交互：侧栏双击已保存配置可直接发起 SSH 连接；终端支持拖选高亮、双击按空白分词（宽字符按终端单元格列对齐）、三击整行、选区复制
  （`Ctrl+Shift+C`，无选区时复制全部历史）、右键按是否存在选区复制/粘贴、`Ctrl+Shift+V` 粘贴、`Ctrl+Shift+X` 断开；
  `Shift+PageUp/PageDown` 历史翻页并显示「回到底部 · 历史 -N 行」悬浮入口；`Ctrl+Shift+F` 或顶栏「搜索」
  对完整滚动历史搜索并高亮跳转当前命中（支持 `re:` 正则与 `Aa` 大小写开关）；顶栏「导出」或 `Ctrl+Shift+S` 将完整滚动历史保存为 TXT；滚动回退保留最近 4000 行。
- 未覆盖：Sixel/Kitty 图形协议、终端鼠标上报、内嵌图片与多标签 SSH 会话；当前单 SSH 面板单会话。
- 进程：打开本地 PTY 并由会话析构负责 kill/wait 与线程回收；Windows 不加载控制台窗口。

## 平台与构建

### 已关闭：Linux clippy 的 `-D warnings` 缺口

2026-12-05 关闭：自动更新链路改为 `#[cfg(not(target_os = "linux"))]` 整体编译门控
（`crates/app/src/update/runtime.rs` 模块、`UpdatePhase`/`UpdateCheckResult`/`cached_check_result`、
状态栏更新图标与 `WorkbenchApp::update` 字段），Linux 不再产生更新相关的
dead_code。`.github/workflows/ci.yml` 的 `linux-deb` 已删除
`--exclude hardware-workbench-app`，与 Windows 作业同样执行
`cargo clippy --workspace --all-targets -- -D warnings`。

验证：按「把 `target_os = "linux"` 反转为假」的配方在本机复跑全 workspace clippy
（含 `--all-targets`），退出码 0；另在 WSL Ubuntu 实际执行
`cargo clippy --workspace --all-targets -- -D warnings` 与
`cargo test --workspace --all-targets`，均通过（33 个测试目标，0 失败）。

### Linux 死代码与豁免

`scripts/quality_metrics.rs --check` 直接禁止生产代码出现 `#[allow(`、`unwrap()`、`expect(`、
`panic!(`、`TODO`/`FIXME`，并限制单文件 ≤800 生产行、单函数 ≤80 行；旧 egui 壳里的
`lint_exemptions` 测试随迁移删除，当前没有独立豁免名单。

### 已关闭：串口权限错误的逐平台修法（`Serial` 臂）

2026-12-05 关闭：`translate_error` 的 `Serial(sp::Error)` 臂改为先读
`sp::ErrorKind`：`Io(PermissionDenied)` 走权限建议、`Io(NotFound)` 走设备不存在、
`NoDevice` 同时披露「不存在或已被占用」（Windows 后端把 `ERROR_ACCESS_DENIED` 与
设备不存在都折进这一 kind）。英文文案谓词只保留给其余 kind 兜底。

两条路径核实：serialport 4.9 的 POSIX 后端把 `EACCES` 映射为
`Io(PermissionDenied)`（`posix/error.rs`）；Windows 生产打开路径是
`windows_native::NativeSerialPort::open`（`CreateFileW` → `io::Error`），权限由
`Io(PermissionDenied)` 保留，不经过 serialport 的 `Serial` 臂。

验证：`serial_arm_reads_permission_from_the_typed_kind`、
`serial_arm_discloses_no_device_as_missing_or_busy`、
`serial_arm_reads_missing_device_from_the_typed_kind` 在 Windows 与 WSL Ubuntu 均通过。

## 依赖审计

### 已登记例外 E1：Linux 平台/辅助功能链的 `quick-xml 0.39.4`

- 状态：保留（上游依赖限制）。Owner：`hardware-workbench-app` + 依赖升级。关闭条件：
  gpui_platform / accesskit / zbus 升级到允许 `quick-xml >= 0.41` 的版本后重跑 `cargo audit`，
  O9 与本例外一起关闭。
- 2026-12-05 用 RustSec Advisory DB 本地快照审计：漏洞从 28 条降到 2 条；剩余两条
  都是 `quick-xml 0.39.4` 的 `RUSTSEC-2026-0194` / `RUSTSEC-2026-0195`（high，
  恶意 XML 导致的 DoS）。
  依赖链只在 Linux 构建编译：`gpui_platform 0.3 → gpui_platform_linux / ashpd 0.13 →
  wayland-scanner 0.31` 与 `accesskit_unix 0.22 → atspi 0.29 → zbus_xml 5.1.1 →
  quick-xml 0.39.4`。输入来自本机 Wayland 协议定义与 AT-SPI D-Bus，不是网络数据；
  Windows 包不包含该链。`zbus_xml` 5.x 与 wayland-scanner 0.31 的 semver 范围不允许
  `quick-xml 0.41`，升级需要 gpui_platform / accesskit 上游换代。
- 已清零的其余漏洞来自 `rustls 0.23.46`、`rustls-webpki 0.103.16`、
  `webpki-roots 1.0.10`、`url 2.5.9`、`webbrowser 1.2.2`、`quinn-proto 0.11.19`、
  `quinn-udp 0.5.16`、`zip 9.9.0`（`default-features = false, features = ["deflate"]`）、
  `event-listener 5.4.2`、`rustix 1.1.6`、`tokio 1.53.3` 等升级。
- 剩余 5 条是 `unmaintained` 警告（chrono / ttf-parser / zbus_names / zvariant /
  zvariant_derive），不是漏洞；`cargo audit` 退出码为 1 仅因上述 2 条 quick-xml。
- CI 已加入 `rustsec/audit-check@v2`（`.github/workflows/ci.yml`），只忽略 E1 的
  两条 advisory；其余新增漏洞会让作业变红。本地以同样两条 `--ignore` 验证退出码 0。
- 复现：`curl -L https://codeload.github.com/RustSec/advisory-db/tar.gz/refs/heads/main`
  解压后 `cargo audit --db <解压目录> --no-fetch --stale`。直接 `cargo audit` 在本
  环境会因 git 握手超时失败，故用 HTTPS 快照 + `--no-fetch`。

### `unsafe` 登记守卫

2026-12-20 随 GPUI 迁移恢复：`crates/app/tests/unsafe_allowlist.rs` 扫描 `crates/**/*.rs` 的测试前生产代码，
忽略注释与字符串，把每文件 `unsafe` 行数与 `EXPECTED` 对账；新增或消失都会变红。
当前登记 6 个文件、36 行：`transport/src/windows_native/{io,mod,probe,state}.rs`
（Windows Overlapped IO / 句柄封装）、`updater/src/helper.rs`（Windows FFI）与
`crates/app/src/app/window_chrome.rs`（自绘标题栏从最大化状态还原窗口，调用 `ShowWindow(SW_RESTORE)`）；
`crates/ui` 无 `unsafe`。`lua_host/src/sandbox.rs` 的 2 处仅位于测试代码，不计入。

## 测试

### 已关闭：场景 `ExpectNoTx` 窗口

2026-11-28 关闭：`ExpectNoTx` 只统计步骤开始之后发布的 TX；取消 fixture 改为永不自行结束的循环，
退出后发布 `scenario.stopped`，再用 80ms 缺席检查证明没有后续 TX。见
`.scratch/quality-10/issues/19-close-expect-no-tx.md`。

### 已关闭：`workspace.json` 备份

2026-11-28 关闭：`write_native_json` 在覆盖保存前把旧文件复制为 `workspace.json.backup`，
与 `tool_core::atomic_write_json` 的备份语义一致；`workspace_save_creates_backup_before_overwrite`
钉住首次不备份、覆盖产生旧内容。

### 已关闭：updater zip 越界条目

2026-11-28 关闭：`extract_zip` 与 `extract_zip_filtered` 对 `enclosed_name == None` 从 warn/skip
改为硬失败；`extract_zip_rejects_traversal_entries` 与
`extract_zip_filtered_rejects_traversal_entries` 钉住。

## 已关闭（2026-12-05）

### 已关闭：无 `log` logger sink

2026-12-05 关闭：`crates/app/src/app/logging.rs` 在 `main` 启动时安装按大小轮转的文件
logger（默认 `info`，环境变量 `HARDWARE_WORKBENCH_LOG` 可调），写入
`<用户数据目录>/logs/workbench.log`，单文件上限 4 MiB、保留一份 `.1` 备份。
GPUI 迁移后不再有每 5 秒的常驻性能诊断行；性能采集方式见
[performance.md](performance.md)。

### 已关闭：`vendor/egui_tiles/Cargo.toml` 不在 lint 豁免扫描

2026-12-05 关闭（历史）：旧 `lint_exemptions` 测试随 GPUI 切换移除；当前由
`scripts/quality_metrics.rs` 直接禁止生产代码 `#[allow]`。

### 已关闭：`LuaHostError::AlreadyRunning` 零生产者

2026-12-05 关闭：删除 `LuaHostError::AlreadyRunning` 与 `translate_error` 里对应的
死文案分支；`error_wording.rs` 的变体表改用真实 mlua 失败覆盖 `Lua` 臂，
动态细节按框架前缀断言（`exact: false`），不再维护永远到不了用户的句子。
验证：`cargo test -p tool-extension --test error_wording`、`cargo test -p tool-lua-host`。

