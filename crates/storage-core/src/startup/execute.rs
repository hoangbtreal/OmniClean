use super::decode::{current_filetime, decode_approved_bytes, encode_approved_bytes};
use super::history::{append_history_record, load_history, now_iso8601, StartupHistoryRecord};
use super::kb::{ensure_can_toggle, StartupKnowledgeBase};
use super::list::parse_target_path;
use super::provider::RegistryProvider;
use super::types::{ItemState, StartupChangeDto, StartupScope};
use crate::error::StartupError;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Phân tách `item_id` dạng `scope:name` thành `StartupScope` và `name`
pub fn parse_item_id(item_id: &str) -> Result<(StartupScope, String), StartupError> {
    let mut parts = item_id.splitn(2, ':');
    let scope_str = parts.next().unwrap_or_default();
    let name_str = parts.next().unwrap_or_default();

    if scope_str.is_empty() || name_str.is_empty() {
        return Err(StartupError::Internal(format!(
            "item_id '{}' không đúng định dạng 'scope:name'",
            item_id
        )));
    }

    let scope: StartupScope = serde_json::from_str(&format!("\"{}\"", scope_str)).map_err(|e| {
        StartupError::Internal(format!("Scope '{}' không hợp lệ: {}", scope_str, e))
    })?;

    Ok((scope, name_str.to_string()))
}

/// Thực hiện bật hoặc tắt một mục khởi động (S08-AC-03)
pub fn startup_set_enabled(
    provider: &dyn RegistryProvider,
    history_path: &Path,
    item_id: &str,
    enabled: bool,
    expected_state: ItemState,
) -> Result<StartupChangeDto, StartupError> {
    let (scope, item_name) = parse_item_id(item_id)?;

    // 1. Tìm đường dẫn thực thi (nếu có) để đối chiếu KB chính xác
    let target_path = match scope {
        StartupScope::HkcuRun | StartupScope::HklmRun | StartupScope::HklmRun32 => {
            provider.read_run_entries(scope).ok().and_then(|entries| {
                entries
                    .into_iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&item_name))
                    .and_then(|(_, cmd)| parse_target_path(&cmd))
            })
        }
        StartupScope::FolderUser | StartupScope::FolderCommon => provider
            .read_startup_folder_entries(scope)
            .ok()
            .and_then(|entries| {
                entries
                    .into_iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&item_name))
                    .map(|(_, path)| path)
            }),
    };

    // Kiểm tra quy tắc bất biến: cấm tắt mục keep (S08-AC-04 -> E-STU-001)
    let kb = StartupKnowledgeBase::global();
    let (rec, _, _) = kb.match_item(&item_name, target_path.as_ref().and_then(|p| p.to_str()));
    ensure_can_toggle(&item_name, rec, enabled)?;

    let subkey = scope.approved_sub_key();

    // 2. Đọc trạng thái thực tế hiện tại từ Registry
    let current_raw = provider.read_approved_value(subkey, &item_name)?;
    let (current_state, can_toggle, _) = decode_approved_bytes(current_raw.as_deref());

    if !can_toggle {
        return Err(StartupError::Internal(format!(
            "Mục '{}' có dữ liệu StartupApproved lạ/hỏng, không được phép bật/tắt tự động",
            item_name
        )));
    }

    // 3. Kiểm tra chống tranh chấp (S08-AC-03 -> E-STU-003)
    if current_state != expected_state {
        return Err(StartupError::ConcurrentModification {
            expected: format!("{:?}", expected_state).to_lowercase(),
            actual: format!("{:?}", current_state).to_lowercase(),
        });
    }

    // 4. Mã hóa cấu trúc 12-byte mới
    let filetime = current_filetime();
    let new_bytes = encode_approved_bytes(enabled, filetime);
    let old_bytes = current_raw.unwrap_or_default();

    // 5. Sinh mã giao dịch duy nhất
    let now_millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let change_id = format!("stu-{}", now_millis);

    let record = StartupHistoryRecord {
        change_id: change_id.clone(),
        item_id: item_id.to_string(),
        item_name: item_name.clone(),
        timestamp: now_iso8601(),
        action: if enabled { "enable" } else { "disable" }.to_string(),
        old_bytes: old_bytes.clone(),
        new_bytes: new_bytes.to_vec(),
        reverted: false,
    };

    // 6. Ghi trước vào lịch sử hoàn tác (write-ahead log)
    append_history_record(history_path, record.clone())?;

    // 7. Ghi vào Registry StartupApproved
    provider.write_approved_value(subkey, &item_name, &new_bytes)?;

    Ok(record.into())
}

