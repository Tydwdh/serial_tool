//! 更新包安装面：zip 解压、资源复制与更新目录清理。
//!
//! 输入：已校验的 zip 路径、解压目录、目标安装目录。
//! 输出：落盘的文件；`extract_zip*` 遇到越界条目硬失败，不跳过。
//! 不变量：任何落盘的资源都不得是可被 Windows 侧加载的可执行扩展名；
//! exe 本体只由 `pending` 的替换流程处理。

use std::io;
use std::path::{Path, PathBuf};

/// 应用 exe 文件名（zip 内顶层）。
pub const APP_EXE_NAME: &str = "hardware-workbench-app.exe";

/// 返回更新工作目录：`%APPDATA%/HardwareWorkbench/update/`
pub fn update_dir() -> PathBuf {
    dirs_next::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HardwareWorkbench")
        .join("update")
}

/// 解压 zip 文件到指定目录。
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开 zip 失败：{e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取 zip 失败：{e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 zip 条目 {i} 失败：{e}"))?;

        let out_path = match entry.enclosed_name() {
            Some(path) => dest.join(path),
            None => {
                // An update package is a trusted artifact; a traversal entry is a
                // tampering signal, not a file to silently skip.
                return Err(format!(
                    "zip 条目越界：{:?}（目标 {}）",
                    entry.name(),
                    dest.display()
                ));
            }
        };

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("创建目录 {} 失败：{e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建父目录 {} 失败：{e}", parent.display()))?;
            }
            let mut outfile = std::fs::File::create(&out_path)
                .map_err(|e| format!("创建文件 {} 失败：{e}", out_path.display()))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("写入文件 {} 失败：{e}", out_path.display()))?;
        }
    }
    Ok(())
}

/// 解压 zip 并在落盘前拒绝危险可执行扩展名（纵深防御）。
///
/// 与 [`extract_zip`] 的区别：每个文件写入前调用 `is_unsafe_resource_extension`，
/// 防止 zip 投递 dll/exe 等可被侧加载的文件。供 marketplace 安装第三方插件时复用。
pub fn extract_zip_filtered(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开 zip 失败：{e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取 zip 失败：{e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 zip 条目 {i} 失败：{e}"))?;

        let out_path = match entry.enclosed_name() {
            Some(path) => dest.join(path),
            None => {
                // Third-party plugin packages get the same rule: traversal is a
                // hard failure, not a partial install.
                return Err(format!(
                    "zip 条目越界：{:?}（目标 {}）",
                    entry.name(),
                    dest.display()
                ));
            }
        };

        if !entry.is_dir() && is_unsafe_resource_extension(&out_path) {
            log::warn!(
                "updater: 解压时跳过可疑可执行文件 {}（扩展名被拒）",
                out_path.display()
            );
            continue;
        }

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("创建目录 {} 失败：{e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建父目录 {} 失败：{e}", parent.display()))?;
            }
            let mut outfile = std::fs::File::create(&out_path)
                .map_err(|e| format!("创建文件 {} 失败：{e}", out_path.display()))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("写入文件 {} 失败：{e}", out_path.display()))?;
        }
    }
    Ok(())
}

/// 在解压后的目录中查找 exe。
pub(crate) fn find_exe_in_extracted(dir: &Path) -> Option<PathBuf> {
    // 直接在根目录查找
    let direct = dir.join(APP_EXE_NAME);
    if direct.exists() {
        return Some(direct);
    }
    // 在子目录中查找（zip 可能包含顶层目录）
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let subdir = entry.path();
        let candidate = subdir.join(APP_EXE_NAME);
        (subdir.is_dir() && candidate.exists()).then_some(candidate)
    })
}

/// 从解压目录复制更新的资源文件到安装目录。
pub(crate) fn copy_updated_resources(src_dir: &Path, dest_dir: &Path) {
    let resource_root = if src_dir.join(APP_EXE_NAME).exists() {
        src_dir.to_path_buf()
    } else if let Ok(entries) = std::fs::read_dir(src_dir) {
        entries
            .flatten()
            .find_map(|entry| {
                let subdir = entry.path();
                (subdir.is_dir() && subdir.join(APP_EXE_NAME).exists()).then_some(subdir)
            })
            .unwrap_or_else(|| src_dir.to_path_buf())
    } else {
        src_dir.to_path_buf()
    };

    if let Ok(entries) = std::fs::read_dir(&resource_root) {
        for entry in entries.flatten() {
            let src_path = entry.path();
            let file_name = src_path.file_name().unwrap_or_default();
            if file_name == APP_EXE_NAME || file_name == "logs" || file_name == "extract_tmp" {
                continue;
            }
            // 安全：拒绝可执行扩展名，防止 DLL 侧加载植入（version.dll/winhttp.dll 等）。
            // exe 本身由 helper 替换流程处理，不在此处复制。
            if is_unsafe_resource_extension(&src_path) {
                log::warn!(
                    "updater: 跳过可疑可执行资源 {}（扩展名被拒）",
                    src_path.display()
                );
                continue;
            }
            let dest_path = dest_dir.join(file_name);
            if src_path.is_dir() {
                let _ = copy_dir_recursive(&src_path, &dest_path);
            } else {
                let _ = std::fs::copy(&src_path, &dest_path);
            }
        }
    }
}

