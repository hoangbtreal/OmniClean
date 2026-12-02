//! Uninstall plan creation, execution via `ShellExecuteExW`, and completion monitoring (`S11-AC-05`, `S11-AC-06`, `S11-AC-07`)

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::error::UninstallError;
use super::history::record_uninstall_history;
use super::list::{check_blocked_reason, check_warn_messages, is_dangerous_root};
use super::parse::parse_uninstall_command;
use super::provider::{compute_app_id, UninstallRegistryProvider};
use super::types::{
    Confirm, RawUninstallEntry, RegHiveScope, UninstallHistoryRecord, UninstallPlan,
    UninstallResult, UninstallState,
};
use crate::appdata::data_dir;

pub const UNINSTALL_PLAN_TTL_SECS: i64 = 600; // 10 minutes
pub const DEFAULT_UNINSTALL_WAIT_SECS: u64 = 1800; // 30 minutes

#[derive(Debug, Clone)]
pub struct StoredUninstallPlan {
    pub plan: UninstallPlan,
    pub scope: RegHiveScope,
    pub key_name: String,
    pub raw_entry: RawUninstallEntry,
}

static UNINSTALL_PLANS: LazyLock<Mutex<HashMap<String, StoredUninstallPlan>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Store snapshot of uninstalled app info so leftovers_scan can still use it after the Uninstall key disappears
static UNINSTALLED_APP_CACHE: LazyLock<Mutex<HashMap<String, RawUninstallEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn compute_plan_hash(
    plan_id: &str,
    app_id: &str,
    exe: &str,
    args: &str,
    expires_at: i64,
) -> String {
    let mut h = blake3::Hasher::new();
    h.update(plan_id.as_bytes());
    h.update(b"|");
    h.update(app_id.as_bytes());
    h.update(b"|");
    h.update(exe.as_bytes());
    h.update(b"|");
    h.update(args.as_bytes());
    h.update(b"|");
    h.update(&expires_at.to_le_bytes());
    h.finalize().to_hex()[..32].to_string()
}

