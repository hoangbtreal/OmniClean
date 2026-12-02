use super::types::StartupScope;
use crate::error::StartupError;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type RunEntries = HashMap<StartupScope, Vec<(String, String)>>;
type FolderEntries = HashMap<StartupScope, Vec<(String, PathBuf)>>;
type ApprovedValues = HashMap<(String, String), Vec<u8>>;
type Publishers = HashMap<PathBuf, String>;

/// Danh sách trắng các khóa StartupApproved được phép thao tác ghi / xóa
pub const ALLOWED_APPROVED_SUBKEYS: &[&str] = &[
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
];

/// Kiểm tra khóa có nằm trong danh sách trắng cho phép ghi không
pub fn is_allowed_approved_subkey(subkey: &str) -> bool {
    let normalized = subkey.trim_start_matches('\\');
    ALLOWED_APPROVED_SUBKEYS
        .iter()
        .any(|&allowed| allowed.eq_ignore_ascii_case(normalized))
}

/// Giao diện trừu tượng hóa việc đọc/ghi Registry và tệp khởi động
pub trait RegistryProvider: Send + Sync {
    /// Đọc danh sách các cặp (tên, lệnh thực thi) từ các khóa Run trong Registry
    fn read_run_entries(&self, scope: StartupScope) -> Result<Vec<(String, String)>, StartupError>;

    /// Đọc danh sách tệp shortcut/script trong thư mục Startup
    fn read_startup_folder_entries(
        &self,
        scope: StartupScope,
    ) -> Result<Vec<(String, PathBuf)>, StartupError>;

    /// Đọc giá trị nhị phân cấu trúc 12-byte từ khóa StartupApproved
    fn read_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
    ) -> Result<Option<Vec<u8>>, StartupError>;

    /// Ghi giá trị nhị phân cấu trúc 12-byte vào khóa StartupApproved (chỉ trong danh sách trắng)
    fn write_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
        data: &[u8],
    ) -> Result<(), StartupError>;

    /// Xóa giá trị trong khóa StartupApproved (hoàn tác về trạng thái mặc định)
    fn delete_approved_value(&self, subkey: &str, item_name: &str) -> Result<(), StartupError>;

    /// Đọc tên công ty/nhà phát triển (Company Name) từ PE version info
    fn get_file_publisher(&self, path: &Path) -> Option<String>;
}

/// Provider trong bộ nhớ phục vụ kiểm thử đơn vị độc lập
#[derive(Default, Clone)]
pub struct MemoryRegistryProvider {
    pub run_entries: Arc<Mutex<RunEntries>>,
    pub folder_entries: Arc<Mutex<FolderEntries>>,
    pub approved_values: Arc<Mutex<ApprovedValues>>,
    pub publishers: Arc<Mutex<Publishers>>,
}

impl MemoryRegistryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_run_entry(&self, scope: StartupScope, name: &str, cmd: &str) {
        let Ok(mut map) = self.run_entries.lock() else {
            return;
        };
        map.entry(scope)
            .or_default()
            .push((name.to_string(), cmd.to_string()));
    }

    pub fn add_folder_entry(&self, scope: StartupScope, name: &str, path: PathBuf) {
        let Ok(mut map) = self.folder_entries.lock() else {
            return;
        };
        map.entry(scope).or_default().push((name.to_string(), path));
    }

    pub fn set_approved_raw(&self, subkey: &str, item_name: &str, data: Vec<u8>) {
        let Ok(mut map) = self.approved_values.lock() else {
            return;
        };
        map.insert(
            (subkey.to_ascii_lowercase(), item_name.to_ascii_lowercase()),
            data,
        );
    }

    pub fn set_publisher(&self, path: PathBuf, pub_name: &str) {
        let Ok(mut map) = self.publishers.lock() else {
            return;
        };
        map.insert(path, pub_name.to_string());
    }
}

impl RegistryProvider for MemoryRegistryProvider {
    fn read_run_entries(&self, scope: StartupScope) -> Result<Vec<(String, String)>, StartupError> {
        let map = self
            .run_entries
            .lock()
            .map_err(|_| StartupError::Internal("run entries lock poisoned".to_string()))?;
        Ok(map.get(&scope).cloned().unwrap_or_default())
    }

    fn read_startup_folder_entries(
        &self,
        scope: StartupScope,
    ) -> Result<Vec<(String, PathBuf)>, StartupError> {
        let map = self.folder_entries.lock().map_err(|_| {
            StartupError::Internal("startup folder entries lock poisoned".to_string())
        })?;
        Ok(map.get(&scope).cloned().unwrap_or_default())
    }

