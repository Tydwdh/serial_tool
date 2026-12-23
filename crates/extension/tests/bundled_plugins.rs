//! 仓库内 `plugins/*/plugin.json` 的发现期校验与内置插件启用回归。

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use tool_extension::manifest::PluginManifest;

#[test]
fn bundled_plugin_manifests_parse_and_validate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut checked = 0usize;

    for entry in fs::read_dir(&root).expect("读取 plugins 目录失败") {
        let dir = entry.expect("读取 plugins 子目录失败").path();
        if !dir.is_dir() {
            continue;
        }
        let manifest_path = dir.join("plugin.json");
        if !manifest_path.exists() {
            continue;
        }

        let text = fs::read_to_string(&manifest_path)
            .unwrap_or_else(|error| panic!("读取 {} 失败：{error}", manifest_path.display()));
        let manifest: PluginManifest = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("解析 {} 失败：{error}", manifest_path.display()));
        if let Err(errors) = manifest.validate() {
            panic!(
                "{} 校验失败：\n{}",
                manifest_path.display(),
                errors.join("\n")
            );
        }

        let main = dir.join(manifest.live_main());
        assert!(
            main.is_file(),
            "{} 声明的入口 {} 不存在",
            manifest_path.display(),
            manifest.live_main()
        );
        checked += 1;
    }

    assert!(checked >= 1, "plugins/ 下没有找到任何清单");
}

#[test]
fn gcode_sender_plugin_enables_and_registers_commands_without_lua_errors() {
    use tool_databus::DataBus;
    use tool_extension::PluginManager;
    use tool_transport::TransportManager;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let bus = DataBus::new();
    let transport = TransportManager::new(bus.clone());
    let mut manager = PluginManager::new(bus, transport);
    manager.discover_roots([root]).expect("扫描 plugins/");
    manager
        .enable("gcode-sender")
        .expect("启用 gcode-sender 插件");

    let expected = [
        "gcode-sender.send_file",
        "gcode-sender.send_single",
        "gcode-sender.pause",
        "gcode-sender.cancel",
    ];
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut registered = Vec::new();
    while Instant::now() < deadline {
        manager.process_pending();
        if let Some(summary) = manager
            .summaries()
            .into_iter()
            .find(|summary| summary.id == "gcode-sender")
        {
            registered = summary.registered_commands;
            if expected
                .iter()
                .all(|command| registered.iter().any(|item| item == command))
            {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    for command in expected {
        assert!(
            registered.iter().any(|item| item == command),
            "gcode-sender 应注册命令 {command}，实际已注册：{registered:?}"
        );
    }

    let errors: Vec<_> = manager
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.plugin_id.as_deref() == Some("gcode-sender"))
        .collect();
    assert!(errors.is_empty(), "gcode-sender 不应产生诊断：{errors:#?}");

    manager
        .disable("gcode-sender")
        .expect("停用 gcode-sender 插件");
}
