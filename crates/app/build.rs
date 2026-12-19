//! Windows 可执行文件资源：嵌入应用图标与版本信息，使任务栏、快捷方式和文件属性显示正确图标与版本。

#[cfg(target_os = "windows")]
use std::env;
#[cfg(target_os = "windows")]
use std::fs;
#[cfg(target_os = "windows")]
use std::path::PathBuf;

fn main() {
    #[cfg(target_os = "windows")]
    embed_windows_resources();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let icon = manifest_dir.join("../../assets/app-icon.ico");
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
    let numeric_version = numeric_version(&version);

    let rc_path = out_dir.join("app-resources.rc");
    let rc = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
 FILEVERSION {ver}
 PRODUCTVERSION {ver}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "CompanyName", "Tydwdh"
   VALUE "FileDescription", "Hardware Workbench"
   VALUE "FileVersion", "{version}"
   VALUE "InternalName", "hardware-workbench-app"
   VALUE "OriginalFilename", "hardware-workbench-app.exe"
   VALUE "ProductName", "Hardware Workbench"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#,
        icon = icon.to_string_lossy().replace('\\', "\\\\"),
        ver = numeric_version,
        version = version,
    );
    if let Err(error) = fs::write(&rc_path, rc) {
        eprintln!("写入 Windows 资源脚本失败：{error}");
        std::process::exit(1);
    }
    println!("cargo:rerun-if-changed={}", icon.display());
    if let Err(error) = embed_resource::compile(&rc_path, embed_resource::NONE).manifest_optional()
    {
        eprintln!("嵌入 Windows 资源失败：{error}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "windows")]
fn numeric_version(version: &str) -> String {
    let mut parts: Vec<u16> = version
        .split('.')
        .take(4)
        .filter_map(|part| part.parse::<u16>().ok())
        .collect();
    while parts.len() < 4 {
        parts.push(0);
    }
    format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3])
}
