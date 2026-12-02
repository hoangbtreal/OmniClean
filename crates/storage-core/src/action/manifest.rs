//! Manifest schema and atomic file persistence (S04-T04)
//!
//! Follows `docs/03-contracts/manifest-schema.md` (schema = 1).
//! Written before items are moved (write-ahead log), and updated atomically.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::ActionError;

pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchKind {
    UserDelete,
    Dedupe,
    Devclean,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchState {
    #[default]
    Open,
    Complete,
    PartiallyRestored,
    Restored,
    Purged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionBackend {
    Vault,
    Recycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Planned,
    Moved,
    Failed,
    Restored,
    Purged,
    Unverified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NlinkInfo {
    Exact,
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchTotals {
    pub items: u32,
    pub files: u64,
    pub dirs: u64,
    pub bytes_moved: u64,
    pub bytes_reclaimable_on_purge: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestItem {
    pub seq: u32,
    pub original_path: PathBuf,
    pub is_dir: bool,
    pub backend: ActionBackend,
    pub store_name: Option<String>,
    pub bin_deleted_at: Option<i64>,
    pub size_bytes: u64,
    pub file_count: u64,
    pub modified_at: i64,
    pub attrs: u32,
    pub nlink_info: NlinkInfo,
    pub status: ItemStatus,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchManifest {
    pub schema: u32,
    pub batch_id: String,
    pub created_at: i64,
    pub app_version: String,
    pub kind: BatchKind,
    pub volume_key: String,
    pub plan_hash: String,
    pub acl_hardened: bool,
    pub state: BatchState,
    pub totals: BatchTotals,
    pub items: Vec<ManifestItem>,
}

impl BatchManifest {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        batch_id: String,
        created_at: i64,
        kind: BatchKind,
        volume_key: String,
        plan_hash: String,
        acl_hardened: bool,
        items: Vec<ManifestItem>,
        totals: BatchTotals,
    ) -> Self {
        Self {
            schema: MANIFEST_SCHEMA_VERSION,
            batch_id,
            created_at,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            kind,
            volume_key,
            plan_hash,
            acl_hardened,
            state: BatchState::Open,
            totals,
            items,
        }
    }

    /// Atomically persists this manifest to `<dir>/manifest.json` via a temporary `.tmp` file.
    pub fn write_atomic(&self, dir: &Path) -> Result<(), ActionError> {
        let final_path = dir.join("manifest.json");
        let tmp_path = dir.join("manifest.json.tmp");

        let json_bytes = serde_json::to_vec_pretty(self).map_err(|e| {
            ActionError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        })?;

        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&json_bytes)?;
            file.sync_all()?;
        }

        fs::rename(&tmp_path, &final_path)?;
        Ok(())
    }

    /// Reads and deserializes `manifest.json` from `<dir>/manifest.json`.
    pub fn read_from_dir(dir: &Path) -> Result<Self, ActionError> {
        let final_path = dir.join("manifest.json");
        let content = fs::read_to_string(&final_path)?;
        let manifest: Self = serde_json::from_str(&content).map_err(|e| {
            ActionError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        })?;
        Ok(manifest)
    }
}

static BATCH_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Generates a standardized batch ID: `YYYYMMDD-HHMMSS-<6 hex>` using blake3 hash of time and PID.
#[must_use]
pub fn generate_batch_id() -> String {
    let now = std::time::SystemTime::now();
    let unix_duration = now
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let unix_secs = unix_duration.as_secs();
    let unix_nanos = unix_duration.as_nanos();

    // Format UTC timestamp components
    // Simple civil date calculation
    let secs = unix_secs % 86400;
    let days = (unix_secs / 86400) as i64;
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;

    // Convert days to year/month/day
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    let pid = std::process::id();
    let count = BATCH_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut hasher = blake3::Hasher::new();
    hasher.update(&unix_nanos.to_le_bytes());
    hasher.update(&pid.to_le_bytes());
    hasher.update(&count.to_le_bytes());
    let hash_hex = hasher.finalize().to_hex();
    let suffix = &hash_hex[..6];

    format!("{y:04}{m:02}{d:02}-{hours:02}{minutes:02}{seconds:02}-{suffix}")
}

/// Generates store name for an item in vault: `<seq>-<8 hex hash of original_path>`.
#[must_use]
pub fn generate_store_name(seq: u32, original_path: &Path) -> String {
    let norm = original_path.to_string_lossy().to_lowercase();
    let hash = blake3::hash(norm.as_bytes()).to_hex();
    let suffix = &hash[..8];
    format!("{seq}-{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "myoffice_manifest_test_{name}_{}",
                std::process::id()
            ));
            #[allow(clippy::disallowed_methods)]
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestSandbox {
        fn drop(&mut self) {
            #[allow(clippy::disallowed_methods)]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn manifest_serialization_roundtrip_and_atomic_swap() {
        let temp = TestSandbox::new("roundtrip");
        let batch_id = generate_batch_id();
        assert_eq!(batch_id.len(), 22); // 8 + 1 + 6 + 1 + 6 = 22

        let item = ManifestItem {
            seq: 1,
            original_path: PathBuf::from(r"C:\Users\John\test.txt"),
            is_dir: false,
            backend: ActionBackend::Vault,
            store_name: Some("1-abc12345".to_string()),
            bin_deleted_at: None,
            size_bytes: 4096,
            file_count: 1,
            modified_at: 1700000000,
            attrs: 32,
            nlink_info: NlinkInfo::Exact,
            status: ItemStatus::Planned,
            error_code: None,
        };

        let manifest = BatchManifest::new(
            batch_id,
            1700000000,
            BatchKind::UserDelete,
            "C:".to_string(),
            "dummy_hash".to_string(),
            true,
            vec![item],
            BatchTotals {
                items: 1,
                files: 1,
                dirs: 0,
                bytes_moved: 4096,
                bytes_reclaimable_on_purge: 4096,
            },
        );

        manifest.write_atomic(temp.path()).unwrap();
        assert!(temp.path().join("manifest.json").exists());
        assert!(!temp.path().join("manifest.json.tmp").exists());

        let read_back = BatchManifest::read_from_dir(temp.path()).unwrap();
        assert_eq!(read_back.schema, MANIFEST_SCHEMA_VERSION);
        assert_eq!(read_back.items.len(), 1);
        assert_eq!(read_back.items[0].size_bytes, 4096);
        assert_eq!(read_back.items[0].status, ItemStatus::Planned);
    }
}
