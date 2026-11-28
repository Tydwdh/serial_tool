//! 待更新标记与启动时替换。
//!
//! 输入：`update.json` 标记、已下载的 zip、当前 exe 路径。
//! 输出：应用结果（`true` = 已替换，需重启）与清理后的 update 目录。
//! 不变量：只接受 SHA256 与标记一致的 zip；解压临时目录必须被清理；替换失败恢复备份。

use crate::download::{downloaded_zip_path, sha256_file};
use crate::install::{
    cleanup_update_dir, copy_updated_resources, extract_zip, find_exe_in_extracted, update_dir,
};
use crate::unix_now_ms;
use crate::update_info::is_newer_version;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 待更新标记文件，存储在 update 目录下。
#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateManifest {
    /// 待更新版本号
    pub version: String,
    /// 下载的 zip 文件的 SHA256
    pub sha256: String,
    /// 下载完成时间（Unix 时间戳，毫秒）
    pub downloaded_at: u64,
}

/// 返回待更新标记文件路径。
pub fn update_manifest_path() -> PathBuf {
    update_dir().join("update.json")
}

/// 启动时检查并应用待更新。
///
/// 返回 `Ok(true)` 表示已应用更新，调用方应重启自身后退出。
/// 返回 `Ok(false)` 表示无待更新。
/// 返回 `Err` 表示替换过程出错（不应阻止正常启动）。
pub fn apply_pending_update(exe_path: &Path) -> Result<bool, String> {
    apply_pending_update_impl(exe_path, Some(env!("CARGO_PKG_VERSION")))
}

fn load_pending_manifest() -> Result<Option<UpdateManifest>, String> {
    let manifest_path = update_manifest_path();
    if !manifest_path.exists() {
        return Ok(None);
    }

    // 读取标记
    let manifest_data = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("读取 update.json 失败：{e}"))?;
    let manifest: UpdateManifest =
        serde_json::from_str(&manifest_data).map_err(|e| format!("解析 update.json 失败：{e}"))?;
    Ok(Some(manifest))
}

/// 返回待应用的 zip 路径；标记存在但 zip 缺失时清理并返回 `None`。
fn pending_zip_path() -> Option<PathBuf> {
    let zip_path = downloaded_zip_path();
    if !zip_path.exists() {
        log::warn!("updater: update.json 存在但 zip 文件缺失，清理标记");
        cleanup_update_dir();
        return None;
    }
    Some(zip_path)
}

/// 校验 zip 与标记中的 pinned SHA256 一致；不一致时清理更新文件。
fn verify_pending_zip(manifest: &UpdateManifest, zip_path: &Path) -> Result<(), String> {
    let actual_sha256 = sha256_file(zip_path).map_err(|e| format!("计算 zip SHA256 失败：{e}"))?;
    if !actual_sha256.eq_ignore_ascii_case(&manifest.sha256) {
        log::warn!(
            "updater: SHA256 不匹配（期望 {}，实际 {}），清理更新文件",
            manifest.sha256,
            actual_sha256
        );
        cleanup_update_dir();
        return Err(format!(
            "更新包校验失败：SHA256 不匹配（期望 {}，实际 {}）",
            manifest.sha256, actual_sha256
        ));
    }
    Ok(())
}

/// 创建（或重建）解压临时目录。
fn prepare_extract_dir() -> Result<PathBuf, String> {
    let temp_dir = update_dir().join("extract_tmp");
    if temp_dir.exists() {
        std::fs::remove_dir_all(&temp_dir).map_err(|e| format!("删除旧临时目录失败：{e}"))?;
    }
    std::fs::create_dir_all(&temp_dir).map_err(|e| format!("创建临时目录失败：{e}"))?;
    Ok(temp_dir)
}

