//! 插件能力与权限集合：permission → capability 映射与 ctx 域准入。
//!
//! `PluginCapability::ALL` 与 `LIVE_PERMISSIONS` 是插件权限拼写的唯一事实源：
//! `tool-extension` 的 manifest/schema 校验与 `tool-lua-host` 的运行时门控都从这里派生。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Capabilities declared by `plugin.json` and resolved against a platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginCapability {
    Bus,
    Config,
    Dialog,
    Filesystem,
    Log,
    Serial,
    Storage,
    Task,
    Timer,
    Testing,
    Ui,
}

impl PluginCapability {
    /// 全部可声明的能力；顺序即 [`LIVE_PERMISSIONS`] 的输出顺序。
    pub const ALL: [Self; 11] = [
        Self::Bus,
        Self::Log,
        Self::Serial,
        Self::Ui,
        Self::Storage,
        Self::Timer,
        Self::Testing,
        Self::Dialog,
        Self::Filesystem,
        Self::Task,
        Self::Config,
    ];

    /// `plugin.json` 中声明该能力所用的权限拼写。
    pub const fn permission_name(self) -> &'static str {
        match self {
            Self::Bus => "bus",
            Self::Config => "config",
            Self::Dialog => "dialog",
            Self::Filesystem => "fs.read.user_selected",
            Self::Log => "log",
            Self::Serial => "serial",
            Self::Storage => "storage",
            Self::Task => "task",
            Self::Timer => "timer",
            Self::Testing => "testing",
            Self::Ui => "ui",
        }
    }

    /// Map the permission spelling used by `plugin.json` to the stable
    /// capability vocabulary. Compatibility aliases stay here instead of
    /// leaking into each engine or platform implementation.
    pub fn from_permission(value: &str) -> Option<Self> {
        if let Some(capability) = Self::ALL
            .into_iter()
            .find(|capability| capability.permission_name() == value)
        {
            return Some(capability);
        }
        match value {
            // 旧清单里曾出现的短名；实际 schema 使用 `fs.read.user_selected`。
            "filesystem" => Some(Self::Filesystem),
            _ => None,
        }
    }
}

/// 插件清单允许声明的全部权限拼写，由 [`PluginCapability::ALL`] 派生。
pub const LIVE_PERMISSIONS: [&str; 11] = [
    PluginCapability::ALL[0].permission_name(),
    PluginCapability::ALL[1].permission_name(),
    PluginCapability::ALL[2].permission_name(),
    PluginCapability::ALL[3].permission_name(),
    PluginCapability::ALL[4].permission_name(),
    PluginCapability::ALL[5].permission_name(),
    PluginCapability::ALL[6].permission_name(),
    PluginCapability::ALL[7].permission_name(),
    PluginCapability::ALL[8].permission_name(),
    PluginCapability::ALL[9].permission_name(),
    PluginCapability::ALL[10].permission_name(),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginPermissions {
    requested: BTreeSet<PluginCapability>,
}

impl PluginPermissions {
    pub fn new(capabilities: impl IntoIterator<Item = PluginCapability>) -> Self {
        Self {
            requested: capabilities.into_iter().collect(),
        }
    }

    pub fn contains(&self, capability: PluginCapability) -> bool {
        self.requested.contains(&capability)
    }

    pub fn from_permission_names(permissions: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self::new(
            permissions
                .into_iter()
                .filter_map(|permission| PluginCapability::from_permission(permission.as_ref())),
        )
    }

    pub fn iter(&self) -> impl Iterator<Item = PluginCapability> + '_ {
        self.requested.iter().copied()
    }

    /// Whether a `ctx.<domain>` table may be installed. The domain table is
    /// shared with both Lua engines; unknown domains are denied.
    pub fn allows_ctx(&self, domain: &str) -> bool {
        crate::ctx::CTX_DOMAINS
            .iter()
            .find(|entry| entry.name == domain)
            .is_some_and(|entry| self.contains(entry.capability))
    }

    pub fn missing_from(
        &self,
        available: impl IntoIterator<Item = PluginCapability>,
    ) -> Vec<PluginCapability> {
        let available = available.into_iter().collect::<BTreeSet<_>>();
        self.requested
            .iter()
            .copied()
            .filter(|capability| !available.contains(capability))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capability_round_trips_through_its_permission_spelling() {
        for capability in PluginCapability::ALL {
            let name = capability.permission_name();
            assert_eq!(
                PluginCapability::from_permission(name),
                Some(capability),
                "{name} 必须在权限表中唯一映射回 {capability:?}"
            );
        }
    }

    #[test]
    fn live_permissions_are_exactly_the_declared_capabilities() {
        let derived: Vec<&str> = PluginCapability::ALL
            .iter()
            .map(|capability| capability.permission_name())
            .collect();
        assert_eq!(LIVE_PERMISSIONS.as_slice(), derived.as_slice());

        let mut unique = LIVE_PERMISSIONS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), LIVE_PERMISSIONS.len(), "权限拼写出现重复");
    }
}