/// Create an uninstall plan for a selected application (`S11-AC-04`)
pub fn uninstall_plan(
    reg: &dyn UninstallRegistryProvider,
    app_id: &str,
    silent: bool,
) -> Result<UninstallPlan, UninstallError> {
    let entries = reg.list_uninstall_entries()?;
    let entry = entries
        .into_iter()
        .find(|e| compute_app_id(e.scope, &e.key_name) == app_id)
        .ok_or_else(|| UninstallError::UnparseableCommand {
            detail: format!("Không tìm thấy ứng dụng có mã {}", app_id),
        })?;

    if entry.system_component {
        return Err(UninstallError::BlockedApp {
            reason: "Thành phần hệ thống Windows (SystemComponent = 1), không cho phép gỡ"
                .to_string(),
        });
    }
    if let Some(reason) = check_blocked_reason(&entry) {
        return Err(UninstallError::BlockedApp { reason });
    }

    let parsed = parse_uninstall_command(
        entry.windows_installer,
        &entry.key_name,
        &entry.uninstall_string,
        &entry.quiet_uninstall_string,
        silent,
    )?;

    let mut warnings = check_warn_messages(&entry);
    warnings.extend(parsed.warnings);
    warnings.push("Lưu ý: Thao tác gỡ cài đặt ứng dụng không thể hoàn tác.".to_string());

    let now = now_unix_secs();
    let expires_at = now + UNINSTALL_PLAN_TTL_SECS;
    let plan_id = format!(
        "uplan_{}_{}",
        app_id,
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let plan_hash = compute_plan_hash(&plan_id, app_id, &parsed.exe, &parsed.args, expires_at);

    let clean_loc = entry
        .install_location
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .to_string();

    let plan = UninstallPlan {
        plan_id: plan_id.clone(),
        plan_hash,
        expires_at,
        app_id: app_id.to_string(),
        app_name: entry.display_name.clone(),
        app_version: entry.display_version.clone(),
        app_publisher: entry.publisher.clone(),
        install_location: clean_loc,
        exe: parsed.exe,
        args: parsed.args,
        full_command: parsed.full_command,
        silent,
        warnings,
        blocked_reason: None,
    };

    // Cache app metadata for post-uninstall leftovers scanning
    {
        let mut cache = UNINSTALLED_APP_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cache.insert(app_id.to_string(), entry.clone());
    }

    {
        let mut store = UNINSTALL_PLANS.lock().unwrap_or_else(|e| e.into_inner());
        store.insert(
            plan_id,
            StoredUninstallPlan {
                plan: plan.clone(),
                scope: entry.scope,
                key_name: entry.key_name.clone(),
                raw_entry: entry,
            },
        );
    }

    Ok(plan)
}

/// Retrieve cached metadata of an app (remembered before uninstall removed its Registry key)
pub fn get_cached_app_metadata(app_id: &str) -> Option<RawUninstallEntry> {
    UNINSTALLED_APP_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(app_id)
        .cloned()
}

/// Cache metadata explicitly (useful for tests or manual confirm flow)
pub fn cache_app_metadata(app_id: &str, entry: RawUninstallEntry) {
    UNINSTALLED_APP_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(app_id.to_string(), entry);
}

/// Execute the planned uninstaller via `ShellExecuteExW` and monitor completion
pub fn uninstall_run_with<L>(
    reg: &dyn UninstallRegistryProvider,
    plan_id: &str,
    plan_hash: &str,
    confirm: Confirm,
    on_state: &dyn Fn(UninstallState),
    launcher: L,
) -> Result<UninstallResult, UninstallError>
where
    L: Fn(&str, &str) -> Result<(), UninstallError>,
{
    if !confirm.0 {
        return Err(UninstallError::PlanInvalidOrExpired);
    }

    let stored = {
        let mut store = UNINSTALL_PLANS.lock().unwrap_or_else(|e| e.into_inner());
        store
            .remove(plan_id)
            .ok_or(UninstallError::PlanInvalidOrExpired)?
    };

    let now = now_unix_secs();
    if now > stored.plan.expires_at || stored.plan.plan_hash != plan_hash {
        return Err(UninstallError::PlanInvalidOrExpired);
    }

    // Re-verify executable still exists right before launching
    if !Path::new(&stored.plan.exe).is_file() {
        let err = UninstallError::LaunchFailed {
            detail: format!("Tệp thực thi không còn tồn tại: {}", stored.plan.exe),
        };
        record_history_entry(
            &stored.plan,
            UninstallState::FailedToStart,
            &err.to_string(),
        );
        on_state(UninstallState::FailedToStart);
        return Err(err);
    }

    on_state(UninstallState::Launching);

    if let Err(e) = launcher(&stored.plan.exe, &stored.plan.args) {
        record_history_entry(&stored.plan, UninstallState::FailedToStart, &e.to_string());
        on_state(UninstallState::FailedToStart);
        return Err(e);
    }

    on_state(UninstallState::Waiting);

    // Check if Uninstall key disappeared
    let still_exists = reg
        .key_exists(stored.scope, &stored.key_name)
        .unwrap_or(true);

    if !still_exists {
        on_state(UninstallState::Done);
        record_history_entry(
            &stored.plan,
            UninstallState::Done,
            "Gỡ cài đặt hoàn tất (khóa Uninstall đã biến mất). Không thể hoàn tác gỡ cài đặt.",
        );
        Ok(UninstallResult {
            app_id: stored.plan.app_id,
            state: UninstallState::Done,
            key_removed: true,
            message:
                "Ứng dụng đã được gỡ cài đặt hoàn tất. Bạn có thể quét tàn dư tệp ngay bây giờ."
                    .to_string(),
        })
    } else {
        on_state(UninstallState::NotCompleted);
        record_history_entry(
            &stored.plan,
            UninstallState::NotCompleted,
            "Khóa Uninstall vẫn còn sau khi trình gỡ thoát.",
        );
        Err(UninstallError::NotCompleted)
    }
}

fn record_history_entry(plan: &UninstallPlan, result: UninstallState, note: &str) {
    let dir = data_dir();
    let rec = UninstallHistoryRecord {
        id: plan.plan_id.clone(),
        timestamp: now_unix_secs(),
        app_name: plan.app_name.clone(),
        version: plan.app_version.clone(),
        publisher: plan.app_publisher.clone(),
        full_command: plan.full_command.clone(),
        result,
        note: note.to_string(),
    };
    let _ = record_uninstall_history(&dir, rec);
}

/// Production `uninstall_run` using real `Win32UninstallRegistryProvider` and `ShellExecuteExW`
pub fn uninstall_run(
    plan_id: &str,
    plan_hash: &str,
    confirm: Confirm,
    on_state: &dyn Fn(UninstallState),
) -> Result<UninstallResult, UninstallError> {
    let reg = super::provider::Win32UninstallRegistryProvider;
    uninstall_run_with(&reg, plan_id, plan_hash, confirm, on_state, |exe, args| {
        launch_via_shell_execute_ex(exe, args, DEFAULT_UNINSTALL_WAIT_SECS)
    })
}

#[cfg(windows)]
fn launch_via_shell_execute_ex(
    exe: &str,
    args: &str,
    wait_secs: u64,
) -> Result<(), UninstallError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let w_verb: Vec<u16> = "open\0".encode_utf16().collect();
    let w_file: Vec<u16> = exe.encode_utf16().chain(Some(0)).collect();
    let w_params: Vec<u16> = args.encode_utf16().chain(Some(0)).collect();

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(w_verb.as_ptr()),
        lpFile: PCWSTR(w_file.as_ptr()),
        lpParameters: if args.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(w_params.as_ptr())
        },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe {
        ShellExecuteExW(&mut sei).map_err(|e| UninstallError::LaunchFailed {
            detail: format!("ShellExecuteExW thất bại (hoặc bị từ chối UAC): {}", e),
        })?;

        if !sei.hProcess.is_invalid() {
            let wait_ms = (wait_secs.min(3600) * 1000) as u32;
            let wait_res = WaitForSingleObject(sei.hProcess, wait_ms);
            let _ = CloseHandle(sei.hProcess);
            if wait_res != WAIT_OBJECT_0 {
                // Timed out waiting; do NOT terminate uninstaller process!
                // Simply stop waiting and let key check decide state.
            }
        }
    }

    // Small grace period for Inno Setup / child uninstaller spawned before parent exits
    std::thread::sleep(Duration::from_millis(400));

    let _ = is_dangerous_root(Path::new(exe)); // suppress unused warning if needed
    Ok(())
}

#[cfg(not(windows))]
fn launch_via_shell_execute_ex(
    _exe: &str,
    _args: &str,
    _wait_secs: u64,
) -> Result<(), UninstallError> {
    Err(UninstallError::LaunchFailed {
        detail: "ShellExecuteExW chỉ hỗ trợ trên Windows".to_string(),
    })
}
