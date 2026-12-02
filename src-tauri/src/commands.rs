use crate::cleanup::{duplicates, safety_shield, windows, wsl_docker};
use serde::Serialize;
use std::path::Path;
use tauri::Emitter;
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_DRIVEADD, SHCNF_PATHW};

#[derive(Serialize)]
pub struct DriveInfo {
    pub free_mb: u64,
    pub total_mb: u64,
}

#[derive(Serialize)]
pub struct CacheReport {
    pub id: String,
    pub name: String,
    pub size_mb: f64,
    pub risk_level: String,
    pub description: String,
}

#[tauri::command]
pub async fn get_drive_status() -> Result<DriveInfo, String> {
    let (free_bytes, total_bytes) = windows::get_disk_space_bytes("C:\\");
    Ok(DriveInfo {
        free_mb: free_bytes / (1024 * 1024),
        total_mb: total_bytes / (1024 * 1024),
    })
}

#[tauri::command]
pub async fn scan_windows_caches() -> Result<Vec<CacheReport>, String> {
    let user_profile = std::env::var("USERPROFILE").unwrap_or_default();
    let cache_targets = vec![
        (
            "AppData\\Local\\npm-cache",
            "Node.js (NPM) Cache",
            "🟢 An toàn 100%",
            "Bộ nhớ đệm sinh ra khi cài package.",
        ),
        (
            "AppData\\Local\\pypoetry",
            "Python Poetry Cache",
            "🟢 An toàn 100%",
            "Cache môi trường ảo của Poetry.",
        ),
        (
            "AppData\\Local\\pip",
            "Python PIP Cache",
            "🟢 An toàn 100%",
            "Bộ nhớ đệm tải thư viện PIP.",
        ),
        (
            "AppData\\Local\\uv",
            "Python UV Cache",
            "🟢 An toàn 100%",
            "Bộ nhớ đệm siêu tốc của công cụ UV.",
        ),
        (
            "AppData\\Local\\Temp",
            "Hệ thống Windows Temp",
            "🟢 An toàn 100%",
            "Các tệp tin rác tạm thời của OS.",
        ),
        (
            "AppData\\Roaming\\Code\\Cache",
            "VS Code Runtime Cache",
            "🟢 An toàn 100%",
            "Bộ nhớ đệm phiên làm việc của VS Code.",
        ),
        (
            "AppData\\Roaming\\MetaQuotes",
            "MetaQuotes MT4/MT5 Data",
            "🟡 Cần nhắc nhở",
            "Dữ liệu biểu đồ và lịch sử trading.",
        ),
        (
            "AppData\\Local\\com.fincept.terminal",
            "Fincept Terminal Cache",
            "🟡 Cần nhắc nhở",
            "File log và bộ đệm của ứng dụng Terminal tài chính.",
        ),
        (
            "AppData\\Local\\ms-playwright",
            "Playwright Browsers",
            "🟡 Cần nhắc nhở",
            "Các bộ cài đặt Chromium/Firefox ẩn.",
        ),
    ];

    let mut reports = Vec::new();
    for (sub_path, name, risk, desc) in cache_targets {
        let full_path = Path::new(&user_profile).join(sub_path);
        if full_path.exists() {
            let size_bytes = windows::calculate_dir_size(&full_path);
            let size_mb = (size_bytes as f64) / 1_048_576.0;
            if size_mb > 0.1 {
                reports.push(CacheReport {
                    id: sub_path.to_string(),
                    name: name.to_string(),
                    size_mb: (size_mb * 100.0).round() / 100.0,
                    risk_level: risk.to_string(),
                    description: desc.to_string(),
                });
            }
        }
    }
    Ok(reports)
}

#[tauri::command]
pub async fn scan_wsl_distros() -> Result<Vec<wsl_docker::WslDistroReport>, String> {
    let _ = wsl_docker::configure_wsl_config();
    Ok(wsl_docker::find_active_wsl_distros())
}

#[tauri::command]
pub async fn find_duplicates(dir: String) -> Result<Vec<duplicates::DuplicateGroup>, String> {
    Ok(duplicates::scan_duplicates(&dir))
}

#[tauri::command]
pub async fn execute_action(action_type: String, target_id: String) -> Result<String, String> {
    match action_type.as_str() {
        "clean_cache" => {
            let user_profile = std::env::var("USERPROFILE").unwrap_or_default();
            let full_path = Path::new(&user_profile).join(&target_id);

            // 1. Chốt chặn an toàn: Kiểm tra SafetyShield
            let shield = safety_shield::SafetyShield::new();
            if shield.is_system_protected(&full_path) {
                return Err(
                    "Lá chắn an toàn: Thư mục được hệ thống bảo vệ nghiêm ngặt, từ chối xóa!"
                        .to_string(),
                );
            }

            // 2. Xóa an toàn: Chuyển vào Windows Recycle Bin (Zero Fake Restore)
            windows::send_to_recycle_bin(&full_path)?;
            Ok("Dọn dẹp thành công! Tệp tin đã được chuyển vào Thùng rác an toàn.".to_string())
        }
        "shrink_wsl" => {
            wsl_docker::shrink_wsl_distro(&target_id).map_err(|e| e.to_string())?;
            unsafe {
                SHChangeNotify(
                    SHCNE_DRIVEADD as i32,
                    SHCNF_PATHW as u32,
                    std::ptr::null(),
                    std::ptr::null(),
                );
            }
            Ok("Co giãn phân vùng ảo WSL thành công!".to_string())
        }
        "cleanmgr" => {
            if windows::run_cleanmgr() {
                Ok("Dọn dẹp hệ thống Windows hoàn tất.".to_string())
            } else {
                Err("Lỗi thực thi cleanmgr.".to_string())
            }
        }
        _ => Err("Hành động không hợp lệ.".to_string()),
    }
}

#[tauri::command]
pub async fn scan_disk_tree(
    path: String,
    max_depth: Option<usize>,
) -> Result<crate::core::scanner::FolderNode, String> {
    let depth = max_depth.unwrap_or(3);
    let target = Path::new(&path);
    if !target.exists() {
        return Err("Đường dẫn không tồn tại".to_string());
    }
    if is_bench_enabled_from_env() {
        let log_path = bench_log_path_from_env();
        let first_emitted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let first_flag = std::sync::Arc::clone(&first_emitted);
        let log_for_cb = log_path.clone();
        let (node, stats) = crate::core::scanner::walker::scan_directory_tree_with_bench_stats(
            target,
            0,
            depth,
            &move || {
                if !first_flag.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    write_bench_event(true, log_for_cb.as_deref(), "scan_first_progress", None);
                }
            },
        );
        if !first_emitted.swap(true, std::sync::atomic::Ordering::SeqCst) {
            write_bench_event(true, log_path.as_deref(), "scan_first_progress", None);
        }
        write_bench_scan_done(true, log_path.as_deref(), stats);
        return Ok(node);
    }
    Ok(crate::core::scanner::scan_directory_tree(target, 0, depth))
}

#[tauri::command]
pub async fn scan_developer_projects(
    root_dir: String,
) -> Result<Vec<crate::core::developer::DeveloperProject>, String> {
    Ok(crate::core::developer::scan_developer_projects(&root_dir))
}

#[tauri::command]
pub async fn open_and_read_docx(path: String) -> Result<crate::core::doc::DocxDocument, String> {
    crate::core::doc::read_docx_file(Path::new(&path))
}

#[tauri::command]
pub async fn proofread_docx_content(
    document: crate::core::doc::DocxDocument,
) -> Result<Vec<crate::core::doc::ProofreadIssue>, String> {
    Ok(crate::core::doc::proofread_vietnamese(&document))
}

#[tauri::command]
pub async fn apply_edits_and_save_docx(
    original_path: String,
    edits: Vec<crate::core::doc::TextEdit>,
    output_path: String,
) -> Result<String, String> {
    crate::core::doc::save_docx_copy(Path::new(&original_path), &edits, Path::new(&output_path))
}

#[tauri::command]
pub async fn get_license_info() -> Result<crate::core::license::LicenseInfo, String> {
    Ok(crate::core::license::get_license_status())
}

#[tauri::command]
pub async fn activate_license(
    license_content: String,
) -> Result<crate::core::license::LicenseInfo, String> {
    crate::core::license::activate_license_file(&license_content)
}

#[tauri::command]
pub async fn check_license_feature(feature: String) -> Result<bool, String> {
    Ok(crate::core::license::check_feature(&feature))
}

#[tauri::command]
pub async fn scan_smart_clean() -> Result<Vec<crate::core::cleaner::scanner::CleanCandidate>, String>
{
    Ok(crate::core::cleaner::scanner::scan_smart_clean_candidates())
}

#[tauri::command]
pub async fn execute_clean_items(
    paths: Vec<String>,
) -> Result<crate::core::cleaner::executor::CleanExecutionReport, String> {
    Ok(crate::core::cleaner::executor::execute_smart_cleanup(paths))
}

#[tauri::command]
pub async fn scan_app_leftovers() -> Result<Vec<crate::core::leftovers::LeftoverAppFolder>, String>
{
    Ok(crate::core::leftovers::scan_application_leftovers())
}

