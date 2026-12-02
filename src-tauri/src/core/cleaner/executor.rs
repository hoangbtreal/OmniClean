use crate::cleanup::safety_shield::SafetyShield;
use crate::cleanup::windows::send_to_recycle_bin;
use crate::core::storage::db::record_cleanup_session;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanExecutionReport {
    pub session_id: String,
    pub total_freed_bytes: u64,
    pub cleaned_count: usize,
    pub errors: Vec<String>,
}

pub fn execute_smart_cleanup(paths: Vec<String>) -> CleanExecutionReport {
    let shield = SafetyShield::new();
    let session_id = format!("CLEAN-{}", chrono::Utc::now().timestamp_millis());
    let mut total_freed: u64 = 0;
    let mut cleaned_count = 0;
    let mut errors = Vec::new();
    let mut cleaned_items = Vec::new();

    for path_str in paths {
        let path = Path::new(&path_str);
        if !path.exists() {
            continue;
        }

        // Bắt buộc qua lưới an toàn SafetyShield
        if shield.is_system_protected(path) {
            errors.push(format!(
                "Đã chặn đường dẫn hệ thống được bảo vệ: {}",
                path_str
            ));
            continue;
        }

        if path.is_file() {
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);
            match send_to_recycle_bin(path) {
                Ok(_) => {
                    total_freed += size;
                    cleaned_count += 1;
                    cleaned_items.push(path_str);
                }
                Err(e) => {
                    errors.push(format!("Không thể dọn dẹp tệp {}: {}", path_str, e));
                }
            }
        } else if path.is_dir() {
            let is_system_temp = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    let lower = n.to_lowercase();
                    matches!(
                        lower.as_str(),
                        "temp"
                            | "tmp"
                            | "crashdumps"
                            | "logs"
                            | "prefetch"
                            | "cache"
                            | "caches"
                            | "downloaded installations"
                    )
                })
                .unwrap_or(false);

            if is_system_temp {
                // Thư mục chứa tạm hệ thống (như Temp): dọn các file con, giữ lại thư mục gốc
                let mut folder_freed = 0u64;
                let mut folder_items_cleaned = 0usize;

                if let Ok(entries) = std::fs::read_dir(path) {
                    for entry in entries.filter_map(|e| e.ok()) {
                        let child_path = entry.path();
                        if let Ok(ft) = entry.file_type() {
                            if ft.is_symlink() {
                                continue; // Bỏ qua symlink để bảo vệ an toàn
                            }
                        }

                        let child_size = if child_path.is_file() {
                            child_path.metadata().map(|m| m.len()).unwrap_or(0)
                        } else {
                            crate::cleanup::windows::calculate_dir_size(&child_path)
                        };

                        match send_to_recycle_bin(&child_path) {
                            Ok(_) => {
                                folder_freed += child_size;
                                folder_items_cleaned += 1;
                            }
                            Err(e) => {
                                errors.push(format!("{}: {}", child_path.display(), e));
                            }
                        }
                    }
                }

                if folder_items_cleaned > 0 {
                    total_freed += folder_freed;
                    cleaned_count += 1;
                    cleaned_items.push(path_str.clone());
                }
            } else {
                // Thư mục ứng dụng tàn dư độc lập (như MetaQuotes, Piriform...):
                // Dọn dẹp triệt để toàn bộ thư mục bằng robust_delete_dir
                let dir_size = crate::cleanup::windows::calculate_dir_size(path);
                match crate::cleanup::windows::robust_delete_dir(path) {
                    Ok(()) => {
                        total_freed += dir_size;
                        cleaned_count += 1;
                        cleaned_items.push(path_str.clone());
                    }
                    Err(e) => {
                        errors.push(e);
                    }
                }
            }
        }
    }

    // Ghi biên lai kiểm toán (Audit Receipt) vào SQLite
    let details_json = serde_json::to_string(&cleaned_items).unwrap_or_else(|_| "[]".to_string());
    let _ = record_cleanup_session(
        &session_id,
        total_freed,
        cleaned_count,
        "SMART_CLEAN",
        &details_json,
    );

    CleanExecutionReport {
        session_id,
        total_freed_bytes: total_freed,
        cleaned_count,
        errors,
    }
}
