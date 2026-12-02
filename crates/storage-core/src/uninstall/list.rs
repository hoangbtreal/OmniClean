//! Installed application enumeration and classification (`S11-AC-01` .. `S11-AC-03`)

use std::collections::HashSet;
use std::path::Path;
use walkdir::WalkDir;

use super::error::UninstallError;
use super::provider::{compute_app_id, UninstallRegistryProvider};
use super::types::{AppClass, AppKind, InstalledApp, RawUninstallEntry};
use crate::db::GlobalDb;

/// Seed list of blocked applications (never uninstall via Omniclean)
pub fn check_blocked_reason(entry: &RawUninstallEntry) -> Option<String> {
    if entry.no_remove {
        return Some("Ứng dụng được đánh dấu không cho phép gỡ (NoRemove = 1)".to_string());
    }
    let lower = entry.display_name.trim().to_lowercase();
    if lower.contains("microsoft edge webview2 runtime") || lower.contains("webview2 runtime") {
        return Some(
            "Omniclean và nhiều ứng dụng Windows phụ thuộc vào Microsoft Edge WebView2 Runtime"
                .to_string(),
        );
    }
    if lower == "myoffice" || lower.contains("omniclean") {
        return Some("Không thể tự gỡ cài đặt chính ứng dụng đang chạy".to_string());
    }
    None
}

/// Check if an entry should be classified as `Hidden`
pub fn is_hidden_entry(entry: &RawUninstallEntry) -> bool {
    if entry.system_component {
        return true;
    }
    if !entry.parent_key_name.trim().is_empty() {
        return true;
    }
    let rel = entry.release_type.trim().to_lowercase();
    if rel == "update" || rel == "hotfix" || rel == "security update" {
        return true;
    }
    false
}

/// Seed list of shared runtimes / drivers that trigger a warning (`AppClass::Warn`)
pub fn check_warn_messages(entry: &RawUninstallEntry) -> Vec<String> {
    let lower = entry.display_name.trim().to_lowercase();
    let pub_lower = entry.publisher.trim().to_lowercase();
    let mut warnings = Vec::new();

    let is_shared_runtime = lower.contains("visual c++")
        || lower.contains("redistributable")
        || lower.contains(".net runtime")
        || lower.contains(".net desktop runtime")
        || lower.contains("directx")
        || lower.contains("java runtime")
        || lower.contains("java(tm)");

    let is_driver =
        (pub_lower.contains("nvidia") || pub_lower.contains("amd") || pub_lower.contains("intel"))
            && lower.contains("driver");

    if is_shared_runtime || is_driver {
        warnings.push(
            "Thành phần dùng chung hoặc trình điều khiển: các ứng dụng khác có thể cần thành phần này để hoạt động."
                .to_string(),
        );
    }
    warnings
}

/// Check if a directory path is dangerous (drive root, Windows, Program Files root, User profile root)
pub fn is_dangerous_root(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();

    if norm.is_empty() || norm.len() <= 2 {
        return true; // e.g. "C:"
    }

    let mut dangerous = vec![
        r"c:\windows".to_string(),
        r"c:\program files".to_string(),
        r"c:\program files (x86)".to_string(),
        r"c:\programdata".to_string(),
        r"c:\users".to_string(),
    ];

    for env_key in [
        "SystemRoot",
        "WINDIR",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let clean = val.trim_end_matches(['\\', '/']).to_lowercase();
            if !clean.is_empty() {
                dangerous.push(clean);
            }
        }
    }

    dangerous.iter().any(|d| d == &norm)
}

/// Measure directory size safely (ignoring symlinks / cloud placeholders)
pub fn measure_dir_safe(dir: &Path) -> (u64, u64) {
    if !dir.is_dir() || is_dangerous_root(dir) {
        return (0, 0);
    }
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total_bytes += meta.len();
                total_files += 1;
            }
        }
    }
    (total_bytes, total_files)
}

