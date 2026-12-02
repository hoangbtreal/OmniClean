//! Action Engine module (S04)
//!
//! Provides a unified dry-run -> approve -> write-ahead manifest -> execute -> undo/purge
//! lifecycle for file operations, backed by Quarantine Vault and Windows Recycle Bin.

pub mod execute;
pub mod guard;
pub mod manifest;
pub mod plan;
pub mod purge;
pub mod recover;
pub mod recycle;
pub mod undo;
pub mod vault;

pub use execute::{execute_plan, ActionProgress, BatchSummary};
pub use guard::{
    check_path_warnings, evaluate_path_safety, GuardVerdict, GuardWarning, WarningLevel,
};
pub use manifest::{
    ActionBackend, BatchKind, BatchManifest, BatchState, BatchTotals, ItemStatus, ManifestItem,
    NlinkInfo, MANIFEST_SCHEMA_VERSION,
};
pub use plan::{create_plan, get_and_validate_plan, Plan, PlanBlocked, PlanItem, PlanRequest};
pub use purge::{purge_batch, PurgeSummary};
pub use recover::{recover_open_batches, RecoverReport};
pub use recycle::{
    is_canary_passed, run_volume_canary, send_to_recycle_dedicated, set_canary_status,
};
pub use undo::{undo_batch, UndoSummary};
pub use vault::{
    create_batch_dir, discover_all_vault_roots, find_batch_dir, harden_vault_permissions,
    move_item_to_vault, resolve_vault_root,
};