    fn read_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
    ) -> Result<Option<Vec<u8>>, StartupError> {
        let map = self
            .approved_values
            .lock()
            .map_err(|_| StartupError::Internal("approved values lock poisoned".to_string()))?;
        let key = (subkey.to_ascii_lowercase(), item_name.to_ascii_lowercase());
        Ok(map.get(&key).cloned())
    }

    fn write_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
        data: &[u8],
    ) -> Result<(), StartupError> {
        if !is_allowed_approved_subkey(subkey) {
            return Err(StartupError::DisallowedRegistryWrite {
                detail: format!(
                    "Subkey '{}' khong nam trong danh sach StartupApproved hop le",
                    subkey
                ),
            });
        }
        let mut map = self
            .approved_values
            .lock()
            .map_err(|_| StartupError::Internal("approved values lock poisoned".to_string()))?;
        let key = (subkey.to_ascii_lowercase(), item_name.to_ascii_lowercase());
        map.insert(key, data.to_vec());
        Ok(())
    }

    fn delete_approved_value(&self, subkey: &str, item_name: &str) -> Result<(), StartupError> {
        if !is_allowed_approved_subkey(subkey) {
            return Err(StartupError::DisallowedRegistryWrite {
                detail: format!(
                    "Subkey '{}' khong nam trong danh sach StartupApproved hop le",
                    subkey
                ),
            });
        }
        let mut map = self
            .approved_values
            .lock()
            .map_err(|_| StartupError::Internal("approved values lock poisoned".to_string()))?;
        let key = (subkey.to_ascii_lowercase(), item_name.to_ascii_lowercase());
        map.remove(&key);
        Ok(())
    }

    fn get_file_publisher(&self, path: &Path) -> Option<String> {
        self.publishers
            .lock()
            .ok()
            .and_then(|map| map.get(path).cloned())
    }
}

#[cfg(windows)]
pub struct Win32RegistryProvider;

#[cfg(windows)]
impl Win32RegistryProvider {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
impl Default for Win32RegistryProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl RegistryProvider for Win32RegistryProvider {
    fn read_run_entries(&self, scope: StartupScope) -> Result<Vec<(String, String)>, StartupError> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
            KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SZ,
        };

        let (root, subkey, extra_flags) = match scope {
            StartupScope::HkcuRun => (
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                0u32,
            ),
            StartupScope::HklmRun => (
                HKEY_LOCAL_MACHINE,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                KEY_WOW64_64KEY.0,
            ),
            StartupScope::HklmRun32 => (
                HKEY_LOCAL_MACHINE,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                KEY_WOW64_32KEY.0,
            ),
            _ => return Ok(Vec::new()),
        };

        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();

        unsafe {
            let res = RegOpenKeyExW(
                root,
                PCWSTR(subkey_wide.as_ptr()),
                Some(0),
                KEY_READ | windows::Win32::System::Registry::REG_SAM_FLAGS(extra_flags),
                &mut hkey,
            );
            if res != ERROR_SUCCESS {
                return Ok(Vec::new());
            }

            let mut results = Vec::new();
            let mut index = 0u32;
            let mut name_buf = [0u16; 16384];
            let mut data_buf = [0u8; 16384];

            loop {
                let mut name_len = name_buf.len() as u32;
                let mut val_type = 0u32;
                let mut data_len = data_buf.len() as u32;

                let enum_res = RegEnumValueW(
                    hkey,
                    index,
                    Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut val_type),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                );

                if enum_res != ERROR_SUCCESS {
                    break;
                }

                if val_type == REG_SZ.0 && name_len > 0 {
                    let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                    let u16_slice = std::slice::from_raw_parts(
                        data_buf.as_ptr() as *const u16,
                        (data_len / 2) as usize,
                    );
                    let mut cmd = String::from_utf16_lossy(u16_slice);
                    if let Some(null_pos) = cmd.find('\0') {
                        cmd.truncate(null_pos);
                    }
                    results.push((name, cmd));
                }

                index += 1;
            }

