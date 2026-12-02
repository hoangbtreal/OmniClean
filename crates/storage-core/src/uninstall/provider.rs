//! Strictly read-only Registry provider for S11 Deep Uninstaller

use std::sync::{Arc, Mutex};

use super::error::UninstallError;
use super::types::{RawUninstallEntry, RegHiveScope};

/// Compute deterministic ID for an Uninstall entry based on scope and key name
pub fn compute_app_id(scope: RegHiveScope, key_name: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(scope.label().as_bytes());
    hasher.update(b"::");
    hasher.update(key_name.to_lowercase().as_bytes());
    let hex = hasher.finalize().to_hex();
    hex[..16].to_string()
}

/// Read-only registry abstraction for Uninstall enumeration and leftover listing
pub trait UninstallRegistryProvider: Send + Sync {
    fn list_uninstall_entries(&self) -> Result<Vec<RawUninstallEntry>, UninstallError>;

    fn key_exists(&self, scope: RegHiveScope, key_name: &str) -> Result<bool, UninstallError>;

    /// Lists remaining Software\<Publisher> or Software\<AppName> keys (read-only)
    fn list_remaining_software_keys(
        &self,
        app_name: &str,
        publisher: &str,
    ) -> Result<Vec<String>, UninstallError>;
}

/// Mock read-only provider for unit and integration tests
#[derive(Default, Clone)]
pub struct MockUninstallRegistryProvider {
    pub entries: Arc<Mutex<Vec<RawUninstallEntry>>>,
    pub software_keys: Arc<Mutex<Vec<String>>>,
}

#[allow(clippy::unwrap_used)]
impl MockUninstallRegistryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_entry(&self, entry: RawUninstallEntry) {
        self.entries.lock().unwrap().push(entry);
    }

    pub fn remove_entry(&self, scope: RegHiveScope, key_name: &str) {
        let mut guard = self.entries.lock().unwrap();
        guard.retain(|e| !(e.scope == scope && e.key_name.eq_ignore_ascii_case(key_name)));
    }

    pub fn add_software_key(&self, key_path: &str) {
        self.software_keys
            .lock()
            .unwrap()
            .push(key_path.to_string());
    }
}

#[allow(clippy::unwrap_used)]
impl UninstallRegistryProvider for MockUninstallRegistryProvider {
    fn list_uninstall_entries(&self) -> Result<Vec<RawUninstallEntry>, UninstallError> {
        Ok(self.entries.lock().unwrap().clone())
    }

    fn key_exists(&self, scope: RegHiveScope, key_name: &str) -> Result<bool, UninstallError> {
        let guard = self.entries.lock().unwrap();
        Ok(guard
            .iter()
            .any(|e| e.scope == scope && e.key_name.eq_ignore_ascii_case(key_name)))
    }

    fn list_remaining_software_keys(
        &self,
        app_name: &str,
        publisher: &str,
    ) -> Result<Vec<String>, UninstallError> {
        let guard = self.software_keys.lock().unwrap();
        let app_lower = app_name.trim().to_lowercase();
        let pub_lower = publisher.trim().to_lowercase();
        let mut hits = Vec::new();
        for k in guard.iter() {
            let kl = k.to_lowercase();
            if (!app_lower.is_empty() && kl.ends_with(&app_lower))
                || (!pub_lower.is_empty() && kl.ends_with(&pub_lower))
            {
                hits.push(k.clone());
            }
        }
        Ok(hits)
    }
}

/// Real Windows read-only Uninstall Registry provider
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32UninstallRegistryProvider;

impl UninstallRegistryProvider for Win32UninstallRegistryProvider {
    fn list_uninstall_entries(&self) -> Result<Vec<RawUninstallEntry>, UninstallError> {
        #[cfg(windows)]
        {
            win32_list_uninstall_entries()
        }
        #[cfg(not(windows))]
        {
            Ok(Vec::new())
        }
    }

    fn key_exists(&self, scope: RegHiveScope, key_name: &str) -> Result<bool, UninstallError> {
        #[cfg(windows)]
        {
            win32_key_exists(scope, key_name)
        }
        #[cfg(not(windows))]
        {
            let _ = (scope, key_name);
            Ok(false)
        }
    }

    fn list_remaining_software_keys(
        &self,
        app_name: &str,
        publisher: &str,
    ) -> Result<Vec<String>, UninstallError> {
        #[cfg(windows)]
        {
            win32_list_remaining_software_keys(app_name, publisher)
        }
        #[cfg(not(windows))]
        {
            let _ = (app_name, publisher);
            Ok(Vec::new())
        }
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn read_reg_string(hkey: windows::Win32::System::Registry::HKEY, name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let wname = to_wide(name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;

    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut size),
        )
    };
    if res.is_err() || size == 0 {
        return None;
    }
    if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
        return None;
    }

    let mut buf = vec![0u8; size as usize];
    let res2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if res2.is_err() {
        return None;
    }

    let u16_slice: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let len = u16_slice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(u16_slice.len());
    let raw = String::from_utf16_lossy(&u16_slice[..len]);
    Some(raw.trim().to_string())
}

#[cfg(windows)]
fn read_reg_dword(hkey: windows::Win32::System::Registry::HKEY, name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD, REG_VALUE_TYPE};

    let wname = to_wide(name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;

    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    if res.is_ok() && val_type == REG_DWORD {
        Some(val)
    } else {
        None
    }
}

