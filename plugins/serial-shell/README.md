# 串口 Shell 插件

通过 USB-UART 登录打印机/主机的 **Linux 控制台**，由两个插件面板组成：

- **串口 Shell · 文件**：连接、文件浏览/编辑、打印控制
- **串口 Shell · 控制台**：原生交互终端（滚动缓冲、输入行、历史、清空）

功能：

- 浏览、读取、编辑打印机上的 `printer.cfg` / gcode / 日志
- 新建/重命名/删除文件与目录
- 从 `gcodes` 目录发起打印、暂停/继续/取消
- 发送区工具栏的「Shell 执行」把当前输入交给控制台执行，输出进入终端面板

它不是 G-code 发送器：串口另一头必须是 Linux 登录控制台（`login:` / `Password:` / `#` 或 `$` 提示符）。Marlin/Klipper MCU 串口没有文件系统，插件会报告首屏并停止。

## 安装

把整个目录放到应用的插件目录，然后在「插件」页刷新并启用：

| 平台 | 目录 |
|---|---|
| Windows | `%APPDATA%\HardwareWorkbench\plugins\serial-shell\` |
| Linux | `~/.local/share/HardwareWorkbench/plugins/serial-shell/` |

目录里应有 `plugin.json` 与 `main.lua`。

## 使用

1. 打开「串口 Shell · 文件」面板，在顶部填写：
   - **端口**：例如 `COM4`（下拉会列出串口；应用未打开时由插件打开）
   - **波特率**：K2 常用 `3000000`
   - **用户名**：`root`
   - **密码**：控制台密码；已经登录过的会话可以留空
2. 点 **连接**。成功后状态变绿，文件列表自动列当前根目录；**断开**关闭插件打开的端口。
3. 文件区：
   - 选根目录/子目录，点「刷新」或「上一级」；
   - 在文件列表里选中，点「打开 / 进入」；`logs/` 自动按末尾读取并只读；
   - 修改内容后点「保存」；
   - 「打印当前 gcode」只对 `gcodes` 下的 `.gcode` 生效；暂停/继续/取消在打印机本机 POST Moonraker；
   - 「新名称」配合新建文件/目录、重命名；删除需要再点一次确认（目录是 `rm -rf`）。
4. **串口 Shell · 控制台**：
   - 在底部输入行输入命令，Enter 执行；↑/↓ 调历史，右侧「清空」清屏；
   - 只显示命令 + 清洗后的输出，不显示串口回显/哨兵；ANSI 颜色码会剥离；
   - 发送区工具栏的 **Shell 执行** 也会把发送区内容送进这个终端。

> 用户名/密码只在本次连接表单里，不写入插件配置；密码会经 `ui.form.action` 进入总线，拥有 `bus` 权限的其它插件可读。

打印在打印机本机执行：

```sh
wget -q -O - --post-data='{"filename":"..."}' \
  --header='Content-Type: application/json' \
  http://127.0.0.1:7125/printer/print/start
```

暂停/继续/取消同理 POST `/printer/print/pause|resume|cancel`。`moonraker_url` 可在插件设置里改；默认是打印机本机的 `127.0.0.1:7125`。

## 依赖

- 桌面端（native）。浏览器端没有 Web Serial 控制台会话，`ctx.shell` 不存在。
- 目标机只需要 BusyBox 级别的 `ls` / `xxd` / `printf` / `wget` / `mv` / `rm` / `mkdir`：
  **不依赖 Python、base64 或 UDS**。真实 K2（MIPS，3M 串口）已按此路径验证。
- 插件声明 `serial` 权限；`ctx.shell` 由该权限安装，没有新增权限枚举。

## 安全与限制

- 登录控制台 = 以该用户执行任意命令。只在你信任的串口设备上使用。
- 插件不把密码写入插件配置；每次连接表单里输入的密码只用于本次 `ctx.shell.open`。
- 编辑器是纯文本 textarea，没有语法高亮；**可编辑文件上限 32KB**，超过上限会截断并只读；`ctx.shell.write_file` 本身上限 512KB，插件主动收窄到 32KB 以避免 egui 大文本输入卡顿。
- 日志按**末尾 256KB** 读取；文档区在只读时使用按行虚拟化，只渲染视口内的行，滚动大日志不会整段 layout。
- 发送区输入框仍是 egui TextEdit；超长 G-code 建议用文件发送/打印，不要把几 MB 文本粘进输入框。
- `exec` 不支持 `vi` / `top` / `menuconfig` 等交互式程序：它等待命令结束，超时后串口状态可能不可预测。
- 写配置后通常需要重启 Klipper（`RESTART` / `FIRMWARE_RESTART`），插件不会自动重启。
- 二进制文件按 UTF-8 有损显示，不适合当十六进制编辑器使用。

## 测试

插件逻辑有独立的 Lua 用例（mock `ctx`，不碰硬件）：

```powershell
cargo test -p tool-lua-host bundled_serial_shell_lua_tests
cargo test -p tool-extension --test bundled_plugins
```

`ctx.shell` 本身在 `crates/lua_host/src/api/shell.rs` 里有虚拟串口端到端用例；真实 COM4/3M K2 控制台已验证登录、列目录、读配置、写含 NUL 的临时文件并读回。