#[tauri::command]
pub async fn get_snapshot_history(
    drive: String,
) -> Result<Vec<crate::core::storage::db::SnapshotRecord>, String> {
    crate::core::storage::db::get_snapshots(&drive).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_cleanup_audit_history(
    limit: Option<usize>,
) -> Result<Vec<crate::core::storage::db::CleanupRecord>, String> {
    let lim = limit.unwrap_or(20);
    crate::core::storage::db::get_cleanup_history(lim).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_drive_snapshot(drive: String) -> Result<i64, String> {
    let (free, total) = crate::cleanup::windows::get_disk_space_bytes(&drive);
    let used = total.saturating_sub(free);
    let tree = crate::core::scanner::scan_directory_tree(Path::new(&drive), 0, 2);
    let tree_json = serde_json::to_string(&tree).unwrap_or_else(|_| "{}".to_string());
    crate::core::storage::db::save_snapshot(&drive, total, used, free, &tree_json)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_in_explorer(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("Đường dẫn không tồn tại".to_string());
    }

    // Nếu là tệp thì chọn trong Explorer, nếu là thư mục thì mở trực tiếp
    if p.is_dir() {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Không thể mở Explorer: {}", e))?;
    } else {
        std::process::Command::new("explorer")
            .args(["/select,", &path])
            .spawn()
            .map_err(|e| format!("Không thể mở Explorer: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_path_to_trash(path: String) -> Result<String, String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("Đường dẫn không tồn tại".to_string());
    }
    let shield = safety_shield::SafetyShield::new();
    if shield.is_system_protected(p) {
        return Err(
            "Lá chắn an toàn: Mục này thuộc danh mục hệ thống bảo vệ nghiêm ngặt, từ chối xóa!"
                .to_string(),
        );
    }
    windows::send_to_recycle_bin(p)?;
    Ok(format!("Đã chuyển vào Thùng rác an toàn: {}", path))
}

static BENCH_LOG_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn is_bench_enabled_from_env() -> bool {
    std::env::var_os("MYOFFICE_BENCH").as_deref() == Some(std::ffi::OsStr::new("1"))
}

fn bench_log_path_from_env() -> Option<std::path::PathBuf> {
    std::env::var_os("MYOFFICE_BENCH_LOG")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

fn unix_ms_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn sanitize_drive_target(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

fn append_bench_line(enabled: bool, log_path: Option<&Path>, line: &str) {
    if !enabled {
        return;
    }
    let Some(path) = log_path else {
        return;
    };
    let _guard = BENCH_LOG_MUTEX.lock();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{}", line);
    }
}

fn write_bench_event(enabled: bool, log_path: Option<&Path>, event: &str, target: Option<&str>) {
    if !enabled {
        return;
    }
    let obj = match (event, sanitize_drive_target(target)) {
        ("scan_requested", Some(drive)) => serde_json::json!({
            "ts_ms": unix_ms_now(),
            "event": event,
            "target": drive,
        }),
        _ => serde_json::json!({
            "ts_ms": unix_ms_now(),
            "event": event,
        }),
    };
    if let Ok(line) = serde_json::to_string(&obj) {
        append_bench_line(enabled, log_path, &line);
    }
}

fn write_bench_scan_done(
    enabled: bool,
    log_path: Option<&Path>,
    stats: crate::core::scanner::walker::BenchScanStats,
) {
    if !enabled {
        return;
    }
    let obj = serde_json::json!({
        "ts_ms": unix_ms_now(),
        "event": "scan_done",
        "entries_files": stats.entries_files,
        "entries_dirs": stats.entries_dirs,
        "bytes_total": stats.bytes_total,
        "errors_count": stats.errors_count,
    });
    if let Ok(line) = serde_json::to_string(&obj) {
        append_bench_line(enabled, log_path, &line);
    }
}

#[tauri::command]
pub async fn bench_mark(event: String, target: Option<String>) -> Result<(), String> {
    if !is_bench_enabled_from_env() {
        return Ok(());
    }
    match event.as_str() {
        "app_ready" | "scan_requested" | "scan_first_progress" | "treemap_ready" => {
            let log_path = bench_log_path_from_env();
            write_bench_event(true, log_path.as_deref(), &event, target.as_deref());
        }
        _ => {}
    }
    Ok(())
}

const INDEX_PROGRESS_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
const DEFAULT_TREEMAP_MAX_NODES: usize = 300;
const DEFAULT_TOP_FILES_MIN_SIZE: i64 = 1_048_576;
const DEFAULT_TOP_FILES_LIMIT: usize = 100;

#[derive(Default)]
pub struct IndexRuntimeState {
    scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, storage_core::CancelToken>>,
    >,
    pub helper_session:
        std::sync::Arc<std::sync::Mutex<Option<storage_core::helper::HelperSession>>>,
    pub dup_scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<i64, (String, storage_core::CancelToken)>>,
    >,
    pub dev_scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<i64, (String, storage_core::CancelToken)>>,
    >,
    pub wsl_plans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, storage_core::wsl::WslPlan>>,
    >,
    pub dupx_scans:
        std::sync::Arc<std::sync::Mutex<std::collections::HashMap<i64, storage_core::CancelToken>>>,
}

unsafe impl Send for IndexRuntimeState {}
unsafe impl Sync for IndexRuntimeState {}

impl IndexRuntimeState {
    pub fn get_helper_state(&self) -> String {
        let guard = self
            .helper_session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some(session) => {
                if session.is_alive() {
                    "ready".to_string()
                } else {
                    "idle_timeout".to_string()
                }
            }
            None => "off".to_string(),
        }
    }

    pub fn try_register(
        &self,
        volume_key: &str,
    ) -> Result<storage_core::CancelToken, storage_core::IndexError> {
        let mut guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        if guard.contains_key(volume_key) {
            return Err(storage_core::IndexError::ScanAlreadyRunning {
                volume_key: volume_key.to_string(),
            });
        }
        let token = storage_core::CancelToken::new();
        guard.insert(volume_key.to_string(), token.clone());
        Ok(token)
    }

    pub fn cancel(&self, volume_key: &str) {
        let guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tok) = guard.get(volume_key) {
            tok.cancel();
        }
    }

    pub fn is_running(&self, volume_key: &str) -> bool {
        let guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        guard.contains_key(volume_key)
    }

    pub fn try_register_dup(
        &self,
        run_id: i64,
        volume_key: &str,
    ) -> Result<storage_core::CancelToken, String> {
        let mut guard = self.dup_scans.lock().unwrap_or_else(|e| e.into_inner());
        for (vol, _) in guard.values() {
            if vol == volume_key {
                return Err("E-DUP-003: scan already running on volume".to_string());
            }
        }
        let token = storage_core::CancelToken::new();
        guard.insert(run_id, (volume_key.to_string(), token.clone()));
        Ok(token)
    }

    pub fn cancel_dup(&self, run_id: i64) -> bool {
        let guard = self.dup_scans.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, tok)) = guard.get(&run_id) {
            tok.cancel();
            true
        } else {
            false
        }
    }

    pub fn try_register_devclean(
        &self,
        run_id: i64,
        volume_key: &str,
    ) -> Result<storage_core::CancelToken, String> {
        let mut guard = self.dev_scans.lock().unwrap_or_else(|e| e.into_inner());
        for (vol, _) in guard.values() {
            if vol == volume_key {
                return Err("E-DEV-001: scan already running on volume".to_string());
            }
        }
        let token = storage_core::CancelToken::new();
        guard.insert(run_id, (volume_key.to_string(), token.clone()));
        Ok(token)
    }

    pub fn cancel_devclean(&self, run_id: i64) -> bool {
        let guard = self.dev_scans.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, tok)) = guard.get(&run_id) {
            tok.cancel();
            true
        } else {
            false
        }
    }

    pub fn try_register_dupx(&self, run_id: i64) -> Result<storage_core::CancelToken, String> {
        let mut guard = self.dupx_scans.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.is_empty() {
            return Err("E-DUPX-005: Một tiến trình quét tệp trùng nhiều ổ đang chạy".to_string());
        }
        let token = storage_core::CancelToken::new();
        guard.insert(run_id, token.clone());
        Ok(token)
    }

    pub fn cancel_dupx(&self, run_id: i64) -> bool {
        let guard = self.dupx_scans.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tok) = guard.get(&run_id) {
            tok.cancel();
            true
        } else if let Some(tok) = guard.values().next() {
            tok.cancel();
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub fn finish(&self, volume_key: &str) {
        let mut guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(volume_key);
    }
}

struct ActiveScanGuard {
    scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, storage_core::CancelToken>>,
    >,
    volume_key: String,
}

impl Drop for ActiveScanGuard {
    fn drop(&mut self) {
        let mut guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&self.volume_key);
    }
}

struct ActiveDupGuard {
    scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<i64, (String, storage_core::CancelToken)>>,
    >,
    run_id: i64,
}

impl Drop for ActiveDupGuard {
    fn drop(&mut self) {
        let mut guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&self.run_id);
    }
}

struct ActiveDevCleanGuard {
    scans: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<i64, (String, storage_core::CancelToken)>>,
    >,
    run_id: i64,
}

impl Drop for ActiveDevCleanGuard {
    fn drop(&mut self) {
        let mut guard = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&self.run_id);
    }
}

struct ProgressThrottle {
    min_interval: std::time::Duration,
    last_emit: Option<std::time::Instant>,
}

impl ProgressThrottle {
    fn new(min_interval: std::time::Duration) -> Self {
        Self {
            min_interval,
            last_emit: None,
        }
    }

