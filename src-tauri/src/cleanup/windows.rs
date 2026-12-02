use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;

// 1. Lấy dung lượng đĩa cứng bằng Win32 API native GetDiskFreeSpaceExW (Không PowerShell, không hardcode)
pub fn get_disk_space_bytes(drive: &str) -> (u64, u64) {
    let mut drive_path = drive.to_string();
    if !drive_path.ends_with('\\') {
        drive_path.push('\\');
    }

    let wide: Vec<u16> = OsStr::new(&drive_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut free_bytes_available: u64 = 0;
    let mut total_number_of_bytes: u64 = 0;
    let mut total_number_of_free_bytes: u64 = 0;

    unsafe {
        let success = windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_bytes_available,
            &mut total_number_of_bytes,
            &mut total_number_of_free_bytes,
        );
        if success != 0 {
            return (free_bytes_available, total_number_of_bytes);
        }
    }

    (0, 0)
}

// 2. Tính dung lượng thư mục an toàn, bỏ qua NTFS Junctions / Symlinks
pub fn calculate_dir_size(path: &Path) -> u64 {
    let mut total_size = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_symlink() {
                    continue; // Chống lặp vô tận do NTFS Junctions / Symlinks
                }
                if file_type.is_dir() {
                    if p.ends_with("target") || p.ends_with(".git") {
                        continue;
                    }
                    total_size += calculate_dir_size(&p);
                } else if let Ok(metadata) = entry.metadata() {
                    total_size += metadata.len();
                }
            }
        }
    }
    total_size
}

// 3. Xóa an toàn đưa vào Windows Recycle Bin (SHFileOperationW với FOF_ALLOWUNDO)
pub fn send_to_recycle_bin(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }

    // Windows SHFileOperationW yêu cầu chuỗi double-null terminated (pFrom)
    let path_str = path.to_string_lossy();
    let mut wide: Vec<u16> = OsStr::new(&*path_str).encode_wide().collect();
    wide.push(0);
    wide.push(0); // Double null-terminator

    let mut file_op = windows_sys::Win32::UI::Shell::SHFILEOPSTRUCTW {
        hwnd: 0,
        wFunc: windows_sys::Win32::UI::Shell::FO_DELETE,
        pFrom: wide.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (windows_sys::Win32::UI::Shell::FOF_ALLOWUNDO
            | windows_sys::Win32::UI::Shell::FOF_NOCONFIRMATION
            | windows_sys::Win32::UI::Shell::FOF_SILENT
            | windows_sys::Win32::UI::Shell::FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };

    unsafe {
        let result = windows_sys::Win32::UI::Shell::SHFileOperationW(&mut file_op);
        if result == 0 && file_op.fAnyOperationsAborted == 0 {
            Ok(())
        } else {
            Err(format!("Lỗi khi đưa vào Thùng rác (Mã lỗi: {})", result))
        }
    }
}

pub fn make_path_writable_recursive(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            if let Ok(metadata) = p.metadata() {
                let mut perms = metadata.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&p, perms);
                }
            }
            if p.is_dir() {
                make_path_writable_recursive(&p);
            }
        }
    }
    if let Ok(metadata) = dir.metadata() {
        let mut perms = metadata.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(dir, perms);
        }
    }
}

pub fn robust_delete_dir(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }

    // 1. Thử đưa toàn bộ thư mục vào Thùng rác
    let _ = send_to_recycle_bin(path);
    if !path.exists() {
        return Ok(());
    }

    // 2. Gỡ cờ Read-Only trên toàn bộ cây thư mục
    make_path_writable_recursive(path);

    // 3. Thử std::fs::remove_dir_all
    let _ = fs::remove_dir_all(path);
    if !path.exists() {
        return Ok(());
    }

    // 4. Fallback cmd rmdir /s /q
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let output = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q", &path.to_string_lossy()])
            .creation_flags(0x08000000)
            .output();

        if !path.exists() {
            return Ok(());
        }

        let err_msg = output
            .ok()
            .and_then(|o| String::from_utf8(o.stderr).ok())
            .unwrap_or_default();
        let detail = if err_msg.trim().is_empty() {
            "Quyền truy cập bị từ chối hoặc thư mục đang bị khóa bởi tiến trình khác"
        } else {
            err_msg.trim()
        };
        Err(format!("{}: {}", path.display(), detail))
    }
    #[cfg(not(windows))]
    {
        Err(format!("{}: Không thể xóa thư mục", path.display()))
    }
}

// 4. Chạy Disk Cleanup của Windows
pub fn run_cleanmgr() -> bool {
    Command::new("cleanmgr.exe")
        .arg("/verylowdisk")
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
