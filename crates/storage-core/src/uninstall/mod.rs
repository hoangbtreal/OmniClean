//! S11 Deep Uninstaller module (`storage_core::uninstall`)
//!
//! Coordinates native Win32 uninstallers via `ShellExecuteExW`, monitors completion
//! without ever terminating processes or deleting registry keys, scans exact-match
//! file leftovers, and routes all deletions through S04 Action Engine (`policy = vault`).

pub mod error;
pub mod history;
pub mod leftovers;
pub mod list;
pub mod parse;
pub mod provider;
pub mod run;
pub mod types;

pub use error::UninstallError;
pub use history::{read_uninstall_history, record_uninstall_history};
pub use leftovers::{leftovers_make_plan, leftovers_scan};
pub use list::uninstall_list;
pub use parse::{parse_uninstall_command, ParsedUninstallCommand};
pub use provider::{
    compute_app_id, MockUninstallRegistryProvider, UninstallRegistryProvider,
    Win32UninstallRegistryProvider,
};
pub use run::{cache_app_metadata, get_cached_app_metadata, uninstall_plan, uninstall_run};
pub use types::{
    AppClass, AppKind, Confirm, InstalledApp, LeftoverCandidate, LeftoverConfidence, LeftoverMode,
    LeftoverSelection, Leftovers, RawUninstallEntry, RegHiveScope, UninstallHistoryRecord,
    UninstallPlan, UninstallResult, UninstallState,
};

#[cfg(test)]
mod tests;
