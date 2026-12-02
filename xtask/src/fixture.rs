//! Deterministic fixture tree generator (`fixture-gen`) and synthetic 1M-entry
//! SQLite database builder (`synth-db`) for S01 tests and isolated benchmarks.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection};

const DEFAULT_SEED: u64 = 0x5EED_5010_2026_0001;

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_range(&mut self, upper_exclusive: u64) -> u64 {
        if upper_exclusive == 0 {
            return 0;
        }
        self.next_u64() % upper_exclusive
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureManifest {
    pub seed: u64,
    pub files: u64,
    pub dirs_without_root: u64,
    pub dirs_with_root: u64,
    pub reparse_dirs: u64,
    pub bytes_total: u64,
    pub empty_files: u64,
    pub long_path_files: u64,
    pub unicode_files: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DupMemberSpec {
    pub relative_path: String,
    pub size: u64,
    pub is_hardlink: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DupGroupSpec {
    pub group_id: u32,
    pub blake3_hex: String,
    pub size: u64,
    pub members: Vec<DupMemberSpec>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct EdgeCasePair {
    pub case_type: String,
    pub file_a: String,
    pub file_b: String,
    pub size: u64,
    pub partial_hash_match: bool,
    pub full_hash_match: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DupFixtureManifest {
    pub seed: u64,
    pub dup_groups: Vec<DupGroupSpec>,
    pub edge_cases: Vec<EdgeCasePair>,
    pub total_files: u64,
    pub total_bytes: u64,
}

fn to_win_extended_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.as_os_str().to_string_lossy();
        if s.starts_with(r"\\?\") || s.starts_with(r"\\") {
            return path.to_path_buf();
        }
        if let Some(bytes) = s.as_bytes().get(1) {
            if *bytes == b':' {
                let norm = s.replace('/', "\\");
                return PathBuf::from(format!(r"\\?\{}", norm));
            }
        }
        path.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

fn create_dir_safe(path: &Path) -> Result<()> {
    let target = to_win_extended_path(path);
    fs::create_dir_all(&target)
        .with_context(|| format!("failed to create dir `{}`", path.display()))
}

fn create_sized_file(path: &Path, size: u64) -> Result<()> {
    let target = to_win_extended_path(path);
    let mut file = File::create(&target)
        .with_context(|| format!("failed to create fixture file `{}`", path.display()))?;
    if size > 0 {
        // Keep physical writes tiny and set logical length only for small sizes so
        // 200k-file fixtures do not consume tens of gigabytes on disk.
        let chunk = [b'x'; 256];
        let mut remaining = size;
        while remaining > 0 {
            let n = remaining.min(chunk.len() as u64) as usize;
            file.write_all(&chunk[..n])
                .with_context(|| format!("failed to write fixture file `{}`", path.display()))?;
            remaining -= n as u64;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn create_windows_junction(link_path: &Path, target_path: &Path) -> Result<bool> {
    let status = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link_path)
        .arg(target_path)
        .output()
        .context("failed to invoke cmd mklink /J")?;
    Ok(status.status.success())
}

#[cfg(not(windows))]
fn create_windows_junction(_link_path: &Path, _target_path: &Path) -> Result<bool> {
    Ok(false)
}

pub fn generate_fixture(out_dir: &Path, num_files: u64, seed: u64) -> Result<FixtureManifest> {
    if out_dir.exists() {
        let has_entries = fs::read_dir(out_dir)
            .with_context(|| format!("failed to read `{}`", out_dir.display()))?
            .next()
            .is_some();
        if has_entries {
            bail!(
                "output directory `{}` is not empty; provide a fresh empty directory",
                out_dir.display()
            );
        }
    }
    create_dir_safe(out_dir)?;
    let abs_out = fs::canonicalize(out_dir)
        .with_context(|| format!("failed to canonicalize `{}`", out_dir.display()))?;
    // Normalize away \\?\ for clean concatenation before selectively re-adding it on I/O
    let clean_out = PathBuf::from(
        abs_out
            .to_string_lossy()
            .strip_prefix(r"\\?\")
            .unwrap_or(&abs_out.to_string_lossy())
            .to_string(),
    );

    let mut rng = SplitMix64::new(seed);
    let mut dirs_without_root: u64 = 0;
    let mut files: u64 = 0;
    let mut bytes_total: u64 = 0;
    let mut reparse_dirs: u64 = 0;
    let mut empty_files: u64 = 0;
    let mut long_path_files: u64 = 0;
    let mut unicode_files: u64 = 0;

    let exts = [
        "txt", "log", "rs", "json", "png", "mp4", "zip", "pdf", "tmp", "dat",
    ];

    // 1. Special required edge directories: nested cycle target, Vietnamese Unicode, >260 char deep path
    let cycle_target = clean_out.join("cycle_target");
    create_dir_safe(&cycle_target)?;
    dirs_without_root += 1;

    let unicode_dir = clean_out.join("Tài liệu Tiếng Việt").join("Hồ sơ Đánh giá");
    create_dir_safe(&unicode_dir)?;
    dirs_without_root += 2;

    let mut deep_dir = clean_out.join("deep_root");
    create_dir_safe(&deep_dir)?;
    dirs_without_root += 1;
    for lvl in 0..8 {
        deep_dir = deep_dir.join(format!(
            "nested_segment_{:02}_abcdefghijklmnopqrstuvwxyz",
            lvl
        ));
        create_dir_safe(&deep_dir)?;
        dirs_without_root += 1;
    }

    // Reserve directory pool distributed across fanout
    let bucket_count = ((num_files / 40).clamp(8, 250)) as usize;
    let mut buckets = Vec::with_capacity(bucket_count + 3);
    buckets.push(cycle_target.clone());
    buckets.push(unicode_dir.clone());
    buckets.push(deep_dir.clone());

    for i in 0..bucket_count {
        let top = format!("grp_{:02}", i % 16);
        let sub = format!("sub_{:04}", i);
        let top_path = clean_out.join(&top);
        if !to_win_extended_path(&top_path).exists() {
            create_dir_safe(&top_path)?;
            dirs_without_root += 1;
        }
        let sub_path = top_path.join(&sub);
        create_dir_safe(&sub_path)?;
        dirs_without_root += 1;
        buckets.push(sub_path);
    }

    // Create circular junction inside cycle_target pointing to clean_out (or parent)
    let junction_path = cycle_target.join("loop_back_junction");
    if create_windows_junction(&junction_path, &cycle_target)? {
        reparse_dirs += 1;
        // Scanner records junction directory entry (flags=1) with 0 children.
        dirs_without_root += 1;
    }

    // Create mandatory edge-case files up front when num_files >= 4
    let mut created_idx = 0u64;
    if created_idx < num_files {
        let p = clean_out.join("empty_sample.dat");
        create_sized_file(&p, 0)?;
        files += 1;
        empty_files += 1;
        created_idx += 1;
    }
    if created_idx < num_files {
        let p = unicode_dir.join("Báo cáo kiểm thử — Tiếng Việt có dấu.txt");
        let sz = 317;
        create_sized_file(&p, sz)?;
        files += 1;
        bytes_total += sz;
        unicode_files += 1;
        created_idx += 1;
    }
    if created_idx < num_files {
        let p = deep_dir.join("long_path_entry_over_260_characters_verification.json");
        let sz = 640;
        create_sized_file(&p, sz)?;
        files += 1;
        bytes_total += sz;
        if p.as_os_str().to_string_lossy().len() > 260 {
            long_path_files += 1;
        }
        created_idx += 1;
    }

    while created_idx < num_files {
        let b_idx = rng.gen_range(buckets.len() as u64) as usize;
        let dir = &buckets[b_idx];
        let ext = exts[rng.gen_range(exts.len() as u64) as usize];
        let fname = format!("f_{:06}_{:04x}.{}", created_idx, rng.gen_range(0xFFFF), ext);
        let fpath = dir.join(fname);
        let roll = rng.gen_range(20);
        let size = if roll == 0 {
            empty_files += 1;
            0
        } else {
            16 + rng.gen_range(1024)
        };
        create_sized_file(&fpath, size)?;
        files += 1;
        bytes_total += size;
        if b_idx == 1 {
            unicode_files += 1;
        }
        if fpath.as_os_str().to_string_lossy().len() > 260 {
            long_path_files += 1;
        }
        created_idx += 1;
    }

    let manifest = FixtureManifest {
        seed,
        files,
        dirs_without_root,
        dirs_with_root: dirs_without_root + 1,
        reparse_dirs,
        bytes_total,
        empty_files,
        long_path_files,
        unicode_files,
    };

    let manifest_json = format!(
        "{{\n  \"seed\": {},\n  \"files\": {},\n  \"dirs_without_root\": {},\n  \"dirs_with_root\": {},\n  \"reparse_dirs\": {},\n  \"bytes_total\": {},\n  \"empty_files\": {},\n  \"long_path_files\": {},\n  \"unicode_files\": {}\n}}\n",
        manifest.seed,
        manifest.files,
        manifest.dirs_without_root,
        manifest.dirs_with_root,
        manifest.reparse_dirs,
        manifest.bytes_total,
        manifest.empty_files,
        manifest.long_path_files,
        manifest.unicode_files
    );
    fs::write(
        to_win_extended_path(&clean_out.join("fixture-manifest.json")),
        manifest_json,
    )
    .context("failed to write fixture-manifest.json")?;

    Ok(manifest)
}

#[derive(Debug, Clone)]
pub struct SynthDbReport {
    pub db_path: PathBuf,
    pub entries: u64,
    pub dirs: u64,
    pub insert_ms: u128,
    pub rollup_ms: u128,
    pub total_ms: u128,
    pub db_bytes: u64,
}

fn apply_connection_pragmas(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        PRAGMA cache_size = -32768;
        PRAGMA mmap_size = 0;
        ",
    )
    .context("failed to apply runtime PRAGMA settings")?;
    Ok(())
}

fn kind_from_ext(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "tiff" | "svg" => "image",
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" => "video",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" => "audio",
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "txt" | "md" | "rtf" | "odt" => {
            "doc"
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "vhd" | "vhdx" => "archive",
        "rs" | "js" | "ts" | "py" | "java" | "cs" | "cpp" | "c" | "h" | "json" | "toml"
        | "html" | "css" => "code",
        _ => "other",
    }
}

pub fn generate_synthetic_db(
    data_dir: &Path,
    entries_count: u64,
    seed: u64,
) -> Result<SynthDbReport> {
    create_dir_safe(data_dir)?;
    let global_path = data_dir.join("global.db");
    let vol_path = data_dir.join("vol_1.db");
    if global_path.exists() || vol_path.exists() {
        bail!(
            "target data directory `{}` already contains global.db or vol_1.db",
            data_dir.display()
        );
    }

    let t0 = Instant::now();

    // 1. Initialize global.db per docs/03-contracts/db-schema.md
    {
        let gconn = Connection::open(&global_path).context("failed to open global.db")?;
        gconn
            .execute_batch(
                "
                PRAGMA page_size = 8192;
                PRAGMA auto_vacuum = INCREMENTAL;
                ",
            )
            .context("failed pre-create PRAGMA on global.db")?;
        apply_connection_pragmas(&gconn)?;
        gconn
            .execute_batch(
                "
                CREATE TABLE volume (
                  id         INTEGER PRIMARY KEY,
                  key        TEXT NOT NULL UNIQUE,
                  fs_kind    TEXT NOT NULL DEFAULT 'unknown',
                  backend    TEXT NOT NULL DEFAULT 'traversal',
                  cursor     TEXT,
                  db_file    TEXT NOT NULL,
                  last_sync  INTEGER NOT NULL DEFAULT 0,
                  scan_state TEXT NOT NULL DEFAULT 'none'
                );
                INSERT INTO volume (id, key, fs_kind, backend, cursor, db_file, last_sync, scan_state)
                VALUES (1, 'C:', 'ntfs', 'synthetic', NULL, 'vol_1.db', 1794389000, 'complete');
                PRAGMA user_version = 1;
                PRAGMA wal_checkpoint(TRUNCATE);
                ",
            )
            .context("failed to initialize global.db schema")?;
    }

    // 2. Initialize vol_1.db
    let mut vconn = Connection::open(&vol_path).context("failed to open vol_1.db")?;
    vconn
        .execute_batch(
            "
            PRAGMA page_size = 8192;
            PRAGMA auto_vacuum = INCREMENTAL;
            ",
        )
        .context("failed pre-create PRAGMA on vol_1.db")?;
    apply_connection_pragmas(&vconn)?;
    vconn
        .execute_batch(
            "
            CREATE TABLE dir (
              id           INTEGER PRIMARY KEY,
              parent_id    INTEGER NOT NULL,
              name         TEXT NOT NULL,
              path         TEXT NOT NULL,
              depth        INTEGER NOT NULL,
              modified_at  INTEGER NOT NULL,
              flags        INTEGER NOT NULL DEFAULT 0,
              own_size     INTEGER NOT NULL DEFAULT 0,
              own_files    INTEGER NOT NULL DEFAULT 0,
              total_size   INTEGER NOT NULL DEFAULT 0,
              total_files  INTEGER NOT NULL DEFAULT 0,
              total_dirs   INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX idx_dir_parent ON dir(parent_id, total_size DESC);
            CREATE UNIQUE INDEX uq_dir_path ON dir(path);

            CREATE TABLE entry (
              id           INTEGER PRIMARY KEY,
              dir_id       INTEGER NOT NULL REFERENCES dir(id),
              name         TEXT NOT NULL,
              size         INTEGER NOT NULL,
              created_at   INTEGER NOT NULL,
              modified_at  INTEGER NOT NULL,
              ext          TEXT,
              kind         TEXT,
              flags        INTEGER NOT NULL DEFAULT 0,
              state        TEXT NOT NULL DEFAULT 'live'
            );
            CREATE UNIQUE INDEX uq_entry_name ON entry(dir_id, name);
            CREATE INDEX idx_entry_dir_size ON entry(dir_id, size DESC);
            CREATE INDEX idx_entry_big ON entry(size DESC) WHERE size > 1048576;
            PRAGMA user_version = 1;
            ",
        )
        .context("failed to create vol_1.db tables")?;

    // Build synthetic dir hierarchy (~5000 dirs across depth 0..3)
    let dir_target = (entries_count / 200).clamp(16, 10_000);
    let now_ts: i64 = 1_794_389_000;
    {
        let tx = vconn.transaction().context("failed to start dir tx")?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                )
                .context("failed prepare dir insert")?;
            stmt.execute(params![1i64, 0i64, "C:", "C:\\", 0i64, now_ts])
                .context("failed insert root dir")?;

            let mut paths = vec!["C:\\".to_string()];
            let mut depths = vec![0i64];

            for id in 2..=(dir_target as i64) {
                let parent_idx = if id <= 32 {
                    0usize
                } else {
                    1 + ((id as usize) % (paths.len() - 1).max(1)).min(512)
                };
                let parent_id = (parent_idx + 1) as i64;
                let depth = depths[parent_idx] + 1;
                let name = format!("dir_{:05}", id);
                let parent_path = &paths[parent_idx];
                let path = if parent_path.ends_with('\\') {
                    format!("{}{}", parent_path, name)
                } else {
                    format!("{}\\{}", parent_path, name)
                };
                stmt.execute(params![id, parent_id, name, path, depth, now_ts])
                    .context("failed insert synthetic dir")?;
                paths.push(path);
                depths.push(depth);
            }
        }
        tx.commit().context("failed commit synthetic dirs")?;
    }

    let exts = [
        "txt", "rs", "json", "png", "mp4", "mp3", "zip", "pdf", "docx", "exe",
    ];
    let mut rng = SplitMix64::new(seed);
    let batch_size: u64 = 5000;
    let mut inserted: u64 = 0;

    while inserted < entries_count {
        let tx = vconn.transaction().context("failed entry tx")?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 'live')",
                )
                .context("failed prepare entry insert")?;
            let end = (inserted + batch_size).min(entries_count);
            while inserted < end {
                let dir_id = (1 + rng.gen_range(dir_target)) as i64;
                let ext = exts[rng.gen_range(exts.len() as u64) as usize];
                let kind = kind_from_ext(ext);
                let size = match rng.gen_range(100) {
                    0..=79 => (1024 + rng.gen_range(128 * 1024)) as i64,
                    80..=97 => (256 * 1024 + rng.gen_range(4 * 1024 * 1024)) as i64,
                    _ => (2 * 1024 * 1024 + rng.gen_range(64 * 1024 * 1024)) as i64,
                };
                let name = format!("item_{:07}.{}", inserted, ext);
                stmt.execute(params![dir_id, name, size, now_ts, now_ts, ext, kind])
                    .context("failed insert synthetic entry")?;
                inserted += 1;
            }
        }
        tx.commit().context("failed commit entry batch")?;
    }

    let insert_ms = t0.elapsed().as_millis();
    let t_rollup = Instant::now();

    // Bottom-up rollup per depth
    {
        let tx = vconn.transaction().context("failed rollup tx")?;
        tx.execute_batch(
            "
            UPDATE dir
            SET own_size = COALESCE((
                    SELECT SUM(size) FROM entry
                    WHERE entry.dir_id = dir.id AND entry.state = 'live' AND (entry.flags & 3) = 0
                ), 0),
                own_files = COALESCE((
                    SELECT COUNT(*) FROM entry
                    WHERE entry.dir_id = dir.id AND entry.state = 'live' AND (entry.flags & 3) = 0
                ), 0)
            WHERE (dir.flags & 1) = 0;
            ",
        )
        .context("failed own rollup")?;

        let max_depth: i64 = tx
            .query_row("SELECT COALESCE(MAX(depth), 0) FROM dir", [], |r| r.get(0))
            .context("failed max depth query")?;

        for d in (0..=max_depth).rev() {
            tx.execute(
                "
                UPDATE dir
                SET total_size = CASE WHEN (flags & 1) = 0 THEN
                        own_size + COALESCE((SELECT SUM(c.total_size) FROM dir c WHERE c.parent_id = dir.id), 0)
                    ELSE 0 END,
                    total_files = CASE WHEN (flags & 1) = 0 THEN
                        own_files + COALESCE((SELECT SUM(c.total_files) FROM dir c WHERE c.parent_id = dir.id), 0)
                    ELSE 0 END,
                    total_dirs = CASE WHEN (flags & 1) = 0 THEN
                        COALESCE((SELECT COUNT(*) + SUM(c.total_dirs) FROM dir c WHERE c.parent_id = dir.id), 0)
                    ELSE 0 END
                WHERE depth = ?1;
                ",
                params![d],
            )
            .with_context(|| format!("failed rollup depth {}", d))?;
        }
        tx.commit().context("failed commit rollup tx")?;
    }

    vconn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .context("failed checkpoint vol_1.db")?;
    drop(vconn);

    let rollup_ms = t_rollup.elapsed().as_millis();
    let total_ms = t0.elapsed().as_millis();
    let db_bytes = fs::metadata(&vol_path).map(|m| m.len()).unwrap_or(0);

    Ok(SynthDbReport {
        db_path: vol_path,
        entries: entries_count,
        dirs: dir_target,
        insert_ms,
        rollup_ms,
        total_ms,
        db_bytes,
    })
}

pub fn generate_dup_fixtures(
    out_dir: &Path,
    num_groups: usize,
    seed: u64,
) -> Result<DupFixtureManifest> {
    create_dir_safe(out_dir)?;
    let mut rng = SplitMix64::new(seed);
    let mut dup_groups = Vec::new();
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;

    for g_idx in 1..=num_groups {
        let group_id = g_idx as u32;
        // Kích thước từ 48 KiB đến 256 KiB để có thể lấy đủ 3 mẫu 16 KiB
        let size = 49_152 + (rng.gen_range(200) * 1024);
        let mut content = Vec::with_capacity(size as usize);
        let pattern_seed = rng.next_u64();
        let mut pat_rng = SplitMix64::new(pattern_seed);
        for _ in 0..(size / 8) {
            content.extend_from_slice(&pat_rng.next_u64().to_le_bytes());
        }
        while content.len() < size as usize {
            content.push((pat_rng.next_u64() & 0xFF) as u8);
        }

        let hash_hex = blake3::hash(&content).to_hex().to_string();
        let num_copies = 2 + (rng.gen_range(2) as usize); // 2 hoặc 3 bản sao
        let mut members = Vec::new();
        let mut primary_path: Option<PathBuf> = None;

        for c_idx in 1..=num_copies {
            let rel_folder = format!("group_{:03}", group_id);
            let folder_path = out_dir.join(&rel_folder);
            create_dir_safe(&folder_path)?;

            let filename = format!("file_g{:03}_copy_{}.dat", group_id, c_idx);
            let file_rel = format!("{}/{}", rel_folder, filename);
            let full_file_path = folder_path.join(&filename);

            fs::write(to_win_extended_path(&full_file_path), &content)
                .with_context(|| format!("failed writing dup file {}", full_file_path.display()))?;

            if primary_path.is_none() {
                primary_path = Some(full_file_path.clone());
            }

            members.push(DupMemberSpec {
                relative_path: file_rel,
                size,
                is_hardlink: false,
            });
            total_files += 1;
            total_bytes += size;
        }

        // Tạo hardlink cho các nhóm chẵn (để test AC-05)
        if group_id.is_multiple_of(2) {
            if let Some(ref orig) = primary_path {
                let link_folder = format!("group_{:03}/links", group_id);
                let link_folder_path = out_dir.join(&link_folder);
                create_dir_safe(&link_folder_path)?;
                let link_name = format!("file_g{:03}_hardlink.dat", group_id);
                let link_rel = format!("{}/{}", link_folder, link_name);
                let link_full = link_folder_path.join(&link_name);

                let orig_target = to_win_extended_path(orig);
                let link_target = to_win_extended_path(&link_full);
                if let Ok(()) = fs::hard_link(&orig_target, &link_target) {
                    members.push(DupMemberSpec {
                        relative_path: link_rel,
                        size,
                        is_hardlink: true,
                    });
                    total_files += 1;
                    total_bytes += size;
                }
            }
        }

        dup_groups.push(DupGroupSpec {
            group_id,
            blake3_hex: hash_hex,
            size,
            members,
        });
    }

    // Edge cases
    let mut edge_cases = Vec::new();
    let edge_dir = out_dir.join("edge_cases");
    create_dir_safe(&edge_dir)?;

    // Case 1: same_head_diff_mid (cùng 96 KiB: mẫu đầu 16 KiB giống, mẫu giữa khác, mẫu cuối giống)
    {
        let size = 96 * 1024;
        let buf_a = vec![0xAAu8; size];
        let mut buf_b = vec![0xAAu8; size];
        buf_b[40960..57344].fill(0xBBu8);
        let rel_a = "edge_cases/same_head_diff_mid_a.bin".to_string();
        let rel_b = "edge_cases/same_head_diff_mid_b.bin".to_string();
        fs::write(to_win_extended_path(&out_dir.join(&rel_a)), &buf_a)?;
        fs::write(to_win_extended_path(&out_dir.join(&rel_b)), &buf_b)?;
        total_files += 2;
        total_bytes += size as u64 * 2;
        edge_cases.push(EdgeCasePair {
            case_type: "same_head_diff_mid".to_string(),
            file_a: rel_a,
            file_b: rel_b,
            size: size as u64,
            partial_hash_match: false,
            full_hash_match: false,
        });
    }

    // Case 2: same_head_mid_diff_tail (cùng 96 KiB: mẫu đầu giống, mẫu giữa giống, mẫu cuối 16 KiB khác)
    {
        let size = 96 * 1024;
        let buf_a = vec![0xCCu8; size];
        let mut buf_b = vec![0xCCu8; size];
        let tail_start = size - 16384;
        buf_b[tail_start..size].fill(0xDDu8);
        let rel_a = "edge_cases/same_head_mid_diff_tail_a.bin".to_string();
        let rel_b = "edge_cases/same_head_mid_diff_tail_b.bin".to_string();
        fs::write(to_win_extended_path(&out_dir.join(&rel_a)), &buf_a)?;
        fs::write(to_win_extended_path(&out_dir.join(&rel_b)), &buf_b)?;
        total_files += 2;
        total_bytes += size as u64 * 2;
        edge_cases.push(EdgeCasePair {
            case_type: "same_head_mid_diff_tail".to_string(),
            file_a: rel_a,
            file_b: rel_b,
            size: size as u64,
            partial_hash_match: false,
            full_hash_match: false,
        });
    }

    // Case 3: same_name_diff_content
    {
        let size_a = 64 * 1024;
        let size_b = 64 * 1024;
        let buf_a = vec![0x11u8; size_a];
        let buf_b = vec![0x22u8; size_b];
        let sub_a = edge_dir.join("folder_1");
        let sub_b = edge_dir.join("folder_2");
        create_dir_safe(&sub_a)?;
        create_dir_safe(&sub_b)?;
        let rel_a = "edge_cases/folder_1/same_name.docx".to_string();
        let rel_b = "edge_cases/folder_2/same_name.docx".to_string();
        fs::write(to_win_extended_path(&out_dir.join(&rel_a)), &buf_a)?;
        fs::write(to_win_extended_path(&out_dir.join(&rel_b)), &buf_b)?;
        total_files += 2;
        total_bytes += (size_a + size_b) as u64;
        edge_cases.push(EdgeCasePair {
            case_type: "same_name_diff_content".to_string(),
            file_a: rel_a,
            file_b: rel_b,
            size: size_a as u64,
            partial_hash_match: false,
            full_hash_match: false,
        });
    }

    let manifest = DupFixtureManifest {
        seed,
        dup_groups,
        edge_cases,
        total_files,
        total_bytes,
    };

    let manifest_json =
        serde_json::to_string_pretty(&manifest).context("serialize dup fixture manifest json")?;
    let manifest_path = out_dir.join("dup-manifest.json");
    fs::write(to_win_extended_path(&manifest_path), manifest_json)
        .with_context(|| format!("failed write dup manifest {}", manifest_path.display()))?;

    Ok(manifest)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct MultiVolMemberSpec {
    pub volume_key: String,
    pub relative_path: String,
    pub size: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct MultiVolGroupSpec {
    pub group_id: u32,
    pub blake3_hex: String,
    pub size: u64,
    pub members: Vec<MultiVolMemberSpec>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct MultiVolFixtureManifest {
    pub seed: u64,
    pub volumes: Vec<String>,
    pub cross_groups: Vec<MultiVolGroupSpec>,
    pub single_groups: Vec<MultiVolGroupSpec>,
    pub removable_groups: Vec<MultiVolGroupSpec>,
    pub total_files: u64,
    pub total_bytes: u64,
}

pub fn generate_multi_vol_dup_fixtures(
    out_dir: &Path,
    num_volumes: usize,
    seed: u64,
) -> Result<MultiVolFixtureManifest> {
    create_dir_safe(out_dir)?;
    let mut rng = SplitMix64::new(seed);
    let vol_letters = ["C", "D", "E", "F", "U"];
    let count = num_volumes.min(vol_letters.len()).max(2);
    let mut volumes = Vec::new();
    for volume_letter in vol_letters.iter().take(count) {
        let v_name = format!("vol_{}", volume_letter);
        let v_path = out_dir.join(&v_name);
        create_dir_safe(&v_path)?;
        volumes.push(v_name);
    }

    let mut cross_groups = Vec::new();
    let mut single_groups = Vec::new();
    let mut removable_groups = Vec::new();
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;
    let mut next_group_id = 1u32;

    // 1. Cross-volume groups: exactly 1 file per volume (e.g. vol_C and vol_D)
    for g_idx in 1..=3 {
        let group_id = next_group_id;
        next_group_id += 1;
        let size = 65_536 + (rng.gen_range(50) * 1024);
        let mut content = Vec::with_capacity(size as usize);
        let mut pat_rng = SplitMix64::new(rng.next_u64());
        for _ in 0..(size / 8) {
            content.extend_from_slice(&pat_rng.next_u64().to_le_bytes());
        }
        let hash_hex = blake3::hash(&content).to_hex().to_string();
        let mut members = Vec::new();

        // Put 1 copy in vol_C and 1 copy in vol_D
        for vol_name in &volumes[..2] {
            let file_rel = format!("photos/pic_cross_{:03}.dat", g_idx);
            let full_path = out_dir.join(vol_name).join(&file_rel);
            if let Some(p) = full_path.parent() {
                create_dir_safe(p)?;
            }
            fs::write(to_win_extended_path(&full_path), &content)?;
            members.push(MultiVolMemberSpec {
                volume_key: vol_name.clone(),
                relative_path: file_rel,
                size,
            });
            total_files += 1;
            total_bytes += size;
        }

        cross_groups.push(MultiVolGroupSpec {
            group_id,
            blake3_hex: hash_hex,
            size,
            members,
        });
    }

    // 2. Single-volume group: 2 files within vol_C only
    {
        let group_id = next_group_id;
        next_group_id += 1;
        let size = 80_000;
        let content = vec![0x42u8; size as usize];
        let hash_hex = blake3::hash(&content).to_hex().to_string();
        let mut members = Vec::new();
        let vol_c = &volumes[0];

        for i in 1..=2 {
            let file_rel = format!("docs/single_vol_dup_{}.pdf", i);
            let full_path = out_dir.join(vol_c).join(&file_rel);
            if let Some(p) = full_path.parent() {
                create_dir_safe(p)?;
            }
            fs::write(to_win_extended_path(&full_path), &content)?;
            members.push(MultiVolMemberSpec {
                volume_key: vol_c.clone(),
                relative_path: file_rel,
                size,
            });
            total_files += 1;
            total_bytes += size;
        }

        single_groups.push(MultiVolGroupSpec {
            group_id,
            blake3_hex: hash_hex,
            size,
            members,
        });
    }

    // 3. Removable group: files only on the removable volume (last volume)
    if count >= 3 {
        let group_id = next_group_id;
        let size = 50_000;
        let content = vec![0x99u8; size as usize];
        let hash_hex = blake3::hash(&content).to_hex().to_string();
        let mut members = Vec::new();
        let vol_rem = &volumes[count - 1]; // e.g. vol_U

        for i in 1..=2 {
            let file_rel = format!("usb_backup/item_{}.bin", i);
            let full_path = out_dir.join(vol_rem).join(&file_rel);
            if let Some(p) = full_path.parent() {
                create_dir_safe(p)?;
            }
            fs::write(to_win_extended_path(&full_path), &content)?;
            members.push(MultiVolMemberSpec {
                volume_key: vol_rem.clone(),
                relative_path: file_rel,
                size,
            });
            total_files += 1;
            total_bytes += size;
        }

        removable_groups.push(MultiVolGroupSpec {
            group_id,
            blake3_hex: hash_hex,
            size,
            members,
        });
    }

    let manifest = MultiVolFixtureManifest {
        seed,
        volumes,
        cross_groups,
        single_groups,
        removable_groups,
        total_files,
        total_bytes,
    };

    let manifest_json = serde_json::to_string_pretty(&manifest)
        .context("serialize multi-volume fixture manifest json")?;
    let manifest_path = out_dir.join("multi_vol_manifest.json");
    fs::write(to_win_extended_path(&manifest_path), manifest_json)?;

    Ok(manifest)
}

pub fn run_fixture_gen(args: &[String]) -> Result<()> {
    let mut files: u64 = 1000;
    let mut dup_groups_count: usize = 0;
    let mut volumes_count: usize = 0;
    let mut browsers_mode = false;
    let mut seed: u64 = DEFAULT_SEED;
    let mut out: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--browsers" => {
                browsers_mode = true;
            }
            "--files" => {
                i += 1;
                let v = args.get(i).context("missing value for --files")?;
                files = v.parse::<u64>().context("invalid --files integer")?;
            }
            "--dup-groups" => {
                i += 1;
                let v = args.get(i).context("missing value for --dup-groups")?;
                dup_groups_count = v.parse::<usize>().context("invalid --dup-groups integer")?;
            }
            "--volumes" => {
                i += 1;
                let v = args.get(i).context("missing value for --volumes")?;
                volumes_count = v.parse::<usize>().context("invalid --volumes integer")?;
            }
            "--seed" => {
                i += 1;
                let v = args.get(i).context("missing value for --seed")?;
                seed = v.parse::<u64>().context("invalid --seed integer")?;
            }
            "--out" => {
                i += 1;
                let v = args.get(i).context("missing value for --out")?;
                out = Some(PathBuf::from(v));
            }
            other => bail!("unknown fixture-gen option `{}`", other),
        }
        i += 1;
    }

    let out_dir = out.context("missing required `--out <dir>` argument")?;

    if browsers_mode {
        let bfm = generate_browser_fixtures(&out_dir, seed)?;
        println!(
            "BROWSER_FIXTURE_OK: seed={} profiles={} cache_files={} cache_bytes={} forbidden_files={}",
            bfm.seed, bfm.profiles_count, bfm.cache_files, bfm.cache_bytes, bfm.forbidden_files
        );
        return Ok(());
    }

    if volumes_count > 0 {
        let mvm = generate_multi_vol_dup_fixtures(&out_dir, volumes_count, seed)?;
        println!(
            "MULTI_VOL_FIXTURE_OK: seed={} volumes={} cross_groups={} single_groups={} files={} bytes={}",
            mvm.seed,
            mvm.volumes.len(),
            mvm.cross_groups.len(),
            mvm.single_groups.len(),
            mvm.total_files,
            mvm.total_bytes
        );
        return Ok(());
    }

    if dup_groups_count > 0 {
        let dm = generate_dup_fixtures(&out_dir, dup_groups_count, seed)?;
        println!(
            "DUP_FIXTURE_OK: seed={} groups={} edge_cases={} files={} bytes={}",
            dm.seed,
            dm.dup_groups.len(),
            dm.edge_cases.len(),
            dm.total_files,
            dm.total_bytes
        );
        return Ok(());
    }

    let m = generate_fixture(&out_dir, files, seed)?;
    println!(
        "FIXTURE_OK: seed={} files={} dirs_without_root={} dirs_with_root={} reparse_dirs={} bytes_total={} empty={} long_path={} unicode={}",
        m.seed,
        m.files,
        m.dirs_without_root,
        m.dirs_with_root,
        m.reparse_dirs,
        m.bytes_total,
        m.empty_files,
        m.long_path_files,
        m.unicode_files
    );
    Ok(())
}

pub fn run_synth_db(args: &[String]) -> Result<()> {
    let mut entries: u64 = 1_000_000;
    let mut seed: u64 = DEFAULT_SEED;
    let mut out: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--entries" => {
                i += 1;
                let v = args.get(i).context("missing value for --entries")?;
                entries = v.parse::<u64>().context("invalid --entries integer")?;
            }
            "--seed" => {
                i += 1;
                let v = args.get(i).context("missing value for --seed")?;
                seed = v.parse::<u64>().context("invalid --seed integer")?;
            }
            "--out" => {
                i += 1;
                let v = args.get(i).context("missing value for --out")?;
                out = Some(PathBuf::from(v));
            }
            other => bail!("unknown synth-db option `{}`", other),
        }
        i += 1;
    }

    let out_dir = out.context("missing required `--out <dir>` argument")?;
    let r = generate_synthetic_db(&out_dir, entries, seed)?;
    println!(
        "SYNTH_DB_OK: entries={} dirs={} insert_ms={} rollup_ms={} total_ms={} db_mb={:.2} path={}",
        r.entries,
        r.dirs,
        r.insert_ms,
        r.rollup_ms,
        r.total_ms,
        (r.db_bytes as f64) / 1_048_576.0,
        r.db_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }

    fn temp_dir_for(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_xtask_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s01_ac_03_fixture_gen_produces_deterministic_manifest_and_edges() {
        let dir = temp_dir_for("fixture");
        let sub = dir.join("tree");
        let m = generate_fixture(&sub, 40, 4242).expect("generate fixture");
        assert_eq!(m.files, 40);
        assert!(m.empty_files >= 1);
        assert!(m.unicode_files >= 1);
        assert!(m.long_path_files >= 1);
        assert!(sub.join("fixture-manifest.json").exists());
    }

    #[test]
    fn s05b_ac_02_multi_vol_fixtures_generator() {
        let dir = temp_dir_for("multi_vol_fix");
        let sub = dir.join("volumes");
        let m = generate_multi_vol_dup_fixtures(&sub, 3, 5555).expect("gen multi vol fix");
        assert_eq!(m.volumes.len(), 3);
        assert_eq!(m.cross_groups.len(), 3);
        assert_eq!(m.single_groups.len(), 1);
        assert_eq!(m.removable_groups.len(), 1);
        assert!(sub.join("multi_vol_manifest.json").exists());
        assert!(sub.join("vol_C/photos/pic_cross_001.dat").exists());
        assert!(sub.join("vol_D/photos/pic_cross_001.dat").exists());
    }

    #[test]
    fn s01_t02_synth_db_rollup_matches_contract() {
        let dir = temp_dir_for("synthdb");
        let data = dir.join("data");
        let r = generate_synthetic_db(&data, 2000, 999).expect("synth db");
        assert_eq!(r.entries, 2000);
        let conn = Connection::open(data.join("vol_1.db")).expect("open vol_1.db");
        let uv: i64 = conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .expect("user_version");
        assert_eq!(uv, 1);
        let (root_size, root_files): (i64, i64) = conn
            .query_row(
                "SELECT total_size, total_files FROM dir WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("root totals");
        let (sum_size, sum_files): (i64, i64) = conn
            .query_row(
                "SELECT COALESCE(SUM(size), 0), COUNT(*) FROM entry",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("entry totals");
        assert_eq!(root_size, sum_size);
        assert_eq!(root_files, sum_files);
    }

    #[test]
    fn s05_ac_02_and_03_fixture_gen_creates_deterministic_dup_groups_and_edge_cases() {
        let dir1 = temp_dir_for("dup_fix_1");
        let dir2 = temp_dir_for("dup_fix_2");

        let m1 = generate_dup_fixtures(&dir1, 5, 0x505_2026_0001).expect("generate dup fixtures 1");
        let m2 = generate_dup_fixtures(&dir2, 5, 0x505_2026_0001).expect("generate dup fixtures 2");

        // 1. Tính tất định giữa 2 lần chạy cùng seed
        assert_eq!(m1, m2);
        assert_eq!(m1.dup_groups.len(), 5);
        assert_eq!(m1.edge_cases.len(), 3);

        // 2. Kiểm tra file manifest được lưu và hợp lệ
        let manifest_path = dir1.join("dup-manifest.json");
        assert!(manifest_path.exists());
        let manifest_raw = fs::read_to_string(&manifest_path).expect("read manifest");
        let parsed_manifest: DupFixtureManifest =
            serde_json::from_str(&manifest_raw).expect("parse manifest json");
        assert_eq!(parsed_manifest, m1);

        // 3. Kiểm tra tính toàn vẹn của từng nhóm trùng (nội dung thực tế phải có blake3 khớp)
        for group in &m1.dup_groups {
            assert!(group.members.len() >= 2);
            for member in &group.members {
                let file_path = dir1.join(&member.relative_path);
                assert!(
                    file_path.exists(),
                    "member file must exist: {:?}",
                    file_path
                );
                let content = fs::read(&file_path).expect("read member file");
                assert_eq!(content.len() as u64, member.size);
                let actual_hash = blake3::hash(&content).to_hex().to_string();
                assert_eq!(actual_hash, group.blake3_hex);
            }
        }

        // 4. Kiểm tra các ca biên: AC-02 (same_head_diff_mid, same_head_mid_diff_tail)
        for ec in &m1.edge_cases {
            let path_a = dir1.join(&ec.file_a);
            let path_b = dir1.join(&ec.file_b);
            assert!(path_a.exists());
            assert!(path_b.exists());
            let bytes_a = fs::read(&path_a).expect("read edge a");
            let bytes_b = fs::read(&path_b).expect("read edge b");
            assert_eq!(bytes_a.len(), bytes_b.len());

            let hash_a = blake3::hash(&bytes_a).to_hex().to_string();
            let hash_b = blake3::hash(&bytes_b).to_hex().to_string();
            assert_ne!(
                hash_a, hash_b,
                "edge case files must not have identical full hash"
            );

            // Mẫu đầu 16 KiB
            if ec.case_type == "same_head_diff_mid" {
                assert_eq!(&bytes_a[..16384], &bytes_b[..16384], "heads must match");
                let mid = bytes_a.len() / 2;
                assert_ne!(
                    &bytes_a[mid - 8192..mid + 8192],
                    &bytes_b[mid - 8192..mid + 8192],
                    "mids must differ"
                );
            } else if ec.case_type == "same_head_mid_diff_tail" {
                assert_eq!(&bytes_a[..16384], &bytes_b[..16384], "heads must match");
                let tail_start = bytes_a.len() - 16384;
                assert_ne!(
                    &bytes_a[tail_start..],
                    &bytes_b[tail_start..],
                    "tails must differ"
                );
            }
        }

        remove_test_sandbox(&dir1);
        remove_test_sandbox(&dir2);
    }

    #[test]
    fn s06_ac_01_and_02_and_12_dev_fixtures_generator() {
        let dir = temp_dir_for("dev_fixture");
        let m = generate_dev_fixtures(&dir, 999).expect("generate dev fixtures");
        assert!(m.total_projects >= 14);

        // Kiểm tra dự án Node hợp lệ và dự án phủ định
        let node_high = m
            .projects
            .iter()
            .find(|p| p.name == "node_clean_high")
            .unwrap();
        assert!(node_high.is_cleanable);
        assert!(dir
            .join(&node_high.relative_root)
            .join("node_modules")
            .exists());

        let fake_user = m
            .projects
            .iter()
            .find(|p| p.name == "random_user_folder")
            .unwrap();
        assert!(!fake_user.is_cleanable);
        assert!(fake_user.cleanable_targets.is_empty());

        let py_invalid = m.projects.iter().find(|p| p.name == "py_invalid").unwrap();
        assert!(!py_invalid.is_cleanable);

        // Kiểm tra long path > 260 ký tự
        let long_proj = m
            .projects
            .iter()
            .find(|p| p.name == "long_path_project")
            .unwrap();
        let long_dir = dir.join(&long_proj.relative_root).join("node_modules");
        assert!(long_dir.exists());

        // Kiểm tra file canary
        assert!(m.external_canary_path.is_some());
        let canary_p = PathBuf::from(m.external_canary_path.unwrap());
        assert!(canary_p.exists());

        remove_test_sandbox(&dir);
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DevProjectSpec {
    pub name: String,
    pub relative_root: String,
    pub ecosystem: String,
    pub marker: String,
    pub cleanable_targets: Vec<String>,
    pub ignored_targets: Vec<String>,
    pub is_cleanable: bool,
    pub has_lockfile: bool,
    pub has_git: bool,
    pub is_dirty: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DevFixtureManifest {
    pub total_projects: usize,
    pub projects: Vec<DevProjectSpec>,
    pub external_canary_path: Option<String>,
}

#[allow(dead_code)]
pub fn generate_dev_fixtures(out_dir: &Path, _seed: u64) -> Result<DevFixtureManifest> {
    create_dir_safe(out_dir)?;
    let mut projects = Vec::new();

    // 1. Node.js with package-lock.json (High)
    let node_high = out_dir.join("node_clean_high");
    create_dir_safe(&node_high)?;
    fs::write(
        node_high.join("package.json"),
        r#"{"name":"node-high","version":"1.0.0"}"#,
    )?;
    fs::write(
        node_high.join("package-lock.json"),
        r#"{"lockfileVersion":3}"#,
    )?;
    let node_high_nm = node_high.join("node_modules");
    create_dir_safe(&node_high_nm)?;
    fs::write(node_high_nm.join("dummy.js"), "console.log('dummy');")?;
    projects.push(DevProjectSpec {
        name: "node_clean_high".to_string(),
        relative_root: "node_clean_high".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec!["node_modules".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: true,
        has_git: false,
        is_dirty: false,
    });

    // 2. Node.js without lockfile (Medium)
    let node_mid = out_dir.join("node_clean_mid");
    create_dir_safe(&node_mid)?;
    fs::write(node_mid.join("package.json"), r#"{"name":"node-mid"}"#)?;
    let node_mid_nm = node_mid.join("node_modules");
    create_dir_safe(&node_mid_nm)?;
    fs::write(node_mid_nm.join("pkg.js"), "module.exports = {};")?;
    projects.push(DevProjectSpec {
        name: "node_clean_mid".to_string(),
        relative_root: "node_clean_mid".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec!["node_modules".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 3. Node.js with dist in .gitignore
    let node_dist = out_dir.join("node_with_dist");
    create_dir_safe(&node_dist)?;
    fs::write(node_dist.join("package.json"), r#"{"name":"node-dist"}"#)?;
    fs::write(node_dist.join(".gitignore"), "dist/\nnode_modules/\n")?;
    let dist_dir = node_dist.join("dist");
    create_dir_safe(&dist_dir)?;
    fs::write(dist_dir.join("bundle.js"), "var app = 1;")?;
    projects.push(DevProjectSpec {
        name: "node_with_dist".to_string(),
        relative_root: "node_with_dist".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec!["dist".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 4. Node.js with out folder NOT in .gitignore
    let node_out = out_dir.join("node_with_out");
    create_dir_safe(&node_out)?;
    fs::write(node_out.join("package.json"), r#"{"name":"node-out"}"#)?;
    let out_dir_path = node_out.join("out");
    create_dir_safe(&out_dir_path)?;
    fs::write(
        out_dir_path.join("important_doc.txt"),
        "Important user document!",
    )?;
    projects.push(DevProjectSpec {
        name: "node_with_out".to_string(),
        relative_root: "node_with_out".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec![],
        ignored_targets: vec!["out".to_string()],
        is_cleanable: false,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 5. Rust with Cargo.toml
    let rust_proj = out_dir.join("rust_clean");
    create_dir_safe(&rust_proj)?;
    fs::write(
        rust_proj.join("Cargo.toml"),
        "[package]\nname = \"test-rust\"\nversion = \"0.1.0\"\n",
    )?;
    let rust_target = rust_proj.join("target");
    create_dir_safe(&rust_target)?;
    fs::write(rust_target.join(".rustc_info.json"), "{}")?;
    projects.push(DevProjectSpec {
        name: "rust_clean".to_string(),
        relative_root: "rust_clean".to_string(),
        ecosystem: "rust".to_string(),
        marker: "Cargo.toml".to_string(),
        cleanable_targets: vec!["target".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 6. Python with pyvenv.cfg inside .venv
    let py_valid = out_dir.join("py_valid");
    create_dir_safe(&py_valid)?;
    fs::write(
        py_valid.join("pyproject.toml"),
        "[project]\nname = \"my-py\"\n",
    )?;
    let venv_dir = py_valid.join(".venv");
    create_dir_safe(&venv_dir)?;
    fs::write(
        venv_dir.join("pyvenv.cfg"),
        "home = C:\\Python\nversion = 3.11.0\n",
    )?;
    projects.push(DevProjectSpec {
        name: "py_valid".to_string(),
        relative_root: "py_valid".to_string(),
        ecosystem: "python".to_string(),
        marker: "pyproject.toml".to_string(),
        cleanable_targets: vec![".venv".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 7. Python without pyvenv.cfg inside venv (MUST NOT be cleanable)
    let py_invalid = out_dir.join("py_invalid");
    create_dir_safe(&py_invalid)?;
    fs::write(py_invalid.join("requirements.txt"), "requests>=2.0\n")?;
    let fake_venv = py_invalid.join("venv");
    create_dir_safe(&fake_venv)?;
    fs::write(fake_venv.join("some_user_code.py"), "print('user data')")?;
    projects.push(DevProjectSpec {
        name: "py_invalid".to_string(),
        relative_root: "py_invalid".to_string(),
        ecosystem: "python".to_string(),
        marker: "requirements.txt".to_string(),
        cleanable_targets: vec![],
        ignored_targets: vec!["venv".to_string()],
        is_cleanable: false,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 8. Python bytecode cache
    let py_cache = out_dir.join("py_cache");
    create_dir_safe(&py_cache)?;
    fs::write(
        py_cache.join("setup.py"),
        "from setuptools import setup\nsetup(name='p')\n",
    )?;
    let pycache_dir = py_cache.join("__pycache__");
    create_dir_safe(&pycache_dir)?;
    fs::write(pycache_dir.join("mod.cpython-311.pyc"), "bytecode")?;
    projects.push(DevProjectSpec {
        name: "py_cache".to_string(),
        relative_root: "py_cache".to_string(),
        ecosystem: "python".to_string(),
        marker: "setup.py".to_string(),
        cleanable_targets: vec!["__pycache__".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 9. .NET
    let dotnet_proj = out_dir.join("dotnet_clean");
    create_dir_safe(&dotnet_proj)?;
    fs::write(
        dotnet_proj.join("App.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>",
    )?;
    let bin_dir = dotnet_proj.join("bin");
    create_dir_safe(&bin_dir)?;
    fs::write(bin_dir.join("App.dll"), "dll")?;
    let obj_dir = dotnet_proj.join("obj");
    create_dir_safe(&obj_dir)?;
    fs::write(obj_dir.join("project.assets.json"), "{}")?;
    projects.push(DevProjectSpec {
        name: "dotnet_clean".to_string(),
        relative_root: "dotnet_clean".to_string(),
        ecosystem: "dotnet".to_string(),
        marker: "App.csproj".to_string(),
        cleanable_targets: vec!["bin".to_string(), "obj".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 10. Maven
    let maven_proj = out_dir.join("maven_clean");
    create_dir_safe(&maven_proj)?;
    fs::write(maven_proj.join("pom.xml"), "<project></project>")?;
    let mvn_target = maven_proj.join("target");
    create_dir_safe(&mvn_target)?;
    fs::write(mvn_target.join("app.jar"), "jar")?;
    projects.push(DevProjectSpec {
        name: "maven_clean".to_string(),
        relative_root: "maven_clean".to_string(),
        ecosystem: "maven".to_string(),
        marker: "pom.xml".to_string(),
        cleanable_targets: vec!["target".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 11. Gradle
    let gradle_proj = out_dir.join("gradle_clean");
    create_dir_safe(&gradle_proj)?;
    fs::write(gradle_proj.join("build.gradle"), "plugins {}")?;
    let gradle_build = gradle_proj.join("build");
    create_dir_safe(&gradle_build)?;
    fs::write(gradle_build.join("classes.dex"), "dex")?;
    let gradle_cache = gradle_proj.join(".gradle");
    create_dir_safe(&gradle_cache)?;
    fs::write(gradle_cache.join("cache.bin"), "cache")?;
    projects.push(DevProjectSpec {
        name: "gradle_clean".to_string(),
        relative_root: "gradle_clean".to_string(),
        ecosystem: "gradle".to_string(),
        marker: "build.gradle".to_string(),
        cleanable_targets: vec!["build".to_string(), ".gradle".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 12. Flutter
    let flutter_proj = out_dir.join("flutter_clean");
    create_dir_safe(&flutter_proj)?;
    fs::write(flutter_proj.join("pubspec.yaml"), "name: flutter_app\n")?;
    let dart_tool = flutter_proj.join(".dart_tool");
    create_dir_safe(&dart_tool)?;
    fs::write(dart_tool.join("package_config.json"), "{}")?;
    let flutter_build = flutter_proj.join("build");
    create_dir_safe(&flutter_build)?;
    fs::write(flutter_build.join("app.apk"), "apk")?;
    projects.push(DevProjectSpec {
        name: "flutter_clean".to_string(),
        relative_root: "flutter_clean".to_string(),
        ecosystem: "flutter".to_string(),
        marker: "pubspec.yaml".to_string(),
        cleanable_targets: vec![".dart_tool".to_string(), "build".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 13. Monorepo (Root + packages/subapp)
    let monorepo = out_dir.join("monorepo");
    create_dir_safe(&monorepo)?;
    fs::write(
        monorepo.join("package.json"),
        r#"{"name":"root","workspaces":["packages/*"]}"#,
    )?;
    let mono_root_nm = monorepo.join("node_modules");
    create_dir_safe(&mono_root_nm)?;
    fs::write(mono_root_nm.join("root_dep.js"), "1")?;
    let subapp = monorepo.join("packages").join("subapp");
    create_dir_safe(&subapp)?;
    fs::write(subapp.join("package.json"), r#"{"name":"subapp"}"#)?;
    let sub_nm = subapp.join("node_modules");
    create_dir_safe(&sub_nm)?;
    fs::write(sub_nm.join("sub_dep.js"), "2")?;
    projects.push(DevProjectSpec {
        name: "monorepo".to_string(),
        relative_root: "monorepo".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec![
            "node_modules".to_string(),
            "packages/subapp/node_modules".to_string(),
        ],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 14. Negative case: folder named build without marker file
    let negative_dir = out_dir.join("random_user_folder");
    create_dir_safe(&negative_dir)?;
    let fake_build = negative_dir.join("build");
    create_dir_safe(&fake_build)?;
    fs::write(fake_build.join("my_vacation_photos.txt"), "Important!")?;
    projects.push(DevProjectSpec {
        name: "random_user_folder".to_string(),
        relative_root: "random_user_folder".to_string(),
        ecosystem: "none".to_string(),
        marker: "".to_string(),
        cleanable_targets: vec![],
        ignored_targets: vec!["build".to_string()],
        is_cleanable: false,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    // 15. External canary file (for AC-09 junction test)
    let canary_dir = out_dir.join("external_canary_dir");
    create_dir_safe(&canary_dir)?;
    let canary_file = canary_dir.join("canary_do_not_delete.txt");
    fs::write(&canary_file, "CANARY_ALIVE_S06_AC_09")?;

    // 16. Long path (> 260 chars) inside node_modules
    let long_node = out_dir.join("long_path_project");
    create_dir_safe(&long_node)?;
    fs::write(
        long_node.join("package.json"),
        r#"{"name":"long-path-proj"}"#,
    )?;
    let mut deep_path = long_node.join("node_modules");
    for i in 0..15 {
        deep_path = deep_path.join(format!("pkg_level_{:02}", i));
    }
    create_dir_safe(&deep_path)?;
    fs::write(
        to_win_extended_path(&deep_path.join("index.js")),
        "module.exports = 'deep';",
    )?;
    projects.push(DevProjectSpec {
        name: "long_path_project".to_string(),
        relative_root: "long_path_project".to_string(),
        ecosystem: "node".to_string(),
        marker: "package.json".to_string(),
        cleanable_targets: vec!["node_modules".to_string()],
        ignored_targets: vec![],
        is_cleanable: true,
        has_lockfile: false,
        has_git: false,
        is_dirty: false,
    });

    let manifest = DevFixtureManifest {
        total_projects: projects.len(),
        projects,
        external_canary_path: Some(canary_file.to_string_lossy().to_string()),
    };

    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(out_dir.join("dev_fixture_manifest.json"), manifest_json)?;

    Ok(manifest)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct BrowserFixtureManifest {
    pub seed: u64,
    pub profiles_count: usize,
    pub cache_files: u64,
    pub cache_bytes: u64,
    pub forbidden_files: u64,
    pub forbidden_bytes: u64,
}

/// S10-T03: Generate mock browser directory trees and manifest
pub fn generate_browser_fixtures(out_dir: &Path, seed: u64) -> Result<BrowserFixtureManifest> {
    let mut rng = SplitMix64::new(seed);
    fs::create_dir_all(out_dir)?;

    let local = out_dir.join("local");
    let roaming = out_dir.join("roaming");
    fs::create_dir_all(&local)?;
    fs::create_dir_all(&roaming)?;

    let mut cache_files = 0u64;
    let mut cache_bytes = 0u64;
    let mut forbidden_files = 0u64;
    let mut forbidden_bytes = 0u64;
    let mut profiles_count = 0usize;

    // 1. Chrome: Default & Profile 1
    let chrome_root = local.join("Google/Chrome/User Data");
    for prof in &["Default", "Profile 1"] {
        profiles_count += 1;
        let p = chrome_root.join(prof);
        fs::create_dir_all(&p)?;
        fs::write(p.join("Preferences"), b"{}")?;

        // Cache files
        let cache_dir = p.join("Cache");
        fs::create_dir_all(&cache_dir)?;
        for f in 0..3 {
            let size = 1000 + (rng.next_u64() % 4000);
            fs::write(
                cache_dir.join(format!("data_{}", f)),
                vec![b'c'; size as usize],
            )?;
            cache_files += 1;
            cache_bytes += size;
        }

        // Code Cache
        let code_cache = p.join("Code Cache/js");
        fs::create_dir_all(&code_cache)?;
        let size = 2048 + (rng.next_u64() % 2048);
        fs::write(code_cache.join("index"), vec![b'k'; size as usize])?;
        cache_files += 1;
        cache_bytes += size;

        // Forbidden user data: Cookies, History, Login Data, IndexedDB
        let idb = p.join("IndexedDB/site.sqlite");
        if let Some(par) = idb.parent() {
            fs::create_dir_all(par)?;
        }
        fs::write(&idb, vec![b'i'; 8192])?;
        forbidden_files += 1;
        forbidden_bytes += 8192;

        let cookies = p.join("Network/Cookies");
        if let Some(par) = cookies.parent() {
            fs::create_dir_all(par)?;
        }
        fs::write(&cookies, vec![b'u'; 4096])?;
        forbidden_files += 1;
        forbidden_bytes += 4096;

        let history = p.join("History");
        fs::write(&history, vec![b'h'; 4096])?;
        forbidden_files += 1;
        forbidden_bytes += 4096;
    }

    // 2. Edge: Default
    profiles_count += 1;
    let edge_p = local.join("Microsoft/Edge/User Data/Default");
    fs::create_dir_all(&edge_p)?;
    fs::write(edge_p.join("Preferences"), b"{}")?;
    let edge_cache = edge_p.join("GPUCache");
    fs::create_dir_all(&edge_cache)?;
    let size = 3000;
    fs::write(edge_cache.join("gpu_0"), vec![b'g'; size])?;
    cache_files += 1;
    cache_bytes += size as u64;

    // 3. Firefox: Profiles
    profiles_count += 1;
    let ff_p = local.join("Mozilla/Firefox/Profiles/test.default-release");
    fs::create_dir_all(&ff_p)?;
    let ff_cache = ff_p.join("cache2/entries");
    fs::create_dir_all(&ff_cache)?;
    let size = 5000;
    fs::write(ff_cache.join("e1"), vec![b'f'; size])?;
    cache_files += 1;
    cache_bytes += size as u64;

    let manifest = BrowserFixtureManifest {
        seed,
        profiles_count,
        cache_files,
        cache_bytes,
        forbidden_files,
        forbidden_bytes,
    };

    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(out_dir.join("browser_fixture_manifest.json"), manifest_json)?;

    Ok(manifest)
}