    fn should_emit(&mut self, now: std::time::Instant) -> bool {
        match self.last_emit {
            None => {
                self.last_emit = Some(now);
                true
            }
            Some(prev) if now.duration_since(prev) >= self.min_interval => {
                self.last_emit = Some(now);
                true
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexStatusDto {
    pub scan_state: String,
    pub last_sync: i64,
    pub files: i64,
    pub dirs: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FastScanAvailabilityDto {
    pub available: bool,
    pub reason: Option<String>,
    pub helper_state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexRefreshDto {
    pub mode: String,
    pub applied: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexRefreshedEvent {
    pub volume: String,
    pub mode: String,
    pub applied: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexProgressEvent {
    pub volume: String,
    pub backend: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexDoneEvent {
    pub volume: String,
    pub backend: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexErrorEvent {
    pub volume: String,
    pub backend: Option<String>,
    pub code: String,
    pub message: String,
}

fn resolve_index_data_dir() -> std::path::PathBuf {
    let local_appdata = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\Temp".to_string());
    std::path::PathBuf::from(local_appdata)
        .join("MyOffice")
        .join("index")
}

fn clear_stale_running_state(
    db: &storage_core::GlobalDb,
    norm_key: &str,
) -> Result<(), storage_core::IndexError> {
    if let Some(rec) = db.get_volume(norm_key)? {
        if rec.scan_state == "running" {
            let fallback = if db.open_volume_db(norm_key).is_ok() {
                "complete"
            } else {
                "failed"
            };
            db.set_volume_scan_state(norm_key, fallback, None)?;
        }
    }
    Ok(())
}

fn query_index_status_in_dir(
    data_dir: &Path,
    volume: &str,
    running_now: bool,
) -> Result<IndexStatusDto, String> {
    let norm_key = storage_core::db::normalize_volume_key(volume).map_err(|e| e.to_string())?;
    let db = storage_core::open_global(data_dir).map_err(|e| e.to_string())?;
    let rec = db.get_volume(&norm_key).map_err(|e| e.to_string())?;
    let Some(rec) = rec else {
        return Ok(IndexStatusDto {
            scan_state: if running_now {
                "running".to_string()
            } else {
                "none".to_string()
            },
            last_sync: 0,
            files: 0,
            dirs: 0,
            bytes: 0,
        });
    };

    let scan_state = if running_now {
        "running".to_string()
    } else if rec.scan_state == "running" {
        if db.open_volume_db(&norm_key).is_ok() {
            "complete".to_string()
        } else {
            "failed".to_string()
        }
    } else {
        rec.scan_state.clone()
    };

    let (files, dirs, bytes) = if let Ok((_v, conn)) = db.open_volume_db(&norm_key) {
        conn.query_row(
            "SELECT total_files, total_dirs, total_size FROM dir WHERE parent_id = 0 LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((0, 0, 0))
    } else {
        (0, 0, 0)
    };

    Ok(IndexStatusDto {
        scan_state,
        last_sync: rec.last_sync,
        files,
        dirs,
        bytes,
    })
}

fn query_treemap_in_dir(
    data_dir: &Path,
    volume: &str,
    dir_id: Option<i64>,
    max_nodes: Option<usize>,
) -> Result<Vec<storage_core::TreemapNode>, String> {
    let norm_key = storage_core::db::normalize_volume_key(volume).map_err(|e| e.to_string())?;
    let db = storage_core::open_global(data_dir).map_err(|e| e.to_string())?;
    storage_core::treemap_children(
        &db,
        &norm_key,
        dir_id,
        max_nodes.unwrap_or(DEFAULT_TREEMAP_MAX_NODES),
    )
    .map_err(|e| match e {
        storage_core::IndexError::VolumeNotFound { volume_key } => {
            storage_core::IndexError::IndexNotReady { volume_key }.to_string()
        }
        other => other.to_string(),
    })
}

fn query_top_files_in_dir(
    data_dir: &Path,
    volume: &str,
    min_size: Option<i64>,
    limit: Option<usize>,
) -> Result<Vec<storage_core::FileHit>, String> {
    let norm_key = storage_core::db::normalize_volume_key(volume).map_err(|e| e.to_string())?;
    let db = storage_core::open_global(data_dir).map_err(|e| e.to_string())?;
    storage_core::top_files(
        &db,
        &norm_key,
        min_size.unwrap_or(DEFAULT_TOP_FILES_MIN_SIZE),
        limit.unwrap_or(DEFAULT_TOP_FILES_LIMIT),
    )
    .map_err(|e| match e {
        storage_core::IndexError::VolumeNotFound { volume_key } => {
            storage_core::IndexError::IndexNotReady { volume_key }.to_string()
        }
        other => other.to_string(),
    })
}

fn write_bench_index_scan_done(
    enabled: bool,
    log_path: Option<&Path>,
    summary: &storage_core::ScanSummary,
) {
    if !enabled {
        return;
    }
    let obj = serde_json::json!({
        "ts_ms": unix_ms_now(),
        "event": "scan_done",
        "entries_files": summary.files,
        "entries_dirs": summary.dirs,
        "bytes_total": summary.bytes,
        "errors_count": summary.errors,
    });
    if let Ok(line) = serde_json::to_string(&obj) {
        append_bench_line(enabled, log_path, &line);
    }
}

pub fn check_fast_scan_available(
    helper_state: &str,
    volume: &str,
) -> Result<FastScanAvailabilityDto, String> {
    let norm_key = storage_core::db::normalize_volume_key(volume).map_err(|e| e.to_string())?;

    #[cfg(windows)]
    {
        if !storage_core::helper::is_fixed_ntfs(&norm_key) {
            return Ok(FastScanAvailabilityDto {
                available: false,
                reason: Some("Ổ đĩa không phải NTFS cố định (cần NTFS để quét MFT)".to_string()),
                helper_state: helper_state.to_string(),
            });
        }
        if storage_core::helper::find_helper_exe().is_none() {
            return Ok(FastScanAvailabilityDto {
                available: false,
                reason: Some("Không tìm thấy tệp elevated-helper.exe cạnh ứng dụng".to_string()),
                helper_state: helper_state.to_string(),
            });
        }
        Ok(FastScanAvailabilityDto {
            available: true,
            reason: None,
            helper_state: helper_state.to_string(),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = norm_key;
        Ok(FastScanAvailabilityDto {
            available: false,
            reason: Some("Tính năng quét MFT chỉ hỗ trợ trên hệ điều hành Windows".to_string()),
            helper_state: helper_state.to_string(),
        })
    }
}

#[tauri::command]
pub fn index_fast_scan_available(
    state: tauri::State<'_, IndexRuntimeState>,
    volume: String,
) -> Result<FastScanAvailabilityDto, String> {
    let helper_state = state.get_helper_state();
    check_fast_scan_available(&helper_state, &volume)
}

#[tauri::command]
pub async fn index_refresh(
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
    volume: String,
) -> Result<IndexRefreshDto, String> {
    use tauri::Emitter;

    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    let data_dir = resolve_index_data_dir();
    let db = storage_core::open_global(&data_dir).map_err(|e| e.to_string())?;
    let _cancel_token = state.try_register(&norm_key).map_err(|e| e.to_string())?;
    let scans_arc = std::sync::Arc::clone(&state.scans);
    let helper_arc = std::sync::Arc::clone(&state.helper_session);

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ActiveScanGuard {
            scans: scans_arc,
            volume_key: norm_key.clone(),
        };

        let rec = match db.ensure_volume_record(&norm_key, "ntfs") {
            Ok(r) => r,
            Err(e) => {
                let _ = app.emit(
                    "index://error",
                    IndexErrorEvent {
                        volume: norm_key.clone(),
                        backend: Some("usn".to_string()),
                        code: e.code().to_string(),
                        message: e.to_string(),
                    },
                );
                return Err(e.to_string());
            }
        };
        let vol_id_str = rec.id.to_string();

        let mut helper_guard = helper_arc.lock().unwrap_or_else(|e| e.into_inner());
        let need_launch = match helper_guard.as_ref() {
            Some(s) => !s.is_alive(),
            None => true,
        };

        if need_launch {
            let helper_exe = match storage_core::helper::find_helper_exe() {
                Some(exe) => exe,
                None => {
                    let err = storage_core::IndexError::HelperNotFound {
                        detail: "Không tìm thấy elevated-helper.exe cạnh ứng dụng".to_string(),
                    };
                    let _ = app.emit(
                        "index://error",
                        IndexErrorEvent {
                            volume: norm_key.clone(),
                            backend: Some("usn".to_string()),
                            code: err.code().to_string(),
                            message: err.to_string(),
                        },
                    );
                    return Err(err.to_string());
                }
            };
            match storage_core::helper::HelperSession::launch_and_connect(&helper_exe) {
                Ok(s) => *helper_guard = Some(s),
                Err(err) => {
                    let _ = app.emit(
                        "index://error",
                        IndexErrorEvent {
                            volume: norm_key.clone(),
                            backend: Some("usn".to_string()),
                            code: err.code().to_string(),
                            message: err.to_string(),
                        },
                    );
                    return Err(err.to_string());
                }
            }
        }

        let session = match helper_guard.as_mut() {
            Some(s) => s,
            None => {
                return Err("E-HLP-001: Helper session could not be established".to_string());
            }
        };

        let emit_vol = norm_key.clone();
        let app_progress = app.clone();
        let throttle = std::sync::Mutex::new(ProgressThrottle::new(INDEX_PROGRESS_MIN_INTERVAL));

        let res = storage_core::helper::index_refresh(
            session,
            &data_dir,
            &norm_key,
            &vol_id_str,
            &|p| {
                let should_send = throttle
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .should_emit(std::time::Instant::now());
                if should_send {
                    let _ = app_progress.emit(
                        "index://progress",
                        IndexProgressEvent {
                            volume: emit_vol.clone(),
                            backend: "usn".to_string(),
                            files: p.files,
                            dirs: p.dirs,
                            bytes: p.bytes,
                            elapsed_ms: p.elapsed_ms,
                        },
                    );
                }
            },
        );

        match res {
            Ok(summary) => {
                let mode_str = if summary.mode == "delta" {
                    "delta"
                } else {
                    "rescan"
                };

                let vol_db_path = data_dir.join(format!("vol_{}.db", vol_id_str));
                let (_files, _dirs, _bytes) = match rusqlite::Connection::open(&vol_db_path) {
                    Ok(c) => {
                        let mut f = 0i64;
                        let mut d = 0i64;
                        let mut b = 0i64;
                        if let Ok(mut stmt) = c.prepare(
                            "SELECT count_files, count_dirs, total_bytes FROM tree_rollup WHERE id = 0",
                        ) {
                            let _ = stmt.query_row([], |row| {
                                f = row.get(0)?;
                                d = row.get(1)?;
                                b = row.get(2)?;
                                Ok(())
                            });
                        }
                        (f as u64, d as u64, b as u64)
                    }
                    Err(_) => (summary.files_touched, 0, 0),
                };

                let now_ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let _ = db.set_volume_scan_state(&norm_key, "complete", Some(now_ts));

                let dto = IndexRefreshDto {
                    mode: mode_str.to_string(),
                    applied: summary.files_touched,
                    duration_ms: summary.elapsed_ms,
                };

                let _ = app.emit(
                    "index://refreshed",
                    IndexRefreshedEvent {
                        volume: norm_key.clone(),
                        mode: dto.mode.clone(),
                        applied: dto.applied,
                        duration_ms: dto.duration_ms,
                    },
                );

                Ok(dto)
            }
            Err(err) => {
                let _ = app.emit(
                    "index://error",
                    IndexErrorEvent {
                        volume: norm_key.clone(),
                        backend: Some("usn".to_string()),
                        code: err.code().to_string(),
                        message: err.to_string(),
                    },
                );
                Err(err.to_string())
            }
        }
    })
    .await
    .map_err(|e| format!("E-IDX-006: index_refresh join failed: {}", e))?
}

#[tauri::command]
pub async fn index_scan_start(
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
    volume: String,
    backend: Option<String>,
) -> Result<String, String> {
    use tauri::Emitter;

    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    let data_dir = resolve_index_data_dir();
    let _ = storage_core::open_global(&data_dir).map_err(|e| e.to_string())?;
    let cancel_token = state.try_register(&norm_key).map_err(|e| e.to_string())?;
    let scans_arc = std::sync::Arc::clone(&state.scans);
    let helper_arc = std::sync::Arc::clone(&state.helper_session);

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ActiveScanGuard {
            scans: scans_arc,
            volume_key: norm_key.clone(),
        };

        let db = match storage_core::open_global(&data_dir) {
            Ok(d) => d,
            Err(err) => {
                let _ = app.emit(
                    "index://error",
                    IndexErrorEvent {
                        volume: norm_key,
                        backend: None,
                        code: err.code().to_string(),
                        message: err.to_string(),
                    },
                );
                return;
            }
        };

        if let Err(err) = clear_stale_running_state(&db, &norm_key) {
            let _ = app.emit(
                "index://error",
                IndexErrorEvent {
                    volume: norm_key,
                    backend: None,
                    code: err.code().to_string(),
                    message: err.to_string(),
                },
            );
            return;
        }

        let requested_mode = backend.unwrap_or_else(|| "auto".to_string()).to_lowercase();
        let use_mft = match requested_mode.as_str() {
            "mft" => true,
            "traversal" => false,
            _ => {
                storage_core::helper::is_fixed_ntfs(&norm_key)
                    && storage_core::helper::find_helper_exe().is_some()
            }
        };

        if use_mft {
            let mut helper_guard = helper_arc.lock().unwrap_or_else(|e| e.into_inner());
            let need_launch = match helper_guard.as_ref() {
                Some(s) => !s.is_alive(),
                None => true,
            };

            if need_launch {
                if let Some(helper_exe) = storage_core::helper::find_helper_exe() {
                    match storage_core::helper::HelperSession::launch_and_connect(&helper_exe) {
                        Ok(s) => *helper_guard = Some(s),
                        Err(err) => {
                            if requested_mode == "mft" {
                                let _ = app.emit(
                                    "index://error",
                                    IndexErrorEvent {
                                        volume: norm_key,
                                        backend: Some("mft".to_string()),
                                        code: err.code().to_string(),
                                        message: err.to_string(),
                                    },
                                );
                                return;
                            }
                        }
                    }
                } else if requested_mode == "mft" {
                    let _ = app.emit(
                        "index://error",
                        IndexErrorEvent {
                            volume: norm_key,
                            backend: Some("mft".to_string()),
                            code: "E-HLP-002".to_string(),
                            message: "Không tìm thấy elevated-helper.exe cạnh ứng dụng".to_string(),
                        },
                    );
                    return;
                }
            }

            if let Some(session) = helper_guard.as_mut() {
                if let Ok(rec) = db.ensure_volume_record(&norm_key, "ntfs") {
                    let vol_id_str = rec.id.to_string();
                    let emit_vol_mft = norm_key.clone();
                    let app_progress = app.clone();
                    let throttle_mft =
                        std::sync::Mutex::new(ProgressThrottle::new(INDEX_PROGRESS_MIN_INTERVAL));

                    let mft_started = std::time::Instant::now();
                    let mft_res = session.scan(&data_dir, &norm_key, &vol_id_str, &|p| {
                        let should_send = throttle_mft
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .should_emit(std::time::Instant::now());
                        if should_send {
                            let _ = app_progress.emit(
                                "index://progress",
                                IndexProgressEvent {
                                    volume: emit_vol_mft.clone(),
                                    backend: "mft".to_string(),
                                    files: p.files,
                                    dirs: p.dirs,
                                    bytes: p.bytes,
                                    elapsed_ms: p.elapsed_ms,
                                },
                            );
                        }
                    });

                    match mft_res {
                        Ok(payload) => {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            let _ = db.set_volume_scan_state(&norm_key, "complete", Some(now));
                            let _ = db.set_volume_backend_and_fs_kind(&norm_key, "mft", "ntfs");
                            let _ = app.emit(
                                "index://done",
                                IndexDoneEvent {
                                    volume: norm_key.clone(),
                                    backend: "mft".to_string(),
                                    files: payload.files.unwrap_or(0),
                                    dirs: payload.dirs.unwrap_or(0),
                                    bytes: payload.bytes.unwrap_or(0),
                                    errors: payload.errors.unwrap_or(0),
                                    elapsed_ms: mft_started.elapsed().as_millis() as u64,
                                },
                            );
                            return;
                        }
                        Err(storage_core::IndexError::ScanCancelled { .. }) => {
                            let _ = app.emit(
                                "index://error",
                                IndexErrorEvent {
                                    volume: norm_key,
                                    backend: Some("mft".to_string()),
                                    code: "E-IDX-005".to_string(),
                                    message: "Phiên quét MFT bị hủy bởi người dùng".to_string(),
                                },
                            );
                            return;
                        }
                        Err(err) => {
                            if requested_mode == "mft" {
                                let _ = app.emit(
                                    "index://error",
                                    IndexErrorEvent {
                                        volume: norm_key,
                                        backend: Some("mft".to_string()),
                                        code: err.code().to_string(),
                                        message: err.to_string(),
                                    },
                                );
                                return;
                            }
                            // Auto fallback continues below to traversal
                        }
                    }
                }
            } else if requested_mode == "mft" {
                let _ = app.emit(
                    "index://error",
                    IndexErrorEvent {
                        volume: norm_key,
                        backend: Some("mft".to_string()),
                        code: "E-HLP-001".to_string(),
                        message: "Không thể kết nối tới helper elevated qua Named Pipe".to_string(),
                    },
                );
                return;
            }
        }

        let bench_enabled = is_bench_enabled_from_env();
        let bench_log = if bench_enabled {
            bench_log_path_from_env()
        } else {
            None
        };
        let first_bench_sent = std::sync::atomic::AtomicBool::new(false);
        let throttle = std::sync::Mutex::new(ProgressThrottle::new(INDEX_PROGRESS_MIN_INTERVAL));
        let emit_vol = norm_key.clone();

        let res = storage_core::scan_volume(
            &db,
            &norm_key,
            storage_core::ScanOptions::default(),
            &cancel_token,
            &|p| {
                if bench_enabled
                    && !first_bench_sent.swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    write_bench_event(true, bench_log.as_deref(), "scan_first_progress", None);
                }
                let should_send = throttle
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .should_emit(std::time::Instant::now());
                if should_send {
                    let _ = app.emit(
                        "index://progress",
                        IndexProgressEvent {
                            volume: emit_vol.clone(),
                            backend: "traversal".to_string(),
                            files: p.files,
                            dirs: p.dirs,
                            bytes: p.bytes,
                            elapsed_ms: p.elapsed_ms,
                        },
                    );
                }
            },
        );

        match res {
            Ok(summary) => {
                if bench_enabled
                    && !first_bench_sent.swap(true, std::sync::atomic::Ordering::SeqCst)
                {
                    write_bench_event(true, bench_log.as_deref(), "scan_first_progress", None);
                }
                write_bench_index_scan_done(bench_enabled, bench_log.as_deref(), &summary);
                let _ = app.emit(
                    "index://done",
                    IndexDoneEvent {
                        volume: summary.volume_key,
                        backend: "traversal".to_string(),
                        files: summary.files,
                        dirs: summary.dirs,
                        bytes: summary.bytes,
                        errors: summary.errors,
                        elapsed_ms: summary.elapsed_ms,
                    },
                );
            }
            Err(err) => {
                let _ = app.emit(
                    "index://error",
                    IndexErrorEvent {
                        volume: norm_key,
                        backend: Some("traversal".to_string()),
                        code: err.code().to_string(),
                        message: err.to_string(),
                    },
                );
            }
        }
    });

    Ok("ok".to_string())
}

#[tauri::command]
pub async fn index_scan_cancel(
    state: tauri::State<'_, IndexRuntimeState>,
    volume: String,
) -> Result<String, String> {
    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    state.cancel(&norm_key);
    Ok("ok".to_string())
}

#[tauri::command]
pub async fn index_status(
    state: tauri::State<'_, IndexRuntimeState>,
    volume: String,
) -> Result<IndexStatusDto, String> {
    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    let running_now = state.is_running(&norm_key);
    let data_dir = resolve_index_data_dir();
    tauri::async_runtime::spawn_blocking(move || {
        query_index_status_in_dir(&data_dir, &norm_key, running_now)
    })
    .await
    .map_err(|e| format!("E-IDX-006: index_status join failed: {}", e))?
}

#[tauri::command]
pub async fn index_treemap(
    volume: String,
    dir_id: Option<i64>,
    max_nodes: Option<usize>,
) -> Result<Vec<storage_core::TreemapNode>, String> {
    let data_dir = resolve_index_data_dir();
    tauri::async_runtime::spawn_blocking(move || {
        query_treemap_in_dir(&data_dir, &volume, dir_id, max_nodes)
    })
    .await
    .map_err(|e| format!("E-IDX-006: index_treemap join failed: {}", e))?
}

#[tauri::command]
pub async fn index_top_files(
    volume: String,
    min_size: Option<i64>,
    limit: Option<usize>,
) -> Result<Vec<storage_core::FileHit>, String> {
    let data_dir = resolve_index_data_dir();
    tauri::async_runtime::spawn_blocking(move || {
        query_top_files_in_dir(&data_dir, &volume, min_size, limit)
    })
    .await
    .map_err(|e| format!("E-IDX-006: index_top_files join failed: {}", e))?
}

// -----------------------------------------------------------------------------
// S04 Action Engine Commands & DTOs
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct PlanItemDto {
    pub seq: u32,
    pub path: String,
    pub is_dir: bool,
    pub backend: String,
    pub size_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanTotalsDto {
    pub items: u32,
    pub files: u64,
    pub dirs: u64,
    pub bytes_moved: u64,
    pub bytes_reclaimable_on_purge: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanWarningDto {
    pub level: String,
    pub path: String,
    pub message: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanBlockedDto {
    pub path: String,
    pub reason: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanDto {
    pub plan_id: String,
    pub plan_hash: String,
    pub expires_at: i64,
    pub kind: String,
    pub volume_key: String,
    pub items: Vec<PlanItemDto>,
    pub totals: PlanTotalsDto,
    pub warnings: Vec<PlanWarningDto>,
    pub blocked: Vec<PlanBlockedDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchSummaryDto {
    pub batch_id: String,
    pub state: String,
    pub items_moved: u32,
    pub items_failed: u32,
    pub items_unverified: u32,
    pub bytes_moved: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UndoSummaryDto {
    pub batch_id: String,
    pub restored: u32,
    pub renamed: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchInfoDto {
    pub batch_id: String,
    pub created_at: i64,
    pub kind: String,
    pub volume_key: String,
    pub vault_path: String,
    pub state: String,
    pub totals: PlanTotalsDto,
    pub acl_hardened: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultItemDto {
    pub seq: u32,
    pub original_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PurgeSummaryDto {
    pub batch_id: String,
    pub purged_items: u32,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionProgressDto {
    pub batch_id: String,
    pub done: u32,
    pub total: u32,
    pub bytes_moved: u64,
}

#[tauri::command]
pub async fn action_plan(
    kind: String,
    paths: Vec<String>,
    policy: Option<String>,
) -> Result<PlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let batch_kind = match kind.as_str() {
            "dedupe" => storage_core::action::BatchKind::Dedupe,
            "devclean" => storage_core::action::BatchKind::Devclean,
            "other" => storage_core::action::BatchKind::Other,
            _ => storage_core::action::BatchKind::UserDelete,
        };

        let path_bufs: Vec<std::path::PathBuf> =
            paths.into_iter().map(std::path::PathBuf::from).collect();
        let req = storage_core::action::PlanRequest {
            kind: batch_kind,
            paths: path_bufs,
            policy,
            custom_base: None,
            preconditions: None,
        };

        let plan =
            storage_core::action::create_plan(req).map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok(convert_plan_to_dto(plan))
    })
    .await
    .map_err(|e| format!("E-QUA-001: join error: {e}"))?
}

#[tauri::command]
pub async fn action_execute(
    plan_id: String,
    plan_hash: String,
    confirm: bool,
    app: tauri::AppHandle,
) -> Result<BatchSummaryDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cancel = storage_core::CancelToken::new();
        let app_clone = app.clone();
        let on_progress = move |prog: storage_core::action::ActionProgress| {
            let _ = app_clone.emit(
                "action://progress",
                ActionProgressDto {
                    batch_id: prog.batch_id,
                    done: prog.done,
                    total: prog.total,
                    bytes_moved: prog.bytes_moved,
                },
            );
        };

        let summary = storage_core::action::execute_plan(
            &plan_id,
            &plan_hash,
            confirm,
            &cancel,
            None,
            Some(&on_progress),
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok(BatchSummaryDto {
            batch_id: summary.batch_id,
            state: format!("{:?}", summary.state).to_lowercase(),
            items_moved: summary.items_moved,
            items_failed: summary.items_failed,
            items_unverified: summary.items_unverified,
            bytes_moved: summary.bytes_moved,
        })
    })
    .await
    .map_err(|e| format!("E-QUA-004: join error: {e}"))?
}

#[tauri::command]
pub async fn action_undo(
    batch_id: String,
    item_seqs: Option<Vec<u32>>,
) -> Result<UndoSummaryDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let summary = storage_core::action::undo_batch(&batch_id, item_seqs.as_deref(), None)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok(UndoSummaryDto {
            batch_id: summary.batch_id,
            restored: summary.restored,
            renamed: summary.renamed,
            failed: summary.failed,
        })
    })
    .await
    .map_err(|e| format!("E-QUA-007: join error: {e}"))?
}

#[tauri::command]
pub async fn action_list_batches(volume: Option<String>) -> Result<Vec<BatchInfoDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let vault_roots = match volume.as_deref().map(str::trim) {
            Some(v) if !v.is_empty() && !v.eq_ignore_ascii_case("ALL") => {
                vec![storage_core::action::resolve_vault_root(v, None)
                    .map_err(|e| format!("{}: {}", e.code(), e))?]
            }
            _ => storage_core::action::discover_all_vault_roots(),
        };

        let mut batches = Vec::new();
        for vault_root in vault_roots {
            if let Ok(entries) = std::fs::read_dir(&vault_root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        let manifest_file = path.join("manifest.json");
                        if manifest_file.exists() {
                            if let Ok(m) = storage_core::action::BatchManifest::read_from_dir(&path)
                            {
                                batches.push(BatchInfoDto {
                                    batch_id: m.batch_id,
                                    created_at: m.created_at,
                                    kind: format!("{:?}", m.kind).to_lowercase(),
                                    volume_key: m.volume_key,
                                    vault_path: path.to_string_lossy().to_string(),
                                    state: format!("{:?}", m.state).to_lowercase(),
                                    totals: PlanTotalsDto {
                                        items: m.totals.items,
                                        files: m.totals.files,
                                        dirs: m.totals.dirs,
                                        bytes_moved: m.totals.bytes_moved,
                                        bytes_reclaimable_on_purge: m
                                            .totals
                                            .bytes_reclaimable_on_purge,
                                    },
                                    acl_hardened: m.acl_hardened,
                                });
                            }
                        }
                    }
                }
            }
        }

        // Sort latest batches first
        batches.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(batches)
    })
    .await
    .map_err(|e| format!("E-QUA-002: join error: {e}"))?
}

#[tauri::command]
pub async fn action_get_batch_items(batch_id: String) -> Result<Vec<VaultItemDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (_vault_root, batch_dir) = storage_core::action::find_batch_dir(&batch_id, None)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        let manifest = storage_core::action::BatchManifest::read_from_dir(&batch_dir)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        Ok(manifest
            .items
            .into_iter()
            .map(|it| VaultItemDto {
                seq: it.seq,
                original_path: it.original_path.to_string_lossy().to_string(),
                is_dir: it.is_dir,
                size_bytes: it.size_bytes,
                file_count: it.file_count,
                status: format!("{:?}", it.status).to_lowercase(),
            })
            .collect())
    })
    .await
    .map_err(|e| format!("E-QUA-002: join error: {e}"))?
}

#[tauri::command]
pub async fn action_purge(batch_id: String, confirm: bool) -> Result<PurgeSummaryDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let summary = storage_core::action::purge_batch(&batch_id, confirm, None)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok(PurgeSummaryDto {
            batch_id: summary.batch_id,
            purged_items: summary.purged_items,
            freed_bytes: summary.freed_bytes,
        })
    })
    .await
    .map_err(|e| format!("E-QUA-006: join error: {e}"))?
}