/// Collect running process executable paths on Windows (read-only) to warn if app is currently active
#[cfg(windows)]
fn get_running_exe_prefixes() -> HashSet<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut paths = HashSet::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    if entry.th32ProcessID > 4 {
                        if let Ok(proc_handle) = OpenProcess(
                            PROCESS_QUERY_LIMITED_INFORMATION,
                            false,
                            entry.th32ProcessID,
                        ) {
                            let mut buf = [0u16; 512];
                            let mut len = buf.len() as u32;
                            if QueryFullProcessImageNameW(
                                proc_handle,
                                PROCESS_NAME_FORMAT(0),
                                windows::core::PWSTR(buf.as_mut_ptr()),
                                &mut len,
                            )
                            .is_ok()
                            {
                                let s =
                                    String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                                paths.insert(s);
                            }
                            let _ = CloseHandle(proc_handle);
                        }
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
    paths
}

#[cfg(not(windows))]
fn get_running_exe_prefixes() -> HashSet<String> {
    HashSet::new()
}

/// Enumerate and classify installed Win32 applications
pub fn uninstall_list(
    reg: &dyn UninstallRegistryProvider,
    _index: Option<&GlobalDb>,
    include_hidden: bool,
) -> Result<Vec<InstalledApp>, UninstallError> {
    let raw_entries = reg.list_uninstall_entries()?;
    let running_exes = get_running_exe_prefixes();

    let mut apps = Vec::new();
    for entry in raw_entries {
        if entry.display_name.trim().is_empty() {
            continue;
        }

        let hidden = is_hidden_entry(&entry);
        if hidden && !include_hidden {
            continue;
        }

        let blocked_reason = check_blocked_reason(&entry);
        let mut warnings = check_warn_messages(&entry);

        let class = if hidden && entry.system_component {
            // SystemComponent stays blocked from uninstall even if shown
            AppClass::Hidden
        } else if hidden {
            AppClass::Hidden
        } else if blocked_reason.is_some() {
            AppClass::Blocked
        } else if !warnings.is_empty() {
            AppClass::Warn
        } else {
            AppClass::Normal
        };

        let effective_blocked = if hidden && entry.system_component {
            Some("Thành phần hệ thống Windows (SystemComponent = 1), không cho phép gỡ".to_string())
        } else {
            blocked_reason
        };

        let clean_loc = entry
            .install_location
            .trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .to_string();

        let is_running = if !clean_loc.is_empty() && !is_dangerous_root(Path::new(&clean_loc)) {
            let loc_prefix = format!("{}\\", clean_loc.to_lowercase());
            running_exes.iter().any(|p| p.starts_with(&loc_prefix))
        } else {
            false
        };

        if is_running {
            warnings
                .push("Ứng dụng này hiện đang chạy. Hãy đóng ứng dụng trước khi gỡ.".to_string());
        }

        // Measure real_size when InstallLocation is valid and safe
        let real_size = if !clean_loc.is_empty()
            && Path::new(&clean_loc).is_dir()
            && !is_dangerous_root(Path::new(&clean_loc))
        {
            let (bytes, _) = measure_dir_safe(Path::new(&clean_loc));
            Some(bytes)
        } else {
            None
        };

        let estimated_size = entry.estimated_size_kb.map(|kb| kb * 1024);
        let kind = if entry.windows_installer {
            AppKind::Msi
        } else {
            AppKind::Exe
        };

        apps.push(InstalledApp {
            id: compute_app_id(entry.scope, &entry.key_name),
            scope: entry.scope,
            scope_label: entry.scope.label().to_string(),
            key_name: entry.key_name,
            name: entry.display_name,
            version: entry.display_version,
            publisher: entry.publisher,
            install_date: entry.install_date,
            install_location: clean_loc,
            real_size,
            estimated_size,
            kind,
            class,
            warnings,
            blocked_reason: effective_blocked,
            is_running,
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    Ok(apps)
}
