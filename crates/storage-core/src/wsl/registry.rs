use std::path::{Path, PathBuf};
use tracing::{debug, warn};

use super::types::{WslDistro, WslError};

/// Chuẩn hóa đường dẫn base_path: bỏ tiền tố verbatim `\\?\` nếu có.
pub fn normalize_base_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(stripped) = trimmed.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Kiểm tra thuộc tính sparse của một tệp trên đĩa Windows.
#[cfg(windows)]
pub fn check_is_sparse_file(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let attrs = meta.file_attributes();
        // 0x00000200 = FILE_ATTRIBUTE_SPARSE_FILE
        (attrs & 0x0000_0200) != 0
    } else {
        false
    }
}

#[cfg(not(windows))]
pub fn check_is_sparse_file(_path: &Path) -> bool {
    false
}

/// Chuyển đổi dữ liệu thô từ registry thành cấu trúc WslDistro hoàn chỉnh.
pub fn parse_distro_entry(
    guid: String,
    name: String,
    version: u32,
    base_path_raw: String,
    vhdx_exists: bool,
    vhdx_bytes: u64,
    is_sparse: bool,
) -> Option<WslDistro> {
    // Chỉ xử lý bản phân phối WSL2
    if version != 2 {
        debug!(
            "Bỏ qua bản phân phối {} (GUID {}) vì Version = {} (không phải WSL2)",
            name, guid, version
        );
        return None;
    }

    let clean_base = normalize_base_path(&base_path_raw);
    let vhdx_path = PathBuf::from(&clean_base)
        .join("ext4.vhdx")
        .to_string_lossy()
        .into_owned();

    let is_docker = name.to_lowercase().starts_with("docker-desktop");
    let mut can_compact = true;
    let mut blocked_reason = None;

    if is_docker {
        can_compact = false;
        blocked_reason = Some("Đĩa của Docker Desktop (được Docker quản lý riêng)".into());
    } else if !vhdx_exists {
        can_compact = false;
        blocked_reason = Some("Không tìm thấy tệp ext4.vhdx trên đĩa".into());
    } else if is_sparse {
        can_compact = false;
        blocked_reason = Some(
            "Đĩa có cờ sparse, cần chuyển về thường trước bằng 'wsl --manage <distro> --set-sparse false'".into(),
        );
    }

    Some(WslDistro {
        id: guid,
        name,
        version,
        vhdx_path,
        vhdx_bytes,
        sparse: is_sparse,
        is_docker,
        can_compact,
        blocked_reason,
    })
}

/// Liệt kê các bản phân phối WSL2 từ Windows Registry.
#[cfg(windows)]
pub fn wsl_list() -> Result<Vec<WslDistro>, WslError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let subkey_path: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\0"
        .encode_utf16()
        .collect();

    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_path.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };

    if status != ERROR_SUCCESS {
        return Err(WslError::NoDistro(format!(
            "Không mở được khóa Registry Lxss (mã lỗi: {})",
            status.0
        )));
    }

    let mut distros = Vec::new();
    let mut index = 0u32;
    let mut name_buf = [0u16; 256];

    loop {
        let mut name_len = name_buf.len() as u32;
        let enum_status = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };

        if enum_status == ERROR_NO_MORE_ITEMS {
            break;
        }

        if enum_status == ERROR_SUCCESS {
            let guid_str = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if let Ok(Some(distro)) = read_distro_subkey(hkey, &guid_str) {
                distros.push(distro);
            }
        } else {
            warn!(
                "RegEnumKeyExW gặp lỗi tại index {}: {}",
                index, enum_status.0
            );
        }

        index += 1;
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }

    Ok(distros)
}