// ---------------------------------------------------------------------------
// S05: Deduplication Commands (dup_*)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DupRunSummaryDto {
    pub run_id: i64,
    pub volume_key: String,
    pub state: String,
    pub groups_count: u64,
    pub duplicate_files_count: u64,
    pub reclaimable_bytes: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DupProgressDto {
    pub run_id: i64,
    pub phase: String,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DupEstimateDto {
    pub run_id: i64,
    pub groups: usize,
    pub bytes_to_read: u64,
    pub eta_secs: u64,
}

fn convert_plan_to_dto(plan: storage_core::action::Plan) -> PlanDto {
    PlanDto {
        plan_id: plan.plan_id,
        plan_hash: plan.plan_hash,
        expires_at: plan.expires_at,
        kind: format!("{:?}", plan.kind).to_lowercase(),
        volume_key: plan.volume_key,
        items: plan
            .items
            .into_iter()
            .map(|i| PlanItemDto {
                seq: i.seq,
                path: i.path.to_string_lossy().to_string(),
                is_dir: i.is_dir,
                backend: match i.backend {
                    storage_core::action::ActionBackend::Vault => "vault".to_string(),
                    storage_core::action::ActionBackend::Recycle => "recycle".to_string(),
                },
                size_bytes: i.size_bytes,
                file_count: i.file_count,
            })
            .collect(),
        totals: PlanTotalsDto {
            items: plan.totals.items,
            files: plan.totals.files,
            dirs: plan.totals.dirs,
            bytes_moved: plan.totals.bytes_moved,
            bytes_reclaimable_on_purge: plan.totals.bytes_reclaimable_on_purge,
        },
        warnings: plan
            .warnings
            .into_iter()
            .map(|w| PlanWarningDto {
                level: match w.level {
                    storage_core::action::WarningLevel::Info => "info".to_string(),
                    storage_core::action::WarningLevel::Confirm => "confirm".to_string(),
                },
                path: w.path.to_string_lossy().to_string(),
                message: w.message,
                code: w.code,
            })
            .collect(),
        blocked: plan
            .blocked
            .into_iter()
            .map(|b| PlanBlockedDto {
                path: b.path.to_string_lossy().to_string(),
                reason: b.reason,
                code: b.code,
            })
            .collect(),
    }
}

fn find_hash_db_for_run(
    data_dir: &Path,
    run_id: i64,
) -> Result<(std::path::PathBuf, String, u32), String> {
    if let Ok(entries) = std::fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with("vol_") && name.ends_with(".hash.db") {
                    if let Ok(conn) = rusqlite::Connection::open(&path) {
                        let query_res: Result<String, _> = conn.query_row(
                            "SELECT volume_key FROM dup_run WHERE run_id = ?1 LIMIT 1;",
                            [run_id],
                            |row| row.get(0),
                        );
                        if let Ok(vol_key) = query_res {
                            let vol_id: u32 = name
                                .trim_start_matches("vol_")
                                .trim_end_matches(".hash.db")
                                .parse()
                                .unwrap_or(0);
                            return Ok((path, vol_key, vol_id));
                        }
                    }
                }
            }
        }
    }
    Err(format!(
        "E-DUP-004: Khong tim thay phien quet run_id {} trong co so du lieu",
        run_id
    ))
}

