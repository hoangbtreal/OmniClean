//! Data types and DTOs for S11 Deep Uninstaller

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegHiveScope {
    Hklm64,
    Hklm32,
    Hkcu,
}

impl RegHiveScope {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Hklm64 => "HKLM (64-bit)",
            Self::Hklm32 => "HKLM (32-bit)",
            Self::Hkcu => "HKCU (Người dùng)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppKind {
    Msi,
    Exe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppClass {
    Hidden,
    Blocked,
    Warn,
    Normal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawUninstallEntry {
    pub scope: RegHiveScope,
    pub key_name: String,
    pub display_name: String,
    pub display_version: String,
    pub publisher: String,
    pub install_date: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub windows_installer: bool,
    pub system_component: bool,
    pub no_remove: bool,
    pub parent_key_name: String,
    pub release_type: String,
    pub estimated_size_kb: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub scope: RegHiveScope,
    pub scope_label: String,
    pub key_name: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_date: String,
    pub install_location: String,
    pub real_size: Option<u64>,
    pub estimated_size: Option<u64>,
    pub kind: AppKind,
    pub class: AppClass,
    pub warnings: Vec<String>,
    pub blocked_reason: Option<String>,
    pub is_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallPlan {
    pub plan_id: String,
    pub plan_hash: String,
    pub expires_at: i64,
    pub app_id: String,
    pub app_name: String,
    pub app_version: String,
    pub app_publisher: String,
    pub install_location: String,
    pub exe: String,
    pub args: String,
    pub full_command: String,
    pub silent: bool,
    pub warnings: Vec<String>,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UninstallState {
    Launching,
    Waiting,
    Done,
    NotCompleted,
    FailedToStart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallResult {
    pub app_id: String,
    pub state: UninstallState,
    pub key_removed: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftoverConfidence {
    High,
    Medium,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverCandidate {
    pub path: String,
    pub root: String,
    pub confidence: LeftoverConfidence,
    pub bytes: u64,
    pub files: u64,
    pub may_contain_user_data: bool,
    pub default_selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Leftovers {
    pub app_id: String,
    pub app_name: String,
    pub candidates: Vec<LeftoverCandidate>,
    pub registry_remaining: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverSelection {
    pub path: String,
    pub is_install_location: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LeftoverMode {
    #[default]
    Vault,
    PurgeInstallDir,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallHistoryRecord {
    pub id: String,
    pub timestamp: i64,
    pub app_name: String,
    pub version: String,
    pub publisher: String,
    pub full_command: String,
    pub result: UninstallState,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm(pub bool);
