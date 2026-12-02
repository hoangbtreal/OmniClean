//! S16 Vibe-Code Orphan Cleaner module.
//!
//! Provides comprehensive detection, graph analysis, and multi-platform safe deletion
//! for files abandoned during AI-assisted development across Windows, WSL2, and Linux.

use serde::{Deserialize, Serialize};

pub mod ai_artifacts;
pub mod audit;
pub mod datestamp;
pub mod git_untracked;
pub mod import_graph;
pub mod pattern;
pub mod platform;
pub mod safe_delete;
pub mod scan;

pub use audit::{query_orphan_audit, record_orphan_action, OrphanAuditRecord};
pub use platform::{detect_platform, normalize_display_path, ScanPlatform};
pub use safe_delete::safe_delete_orphan_file;
pub use scan::{scan_orphan_files, OrphanProgress, OrphanScanSummary};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrphanConfidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrphanDetector {
    Pattern,
    DateStamp,
    AiArtifact,
    ImportGraph,
    GitUntracked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanFile {
    pub path: String,
    pub display_path: String,
    pub size: u64,
    pub modified_at: u64,
    pub detector: OrphanDetector,
    pub confidence: OrphanConfidence,
    pub reason: String,
    pub related_file: Option<String>,
    pub git_tracked: bool,
    pub platform: ScanPlatform,
}

/// Versioned candidate wrapper that carries WP1 evidence without changing `OrphanFile`.
pub type OrphanFileCandidate = crate::candidate::CandidateRecord<OrphanFile>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanScanOpts {
    pub root_path: String,
    pub platform: Option<ScanPlatform>,
    pub run_import_graph: bool,
    pub include_git_untracked: bool,
    pub min_age_secs: u64,
}

impl Default for OrphanScanOpts {
    fn default() -> Self {
        Self {
            root_path: String::new(),
            platform: None,
            run_import_graph: true,
            include_git_untracked: false,
            min_age_secs: 3600, // 1 hour safety margin
        }
    }
}
