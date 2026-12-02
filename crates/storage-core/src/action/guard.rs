//! Safety Guard module (S04-T03)
//!
//! Enforces dual-phase safety checks (during plan and immediately prior to moving each item).
//! Normalizes paths, checks individual components (case-insensitive), prevents path traversal
//! and rejects deletion of protected system paths and root locations.

use std::path::{Component, Path, PathBuf};

/// Information regarding an item's safety verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardVerdict {
    /// Safe to proceed.
    Allowed,
    /// Strictly blocked with reason explanation.
    Blocked { reason: String, code: &'static str },
}

/// Warning level for items that may need elevated confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarningLevel {
    Info,
    Confirm,
}

/// Warning generated during guard inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardWarning {
    pub level: WarningLevel,
    pub path: PathBuf,
    pub message: String,
    pub code: String,
}

/// Strips Windows verbatim prefix (`\\?\` or `\\?\UNC\`) and resolves simple `.` and `..`
#[must_use]
pub fn strip_verbatim_and_normalize(path: &Path) -> PathBuf {
    let path_str = path.to_string_lossy();
    let cleaned = if let Some(stripped) = path_str.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{stripped}")
    } else if let Some(stripped) = path_str.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        path_str.to_string()
    };

    let p = Path::new(&cleaned);
    let mut stack = Vec::new();

    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some(last) = stack.last() {
                    if matches!(last, Component::Normal(_)) {
                        stack.pop();
                        continue;
                    }
                }
                stack.push(comp);
            }
            _ => stack.push(comp),
        }
    }

    let mut out = PathBuf::new();
    for comp in stack {
        out.push(comp.as_os_str());
    }
    out
}

/// Checks whether a given path is an absolute root directory of a drive (e.g. `C:\`, `D:\`).
#[must_use]
pub fn is_volume_root(path: &Path) -> bool {
    let mut comps = path.components();
    matches!(
        (comps.next(), comps.next(), comps.next()),
        (Some(Component::Prefix(_)), Some(Component::RootDir), None)
            | (Some(Component::RootDir), None, None)
    )
}