            let _ = RegCloseKey(hkey);
            Ok(results)
        }
    }

    fn read_startup_folder_entries(
        &self,
        scope: StartupScope,
    ) -> Result<Vec<(String, PathBuf)>, StartupError> {
        let folder_path = match scope {
            StartupScope::FolderUser => {
                if let Ok(appdata) = std::env::var("APPDATA") {
                    PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup")
                } else {
                    return Ok(Vec::new());
                }
            }
            StartupScope::FolderCommon => {
                if let Ok(progdata) = std::env::var("ProgramData") {
                    PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup")
                } else {
                    return Ok(Vec::new());
                }
            }
            _ => return Ok(Vec::new()),
        };

        if !folder_path.exists() {
            return Ok(Vec::new());
        }

        let mut results = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&folder_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                        results.push((file_name.to_string(), path));
                    }
                }
            }
        }
        Ok(results)
    }

    fn read_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
    ) -> Result<Option<Vec<u8>>, StartupError> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
            REG_BINARY, REG_VALUE_TYPE,
        };

        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let item_wide: Vec<u16> = item_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();

        unsafe {
            let res = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_wide.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            );
            if res != ERROR_SUCCESS {
                return Ok(None);
            }

            let mut val_type = REG_VALUE_TYPE(0);
            let mut data_len = 0u32;

            let query_res = RegQueryValueExW(
                hkey,
                PCWSTR(item_wide.as_ptr()),
                None,
                Some(&mut val_type),
                None,
                Some(&mut data_len),
            );

            if query_res != ERROR_SUCCESS || data_len == 0 {
                let _ = RegCloseKey(hkey);
                return Ok(None);
            }

            let mut buffer = vec![0u8; data_len as usize];
            let read_res = RegQueryValueExW(
                hkey,
                PCWSTR(item_wide.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buffer.as_mut_ptr()),
                Some(&mut data_len),
            );

            let _ = RegCloseKey(hkey);

            if read_res != ERROR_SUCCESS || val_type != REG_BINARY {
                return Ok(None);
            }

            buffer.truncate(data_len as usize);
            Ok(Some(buffer))
        }
    }

    fn write_approved_value(
        &self,
        subkey: &str,
        item_name: &str,
        data: &[u8],
    ) -> Result<(), StartupError> {
        if !is_allowed_approved_subkey(subkey) {
            return Err(StartupError::DisallowedRegistryWrite {
                detail: format!(
                    "Subkey '{}' khong nam trong danh sach StartupApproved hop le",
                    subkey
                ),
            });
        }

        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
            REG_BINARY, REG_OPTION_NON_VOLATILE,
        };

        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let item_wide: Vec<u16> = item_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();

        unsafe {
            let res = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_wide.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            if res != ERROR_SUCCESS {
                return Err(StartupError::DisallowedRegistryWrite {
                    detail: format!("Khong the mo/tao khoa registry '{}': {:?}", subkey, res),
                });
            }

            let set_res = RegSetValueExW(
                hkey,
                PCWSTR(item_wide.as_ptr()),
                Some(0),
                REG_BINARY,
                Some(data),
            );

            let _ = RegCloseKey(hkey);

            if set_res != ERROR_SUCCESS {
                return Err(StartupError::DisallowedRegistryWrite {
                    detail: format!("Loi khi ghi gia tri vao '{}': {:?}", item_name, set_res),
                });
            }

            Ok(())
        }
    }

    fn delete_approved_value(&self, subkey: &str, item_name: &str) -> Result<(), StartupError> {
        if !is_allowed_approved_subkey(subkey) {
            return Err(StartupError::DisallowedRegistryWrite {
                detail: format!(
                    "Subkey '{}' khong nam trong danh sach StartupApproved hop le",
                    subkey
                ),
            });
        }

        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        };

        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let item_wide: Vec<u16> = item_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();

        unsafe {
            let res = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_wide.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            );
            if res != ERROR_SUCCESS {
                return Ok(());
            }

            let _ = RegDeleteValueW(hkey, PCWSTR(item_wide.as_ptr()));
            let _ = RegCloseKey(hkey);
            Ok(())
        }
    }

    fn get_file_publisher(&self, path: &Path) -> Option<String> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
        };

        if !path.exists() {
            return None;
        }

        let path_str = path.to_str()?;
        let path_wide: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();

        unsafe {
            let mut handle = 0u32;
            let size = GetFileVersionInfoSizeW(PCWSTR(path_wide.as_ptr()), Some(&mut handle));
            if size == 0 {
                return None;
            }

            let mut buffer = vec![0u8; size as usize];
            if GetFileVersionInfoW(
                PCWSTR(path_wide.as_ptr()),
                None,
                size,
                buffer.as_mut_ptr() as *mut _,
            )
            .is_err()
            {
                return None;
            }

            let trans_sub: Vec<u16> = r"\VarFileInfo\Translation"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut trans_ptr = std::ptr::null_mut();
            let mut trans_len = 0u32;

            let mut codepages = vec![(0x0409u16, 0x04B0u16)];

            if VerQueryValueW(
                buffer.as_ptr() as *const _,
                PCWSTR(trans_sub.as_ptr()),
                &mut trans_ptr,
                &mut trans_len,
            )
            .as_bool()
                && trans_len >= 4
            {
                let trans_slice =
                    std::slice::from_raw_parts(trans_ptr as *const u16, (trans_len / 2) as usize);
                if trans_slice.len() >= 2 {
                    codepages.insert(0, (trans_slice[0], trans_slice[1]));
                }
            }

            for (lang, cp) in codepages {
                let query = format!(r"\StringFileInfo\{:04x}{:04x}\CompanyName", lang, cp);
                let query_wide: Vec<u16> = query.encode_utf16().chain(std::iter::once(0)).collect();
                let mut str_ptr = std::ptr::null_mut();
                let mut str_len = 0u32;

                if VerQueryValueW(
                    buffer.as_ptr() as *const _,
                    PCWSTR(query_wide.as_ptr()),
                    &mut str_ptr,
                    &mut str_len,
                )
                .as_bool()
                    && str_len > 0
                {
                    let u16_slice =
                        std::slice::from_raw_parts(str_ptr as *const u16, str_len as usize);
                    let mut s = String::from_utf16_lossy(u16_slice);
                    if let Some(pos) = s.find('\0') {
                        s.truncate(pos);
                    }
                    let trimmed = s.trim().to_string();
                    if !trimmed.is_empty() {
                        return Some(trimmed);
                    }
                }
            }

            None
        }
    }
}
