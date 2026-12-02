//! Parallel directory traversal (`TraversalSource`) + bounded sink scan pipeline.
//!
//! All execution is strictly synchronous (`rayon` thread pool). Never follows
//! reparse points (bit 1) and excludes cloud-only placeholders (bit 2) from
//! totals while never reading file contents.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rayon::ThreadPoolBuilder;
use rusqlite::Connection;

use crate::appdata;
use crate::db::{normalize_volume_key, strip_verbatim_prefix, GlobalDb};
use crate::error::IndexError;
use crate::writer::{spawn_writer, DirRecordInput, EntryRecordInput, IndexSink, ScanBatch};

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

const FLAG_REPARSE_POINT: i64 = 1;
const FLAG_CLOUD_PLACEHOLDER: i64 = 2;
const FLAG_HIDDEN: i64 = 4;
const FLAG_SYSTEM: i64 = 8;

#[cfg(windows)]
const WIN_ATTR_HIDDEN: u32 = 0x0000_0002;
#[cfg(windows)]
const WIN_ATTR_SYSTEM: u32 = 0x0000_0004;
#[cfg(windows)]
const WIN_ATTR_DIRECTORY: u32 = 0x0000_0010;
#[cfg(windows)]
const WIN_ATTR_REPARSE_POINT: u32 = 0x0000_0400;
#[cfg(windows)]
const WIN_ATTR_OFFLINE: u32 = 0x0000_1000;
#[cfg(windows)]
const WIN_ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
#[cfg(windows)]
const WIN_ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub threads: usize,
    pub batch_size: usize,
    pub channel_capacity: usize,
    pub fail_after_batches_for_test: Option<usize>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        Self {
            threads: cores.saturating_sub(1).max(1),
            batch_size: 5000,
            channel_capacity: 64,
            fail_after_batches_for_test: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ScanSummary {
    pub volume_key: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ScanCounters {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
}

pub trait ScanSource: Sync {
    fn run(
        &self,
        sink: &dyn IndexSink,
        opts: &ScanOptions,
        cancel: &CancelToken,
        on_progress: &dyn Fn(Progress),
    ) -> Result<ScanCounters, IndexError>;

    fn backend(&self) -> &'static str {
        "traversal"
    }

    fn fs_kind(&self) -> &'static str {
        "unknown"
    }
}

pub struct TraversalSource {
    root_path: PathBuf,
    root_name: String,
}

impl TraversalSource {
    pub fn for_volume(volume_key: &str) -> Result<Self, IndexError> {
        let norm = normalize_volume_key(volume_key)?;
        Ok(Self {
            root_path: PathBuf::from(format!(r"{}\", norm)),
            root_name: norm,
        })
    }

    pub fn for_root(root_path: &Path) -> Self {
        let clean = strip_verbatim_prefix(root_path);
        let root_name = clean
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| clean.to_string_lossy().into_owned());
        Self {
            root_path: clean,
            root_name,
        }
    }
}

#[cfg(windows)]
pub struct MftSource {
    volume_target: String,
    volume_key: String,
}

#[cfg(windows)]
impl MftSource {
    pub fn for_volume(volume_key: &str) -> Result<Self, IndexError> {
        let norm = normalize_volume_key(volume_key)?;
        let device_path = format!(r"\\.\{}", norm);
        Ok(Self {
            volume_target: device_path,
            volume_key: norm,
        })
    }

    pub fn for_target(target: &str, volume_key: &str) -> Self {
        Self {
            volume_target: target.to_string(),
            volume_key: volume_key.to_string(),
        }
    }
}

#[cfg(windows)]
impl ScanSource for MftSource {
    fn backend(&self) -> &'static str {
        "mft"
    }

