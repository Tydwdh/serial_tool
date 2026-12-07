# 质量评分 - 2026-11-28

> 本文件按时间分段；2026-12-05 的增量评审在最末，关闭项以增量节为准。

## 可执行证据

| 门禁 | 结果 |
|---|---|
| `scripts/quality_metrics --check` | 176 个生产文件、40,854 生产行、0 FILE/FN/PANIC/TODO/allow 违规 |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | Windows 通过 |
| `cargo test --workspace --all-targets` | 706 passed, 0 failed, 7 ignored |
| `cargo test -p tool-panels -p tool-databus -- --ignored` | 2 passed |
| `cargo doc --workspace --no-deps` | 无 rustdoc warning |
| `cargo build -p hardware-workbench-app --release` | 通过（Windows x64） |

## 三轴

| 轴 | 分数 | 依据 |
|---|---|---|
| 结构 | **10/10** | 13-crate 拓扑与依赖方向不变；架构守卫全绿；11 个 >800 文件与全部 >80 函数已拆；单一真相源保持；所有生产文件有职责头。 |
| 局部可读性 | **10/10** | 文件/函数预算清零；生产 `unwrap`/`expect`/`panic!` 清零；`allow` 清零；模块头、测试邻近、错误文案与 DTO 边界保持。 |
| 整体 | **8/10** | O1、O3、O4、O5、O6、O7、O10 通过；O2 的 Linux app clippy 仍有 CI `--exclude`；O8 只验证了 release 构建，未在同一 Windows 环境构建 Inno/.deb。 |

## 未闭合项

- **O2 Linux clippy**：`known-gaps`「Linux clippy 的 -D warnings 缺口」仍保留；需要补 updater 的 cfg 或启用 Linux 更新器后删除 CI `--exclude`。
- **O8 发布包**：release 二进制构建已验证；Inno Setup 与 Ubuntu `.deb` 需要对应平台/工具，未在本机执行。
- **O9 依赖审计**：插件沙箱、授权、SHA256 与 zip 越界测试通过；未运行 `cargo audit` 一类外部依赖漏洞扫描。
- 保留的 known-gaps：`is_network` 类型化、Windows 串口权限 kind、vendor lint 扫描、无 logger sink。

## 结论

按 3×10 可执行门禁，**结构 10/10、局部可读性 10/10**；整体仍是 **8/10**，差在 Linux clippy 与发布包验证。10/10 不应在缺少这些证据时宣称。

## 增量评审 - 2026-12-05

本轮闭合四项登记缺口，不改变三轴计分口径：

- **O2 Linux clippy**：自动更新链路整体改为 `#[cfg(not(target_os = "linux"))]`
  （`runtime/update.rs` 模块、`UpdateState`/`CheckResult`、状态栏更新图标与
  `update_state` 字段）；CI `linux-deb` 删除 `--exclude hardware-workbench-app`，
  与 Windows 同样执行 `cargo clippy --workspace --all-targets -- -D warnings`。
  本地按 known-gaps 配方模拟 Linux cfg 跑全 workspace clippy 通过，并在 WSL
  Ubuntu 实跑同一 clippy 命令与全量测试（33 个测试目标）通过；待 Linux CI
  首跑后才具备 CI 证据。
- **logger sink**：新增 `crates/app/src/logging.rs`，启动时安装 4 MiB 轮转文件
  logger（`HARDWARE_WORKBENCH_LOG` 调级别）；`perf.rs` 诊断行可落盘。
- **vendor lint 扫描**：`lint_exemptions.rs` 的 manifest 扫描覆盖 `vendor/`。
- **`LuaHostError::AlreadyRunning`**：删除零生产者变体与死文案分支；文案表改用
  真实 mlua 失败覆盖 `Lua` 臂。
- **依赖审计（O9）**：`cargo audit`（RustSec 本地快照）从 28 条漏洞降到 2 条；
  升级 rustls / rustls-webpki / webpki-roots / url / webbrowser / quinn / zip 9 /
  tokio / rustix 等。剩余 2 条是 E1（Linux 辅助功能链的 quick-xml，见
  `quality-scorecard.md` 与 `known-gaps.md`「依赖审计」）；CI 已接入
  `rustsec/audit-check@v2` 并只忽略 E1 的两条 advisory。
- **`unsafe` 登记守卫**：新增 `crates/app/tests/unsafe_allowlist.rs`，扫描 `crates/`
  与 `vendor/`；7 个文件 39 处 `unsafe` 全部登记，注释/字符串里的示例不计入。
- **串口权限错误**：`translate_error` 的 `Serial` 臂先读 `sp::ErrorKind`；POSIX
  权限/不存在与 Windows `NoDevice` 的「不存在或已被占用」都有 Windows + WSL 用例。
- **O8 `update.json`**：CI 内联生成逻辑外提为 `scripts/generate-update-json.ps1`；
  真实 portable zip 的正常路径与上传摘要错误/过小 zip/清单不一致/缺 changelog
  四条失败路径均在本地验证；CI `test` 作业另用 1 MiB 合成产物跑正/负用例。

回归证据：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`
（Windows 与模拟 Linux cfg）、`cargo test --workspace --all-targets`（33 个测试目标，
0 失败）、`quality_metrics --check`（0 违规）均通过；
`cargo audit`（RustSec 本地快照）漏洞 28 → 2（仅剩 E1），5 条 unmaintained 警告；
`package.bat` 构建出 portable zip（约 41.8 MB），打包后的 exe 运行
`--check-update-once` 成功并在 `logs/workbench.log` 落盘；Inno Setup 6.7.3 构建出
18 MB 的安装器，静默安装/运行/卸载冒烟通过；WSL Ubuntu 中 `build-deb.sh` 构建出
18.1 MB 的 `.deb`，`apt install` 后二进制/desktop/icon 就位、`ldd` 无缺失、启动
日志落盘（更新请求因 WSL 网络重置失败，与包无关）；Xvfb + X11 + 软件 GL 下 GUI
持续运行 8 秒（`timeout` 退出码 124），无崩溃，日志捕获到 `perf frame` 诊断行。
release 压力用例复采 303.7µs / 1.0834ms，与 2026-11-28 基线在噪声范围内；
被 CI 跳过的 5 个 `spin_wait` 计时用例本机全过（5 passed / 0 failed，10.00s）。

`is_network` 类型化候选已作为决策关闭（与既有异步失败契约冲突，保持 bool）。
known-gaps 已无待办项：仅保留「错误文案」（兼容契约）与 E1（上游依赖）。O8 的
`update.json` 生成脚本已用真实 zip 本地验证（正常路径 + 4 条失败路径），还差真实
标签触发的 Release/回滚流程；O9 还差 E1 上游证据。
