//! 插件扫描与扫描结果应用：只处理 manifest 与记录，不触碰运行时线程。

use std::fs;
use std::path::{Path, PathBuf};

use tool_core::{Event, LogLevel};

use super::{PluginManager, PluginRecord, PluginScan, PluginScanCandidate};
use crate::manifest::{
    PluginDiagnostic, PluginDiagnosticSeverity, PluginState, SUPPORTED_PLUGIN_API_VERSIONS,
};
use crate::permission::PermissionManager;
use crate::{ExtensionResult, translate_error};

impl PluginManager {
    /// 只扫描文件系统和 manifest，不接触插件运行时，可放到 worker 线程。
    pub fn scan_roots(roots: &[PathBuf]) -> ExtensionResult<PluginScan> {
        let permission_manager = PermissionManager::default();
        let mut candidates = Vec::new();
        let mut diagnostics = Vec::new();

        for root in roots {
            if !root.exists() {
                continue;
            }
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    scan_plugin_dir(
                        &path,
                        &permission_manager,
                        &mut candidates,
                        &mut diagnostics,
                    )?;
                }
            }
        }

        Ok(PluginScan {
            roots: roots.to_vec(),
            candidates,
            diagnostics,
        })
    }

    /// 在 Workbench 线程应用 worker 产生的扫描结果。
    pub fn apply_scan(&mut self, scan: PluginScan) -> usize {
        self.roots = scan.roots;
        self.diagnostics = scan.diagnostics;
        self.reap_missing_records();

        let mut count = 0;
        for candidate in scan.candidates {
            if self.apply_candidate(candidate) {
                count += 1;
            }
        }

        self.bus.publish(Event::system_log(
            LogLevel::Info,
            "extension",
            format!("发现 {count} 个插件"),
        ));
        count
    }

    /// 插件目录消失（被删除/卸载/临时移走）时，记录和运行时必须一起收掉。
    /// 只 retain 记录会让 Lua 线程继续持有串口、定时器与文件授权，而 UI 已无处可关。
    fn reap_missing_records(&mut self) {
        let orphans: Vec<String> = self
            .records
            .iter()
            .filter(|(_, record)| !record.root.exists())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &orphans {
            self.request_cleanup(id);
        }
        self.records.retain(|_, record| record.root.exists());
        for id in orphans {
            if let Some(runtime) = self.lua_runtimes.remove(&id) {
                runtime.stop();
                self.stopping_plugins.push((id.clone(), runtime));
            }
            self.registered_commands.remove(&id);
        }
    }

    /// 合并一个扫描候选；返回是否算作本次新发现/刷新的插件。
    fn apply_candidate(&mut self, candidate: PluginScanCandidate) -> bool {
        let id = candidate.manifest.id.clone();
        if let Some(existing) = self.records.get(&id)
            && existing.root != candidate.root
        {
            let is_running = matches!(existing.state, PluginState::Running | PluginState::Enabled);
            self.bus.publish(Event::system_log(
                LogLevel::Warn,
                "extension",
                format!(
                    "插件 ID 冲突: '{id}' 同时存在于 {} 和 {}",
                    existing.root.display(),
                    candidate.root.display()
                ),
            ));
            if is_running {
                self.push_diagnostic(
                    PluginDiagnosticSeverity::Warning,
                    "duplicate_plugin_id",
                    Some(id.clone()),
                    candidate.root.clone(),
                    format!(
                        "插件 ID 冲突，{} 已在运行，跳过 {}",
                        existing.root.display(),
                        candidate.root.display()
                    ),
                );
                return false;
            }
        }

        let existing_state = self
            .records
            .get(&id)
            .map(|record| record.state)
            .unwrap_or(PluginState::Discovered);
        self.records.insert(
            id,
            PluginRecord {
                manifest: candidate.manifest,
                root: candidate.root,
                state: existing_state,
                last_error: None,
            },
        );
        true
    }
}

fn scan_plugin_dir(
    path: &Path,
    permission_manager: &PermissionManager,
    candidates: &mut Vec<PluginScanCandidate>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> ExtensionResult<()> {
    let manifest_path = path.join("plugin.json");
    if !manifest_path.exists() {
        return Ok(());
    }

    let manifest = match load_manifest(&manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            // 走映射器而不是内插 `error`：`load_manifest` 既可能抛 `Manifest`
            // （JSON 不合法）也可能抛 `Io`（文件读不出来），内插的 `Display` 一面
            // 叠成「manifest 解析失败: manifest parse error: …」双重框架，一面把
            // 读不出来那格谎报成「解析失败」。`manifest_parse_error` 是机器码
            // （用例按它匹配、面板原样显示它），不是散文，保持原样。
            diagnostics.push(PluginDiagnostic::new(
                PluginDiagnosticSeverity::Error,
                "manifest_parse_error",
                None,
                path.to_path_buf(),
                translate_error(&error),
            ));
            return Ok(());
        }
    };

    if !manifest.api_version_supported() {
        diagnostics.push(PluginDiagnostic::new(
            PluginDiagnosticSeverity::Warning,
            "unsupported_api_version",
            Some(manifest.id.clone()),
            path.to_path_buf(),
            format!(
                "api_version '{}' 不受支持，当前支持 {}",
                manifest.api_version,
                SUPPORTED_PLUGIN_API_VERSIONS.join(", ")
            ),
        ));
        return Ok(());
    }

    if let Err(errors) = manifest.validate() {
        diagnostics.push(PluginDiagnostic::new(
            PluginDiagnosticSeverity::Error,
            "manifest_validation_error",
            Some(manifest.id.clone()),
            path.to_path_buf(),
            errors.join("; "),
        ));
        return Ok(());
    }

    if let Err(error) = permission_manager.check(&manifest) {
        // 裸 `Display` 是一整句英文，而插件面板把这条正文原样渲染给用户。
        // `permission_denied` 是机器码（面板显示它，不匹配它），不是散文，不动。
        diagnostics.push(PluginDiagnostic::new(
            PluginDiagnosticSeverity::Error,
            "permission_denied",
            Some(manifest.id.clone()),
            path.to_path_buf(),
            translate_error(&error),
        ));
        return Ok(());
    }

    candidates.push(PluginScanCandidate {
        manifest,
        root: path.to_path_buf(),
    });
    Ok(())
}

fn load_manifest(path: &Path) -> ExtensionResult<crate::manifest::PluginManifest> {
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}
