use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use crossbeam_channel::Sender;
use tracing::{info, warn};

use super::scanner::Scanner;
use super::types::{FileMeta, ScanStats, VolumeInfo};
use super::walk::{is_excluded_dir_name, is_excluded_system_file, WalkScanner};
use crate::error::IndexError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    Auto,
    Mft,
    Walk,
}

impl ScanMode {
    pub fn from_str_case(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "mft" => Self::Mft,
            "walk" => Self::Walk,
            _ => Self::Auto,
        }
    }
}

pub fn select_scanner(
    mode: ScanMode,
    mount_hint: &str,
    is_ntfs: bool,
) -> Result<Box<dyn Scanner>, IndexError> {
    match mode {
        ScanMode::Walk => {
            info!("ScanMode explicitly set to Walk for {}", mount_hint);
            Ok(Box::new(WalkScanner::new(mount_hint)))
        }
        ScanMode::Mft => {
            if !cfg!(windows) {
                return Err(IndexError::ScanFailed {
                    detail: "MFT scanning is only supported on Windows".to_string(),
                });
            }
            if !is_ntfs {
                return Err(IndexError::NotFixedNtfs {
                    volume_key: mount_hint.to_string(),
                    detail: "Volume is not formatted as NTFS".to_string(),
                });
            }
            match MftScanner::new(mount_hint) {
                Ok(s) => Ok(Box::new(s)),
                Err(e) => Err(IndexError::ScanFailed {
                    detail: format!("Failed to initialize requested MFT scanner: {e}"),
                }),
            }
        }
        ScanMode::Auto => {
            if cfg!(windows) && is_ntfs {
                match MftScanner::new(mount_hint) {
                    Ok(s) => {
                        info!("Auto mode selected MftScanner for {}", mount_hint);
                        return Ok(Box::new(s));
                    }
                    Err(e) => {
                        warn!(
                            "MFT scan unavailable ({e}). Automatically falling back to WalkScanner. (Run as Administrator for faster MFT scanning)",
                        );
                    }
                }
            } else {
                info!(
                    "Auto mode selected WalkScanner (non-Windows or non-NTFS volume: {})",
                    mount_hint
                );
            }
            Ok(Box::new(WalkScanner::new(mount_hint)))
        }
    }
}

pub struct MftScanner {
    volume_target: String,
    mount_prefix: String,
}

