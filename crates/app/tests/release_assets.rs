//! 发布资产守卫：把「打包脚本必须带上字体与许可证」「Windows 卸载器必须清掉 GPUI 配置」
//! 「Linux 包必须声明 GPUI 运行库」钉成可回归测试，防止迁移后脚本与真实运行布局再次漂移。

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/app 之上应恰好两级到仓库根")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("读取 {} 失败：{error}", path.display()))
}

#[test]
fn bundled_fonts_are_shipped_by_every_package_channel() {
    let loader = read("crates/app/src/app/fonts.rs");
    let windows_package = read("package.bat");
    let linux_package = read("installer/linux/build-deb.sh");
    for font in ["JetBrainsMonoNerdFontMono-Regular.ttf", "NotoSansSC-VF.ttf"] {
        assert!(
            repo_root().join("assets").join(font).is_file(),
            "仓库缺少字体资产：{font}"
        );
        assert!(loader.contains(font), "字体加载器未注册随包字体：{font}");
        assert!(
            windows_package.contains(font),
            "Windows 便携包漏掉字体：{font}"
        );
        assert!(linux_package.contains(font), "Debian 包漏掉字体：{font}");
    }
}

#[test]
fn bundled_font_licenses_are_shipped_on_both_platforms() {
    let windows_package = read("package.bat");
    let linux_package = read("installer/linux/build-deb.sh");
    for license in ["FONT_LICENSES.md", "OFL-1.1.txt"] {
        assert!(
            repo_root().join("assets").join(license).is_file(),
            "仓库缺少字体许可证：{license}"
        );
        assert!(
            windows_package.contains(license),
            "Windows 便携包漏掉字体许可证：{license}"
        );
        assert!(
            linux_package.contains(license),
            "Debian 包漏掉字体许可证：{license}"
        );
    }
    assert!(
        linux_package.contains("THIRD_PARTY_NOTICES.md"),
        "Debian 包漏掉 THIRD_PARTY_NOTICES.md"
    );
    assert!(
        !windows_package.contains("egui_tiles"),
        "Windows 打包脚本仍引用已移除的 egui_tiles 许可证"
    );
}

#[test]
fn windows_uninstaller_removes_gpui_and_legacy_user_data() {
    let installer = read("installer/hardware-workbench-app.iss");
    for entry in [
        r#"{userappdata}\HardwareWorkbench\gpui-workspace.json"#,
        r#"{userappdata}\HardwareWorkbench\gpui-workspace.json.backup"#,
        r#"{userappdata}\HardwareWorkbench\gpui-workspace.instance.*.json"#,
        r#"{userappdata}\HardwareWorkbench\gpui-workspace.instance.*.lock"#,
        r#"{userappdata}\HardwareWorkbench\gpui-workspace.shared.lock"#,
        r#"{userappdata}\HardwareWorkbench\*.corrupt-*.backup"#,
        r#"{userappdata}\hardware-workbench"#,
        r#"{app}\plugins"#,
        r#"{app}\logs"#,
    ] {
        assert!(installer.contains(entry), "Windows 卸载器未清理：{entry}");
    }
}

#[test]
fn ci_toolchain_and_readme_match_workspace_msrv() {
    let manifest = read("Cargo.toml");
    let ci = read(".github/workflows/ci.yml");
    let readme = read("README.md");
    let version = manifest
        .lines()
        .find_map(|line| line.trim().strip_prefix("rust-version = "))
        .and_then(|value| value.trim_matches('"').split('"').next())
        .expect("根 Cargo.toml 必须声明 rust-version");
    let action = format!("dtolnay/rust-toolchain@{version}.0");
    assert!(
        ci.matches(&action).count() >= 2,
        "Windows/Linux CI 作业都应固定 Rust {version}.0"
    );
    assert!(
        readme.contains(&format!("Rust {version}+")),
        "README 环境要求应与 rust-version 一致"
    );
}

#[test]
fn windows_binary_embeds_icon_and_version_metadata() {
    let build_script = read("crates/app/build.rs");
    let manifest = read("crates/app/Cargo.toml");
    assert!(repo_root().join("assets/app-icon.ico").is_file());
    assert!(
        manifest.contains("embed-resource"),
        "缺少 Windows 资源构建依赖"
    );
    assert!(build_script.contains("app-icon.ico"));
    assert!(build_script.contains("1 VERSIONINFO"));
    assert!(build_script.contains("embed_resource::compile"));
}

#[test]
fn debian_control_declares_gpui_runtime_dependencies() {
    let control = read("installer/linux/control.in");
    for dependency in [
        "libgl1",
        "libudev1",
        "libx11-6",
        "libxcb1",
        "libxkbcommon0",
        "libxkbcommon-x11-0",
        "libwayland-client0",
        "libfontconfig1",
        "libfreetype6",
        "libvulkan1",
    ] {
        assert!(
            control.contains(dependency),
            "Debian 运行时依赖缺失：{dependency}"
        );
    }
    assert!(
        !control.contains("egui"),
        "Debian 包描述仍引用已移除的 egui 外壳"
    );
}