/// 用解压出的 exe 与资源替换安装目录；exe 复制失败时恢复备份。
fn install_extracted_update(exe_path: &Path, temp_dir: &Path) -> Result<(), String> {
    // 查找新 exe
    let new_exe = find_exe_in_extracted(temp_dir)
        .ok_or_else(|| "更新包中未找到 hardware-workbench-app.exe".to_owned())?;

    // 备份当前 exe
    let backup_path = exe_path.with_extension("exe.bak");
    if exe_path.exists() {
        std::fs::copy(exe_path, &backup_path).map_err(|e| format!("备份当前 exe 失败：{e}"))?;
    }

    // 覆盖当前 exe（此时 exe 尚未被锁定，可以覆盖）
    std::fs::copy(&new_exe, exe_path).map_err(|e| {
        // 恢复备份
        if backup_path.exists() {
            let _ = std::fs::copy(&backup_path, exe_path);
        }
        format!("替换 exe 失败：{e}")
    })?;

    // 同时更新 assets/ 等资源
    copy_updated_resources(temp_dir, exe_path.parent().unwrap_or(Path::new(".")));

    // 删除备份
    let _ = std::fs::remove_file(&backup_path);
    Ok(())
}

pub(crate) fn apply_pending_update_impl(
    exe_path: &Path,
    current_version: Option<&str>,
) -> Result<bool, String> {
    let Some(manifest) = load_pending_manifest()? else {
        return Ok(false);
    };

    // 兼容旧版启动时更新：仅当远程版本比当前新时才替换。
    // 临时 helper 已由主程序确认是新版本更新，因此可跳过此检查。
    if let Some(current_version) = current_version
        && !is_newer_version(&manifest.version, current_version)
    {
        log::info!(
            "updater: 待更新版本 {} 不比当前 {} 新，跳过",
            manifest.version,
            current_version
        );
        cleanup_update_dir();
        return Ok(false);
    }

    let Some(zip_path) = pending_zip_path() else {
        return Ok(false);
    };
    verify_pending_zip(&manifest, &zip_path)?;

    log::info!("updater: 开始应用更新 v{}", manifest.version);

    let temp_dir = prepare_extract_dir()?;

    // RAII guard：无论后续步骤成功或失败，都清理 temp_dir，避免残留含 exe 的解压文件。
    // 成功路径会在 cleanup_update_dir() 之前 drop（此时 temp_dir 已可删）。
    struct TempDirGuard<'a>(&'a Path);
    impl Drop for TempDirGuard<'_> {
        fn drop(&mut self) {
            if self.0.exists() {
                let _ = std::fs::remove_dir_all(self.0);
            }
        }
    }
    let _temp_guard = TempDirGuard(&temp_dir);

    extract_zip(&zip_path, &temp_dir).map_err(|e| format!("解压更新包失败：{e}"))?;
    install_extracted_update(exe_path, &temp_dir)?;

    // 清理更新目录（temp_dir 由 _temp_guard 在作用域结束时清理，此处清理其余文件）
    cleanup_update_dir();

    log::info!("updater: 更新 v{} 已应用", manifest.version);
    Ok(true)
}

/// 写入 update.json 标记文件（待更新标记，用于启动时替换）。
///
/// 原子写入：先写 .tmp 再 rename，避免崩溃留下损坏 manifest。
/// 与 ConfigStore 的 atomic_write_json 模式一致。
pub fn write_update_manifest(version: &str, sha256: &str) -> Result<(), String> {
    let manifest = UpdateManifest {
        version: version.to_owned(),
        sha256: sha256.to_owned(),
        downloaded_at: unix_now_ms(),
    };
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let data = serde_json::to_string_pretty(&manifest).map_err(|e| format!("序列化失败：{e}"))?;
    let manifest_path = update_manifest_path();
    let tmp_path = manifest_path.with_extension("json.tmp");
    std::fs::write(&tmp_path, &data).map_err(|e| format!("写入临时文件失败：{e}"))?;
    // 同目录 rename 是原子的（同一卷）。
    std::fs::rename(&tmp_path, &manifest_path).map_err(|e| format!("重命名 manifest 失败：{e}"))?;
    Ok(())
}