impl MftScanner {
    pub fn new(mount_hint: &str) -> Result<Self, IndexError> {
        let clean = mount_hint.trim_end_matches(['\\', '/']);
        let drive_letter = if clean.len() >= 2 && clean.as_bytes()[1] == b':' {
            clean[..2].to_ascii_uppercase()
        } else {
            return Err(IndexError::ScanFailed {
                detail: format!("Cannot extract drive letter from mount_hint: {mount_hint}"),
            });
        };

        let volume_target = format!(r"\\.\{}", drive_letter);
        let mount_prefix = format!(r"{}\", drive_letter);

        // Pre-check volume accessibility in READ ONLY mode
        #[cfg(windows)]
        {
            let vol = ntfs_reader::Volume::new(&volume_target).map_err(|e| {
                IndexError::MftReadFailed {
                    detail: format!("Volume {} cannot be opened in read-only mode (requires Administrator rights): {e}", volume_target),
                }
            })?;
            // Verify MFT can be initialized
            let _ = ntfs_reader::MftScan::new(vol).map_err(|e| IndexError::MftReadFailed {
                detail: format!("Failed to read MFT header for {}: {e}", volume_target),
            })?;
        }

        Ok(Self {
            volume_target,
            mount_prefix,
        })
    }
}

impl Scanner for MftScanner {
    fn scan(&self, vol: &VolumeInfo, sink: Sender<FileMeta>) -> Result<ScanStats, IndexError> {
        let start = Instant::now();
        let mut stats = ScanStats::default();

        let volume = ntfs_reader::Volume::new(&self.volume_target).map_err(|e| {
            IndexError::MftReadFailed {
                detail: format!("failed to open volume `{}`: {}", self.volume_target, e),
            }
        })?;

        let mut scan =
            ntfs_reader::MftScan::new(volume).map_err(|e| IndexError::MftReadFailed {
                detail: format!("failed to init MftScan `{}`: {}", self.volume_target, e),
            })?;

        // Directory mapping: dir_id -> (parent_dir_id, dir_name)
        let mut dir_map: HashMap<u64, (u64, String)> = HashMap::new();
        dir_map.insert(5, (5, self.mount_prefix.trim_end_matches('\\').to_string()));

        // Temporary storage for files until directory tree is resolved
        struct PendingMftFile {
            file_id: u64,
            parent_id: u64,
            name: String,
            size: u64,
            mtime_ns: i64,
            nlink: u32,
            is_cloud_stub: bool,
            phys_hint: Option<u64>,
        }

        let mut pending_files: Vec<PendingMftFile> = Vec::new();

        while let Some(chunk) = scan.next_chunk().map_err(|e| IndexError::MftReadFailed {
            detail: format!("chunk read error: {}", e),
        })? {
            for file in chunk.files() {
                if file.is_extension() || file.is_deleted() {
                    continue;
                }
                let num = file.number();
                if num < 24 && num != 5 {
                    // System metadata records ($MFT, $LogFile, $Volume etc.)
                    continue;
                }

                let std_info = file.standard_information();
                let raw_attrs = std_info.as_ref().map(|s| s.file_attributes()).unwrap_or(0);
                let mtime_ns = std_info
                    .as_ref()
                    .map(|s| s.modified().unix_timestamp_nanos() as i64)
                    .unwrap_or(0);

                let is_offline = (raw_attrs & 0x00001000) != 0; // FILE_ATTRIBUTE_OFFLINE
                let is_reparse = (raw_attrs & 0x00000400) != 0; // FILE_ATTRIBUTE_REPARSE_POINT
                let is_cloud_stub = is_offline || (is_reparse && (raw_attrs & 0x00100000 != 0));

                let file_id = file.file_id().as_reference().unwrap_or(num);

                if file.is_directory() {
                    if let Some(best) = file.best_name() {
                        let name = best.to_os_string().to_string_lossy().to_string();
                        dir_map.insert(num, (best.parent_number(), name));
                    }
                } else {
                    let mut links: Vec<(u64, String)> = Vec::new();
                    for link in file.hard_links() {
                        if link.is_dos_alias() {
                            // Section 4.3.2: Skip DOS 8.3 aliases
                            continue;
                        }
                        links.push((
                            link.parent_number(),
                            link.to_os_string().to_string_lossy().to_string(),
                        ));
                    }
                    if links.is_empty() {
                        if let Some(best) = file.best_name() {
                            if !best.is_dos_alias() {
                                links.push((
                                    best.parent_number(),
                                    best.to_os_string().to_string_lossy().to_string(),
                                ));
                            }
                        }
                    }

                    if links.is_empty() {
                        continue;
                    }

                    let nlink = links.len() as u32;
                    let file_size = ntfs_reader::FileInfo::new(&file).size;

                    for (parent_num, name_str) in links {
                        if is_excluded_system_file(&name_str) {
                            stats.skipped_files += 1;
                            continue;
                        }

                        pending_files.push(PendingMftFile {
                            file_id,
                            parent_id: parent_num,
                            name: name_str,
                            size: file_size,
                            mtime_ns,
                            nlink,
                            is_cloud_stub,
                            phys_hint: None,
                        });
                    }
                }
            }
        }

        // Path resolution cache: dir_id -> resolved_dir_path
        let mut path_cache: HashMap<u64, Option<String>> = HashMap::new();
        path_cache.insert(5, Some(self.mount_prefix.clone()));

        fn resolve_dir_path(
            dir_id: u64,
            dir_map: &HashMap<u64, (u64, String)>,
            cache: &mut HashMap<u64, Option<String>>,
            depth_guard: usize,
        ) -> Option<String> {
            if depth_guard > 64 {
                return None; // Cycle guard
            }
            if let Some(cached) = cache.get(&dir_id) {
                return cached.clone();
            }

            let (parent_id, name) = dir_map.get(&dir_id)?;
            if is_excluded_dir_name(name) {
                cache.insert(dir_id, None);
                return None;
            }

            if *parent_id == dir_id || *parent_id == 0 {
                let res = Some(format!(r"{}\", name));
                cache.insert(dir_id, res.clone());
                return res;
            }

            let parent_path = resolve_dir_path(*parent_id, dir_map, cache, depth_guard + 1)?;
            let resolved = format!(r"{}{}\", parent_path.trim_end_matches('\\'), name);
            cache.insert(dir_id, Some(resolved.clone()));
            Some(resolved)
        }

        for item in pending_files {
            let dir_path = resolve_dir_path(item.parent_id, &dir_map, &mut path_cache, 0);
            let Some(dir) = dir_path else {
                stats.skipped_files += 1;
                continue;
            };

            let full_path = format!(r"{}{}", dir, item.name);
            let ext = Path::new(&item.name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());

            stats.total_files += 1;
            stats.total_bytes += item.size;
            stats.scanned_files += 1;

            let file_meta = FileMeta {
                volume_id: vol.volume_id,
                file_id: Some(item.file_id),
                path: full_path,
                name: item.name,
                ext,
                size: item.size,
                mtime_ns: item.mtime_ns,
                nlink: item.nlink,
                is_cloud_stub: item.is_cloud_stub,
                phys_hint: item.phys_hint,
            };

            if sink.send(file_meta).is_err() {
                break;
            }
        }

        stats.elapsed_ms = start.elapsed().as_millis() as u64;
        Ok(stats)
    }
}
