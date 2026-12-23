//! zip 安全解压：路径穿越硬失败与可执行资源扩展名过滤。
//!
//! 输入：已落盘的 zip 文件路径与目标解压目录。
//! 输出：解压后的目录内容；遇到路径穿越条目一律硬失败并终止。

use std::io;
use std::path::Path;

fn extract_zip_inner(zip_path: &Path, dest: &Path, filter_unsafe: bool) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开 zip 失败：{e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("读取 zip 失败：{e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 zip 条目 {i} 失败：{e}"))?;

        let Some(enclosed) = entry.enclosed_name() else {
            return Err(format!(
                "zip 条目越界：{:?}（目标 {}）",
                entry.name(),
                dest.display()
            ));
        };
        let out_path = dest.join(enclosed);

        if filter_unsafe && !entry.is_dir() && is_unsafe_resource_extension(&out_path) {
            log::warn!(
                "download: 解压时跳过可疑可执行文件 {}（扩展名被拒）",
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

/// 解压 zip 文件到指定目录；遇到路径穿越条目直接硬失败。
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    extract_zip_inner(zip_path, dest, false)
}

/// 解压 zip 并在落盘前拒绝危险可执行扩展名（纵深防御，供插件市场安装复用）。
pub fn extract_zip_filtered(zip_path: &Path, dest: &Path) -> Result<(), String> {
    extract_zip_inner(zip_path, dest, true)
}

/// 判断文件扩展名是否为不应通过资源/插件 zip 投递的可执行类型。
pub fn is_unsafe_resource_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "dll"
            | "exe"
            | "sys"
            | "cpl"
            | "ocx"
            | "drv"
            | "scr"
            | "com"
            | "pif"
            | "bat"
            | "cmd"
            | "ps1"
            | "vbs"
            | "hta"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "lnk"
            | "url"
            | "scf"
    )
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
