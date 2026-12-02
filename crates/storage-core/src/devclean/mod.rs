//! S06 DevClean module: Rule-based developer artifact cleaner for obsolete projects.

use serde::{Deserialize, Serialize};

pub use crate::action::plan::Plan;
pub use crate::error::DevError;
pub use crate::scan::CancelToken;

pub mod git;
pub mod guards;
pub mod plan;
pub mod rules;
pub mod scan;

pub use plan::devclean_make_plan;
pub use scan::{allocate_run_id, devclean_projects, devclean_scan, devclean_scan_with_run_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevGitState {
    Clean,
    Dirty,
    NoGit,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevConfidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevArtifact {
    pub rel_path: String,
    pub bytes: u64,
    pub files: u64,
    pub confidence: DevConfidence,
    pub restore_cmd: String,
    pub warnings: Vec<String>,
    /// 1 = Tỉa nhẹ (cache tự sinh, giữ nguyên thư viện), 2 = Đóng băng (deps / build output)
    #[serde(default = "default_artifact_level")]
    pub level: u8,
    /// "strong" | "weak" | "none" | "n/a"
    #[serde(default = "default_lock_strength")]
    pub lock_strength: String,
    /// True nếu phát hiện tệp thành phẩm (.exe/.msi/.whl/bundle) bên trong thư mục
    #[serde(default)]
    pub has_release_artifacts: bool,
}

/// Versioned candidate wrapper that carries WP1 evidence without changing `DevArtifact`.
pub type DevArtifactCandidate = crate::candidate::CandidateRecord<DevArtifact>;

fn default_artifact_level() -> u8 {
    2
}

fn default_lock_strength() -> String {
    "n/a".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevProject {
    pub id: i64,
    pub root: String,
    pub ecosystem: String,
    pub last_activity: u64,
    pub inactive_days: u32,
    pub git_state: DevGitState,
    pub artifacts: Vec<DevArtifact>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub marker_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevSelection {
    pub project_root: String,
    pub rel_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevOptions {
    pub inactive_days: u32,
    pub ecosystems: Vec<String>,
    pub include_active: bool,
    pub check_git: bool,
}

impl Default for DevOptions {
    fn default() -> Self {
        Self {
            inactive_days: 90,
            ecosystems: Vec::new(),
            include_active: false,
            check_git: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevRunSummary {
    pub run_id: i64,
    pub volume_key: String,
    pub projects_found: usize,
    pub cleanable_projects: usize,
    pub total_reclaimable_bytes: u64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevProgress {
    pub run_id: i64,
    pub phase: String,
    pub projects_found: usize,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DevSort {
    #[default]
    BytesDesc,
    BytesAsc,
    AgeDesc,
    AgeAsc,
    NameAsc,
}
