//! Core storage and disk-indexing library for MyOffice OmniCleaner.
//!
//! All new modules are synchronous (`rayon` for CPU/IO parallelism) and have
//! no UI dependencies.

pub mod action;
pub mod appdata;
pub mod browser;
pub mod candidate;
pub mod db;
pub mod dedupe;
pub mod dedupe_cross;
pub mod delta;
pub mod devclean;
pub mod error;
pub mod helper;
pub mod orphan;
pub mod protocol;
pub mod quarantine;
pub mod query;
pub mod rollup;
pub mod scan;
pub mod startup;
pub mod uninstall;
pub mod universal;
pub mod writer;
pub mod wsl;

pub use appdata::data_dir;
pub use browser::{
    browser_make_plan, browser_running, browser_scan, BrowserDirInfo, BrowserError, BrowserFamily,
    BrowserInfo, BrowserPaths, BrowserProfileInfo, BrowserSelection, CleanMode, SystemBrowserPaths,
    TestBrowserPaths,
};
pub use candidate::{
    CandidateBlockReason, CandidateContentKind, CandidateDisposition, CandidateEvidence,
    CandidateEvidenceError, CandidateRecord, CandidateRepositoryState,
};
pub use db::{open_global, GlobalDb, VolumeRecord};
pub use delta::{apply_delta_batch, DeltaBatch, DeltaError, DeltaStats};
pub use error::{
    ActionError, DevError, DupError, DupxError, IndexError, OrphanError, StartupError,
};
pub use query::{dir_summary, top_files, treemap_children, DirSummary, FileHit, TreemapNode};
pub use rollup::apply_size_delta;
pub use scan::{
    finalize_dir_paths_and_depths, scan_volume, scan_volume_with_source, CancelToken, Progress,
    ScanCounters, ScanOptions, ScanSource, ScanSummary, TraversalSource,
};
pub use uninstall::{
    leftovers_make_plan, leftovers_scan, read_uninstall_history, uninstall_list, uninstall_plan,
    uninstall_run, AppClass, AppKind, Confirm, InstalledApp, LeftoverMode, LeftoverSelection,
    Leftovers, UninstallError, UninstallHistoryRecord, UninstallPlan, UninstallResult,
    UninstallState, Win32UninstallRegistryProvider,
};

#[cfg(windows)]
pub use scan::MftSource;
