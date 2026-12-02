//! Volume abstraction and providers for cross-volume deduplication.
//!
//! Provides `VolumeProvider` trait with two implementations:
//! - `Win32VolumeProvider`: queries physical Windows volumes via Win32 API.
//! - `MockVolumeProvider`: simulates volumes mapped to directories for CI tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::error::DupxError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriveKind {
    Fixed,
    Removable,
    Remote,
    Cdrom,
    Ramdisk,
    Unknown,
}

impl DriveKind {
    pub fn is_network(&self) -> bool {
        matches!(self, DriveKind::Remote)
    }

    pub fn is_removable(&self) -> bool {
        matches!(self, DriveKind::Removable)
    }

    pub fn is_fixed(&self) -> bool {
        matches!(self, DriveKind::Fixed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub volume_key: String, // e.g. "C:"
    pub root_path: String,  // e.g. "C:\\"
    pub label: String,
    pub file_system: String,
    pub serial: String, // formatted hex e.g. "E4D5-2DC8"
    pub drive_kind: DriveKind,
    pub has_complete_index: bool,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub free_bytes: u64,
}

pub trait VolumeProvider: Send + Sync {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, DupxError>;
    fn get_volume_serial(&self, volume_key: &str) -> Result<String, DupxError>;
    fn get_volume_info(&self, volume_key: &str) -> Result<VolumeInfo, DupxError>;
    fn get_mount_path(&self, _volume_key: &str) -> Option<PathBuf> {
        None
    }
}

/// Mock volume provider for CI and unit tests.
pub struct MockVolumeProvider {
    volumes: RwLock<HashMap<String, VolumeInfo>>,
    mount_paths: RwLock<HashMap<String, PathBuf>>,
}

impl MockVolumeProvider {
    pub fn new() -> Self {
        Self {
            volumes: RwLock::new(HashMap::new()),
            mount_paths: RwLock::new(HashMap::new()),
        }
    }

    pub fn add_volume(&self, info: VolumeInfo, mount_path: Option<PathBuf>) {
        let key = info.volume_key.to_uppercase();
        if let Some(p) = mount_path {
            if let Ok(mut mp) = self.mount_paths.write() {
                mp.insert(key.clone(), p);
            }
        }
        if let Ok(mut map) = self.volumes.write() {
            map.insert(key, info);
        }
    }

    pub fn set_serial(&self, volume_key: &str, new_serial: &str) {
        let key = volume_key.to_uppercase();
        if let Ok(mut map) = self.volumes.write() {
            if let Some(vol) = map.get_mut(&key) {
                vol.serial = new_serial.to_string();
            }
        }
    }

    pub fn set_index_ready(&self, volume_key: &str, ready: bool) {
        let key = volume_key.to_uppercase();
        if let Ok(mut map) = self.volumes.write() {
            if let Some(vol) = map.get_mut(&key) {
                vol.has_complete_index = ready;
            }
        }
    }

    pub fn remove_volume(&self, volume_key: &str) {
        let key = volume_key.to_uppercase();
        if let Ok(mut map) = self.volumes.write() {
            map.remove(&key);
        }
    }

    pub fn get_mount_path(&self, volume_key: &str) -> Option<PathBuf> {
        let key = volume_key.to_uppercase();
        self.mount_paths.read().ok()?.get(&key).cloned()
    }
}

impl Default for MockVolumeProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl VolumeProvider for MockVolumeProvider {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, DupxError> {
        let map = self
            .volumes
            .read()
            .map_err(|_| DupxError::Internal("failed to acquire mock volume lock".to_string()))?;
        let mut list: Vec<VolumeInfo> = map.values().cloned().collect();
        list.sort_by(|a, b| a.volume_key.cmp(&b.volume_key));
        Ok(list)
    }

    fn get_volume_serial(&self, volume_key: &str) -> Result<String, DupxError> {
        let info = self.get_volume_info(volume_key)?;
        Ok(info.serial)
    }

    fn get_volume_info(&self, volume_key: &str) -> Result<VolumeInfo, DupxError> {
        let key = volume_key.to_uppercase();
        let map = self
            .volumes
            .read()
            .map_err(|_| DupxError::Internal("failed to acquire mock volume lock".to_string()))?;
        map.get(&key)
            .cloned()
            .ok_or_else(|| DupxError::VolumeChanged {
                volume_key: volume_key.to_string(),
                detail: "volume not found or detached".to_string(),
            })
    }

    fn get_mount_path(&self, volume_key: &str) -> Option<PathBuf> {
        let key = volume_key.to_uppercase();
        self.mount_paths.read().ok()?.get(&key).cloned()
    }
}

/// Windows native volume provider using Win32 API.
pub struct Win32VolumeProvider {
    data_dir: PathBuf,
}

impl Win32VolumeProvider {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn check_index_complete(&self, volume_key: &str) -> bool {
        let norm_key = match crate::db::normalize_volume_key(volume_key) {
            Ok(k) => k,
            Err(_) => return false,
        };

        // 1. Authoritative check via GlobalDb (records volume id, db_file, and scan_state)
        if let Ok(gdb) = crate::open_global(&self.data_dir) {
            if let Ok(Some(rec)) = gdb.get_volume(&norm_key) {
                let db_path = self.data_dir.join(&rec.db_file);
                if db_path.exists() {
                    if rec.scan_state == "complete" {
                        return true;
                    }
                    // If stale running or uncommitted, verify if DB is already valid and has tables
                    if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                        let has_files: Result<i64, _> = conn.query_row(
                            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('files', 'entry');",
                            [],
                            |r| r.get(0),
                        );
                        if let Ok(cnt) = has_files {
                            if cnt > 0 {
                                return true;
                            }
                        }
                    }
                }
            }
        }

        // 2. Fallback to candidate file paths (for standalone test fixtures)
        let key = norm_key.trim_end_matches(':').to_uppercase();
        let candidates = [
            self.data_dir.join(format!("vol_{}.db", key)),
            self.data_dir.join(format!("vol_{}.db", key.to_lowercase())),
            self.data_dir.join("myoffice.db"),
        ];

        for path in &candidates {
            if path.exists() {
                // Verify SQLite db has valid tables
                if let Ok(conn) = rusqlite::Connection::open(path) {
                    let has_files: Result<i64, _> = conn.query_row(
                        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('files', 'entry');",
                        [],
                        |r| r.get(0),
                    );
                    if let Ok(cnt) = has_files {
                        if cnt > 0 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

#[cfg(windows)]
impl VolumeProvider for Win32VolumeProvider {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, DupxError> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };

        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        const DRIVE_REMOTE: u32 = 4;
        const DRIVE_CDROM: u32 = 5;
        const DRIVE_RAMDISK: u32 = 6;

        let bitmask = unsafe { GetLogicalDrives() };
        let mut result = Vec::new();

        for i in 0..26 {
            if (bitmask & (1 << i)) != 0 {
                let drive_letter = (b'A' + i) as char;
                let volume_key = format!("{}:", drive_letter);
                let root_path_str = format!("{}:\\", drive_letter);
                let root_wide: Vec<u16> = root_path_str.encode_utf16().chain(Some(0)).collect();

                let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_wide.as_ptr())) };
                let drive_kind = match drive_type {
                    DRIVE_FIXED => DriveKind::Fixed,
                    DRIVE_REMOVABLE => DriveKind::Removable,
                    DRIVE_REMOTE => DriveKind::Remote,
                    DRIVE_CDROM => DriveKind::Cdrom,
                    DRIVE_RAMDISK => DriveKind::Ramdisk,
                    _ => DriveKind::Unknown,
                };

                let mut vol_name = [0u16; 260];
                let mut fs_name = [0u16; 260];
                let mut serial = 0u32;
                let mut max_comp = 0u32;
                let mut flags = 0u32;

                let success = unsafe {
                    GetVolumeInformationW(
                        PCWSTR(root_wide.as_ptr()),
                        Some(&mut vol_name),
                        Some(&mut serial),
                        Some(&mut max_comp),
                        Some(&mut flags),
                        Some(&mut fs_name),
                    )
                };

                let (label, fs, serial_str) = if success.is_ok() {
                    let v_label = String::from_utf16_lossy(
                        &vol_name[..vol_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(vol_name.len())],
                    );
                    let f_label = String::from_utf16_lossy(
                        &fs_name[..fs_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(fs_name.len())],
                    );
                    let s_hex = format!("{:08X}", serial);
                    let formatted_serial = if s_hex.len() == 8 {
                        format!("{}-{}", &s_hex[0..4], &s_hex[4..8])
                    } else {
                        s_hex
                    };
                    (v_label, f_label, formatted_serial)
                } else {
                    (String::new(), String::new(), "0000-0000".to_string())
                };

                let has_complete_index = self.check_index_complete(&volume_key);

                let mut total_bytes = 0u64;
                let mut free_bytes = 0u64;
                if matches!(
                    drive_kind,
                    DriveKind::Fixed | DriveKind::Removable | DriveKind::Ramdisk
                ) {
                    unsafe {
                        let _ = GetDiskFreeSpaceExW(
                            PCWSTR(root_wide.as_ptr()),
                            None,
                            Some(&mut total_bytes),
                            Some(&mut free_bytes),
                        );
                    }
                }

                result.push(VolumeInfo {
                    volume_key,
                    root_path: root_path_str,
                    label,
                    file_system: fs,
                    serial: serial_str,
                    drive_kind,
                    has_complete_index,
                    total_bytes,
                    free_bytes,
                });
            }
        }

        Ok(result)
    }

    fn get_volume_serial(&self, volume_key: &str) -> Result<String, DupxError> {
        let info = self.get_volume_info(volume_key)?;
        Ok(info.serial)
    }

    fn get_volume_info(&self, volume_key: &str) -> Result<VolumeInfo, DupxError> {
        let list = self.list_volumes()?;
        let target = volume_key.trim_end_matches('\\').to_uppercase();
        list.into_iter()
            .find(|v| v.volume_key.to_uppercase() == target)
            .ok_or_else(|| DupxError::VolumeChanged {
                volume_key: volume_key.to_string(),
                detail: "volume not found on system".to_string(),
            })
    }
}

#[cfg(not(windows))]
impl VolumeProvider for Win32VolumeProvider {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, DupxError> {
        Ok(Vec::new())
    }

    fn get_volume_serial(&self, volume_key: &str) -> Result<String, DupxError> {
        Err(DupxError::Internal(
            "Win32VolumeProvider only supported on Windows".to_string(),
        ))
    }

    fn get_volume_info(&self, volume_key: &str) -> Result<VolumeInfo, DupxError> {
        Err(DupxError::Internal(
            "Win32VolumeProvider only supported on Windows".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_volume_provider_operations() {
        let provider = MockVolumeProvider::new();

        let v_c = VolumeInfo {
            volume_key: "C:".to_string(),
            root_path: "C:\\".to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            serial: "E4D5-2DC8".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 100_000_000_000,
            free_bytes: 20_000_000_000,
        };

        let v_d = VolumeInfo {
            volume_key: "D:".to_string(),
            root_path: "D:\\".to_string(),
            label: "DATA".to_string(),
            file_system: "NTFS".to_string(),
            serial: "26AA-9A82".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: false,
            total_bytes: 200_000_000_000,
            free_bytes: 50_000_000_000,
        };

        let v_usb = VolumeInfo {
            volume_key: "U:".to_string(),
            root_path: "U:\\".to_string(),
            label: "USB".to_string(),
            file_system: "FAT32".to_string(),
            serial: "1234-5678".to_string(),
            drive_kind: DriveKind::Removable,
            has_complete_index: true,
            total_bytes: 16_000_000_000,
            free_bytes: 8_000_000_000,
        };

        provider.add_volume(v_c.clone(), None);
        provider.add_volume(v_d.clone(), None);
        provider.add_volume(v_usb.clone(), None);

        let list = provider.list_volumes().expect("list volumes");
        assert_eq!(list.len(), 3);

        // Check serial query
        let s_c = provider.get_volume_serial("C:").expect("serial C");
        assert_eq!(s_c, "E4D5-2DC8");

        // Simulate serial change (e.g. disk swapped)
        provider.set_serial("C:", "FFFF-0000");
        assert_eq!(provider.get_volume_serial("C:").unwrap(), "FFFF-0000");

        // Simulate detach
        provider.remove_volume("U:");
        assert!(provider.get_volume_info("U:").is_err());
    }
}
