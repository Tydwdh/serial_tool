# 质量评分 - 2026-11-28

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
| 整体 | **8/10** | O1、O3、O4、O6、O7、O10 通过；O2 的 Linux app clippy 仍有 CI `--exclude`；O5 的 AOCI 索引尚未在本机重生成；O8 只验证了 release 构建，未在同一 Windows 环境构建 Inno/.deb。 |

## 未闭合项

- **O2 Linux clippy**：`known-gaps`「Linux clippy 的 -D warnings 缺口」仍保留；需要补 updater 的 cfg 或启用 Linux 更新器后删除 CI `--exclude`。
- **O5 AOCI**：本会话没有 AOCI MCP/CLI 工具；`aoci.txt`/`aoci.code.txt` 尚未覆盖本轮新文档与新模块，cutover 后需重生成。
- **O8 发布包**：release 二进制构建已验证；Inno Setup 与 Ubuntu `.deb` 需要对应平台/工具，未在本机执行。
- **O9 依赖审计**：插件沙箱、授权、SHA256 与 zip 越界测试通过；未运行 `cargo audit` 一类外部依赖漏洞扫描。
- 保留的 known-gaps：`is_network` 类型化、Windows 串口权限 kind、vendor lint 扫描、无 logger sink。

## 结论

按 3×10 可执行门禁，**结构 10/10、局部可读性 10/10**；整体仍是 **8/10**，差在 Linux clippy、AOCI 重建与发布包验证。10/10 不应在缺少这些证据时宣称。