/// Evaluates safety of an item path.
///
/// Returns `GuardVerdict::Allowed` if path can be planned/moved, or `GuardVerdict::Blocked`
/// with human-readable Vietnamese reason if strictly forbidden by Charter Invariant 4.
#[must_use]
pub fn evaluate_path_safety(
    path: &Path,
    attrs: Option<u32>,
    is_dir: bool,
    app_data_dir: Option<&Path>,
) -> GuardVerdict {
    let norm = strip_verbatim_and_normalize(path);

    // 1. Root directory check
    if is_volume_root(&norm) {
        return GuardVerdict::Blocked {
            reason: "Không được phép xóa hoặc di chuyển thư mục gốc của ổ đĩa".to_string(),
            code: "E-QUA-001",
        };
    }

    // 2. Reparse point (Junction/Symlink) or Cloud-only placeholder bit checks
    if let Some(flags) = attrs {
        // Bit 1: Reparse Point (0x400)
        if (flags & 0x0000_0400) != 0 {
            return GuardVerdict::Blocked {
                reason:
                    "Không thao tác trên điểm phân tích lại (Reparse Point / Junction / Symlink)"
                        .to_string(),
                code: "E-QUA-001",
            };
        }
        // Bit 2: Cloud placeholder / offline file (0x0010_0000 / STORAGE_PROVIDER bit)
        if (flags & 0x0010_0000) != 0 {
            return GuardVerdict::Blocked {
                reason: "Bỏ qua tệp giữ chỗ đám mây chỉ-có-trên-cloud (Cloud placeholder)"
                    .to_string(),
                code: "E-QUA-001",
            };
        }
    }

    // 3. Inspect component-by-component (lowercase string comparison)
    let comp_strings: Vec<String> = norm
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();

    if comp_strings.is_empty() {
        return GuardVerdict::Blocked {
            reason: "Đường dẫn không hợp lệ hoặc rỗng".to_string(),
            code: "E-QUA-001",
        };
    }

    // Protected top-level system folders (immediately under volume root)
    if let Some(first) = comp_strings.first() {
        let first_str = first.as_str();

        // Exact component check: Windows (does NOT block Windows2 or Windows_Old)
        if first_str == "windows" {
            return GuardVerdict::Blocked {
                reason: "Chặn tuyệt đối: Thư mục hệ thống Windows và các tệp bên trong".to_string(),
                code: "E-QUA-001",
            };
        }

        // Program Files / Program Files (x86)
        if first_str == "program files" || first_str == "program files (x86)" {
            return GuardVerdict::Blocked {
                reason: "Chặn tuyệt đối: Thư mục Program Files của hệ thống".to_string(),
                code: "E-QUA-001",
            };
        }

        // Recycle Bin & System Volume Information
        if first_str == "$recycle.bin" || first_str == "recycler" {
            return GuardVerdict::Blocked {
                reason: "Chặn tuyệt đối: Thư mục Thùng rác hệ thống ($Recycle.Bin)".to_string(),
                code: "E-QUA-001",
            };
        }

        if first_str == "system volume information" {
            return GuardVerdict::Blocked {
                reason: "Chặn tuyệt đối: Thư mục System Volume Information".to_string(),
                code: "E-QUA-001",
            };
        }

        // Quarantine Vault root directory itself
        if first_str == "$myoffice.quarantine" && comp_strings.len() == 1 {
            return GuardVerdict::Blocked {
                reason: "Chặn tuyệt đối: Không được phép xóa thư mục gốc Kho cách ly".to_string(),
                code: "E-QUA-001",
            };
        }

        // Windows Boot and Paging critical files
        if comp_strings.len() == 1 {
            let filename = first_str;
            let critical_boot_files = [
                "bootmgr",
                "bootnxt",
                "pagefile.sys",
                "hiberfil.sys",
                "swapfile.sys",
                "dumpstack.log",
            ];
            if critical_boot_files.contains(&filename) {
                return GuardVerdict::Blocked {
                    reason: format!("Chặn tuyệt đối tệp khởi động/bộ nhớ ảo hệ thống `{filename}`"),
                    code: "E-QUA-001",
                };
            }
        }
    }

    // 4. App Data Directory protection
    if let Some(app_dir) = app_data_dir {
        let norm_app = strip_verbatim_and_normalize(app_dir);
        let norm_app_str = norm_app.to_string_lossy().to_lowercase();
        let norm_str = norm.to_string_lossy().to_lowercase();
        if norm_str.starts_with(&norm_app_str) {
            // Also protect vault root
            if norm_str == norm_app_str || norm_str.ends_with(r"\vault") {
                return GuardVerdict::Blocked {
                    reason: "Chặn tuyệt đối: Thư mục dữ liệu hoặc kho của chính ứng dụng"
                        .to_string(),
                    code: "E-QUA-001",
                };
            }
        }
    }

    // 5. Default User Profile Special Folders
    // If the target is exactly Desktop/Documents/Pictures/Music/Videos/Downloads itself, block it.
    // However, files and folders INSIDE them ARE permitted.
    if is_dir && comp_strings.len() == 3 {
        // e.g. Users / <username> / Desktop
        if comp_strings[0] == "users" {
            let folder_name = comp_strings[2].as_str();
            let protected_profile_folders = [
                "desktop",
                "documents",
                "downloads",
                "pictures",
                "music",
                "videos",
                "contacts",
                "favorites",
                "links",
                "saved games",
                "searches",
            ];
            if protected_profile_folders.contains(&folder_name) {
                return GuardVerdict::Blocked {
                    reason: format!(
                        "Không được xóa chính thư mục hồ sơ `{folder_name}` (chỉ được xóa nội dung bên trong)"
                    ),
                    code: "E-QUA-001",
                };
            }
        }
    }

    GuardVerdict::Allowed
}