#[tauri::command]
pub async fn dup_scan_start(
    volume: String,
    min_size: Option<u64>,
    exclude: Option<Vec<String>>,
    keep_folders: Option<Vec<String>>,
    include_appdata: Option<bool>,
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<DupRunSummaryDto, String> {
    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    let data_dir = resolve_index_data_dir();

    let db = storage_core::open_global(&data_dir).map_err(|e| format!("E-DUP-004: {}", e))?;
    let rec = db
        .get_volume(&norm_key)
        .map_err(|e| format!("E-DUP-004: {}", e))?;
    let Some(rec) = rec else {
        return Err(format!(
            "E-DUP-004: Volume {} chua duoc tao chi muc",
            norm_key
        ));
    };
    if rec.scan_state != "complete" {
        return Err(format!(
            "E-DUP-004: Chi muc cua volume {} chua hoan tat (trang thai: {})",
            norm_key, rec.scan_state
        ));
    }

    let vol_id = rec.id;
    let vol_db_path = data_dir.join(format!("vol_{}.db", vol_id));
    let hash_db_path = data_dir.join(format!("vol_{}.hash.db", vol_id));

    let mut hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
        .map_err(|e| format!("E-DUP-004: {}", e))?;

    let opts = storage_core::dedupe::DupOptions {
        volume: norm_key.clone(),
        min_size: min_size.unwrap_or(1),
        exclude: exclude.unwrap_or_default(),
        keep_folders: keep_folders.unwrap_or_default(),
        include_appdata: include_appdata.unwrap_or(false),
        threads: 0,
    };
    let opts_json = serde_json::to_string(&opts).unwrap_or_else(|_| "{}".to_string());
    let run_id = storage_core::dedupe::create_dup_run(&hash_conn, &norm_key, &opts_json)
        .map_err(|e| format!("E-DUP-004: {}", e))?;

    let cancel_token = state.try_register_dup(run_id, &norm_key)?;
    let dup_scans_arc = std::sync::Arc::clone(&state.dup_scans);

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ActiveDupGuard {
            scans: dup_scans_arc,
            run_id,
        };

        let throttle =
            std::sync::Mutex::new(ProgressThrottle::new(std::time::Duration::from_millis(100)));
        let app_clone = app.clone();
        let on_progress = move |prog: storage_core::dedupe::DupProgress| {
            let should_send = throttle
                .lock()
                .unwrap()
                .should_emit(std::time::Instant::now())
                || prog.phase == "complete"
                || prog.phase == "tier2_estimate";
            if should_send {
                let _ = app_clone.emit(
                    "dup://progress",
                    DupProgressDto {
                        run_id: prog.run_id,
                        phase: prog.phase,
                        files_done: prog.files_done,
                        files_total: prog.files_total,
                        bytes_done: prog.bytes_done,
                        bytes_total: prog.bytes_total,
                        elapsed_ms: prog.elapsed_ms,
                    },
                );
            }
        };

        let vol_conn =
            rusqlite::Connection::open(&vol_db_path).map_err(|e| format!("E-DUP-004: {}", e))?;

        let outcome = storage_core::dedupe::run_dedupe_pipeline(
            &vol_conn,
            &mut hash_conn,
            &opts,
            run_id,
            false,
            &cancel_token,
            on_progress,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        match outcome {
            storage_core::dedupe::ScanOutcome::WaitingConfirm(est) => {
                let _ = app.emit(
                    "dup://estimate",
                    DupEstimateDto {
                        run_id,
                        groups: est.groups,
                        bytes_to_read: est.bytes_to_read,
                        eta_secs: est.eta_secs,
                    },
                );
                let _ = storage_core::dedupe::update_dup_run_state(
                    &hash_conn,
                    run_id,
                    "paused_estimate",
                    None,
                    0,
                );
                Ok(DupRunSummaryDto {
                    run_id,
                    volume_key: norm_key,
                    state: "paused_estimate".to_string(),
                    groups_count: est.groups as u64,
                    duplicate_files_count: 0,
                    reclaimable_bytes: est.bytes_to_read,
                    duration_ms: 0,
                })
            }
            storage_core::dedupe::ScanOutcome::Cancelled => Ok(DupRunSummaryDto {
                run_id,
                volume_key: norm_key,
                state: "cancelled".to_string(),
                groups_count: 0,
                duplicate_files_count: 0,
                reclaimable_bytes: 0,
                duration_ms: 0,
            }),
            storage_core::dedupe::ScanOutcome::Completed {
                run_id: res_id,
                total_groups,
                total_reclaimable,
            } => Ok(DupRunSummaryDto {
                run_id: res_id,
                volume_key: norm_key,
                state: "complete".to_string(),
                groups_count: total_groups as u64,
                duplicate_files_count: total_groups as u64 * 2, // upper bound
                reclaimable_bytes: total_reclaimable,
                duration_ms: 0,
            }),
        }
    })
    .await
    .map_err(|e| format!("E-DUP-004: join error: {e}"))?
}

#[tauri::command]
pub async fn dup_scan_cancel(
    run_id: i64,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<String, String> {
    state.cancel_dup(run_id);
    Ok("ok".to_string())
}

#[tauri::command]
pub async fn dup_scan_continue(
    run_id: i64,
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<DupRunSummaryDto, String> {
    let data_dir = resolve_index_data_dir();
    let (hash_db_path, norm_key, vol_id) = find_hash_db_for_run(&data_dir, run_id)?;
    let vol_db_path = data_dir.join(format!("vol_{}.db", vol_id));

    let mut hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
        .map_err(|e| format!("E-DUP-004: {}", e))?;

    let opts_json: String = hash_conn
        .query_row(
            "SELECT options_json FROM dup_run WHERE run_id = ?1;",
            [run_id],
            |row| row.get(0),
        )
        .map_err(|e| format!("E-DUP-004: cannot read run options: {}", e))?;
    let opts: storage_core::dedupe::DupOptions =
        serde_json::from_str(&opts_json).unwrap_or_default();

    let cancel_token = state.try_register_dup(run_id, &norm_key)?;
    let dup_scans_arc = std::sync::Arc::clone(&state.dup_scans);

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ActiveDupGuard {
            scans: dup_scans_arc,
            run_id,
        };

        let throttle =
            std::sync::Mutex::new(ProgressThrottle::new(std::time::Duration::from_millis(100)));
        let app_clone = app.clone();
        let on_progress = move |prog: storage_core::dedupe::DupProgress| {
            let should_send = throttle
                .lock()
                .unwrap()
                .should_emit(std::time::Instant::now())
                || prog.phase == "complete";
            if should_send {
                let _ = app_clone.emit(
                    "dup://progress",
                    DupProgressDto {
                        run_id: prog.run_id,
                        phase: prog.phase,
                        files_done: prog.files_done,
                        files_total: prog.files_total,
                        bytes_done: prog.bytes_done,
                        bytes_total: prog.bytes_total,
                        elapsed_ms: prog.elapsed_ms,
                    },
                );
            }
        };

        let vol_conn =
            rusqlite::Connection::open(&vol_db_path).map_err(|e| format!("E-DUP-004: {}", e))?;

        let outcome = storage_core::dedupe::run_dedupe_pipeline(
            &vol_conn,
            &mut hash_conn,
            &opts,
            run_id,
            true, // skip_estimate_gate = true
            &cancel_token,
            on_progress,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        match outcome {
            storage_core::dedupe::ScanOutcome::WaitingConfirm(_) => {
                Err("E-DUP-004: unexpected estimate confirmation on continue".to_string())
            }
            storage_core::dedupe::ScanOutcome::Cancelled => Ok(DupRunSummaryDto {
                run_id,
                volume_key: norm_key,
                state: "cancelled".to_string(),
                groups_count: 0,
                duplicate_files_count: 0,
                reclaimable_bytes: 0,
                duration_ms: 0,
            }),
            storage_core::dedupe::ScanOutcome::Completed {
                run_id: res_id,
                total_groups,
                total_reclaimable,
            } => Ok(DupRunSummaryDto {
                run_id: res_id,
                volume_key: norm_key,
                state: "complete".to_string(),
                groups_count: total_groups as u64,
                duplicate_files_count: total_groups as u64 * 2,
                reclaimable_bytes: total_reclaimable,
                duration_ms: 0,
            }),
        }
    })
    .await
    .map_err(|e| format!("E-DUP-004: join error: {e}"))?
}

#[tauri::command]
pub async fn dup_groups(
    run_id: i64,
    page: u32,
    page_size: u32,
    _sort: Option<String>,
) -> Result<Vec<storage_core::dedupe::DupGroupDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let (hash_db_path, _, _) = find_hash_db_for_run(&data_dir, run_id)?;
        let hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
            .map_err(|e| format!("E-DUP-004: {}", e))?;

        storage_core::dedupe::query_dup_groups_page(
            &hash_conn,
            run_id,
            page as usize,
            page_size as usize,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUP-004: join error: {e}"))?
}

#[tauri::command]
pub async fn dup_members(
    run_id: i64,
    group_id: i64,
) -> Result<Vec<storage_core::dedupe::DupMemberDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let (hash_db_path, _, _) = find_hash_db_for_run(&data_dir, run_id)?;
        let hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
            .map_err(|e| format!("E-DUP-004: {}", e))?;

        storage_core::dedupe::query_dup_members(&hash_conn, run_id, group_id as u32)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUP-004: join error: {e}"))?
}

#[tauri::command]
pub async fn dup_set_keep(
    run_id: i64,
    group_id: i64,
    keep_seqs: Vec<u32>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let (hash_db_path, _, _) = find_hash_db_for_run(&data_dir, run_id)?;
        let mut hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
            .map_err(|e| format!("E-DUP-004: {}", e))?;

        storage_core::dedupe::update_member_keep(
            &mut hash_conn,
            run_id,
            group_id as u32,
            &keep_seqs,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok("ok".to_string())
    })
    .await
    .map_err(|e| format!("E-DUP-001: join error: {e}"))?
}

