use super::types::ServiceItemDto;
use crate::error::StartupError;

#[cfg(not(windows))]
pub fn services_list() -> Result<Vec<ServiceItemDto>, StartupError> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub fn services_list() -> Result<Vec<ServiceItemDto>, StartupError> {
    // Thử dùng Win32 SCM API trước (chuẩn AC-09)
    match services_list_scm() {
        Ok(list) => Ok(list),
        Err(e) => {
            tracing::warn!(
                "Không thể mở SCM API ({:?}), chuyển sang đọc registry dự phòng",
                e
            );
            services_list_registry()
        }
    }
}

#[cfg(windows)]
fn services_list_scm() -> Result<Vec<ServiceItemDto>, StartupError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::System::Services::{
        CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW,
        QueryServiceConfigW, ENUM_SERVICE_STATUS_PROCESSW, QUERY_SERVICE_CONFIGW,
        SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START,
        SERVICE_BOOT_START, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_PAUSED,
        SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_STATE_ALL, SERVICE_STOPPED,
        SERVICE_SYSTEM_START, SERVICE_WIN32,
    };

    unsafe {
        let scm = OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        );

        let scm_handle = match scm {
            Ok(handle) => handle,
            Err(error) => {
                return Err(StartupError::ReadFailed {
                    detail: format!("Không thể mở Service Control Manager: {error:?}"),
                });
            }
        };

        let mut bytes_needed = 0u32;
        let mut services_returned = 0u32;
        let mut resume_handle = 0u32;

        let _ = EnumServicesStatusExW(
            scm_handle,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            PCWSTR::null(),
        );

        if bytes_needed == 0 {
            let _ = CloseServiceHandle(scm_handle);
            return Ok(Vec::new());
        }

        let mut buffer = vec![0u8; bytes_needed as usize];
        let enum_res = EnumServicesStatusExW(
            scm_handle,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buffer[..]),
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            PCWSTR::null(),
        );

        if let Err(error) = enum_res {
            if error.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult() {
                let _ = CloseServiceHandle(scm_handle);
                return Err(StartupError::ReadFailed {
                    detail: "Lỗi khi liệt kê danh sách dịch vụ từ SCM".to_string(),
                });
            }
        }

        let entry_ptr = buffer.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
        let mut items = Vec::with_capacity(services_returned as usize);

        for i in 0..services_returned {
            let entry = &*entry_ptr.add(i as usize);

            let svc_name = if entry.lpServiceName.is_null() {
                String::new()
            } else {
                let mut len = 0;
                while *entry.lpServiceName.0.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(entry.lpServiceName.0, len);
                String::from_utf16_lossy(slice)
            };

            let display_name = if entry.lpDisplayName.is_null() {
                String::new()
            } else {
                let mut len = 0;
                while *entry.lpDisplayName.0.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(entry.lpDisplayName.0, len);
                String::from_utf16_lossy(slice)
            };

            let status = match entry.ServiceStatusProcess.dwCurrentState {
                SERVICE_RUNNING => "running",
                SERVICE_STOPPED => "stopped",
                SERVICE_PAUSED => "paused",
                _ => "other",
            }
            .to_string();

            let mut binary_path = None;
            let mut start_type = "unknown".to_string();

            let svc_wide: Vec<u16> = svc_name.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(svc_h) =
                OpenServiceW(scm_handle, PCWSTR(svc_wide.as_ptr()), SERVICE_QUERY_CONFIG)
            {
                let mut config_bytes = 0u32;
                let _ = QueryServiceConfigW(svc_h, None, 0, &mut config_bytes);

                if config_bytes > 0 {
                    let mut config_buf = vec![0u8; config_bytes as usize];
                    let q_res = QueryServiceConfigW(
                        svc_h,
                        Some(config_buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
                        config_bytes,
                        &mut config_bytes,
                    );

                    if q_res.is_ok() {
                        let config = &*(config_buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                        start_type = match config.dwStartType {
                            SERVICE_BOOT_START => "boot",
                            SERVICE_SYSTEM_START => "system",
                            SERVICE_AUTO_START => "auto",
                            SERVICE_DEMAND_START => "demand",
                            SERVICE_DISABLED => "disabled",
                            _ => "unknown",
                        }
                        .to_string();

                        if !config.lpBinaryPathName.is_null() {
                            let mut len = 0;
                            while *config.lpBinaryPathName.0.add(len) != 0 {
                                len += 1;
                            }
                            let slice = std::slice::from_raw_parts(config.lpBinaryPathName.0, len);
                            let raw_bin = String::from_utf16_lossy(slice);
                            let trimmed = raw_bin.trim().to_string();
                            if !trimmed.is_empty() {
                                binary_path = Some(trimmed);
                            }
                        }
                    }
                }
                let _ = CloseServiceHandle(svc_h);
            }

            let is_microsoft =
                classify_microsoft_service(&svc_name, &display_name, binary_path.as_deref());

            items.push(ServiceItemDto {
                service_name: svc_name,
                display_name,
                status,
                start_type,
                binary_path,
                is_microsoft,
            });
        }

        let _ = CloseServiceHandle(scm_handle);
        Ok(items)
    }
}

