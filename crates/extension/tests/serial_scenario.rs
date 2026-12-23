//! 仓库内插件场景的自动回归：通过内存虚拟串口 + 真实 Lua 运行时验证 `gcode-sender`。

use std::path::Path;

use tool_extension::SerialPluginScenarioRunner;
use tool_testing::{SerialPluginScenario, TestStatus};

#[test]
fn bundled_gcode_sender_scenario_passes() {
    let plugins_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let scenario: SerialPluginScenario = serde_json::from_value(serde_json::json!({
        "name": "G-code 单条发送与校验握手",
        "plugin_id": "gcode-sender",
        "port": "TEST",
        "timeout_ms": 1000,
        "steps": [
            { "action": "execute", "command": "gcode-sender.send_single", "input": "G28" },
            { "action": "expect_tx", "text": "N0 M110 N0*125\n" },
            { "action": "rx", "text": "ok\n" },
            { "action": "expect_tx", "text": "N1 G28*18\n" },
            { "action": "rx", "text": "ok\n" },
            { "action": "expect_tx", "text": "N2 M2*35\n" },
            { "action": "rx", "text": "ok\n" },
            { "action": "expect_no_tx", "timeout_ms": 60 }
        ]
    }))
    .expect("内置场景 JSON 必须合法");

    let report = SerialPluginScenarioRunner::new()
        .run(&plugins_root, &scenario)
        .expect("场景运行器不应返回错误");

    let failed: Vec<&str> = report
        .cases
        .iter()
        .filter(|case| case.status != TestStatus::Passed)
        .map(|case| case.name.as_str())
        .collect();
    assert!(
        failed.is_empty(),
        "场景用例未通过：{failed:?}（完整报告：{report:#?}）"
    );
}