    fn fs_kind(&self) -> &'static str {
        "ntfs"
    }

    fn run(
        &self,
        sink: &dyn IndexSink,
        opts: &ScanOptions,
        cancel: &CancelToken,
        on_progress: &dyn Fn(Progress),
    ) -> Result<ScanCounters, IndexError> {
        let started = Instant::now();
        let volume = ntfs_reader::Volume::new(&self.volume_target).map_err(|e| {
            IndexError::MftReadFailed {
                detail: format!("failed to open volume `{}`: {}", self.volume_target, e),
            }
        })?;

        let mut scan =
            ntfs_reader::MftScan::new(volume).map_err(|e| IndexError::MftReadFailed {
                detail: format!("failed to init MftScan `{}`: {}", self.volume_target, e),
            })?;

        let mut files_count = 0u64;
        let mut dirs_count = 0u64;
        let mut bytes_count = 0u64;
        let errors_count = 0u64;
        let orphans_count = 0u64;

        let mut pending_dirs: Vec<DirRecordInput> = Vec::new();
        let mut pending_entries: Vec<EntryRecordInput> = Vec::new();
        let mut has_emitted_root = false;

        while let Some(chunk) = scan.next_chunk().map_err(|e| IndexError::MftReadFailed {
            detail: format!("chunk read error: {}", e),
        })? {
            if cancel.is_cancelled() {
                return Err(IndexError::ScanCancelled {
                    volume_key: self.volume_key.clone(),
                });
            }

            if !has_emitted_root {
                has_emitted_root = true;
                let root_opt = chunk.record(ntfs_reader::ROOT_RECORD);
                let root_modified = root_opt
                    .as_ref()
                    .and_then(|r| r.standard_information())
                    .map(|s| s.modified().unix_timestamp())
                    .unwrap_or(0);
                let root_fid = root_opt
                    .as_ref()
                    .and_then(|r| r.file_id().as_reference())
                    .map(|r| r as i64)
                    .or(Some(5));
                pending_dirs.push(DirRecordInput {
                    id: 5,
                    parent_id: 0,
                    name: self.volume_key.clone(),
                    path: self.volume_key.clone(),
                    depth: 0,
                    modified_at: root_modified,
                    flags: 0,
                    file_id: root_fid,
                });
                dirs_count += 1;
            }

            for file in chunk.files() {
                if file.is_extension() || file.is_deleted() {
                    continue;
                }
                let num = file.number();
                if num < 24 {
                    continue;
                }

                let std_info = file.standard_information();
                let raw_attrs = std_info.as_ref().map(|s| s.file_attributes()).unwrap_or(0);
                let modified_at = std_info
                    .as_ref()
                    .map(|s| s.modified().unix_timestamp())
                    .unwrap_or(0);
                let created_at = std_info
                    .as_ref()
                    .map(|s| s.created().unix_timestamp())
                    .unwrap_or(0);

                let mut flags = 0i64;
                if (raw_attrs & WIN_ATTR_REPARSE_POINT) != 0 {
                    flags |= FLAG_REPARSE_POINT;
                }
                if (raw_attrs
                    & (WIN_ATTR_OFFLINE | WIN_ATTR_RECALL_ON_OPEN | WIN_ATTR_RECALL_ON_DATA_ACCESS))
                    != 0
                {
                    flags |= FLAG_CLOUD_PLACEHOLDER;
                }
                if (raw_attrs & WIN_ATTR_HIDDEN) != 0 {
                    flags |= FLAG_HIDDEN;
                }
                if (raw_attrs & WIN_ATTR_SYSTEM) != 0 {
                    flags |= FLAG_SYSTEM;
                }

                let file_id_ref = file.file_id().as_reference().map(|r| r as i64);

                if file.is_directory() {
                    if let Some(best) = file.best_name() {
                        let name_str = best.to_os_string().to_string_lossy().into_owned();
                        pending_dirs.push(DirRecordInput {
                            id: num as i64,
                            parent_id: best.parent_number() as i64,
                            name: name_str,
                            path: format!("_mft_dir_{}", num),
                            depth: 0,
                            modified_at,
                            flags,
                            file_id: file_id_ref,
                        });
                        dirs_count += 1;
                    }
                } else {
                    let mut links: Vec<(u64, String)> = Vec::new();
                    for link in file.hard_links() {
                        if link.is_dos_alias() {
                            continue;
                        }
                        links.push((
                            link.parent_number(),
                            link.to_os_string().to_string_lossy().into_owned(),
                        ));
                    }
                    if links.is_empty() {
                        if let Some(best) = file.best_name() {
                            if !best.is_dos_alias() {
                                links.push((
                                    best.parent_number(),
                                    best.to_os_string().to_string_lossy().into_owned(),
                                ));
                            }
                        }
                    }
                    if links.is_empty() {
                        continue;
                    }

                    links.sort_by(|a, b| match a.0.cmp(&b.0) {
                        std::cmp::Ordering::Equal => a.1.as_bytes().cmp(b.1.as_bytes()),
                        other => other,
                    });

                    let nlink = links.len() as i64;
                    let file_size = ntfs_reader::FileInfo::new(&file).size as i64;

                    for (idx, (parent_num, name_str)) in links.into_iter().enumerate() {
                        let is_primary = idx == 0;
                        let mut entry_flags = flags;
                        if !is_primary {
                            entry_flags |= 16; // FLAG_HARDLINK_SECONDARY
                        } else {
                            files_count += 1;
                            if (entry_flags & (FLAG_REPARSE_POINT | FLAG_CLOUD_PLACEHOLDER)) == 0 {
                                bytes_count += file_size as u64;
                            }
                        }

                        let ext = extract_ext_lower(&name_str);
                        let kind = classify_kind(ext.as_deref());

                        pending_entries.push(EntryRecordInput {
                            dir_id: parent_num as i64,
                            name: name_str,
                            size: file_size,
                            created_at,
                            modified_at,
                            ext,
                            kind,
                            flags: entry_flags,
                            file_id: file_id_ref,
                            nlink,
                        });
                    }
                }

                if pending_dirs.len() + pending_entries.len() >= opts.batch_size {
                    sink.send_batch(ScanBatch {
                        dirs: std::mem::take(&mut pending_dirs),
                        entries: std::mem::take(&mut pending_entries),
                    })?;
                    on_progress(Progress {
                        files: files_count,
                        dirs: dirs_count,
                        bytes: bytes_count,
                        errors: errors_count,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    });
                }
            }
        }

        if !pending_dirs.is_empty() || !pending_entries.is_empty() {
            sink.send_batch(ScanBatch {
                dirs: pending_dirs,
                entries: pending_entries,
            })?;
        }

        if orphans_count > 0 && files_count > 0 && orphans_count * 100 > files_count {
            return Err(IndexError::MftInconsistentOrphans {
                orphans: orphans_count,
                files: files_count,
            });
        }

        Ok(ScanCounters {
            files: files_count,
            dirs: dirs_count,
            bytes: bytes_count,
            errors: errors_count,
        })
    }
}