/// Hoàn tác thao tác bật/tắt trước đó dựa trên change_id (S08-AC-07, AC-11)
pub fn startup_undo(
    provider: &dyn RegistryProvider,
    history_path: &Path,
    change_id: &str,
) -> Result<String, StartupError> {
    let mut history = load_history(history_path)?;
    let record = history
        .records
        .iter_mut()
        .find(|r| r.change_id == change_id)
        .ok_or_else(|| {
            StartupError::Internal(format!("Không tìm thấy bản ghi hoàn tác '{}'", change_id))
        })?;

    if record.reverted {
        return Ok("Đã hoàn tác trước đó".to_string());
    }

    let (scope, item_name) = parse_item_id(&record.item_id)?;
    let subkey = scope.approved_sub_key();

    // Nếu trước đó chưa từng có khóa StartupApproved (mặc định Windows), ta xóa giá trị thay vì ghi đè
    if record.old_bytes.is_empty() {
        provider.delete_approved_value(subkey, &item_name)?;
    } else {
        provider.write_approved_value(subkey, &item_name, &record.old_bytes)?;
    }

    record.reverted = true;
    super::history::save_history(history_path, &history)?;

    Ok("ok".to_string())
}

/// Lấy danh sách lịch sử các thao tác bật/tắt gần nhất
pub fn startup_history(
    history_path: &Path,
    limit: Option<usize>,
) -> Result<Vec<StartupChangeDto>, StartupError> {
    let history = load_history(history_path)?;
    let max = limit.unwrap_or(50);
    let dtos: Vec<StartupChangeDto> = history
        .records
        .into_iter()
        .rev()
        .take(max)
        .map(Into::into)
        .collect();
    Ok(dtos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup::provider::MemoryRegistryProvider;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }
    use std::fs;

    #[test]
    fn test_startup_set_enabled_and_undo_flow() {
        let temp_dir =
            std::env::temp_dir().join(format!("myoffice_s08_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);
        let history_file = temp_dir.join("startup-history.json");

        let provider = MemoryRegistryProvider::new();
        let subkey = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

        // Thêm mục Spotify vào HKCU Run (chưa có StartupApproved -> enabled)
        provider.add_run_entry(StartupScope::HkcuRun, "Spotify", "spotify.exe");

        // 1. Tắt Spotify: expected = Enabled -> thành công
        let change = startup_set_enabled(
            &provider,
            &history_file,
            "hkcu_run:Spotify",
            false,
            ItemState::Enabled,
        )
        .expect("Tắt Spotify thành công");

        assert_eq!(change.action, "disable");
        assert_eq!(change.old_bytes, Vec::<u8>::new());
        assert_eq!(change.new_bytes[0], 0x03);

        // Kiểm tra byte thực tế trong registry
        let written = provider
            .read_approved_value(subkey, "Spotify")
            .unwrap()
            .unwrap();
        assert_eq!(written[0], 0x03);

        // 2. Thử tắt lại khi đã disabled: expected = Enabled -> Lỗi tranh chấp E-STU-003
        let err_concurrent = startup_set_enabled(
            &provider,
            &history_file,
            "hkcu_run:Spotify",
            false,
            ItemState::Enabled,
        )
        .unwrap_err();
        assert_eq!(err_concurrent.code(), "E-STU-003");

        // 3. Hoàn tác (Undo)
        let undo_res =
            startup_undo(&provider, &history_file, &change.change_id).expect("Hoàn tác thành công");
        assert_eq!(undo_res, "ok");

        // Giá trị cũ rỗng -> đã bị xóa khỏi StartupApproved -> về lại enabled mặc định
        let after_undo = provider.read_approved_value(subkey, "Spotify").unwrap();
        assert!(after_undo.is_none());

        // 4. Thử tắt mục Keep (SecurityHealth) -> Bị chặn E-STU-001
        provider.add_run_entry(
            StartupScope::HklmRun,
            "SecurityHealth",
            "SecurityHealthSystray.exe",
        );
        let err_keep = startup_set_enabled(
            &provider,
            &history_file,
            "hklm_run:SecurityHealth",
            false,
            ItemState::Enabled,
        )
        .unwrap_err();
        assert_eq!(err_keep.code(), "E-STU-001");

        // Dọn dẹp tệp test
        remove_test_sandbox(&temp_dir);
    }
}
