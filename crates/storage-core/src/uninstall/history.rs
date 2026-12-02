//! Atomic persistence for `uninstall-history.json` (`S11-AC-11`, max 1000 records)

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use super::error::UninstallError;
use super::types::UninstallHistoryRecord;

pub const MAX_UNINSTALL_HISTORY: usize = 1000;

/// Read uninstall history records from `<data_dir>/uninstall-history.json`
pub fn read_uninstall_history(
    data_dir: &Path,
) -> Result<Vec<UninstallHistoryRecord>, UninstallError> {
    let file_path = data_dir.join("uninstall-history.json");
    if !file_path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&file_path)?;
    let list: Vec<UninstallHistoryRecord> = serde_json::from_str(&raw).unwrap_or_default();
    Ok(list)
}

/// Atomically append a record to `<data_dir>/uninstall-history.json` (max 1000 records)
pub fn record_uninstall_history(
    data_dir: &Path,
    record: UninstallHistoryRecord,
) -> Result<(), UninstallError> {
    fs::create_dir_all(data_dir)?;
    let mut list = read_uninstall_history(data_dir).unwrap_or_default();
    list.insert(0, record);
    if list.len() > MAX_UNINSTALL_HISTORY {
        list.truncate(MAX_UNINSTALL_HISTORY);
    }

    let file_path = data_dir.join("uninstall-history.json");
    let tmp_path = data_dir.join(format!("uninstall-history.{}.tmp", std::process::id()));
    let json = serde_json::to_string_pretty(&list)
        .map_err(|e| UninstallError::Io(std::io::Error::other(e)))?;

    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }

    fs::rename(&tmp_path, &file_path)?;
    Ok(())
}