/// 判断文件扩展名是否为不应通过更新 zip 投递的可执行类型。
///
/// Windows DLL 搜索顺序优先应用目录，若放行 .dll 等可被侧加载。
/// 根本解是二进制签名校验；此处为纵深防御。
fn is_unsafe_resource_extension(path: &Path) -> bool {
    // 无扩展名 / 非 UTF-8 扩展名 ⇒ 空串：不落在下面任何一类里，按原逻辑放行。
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        // 原生可执行映像 / 驱动
        "dll" | "exe" | "sys" | "cpl" | "ocx" | "drv" | "scr" | "com" | "pif"
        // 脚本宿主（WSH / mshta）可加载执行
        | "bat" | "cmd" | "ps1" | "vbs" | "hta" | "js" | "jse" | "wsf" | "wsh"
        // 快捷方式 / URL 文件可侧加载
        | "lnk" | "url" | "scf"
    )
}

/// 递归复制目录。
fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), io::Error> {
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dest_path)?;
        } else {
            // 安全：递归复制同样拒绝可执行扩展名，防止把 dll 藏在子目录绕过拦截。
            if is_unsafe_resource_extension(&src_path) {
                log::warn!(
                    "updater: 跳过可疑可执行资源 {}（扩展名被拒）",
                    src_path.display()
                );
                continue;
            }
            std::fs::copy(&src_path, &dest_path)?;
        }
    }
    Ok(())
}

/// 清理更新目录中的所有文件。
pub(crate) fn cleanup_update_dir() {
    let dir = update_dir();
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn write_traversal_zip(path: &Path) {
        let file = std::fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("../escaped.txt", options).unwrap();
        writer.write_all(b"escaped").unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn extract_zip_rejects_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("traversal.zip");
        let dest = dir.path().join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        write_traversal_zip(&zip_path);

        let error = extract_zip(&zip_path, &dest).unwrap_err();
        assert!(error.contains("越界"), "{error}");
        assert!(!dir.path().join("escaped.txt").exists());
    }

    #[test]
    fn extract_zip_filtered_rejects_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("traversal.zip");
        let dest = dir.path().join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        write_traversal_zip(&zip_path);

        let error = extract_zip_filtered(&zip_path, &dest).unwrap_err();
        assert!(error.contains("越界"), "{error}");
        assert!(!dir.path().join("escaped.txt").exists());
    }

    #[test]
    fn update_dir_under_config() {
        let dir = update_dir();
        assert!(dir.to_string_lossy().contains("HardwareWorkbench"));
        assert!(dir.to_string_lossy().contains("update"));
    }

    #[test]
    fn find_exe_in_extracted_direct() {
        let dir = tempfile::tempdir().unwrap();
        let exe_path = dir.path().join(APP_EXE_NAME);
        std::fs::write(&exe_path, b"fake exe").unwrap();
        assert_eq!(find_exe_in_extracted(dir.path()), Some(exe_path));
    }

    #[test]
    fn find_exe_in_extracted_subdir() {
        let dir = tempfile::tempdir().unwrap();
        let subdir = dir.path().join("hardware-workbench-app");
        std::fs::create_dir_all(&subdir).unwrap();
        let exe_path = subdir.join(APP_EXE_NAME);
        std::fs::write(&exe_path, b"fake exe").unwrap();
        assert_eq!(find_exe_in_extracted(dir.path()), Some(exe_path));
    }

    #[test]
    fn find_exe_in_extracted_not_found() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("other.txt"), b"not an exe").unwrap();
        assert_eq!(find_exe_in_extracted(dir.path()), None);
    }

    // ── #15: 资源扩展名过滤 ──
    #[test]
    fn is_unsafe_resource_extension_flags_executables() {
        assert!(is_unsafe_resource_extension(Path::new("version.dll")));
        assert!(is_unsafe_resource_extension(Path::new("winhttp.DLL")));
        assert!(is_unsafe_resource_extension(Path::new("evil.exe")));
        assert!(is_unsafe_resource_extension(Path::new("evil.SYS")));
        assert!(is_unsafe_resource_extension(Path::new("run.bat")));
    }

    #[test]
    fn is_unsafe_resource_extension_allows_safe() {
        assert!(!is_unsafe_resource_extension(Path::new("assets/icon.png")));
        assert!(!is_unsafe_resource_extension(Path::new("config.json")));
        assert!(!is_unsafe_resource_extension(Path::new("README")));
        assert!(!is_unsafe_resource_extension(Path::new("font.ttf")));
    }
}
