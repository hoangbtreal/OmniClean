use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crossbeam_channel::Sender;
use tracing::debug;
use walkdir::WalkDir;

use super::scanner::Scanner;
use super::types::{FileMeta, ScanStats, VolumeInfo};
use crate::error::IndexError;

/// Convert Windows FILETIME (100-nanosecond intervals since January 1, 1601 UTC)
/// to standard Unix epoch nanoseconds.
pub fn filetime_to_unix_ns(ft: u64) -> i64 {
    const EPOCH_DIFFERENCE: u64 = 116_444_736_000_000_000;
    if ft >= EPOCH_DIFFERENCE {
        ((ft - EPOCH_DIFFERENCE) as i64) * 100
    } else {
        -(((EPOCH_DIFFERENCE - ft) as i64) * 100)
    }
}

pub struct WalkScanner {
    root_path: PathBuf,
}

impl WalkScanner {
    pub fn new<P: AsRef<Path>>(root_path: P) -> Self {
        Self {
            root_path: root_path.as_ref().to_path_buf(),
        }
    }
}

impl Scanner for WalkScanner {
    fn scan(&self, vol: &VolumeInfo, sink: Sender<FileMeta>) -> Result<ScanStats, IndexError> {
        let start = Instant::now();
        let mut stats = ScanStats::default();

        if !self.root_path.exists() {
            return Err(IndexError::ScanFailed {
                detail: format!("Root path {} does not exist", self.root_path.display()),
            });
        }

        let walker = WalkDir::new(&self.root_path)
            .follow_links(false)
            .same_file_system(true)
            .into_iter();

        for entry_res in walker {
            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
                    debug!("Skipping inaccessible path: {err}");
                    stats.skipped_files += 1;
                    continue;
                }
            };

            let path = entry.path();

            // Default directory exclusions (Section 6)
            if entry.file_type().is_dir() {
                if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                    if is_excluded_dir_name(name) {
                        debug!("Skipping excluded directory: {}", path.display());
                        continue;
                    }
                }
            }

            if !entry.file_type().is_file() {
                continue;
            }

            let file_name = entry.file_name().to_string_lossy().to_string();
            if is_excluded_system_file(&file_name) {
                stats.skipped_files += 1;
                continue;
            }

            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    debug!("Cannot read metadata for {}: {err}", path.display());
                    stats.skipped_files += 1;
                    continue;
                }
            };

            let size = meta.len();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());

            let (file_id, nlink, is_cloud_stub, mtime_ns) = extract_platform_meta(path, &meta);

            let file_meta = FileMeta {
                volume_id: vol.volume_id,
                file_id,
                path: path.to_string_lossy().to_string(),
                name: file_name,
                ext,
                size,
                mtime_ns,
                nlink,
                is_cloud_stub,
                phys_hint: None,
            };

            stats.total_files += 1;
            stats.total_bytes += size;
            stats.scanned_files += 1;

            if sink.send(file_meta).is_err() {
                // Receiver was dropped / cancelled
                break;
            }
        }

        stats.elapsed_ms = start.elapsed().as_millis() as u64;
        Ok(stats)
    }
}

pub fn is_excluded_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "$recycle.bin"
        || lower == "system volume information"
        || lower == ".git"
        || lower == "node_modules"
        || lower == "target"
        || lower == ".gemini"
}

pub fn is_excluded_system_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "pagefile.sys"
        || lower == "hiberfil.sys"
        || lower == "swapfile.sys"
        || lower == "dumpstack.log"
}

#[cfg(windows)]
fn extract_platform_meta(path: &Path, meta: &fs::Metadata) -> (Option<u64>, u32, bool, i64) {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let attrs = meta.file_attributes();
    let is_offline = (attrs & FILE_ATTRIBUTE_OFFLINE.0) != 0;
    let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
    let is_cloud_stub = is_offline || (is_reparse && attrs & 0x00100000 != 0); // e.g. OneDrive pinned

    let mtime_ns = filetime_to_unix_ns(meta.last_write_time());

    // Try to open file to query exact 64-bit FRN and nlink
    let mut file_id = None;
    let mut nlink = 1;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Open file READ_ATTRIBUTES without locking
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // query attributes only
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_REPARSE_POINT.0),
            None,
        )
    };

    if let Ok(h) = handle {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let ok = unsafe { GetFileInformationByHandle(h, &mut info) };
        if ok.is_ok() {
            let high = info.nFileIndexHigh as u64;
            let low = info.nFileIndexLow as u64;
            file_id = Some((high << 32) | low);
            nlink = info.nNumberOfLinks;
        }
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(h) };
    }

    (file_id, nlink, is_cloud_stub, mtime_ns)
}

#[cfg(not(windows))]
fn extract_platform_meta(_path: &Path, meta: &fs::Metadata) -> (Option<u64>, u32, bool, i64) {
    use std::os::unix::fs::MetadataExt;
    let file_id = Some(meta.ino());
    let nlink = meta.nlink() as u32;
    let mtime_ns = meta.mtime_nsec();
    (file_id, nlink, false, mtime_ns)
}