#[cfg(windows)]
fn win32_list_uninstall_entries() -> Result<Vec<RawUninstallEntry>, UninstallError> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };

    let targets = [
        (
            RegHiveScope::Hklm64,
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_64KEY,
        ),
        (
            RegHiveScope::Hklm32,
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_32KEY,
        ),
        (
            RegHiveScope::Hkcu,
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ,
        ),
    ];

    let mut entries = Vec::new();

    for (scope, root, subkey, sam) in targets {
        let mut h_parent = HKEY::default();
        let wsub = to_wide(subkey);
        let open_res =
            unsafe { RegOpenKeyExW(root, PCWSTR(wsub.as_ptr()), Some(0), sam, &mut h_parent) };
        if open_res.is_err() {
            continue;
        }

        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            let enum_res = unsafe {
                RegEnumKeyExW(
                    h_parent,
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if enum_res.is_err() {
                break;
            }
            index += 1;

            let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let wchild = to_wide(&key_name);
            let mut h_child = HKEY::default();
            if unsafe {
                RegOpenKeyExW(
                    h_parent,
                    PCWSTR(wchild.as_ptr()),
                    Some(0),
                    sam,
                    &mut h_child,
                )
            }
            .is_ok()
            {
                let display_name = read_reg_string(h_child, "DisplayName").unwrap_or_default();
                if !display_name.is_empty() {
                    let display_version =
                        read_reg_string(h_child, "DisplayVersion").unwrap_or_default();
                    let publisher = read_reg_string(h_child, "Publisher").unwrap_or_default();
                    let install_date = read_reg_string(h_child, "InstallDate").unwrap_or_default();
                    let install_location =
                        read_reg_string(h_child, "InstallLocation").unwrap_or_default();
                    let uninstall_string =
                        read_reg_string(h_child, "UninstallString").unwrap_or_default();
                    let quiet_uninstall_string =
                        read_reg_string(h_child, "QuietUninstallString").unwrap_or_default();
                    let windows_installer =
                        read_reg_dword(h_child, "WindowsInstaller").unwrap_or(0) == 1;
                    let system_component =
                        read_reg_dword(h_child, "SystemComponent").unwrap_or(0) == 1;
                    let no_remove = read_reg_dword(h_child, "NoRemove").unwrap_or(0) == 1;
                    let parent_key_name =
                        read_reg_string(h_child, "ParentKeyName").unwrap_or_default();
                    let release_type = read_reg_string(h_child, "ReleaseType").unwrap_or_default();
                    let estimated_size_kb =
                        read_reg_dword(h_child, "EstimatedSize").map(|v| v as u64);

                    entries.push(RawUninstallEntry {
                        scope,
                        key_name,
                        display_name,
                        display_version,
                        publisher,
                        install_date,
                        install_location,
                        uninstall_string,
                        quiet_uninstall_string,
                        windows_installer,
                        system_component,
                        no_remove,
                        parent_key_name,
                        release_type,
                        estimated_size_kb,
                    });
                }
                let _ = unsafe { RegCloseKey(h_child) };
            }
        }

        let _ = unsafe { RegCloseKey(h_parent) };
    }

    Ok(entries)
}

#[cfg(windows)]
fn win32_key_exists(scope: RegHiveScope, key_name: &str) -> Result<bool, UninstallError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };

    let (root, sam) = match scope {
        RegHiveScope::Hklm64 => (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
        RegHiveScope::Hklm32 => (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        RegHiveScope::Hkcu => (HKEY_CURRENT_USER, KEY_READ),
    };

    let full_sub = format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{}",
        key_name
    );
    let wsub = to_wide(&full_sub);
    let mut h_key = HKEY::default();
    let res = unsafe { RegOpenKeyExW(root, PCWSTR(wsub.as_ptr()), Some(0), sam, &mut h_key) };
    if res.is_ok() {
        let _ = unsafe { RegCloseKey(h_key) };
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(windows)]
fn win32_list_remaining_software_keys(
    app_name: &str,
    publisher: &str,
) -> Result<Vec<String>, UninstallError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let mut remaining = Vec::new();
    let mut candidates = Vec::new();

    let clean_app = app_name.trim();
    let clean_pub = publisher.trim();
    if !clean_app.is_empty() {
        candidates.push(clean_app.to_string());
    }
    if !clean_pub.is_empty() && !clean_pub.eq_ignore_ascii_case(clean_app) {
        candidates.push(clean_pub.to_string());
    }
    if !clean_pub.is_empty() && !clean_app.is_empty() {
        candidates.push(format!(r"{}\{}", clean_pub, clean_app));
    }

    for (hive_name, root) in [("HKCU", HKEY_CURRENT_USER), ("HKLM", HKEY_LOCAL_MACHINE)] {
        for cand in &candidates {
            let sub = format!(r"SOFTWARE\{}", cand);
            let wsub = to_wide(&sub);
            let mut h_key = HKEY::default();
            if unsafe { RegOpenKeyExW(root, PCWSTR(wsub.as_ptr()), Some(0), KEY_READ, &mut h_key) }
                .is_ok()
            {
                let _ = unsafe { RegCloseKey(h_key) };
                remaining.push(format!(r"{}\{}", hive_name, sub));
            }
        }
    }

    Ok(remaining)
}
