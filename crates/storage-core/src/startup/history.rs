use super::types::StartupChangeDto;
use crate::error::StartupError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupHistoryRecord {
    pub change_id: String,
    pub item_id: String,
    pub item_name: String,
    pub timestamp: String,
    pub action: String, // "enable" | "disable"
    pub old_bytes: Vec<u8>,
    pub new_bytes: Vec<u8>,
    pub reverted: bool,
}

impl From<StartupHistoryRecord> for StartupChangeDto {
    fn from(r: StartupHistoryRecord) -> Self {
        Self {
            change_id: r.change_id,
            item_id: r.item_id,
            item_name: r.item_name,
            timestamp: r.timestamp,
            action: r.action,
            old_bytes: r.old_bytes,
            new_bytes: r.new_bytes,
            reverted: r.reverted,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupHistoryFile {
    pub schema_version: u32,
    pub records: Vec<StartupHistoryRecord>,
}

impl Default for StartupHistoryFile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            records: Vec::new(),
        }
    }
}

pub fn now_iso8601() -> String {
    let now = SystemTime::now();
    let dur = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs();
    // Chuyển đổi timestamp Unix sang chuỗi định dạng UTC ISO 8601 đơn giản không cần chrono
    let days = secs / 86400;
    let rem_secs = secs % 86400;
    let hours = rem_secs / 3600;
    let mins = (rem_secs % 3600) / 60;
    let s = rem_secs % 60;

    // Tính năm/tháng/ngày từ epoch 1970-01-01
    let mut y = 1970;
    let mut d = days;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
        let days_in_year = if leap { 366 } else { 365 };
        if d < days_in_year {
            break;
        }
        d -= days_in_year;
        y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let days_in_months: [u64; 12] = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut m = 1;
    for &dim in &days_in_months {
        if d < dim {
            break;
        }
        d -= dim;
        m += 1;
    }
    let day = d + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y, m, day, hours, mins, s
    )
}

/// Nạp danh sách lịch sử từ tệp JSON
pub fn load_history(path: &Path) -> Result<StartupHistoryFile, StartupError> {
    if !path.exists() {
        return Ok(StartupHistoryFile::default());
    }
    let content = fs::read_to_string(path)?;
    if content.trim().is_empty() {
        return Ok(StartupHistoryFile::default());
    }
    let history: StartupHistoryFile = serde_json::from_str(&content)?;
    Ok(history)
}

/// Ghi danh sách lịch sử ra tệp với cơ chế ghi tạm atomic swap
pub fn save_history(path: &Path, history: &StartupHistoryFile) -> Result<(), StartupError> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_path = path.with_extension("tmp");
    let json_bytes = serde_json::to_vec_pretty(history)?;
    fs::write(&tmp_path, json_bytes)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Bổ sung một bản ghi thay đổi mới vào đầu hoặc cuối danh sách lịch sử
pub fn append_history_record(
    path: &Path,
    record: StartupHistoryRecord,
) -> Result<(), StartupError> {
    let mut history = load_history(path)?;
    history.records.push(record);
    save_history(path, &history)?;
    Ok(())
}

/// Đánh dấu một bản ghi là đã hoàn tác (reverted = true)
pub fn mark_history_reverted(
    path: &Path,
    change_id: &str,
) -> Result<StartupHistoryRecord, StartupError> {
    let mut history = load_history(path)?;
    let record = history
        .records
        .iter_mut()
        .find(|r| r.change_id == change_id)
        .ok_or_else(|| {
            StartupError::Internal(format!("Không tìm thấy bản ghi lịch sử '{}'", change_id))
        })?;

    record.reverted = true;
    let cloned = record.clone();
    save_history(path, &history)?;
    Ok(cloned)
}