/// Checks warnings for allowed paths (e.g. OneDrive folder, hidden/system attributes, hardlink).
#[must_use]
pub fn check_path_warnings(
    path: &Path,
    attrs: Option<u32>,
    nlink: Option<u32>,
) -> Vec<GuardWarning> {
    let mut warnings = Vec::new();
    let norm = strip_verbatim_and_normalize(path);
    let norm_str = norm.to_string_lossy().to_lowercase();

    // 1. OneDrive folder detection via environment variables
    let onedrive_vars = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];
    for var in onedrive_vars {
        if let Ok(val) = std::env::var(var) {
            let val_norm = strip_verbatim_and_normalize(Path::new(&val));
            let val_str = val_norm.to_string_lossy().to_lowercase();
            if !val_str.is_empty() && norm_str.starts_with(&val_str) {
                warnings.push(GuardWarning {
                    level: WarningLevel::Confirm,
                    path: path.to_path_buf(),
                    message:
                        "Mục nằm trong thư mục OneDrive: thao tác có thể đồng bộ xóa lên đám mây"
                            .to_string(),
                    code: "cloud_sync".to_string(),
                });
                break;
            }
        }
    }

    // 2. Hidden or System attributes
    if let Some(flags) = attrs {
        let is_hidden = (flags & 0x0000_0002) != 0;
        let is_system = (flags & 0x0000_0004) != 0;
        if is_hidden || is_system {
            warnings.push(GuardWarning {
                level: WarningLevel::Confirm,
                path: path.to_path_buf(),
                message: "Mục có thuộc tính Ẩn hoặc Hệ thống".to_string(),
                code: "hidden_or_system".to_string(),
            });
        }
    }

    // 3. Multi-link hardlink
    if let Some(links) = nlink {
        if links > 1 {
            warnings.push(GuardWarning {
                level: WarningLevel::Info,
                path: path.to_path_buf(),
                message: format!("Mục có {links} liên kết cứng: xóa mục này có thể chưa giải phóng dung lượng đĩa"),
                code: "hardlink".to_string(),
            });
        }
    }

    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s04_ac_01_guard_blocks_system_paths_and_does_not_block_windows2() {
        // 1. Root volume
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"\\?\D:\"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));

        // 2. Windows system folder and sub-files
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\Windows"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\Windows\System32\cmd.exe"), None, false, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"c:\windows\temp\foo.tmp"), None, false, None),
            GuardVerdict::Blocked { .. }
        ));

        // 3. MUST NOT BLOCK Windows2 or Windows_Old
        assert_eq!(
            evaluate_path_safety(Path::new(r"C:\Windows2\my_file.txt"), None, false, None),
            GuardVerdict::Allowed
        );
        assert_eq!(
            evaluate_path_safety(Path::new(r"C:\Windows_Old\custom.log"), None, false, None),
            GuardVerdict::Allowed
        );

        // 4. Program Files & Program Files (x86)
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\Program Files"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(
                Path::new(r"C:\Program Files (x86)\App\app.exe"),
                None,
                false,
                None
            ),
            GuardVerdict::Blocked { .. }
        ));

        // 5. System Volume Information & $Recycle.Bin
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\$Recycle.Bin\S-1-5-21"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\System Volume Information"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));

        // 6. Boot / Paging files
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\pagefile.sys"), None, false, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\bootmgr"), None, false, None),
            GuardVerdict::Blocked { .. }
        ));

        // 7. Path traversal with .. normalized
        assert!(matches!(
            evaluate_path_safety(
                Path::new(r"C:\Users\User\..\..\Windows\cmd.exe"),
                None,
                false,
                None
            ),
            GuardVerdict::Blocked { .. }
        ));

        // 8. User profile root folders vs files inside
        // Profile folder itself -> blocked
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\Users\John\Desktop"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        assert!(matches!(
            evaluate_path_safety(Path::new(r"C:\Users\John\Downloads"), None, true, None),
            GuardVerdict::Blocked { .. }
        ));
        // Files inside profile folder -> allowed!
        assert_eq!(
            evaluate_path_safety(
                Path::new(r"C:\Users\John\Desktop\report.docx"),
                None,
                false,
                None
            ),
            GuardVerdict::Allowed
        );
        assert_eq!(
            evaluate_path_safety(
                Path::new(r"C:\Users\John\Downloads\setup.exe"),
                None,
                false,
                None
            ),
            GuardVerdict::Allowed
        );
    }

    #[test]
    fn s04_ac_12_guard_flags_cloud_placeholder_and_onedrive_warning() {
        // Bit 2 (0x0010_0000) cloud placeholder -> strictly blocked
        let cloud_attrs = 0x0010_0000;
        assert!(matches!(
            evaluate_path_safety(
                Path::new(r"C:\Data\cloud.pdf"),
                Some(cloud_attrs),
                false,
                None
            ),
            GuardVerdict::Blocked { .. }
        ));

        // Bit 1 (0x0000_0400) reparse point -> strictly blocked
        let reparse_attrs = 0x0000_0400;
        assert!(matches!(
            evaluate_path_safety(
                Path::new(r"C:\Data\junction_link"),
                Some(reparse_attrs),
                true,
                None
            ),
            GuardVerdict::Blocked { .. }
        ));

        // Normal file -> allowed
        assert_eq!(
            evaluate_path_safety(Path::new(r"C:\Data\local.pdf"), Some(32), false, None),
            GuardVerdict::Allowed
        );

        // OneDrive warning test
        std::env::set_var("OneDrive", r"C:\Users\John\OneDrive");
        let warnings = check_path_warnings(
            Path::new(r"C:\Users\John\OneDrive\docs\test.txt"),
            None,
            None,
        );
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "cloud_sync");
        assert_eq!(warnings[0].level, WarningLevel::Confirm);

        // Hidden/system warning test
        let hidden_warnings = check_path_warnings(Path::new(r"C:\Data\hidden.txt"), Some(2), None);
        assert!(hidden_warnings.iter().any(|w| w.code == "hidden_or_system"));

        // Hardlink warning test
        let link_warnings = check_path_warnings(Path::new(r"C:\Data\linked.txt"), None, Some(3));
        assert!(link_warnings.iter().any(|w| w.code == "hardlink"));
    }
}