#[tauri::command]
pub async fn dup_make_plan(run_id: i64, group_ids: Option<Vec<i64>>) -> Result<PlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let (hash_db_path, _, _) = find_hash_db_for_run(&data_dir, run_id)?;
        let hash_conn = storage_core::dedupe::open_hash_db(&hash_db_path)
            .map_err(|e| format!("E-DUP-004: {}", e))?;

        let groups =
            storage_core::dedupe::load_dup_groups_from_db(&hash_conn, run_id, group_ids.as_deref())
                .map_err(|e| format!("{}: {}", e.code(), e))?;

        let plan = storage_core::dedupe::build_dedupe_plan(&groups, None)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok(convert_plan_to_dto(plan))
    })
    .await
    .map_err(|e| format!("E-DUP-002: join error: {e}"))?
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DevProgressDto {
    pub run_id: i64,
    pub phase: String,
    pub projects_found: usize,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DevRunSummaryDto {
    pub run_id: i64,
    pub volume_key: String,
    pub projects_found: usize,
    pub cleanable_projects: usize,
    pub total_reclaimable_bytes: u64,
    pub state: String,
}

#[tauri::command]
pub async fn devclean_scan_start(
    volume: String,
    inactive_days: Option<u32>,
    include_active: Option<bool>,
    ecosystems: Option<Vec<String>>,
    check_git: Option<bool>,
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<DevRunSummaryDto, String> {
    let norm_key = storage_core::db::normalize_volume_key(&volume).map_err(|e| e.to_string())?;
    let data_dir = resolve_index_data_dir();

    let db = storage_core::open_global(&data_dir).map_err(|e| format!("E-DEV-001: {}", e))?;
    let rec = db
        .get_volume(&norm_key)
        .map_err(|e| format!("E-DEV-001: {}", e))?;
    let Some(rec) = rec else {
        return Err(format!(
            "E-DEV-001: Volume {} chua duoc tao chi muc",
            norm_key
        ));
    };
    if rec.scan_state != "complete" {
        return Err(format!(
            "E-DEV-001: Chi muc cua volume {} chua hoan tat (trang thai: {})",
            norm_key, rec.scan_state
        ));
    }

    let run_id = storage_core::devclean::allocate_run_id();
    let cancel_token = state.try_register_devclean(run_id, &norm_key)?;
    let dev_scans_arc = std::sync::Arc::clone(&state.dev_scans);

    let opts = storage_core::devclean::DevOptions {
        inactive_days: inactive_days.unwrap_or(90),
        ecosystems: ecosystems.unwrap_or_default(),
        include_active: include_active.unwrap_or(false),
        check_git: check_git.unwrap_or(true),
    };

    let norm_key_clone = norm_key.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ActiveDevCleanGuard {
            scans: dev_scans_arc,
            run_id,
        };

        let throttle =
            std::sync::Mutex::new(ProgressThrottle::new(std::time::Duration::from_millis(100)));
        let app_clone = app.clone();
        let on_progress = move |prog: storage_core::devclean::DevProgress| {
            let should_send = throttle
                .lock()
                .unwrap()
                .should_emit(std::time::Instant::now())
                || prog.phase == "complete";
            if should_send {
                let _ = app_clone.emit(
                    "devclean://progress",
                    DevProgressDto {
                        run_id: prog.run_id,
                        phase: prog.phase,
                        projects_found: prog.projects_found,
                        done: prog.done,
                        total: prog.total,
                    },
                );
            }
        };

        let res = storage_core::devclean::devclean_scan_with_run_id(
            run_id,
            &norm_key_clone,
            opts,
            &cancel_token,
            &on_progress,
        );

        match res {
            Ok(summary) => {
                let _ = app.emit(
                    "devclean://progress",
                    DevProgressDto {
                        run_id,
                        phase: "complete".to_string(),
                        projects_found: summary.projects_found,
                        done: summary.projects_found,
                        total: summary.projects_found,
                    },
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "devclean://progress",
                    DevProgressDto {
                        run_id,
                        phase: format!("error: {e}"),
                        projects_found: 0,
                        done: 0,
                        total: 0,
                    },
                );
            }
        }
    });

    Ok(DevRunSummaryDto {
        run_id,
        volume_key: norm_key,
        projects_found: 0,
        cleanable_projects: 0,
        total_reclaimable_bytes: 0,
        state: "running".to_string(),
    })
}

#[tauri::command]
pub async fn devclean_scan_cancel(
    run_id: i64,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<String, String> {
    state.cancel_devclean(run_id);
    Ok("ok".to_string())
}

#[tauri::command]
pub async fn devclean_projects(
    run_id: i64,
    page: Option<u32>,
    page_size: Option<u32>,
    sort: Option<storage_core::devclean::DevSort>,
) -> Result<Vec<storage_core::devclean::DevProject>, String> {
    storage_core::devclean::devclean_projects(
        run_id,
        page.unwrap_or(0),
        page_size.unwrap_or(20),
        sort.unwrap_or_default(),
    )
    .map_err(|e| format!("{}: {}", e.code(), e))
}

#[tauri::command]
pub async fn devclean_make_plan(
    run_id: i64,
    selection: Vec<storage_core::devclean::DevSelection>,
) -> Result<PlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let plan = storage_core::devclean::devclean_make_plan(run_id, &selection)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        Ok(convert_plan_to_dto(plan))
    })
    .await
    .map_err(|e| format!("E-DEV-003: join error: {e}"))?
}

