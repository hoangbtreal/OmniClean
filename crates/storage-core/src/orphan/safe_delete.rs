//! Multi-platform safe deletion engine for orphan files.
//!
//! Enforces:
//! 1. Guard checks (not in `.git/`, file age > threshold).
//! 2. Platform-specific safe dispatch:
//!    - Windows: Windows Recycle Bin (SHFileOperationW).
//!    - WSL2: Linux Freedesktop Trash via `wsl.exe` (`trash-put` or `~/.local/share/Trash/`).
//!    - Linux native: Freedesktop Trash.
//! 3. Audit recording in SQLite.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use super::audit::record_orphan_action;
use super::platform::{wsl_unc_to_linux_path, ScanPlatform};
use super::OrphanFile;
use crate::error::OrphanError;

/// Checks if a file satisfies pre-deletion safety guards.
pub fn check_pre_deletion_guards(file_path: &Path, min_age_secs: u64) -> Result<(), OrphanError> {
    let path_str = file_path.to_string_lossy().replace('/', "\\");

    // 1. Must not be inside a .git directory
    if path_str.contains(r"\.git\") || path_str.ends_with(r"\.git") {
        return Err(OrphanError::InvalidPath {
            detail: "Không được phép xóa tệp tin nằm trong thư mục .git".to_string(),
        });
    }

    // 2. File must exist
    let meta = fs::metadata(file_path).map_err(|e| OrphanError::InvalidPath {
        detail: format!(
            "Không thể đọc siêu dữ liệu tệp {}: {}",
            file_path.display(),
            e
        ),
    })?;

    // 3. Minimum age check (default 1 hour = 3600s)
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if now.saturating_sub(modified) < min_age_secs {
        return Err(OrphanError::InvalidPath {
            detail: format!(
                "Tệp tin vừa được sửa đổi cách đây ít hơn {} giây. Bỏ qua để đảm bảo an toàn.",
                min_age_secs
            ),
        });
    }

    Ok(())
}

/// Sends a file to the Windows Recycle Bin using Shell API.
#[cfg(windows)]
fn send_to_windows_recycle_bin(path: &Path) -> Result<(), OrphanError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0); // Double null-termination

    let mut op = SHFILEOPSTRUCTW {
        hwnd: windows::Win32::Foundation::HWND(std::ptr::null_mut()),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR(std::ptr::null()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        fAnyOperationsAborted: Default::default(),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR(std::ptr::null()),
    };

    let ret = unsafe { SHFileOperationW(&mut op) };
    if ret != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(OrphanError::TrashFailed {
            detail: format!(
                "SHFileOperationW thất bại khi đưa `{}` vào Thùng rác (mã lỗi {})",
                path.display(),
                ret
            ),
        });
    }

    Ok(())
}

#[cfg(not(windows))]
fn send_to_windows_recycle_bin(_path: &Path) -> Result<(), OrphanError> {
    Err(OrphanError::TrashFailed {
        detail: "Recycle Bin của Windows không khả dụng trên môi trường không phải Windows"
            .to_string(),
    })
}

/// Sends a file inside WSL2 to the Linux Freedesktop Trash (~/.local/share/Trash/).
fn send_to_wsl_trash(distro: &str, file_path_unc: &str) -> Result<(), OrphanError> {
    let linux_path =
        wsl_unc_to_linux_path(file_path_unc, distro).ok_or_else(|| OrphanError::InvalidPath {
            detail: format!(
                "Không thể chuyển đổi UNC `{}` sang đường dẫn Linux",
                file_path_unc
            ),
        })?;

    // Script to move file to ~/.local/share/Trash and create .trashinfo
    let bash_script = format!(
        "trash-put '{p}' 2>/dev/null || ( \
            FNAME=$(basename '{p}') && \
            mkdir -p ~/.local/share/Trash/files ~/.local/share/Trash/info && \
            mv '{p}' ~/.local/share/Trash/files/ && \
            printf '[Trash Info]\\nPath={p}\\nDeletionDate=%s\\n' \"$(date +%Y-%m-%dT%H:%M:%S)\" > ~/.local/share/Trash/info/\"$FNAME\".trashinfo \
        )",
        p = linux_path.replace('\'', "'\\''")
    );

    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-d", distro, "--exec", "sh", "-c", &bash_script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output().map_err(|e| OrphanError::WslError {
        detail: format!("Lỗi gọi wsl.exe để đưa vào thùng rác: {}", e),
    })?;

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(OrphanError::TrashFailed {
            detail: format!("WSL trash script thất bại: {}", err_msg),
        });
    }

    Ok(())
}

/// Safely moves an orphan file to the appropriate platform Trash/Recycle Bin and records audit log.
pub fn safe_delete_orphan_file(
    item: &OrphanFile,
    audit_db_path: &Path,
    min_age_secs: u64,
) -> Result<(), OrphanError> {
    let file_path = Path::new(&item.path);

    // 1. Guard validation
    check_pre_deletion_guards(file_path, min_age_secs)?;

    // 2. Platform-specific dispatch
    match &item.platform {
        ScanPlatform::Windows => {
            send_to_windows_recycle_bin(file_path)?;
        }
        ScanPlatform::Wsl2 { distro } => {
            send_to_wsl_trash(distro, &item.path)?;
        }
        ScanPlatform::UbuntuNative => {
            // Native Linux: invoke trash-put or implement freedesktop trash directly
            #[cfg(target_os = "linux")]
            {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
                let trash_files = PathBuf::from(&home).join(".local/share/Trash/files");
                let trash_info = PathBuf::from(&home).join(".local/share/Trash/info");
                fs::create_dir_all(&trash_files)?;
                fs::create_dir_all(&trash_info)?;

                let fname = file_path.file_name().unwrap_or_default();
                let dest = trash_files.join(fname);
                fs::rename(file_path, &dest)?;

                let info_content = format!(
                    "[Trash Info]\nPath={}\nDeletionDate={}\n",
                    file_path.display(),
                    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S")
                );
                let info_file = trash_info.join(format!("{}.trashinfo", fname.to_string_lossy()));
                let _ = fs::write(info_file, info_content);
            }
            #[cfg(not(target_os = "linux"))]
            {
                return Err(OrphanError::TrashFailed {
                    detail: "Native Ubuntu trash is unavailable on this platform; refusing direct deletion"
                        .to_string(),
                });
            }
        }
    }

    // 3. Record audit
    let _ = record_orphan_action(audit_db_path, item, "safe_trash");

    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_pre_deletion_guards_rejects_git() {
        let p = Path::new(r"D:\SEMAS\myoffice\.git\refs\heads\main");
        assert!(check_pre_deletion_guards(p, 0).is_err());
    }
}
