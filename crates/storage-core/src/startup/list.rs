use super::decode::decode_approved_bytes;
use super::kb::StartupKnowledgeBase;
use super::provider::RegistryProvider;
use super::types::{StartupItemDto, StartupScope};
use crate::error::StartupError;
use std::path::{Path, PathBuf};

/// Tách đường dẫn tệp thực thi từ chuỗi lệnh khởi động Windows
pub fn parse_target_path(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Trường hợp có dấu ngoặc kép: "C:\Program Files\App\app.exe" --arg
    if let Some(without_open_quote) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = without_open_quote.find('"') {
            let inside = &without_open_quote[..end_quote];
            return Some(PathBuf::from(inside));
        }
    }

    // 2. Trường hợp đường dẫn nguyên bản tồn tại trên đĩa (kể cả có khoảng trắng)
    let direct_path = Path::new(trimmed);
    if direct_path.exists() {
        return Some(direct_path.to_path_buf());
    }

    // 3. Trường hợp không có ngoặc kép nhưng có đuôi .exe
    let lower = trimmed.to_ascii_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        let exe_candidate = trimmed[..exe_idx + 4].trim();
        let path = PathBuf::from(exe_candidate);
        if path.exists() {
            return Some(path);
        }
        // Kể cả tệp chưa tạo/tồn tại, nếu có đuôi .exe rõ ràng thì ưu tiên lấy đến .exe
        return Some(path);
    }

    // 4. Fallback: tách khoảng trắng đầu tiên
    let first_part = trimmed.split_whitespace().next()?;
    Some(PathBuf::from(first_part))
}