#[tauri::command]
pub async fn wsl_list() -> Result<Vec<storage_core::wsl::WslDistro>, String> {
    storage_core::wsl::wsl_list().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wsl_analyze(id: String, consent: bool) -> Result<storage_core::wsl::WslUsage, String> {
    if !consent {
        return Err(
            "E-WSL-006: Yêu cầu sự đồng ý (consent = true) trước khi phân tích".to_string(),
        );
    }
    let cancel = storage_core::CancelToken::new();
    tauri::async_runtime::spawn_blocking(move || {
        let distros = storage_core::wsl::wsl_list().map_err(|e| e.to_string())?;
        let distro = distros
            .into_iter()
            .find(|d| d.id == id || d.name.eq_ignore_ascii_case(&id))
            .ok_or_else(|| format!("E-WSL-001: Không tìm thấy bản phân phối {}", id))?;

        if !std::path::Path::new(&distro.vhdx_path).exists() {
            return Err(format!(
                "E-WSL-002: Tệp đĩa ảo ext4.vhdx không tồn tại trên đĩa ({}). Bản phân phối '{}' là bản ghi mồ côi trong Windows Registry sau khi đã bị xóa hoặc di chuyển.",
                distro.vhdx_path, distro.name
            ));
        }

        storage_core::wsl::wsl_analyze(&distro.name, consent, &cancel).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn wsl_compact_plan(
    id: String,
    trim: Option<bool>,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<storage_core::wsl::WslPlan, String> {
    let distros = storage_core::wsl::wsl_list().map_err(|e| e.to_string())?;
    let distro = distros
        .into_iter()
        .find(|d| d.id == id || d.name == id)
        .ok_or_else(|| format!("E-WSL-001: Không tìm thấy bản phân phối {}", id))?;

    let plan = storage_core::wsl::wsl_compact_plan(
        &distro,
        None,
        storage_core::wsl::CompactOptions {
            trim: trim.unwrap_or(true),
        },
        None,
    )
    .map_err(|e| e.to_string())?;

    state
        .wsl_plans
        .lock()
        .unwrap()
        .insert(plan.plan_id.clone(), plan.clone());

    Ok(plan)
}

#[tauri::command]
pub async fn wsl_compact_execute(
    app: tauri::AppHandle,
    plan_id: String,
    plan_hash: String,
    confirm: bool,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<storage_core::wsl::WslResult, String> {
    let plan = {
        let guard = state.wsl_plans.lock().unwrap();
        guard.get(&plan_id).cloned()
    };

    let plan = plan.ok_or_else(|| {
        "E-QUA-005: Kế hoạch không tồn tại trong bộ nhớ hoặc đã hết hạn".to_string()
    })?;

    tauri::async_runtime::spawn_blocking(move || {
        let on_prog = |p: storage_core::wsl::WslProgress| {
            let _ = app.emit("wsl://progress", &p);
        };
        storage_core::wsl::wsl_compact_execute(
            &plan,
            &plan_hash,
            storage_core::wsl::Confirm(confirm),
            &on_prog,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn wsl_convert_nonsparse(id: String, confirm: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        storage_core::wsl::wsl_convert_nonsparse(&id, storage_core::wsl::Confirm(confirm))
            .map(|_| "ok".to_string())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

// ==========================================
// STARTUP & SERVICES COMMANDS (S08)
// ==========================================

#[tauri::command]
pub async fn startup_list() -> Result<Vec<storage_core::startup::StartupItemDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            let provider = storage_core::startup::Win32RegistryProvider::new();
            storage_core::startup::list_startup_items(&provider).map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            let provider = storage_core::startup::MemoryRegistryProvider::new();
            storage_core::startup::list_startup_items(&provider).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn startup_set_enabled(
    item_id: String,
    enabled: bool,
    expected_state: String,
) -> Result<storage_core::startup::StartupChangeDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let expected = match expected_state.to_lowercase().as_str() {
            "enabled" => storage_core::startup::ItemState::Enabled,
            "disabled" => storage_core::startup::ItemState::Disabled,
            _ => storage_core::startup::ItemState::Unknown,
        };

        let app_dir = storage_core::data_dir();
        let history_path = app_dir.join("startup-history.json");

        #[cfg(windows)]
        {
            let provider = storage_core::startup::Win32RegistryProvider::new();
            storage_core::startup::startup_set_enabled(
                &provider,
                &history_path,
                &item_id,
                enabled,
                expected,
            )
            .map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            let provider = storage_core::startup::MemoryRegistryProvider::new();
            storage_core::startup::startup_set_enabled(
                &provider,
                &history_path,
                &item_id,
                enabled,
                expected,
            )
            .map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn startup_history(
    limit: Option<usize>,
) -> Result<Vec<storage_core::startup::StartupChangeDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app_dir = storage_core::data_dir();
        let history_path = app_dir.join("startup-history.json");
        storage_core::startup::startup_history(&history_path, limit).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn startup_undo(change_id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app_dir = storage_core::data_dir();
        let history_path = app_dir.join("startup-history.json");

        #[cfg(windows)]
        {
            let provider = storage_core::startup::Win32RegistryProvider::new();
            storage_core::startup::startup_undo(&provider, &history_path, &change_id)
                .map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            let provider = storage_core::startup::MemoryRegistryProvider::new();
            storage_core::startup::startup_undo(&provider, &history_path, &change_id)
                .map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn services_list() -> Result<Vec<storage_core::startup::ServiceItemDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        storage_core::startup::services_list().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

#[tauri::command]
pub async fn tasks_list() -> Result<Vec<storage_core::startup::TaskItemDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        storage_core::startup::tasks_list().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Join error: {e}"))?
}

// -----------------------------------------------------------------------------
// S05b: Cross-Volume Deduplication Commands (dupx_*)
// -----------------------------------------------------------------------------

#[tauri::command]
pub async fn dupx_volumes() -> Result<Vec<storage_core::dedupe_cross::VolumeInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let provider = storage_core::dedupe_cross::Win32VolumeProvider::new(data_dir);
        use storage_core::dedupe_cross::VolumeProvider;
        provider
            .list_volumes()
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_scan_start(
    volumes: Vec<String>,
    min_size: Option<u64>,
    exclude: Option<Vec<String>>,
    keep_folders: Option<Vec<String>>,
    prefer_volumes: Option<Vec<String>>,
    include_removable: Option<bool>,
    threads: Option<usize>,
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<storage_core::dedupe_cross::DupxRunSummary, String> {
    let cancel_token = state.try_register_dupx(0)?;
    let dupx_scans_arc = std::sync::Arc::clone(&state.dupx_scans);

    tauri::async_runtime::spawn_blocking(move || {
        let throttle =
            std::sync::Mutex::new(ProgressThrottle::new(std::time::Duration::from_millis(100)));
        let app_clone = app.clone();
        let scans_for_prog = std::sync::Arc::clone(&dupx_scans_arc);
        let cancel_for_prog = cancel_token.clone();
        let active_run_id = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let active_run_id_clone = std::sync::Arc::clone(&active_run_id);

        let on_progress = move |prog: storage_core::dedupe_cross::DupxProgress| {
            let r_id = prog.run_id;
            if active_run_id_clone.load(std::sync::atomic::Ordering::SeqCst) == 0 && r_id > 0 {
                active_run_id_clone.store(r_id, std::sync::atomic::Ordering::SeqCst);
                let mut guard = scans_for_prog.lock().unwrap_or_else(|e| e.into_inner());
                guard.insert(r_id, cancel_for_prog.clone());
            }

            let should_send = throttle
                .lock()
                .unwrap()
                .should_emit(std::time::Instant::now())
                || prog.phase == "complete";
            if should_send {
                let _ = app_clone.emit("dupx://progress", prog);
            }
        };

        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let provider = storage_core::dedupe_cross::Win32VolumeProvider::new(data_dir.clone());

        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8);
        let resolved_threads = match threads {
            Some(0) | None => default_threads,
            Some(t) => t,
        };

        let opts = storage_core::dedupe_cross::DupxOptions {
            min_size: min_size.unwrap_or(1024),
            exclude: exclude.unwrap_or_default(),
            keep_folders: keep_folders.unwrap_or_default(),
            prefer_volumes: prefer_volumes.unwrap_or_default(),
            include_removable: include_removable.unwrap_or(false),
            threads: resolved_threads,
        };

        let res = storage_core::dedupe_cross::dupx_scan(
            &cross_db_path,
            &provider,
            &volumes,
            opts,
            &data_dir,
            &cancel_token,
            Some(&on_progress),
        );

        // Cleanup active registration
        {
            let mut guard = dupx_scans_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&0);
            let r = active_run_id.load(std::sync::atomic::Ordering::SeqCst);
            if r > 0 {
                guard.remove(&r);
            }
        }

        match res {
            Ok(summary) => Ok(summary),
            Err(storage_core::error::DupxError::Cancelled) => {
                let r = active_run_id.load(std::sync::atomic::Ordering::SeqCst);
                Ok(storage_core::dedupe_cross::DupxRunSummary {
                    run_id: r,
                    volumes_scanned: volumes,
                    groups_found: 0,
                    members_found: 0,
                    reclaimable_bytes: 0,
                    bytes_hashed: 0,
                    needs_choice_groups: 0,
                    state: "cancelled".to_string(),
                })
            }
            Err(e) => Err(format!("{}: {}", e.code(), e)),
        }
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_scan_cancel(
    run_id: i64,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<String, String> {
    state.cancel_dupx(run_id);
    Ok("ok".to_string())
}

#[tauri::command]
pub async fn dupx_scan_continue(
    run_id: i64,
    app: tauri::AppHandle,
    state: tauri::State<'_, IndexRuntimeState>,
) -> Result<storage_core::dedupe_cross::DupxRunSummary, String> {
    let data_dir = resolve_index_data_dir();
    let cross_db_path = data_dir.join("dup_cross.db");
    let (params_json, volumes): (String, Vec<String>) = {
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        let p: String = conn
            .query_row(
                "SELECT params FROM dupx_run WHERE run_id = ?1;",
                rusqlite::params![run_id],
                |r| r.get(0),
            )
            .map_err(|e| format!("E-DUPX-005: run {} not found: {}", run_id, e))?;

        let mut vols = Vec::new();
        let mut stmt = conn
            .prepare("SELECT volume_key FROM dupx_volume WHERE run_id = ?1;")
            .map_err(|e| format!("E-DUPX-005: {}", e))?;
        let rows = stmt
            .query_map(rusqlite::params![run_id], |r| r.get::<_, String>(0))
            .map_err(|e| format!("E-DUPX-005: {}", e))?;
        for r in rows.flatten() {
            vols.push(r);
        }
        (p, vols)
    };

    let opts: storage_core::dedupe_cross::DupxOptions =
        serde_json::from_str(&params_json).unwrap_or_default();

    dupx_scan_start(
        volumes,
        Some(opts.min_size),
        Some(opts.exclude),
        Some(opts.keep_folders),
        Some(opts.prefer_volumes),
        Some(opts.include_removable),
        Some(opts.threads),
        app,
        state,
    )
    .await
}

#[tauri::command]
pub async fn dupx_groups(
    run_id: i64,
    offset: usize,
    limit: usize,
    sort: Option<String>,
) -> Result<Vec<storage_core::dedupe_cross::DupxGroupDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        let dupx_sort = match sort.as_deref() {
            Some("size_desc") => storage_core::dedupe_cross::DupxSort::SizeDesc,
            Some("members_desc") => storage_core::dedupe_cross::DupxSort::MembersDesc,
            _ => storage_core::dedupe_cross::DupxSort::ReclaimableDesc,
        };

        storage_core::dedupe_cross::query_dupx_groups_page(&conn, run_id, offset, limit, dupx_sort)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_latest_run() -> Result<Option<storage_core::dedupe_cross::DupxRunSummary>, String>
{
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        if !cross_db_path.exists() {
            return Ok(None);
        }
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        storage_core::dedupe_cross::get_latest_dupx_run(&conn)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_members(
    run_id: i64,
    group_id: i64,
) -> Result<Vec<storage_core::dedupe_cross::DupxMemberDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        storage_core::dedupe_cross::query_dupx_members(&conn, run_id, group_id)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_set_keep(
    run_id: i64,
    group_id: i64,
    keep_seqs: Vec<u32>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if keep_seqs.is_empty() {
            return Err("E-DUP-001: Không được phép xóa hết tất cả các bản sao (phải giữ lại ít nhất 1 bản)".to_string());
        }
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        storage_core::dedupe_cross::dupx_set_keep(&conn, run_id, group_id, &keep_seqs)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok("ok".to_string())
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_set_prefer_volumes(run_id: i64, prefer: Vec<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        let mut removable_set = std::collections::HashSet::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT volume_key FROM dupx_volume WHERE run_id = ?1 AND drive_kind = 'removable';",
        ) {
            if let Ok(rows) = stmt.query_map([run_id], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    removable_set.insert(r.to_uppercase());
                }
            }
        }

        storage_core::dedupe_cross::apply_and_persist_run_rules(
            &conn,
            run_id,
            &prefer,
            &[],
            &removable_set,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        Ok("ok".to_string())
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_make_plans(
    run_id: i64,
    group_ids: Option<Vec<i64>>,
) -> Result<Vec<PlanDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        let provider = storage_core::dedupe_cross::Win32VolumeProvider::new(data_dir);

        let plans = storage_core::dedupe_cross::dupx_make_plans(
            &conn,
            &provider,
            run_id,
            group_ids.as_deref(),
            None,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))?;

        let mut dtos = Vec::new();
        for plan in plans {
            dtos.push(convert_plan_to_dto(plan));
        }
        dtos.sort_by(|a, b| a.volume_key.cmp(&b.volume_key));
        Ok(dtos)
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn orphan_scan(
    opts: storage_core::orphan::OrphanScanOpts,
) -> Result<storage_core::orphan::OrphanScanSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cancel = storage_core::CancelToken::new();
        storage_core::orphan::scan_orphan_files(opts, &cancel, None)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-ORPH-001: join error: {e}"))?
}

#[tauri::command]
pub async fn orphan_delete(
    items: Vec<storage_core::orphan::OrphanFile>,
    min_age_secs: Option<u64>,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app_dir = storage_core::data_dir();
        let audit_db = app_dir.join("orphan_audit.db");
        let min_age = min_age_secs.unwrap_or(3600);
        let mut count = 0;
        for item in items {
            if storage_core::orphan::safe_delete_orphan_file(&item, &audit_db, min_age).is_ok() {
                count += 1;
            }
        }
        Ok(count)
    })
    .await
    .map_err(|e| format!("E-ORPH-TRASH: join error: {e}"))?
}

#[tauri::command]
pub async fn orphan_audit_history(
    limit: Option<usize>,
) -> Result<Vec<storage_core::orphan::OrphanAuditRecord>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app_dir = storage_core::data_dir();
        let audit_db = app_dir.join("orphan_audit.db");
        storage_core::orphan::query_orphan_audit(&audit_db, limit.unwrap_or(50))
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-ORPH-DB: join error: {e}"))?
}

// ==========================================
// S10 Browser Cache Cleaner Tauri Commands
// ==========================================

#[tauri::command]
pub async fn browser_scan() -> Result<Vec<storage_core::BrowserInfo>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let paths = storage_core::SystemBrowserPaths;
        storage_core::browser_scan(&paths, None).map_err(|e| format!("{}: {}", e.error_code(), e))
    })
    .await
    .map_err(|e| format!("E-BRW-002: join error: {e}"))?
}

#[tauri::command]
pub async fn browser_running(family: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let fam = match family.to_lowercase().as_str() {
            "chrome" => storage_core::BrowserFamily::Chrome,
            "edge" => storage_core::BrowserFamily::Edge,
            "brave" => storage_core::BrowserFamily::Brave,
            "firefox" => storage_core::BrowserFamily::Firefox,
            _ => return Err(format!("E-BRW-002: Unknown browser family: {}", family)),
        };
        storage_core::browser_running(fam).map_err(|e| format!("{}: {}", e.error_code(), e))
    })
    .await
    .map_err(|e| format!("E-BRW-001: join error: {e}"))?
}

#[derive(serde::Deserialize)]
pub struct BrowserSelectionDto {
    pub family: String,
    pub profile: String,
    pub rel_paths: Vec<String>,
}

#[tauri::command]
pub async fn browser_make_plan(
    selection: Vec<BrowserSelectionDto>,
    mode: Option<String>,
) -> Result<PlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let clean_mode = match mode.as_deref() {
            Some("vault") => storage_core::CleanMode::Vault,
            _ => storage_core::CleanMode::PurgeNow,
        };

        let mut core_selections = Vec::new();
        for s in selection {
            let fam = match s.family.to_lowercase().as_str() {
                "chrome" => storage_core::BrowserFamily::Chrome,
                "edge" => storage_core::BrowserFamily::Edge,
                "brave" => storage_core::BrowserFamily::Brave,
                "firefox" => storage_core::BrowserFamily::Firefox,
                _ => return Err(format!("E-BRW-002: Unknown browser family: {}", s.family)),
            };
            core_selections.push(storage_core::BrowserSelection {
                family: fam,
                profile: s.profile,
                rel_paths: s.rel_paths,
            });
        }

        let paths = storage_core::SystemBrowserPaths;
        let plan = storage_core::browser_make_plan(&paths, &core_selections, clean_mode)
            .map_err(|e| format!("{}: {}", e.error_code(), e))?;

        Ok(convert_plan_to_dto(plan))
    })
    .await
    .map_err(|e| format!("E-BRW-004: join error: {e}"))?
}

// ==========================================
// S05b Folder-Level Deduplication Commands
// ==========================================

#[tauri::command]
pub async fn dupx_scan_folders(
    run_id: i64,
    prefer_volumes: Option<Vec<String>>,
) -> Result<Vec<storage_core::dedupe_cross::DupxFolderGroup>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        let prefs = prefer_volumes.unwrap_or_default();
        storage_core::dedupe_cross::query_dupx_duplicate_folders(&conn, run_id, &prefs)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_make_folder_plans(delete_paths: Vec<String>) -> Result<Vec<PlanDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let plans = storage_core::dedupe_cross::dupx_make_folder_plans(&delete_paths, None)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        Ok(plans.into_iter().map(convert_plan_to_dto).collect())
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

#[tauri::command]
pub async fn dupx_prune_deleted_folders(
    run_id: i64,
    deleted_paths: Vec<String>,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_index_data_dir();
        let cross_db_path = data_dir.join("dup_cross.db");
        let mut conn = storage_core::dedupe_cross::open_cross_db(&cross_db_path)
            .map_err(|e| format!("{}: {}", e.code(), e))?;

        storage_core::dedupe_cross::dupx_prune_deleted_folders(&mut conn, run_id, &deleted_paths)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-DUPX-005: join error: {e}"))?
}

// ==========================================
// S11 Deep Uninstaller Commands (uninstall_*, leftovers_*)
// ==========================================

#[tauri::command]
pub async fn uninstall_list(
    include_hidden: Option<bool>,
) -> Result<Vec<storage_core::uninstall::InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let reg = storage_core::uninstall::Win32UninstallRegistryProvider;
        storage_core::uninstall::uninstall_list(&reg, None, include_hidden.unwrap_or(false))
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-UNI-002: join error: {e}"))?
}

#[tauri::command]
pub async fn uninstall_plan(
    app_id: String,
    silent: Option<bool>,
) -> Result<storage_core::uninstall::UninstallPlan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let reg = storage_core::uninstall::Win32UninstallRegistryProvider;
        storage_core::uninstall::uninstall_plan(&reg, &app_id, silent.unwrap_or(false))
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-UNI-002: join error: {e}"))?
}

#[tauri::command]
pub async fn uninstall_run(
    plan_id: String,
    plan_hash: String,
    confirm: bool,
    app_id: String,
    app: tauri::AppHandle,
) -> Result<storage_core::uninstall::UninstallResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app_clone = app.clone();
        let app_id_clone = app_id.clone();
        let on_state = move |state: storage_core::uninstall::UninstallState| {
            let _ = app_clone.emit(
                "uninstall://state",
                serde_json::json!({
                    "app_id": app_id_clone,
                    "state": state,
                }),
            );
        };

        storage_core::uninstall::uninstall_run(
            &plan_id,
            &plan_hash,
            storage_core::uninstall::Confirm(confirm),
            &on_state,
        )
        .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-UNI-004: join error: {e}"))?
}

#[tauri::command]
pub async fn leftovers_scan(app_id: String) -> Result<storage_core::uninstall::Leftovers, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let reg = storage_core::uninstall::Win32UninstallRegistryProvider;
        storage_core::uninstall::leftovers_scan(&reg, &app_id, None)
            .map_err(|e| format!("{}: {}", e.code(), e))
    })
    .await
    .map_err(|e| format!("E-UNI-006: join error: {e}"))?
}

