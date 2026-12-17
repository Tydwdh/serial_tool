//! 仓库内 `plugins/*/plugin.json` 的发现期校验。
//!
//! 应用启动时 `PluginManager::scan_roots` 会把清单错误折成诊断，只有真正打开插件页
//! 才会看到；CI 里没有这条路径。这个用例把同一份 `PluginManifest::validate()` 搬到
//! 测试里，保证提交进仓库的示例/内置插件至少能通过解析与白名单校验。

use std::fs;
use std::path::Path;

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

        for panel in &manifest.contributes.panels {
            assert!(
                !panel.id.trim().is_empty(),
                "{} 含空面板 id",
                manifest_path.display()
            );
        }
        checked += 1;
    }

    assert!(checked >= 1, "plugins/ 下没有找到任何清单");
}

#[test]
fn serial_shell_plugin_enables_without_lua_errors() {
    use tool_databus::{DataBus, TopicFilter};
    use tool_extension::PluginManager;
    use tool_transport::TransportManager;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let bus = DataBus::new();
    let panels = bus.subscribe(TopicFilter::exact(tool_core::topics::UI_PANEL_CREATE));
    let transport = TransportManager::new(bus.clone());
    let mut manager = PluginManager::new(bus, transport);
    manager.discover_roots([root]).expect("扫描 plugins/");
    manager
        .enable("serial-shell")
        .expect("启用 serial-shell 插件");

    let created = panels.drain();
    assert_eq!(created.len(), 2, "serial-shell 应声明文件 + 控制台两个面板");
    let forms: Vec<&serde_json::Value> = created
        .iter()
        .filter_map(|event| match &event.payload {
            tool_core::Payload::Json(value)
                if value.get("kind").and_then(|kind| kind.as_str()) == Some("form") =>
            {
                Some(value)
            }
            _ => None,
        })
        .collect();
    let file_form = forms
        .iter()
        .find(|value| value.get("id").and_then(|id| id.as_str()) == Some("serial-shell.workspace"))
        .expect("文件面板");
    let fields = file_form
        .get("fields")
        .and_then(|fields| fields.as_array())
        .expect("表单字段");
    assert!(
        fields.iter().any(|field| {
            field.get("id").and_then(|id| id.as_str()) == Some("files")
                && field.get("kind").and_then(|kind| kind.as_str()) == Some("list")
        }),
        "文件列表应使用 list 字段"
    );
    let console_panel = created
        .iter()
        .find_map(|event| match &event.payload {
            tool_core::Payload::Json(value)
                if value.get("id").and_then(|id| id.as_str()) == Some("serial-shell.console")
                    && value.get("kind").and_then(|kind| kind.as_str()) == Some("terminal") =>
            {
                Some(value)
            }
            _ => None,
        })
        .expect("控制台终端面板");
    assert_eq!(
        console_panel
            .get("prompt")
            .and_then(|prompt| prompt.as_str()),
        Some("#")
    );

    manager
        .disable("serial-shell")
        .expect("停用 serial-shell 插件");
}