/// Liệt kê toàn bộ các mục khởi động từ 5 nguồn cấu hình hệ thống
pub fn list_startup_items(
    provider: &dyn RegistryProvider,
) -> Result<Vec<StartupItemDto>, StartupError> {
    let mut items = Vec::new();

    // 1. Liệt kê từ Registry Run (HKCU Run, HKLM Run, HKLM Run32)
    let run_scopes = [
        StartupScope::HkcuRun,
        StartupScope::HklmRun,
        StartupScope::HklmRun32,
    ];

    for &scope in &run_scopes {
        let entries = provider.read_run_entries(scope)?;
        for (name, command) in entries {
            let target_path = parse_target_path(&command);
            let file_exists = target_path.as_ref().map(|p| p.exists()).unwrap_or(false);
            let publisher = target_path
                .as_ref()
                .and_then(|p| provider.get_file_publisher(p));

            let subkey = scope.approved_sub_key();
            let approved_data = provider.read_approved_value(subkey, &name)?;
            let (state, can_toggle, _) = decode_approved_bytes(approved_data.as_deref());

            let id = format!(
                "{}:{}",
                serde_json::to_string(&scope)
                    .unwrap_or_default()
                    .trim_matches('"'),
                name
            );
            let kb = StartupKnowledgeBase::global();
            let (recommendation, reason, _) =
                kb.match_item(&name, target_path.as_ref().and_then(|p| p.to_str()));

            items.push(StartupItemDto {
                id,
                name,
                command,
                scope,
                scope_display: scope.display_name().to_string(),
                state,
                can_toggle,
                recommendation,
                reason,
                publisher,
                file_exists,
                target_path: target_path.map(|p| p.to_string_lossy().to_string()),
            });
        }
    }

    // 2. Liệt kê từ Startup Folders (FolderUser, FolderCommon)
    let folder_scopes = [StartupScope::FolderUser, StartupScope::FolderCommon];

    for &scope in &folder_scopes {
        let entries = provider.read_startup_folder_entries(scope)?;
        for (name, path) in entries {
            let command = path.to_string_lossy().to_string();
            let file_exists = path.exists();
            let publisher = provider.get_file_publisher(&path);

            let subkey = scope.approved_sub_key();
            let approved_data = provider.read_approved_value(subkey, &name)?;
            let (state, can_toggle, _) = decode_approved_bytes(approved_data.as_deref());

            let id = format!(
                "{}:{}",
                serde_json::to_string(&scope)
                    .unwrap_or_default()
                    .trim_matches('"'),
                name
            );
            let kb = StartupKnowledgeBase::global();
            let (recommendation, reason, _) = kb.match_item(&name, Some(&command));

            items.push(StartupItemDto {
                id,
                name,
                command,
                scope,
                scope_display: scope.display_name().to_string(),
                state,
                can_toggle,
                recommendation,
                reason,
                publisher,
                file_exists,
                target_path: Some(path.to_string_lossy().to_string()),
            });
        }
    }

    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup::provider::MemoryRegistryProvider;
    use crate::startup::ItemState;

    #[test]
    fn test_parse_target_path() {
        assert_eq!(
            parse_target_path(r#""C:\Program Files\Spotify\Spotify.exe" --minimized"#),
            Some(PathBuf::from(r"C:\Program Files\Spotify\Spotify.exe"))
        );
        assert_eq!(
            parse_target_path(r"C:\Windows\System32\cmd.exe /c start"),
            Some(PathBuf::from(r"C:\Windows\System32\cmd.exe"))
        );
        assert_eq!(parse_target_path(""), None);
    }

    #[test]
    fn test_list_startup_items_ac01_ac02_ac06() {
        let provider = MemoryRegistryProvider::new();

        // 1. Thêm mục HKCU Run (mặc định chưa có StartupApproved -> enabled)
        provider.add_run_entry(
            StartupScope::HkcuRun,
            "Spotify",
            r#""C:\Users\User\AppData\Roaming\Spotify\Spotify.exe" --minimized"#,
        );

        // 2. Thêm mục HKLM Run đã bị tắt (DWORD 3 trong StartupApproved\Run)
        provider.add_run_entry(
            StartupScope::HklmRun,
            "Discord",
            r"C:\Users\User\AppData\Local\Discord\Update.exe --processStart Discord.exe",
        );
        let mut disabled_bytes = [0u8; 12];
        disabled_bytes[0] = 0x03;
        provider.set_approved_raw(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            "Discord",
            disabled_bytes.to_vec(),
        );

        // 3. Thêm mục có DWORD lạ (S08-AC-02: DWORD khác 2, 6, 3 -> Unknown, can_toggle = false)
        provider.add_run_entry(StartupScope::HkcuRun, "WeirdApp", r"C:\Tools\weird.exe");
        let mut weird_bytes = [0u8; 12];
        weird_bytes[0] = 0x01; // DWORD 1
        provider.set_approved_raw(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            "WeirdApp",
            weird_bytes.to_vec(),
        );

        // 4. Thêm mục trong Startup Folder
        provider.add_folder_entry(
            StartupScope::FolderUser,
            "MyScript.lnk",
            PathBuf::from(r"C:\Users\User\Startup\MyScript.lnk"),
        );

        let items = list_startup_items(&provider).expect("Liệt kê mục khởi động thành công");
        assert_eq!(items.len(), 4);

        // Spotify: Enabled, can_toggle = true
        let spotify = items.iter().find(|i| i.name == "Spotify").unwrap();
        assert_eq!(spotify.state, ItemState::Enabled);
        assert!(spotify.can_toggle);
        assert_eq!(spotify.scope, StartupScope::HkcuRun);

        // Discord: Disabled, can_toggle = true
        let discord = items.iter().find(|i| i.name == "Discord").unwrap();
        assert_eq!(discord.state, ItemState::Disabled);
        assert!(discord.can_toggle);
        assert_eq!(discord.scope, StartupScope::HklmRun);

        // WeirdApp: Unknown, can_toggle = false (S08-AC-02)
        let weird = items.iter().find(|i| i.name == "WeirdApp").unwrap();
        assert_eq!(weird.state, ItemState::Unknown);
        assert!(!weird.can_toggle);

        // MyScript.lnk: Enabled (default)
        let lnk = items.iter().find(|i| i.name == "MyScript.lnk").unwrap();
        assert_eq!(lnk.state, ItemState::Enabled);
        assert!(lnk.can_toggle);
        assert_eq!(lnk.scope, StartupScope::FolderUser);
    }
}