#[tauri::command]
pub async fn leftovers_make_plan(
    selection: Vec<storage_core::uninstall::LeftoverSelection>,
    mode: Option<String>,
) -> Result<PlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let m = match mode.as_deref() {
            Some("purge_install_dir") => storage_core::uninstall::LeftoverMode::PurgeInstallDir,
            _ => storage_core::uninstall::LeftoverMode::Vault,
        };
        let plan = storage_core::uninstall::leftovers_make_plan(&selection, m)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        Ok(convert_plan_to_dto(plan))
    })
    .await
    .map_err(|e| format!("E-UNI-006: join error: {e}"))?
}

#[tauri::command]
pub async fn uninstall_history(
    limit: Option<usize>,
) -> Result<Vec<storage_core::uninstall::UninstallHistoryRecord>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = storage_core::data_dir();
        let mut items = storage_core::uninstall::read_uninstall_history(&dir)
            .map_err(|e| format!("{}: {}", e.code(), e))?;
        if let Some(lim) = limit {
            items.truncate(lim);
        }
        Ok(items)
    })
    .await
    .map_err(|e| format!("E-UNI-002: join error: {e}"))?
}

#[cfg(test)]
mod s01_command_tests {
    use super::*;

    struct MemSource {
        dirs: Vec<storage_core::writer::DirRecordInput>,
        entries: Vec<storage_core::writer::EntryRecordInput>,
    }

    impl storage_core::ScanSource for MemSource {
        fn run(
            &self,
            sink: &dyn storage_core::writer::IndexSink,
            _opts: &storage_core::ScanOptions,
            cancel: &storage_core::CancelToken,
            on_progress: &dyn Fn(storage_core::Progress),
        ) -> Result<storage_core::scan::ScanCounters, storage_core::IndexError> {
            if cancel.is_cancelled() {
                return Err(storage_core::IndexError::ScanCancelled {
                    volume_key: "C:".to_string(),
                });
            }
            let batch = storage_core::writer::ScanBatch {
                dirs: self.dirs.clone(),
                entries: self.entries.clone(),
            };
            sink.send_batch(batch)?;
            on_progress(storage_core::Progress {
                files: self.entries.len() as u64,
                dirs: self.dirs.len() as u64,
                bytes: self.entries.iter().map(|e| e.size as u64).sum(),
                errors: 0,
                elapsed_ms: 5,
            });
            Ok(storage_core::scan::ScanCounters {
                files: self.entries.len() as u64,
                dirs: self.dirs.len() as u64,
                bytes: self.entries.iter().map(|e| e.size as u64).sum(),
                errors: 0,
            })
        }
    }

    #[test]
    fn s01_t07_runtime_state_rejects_duplicate_and_allows_cancel() {
        let state = IndexRuntimeState::default();
        let tok = state.try_register("C:").expect("first register succeeds");
        assert!(state.is_running("C:"));
        let dup = state
            .try_register("C:")
            .expect_err("second register must fail with E-IDX-003");
        assert_eq!(dup.code(), "E-IDX-003");
        state.cancel("C:");
        assert!(tok.is_cancelled());
        state.finish("C:");
        assert!(!state.is_running("C:"));
        state.cancel("C:");
    }

    #[test]
    fn s01_t07_progress_throttle_respects_100ms_window() {
        let mut t = ProgressThrottle::new(std::time::Duration::from_millis(100));
        let base = std::time::Instant::now();
        assert!(t.should_emit(base));
        assert!(!t.should_emit(base + std::time::Duration::from_millis(50)));
        assert!(!t.should_emit(base + std::time::Duration::from_millis(99)));
        assert!(t.should_emit(base + std::time::Duration::from_millis(100)));
    }

    #[test]
    fn s01_t07_command_queries_return_e_idx_007_until_indexed_then_serve_data() {
        let dir = std::env::temp_dir().join(format!("myoffice_s01_t07_cmd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let status_none = query_index_status_in_dir(&dir, "C:", false).expect("status query ok");
        assert_eq!(status_none.scan_state, "none");
        let tm_err = query_treemap_in_dir(&dir, "C:", None, None).unwrap_err();
        assert!(tm_err.starts_with("E-IDX-007"), "got {}", tm_err);

        let db = storage_core::open_global(&dir).expect("open global");
        let src = MemSource {
            dirs: vec![
                storage_core::writer::DirRecordInput {
                    id: 1,
                    parent_id: 0,
                    name: "C:".to_string(),
                    path: "C:\\".to_string(),
                    depth: 0,
                    modified_at: 100,
                    flags: 0,
                    file_id: None,
                },
                storage_core::writer::DirRecordInput {
                    id: 2,
                    parent_id: 1,
                    name: "Data".to_string(),
                    path: "C:\\Data".to_string(),
                    depth: 1,
                    modified_at: 100,
                    flags: 0,
                    file_id: None,
                },
            ],
            entries: vec![storage_core::writer::EntryRecordInput {
                dir_id: 2,
                name: "big.bin".to_string(),
                size: 2_000_000,
                created_at: 100,
                modified_at: 100,
                ext: Some("bin".to_string()),
                kind: "other",
                flags: 0,
                file_id: None,
                nlink: 1,
            }],
        };
        let cancel = storage_core::CancelToken::new();
        storage_core::scan_volume_with_source(
            &db,
            "C:",
            &src,
            storage_core::ScanOptions::default(),
            &cancel,
            &|_| {},
        )
        .expect("scan_volume succeeds");

        let status_ok = query_index_status_in_dir(&dir, "C:", false).expect("status ok");
        assert_eq!(status_ok.scan_state, "complete");
        assert_eq!(status_ok.files, 1);
        assert_eq!(status_ok.bytes, 2_000_000);

        let tm = query_treemap_in_dir(&dir, "C:", None, Some(300)).expect("treemap ok");
        assert_eq!(tm.len(), 1);
        assert_eq!(tm[0].name, "Data");
        assert!(tm[0].is_dir);

        let hits = query_top_files_in_dir(&dir, "C:", None, Some(10)).expect("top_files ok");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "big.bin");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s02_t06_fast_scan_availability_and_backend_contracts() {
        let bad = check_fast_scan_available("off", "Z:").expect("dto returned");
        assert!(!bad.available);
        assert!(bad.reason.is_some());
        assert_eq!(bad.helper_state, "off");

        let invalid = check_fast_scan_available("off", "invalid_vol");
        assert!(invalid.is_err());
    }
}

#[cfg(test)]
mod s00_bench_tests {
    use super::*;

    #[test]
    fn s00_ac_03_disabled_creates_no_log_file() {
        let dir =
            std::env::temp_dir().join(format!("myoffice_s00_ac03_off_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log_file = dir.join("bench_off.jsonl");

        write_bench_event(false, Some(&log_file), "app_ready", None);
        write_bench_scan_done(
            false,
            Some(&log_file),
            crate::core::scanner::walker::BenchScanStats {
                entries_files: 10,
                entries_dirs: 2,
                bytes_total: 1024,
                errors_count: 0,
            },
        );

        assert!(
            !log_file.exists(),
            "disabled bench must never create a log file"
        );
        assert!(
            !dir.exists(),
            "disabled bench must never create parent dirs"
        );
    }

    #[test]
    fn s00_ac_03_enabled_writes_sanitized_json_lines() {
        let dir = std::env::temp_dir().join(format!("myoffice_s00_ac03_on_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log_file = dir.join("bench_on.jsonl");

        write_bench_event(true, Some(&log_file), "app_ready", None);
        write_bench_event(
            true,
            Some(&log_file),
            "scan_requested",
            Some(r"C:\Users\secret\Desktop"),
        );
        write_bench_scan_done(
            true,
            Some(&log_file),
            crate::core::scanner::walker::BenchScanStats {
                entries_files: 42,
                entries_dirs: 5,
                bytes_total: 8192,
                errors_count: 1,
            },
        );

        let content = std::fs::read_to_string(&log_file).expect("bench log should exist");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("\"event\":\"app_ready\""));
        assert!(lines[1].contains("\"target\":\"C:\""));
        assert!(
            !lines[1].contains("secret"),
            "must strip path beyond drive letter"
        );
        assert!(lines[2].contains("\"entries_files\":42"));
        assert!(lines[2].contains("\"errors_count\":1"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s04_ac_13_action_commands_and_backend_contracts() {
        tauri::async_runtime::block_on(async {
            let dir =
                std::env::temp_dir().join(format!("myoffice_s04_ac13_cmd_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();

            let dummy_file = dir.join("clean_me.tmp");
            std::fs::write(&dummy_file, b"test content").unwrap();

            // 1. action_plan
            let plan_dto = action_plan(
                "user_delete".to_string(),
                vec![dummy_file.to_string_lossy().to_string()],
                Some("vault".to_string()),
            )
            .await
            .unwrap();

            assert_eq!(plan_dto.items.len(), 1);
            assert_eq!(plan_dto.totals.items, 1);
            assert_eq!(plan_dto.totals.bytes_moved, 12);

            // 2. action_undo with non-existent batch fails gracefully
            let undo_err = action_undo("non_existent_batch_id".to_string(), None).await;
            assert!(undo_err.is_err());

            // 3. action_purge without confirm fails
            let purge_err = action_purge("dummy_batch".to_string(), false).await;
            assert!(purge_err.is_err());

            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    #[test]
    fn s05_ac_15_dedupe_commands_and_contracts() {
        tauri::async_runtime::block_on(async {
            let state = IndexRuntimeState::default();
            let tok1 = state.try_register_dup(1, "C:").expect("register dup 1");
            assert!(!tok1.is_cancelled());

            // AC-03: Thử đăng ký phiên thứ 2 trên cùng volume C: phải bị từ chối E-DUP-003
            let dup_err = state.try_register_dup(2, "C:").unwrap_err();
            assert!(dup_err.contains("E-DUP-003"), "got {}", dup_err);

            // Test cancel
            assert!(state.cancel_dup(1));
            assert!(tok1.is_cancelled());

            // Sau khi cancel_dup xong hoặc drop guard, volume được giải phóng
            {
                let mut guard = state.dup_scans.lock().unwrap();
                guard.remove(&1);
            }
            let tok2 = state.try_register_dup(2, "C:").expect("register dup 2");
            assert!(!tok2.is_cancelled());
        });
    }

    #[test]
    fn s07_ac_14_wsl_commands_contract() {
        tauri::async_runtime::block_on(async {
            // 1. wsl_analyze requires consent (E-WSL-006)
            let analyze_err = wsl_analyze("Ubuntu".to_string(), false).await;
            assert!(analyze_err.is_err());
            assert!(analyze_err.unwrap_err().contains("E-WSL-006"));

            // 2. wsl_convert_nonsparse requires confirm (E-QUA-006)
            let convert_err = wsl_convert_nonsparse("Ubuntu".to_string(), false).await;
            assert!(convert_err.is_err());
            assert!(convert_err.unwrap_err().contains("E-QUA-006"));

            // 3. wsl_list contract: either succeeds or returns E-WSL-001 if no WSL/restricted
            let list_res = wsl_list().await;
            match list_res {
                Ok(_) => {}
                Err(e) => {
                    assert!(e.contains("E-WSL-001"), "expected E-WSL-001, got {}", e);
                }
            }
        });
    }

    #[test]
    fn s05b_ac_12_dupx_commands_contract() {
        tauri::async_runtime::block_on(async {
            let state = IndexRuntimeState::default();
            let tok1 = state.try_register_dupx(1).expect("register dupx 1");
            assert!(!tok1.is_cancelled());

            // Thử đăng ký lần 2 khi đang chạy -> bị từ chối E-DUPX-005
            let dupx_err = state.try_register_dupx(2).unwrap_err();
            assert!(dupx_err.contains("E-DUPX-005"), "got {}", dupx_err);

            // Cancel
            assert!(state.cancel_dupx(1));
            assert!(tok1.is_cancelled());

            // dupx_set_keep cấm xóa hết E-DUP-001
            let keep_err = dupx_set_keep(1, 1, vec![]).await.unwrap_err();
            assert!(keep_err.contains("E-DUP-001"), "got {}", keep_err);
        });
    }
}