/// Fallback liệt kê dịch vụ chỉ-đọc từ Registry khi môi trường Sandbox/AppContainer chặn mở SCM
#[cfg(windows)]
fn services_list_registry() -> Result<Vec<ServiceItemDto>, StartupError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let subkey_wide: Vec<u16> = r"SYSTEM\CurrentControlSet\Services"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    unsafe {
        let res = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_wide.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        );

        if res != ERROR_SUCCESS {
            return Err(StartupError::ReadFailed {
                detail: format!("Không thể mở Registry Services: {:?}", res),
            });
        }

        let mut items = Vec::new();
        let mut index = 0u32;
        let mut name_buf = [0u16; 512];

        loop {
            let mut name_len = name_buf.len() as u32;
            let enum_res = RegEnumKeyExW(
                hkey,
                index,
                Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            );

            if enum_res == ERROR_NO_MORE_ITEMS {
                break;
            }
            if enum_res != ERROR_SUCCESS {
                index += 1;
                continue;
            }

            let svc_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let child_wide: Vec<u16> = svc_name.encode_utf16().chain(std::iter::once(0)).collect();

            let mut child_hkey = HKEY::default();
            if RegOpenKeyExW(
                hkey,
                PCWSTR(child_wide.as_ptr()),
                Some(0),
                KEY_READ,
                &mut child_hkey,
            ) == ERROR_SUCCESS
            {
                let display_name =
                    read_reg_sz(child_hkey, "DisplayName").unwrap_or_else(|| svc_name.clone());
                let image_path = read_reg_sz(child_hkey, "ImagePath");
                let start_val = read_reg_dword(child_hkey, "Start");

                let start_type = match start_val {
                    Some(0) => "boot",
                    Some(1) => "system",
                    Some(2) => "auto",
                    Some(3) => "demand",
                    Some(4) => "disabled",
                    _ => "unknown",
                }
                .to_string();

                let is_microsoft =
                    classify_microsoft_service(&svc_name, &display_name, image_path.as_deref());

                items.push(ServiceItemDto {
                    service_name: svc_name,
                    display_name,
                    status: "other".to_string(), // Registry không lưu trạng thái động running/stopped
                    start_type,
                    binary_path: image_path,
                    is_microsoft,
                });

                let _ = RegCloseKey(child_hkey);
            }

            index += 1;
        }

        let _ = RegCloseKey(hkey);
        Ok(items)
    }
}

#[cfg(windows)]
fn read_reg_sz(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let val_wide: Vec<u16> = val_name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val_type = REG_VALUE_TYPE(0);
    let mut data_len = 0u32;

    unsafe {
        let q_res = RegQueryValueExW(
            hkey,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut data_len),
        );
        if q_res != ERROR_SUCCESS || data_len == 0 {
            return None;
        }

        let mut buf = vec![0u8; data_len as usize];
        let read_res = RegQueryValueExW(
            hkey,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut data_len),
        );
        if read_res != ERROR_SUCCESS || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
            return None;
        }

        let u16_slice =
            std::slice::from_raw_parts(buf.as_ptr() as *const u16, (data_len / 2) as usize);
        let mut s = String::from_utf16_lossy(u16_slice);
        if let Some(pos) = s.find('\0') {
            s.truncate(pos);
        }
        let trimmed = s.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

#[cfg(windows)]
fn read_reg_dword(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD, REG_VALUE_TYPE};

    let val_wide: Vec<u16> = val_name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val_type = REG_VALUE_TYPE(0);
    let mut dword_val = 0u32;
    let mut data_len = std::mem::size_of::<u32>() as u32;

    unsafe {
        let read_res = RegQueryValueExW(
            hkey,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut dword_val as *mut u32 as *mut u8),
            Some(&mut data_len),
        );
        if read_res == ERROR_SUCCESS && val_type == REG_DWORD {
            Some(dword_val)
        } else {
            None
        }
    }
}

fn classify_microsoft_service(
    svc_name: &str,
    display_name: &str,
    binary_path: Option<&str>,
) -> bool {
    if let Some(bp) = binary_path {
        let bp_lower = bp.to_ascii_lowercase();
        if bp_lower.contains(r"windows\system32")
            || bp_lower.contains(r"windows\syswow64")
            || bp_lower.contains(r"\microsoft\")
            || bp_lower.contains(r"systemroot")
        {
            return true;
        }
    }
    let disp_lower = display_name.to_ascii_lowercase();
    let svc_lower = svc_name.to_ascii_lowercase();
    disp_lower.contains("windows")
        || disp_lower.contains("microsoft")
        || svc_lower.starts_with("ms")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn test_services_list_read_only_ac09() {
        let list = services_list().expect("Liệt kê dịch vụ thành công");
        assert!(
            !list.is_empty(),
            "Phải có ít nhất 1 dịch vụ hệ thống Windows"
        );

        let has_microsoft = list.iter().any(|s| s.is_microsoft);
        assert!(has_microsoft, "Hệ thống phải có dịch vụ Microsoft");
    }
}
