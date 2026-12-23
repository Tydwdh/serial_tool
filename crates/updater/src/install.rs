//! 更新包安装面：资源复制、更新目录定位与清理；zip 解压复用 `tool-download`。

use std::io;
use std::path::{Path, PathBuf};
use tool_download::is_unsafe_resource_extension;

pub use tool_download::{extract_zip, extract_zip_filtered};

/// 应用 exe 文件名（zip 内顶层）。
pub const APP_EXE_NAME: &str = "hardware-workbench-app.exe";

/// 返回更新工作目录：`%APPDATA%/HardwareWorkbench/update/`
pub fn update_dir() -> PathBuf {
    dirs_next::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HardwareWorkbench")
        .join("update")
}

/// 在解压后的目录中查找 exe。
pub(crate) fn find_exe_in_extracted(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join(APP_EXE_NAME);
    if direct.exists() {
        return Some(direct);
    }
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
}