#[cfg(windows)]
fn read_distro_subkey(
    parent: windows::Win32::System::Registry::HKEY,
    guid: &str,
) -> Result<Option<WslDistro>, WslError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, KEY_READ};

    let mut sub_hkey = HKEY::default();
    let mut guid_w: Vec<u16> = guid.encode_utf16().collect();
    guid_w.push(0);

    let status = unsafe {
        RegOpenKeyExW(
            parent,
            PCWSTR(guid_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut sub_hkey,
        )
    };

    if status != ERROR_SUCCESS {
        return Ok(None);
    }

    let name = read_reg_string(sub_hkey, "DistributionName").unwrap_or_default();
    let base_path = read_reg_string(sub_hkey, "BasePath").unwrap_or_default();
    let version = read_reg_dword(sub_hkey, "Version").unwrap_or(0);

    unsafe {
        let _ = RegCloseKey(sub_hkey);
    }

    if name.is_empty() || base_path.is_empty() {
        return Ok(None);
    }

    let clean_base = normalize_base_path(&base_path);
    let vhdx_candidate = PathBuf::from(&clean_base).join("ext4.vhdx");
    let vhdx_exists = vhdx_candidate.exists();
    let vhdx_bytes = if vhdx_exists {
        std::fs::metadata(&vhdx_candidate)
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    let is_sparse = check_is_sparse_file(&vhdx_candidate);

    Ok(parse_distro_entry(
        guid.to_string(),
        name,
        version,
        base_path,
        vhdx_exists,
        vhdx_bytes,
        is_sparse,
    ))
}

#[cfg(windows)]
fn read_reg_string(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_SZ};

    let mut val_name_w: Vec<u16> = val_name.encode_utf16().collect();
    val_name_w.push(0);

    let mut val_type = REG_SZ;
    let mut data_len = 0u32;

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut data_len),
        )
    };

    if status != ERROR_SUCCESS || data_len == 0 {
        return None;
    }

    let u16_count = (data_len as usize) / 2;
    let mut buf = vec![0u16; u16_count];

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut data_len),
        )
    };

    if status == ERROR_SUCCESS {
        // Cắt bỏ ký tự null byte kết thúc chuỗi
        while let Some(&0) = buf.last() {
            buf.pop();
        }
        Some(String::from_utf16_lossy(&buf))
    } else {
        None
    }
}

#[cfg(windows)]
fn read_reg_dword(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD};

    let mut val_name_w: Vec<u16> = val_name.encode_utf16().collect();
    val_name_w.push(0);

    let mut val_type = REG_DWORD;
    let mut val = 0u32;
    let mut data_len = std::mem::size_of::<u32>() as u32;

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut data_len),
        )
    };

    if status == ERROR_SUCCESS {
        Some(val)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn wsl_list() -> Result<Vec<WslDistro>, WslError> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s07_ac_01_parse_distro_entry_wsl2_and_docker() {
        // 1. Distro WSL2 hợp lệ (Ubuntu)
        let distro = parse_distro_entry(
            "{6f1040e8-1ae4-4dc5-88e1-a9287cfeb6b2}".into(),
            "Ubuntu".into(),
            2,
            r"\\?\C:\Users\DELL\AppData\Local\wsl\ubuntu".into(),
            true,
            20_000_000_000,
            false,
        )
        .expect("Phải parse được WSL2");

        assert_eq!(distro.name, "Ubuntu");
        assert_eq!(distro.version, 2);
        assert_eq!(
            distro.vhdx_path,
            r"C:\Users\DELL\AppData\Local\wsl\ubuntu\ext4.vhdx"
        );
        assert!(!distro.is_docker);
        assert!(!distro.sparse);
        assert!(distro.can_compact);
        assert!(distro.blocked_reason.is_none());

        // 2. Distro Docker Desktop (bị chặn compact)
        let docker = parse_distro_entry(
            "{9974e484-9322-4166-b739-7d54e04b9e4e}".into(),
            "docker-desktop".into(),
            2,
            r"D:\DockerDesktopWSL\main".into(),
            true,
            5_000_000_000,
            false,
        )
        .expect("Phải parse được Docker distro");

        assert_eq!(docker.name, "docker-desktop");
        assert!(docker.is_docker);
        assert!(!docker.can_compact);
        assert!(docker
            .blocked_reason
            .as_ref()
            .unwrap()
            .contains("Docker Desktop"));

        // 3. Distro WSL1 (Version = 1) -> Bị bỏ qua hoàn toàn
        let wsl1 = parse_distro_entry(
            "{11111111-2222-3333-4444-555555555555}".into(),
            "Debian-Legacy".into(),
            1,
            r"C:\WSL1".into(),
            true,
            1_000_000_000,
            false,
        );
        assert!(wsl1.is_none(), "WSL1 Version = 1 phải bị bỏ qua");
    }

    #[test]
    fn test_s07_ac_02_sparse_distro_blocked() {
        // Distro WSL2 có cờ sparse
        let sparse_distro = parse_distro_entry(
            "{aaaabbbb-cccc-dddd-eeee-ffffffffffff}".into(),
            "ArchLinux".into(),
            2,
            r"C:\WSL\Arch".into(),
            true,
            15_000_000_000,
            true, // is_sparse = true
        )
        .expect("Phải parse được");

        assert!(sparse_distro.sparse);
        assert!(!sparse_distro.can_compact);
        assert!(sparse_distro
            .blocked_reason
            .as_ref()
            .unwrap()
            .contains("sparse"));
    }
}
