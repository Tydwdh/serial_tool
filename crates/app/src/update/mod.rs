//! 应用内自动更新检查、下载状态与界面。

#[cfg(not(target_os = "linux"))]
pub(crate) mod runtime;
pub(crate) mod state;
pub(crate) mod ui;
