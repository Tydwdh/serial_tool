# 性能诊断与固定压力用例

本页面向手工性能诊断与固定压力用例采集。CI 的结构性门禁见
[CI gate](#ci-gate)。

## 运行时诊断行

桌面端有一条每 5 秒输出一次的诊断行，采样窗口有界，诊断本身不会成为新的无界分配路径。

### 桌面端

由 `crates/app/src/perf.rs` 输出，经 `log::info!`（`perf.rs:181`）。采样窗口
`SAMPLE_CAPACITY = 2048`（`perf.rs:5`）。字段：

- frame p50 / p95 / p99（ms）；
- rx / tx 字节每秒，发布事件每秒；
- Terminal / Log 的 ingest 与 render 采样；
- DataBus 平均发布耗时、subscriber backlog 事件数 / 字节数与 drop 数；
- plugin 回调与 Chart 渲染采样。

录制/回放已删除，不再有 Recorder backlog 字段。启动时安装的文件 logger
（`crates/app/src/logging.rs`）把诊断行写入 `<用户数据目录>/logs/workbench.log`，
单文件上限 4 MiB、保留一份 `.1` 备份；级别由环境变量
`HARDWARE_WORKBENCH_LOG` 控制（诊断行在默认的 `info` 级；设为 `warn` 可关闭）。

## 固定压力用例

两条 `#[ignore]` 压力用例，从仓库根以 release 采集，将打印输出作为改动前后的记录：

```text
cargo test -p tool-panels --release pressure_50k_rows_stays_indexed -- --ignored --nocapture
cargo test -p tool-databus --release pressure_3mbps_rx_publish_and_drain -- --ignored --nocapture
```

| 用例 | 位置 | 覆盖内容 |
| --- | --- | --- |
| `pressure_50k_rows_stays_indexed` | `crates/panels/src/virtual_list.rs:360` | 50k 变高行建立虚拟行索引，按视口 + overscan 查询可见区间，断言窗口覆盖视口 |
| `pressure_3mbps_rx_publish_and_drain` | `crates/databus/src/lib.rs:754` | 向 `transport.serial.rx` 发布 1,000 条 375 字节事件，断言无损订阅收满并全部 drain |

两条用例的断言是结构性的（行索引保持完整、无损订阅不丢事件），不是计时，所以不受
运行机器快慢影响。

### 2026-11-28 release 基线

Windows x64、`--release`、本机采集（数值仅作改动前后对照，不是跨机器门槛）：

| 用例 | 结果 |
| --- | --- |
| `pressure_50k_rows_stays_indexed` | 50,000 行、visited=6,939、total_height=847,056、elapsed=298.1µs |
| `pressure_3mbps_rx_publish_and_drain` | 1,000 events、375,000 bytes、queued=drained=1,000、elapsed=1.0603ms、publish=475,300ns |

### 2026-12-05 release 基线

同一 Windows x64 机器、`--release` 复采；本轮只升级了依赖（rustls/zip/tokio 等）与
增加日志 sink，未触碰这两条路径，数值在噪声范围内：

| 用例 | 结果 |
| --- | --- |
| `pressure_50k_rows_stays_indexed` | 50,000 行、visited=6,939、total_height=847,056、elapsed=303.7µs |
| `pressure_3mbps_rx_publish_and_drain` | 1,000 events、375,000 bytes、queued=drained=1,000、elapsed=1.0834ms、publish=502,200ns |

### 运行时诊断行落盘验证（2026-12-05）

WSL Ubuntu + Xvfb + X11 + 软件 GL 下实跑 8 秒，文件 logger 捕获到两条 `perf frame`
诊断行，例如：

```text
2026-12-05 15:59:39.768 [INFO ] hardware_workbench_app::perf: perf frame p50/p95/p99=0.24/7.47/24.02ms rx=0B/s tx=0B/s events=0/s databus=0.000ms term_ingest=0/0.00ms term_render=0.04ms log_ingest=0/0.00ms log_render=0.00ms subscriber=0/0B drop=0 plugin=0.01ms chart=0.00ms
```

这确认了「诊断行不再被丢弃」：`log::info!` 经 `logging.rs` 的 logger 写入
`<用户数据目录>/logs/workbench.log`。

除固定用例外，组合场景（Terminal + Chart + 插件）、最小化 / 恢复场景与长
无换行输入场景的运行时诊断行应单独采集。

## CI gate

`.github/workflows/ci.yml` 的 `test` job 运行压力门禁：

```text
cargo test -p tool-panels -p tool-databus -- --ignored
```

只选取这两个 crate，避免把 `crates/app` 中依赖安静调度、故意 `#[ignore]` 的计时测试
拉进 CI。上面的 `--release --nocapture` 版本仍只用于采集 before / after 数值。

## 手动计时测试

`crates/app/src/runtime/timing.rs` 中的 5 个计时测试保持 `#[ignore]`
（`timing.rs:101,112,123,134,145`），原因统一为「需要安静的本地机器，CI runner 的亚毫秒
级调度不稳定」，只在本地安静机器上手动运行：

```text
cargo test -p hardware-workbench-app spin_wait -- --ignored --nocapture
```

2026-12-05 本机 Windows x64 运行结果：5 passed / 0 failed（10.00s）。

## 采集记录模板

每次性能重构附带一次采集，按以下字段记录：

```text
scenario:
build:
before:
after:
notes:
```
