use crate::cleanup::safety_shield::SafetyShield;
use crate::cleanup::windows::calculate_dir_size;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverAppFolder {
    pub id: String,
    pub app_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub category: String, // "LOCALAPPDATA", "ROAMING", "PROGRAMDATA"
    pub confidence_score: u32,
    pub safety_level: String, // "SAFE" | "CAUTION"
    pub safety_score: u32,
    pub reason: String,
    pub recommendation: String,
}

pub fn get_installed_app_names() -> HashSet<String> {
    let mut names = HashSet::new();

    let paths = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];

    for (root, subkey) in &paths {
        let base = RegKey::predef(*root);
        if let Ok(uninstall) = base.open_subkey(subkey) {
            for sub_name in uninstall.enum_keys().filter_map(|k| k.ok()) {
                if let Ok(entry) = uninstall.open_subkey(&sub_name) {
                    if let Ok(disp_name) = entry.get_value::<String, _>("DisplayName") {
                        let clean = disp_name.trim().to_lowercase();
                        if !clean.is_empty() {
                            names.insert(clean);
                        }
                    }
                }
            }
        }
    }

    names
}

pub fn scan_application_leftovers() -> Vec<LeftoverAppFolder> {
    let shield = SafetyShield::new();
    let installed_apps = get_installed_app_names();
    let mut leftovers = Vec::new();
    let mut seen_paths = HashSet::new();

    let scan_roots = [
        ("LOCALAPPDATA", std::env::var("LOCALAPPDATA").ok()),
        ("ROAMING", std::env::var("APPDATA").ok()),
        ("PROGRAMDATA", std::env::var("ProgramData").ok()),
    ];

    for (cat_name, root_opt) in &scan_roots {
        if let Some(ref root_str) = root_opt {
            let root_path = PathBuf::from(root_str);
            if let Ok(entries) = std::fs::read_dir(&root_path) {
                for entry in entries.filter_map(|e| e.ok()) {
                    let path = entry.path();
                    if path.is_dir() && !shield.is_system_protected(&path) {
                        let folder_name = match path.file_name() {
                            Some(n) => n.to_string_lossy().to_string(),
                            None => continue,
                        };

                        let folder_lower = folder_name.to_lowercase();
                        // Bỏ qua các folder hệ thống phổ biến trong AppData và ProgramData
                        if is_standard_system_dir(&folder_lower)
                            || is_guid_or_installer_cache(&folder_name)
                        {
                            continue;
                        }

                        let norm_path = path.to_string_lossy().to_lowercase();
                        if seen_paths.contains(&norm_path) {
                            continue;
                        }

                        // Kiểm tra xem folder này có khớp với ứng dụng nào đang cài đặt không
                        let is_installed = installed_apps
                            .iter()
                            .any(|app| app.contains(&folder_lower) || folder_lower.contains(app));

                        // Nếu không tìm thấy trong Registry Uninstall và không có file .exe trong folder
                        if !is_installed && !has_active_executable(&path) {
                            let size = calculate_dir_size(&path);
                            if size > 1024 * 1024 {
                                seen_paths.insert(norm_path);

                                let (safety_level, safety_score, recommendation) = match *cat_name {
                                    "LOCALAPPDATA" => (
                                        "SAFE".to_string(),
                                        95,
                                        "An toàn cao (95%): Thư mục đệm hoặc tệp tạm thời của ứng dụng đã gỡ bỏ. Xóa an toàn vào Thùng rác mà không ảnh hưởng đến hệ điều hành.".to_string(),
                                    ),
                                    "PROGRAMDATA" => (
                                        "SAFE".to_string(),
                                        90,
                                        "An toàn (90%): Dữ liệu dùng chung đã bị bỏ rơi của ứng dụng cũ. Khuyến nghị dọn dẹp để giải phóng dung lượng ổ C:.".to_string(),
                                    ),
                                    "ROAMING" => (
                                        "CAUTION".to_string(),
                                        80,
                                        "Cân nhắc (80%): Chứa cấu hình cá nhân hoặc hồ sơ người dùng của ứng dụng cũ. Nếu dự định cài lại ứng dụng này trong tương lai, bạn có thể giữ lại. Nếu đã bỏ hoàn toàn, bạn có thể an tâm xóa.".to_string(),
                                    ),
                                    _ => (
                                        "SAFE".to_string(),
                                        85,
                                        "An toàn để dọn dẹp vào Thùng rác.".to_string(),
                                    ),
                                };

                                let clean_id = format!(
                                    "leftover_{}_{}",
                                    cat_name.to_lowercase(),
                                    folder_lower
                                        .chars()
                                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                                        .collect::<String>()
                                );

                                leftovers.push(LeftoverAppFolder {
                                    id: clean_id,
                                    app_name: folder_name,
                                    path: path.to_string_lossy().to_string(),
                                    size_bytes: size,
                                    category: cat_name.to_string(),
                                    confidence_score: 85,
                                    safety_level,
                                    safety_score,
                                    reason: "Ứng dụng không còn tồn tại trong Registry cài đặt của Windows.".to_string(),
                                    recommendation,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    leftovers
}

fn is_standard_system_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    matches!(
        lower.as_str(),
        "microsoft"
            | "windows"
            | "programs"
            | "package cache"
            | "usoprivate"
            | "usoshared"
            | "windows app certification kit"
            | "windowsapps"
            | "windows nt"
            | "windows security"
            | "windows defender"
            | "temp"
            | "packages"
            | "connecteddevicesplatform"
            | "system"
            | "system32"
            | "assembly"
            | "cache"
            | "crypto"
            | "identities"
            | "myoffice"
            | "antigravity"
            | "dell"
            | "dell.usermode"
            | "chocolateyhttpcache"
            | "application data"
            | "common files"
    ) || lower.starts_with("microsoft")
        || lower.starts_with("windows")
        || lower.starts_with("dell")
}

fn is_guid_or_installer_cache(name: &str) -> bool {
    let clean = name.trim_matches('{').trim_matches('}');
    if clean.len() == 36 && clean.chars().filter(|c| *c == '-').count() == 4 {
        return clean.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    }
    false
}

fn has_active_executable(dir: &Path) -> bool {
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((curr, depth)) = stack.pop() {
        if depth > 3 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&curr) {
            for e in entries.filter_map(|e| e.ok()) {
                let p = e.path();
                if p.is_file() {
                    if let Some(ext) = p.extension() {
                        if ext.eq_ignore_ascii_case("exe") {
                            return true;
                        }
                    }
                } else if p.is_dir() && depth < 3 {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_leftovers_scan_smoke() {
        let items = scan_application_leftovers();
        println!("=== CURRENT LEFTOVERS COUNT: {} ===", items.len());
        for it in &items {
            println!(
                "  ITEM: {} | PATH: {} | SIZE: {} MB",
                it.app_name,
                it.path,
                it.size_bytes / 1_048_576
            );
        }
        for item in &items {
            assert!(!is_standard_system_dir(&item.app_name));
        }
    }
}
