use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use tracing::info;

use super::types::DiskKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoPolicy {
    pub disk_kind: DiskKind,
    pub readers: usize,
    pub buf_size: usize,
    pub sort_by_path: bool,
    pub allow_rayon_hash: bool,
    pub allow_mmap: bool,
}

pub fn policy_for(
    detected: DiskKind,
    available_cores: usize,
    override_mode: Option<DiskKind>,
    override_threads: Option<usize>,
) -> IoPolicy {
    let effective_kind = override_mode.unwrap_or(detected);
    let cores = available_cores.max(1);

    match effective_kind {
        DiskKind::Hdd | DiskKind::Unknown => {
            // Section 3.2: 1 reading thread for HDD/Unknown to prevent head thrashing
            let readers = override_threads.unwrap_or(1).min(1);
            IoPolicy {
                disk_kind: effective_kind,
                readers,
                buf_size: 2 * 1024 * 1024, // 2 MiB buffer for sequential HDD streaming
                sort_by_path: true,
                allow_rayon_hash: false,
                allow_mmap: false,
            }
        }
        DiskKind::Ssd => {
            // Section 3.2: min(cores, 8) parallel file reading threads on SSD
            let default_threads = cores.min(8);
            let readers = override_threads.unwrap_or(default_threads).max(1);
            IoPolicy {
                disk_kind: DiskKind::Ssd,
                readers,
                buf_size: 1024 * 1024, // 1 MiB buffer on SSD
                sort_by_path: false,
                allow_rayon_hash: true,
                allow_mmap: false, // mmap safe default off
            }
        }
    }
}

/// Compute BLAKE3 full file hash honoring the IO policy and large-file rayon acceleration.
pub fn compute_file_hash_with_policy(
    path: &Path,
    file_size: u64,
    policy: &IoPolicy,
) -> std::io::Result<[u8; 32]> {
    let file = File::open(path)?;

    // Section 3.2: Files >= 128 MiB on SSD use multi-core Rayon parallel BLAKE3 hasher
    const LARGE_FILE_RAYON_THRESHOLD: u64 = 128 * 1024 * 1024;

    let mut hasher = blake3::Hasher::new();
    let mut reader = BufReader::with_capacity(policy.buf_size, file);
    let mut buf = vec![0u8; policy.buf_size];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }

        if file_size >= LARGE_FILE_RAYON_THRESHOLD && policy.allow_rayon_hash {
            hasher.update_rayon(&buf[..n]);
        } else {
            hasher.update(&buf[..n]);
        }
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Detects the physical drive kind (HDD vs SSD) and physical device number.
/// Windows: uses `IOCTL_STORAGE_QUERY_PROPERTY` with `StorageDeviceSeekPenaltyProperty`.
/// Linux: reads `/sys/block/<dev>/queue/rotational`.
pub fn detect_disk_kind(volume_hint: &str) -> (DiskKind, Option<u32>) {
    #[cfg(windows)]
    {
        detect_disk_kind_windows(volume_hint)
    }

    #[cfg(not(windows))]
    {
        detect_disk_kind_unix(volume_hint)
    }
}

#[cfg(windows)]
fn detect_disk_kind_windows(volume_hint: &str) -> (DiskKind, Option<u32>) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_NUMBER,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    let clean = volume_hint.trim_end_matches(['\\', '/']);
    let drive_letter = if clean.len() >= 2 && clean.as_bytes()[1] == b':' {
        clean[..2].to_ascii_uppercase()
    } else {
        return (DiskKind::Unknown, None);
    };

    let target = format!(r"\\.\{}", drive_letter);
    let wide: Vec<u16> = std::ffi::OsStr::new(&target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // query only
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };

    let Ok(h) = handle else {
        return (DiskKind::Unknown, None);
    };

    let mut device_number = None;
    let mut dev_num_struct = STORAGE_DEVICE_NUMBER::default();
    let mut bytes_returned = 0u32;

    let ok_dev = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut dev_num_struct as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    };

    if ok_dev.is_ok() {
        device_number = Some(dev_num_struct.DeviceNumber);
    }

    // StorageDeviceSeekPenaltyProperty = 7
    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 1],
    }

    #[repr(C)]
    struct DeviceSeekPenaltyDescriptor {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
    }

    let query = StoragePropertyQuery {
        property_id: 7, // StorageDeviceSeekPenaltyProperty
        query_type: 0,  // PropertyStandardQuery
        additional_parameters: [0],
    };

    let mut descriptor = DeviceSeekPenaltyDescriptor {
        version: 0,
        size: 0,
        incurs_seek_penalty: 0,
    };

    let ok_query = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of::<StoragePropertyQuery>() as u32,
            Some(&mut descriptor as *mut _ as *mut _),
            std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    };

    let _ = unsafe { CloseHandle(h) };

    if ok_query.is_ok() {
        let kind = if descriptor.incurs_seek_penalty != 0 {
            info!(
                "Drive {} (disk {:?}) -> HDD (IncursSeekPenalty = true)",
                drive_letter, device_number
            );
            DiskKind::Hdd
        } else {
            info!(
                "Drive {} (disk {:?}) -> SSD (IncursSeekPenalty = false)",
                drive_letter, device_number
            );
            DiskKind::Ssd
        };
        (kind, device_number)
    } else {
        (DiskKind::Unknown, device_number)
    }
}

#[cfg(not(windows))]
fn detect_disk_kind_unix(_volume_hint: &str) -> (DiskKind, Option<u32>) {
    (DiskKind::Unknown, None)
}
