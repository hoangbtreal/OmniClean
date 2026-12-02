//! Cross-volume deduplication module (`dedupe_cross`).
//!
//! Finds duplicate files across multiple local storage volumes and schedules
//! independent S04 cleanup plans per volume with cross-volume preconditions.

pub mod db;
pub mod engine;
pub mod folder;
pub mod plan;
pub mod rules;
pub mod scan;
pub mod volume;

pub use db::open_cross_db;
pub use engine::{
    dupx_scan, get_latest_dupx_run, query_dupx_groups_page, query_dupx_members, DupxGroupDto,
    DupxMemberDto, DupxSort,
};
pub use folder::{
    dupx_make_folder_plans, dupx_prune_deleted_folders, query_dupx_duplicate_folders,
    DupxFolderCopy, DupxFolderGroup,
};
pub use plan::dupx_make_plans;
pub use rules::{
    apply_and_persist_run_rules, apply_cross_keep_rules, dupx_set_keep, CrossMemberRecord,
};
pub use scan::{execute_cross_dedupe_scan, validate_volumes_for_scan, CrossCandidate, CrossGroup};
pub use volume::{DriveKind, MockVolumeProvider, VolumeInfo, VolumeProvider, Win32VolumeProvider};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxOptions {
    #[serde(default = "default_min_size")]
    pub min_size: u64,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub keep_folders: Vec<String>,
    #[serde(default)]
    pub prefer_volumes: Vec<String>,
    #[serde(default)]
    pub include_removable: bool,
    #[serde(default)]
    pub threads: usize,
}

fn default_min_size() -> u64 {
    1024 // 1 KiB
}

impl Default for DupxOptions {
    fn default() -> Self {
        Self {
            min_size: default_min_size(),
            exclude: Vec::new(),
            keep_folders: Vec::new(),
            prefer_volumes: Vec::new(),
            include_removable: false,
            threads: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(8),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxProgress {
    pub run_id: i64,
    pub volume: String,
    pub phase: String, // "tier0" | "tier1" | "tier2" | "rules" | "complete"
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxEstimate {
    pub run_id: i64,
    pub tier2_bytes: u64,
    pub tier2_files: u64,
    pub requires_confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxRunSummary {
    pub run_id: i64,
    pub volumes_scanned: Vec<String>,
    pub groups_found: usize,
    pub members_found: usize,
    pub reclaimable_bytes: u64,
    pub bytes_hashed: u64,
    pub needs_choice_groups: usize,
    pub state: String,
}
