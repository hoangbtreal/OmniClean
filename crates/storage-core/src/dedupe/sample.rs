//! Tier 1: 3-Sample (head, mid, tail 16 KiB) fast hashing with xxh3_64.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::xxh3::xxh3_64;

pub const SAMPLE_SIZE: usize = 16384; // 16 KiB
pub const THREE_SAMPLES_THRESHOLD: u64 = (SAMPLE_SIZE * 3) as u64; // 48 KiB

/// Opens a file in read-only mode with full shared access (Read, Write, Delete).
#[cfg(windows)]
pub fn open_file_read_shared(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4) = 7
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(path)
}

#[cfg(not(windows))]
pub fn open_file_read_shared(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

/// Reads three 16 KiB samples (head, mid, tail) or whole file if size < 48 KiB,
/// and returns the 64-bit xxh3 hash as i64 (for SQLite storage).
pub fn compute_3sample_hash(path: &Path, size: u64) -> std::io::Result<i64> {
    let mut file = open_file_read_shared(path)?;

    if size < THREE_SAMPLES_THRESHOLD {
        let mut buffer = Vec::with_capacity(size as usize);
        file.read_to_end(&mut buffer)?;
        return Ok(xxh3_64(&buffer) as i64);
    }

    let mut combined = Vec::with_capacity(SAMPLE_SIZE * 3);

    // 1. Head sample: 0..16384
    let mut head = [0u8; SAMPLE_SIZE];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    combined.extend_from_slice(&head);

    // 2. Mid sample: (size - 16384) / 2
    let mid_offset = (size.saturating_sub(SAMPLE_SIZE as u64)) / 2;
    let mut mid = [0u8; SAMPLE_SIZE];
    file.seek(SeekFrom::Start(mid_offset))?;
    file.read_exact(&mut mid)?;
    combined.extend_from_slice(&mid);

    // 3. Tail sample: size - 16384
    let tail_offset = size.saturating_sub(SAMPLE_SIZE as u64);
    let mut tail = [0u8; SAMPLE_SIZE];
    file.seek(SeekFrom::Start(tail_offset))?;
    file.read_exact(&mut tail)?;
    combined.extend_from_slice(&tail);

    Ok(xxh3_64(&combined) as i64)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_compute_3sample_hash_small_and_large() {
        let dir = std::env::temp_dir().join(format!(
            "test_3sample_{}",
            std::time::SystemTime::now()
                .elapsed()
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);

        // Small file (10 KiB)
        let small_path = dir.join("small.bin");
        let small_data = vec![0x33u8; 10240];
        let mut f = File::create(&small_path).unwrap();
        f.write_all(&small_data).unwrap();
        drop(f);

        let h_small = compute_3sample_hash(&small_path, 10240).unwrap();
        assert_ne!(h_small, 0);

        // Large file (96 KiB)
        let large_path = dir.join("large.bin");
        let large_data = vec![0x77u8; 96 * 1024];
        let mut f = File::create(&large_path).unwrap();
        f.write_all(&large_data).unwrap();
        drop(f);

        let h_large = compute_3sample_hash(&large_path, 96 * 1024).unwrap();
        assert_ne!(h_large, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