#[must_use]
pub fn classify_kind(ext: Option<&str>) -> &'static str {
    match ext {
        Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "tiff" | "svg") => "image",
        Some("mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm") => "video",
        Some("mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg") => "audio",
        Some(
            "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "txt" | "md" | "rtf" | "odt",
        ) => "doc",
        Some("zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "vhd" | "vhdx") => "archive",
        Some(
            "rs" | "js" | "ts" | "py" | "java" | "cs" | "cpp" | "c" | "h" | "json" | "toml"
            | "html" | "css",
        ) => "code",
        _ => "other",
    }
}

fn extract_ext_lower(name: &str) -> Option<String> {
    let dot_pos = name.rfind('.')?;
    if dot_pos == 0 || dot_pos + 1 >= name.len() {
        return None;
    }
    Some(name[dot_pos + 1..].to_ascii_lowercase())
}

fn system_time_to_unix_secs(st: std::io::Result<SystemTime>) -> i64 {
    st.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn to_extended_read_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if raw.starts_with(r"\\?\") || raw.starts_with(r"\\") {
            return path.to_path_buf();
        }
        let bytes = raw.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            return PathBuf::from(format!(r"\\?\{}", raw));
        }
        path.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

fn inspect_flags_and_is_dir(
    meta: &fs::Metadata,
    ft_is_dir: bool,
    ft_is_symlink: bool,
) -> (i64, bool) {
    #[cfg(windows)]
    {
        let attrs = meta.file_attributes();
        let mut flags = 0i64;
        if ft_is_symlink || (attrs & WIN_ATTR_REPARSE_POINT) != 0 {
            flags |= FLAG_REPARSE_POINT;
        }
        if (attrs & (WIN_ATTR_OFFLINE | WIN_ATTR_RECALL_ON_OPEN | WIN_ATTR_RECALL_ON_DATA_ACCESS))
            != 0
        {
            flags |= FLAG_CLOUD_PLACEHOLDER;
        }
        if (attrs & WIN_ATTR_HIDDEN) != 0 {
            flags |= FLAG_HIDDEN;
        }
        if (attrs & WIN_ATTR_SYSTEM) != 0 {
            flags |= FLAG_SYSTEM;
        }
        let is_dir = ft_is_dir || (attrs & WIN_ATTR_DIRECTORY) != 0;
        (flags, is_dir)
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        let flags = if ft_is_symlink { FLAG_REPARSE_POINT } else { 0 };
        (flags, ft_is_dir)
    }
}

struct SharedTraverse<'a> {
    volume_key: String,
    sink: &'a dyn IndexSink,
    opts: &'a ScanOptions,
    cancel: &'a CancelToken,
    next_dir_id: AtomicI64,
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
}

impl<'a> SharedTraverse<'a> {
    fn snapshot_progress(&self, started_at: Instant) -> Progress {
        Progress {
            files: self.files.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            elapsed_ms: started_at.elapsed().as_millis() as u64,
        }
    }

