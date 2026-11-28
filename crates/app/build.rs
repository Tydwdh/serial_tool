#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 插件和主题不是 Rust 源码，但它们会被复制到 exe 旁边并在运行时加载。
    // 声明目录依赖，避免只改 Lua/manifest 后 target/<profile>/plugins 仍停留在旧版本。
    println!("cargo:rerun-if-changed=../../plugins");
    println!("cargo:rerun-if-changed=../../assets/themes");

    let mut resource = winresource::WindowsResource::new();
    if let Some(rc_path) = find_rc_exe() {
        println!("cargo:rerun-if-env-changed=PATH");
        println!("cargo:rerun-if-env-changed=RC_PATH");
        unsafe {
            std::env::set_var("RC_PATH", rc_path);
        }
    }
    resource.set_icon("../../assets/app-icon.ico");
    resource.set("FileDescription", "Hardware Workbench");
    resource.set("ProductName", "Hardware Workbench");
    resource.set("CompanyName", "Tydwdh");
    resource.set("OriginalFilename", "hardware-workbench-app.exe");
    resource.set("LegalCopyright", "Copyright (c) 2026 Tydwdh");

    resource.compile()?;

    // 将项目 plugins/ 目录复制到输出目录，确保 exe 旁有最新的插件脚本。
    sync_plugins();
    sync_themes();
    Ok(())
}

#[cfg(windows)]
fn sync_themes() {
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    let target_dir = out_dir
        .ancestors()
        .nth(4)
        .unwrap_or_else(|| std::path::Path::new("../../target"));
    let src = std::path::Path::new("../../assets/themes");
    if src.exists() {
        let _ = copy_dir(src, &target_dir.join(profile).join("themes"));
    }
}

#[cfg(windows)]
fn sync_plugins() {
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    // OUT_DIR 在 target/<profile>/build/<crate>-<hash>/out/
    // ancestor 0=out, 1=<hash>, 2=build, 3=<crate>, 4=target
    let target_dir = out_dir
        .ancestors()
        .nth(4)
        .unwrap_or_else(|| std::path::Path::new("../../target"));
    let dest = target_dir.join(&profile).join("plugins");
    let src = std::path::Path::new("../../plugins");
    if !src.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dest);
    // 简单递归复制
    if let Err(e) = copy_dir(src, &dest) {
        println!("cargo:warning=复制 plugins 目录失败: {e}");
    }
}

#[cfg(windows)]
fn copy_dir(src: &std::path::Path, dest: &std::path::Path) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        let dest_path = dest.join(name);
        if path.is_dir() {
            std::fs::create_dir_all(&dest_path)?;
            copy_dir(&path, &dest_path)?;
        } else {
            std::fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn find_rc_exe() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("RC_PATH") {
        let path = std::path::PathBuf::from(path);
        if path.exists() {
            return Some(path);
        }
    }

    if let Some(path) = find_on_path("rc.exe") {
        return Some(path);
    }

    let arch_dir = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
        "x86"
    } else {
        "x64"
    };

    for root in windows_kit_roots() {
        let bin = root.join("bin");
        let direct = bin.join(arch_dir).join("rc.exe");
        if direct.exists() {
            return Some(direct);
        }

        let mut versioned = match std::fs::read_dir(&bin) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().join(arch_dir).join("rc.exe"))
                .filter(|path| path.exists())
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        };
        versioned.sort();
        if let Some(path) = versioned.pop() {
            return Some(path);
        }
    }

    None
}

#[cfg(windows)]
fn find_on_path(file_name: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(file_name))
        .find(|path| path.exists())
}

#[cfg(windows)]
fn windows_kit_roots() -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Some(program_files_x86) = std::env::var_os("ProgramFiles(x86)") {
        roots.push(std::path::PathBuf::from(program_files_x86).join("Windows Kits\\10"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        roots.push(std::path::PathBuf::from(program_files).join("Windows Kits\\10"));
    }
    roots
}

#[cfg(not(windows))]
fn main() {}