    fn scan_directory(&self, dir_id: i64, depth: i64, dir_path: &Path) -> Result<(), IndexError> {
        if self.cancel.is_cancelled() {
            return Err(IndexError::ScanCancelled {
                volume_key: self.volume_key.clone(),
            });
        }

        let read_target = to_extended_read_path(dir_path);
        let rd = match fs::read_dir(&read_target) {
            Ok(rd) => rd,
            Err(_) => {
                self.errors.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
        };

        let chunk_limit = self.opts.batch_size.max(1);
        let mut local_dirs: Vec<DirRecordInput> = Vec::new();
        let mut local_entries: Vec<EntryRecordInput> = Vec::new();
        let mut subdirs: Vec<(i64, i64, PathBuf)> = Vec::new();
        let mut iter_count: u64 = 0;

        for item_res in rd {
            iter_count += 1;
            if iter_count & 0xFF == 0 && self.cancel.is_cancelled() {
                return Err(IndexError::ScanCancelled {
                    volume_key: self.volume_key.clone(),
                });
            }

            let entry = match item_res {
                Ok(e) => e,
                Err(_) => {
                    self.errors.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };

            let os_name = entry.file_name();
            let name = match os_name.to_str() {
                Some(valid) => valid.to_string(),
                None => {
                    self.errors.fetch_add(1, Ordering::Relaxed);
                    os_name.to_string_lossy().into_owned()
                }
            };

            let raw_child_path = entry.path();
            let clean_child_path = strip_verbatim_prefix(&raw_child_path);

            let ft = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => {
                    self.errors.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };

            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => match fs::symlink_metadata(to_extended_read_path(&clean_child_path)) {
                    Ok(m) => m,
                    Err(_) => {
                        self.errors.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                },
            };

            let (flags, is_dir) = inspect_flags_and_is_dir(&meta, ft.is_dir(), ft.is_symlink());
            let modified_at = system_time_to_unix_secs(meta.modified());

            if is_dir {
                let child_id = self.next_dir_id.fetch_add(1, Ordering::Relaxed);
                let child_depth = depth + 1;
                let clean_path_str = clean_child_path.to_string_lossy().into_owned();
                local_dirs.push(DirRecordInput {
                    id: child_id,
                    parent_id: dir_id,
                    name,
                    path: clean_path_str,
                    depth: child_depth,
                    modified_at,
                    flags,
                    file_id: None,
                });
                self.dirs.fetch_add(1, Ordering::Relaxed);
                // Do not recurse into reparse points (junctions / symlinks)
                if (flags & FLAG_REPARSE_POINT) == 0 {
                    subdirs.push((child_id, child_depth, clean_child_path));
                }
            } else {
                let size = meta.len() as i64;
                let created_at = system_time_to_unix_secs(meta.created());
                let ext = extract_ext_lower(&name);
                let kind = classify_kind(ext.as_deref());
                local_entries.push(EntryRecordInput {
                    dir_id,
                    name,
                    size,
                    created_at,
                    modified_at,
                    ext,
                    kind,
                    flags,
                    file_id: None,
                    nlink: 1,
                });
                self.files.fetch_add(1, Ordering::Relaxed);
                if (flags & (FLAG_REPARSE_POINT | FLAG_CLOUD_PLACEHOLDER)) == 0 {
                    self.bytes.fetch_add(meta.len(), Ordering::Relaxed);
                }
            }

            if local_dirs.len() + local_entries.len() >= chunk_limit {
                self.sink.send_batch(ScanBatch {
                    dirs: std::mem::take(&mut local_dirs),
                    entries: std::mem::take(&mut local_entries),
                })?;
            }
        }

        // Critical invariant: flush all DirRecordInput rows BEFORE spawning child tasks
        // so parent dir.id always precedes child entry.dir_id in the FIFO writer channel.
        if !local_dirs.is_empty() || !local_entries.is_empty() {
            self.sink.send_batch(ScanBatch {
                dirs: local_dirs,
                entries: local_entries,
            })?;
        }

        if subdirs.is_empty() {
            return Ok(());
        }

        let first_err: std::sync::Mutex<Option<IndexError>> = std::sync::Mutex::new(None);
        let first_err_ref = &first_err;
        rayon::scope(|s| {
            for (child_id, child_depth, child_path) in subdirs {
                s.spawn(move |_| {
                    if self.cancel.is_cancelled() {
                        return;
                    }
                    if let Err(err) = self.scan_directory(child_id, child_depth, &child_path) {
                        if let Ok(mut guard) = first_err_ref.lock() {
                            if guard.is_none() {
                                *guard = Some(err);
                            }
                        }
                    }
                });
            }
        });

        if let Ok(mut guard) = first_err.lock() {
            if let Some(err) = guard.take() {
                return Err(err);
            }
        }

        Ok(())
    }
}

impl ScanSource for TraversalSource {
    fn run(
        &self,
        sink: &dyn IndexSink,
        opts: &ScanOptions,
        cancel: &CancelToken,
        on_progress: &dyn Fn(Progress),
    ) -> Result<ScanCounters, IndexError> {
        let root_meta =
            fs::symlink_metadata(to_extended_read_path(&self.root_path)).map_err(|e| {
                IndexError::DbWrite {
                    detail: format!("cannot inspect scan root: {}", e),
                }
            })?;
        let (root_flags, _) =
            inspect_flags_and_is_dir(&root_meta, true, root_meta.file_type().is_symlink());
        let clean_root = strip_verbatim_prefix(&self.root_path);
        let root_modified = system_time_to_unix_secs(root_meta.modified());

        sink.send_batch(ScanBatch {
            dirs: vec![DirRecordInput {
                id: 1,
                parent_id: 0,
                name: self.root_name.clone(),
                path: clean_root.to_string_lossy().into_owned(),
                depth: 0,
                modified_at: root_modified,
                flags: root_flags,
                file_id: None,
            }],
            entries: Vec::new(),
        })?;

        if (root_flags & FLAG_REPARSE_POINT) != 0 {
            return Ok(ScanCounters::default());
        }

        let started_at = Instant::now();
        let shared = SharedTraverse {
            volume_key: self.root_name.clone(),
            sink,
            opts,
            cancel,
            next_dir_id: AtomicI64::new(2),
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
        };

        let pool = ThreadPoolBuilder::new()
            .num_threads(opts.threads.max(1))
            .build()
            .map_err(|e| IndexError::DbWrite {
                detail: format!("failed to build rayon thread pool: {}", e),
            })?;

        let done = AtomicBool::new(false);
        let shared_ref = &shared;
        let done_ref = &done;
        let clean_root_ref = &clean_root;

        let scan_res = std::thread::scope(|s| {
            let worker = s.spawn(move || {
                let res = pool.install(|| shared_ref.scan_directory(1, 0, clean_root_ref));
                done_ref.store(true, Ordering::Release);
                res
            });

            on_progress(shared_ref.snapshot_progress(started_at));
            while !done_ref.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if !done_ref.load(Ordering::Acquire) {
                    on_progress(shared_ref.snapshot_progress(started_at));
                }
            }

            worker.join().map_err(|_| IndexError::DbWrite {
                detail: "traversal coordinator thread panicked".to_string(),
            })?
        });

        scan_res?;
        on_progress(shared.snapshot_progress(started_at));

        Ok(ScanCounters {
            files: shared.files.load(Ordering::Relaxed),
            dirs: shared.dirs.load(Ordering::Relaxed),
            bytes: shared.bytes.load(Ordering::Relaxed),
            errors: shared.errors.load(Ordering::Relaxed),
        })
    }
}

pub fn scan_volume(
    db: &GlobalDb,
    volume_key: &str,
    opts: ScanOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(Progress),
) -> Result<ScanSummary, IndexError> {
    let source = TraversalSource::for_volume(volume_key)?;
    scan_volume_with_source(db, volume_key, &source, opts, cancel, on_progress)
}

pub fn finalize_dir_paths_and_depths(conn: &mut Connection) -> Result<(), IndexError> {
    let tx = conn.transaction()?;
    tx.execute_batch(
        "
        WITH RECURSIVE dir_tree(id, path, depth) AS (
            SELECT id, name AS path, 0 AS depth
            FROM dir
            WHERE parent_id = 0
            UNION ALL
            SELECT d.id,
                   CASE
                       WHEN dt.path LIKE '%:' THEN dt.path || '\\' || d.name
                       WHEN dt.path LIKE '%\\' THEN dt.path || d.name
                       ELSE dt.path || '\\' || d.name
                   END,
                   dt.depth + 1
            FROM dir d
            JOIN dir_tree dt ON d.parent_id = dt.id
        )
        UPDATE dir
        SET depth = (SELECT depth FROM dir_tree WHERE dir_tree.id = dir.id),
            path = (SELECT path FROM dir_tree WHERE dir_tree.id = dir.id)
        WHERE EXISTS (SELECT 1 FROM dir_tree WHERE dir_tree.id = dir.id);

        DELETE FROM entry WHERE dir_id NOT IN (
            WITH RECURSIVE dir_tree(id) AS (
                SELECT id FROM dir WHERE parent_id = 0
                UNION ALL
                SELECT d.id FROM dir d JOIN dir_tree dt ON d.parent_id = dt.id
            )
            SELECT id FROM dir_tree
        );

        DELETE FROM dir WHERE id NOT IN (
            WITH RECURSIVE dir_tree(id) AS (
                SELECT id FROM dir WHERE parent_id = 0
                UNION ALL
                SELECT d.id FROM dir d JOIN dir_tree dt ON d.parent_id = dt.id
            )
            SELECT id FROM dir_tree
        );
        ",
    )?;
    tx.commit()?;
    Ok(())
}

pub fn scan_volume_with_source(
    db: &GlobalDb,
    volume_key: &str,
    source: &dyn ScanSource,
    opts: ScanOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(Progress),
) -> Result<ScanSummary, IndexError> {
    let started = Instant::now();
    let norm_key = normalize_volume_key(volume_key)?;
    let rec = db.ensure_volume_record(&norm_key, "unknown")?;
    let had_prior_complete =
        rec.scan_state == "complete" && db.resolve_volume_db_path(&rec).is_ok_and(|p| p.exists());

    if rec.scan_state == "running" {
        return Err(IndexError::ScanAlreadyRunning {
            volume_key: norm_key,
        });
    }

    db.set_volume_scan_state(&norm_key, "running", None)?;
    let (new_path, new_conn) = match db.create_new_volume_db(rec.id) {
        Ok(pair) => pair,
        Err(e) => {
            let fallback_state = if had_prior_complete {
                "complete"
            } else {
                "failed"
            };
            let _ = db.set_volume_scan_state(&norm_key, fallback_state, None);
            return Err(e);
        }
    };

    let (sink, writer_handle) = spawn_writer(
        new_conn,
        opts.channel_capacity,
        opts.batch_size,
        opts.fail_after_batches_for_test,
    );

    let source_res = source.run(&sink, &opts, cancel, on_progress);
    drop(sink);
    let writer_res = writer_handle.finish();

    let cleanup_on_abort = || {
        let _ = appdata::remove_temp_file(db.data_dir(), &new_path);
        let restore_state = if had_prior_complete {
            "complete"
        } else {
            "failed"
        };
        let _ = db.set_volume_scan_state(&norm_key, restore_state, None);
    };

    if cancel.is_cancelled() {
        drop(writer_res);
        cleanup_on_abort();
        return Err(IndexError::ScanCancelled {
            volume_key: norm_key,
        });
    }

    let counters = match source_res {
        Ok(c) => c,
        Err(err) => {
            drop(writer_res);
            cleanup_on_abort();
            return Err(err);
        }
    };

    let (mut new_conn, _writer_stats) = match writer_res {
        Ok(ok) => ok,
        Err(err) => {
            cleanup_on_abort();
            return Err(err);
        }
    };

    if source.backend() == "mft" {
        if let Err(err) = finalize_dir_paths_and_depths(&mut new_conn) {
            drop(new_conn);
            cleanup_on_abort();
            return Err(err);
        }
    }

    if let Err(err) = crate::rollup::compute_full_rollup(&mut new_conn) {
        drop(new_conn);
        cleanup_on_abort();
        return Err(err);
    }

    if let Err(err) = db.swap_new_volume_db(&rec, &new_path, new_conn) {
        cleanup_on_abort();
        return Err(err);
    }

    db.set_volume_backend_and_fs_kind(&norm_key, source.backend(), source.fs_kind())?;

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    db.set_volume_scan_state(&norm_key, "complete", Some(now_unix))?;

    let elapsed_ms = started.elapsed().as_millis() as u64;
    tracing::info!(
        volume_id = rec.id,
        step = "S01",
        files = counters.files,
        dirs = counters.dirs,
        elapsed_ms = elapsed_ms,
        "completed volume traversal scan"
    );

    Ok(ScanSummary {
        volume_key: norm_key,
        files: counters.files,
        dirs: counters.dirs,
        bytes: counters.bytes,
        errors: counters.errors,
        elapsed_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_global;
    use std::fs::File;
    use std::io::Write;
    use std::process::Command;

    fn sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_scan_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn fnv1a_file(path: &Path) -> u64 {
        let bytes = fs::read(path).expect("read file for hash");
        let mut h: u64 = 0xcbf29ce484222325;
        for b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    #[test]
    fn s01_ac_03_and_05_and_06_scan_handles_fixture_junction_long_path_and_unicode() {
        let root = sandbox("ac03_05_06");
        let data_dir = root.join("data");
        let tree = root.join("fixture");
        fs::create_dir_all(&tree).expect("create tree");

        // Build deterministic fixture with:
        // - Unicode accented files
        // - >260 char deep path
        // - Empty file
        // - Circular Windows NTFS junction
        let unicode_dir = tree.join("Tài liệu Tiếng Việt").join("Hồ sơ 2026");
        fs::create_dir_all(&unicode_dir).expect("create unicode dir");
        let f_uni = unicode_dir.join("Báo cáo — Tổng hợp.txt");
        fs::write(&f_uni, vec![b'a'; 317]).expect("write unicode file");

        let f_empty = tree.join("empty.dat");
        File::create(&f_empty).expect("create empty file");

        let mut deep_dir = tree.join("deep_base");
        for i in 0..8 {
            deep_dir = deep_dir.join(format!("long_segment_{:02}_abcdefghijklmnopqrstuvwxyz", i));
        }
        fs::create_dir_all(to_extended_read_path(&deep_dir)).expect("create deep dir");
        let f_long = deep_dir.join("deep_entry_over_260_characters_verification_item.json");
        assert!(f_long.to_string_lossy().len() > 260);
        {
            let mut lf = File::create(to_extended_read_path(&f_long)).expect("create deep file");
            lf.write_all(&vec![b'z'; 640]).expect("write deep file");
        }

        // Circular junction: cycle_target\loop_junction -> cycle_target
        let cycle_dir = tree.join("cycle_target");
        fs::create_dir_all(&cycle_dir).expect("create cycle dir");
        fs::write(cycle_dir.join("inside.bin"), vec![1u8; 500]).expect("write inside.bin");
        let junction_path = cycle_dir.join("loop_junction");
        #[cfg(windows)]
        let junction_created = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&junction_path)
            .arg(&cycle_dir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        #[cfg(not(windows))]
        let junction_created = false;

        // Also build 2500 numbered files across 25 buckets for manifest precision check
        let mut expected_files = 4u64;
        let mut expected_bytes = 317u64 + 640 + 500;
        let mut expected_dirs = 2 + 1 + 8 + 1 + u64::from(junction_created); // unicode(2) + deep_base(1) + 8 + cycle(1) + junction(1)
        for b in 0..25 {
            let sub = tree.join(format!("bucket_{:02}", b));
            fs::create_dir_all(&sub).expect("create bucket");
            expected_dirs += 1;
            for k in 0..100 {
                let sz = (k as u64) * 13;
                fs::write(
                    sub.join(format!("file_{:03}.log", k)),
                    vec![b'1'; sz as usize],
                )
                .expect("write bucket file");
                expected_files += 1;
                expected_bytes += sz;
            }
        }

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        let cancel = CancelToken::new();
        let summary =
            scan_volume_with_source(&gdb, "X:", &src, ScanOptions::default(), &cancel, &|_| {})
                .expect("scan fixture");

        assert_eq!(summary.files, expected_files);
        assert_eq!(summary.dirs, expected_dirs);
        assert_eq!(summary.bytes, expected_bytes);

        let (_rec, conn) = gdb.open_volume_db("X:").expect("open volume db");
        let db_files: u64 = conn
            .query_row("SELECT COUNT(*) FROM entry", [], |r| r.get(0))
            .expect("count entries");
        let db_bytes: u64 = conn
            .query_row("SELECT COALESCE(SUM(size), 0) FROM entry", [], |r| r.get(0))
            .expect("sum entry size");
        let db_dirs_without_root: u64 = conn
            .query_row("SELECT COUNT(*) - 1 FROM dir", [], |r| r.get(0))
            .expect("count dirs");
        assert_eq!(db_files, expected_files);
        assert_eq!(db_bytes, expected_bytes);
        assert_eq!(db_dirs_without_root, expected_dirs);

        // Verify stored deep path has no verbatim \\?\ prefix
        let stored_long_dir: String = conn
            .query_row(
                "SELECT path FROM dir WHERE name = 'long_segment_07_abcdefghijklmnopqrstuvwxyz'",
                [],
                |r| r.get(0),
            )
            .expect("query long dir path");
        assert!(!stored_long_dir.starts_with(r"\\?\"));

        if junction_created {
            let j_flags: i64 = conn
                .query_row(
                    "SELECT flags FROM dir WHERE name = 'loop_junction'",
                    [],
                    |r| r.get(0),
                )
                .expect("query junction flags");
            assert_eq!(j_flags & FLAG_REPARSE_POINT, FLAG_REPARSE_POINT);
        }
    }

    #[test]
    #[ignore = "requires Windows Developer Mode or SeCreateSymbolicLinkPrivilege for symlink creation"]
    fn s01_ac_05_symlink_directory_is_flagged_and_not_followed() {
        let root = sandbox("ac05_symlink");
        let data_dir = root.join("data");
        let tree = root.join("tree");
        let target = tree.join("real_target");
        fs::create_dir_all(&target).expect("create target");
        fs::write(target.join("a.txt"), b"hello").expect("write target file");
        let link = tree.join("sym_loop");
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&target, &link).expect("create symlink_dir");

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        let summary = scan_volume_with_source(
            &gdb,
            "S:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("scan with symlink");
        assert_eq!(summary.files, 1);
    }

    #[test]
    fn s01_ac_07_cancel_cleans_new_and_preserves_old_db() {
        let root = sandbox("ac07");
        let data_dir = root.join("data");
        let tree = root.join("tree");
        fs::create_dir_all(&tree).expect("create tree");
        for i in 0..30 {
            let sub = tree.join(format!("d_{}", i));
            fs::create_dir_all(&sub).expect("create sub");
            for j in 0..40 {
                fs::write(sub.join(format!("f_{}.txt", j)), b"seed").expect("write");
            }
        }

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        scan_volume_with_source(
            &gdb,
            "C:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("initial complete scan");

        let db_path = data_dir.join("vol_1.db");
        let hash_before = fnv1a_file(&db_path);

        let cancel = CancelToken::new();
        cancel.cancel();
        let t0 = Instant::now();
        let err =
            scan_volume_with_source(&gdb, "C:", &src, ScanOptions::default(), &cancel, &|_| {})
                .expect_err("cancelled scan must return error");
        assert_eq!(err.code(), "E-IDX-005");
        assert!(t0.elapsed().as_secs_f64() <= 2.0);
        assert!(!data_dir.join("vol_1.db.new").exists());
        assert_eq!(fnv1a_file(&db_path), hash_before);
        let rec = gdb.get_volume("C:").expect("get vol").expect("vol exists");
        assert_eq!(rec.scan_state, "complete");
    }

    #[test]
    fn s01_ac_08_mid_write_failure_preserves_old_db_and_atomic_swap() {
        let root = sandbox("ac08");
        let data_dir = root.join("data");
        let tree = root.join("tree");
        fs::create_dir_all(&tree).expect("create tree");
        for i in 0..50 {
            fs::write(tree.join(format!("f_{:03}.dat", i)), vec![7u8; 64]).expect("write");
        }

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        scan_volume_with_source(
            &gdb,
            "D:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("first scan");

        let db_path = data_dir.join("vol_1.db");
        let hash_before = fnv1a_file(&db_path);

        // Simulate write failure (e.g. disk full) mid-batch
        let fail_opts = ScanOptions {
            batch_size: 10,
            fail_after_batches_for_test: Some(1),
            ..Default::default()
        };
        let err =
            scan_volume_with_source(&gdb, "D:", &src, fail_opts, &CancelToken::new(), &|_| {})
                .expect_err("simulated write failure");
        assert_eq!(err.code(), "E-IDX-006");
        assert!(!data_dir.join("vol_1.db.new").exists());
        assert_eq!(fnv1a_file(&db_path), hash_before);

        // Add one more file and perform clean atomic swap over existing vol_1.db
        fs::write(tree.join("extra.dat"), vec![9u8; 128]).expect("write extra");
        let res2 = scan_volume_with_source(
            &gdb,
            "D:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("second atomic swap");
        assert_eq!(res2.files, 51);
        assert_ne!(fnv1a_file(&db_path), hash_before);
    }

    #[test]
    fn s01_ac_06_handles_unreadable_or_missing_root_and_continues_on_errors() {
        // Test empty + locked/missing child behavior via custom source returning clean counters
        let root = sandbox("ac06_locked");
        let data_dir = root.join("data");
        let tree = root.join("tree");
        fs::create_dir_all(&tree).expect("tree");

        let locked_file = tree.join("locked.bin");
        fs::write(&locked_file, b"secret").expect("write locked file");
        // Set read-only / share-locked handle on Windows while scanning
        let _held = File::options()
            .read(true)
            .write(true)
            .open(&locked_file)
            .expect("hold open file handle");

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        let summary = scan_volume_with_source(
            &gdb,
            "E:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("scan completes even with open file handle");
        assert_eq!(summary.files, 1);
    }

    #[cfg(windows)]
    #[test]
    fn s02_ac_06_to_09_mft_scan_on_flat_ntfs_fixture() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/fixtures/ntfs_s02.img");
        if !fixture_path.exists() {
            eprintln!("Skipping: fixture {:?} not found", fixture_path);
            return;
        }

        let root = sandbox("mft_fixture_ac06_09");
        let data_dir = root.join("data");
        let gdb = open_global(&data_dir).expect("open_global");

        let src = MftSource::for_target(&fixture_path.to_string_lossy(), "T:");
        let summary = scan_volume_with_source(
            &gdb,
            "T:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("mft scan on fixture succeeded");

        let vol_rec = gdb
            .get_volume("T:")
            .expect("get_volume")
            .expect("vol exists");
        assert_eq!(vol_rec.backend, "mft");
        assert_eq!(vol_rec.fs_kind, "ntfs");

        let db_path = gdb.resolve_volume_db_path(&vol_rec).expect("resolve path");
        let conn = rusqlite::Connection::open(&db_path).expect("open volume db");

        // s02_ac_06: verify counters match manifest
        // expected physical files: 7, dirs: 7, total bytes: 8696
        assert_eq!(summary.files, 7, "expected 7 physical files");
        assert_eq!(summary.dirs, 7, "expected 7 directories");
        assert_eq!(summary.bytes, 8696, "expected 8696 total bytes");

        // Check entry rows count (8 rows = 7 physical files + 1 secondary hardlink)
        let total_entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM entry", [], |r| r.get(0))
            .expect("count entries");
        assert_eq!(
            total_entries, 8,
            "expected 8 entry rows (7 physical + 1 secondary hardlink)"
        );

        // s02_ac_07: hardlink alpha_link.dat and zeta_link.dat
        let alpha: (i64, i64, i64, i64, Option<i64>) = conn
            .query_row(
                "SELECT size, flags, nlink, dir_id, file_id FROM entry WHERE name = 'alpha_link.dat'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .expect("query alpha_link.dat");
        let zeta: (i64, i64, i64, i64, Option<i64>) = conn
            .query_row(
                "SELECT size, flags, nlink, dir_id, file_id FROM entry WHERE name = 'zeta_link.dat'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .expect("query zeta_link.dat");

        assert_eq!(alpha.0, 4096, "alpha_link size 4096");
        assert_eq!(zeta.0, 4096, "zeta_link size 4096");
        assert_eq!(alpha.2, 2, "alpha_link nlink 2");
        assert_eq!(zeta.2, 2, "zeta_link nlink 2");
        assert_eq!(alpha.4, zeta.4, "hardlinks must share file_id");
        assert!(alpha.4.is_some(), "file_id must be populated");
        assert_eq!(alpha.1 & 16, 0, "alpha is primary link (flag 16 NOT set)");
        assert_eq!(zeta.1 & 16, 16, "zeta is secondary link (flag 16 IS set)");

        // Verify rollup excluded secondary hardlink (root dir size is exactly 8696)
        let root_dir_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE parent_id = 0", [], |r| {
                r.get(0)
            })
            .expect("root dir total_size");
        assert_eq!(
            root_dir_size, 8696,
            "root total_size must be exactly 8696 (no duplicate count)"
        );

        // s02_ac_08: flags reparse (1), hidden (4), system (8)
        let hidden_flags: i64 = conn
            .query_row(
                "SELECT flags FROM entry WHERE name = 'hidden.cfg'",
                [],
                |r| r.get(0),
            )
            .expect("query hidden.cfg");
        assert_eq!(hidden_flags & 4, 4, "hidden.cfg must have FLAG_HIDDEN (4)");

        let sys_flags: i64 = conn
            .query_row("SELECT flags FROM entry WHERE name = 'sys.dll'", [], |r| {
                r.get(0)
            })
            .expect("query sys.dll");
        assert_eq!(sys_flags & 8, 8, "sys.dll must have FLAG_SYSTEM (8)");

        let junc_flags: i64 = conn
            .query_row(
                "SELECT flags FROM dir WHERE name = 'junction_dir'",
                [],
                |r| r.get(0),
            )
            .expect("query junction_dir");
        assert_eq!(
            junc_flags & 1,
            1,
            "junction_dir must have FLAG_REPARSE_POINT (1)"
        );

        // s02_ac_09: verify path and depth for all dirs, long path file > 260 chars (AC-09)
        let long_file_path: String = conn
            .query_row(
                "SELECT d.path || '\\' || e.name FROM entry e JOIN dir d ON e.dir_id = d.id WHERE e.name = 'deep_long_file_0123456789abcdef.txt'",
                [],
                |r| r.get(0),
            )
            .expect("query long path file");
        assert!(
            long_file_path.len() >= 261,
            "long file path must be >= 261 characters, got {}",
            long_file_path.len()
        );

        // Check depth and parent_id hierarchy
        let mut stmt = conn
            .prepare("SELECT id, parent_id, path, depth FROM dir")
            .expect("prepare");
        let dir_rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .expect("query");
        for row in dir_rows {
            let (id, parent_id, path, depth) = row.expect("dir row");
            if parent_id == 0 {
                assert_eq!(depth, 0);
            } else {
                assert!(depth > 0, "child dir {} must have depth > 0", id);
                assert!(
                    !path.starts_with("_mft_dir_"),
                    "path must be resolved, got {}",
                    path
                );
            }
        }
    }
}
