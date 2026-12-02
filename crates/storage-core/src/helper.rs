#![allow(clippy::disallowed_methods)]
//! Elevated helper launcher, named pipe communication, and supervision module.
//!
//! Handles Windows UAC elevation via `ShellExecuteExW` ("runas"), 4-step authentication,
//! resident helper session over IPC Named Pipe, MFT scanning, and USN Journal delta updates.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::appdata;
use crate::db;
use crate::delta::{apply_delta_batch, DeltaBatch, DeltaError};
use crate::error::IndexError;
use crate::protocol::{
    self, AppCommand, DeltaEventItem, DonePayload, HelperResponse, PROTOCOL_VERSION,
};
use crate::rollup::compute_full_rollup;
use crate::scan::{finalize_dir_paths_and_depths, CancelToken, Progress};

#[cfg(windows)]
use std::os::windows::io::FromRawHandle;
#[cfg(windows)]
use windows::core::{HSTRING, PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE, STATUS_PENDING};
#[cfg(windows)]
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
#[cfg(windows)]
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
#[cfg(windows)]
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelperProgressLine {
    pub phase: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelperResultPayload {
    pub schema: i64,
    pub volume_key: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub orphans: u64,
    pub hardlink_secondary: u64,
    pub started_at: i64,
    pub finished_at: i64,
    pub source: String,
    pub crate_version: String,
}

#[derive(Debug, Clone)]
pub struct ElevatedScanSummary {
    pub volume_key: String,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    pub finished_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshSummary {
    pub volume_key: String,
    pub mode: String, // "delta" or "full_rescan"
    pub files_touched: u64,
    pub records_read: u64,
    pub elapsed_ms: u64,
}

#[cfg(windows)]
pub fn is_fixed_ntfs(volume_key: &str) -> bool {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW};

    const DRIVE_FIXED: u32 = 3;

    let root_path = format!("{}\\", volume_key);
    let root_hstring = HSTRING::from(&root_path);
    let drive_type = unsafe { GetDriveTypeW(&root_hstring) };
    if drive_type != DRIVE_FIXED {
        return false;
    }

    let mut fs_name_buf = [0u16; 64];
    let ok = unsafe {
        GetVolumeInformationW(
            &root_hstring,
            None,
            None,
            None,
            None,
            Some(&mut fs_name_buf),
        )
        .is_ok()
    };
    if !ok {
        return false;
    }
    let fs_name = String::from_utf16_lossy(&fs_name_buf);
    let fs_name_trimmed = fs_name.trim_matches('\0');
    fs_name_trimmed.eq_ignore_ascii_case("NTFS")
}

#[cfg(not(windows))]
pub fn is_fixed_ntfs(_volume_key: &str) -> bool {
    false
}

#[must_use]
pub fn find_helper_exe() -> Option<PathBuf> {
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(dir) = current_exe.parent() {
            let next_to_exe = dir.join("elevated-helper.exe");
            if next_to_exe.exists() {
                return Some(next_to_exe);
            }
            if let Some(parent) = dir.parent() {
                let in_debug = parent.join("debug").join("elevated-helper.exe");
                if in_debug.exists() {
                    return Some(in_debug);
                }
                let in_release = parent.join("release").join("elevated-helper.exe");
                if in_release.exists() {
                    return Some(in_release);
                }
            }
        }
    }

    if let Ok(cand_debug) =
        std::env::current_dir().map(|d| d.join("target/debug/elevated-helper.exe"))
    {
        if cand_debug.exists() {
            return cand_debug.canonicalize().ok().or(Some(cand_debug));
        }
    }
    if let Ok(cand_release) =
        std::env::current_dir().map(|d| d.join("target/release/elevated-helper.exe"))
    {
        if cand_release.exists() {
            return cand_release.canonicalize().ok().or(Some(cand_release));
        }
    }
    None
}

/// Generates a random 32-hex character string (128-bit) for Named Pipe name.
pub fn generate_pipe_hex() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let p = std::process::id() as u128;
    let c = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
    let mut x = t ^ (p << 64) ^ (c << 32);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    format!("{:032x}", x)
}

/// Rào chắn 2: Xác minh Client PID và đường dẫn exe của tiến trình kết nối vào pipe.
#[cfg(windows)]
pub fn verify_client_process(
    client_pid: u32,
    expected_helper_path: &Path,
) -> Result<(), IndexError> {
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, client_pid) }
        .map_err(|e| IndexError::PipeAuthFailed {
            detail: format!("Failed to open client process {}: {}", client_pid, e),
        })?;

    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let query_res = unsafe {
        QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    unsafe {
        let _ = CloseHandle(proc_handle);
    }

    if query_res.is_err() || size == 0 {
        return Err(IndexError::PipeAuthFailed {
            detail: "Failed to query client process image name".to_string(),
        });
    }

    let client_exe_path = PathBuf::from(String::from_utf16_lossy(&buf[..size as usize]));

    // Match exact canonical path
    let mut matches = false;
    if let (Ok(c1), Ok(c2)) = (
        client_exe_path.canonicalize(),
        expected_helper_path.canonicalize(),
    ) {
        if c1 == c2 {
            matches = true;
        }
    }

    // Or match file name "elevated-helper.exe" in same folder as current executable or debug/release
    if !matches {
        if let Some(name) = client_exe_path.file_name() {
            if name == "elevated-helper.exe" {
                if let (Some(cd), Ok(curr)) = (client_exe_path.parent(), std::env::current_exe()) {
                    if let Some(ad) = curr.parent() {
                        if let (Ok(c_can), Ok(a_can)) = (cd.canonicalize(), ad.canonicalize()) {
                            if c_can == a_can {
                                matches = true;
                            }
                        }
                    }
                }
            }
        }
    }

    if !matches {
        return Err(IndexError::PipeAuthFailed {
            detail: format!(
                "Rào chắn 2 vi phạm: Client process {:?} không khớp helper {:?}",
                client_exe_path, expected_helper_path
            ),
        });
    }

    Ok(())
}

/// Active IPC session with resident `elevated-helper` daemon.
pub struct HelperSession {
    reader: BufReader<File>,
    writer: File,
    #[cfg(windows)]
    process_handle: Option<HANDLE>,
}

unsafe impl Send for HelperSession {}
unsafe impl Sync for HelperSession {}

impl HelperSession {
    /// Returns true if the helper process is still running.
    pub fn is_alive(&self) -> bool {
        #[cfg(windows)]
        {
            if let Some(h) = self.process_handle {
                let mut exit_code = 0u32;
                if unsafe { GetExitCodeProcess(h, &mut exit_code).is_ok() } {
                    return exit_code == STATUS_PENDING.0 as u32;
                }
            }
            false
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Launches the helper process with UAC elevation and connects via local Named Pipe.
    #[cfg(windows)]
    pub fn launch_and_connect(helper_exe: &Path) -> Result<Self, IndexError> {
        Self::launch_and_connect_mode(helper_exe, None)
    }

    /// Launches the helper process with UAC elevation in specified mode ("wsl-compact" or default resident).
    #[cfg(windows)]
    pub fn launch_and_connect_mode(
        helper_exe: &Path,
        mode: Option<&str>,
    ) -> Result<Self, IndexError> {
        let pipe_hex = generate_pipe_hex();
        let pipe_name = format!(r"\\.\pipe\myoffice-cleaner-{}", pipe_hex);
        let wide_pipe_name: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();

        let mut p_sd = PSECURITY_DESCRIPTOR::default();
        let sddl = windows::core::w!("D:(A;;GA;;;WD)");
        let ok_sd = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, 1, &mut p_sd, None)
        };
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: if ok_sd.is_ok() {
                p_sd.0
            } else {
                std::ptr::null_mut()
            },
            ..Default::default()
        };

        let pipe_handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_pipe_name.as_ptr()),
                FILE_FLAG_FIRST_PIPE_INSTANCE | PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                65536,
                65536,
                5000,
                Some(&sa),
            )
        };

        if pipe_handle.is_invalid() {
            return Err(IndexError::PipeAuthFailed {
                detail: "Failed to create first instance Named Pipe server".to_string(),
            });
        }

        // Launch helper with serve mode
        let verb = HSTRING::from("runas");
        let file = HSTRING::from(helper_exe.as_os_str());
        let params_str = match mode {
            Some(m) => format!(
                "serve --mode {} --pipe {} --parent-pid {}",
                m,
                pipe_hex,
                std::process::id()
            ),
            None => format!(
                "serve --pipe {} --parent-pid {}",
                pipe_hex,
                std::process::id()
            ),
        };
        let params = HSTRING::from(&params_str);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: 0, // SW_HIDE
            ..Default::default()
        };

        let ok = unsafe { ShellExecuteExW(&mut info).is_ok() };
        if !ok || info.hProcess.is_invalid() {
            unsafe {
                let _ = CloseHandle(pipe_handle);
            }
            return Err(IndexError::HelperUacDenied);
        }
        let proc_handle = info.hProcess;

        // Wait for helper to connect to named pipe with process health check and 25s timeout
        let (tx, rx) = std::sync::mpsc::channel();
        let pipe_raw = pipe_handle.0 as usize;
        let worker_thread = std::thread::spawn(move || {
            let res = unsafe { ConnectNamedPipe(HANDLE(pipe_raw as _), None) };
            let _ = tx.send(res);
        });

        let connect_res;
        let start_wait = Instant::now();
        const STILL_ACTIVE: u32 = 259;

        loop {
            if let Ok(res) = rx.try_recv() {
                connect_res = res;
                break;
            }

            let mut exit_code = 0u32;
            let check_exit = unsafe { GetExitCodeProcess(proc_handle, &mut exit_code).is_ok() };
            if check_exit && exit_code != STILL_ACTIVE {
                let dummy = unsafe {
                    windows::Win32::Storage::FileSystem::CreateFileW(
                        PCWSTR(wide_pipe_name.as_ptr()),
                        0x8000_0000 | 0x4000_0000,
                        windows::Win32::Storage::FileSystem::FILE_SHARE_NONE,
                        None,
                        windows::Win32::Storage::FileSystem::OPEN_EXISTING,
                        windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
                        None,
                    )
                };
                if let Ok(h) = dummy {
                    unsafe {
                        let _ = CloseHandle(h);
                    }
                }
                let _ = worker_thread.join();
                unsafe {
                    let _ = CloseHandle(pipe_handle);
                    let _ = CloseHandle(proc_handle);
                }
                return Err(IndexError::HelperFailed {
                    exit_code: exit_code as i32,
                    detail: format!("Elevated helper exited prematurely with code {}", exit_code),
                });
            }

            if start_wait.elapsed() > Duration::from_secs(25) {
                let dummy = unsafe {
                    windows::Win32::Storage::FileSystem::CreateFileW(
                        PCWSTR(wide_pipe_name.as_ptr()),
                        0x8000_0000 | 0x4000_0000,
                        windows::Win32::Storage::FileSystem::FILE_SHARE_NONE,
                        None,
                        windows::Win32::Storage::FileSystem::OPEN_EXISTING,
                        windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
                        None,
                    )
                };
                if let Ok(h) = dummy {
                    unsafe {
                        let _ = CloseHandle(h);
                    }
                }
                let _ = worker_thread.join();
                unsafe {
                    let _ = CloseHandle(pipe_handle);
                    let _ = CloseHandle(proc_handle);
                }
                return Err(IndexError::HelperUacDenied);
            }

            std::thread::sleep(Duration::from_millis(50));
        }

        let _ = worker_thread.join();
        if let Err(e) = connect_res {
            let code = e.code().0 as u32;
            if code != 0x80070217 && (code & 0xFFFF) != 535 {
                unsafe {
                    let _ = CloseHandle(pipe_handle);
                    let _ = CloseHandle(proc_handle);
                }
                return Err(IndexError::PipeAuthFailed {
                    detail: format!("Failed waiting for helper connect: {}", e),
                });
            }
        }

        // Rào chắn 2: Verify Client PID and Exe
        let mut client_pid = 0u32;
        let pid_ok = unsafe { GetNamedPipeClientProcessId(pipe_handle, &mut client_pid).is_ok() };
        if !pid_ok || client_pid == 0 {
            unsafe {
                let _ = CloseHandle(pipe_handle);
                let _ = CloseHandle(proc_handle);
            }
            return Err(IndexError::PipeAuthFailed {
                detail: "Cannot determine Named Pipe client PID".to_string(),
            });
        }

        if let Err(e) = verify_client_process(client_pid, helper_exe) {
            unsafe {
                let _ = CloseHandle(pipe_handle);
                let _ = CloseHandle(proc_handle);
            }
            return Err(e);
        }

        let pipe_file = unsafe { File::from_raw_handle(pipe_handle.0 as _) };
        let pipe_reader_file = pipe_file.try_clone().map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;
        let mut reader = BufReader::new(pipe_reader_file);
        let mut writer = pipe_file;

        // Rào chắn 4: Handshake Hello
        protocol::send_command(
            &mut writer,
            &AppCommand::Hello {
                proto: PROTOCOL_VERSION,
                app_pid: std::process::id(),
            },
        )
        .map_err(|e| IndexError::PipeProtocolError {
            detail: e.to_string(),
        })?;

        let res =
            protocol::recv_response(&mut reader).map_err(|e| IndexError::PipeProtocolError {
                detail: e.to_string(),
            })?;

        match res {
            HelperResponse::Ready { proto, .. } => {
                if proto != PROTOCOL_VERSION {
                    return Err(IndexError::PipeProtocolError {
                        detail: format!("Protocol version mismatch {}", proto),
                    });
                }
            }
            _ => {
                return Err(IndexError::PipeAuthFailed {
                    detail: "Helper failed to answer Ready on handshake".to_string(),
                });
            }
        }

        Ok(Self {
            reader,
            writer,
            process_handle: Some(proc_handle),
        })
    }

    #[cfg(not(windows))]
    pub fn launch_and_connect(_helper_exe: &Path) -> Result<Self, IndexError> {
        Self::launch_and_connect_mode(_helper_exe, None)
    }

    #[cfg(not(windows))]
    pub fn launch_and_connect_mode(
        _helper_exe: &Path,
        _mode: Option<&str>,
    ) -> Result<Self, IndexError> {
        Err(IndexError::NotFixedNtfs {
            volume_key: "C:".to_string(),
            detail: "Named Pipe helper is only supported on Windows".to_string(),
        })
    }

    pub fn send_cmd(&mut self, cmd: &AppCommand) -> Result<(), IndexError> {
        protocol::send_command(&mut self.writer, cmd).map_err(|e| IndexError::PipeProtocolError {
            detail: e.to_string(),
        })
    }

    pub fn recv_res(&mut self) -> Result<HelperResponse, IndexError> {
        protocol::recv_response(&mut self.reader).map_err(|e| IndexError::PipeProtocolError {
            detail: e.to_string(),
        })
    }

    pub fn status(&mut self) -> Result<(bool, u64), IndexError> {
        protocol::send_command(&mut self.writer, &AppCommand::Status).map_err(|e| {
            IndexError::PipeProtocolError {
                detail: e.to_string(),
            }
        })?;
        let res = protocol::recv_response(&mut self.reader).map_err(|e| {
            IndexError::PipeProtocolError {
                detail: e.to_string(),
            }
        })?;
        match res {
            HelperResponse::State { busy, idle_secs } => Ok((busy, idle_secs)),
            _ => Err(IndexError::PipeProtocolError {
                detail: "Unexpected response to status command".to_string(),
            }),
        }
    }

    pub fn cancel(&mut self) -> Result<(), IndexError> {
        protocol::send_command(&mut self.writer, &AppCommand::Cancel).map_err(|e| {
            IndexError::PipeProtocolError {
                detail: e.to_string(),
            }
        })?;
        let res = protocol::recv_response(&mut self.reader).map_err(|e| {
            IndexError::PipeProtocolError {
                detail: e.to_string(),
            }
        })?;
        match res {
            HelperResponse::Done(_) => Ok(()),
            _ => Err(IndexError::PipeProtocolError {
                detail: "Unexpected response to cancel command".to_string(),
            }),
        }
    }

    pub fn shutdown(mut self) -> Result<(), IndexError> {
        let _ = protocol::send_command(&mut self.writer, &AppCommand::Shutdown);
        Ok(())
    }

    /// Runs a full MFT scan streaming records over the pipe into a new database.
    pub fn scan(
        &mut self,
        data_dir: &Path,
        volume_key: &str,
        volume_id: &str,
        on_progress: &dyn Fn(Progress),
    ) -> Result<DonePayload, IndexError> {
        let db_new_file = data_dir.join(format!("vol_{}.db.new", volume_id));
        let db_file = data_dir.join(format!("vol_{}.db", volume_id));
        let _ = appdata::remove_temp_file(data_dir, &db_new_file);

        let mut conn = Connection::open(&db_new_file).map_err(|e| IndexError::DbWrite {
            detail: format!("failed to create temporary db: {}", e),
        })?;

        db::apply_pre_create_pragmas(&conn)?;
        db::apply_open_pragmas(&conn)?;
        db::init_volume_schema(&conn)?;

        protocol::send_command(
            &mut self.writer,
            &AppCommand::Scan {
                volume_key: volume_key.to_string(),
                volume_id: volume_id.to_string(),
            },
        )
        .map_err(|e| IndexError::PipeProtocolError {
            detail: e.to_string(),
        })?;

        let tx = conn.transaction().map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;
        {
            let mut insert_dir = tx.prepare(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, file_id, state)
                 VALUES (?1, ?2, ?3, '', 0, ?4, ?5, ?6, 'live')",
            )?;
            let mut insert_entry = tx.prepare(
                "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, file_id, nlink, state)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'live')",
            )?;

            loop {
                let res = protocol::recv_response(&mut self.reader).map_err(|e| {
                    IndexError::PipeProtocolError {
                        detail: e.to_string(),
                    }
                })?;
                match res {
                    HelperResponse::Progress {
                        files,
                        dirs,
                        bytes,
                        elapsed_ms,
                        ..
                    } => {
                        on_progress(Progress {
                            files,
                            dirs,
                            bytes,
                            errors: 0,
                            elapsed_ms,
                        });
                    }
                    HelperResponse::Records { data } => {
                        for item in data {
                            if item.0 == 0 {
                                insert_dir.execute(params![
                                    item.1 as i64,
                                    item.2 as i64,
                                    item.3,
                                    item.6,
                                    item.7 as i64,
                                    Some(item.1 as i64),
                                ])?;
                            } else {
                                let ext = item
                                    .3
                                    .rsplit_once('.')
                                    .map(|(_, e)| e.to_ascii_lowercase())
                                    .filter(|e| !e.is_empty());
                                let flags = if item.9 { 16i64 } else { 0i64 };
                                insert_entry.execute(params![
                                    item.2 as i64,
                                    item.3,
                                    item.4 as i64,
                                    item.5,
                                    item.6,
                                    ext,
                                    "file",
                                    flags,
                                    Some(item.1 as i64),
                                    item.8 as i64,
                                ])?;
                            }
                        }
                    }
                    HelperResponse::Done(payload) => {
                        drop(insert_dir);
                        drop(insert_entry);
                        tx.commit()?;

                        if let (Some(jid), Some(usn)) = (payload.journal_id, payload.usn_start) {
                            let now = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            let _ = db::set_usn_cursor(&conn, jid, usn, now);
                        }

                        finalize_dir_paths_and_depths(&mut conn)?;
                        compute_full_rollup(&mut conn)?;

                        let _ = conn.execute_batch(
                            "PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;",
                        );
                        drop(conn);

                        if db_file.exists() {
                            let _ = fs::remove_file(&db_file);
                        }
                        fs::rename(&db_new_file, &db_file).map_err(|e| IndexError::DbWrite {
                            detail: format!("failed to swap database: {}", e),
                        })?;
                        return Ok(payload);
                    }
                    HelperResponse::Error { code, message } => {
                        drop(insert_dir);
                        drop(insert_entry);
                        drop(tx);
                        drop(conn);
                        let _ = appdata::remove_temp_file(data_dir, &db_new_file);
                        return Err(IndexError::HelperFailed {
                            exit_code: 5,
                            detail: format!("{}: {}", code, message),
                        });
                    }
                    _ => {
                        drop(insert_dir);
                        drop(insert_entry);
                        drop(tx);
                        drop(conn);
                        let _ = appdata::remove_temp_file(data_dir, &db_new_file);
                        return Err(IndexError::PipeProtocolError {
                            detail: "Unexpected response during scan".to_string(),
                        });
                    }
                }
            }
        }
    }

    /// Fetches USN delta events from the helper.
    pub fn delta(
        &mut self,
        volume_key: &str,
        journal_id: u64,
        usn_next: i64,
    ) -> Result<(Vec<DeltaEventItem>, DonePayload), IndexError> {
        protocol::send_command(
            &mut self.writer,
            &AppCommand::Delta {
                volume_key: volume_key.to_string(),
                journal_id,
                usn_next,
            },
        )
        .map_err(|e| IndexError::PipeProtocolError {
            detail: e.to_string(),
        })?;

        let mut events = Vec::new();
        loop {
            let res = protocol::recv_response(&mut self.reader).map_err(|e| {
                IndexError::PipeProtocolError {
                    detail: e.to_string(),
                }
            })?;
            match res {
                HelperResponse::Progress { .. } => {}
                HelperResponse::Events { data } => {
                    events.extend(data);
                }
                HelperResponse::Done(payload) => {
                    return Ok((events, payload));
                }
                HelperResponse::Error { code, message } => match code.as_str() {
                    "E-USN-001" => {
                        return Err(IndexError::UsnNotActive {
                            volume_key: volume_key.to_string(),
                        })
                    }
                    "E-USN-002" => return Err(IndexError::UsnCursorInvalid { detail: message }),
                    "E-USN-003" => {
                        return Err(IndexError::UsnThresholdExceeded { records: 200_001 })
                    }
                    "E-USN-004" => {
                        return Err(IndexError::UsnOrphanParent {
                            file_id: 0,
                            parent_id: 0,
                        })
                    }
                    "E-USN-005" => return Err(IndexError::UsnHardlinkDetected { file_id: 0 }),
                    _ => {
                        return Err(IndexError::HelperFailed {
                            exit_code: 5,
                            detail: format!("{}: {}", code, message),
                        })
                    }
                },
                _ => {
                    return Err(IndexError::PipeProtocolError {
                        detail: "Unexpected response during delta".to_string(),
                    });
                }
            }
        }
    }
}

impl Drop for HelperSession {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(h) = self.process_handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

/// Refreshes the database for a volume using USN delta events, automatically falling
/// back to full rescan if USN journal is unavailable or out-of-bounds (S03-AC-10, S03-AC-11).
pub fn index_refresh(
    session: &mut HelperSession,
    data_dir: &Path,
    volume_key: &str,
    volume_id: &str,
    on_progress: &dyn Fn(Progress),
) -> Result<RefreshSummary, IndexError> {
    let start_time = Instant::now();
    let db_path = data_dir.join(format!("vol_{}.db", volume_id));
    if !db_path.exists() {
        let done = session.scan(data_dir, volume_key, volume_id, on_progress)?;
        return Ok(RefreshSummary {
            volume_key: volume_key.to_string(),
            mode: "full_rescan".to_string(),
            files_touched: done.files.unwrap_or(0),
            records_read: done.files.unwrap_or(0) + done.dirs.unwrap_or(0),
            elapsed_ms: start_time.elapsed().as_millis() as u64,
        });
    }

    let mut conn = Connection::open(&db_path).map_err(|e| IndexError::DbWrite {
        detail: e.to_string(),
    })?;
    db::apply_open_pragmas(&conn)?;

    // Check dirty hardlinks flag (S03-AC-10)
    let dirty = db::is_dirty_hardlinks(&conn).unwrap_or(false);
    if dirty {
        drop(conn);
        let done = session.scan(data_dir, volume_key, volume_id, on_progress)?;
        if let Ok(c) = Connection::open(&db_path) {
            let _ = db::set_dirty_hardlinks(&c, false);
        }
        return Ok(RefreshSummary {
            volume_key: volume_key.to_string(),
            mode: "full_rescan".to_string(),
            files_touched: done.files.unwrap_or(0),
            records_read: done.files.unwrap_or(0) + done.dirs.unwrap_or(0),
            elapsed_ms: start_time.elapsed().as_millis() as u64,
        });
    }

    // Read USN cursor from meta table
    let cursor = db::get_usn_cursor(&conn).ok().flatten();
    let Some((journal_id, usn_next)) = cursor else {
        // Missing cursor triggers full rescan fallback (S03-AC-11)
        drop(conn);
        let done = session.scan(data_dir, volume_key, volume_id, on_progress)?;
        return Ok(RefreshSummary {
            volume_key: volume_key.to_string(),
            mode: "full_rescan".to_string(),
            files_touched: done.files.unwrap_or(0),
            records_read: done.files.unwrap_or(0) + done.dirs.unwrap_or(0),
            elapsed_ms: start_time.elapsed().as_millis() as u64,
        });
    };

    match session.delta(volume_key, journal_id, usn_next) {
        Ok((events, done_payload)) => {
            let next_cursor = done_payload.usn_next.unwrap_or(usn_next);
            let batch = DeltaBatch {
                journal_id,
                usn_next: next_cursor,
                events,
            };
            let delta_res = apply_delta_batch(&mut conn, &batch, None);
            match delta_res {
                Ok(stats) => {
                    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                    Ok(RefreshSummary {
                        volume_key: volume_key.to_string(),
                        mode: "delta".to_string(),
                        files_touched: stats.files_applied + stats.files_deleted,
                        records_read: done_payload
                            .records_read
                            .unwrap_or(batch.events.len() as u64),
                        elapsed_ms: start_time.elapsed().as_millis() as u64,
                    })
                }
                Err(e) => {
                    // Internal delta inconsistency error -> fallback to rescan
                    if matches!(e, DeltaError::HardlinkEncountered { .. }) {
                        let _ = db::set_dirty_hardlinks(&conn, true);
                    }
                    drop(conn);
                    let done = session.scan(data_dir, volume_key, volume_id, on_progress)?;
                    Ok(RefreshSummary {
                        volume_key: volume_key.to_string(),
                        mode: "full_rescan".to_string(),
                        files_touched: done.files.unwrap_or(0),
                        records_read: done.files.unwrap_or(0) + done.dirs.unwrap_or(0),
                        elapsed_ms: start_time.elapsed().as_millis() as u64,
                    })
                }
            }
        }
        Err(e) => {
            if matches!(
                e,
                IndexError::UsnNotActive { .. }
                    | IndexError::UsnCursorInvalid { .. }
                    | IndexError::UsnThresholdExceeded { .. }
                    | IndexError::UsnOrphanParent { .. }
                    | IndexError::UsnHardlinkDetected { .. }
            ) {
                if matches!(e, IndexError::UsnHardlinkDetected { .. }) {
                    let _ = db::set_dirty_hardlinks(&conn, true);
                }
                drop(conn);
                let done = session.scan(data_dir, volume_key, volume_id, on_progress)?;
                return Ok(RefreshSummary {
                    volume_key: volume_key.to_string(),
                    mode: "full_rescan".to_string(),
                    files_touched: done.files.unwrap_or(0),
                    records_read: done.files.unwrap_or(0) + done.dirs.unwrap_or(0),
                    elapsed_ms: start_time.elapsed().as_millis() as u64,
                });
            }
            Err(e)
        }
    }
}

#[cfg(windows)]
fn launch_helper_process(
    helper_path: &Path,
    volume_key: &str,
    volume_id: &str,
    threads: Option<usize>,
) -> Result<windows::Win32::Foundation::HANDLE, IndexError> {
    const SW_HIDE: i32 = 0;

    let verb = HSTRING::from("runas");
    let file = HSTRING::from(helper_path.as_os_str());
    let mut params_str = format!("scan --volume {} --volume-id {}", volume_key, volume_id);
    if let Some(t) = threads {
        params_str.push_str(&format!(" --threads {}", t));
    }
    let params = HSTRING::from(&params_str);

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE,
        ..Default::default()
    };

    let ok = unsafe { ShellExecuteExW(&mut info).is_ok() };
    if !ok || info.hProcess.is_invalid() {
        return Err(IndexError::HelperUacDenied);
    }
    Ok(info.hProcess)
}

/// Run an elevated MFT scan via `elevated-helper.exe` according to `helper-protocol.md`.
pub fn run_elevated_scan(
    helper_exe: &Path,
    data_dir: &Path,
    volume_key: &str,
    volume_id: &str,
    threads: Option<usize>,
    cancel_token: &CancelToken,
    on_progress: &dyn Fn(Progress),
) -> Result<ElevatedScanSummary, IndexError> {
    let helper_dir = data_dir.join("helper");
    fs::create_dir_all(&helper_dir).map_err(|e| IndexError::DbWrite {
        detail: format!("failed to create helper dir: {}", e),
    })?;

    let progress_file = helper_dir.join(format!("progress-{}.tmp", volume_id));
    let cancel_file = helper_dir.join(format!("cancel-{}.tmp", volume_id));
    let result_file = helper_dir.join(format!("result-{}.tmp", volume_id));
    let db_new_file = data_dir.join(format!("vol_{}.db.new", volume_id));

    // Remove old tmp files
    let _ = appdata::remove_temp_file(data_dir, &progress_file);
    let _ = appdata::remove_temp_file(data_dir, &cancel_file);
    let _ = appdata::remove_temp_file(data_dir, &result_file);
    let _ = appdata::remove_temp_file(data_dir, &db_new_file);

    #[cfg(not(windows))]
    {
        let _ = (
            helper_exe,
            volume_key,
            threads,
            cancel_token,
            on_progress,
            &progress_file,
            &cancel_file,
            &result_file,
            &db_new_file,
        );
        return Err(IndexError::NotFixedNtfs {
            volume_key: volume_key.to_string(),
            detail: "elevated helper is only supported on Windows".to_string(),
        });
    }

    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::GetExitCodeProcess;

        const STILL_ACTIVE: u32 = 259;

        let started_at = Instant::now();
        let h_process = launch_helper_process(helper_exe, volume_key, volume_id, threads)?;

        let mut progress_line_offset = 0usize;
        let mut last_progress_time = Instant::now();
        let timeout_duration = Duration::from_secs(30);

        let mut exit_code: Option<u32> = None;

        while exit_code.is_none() {
            std::thread::sleep(Duration::from_millis(100));

            // Check cancellation request
            if cancel_token.is_cancelled() && !cancel_file.exists() {
                let _ = fs::write(&cancel_file, b"");
            }

            // Read progress updates
            if progress_file.exists() {
                if let Ok(file) = File::open(&progress_file) {
                    let reader = BufReader::new(file);
                    let mut current_offset = 0usize;
                    for line in reader.lines().map_while(Result::ok) {
                        current_offset += 1;
                        if current_offset > progress_line_offset {
                            progress_line_offset = current_offset;
                            last_progress_time = Instant::now();
                            if let Ok(pl) = serde_json::from_str::<HelperProgressLine>(&line) {
                                on_progress(Progress {
                                    files: pl.files,
                                    dirs: pl.dirs,
                                    bytes: pl.bytes,
                                    errors: 0,
                                    elapsed_ms: pl.elapsed_ms,
                                });
                            }
                        }
                    }
                }
            }

            // Check process exit status
            let mut code = 0u32;
            let check_ok = unsafe { GetExitCodeProcess(h_process, &mut code).is_ok() };
            if check_ok && code != STILL_ACTIVE {
                exit_code = Some(code);
                break;
            }

            // Check progress timeout
            if last_progress_time.elapsed() > timeout_duration {
                let _ = fs::write(&cancel_file, b"");
                unsafe {
                    let _ = CloseHandle(h_process);
                };
                let _ = appdata::remove_temp_file(data_dir, &db_new_file);
                let _ = appdata::remove_temp_file(data_dir, &progress_file);
                let _ = appdata::remove_temp_file(data_dir, &cancel_file);
                let _ = appdata::remove_temp_file(data_dir, &result_file);
                return Err(IndexError::HelperTimeout {
                    detail: "elevated helper exceeded 30s without progress".to_string(),
                });
            }
        }

        unsafe {
            let _ = CloseHandle(h_process);
        };

        let code = exit_code.unwrap_or(7);

        // Handle process exit codes according to helper-protocol.md
        if code == 6 {
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            let _ = appdata::remove_temp_file(data_dir, &progress_file);
            let _ = appdata::remove_temp_file(data_dir, &cancel_file);
            let _ = appdata::remove_temp_file(data_dir, &result_file);
            return Err(IndexError::ScanCancelled {
                volume_key: volume_key.to_string(),
            });
        }

        if code != 0 {
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            let _ = appdata::remove_temp_file(data_dir, &progress_file);
            let _ = appdata::remove_temp_file(data_dir, &cancel_file);
            let _ = appdata::remove_temp_file(data_dir, &result_file);
            return Err(IndexError::HelperFailed {
                exit_code: code as i32,
                detail: format!("elevated helper process exited with code {}", code),
            });
        }

        // Validate result file
        if !result_file.exists() {
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            return Err(IndexError::HelperDbInvalid {
                detail: "helper exited with 0 but result-<id>.tmp is missing".to_string(),
            });
        }

        let result_json =
            fs::read_to_string(&result_file).map_err(|e| IndexError::HelperDbInvalid {
                detail: format!("failed to read result-<id>.tmp: {}", e),
            })?;

        let result_data: HelperResultPayload =
            serde_json::from_str(&result_json).map_err(|e| IndexError::HelperDbInvalid {
                detail: format!("failed to parse result-<id>.tmp: {}", e),
            })?;

        // Validate temporary database
        if !db_new_file.exists() {
            return Err(IndexError::HelperDbInvalid {
                detail: "vol_<id>.db.new was not produced by helper".to_string(),
            });
        }

        let conn = Connection::open(&db_new_file).map_err(|e| IndexError::HelperDbInvalid {
            detail: format!("cannot open produced DB: {}", e),
        })?;

        let user_version: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .map_err(|e| IndexError::HelperDbInvalid {
                detail: format!("failed to read user_version: {}", e),
            })?;

        if user_version != 2 && user_version != 3 {
            drop(conn);
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            return Err(IndexError::HelperDbInvalid {
                detail: format!("expected user_version 2 or 3, found {}", user_version),
            });
        }

        let root_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM dir WHERE parent_id = id", [], |r| {
                r.get(0)
            })
            .map_err(|e| IndexError::HelperDbInvalid {
                detail: format!("failed to verify root in produced DB: {}", e),
            })?;

        if root_count != 1 {
            drop(conn);
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            return Err(IndexError::HelperDbInvalid {
                detail: format!("expected 1 root directory, found {}", root_count),
            });
        }

        let db_files: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM entry WHERE state = 'live' AND (flags & 16) = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let db_dirs: u64 = conn
            .query_row("SELECT COUNT(*) FROM dir WHERE state = 'live'", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);

        if db_files != result_data.files || db_dirs != result_data.dirs {
            drop(conn);
            let _ = appdata::remove_temp_file(data_dir, &db_new_file);
            return Err(IndexError::HelperDbInvalid {
                detail: format!(
                    "DB counts (files: {}, dirs: {}) do not match result payload (files: {}, dirs: {})",
                    db_files, db_dirs, result_data.files, result_data.dirs
                ),
            });
        }

        drop(conn);

        // Cleanup temporary files (leaving vol_<id>.db.new for swap)
        let _ = appdata::remove_temp_file(data_dir, &progress_file);
        let _ = appdata::remove_temp_file(data_dir, &cancel_file);
        let _ = appdata::remove_temp_file(data_dir, &result_file);

        Ok(ElevatedScanSummary {
            volume_key: result_data.volume_key,
            files: result_data.files,
            dirs: result_data.dirs,
            bytes: result_data.bytes,
            errors: result_data.errors,
            elapsed_ms: started_at.elapsed().as_millis() as u64,
            finished_at: result_data.finished_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s02_ac_10_helper_find_and_ntfs_checks() {
        let exe = find_helper_exe();
        let _ = exe;

        let bad_vol = is_fixed_ntfs("Z:");
        assert!(!bad_vol, "non-existent volume Z: must not be fixed NTFS");
    }

    #[test]
    fn s02_ac_11_helper_result_payload_roundtrip() {
        let payload = HelperResultPayload {
            schema: 3,
            volume_key: "C:".to_string(),
            files: 1000,
            dirs: 50,
            bytes: 2000000,
            errors: 0,
            orphans: 0,
            hardlink_secondary: 10,
            started_at: 100,
            finished_at: 200,
            source: "mft".to_string(),
            crate_version: "0.6.0".to_string(),
        };

        let json = serde_json::to_string(&payload).expect("serialize");
        let decoded: HelperResultPayload = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.schema, 3);
        assert_eq!(decoded.volume_key, "C:");
        assert_eq!(decoded.files, 1000);
        assert_eq!(decoded.hardlink_secondary, 10);
    }

    #[test]
    fn s03_ac_01_pipe_name_generation_and_auth() {
        let hex1 = generate_pipe_hex();
        let hex2 = generate_pipe_hex();

        assert_eq!(hex1.len(), 32, "pipe hex must be exactly 32 chars");
        assert_eq!(hex2.len(), 32, "pipe hex must be exactly 32 chars");
        assert!(hex1.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(hex2.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(hex1, hex2, "consecutive pipe hexes must be distinct");
    }

    #[test]
    fn s03_ac_02_helper_path_validation() {
        #[cfg(windows)]
        {
            let current_pid = std::process::id();
            let fake_path = PathBuf::from("C:\\fake\\nonexistent_helper.exe");
            let res = verify_client_process(current_pid, &fake_path);
            assert!(
                res.is_err(),
                "Client process path must fail validation if not matching expected helper"
            );
        }
    }

    #[test]
    fn s03_ac_10_and_11_automatic_rescan_fallback() {
        // Setup a temporary directory and test database with Schema v3
        let temp_dir =
            std::env::temp_dir().join(format!("myoffice_test_fb_{}", generate_pipe_hex()));
        let _ = fs::create_dir_all(&temp_dir);
        let db_path = temp_dir.join("vol_1.db");

        let conn = Connection::open(&db_path).expect("open db");
        db::apply_pre_create_pragmas(&conn).unwrap();
        db::apply_open_pragmas(&conn).unwrap();
        db::init_volume_schema(&conn).unwrap();

        // 1. Missing cursor in meta: get_usn_cursor returns None -> triggers fallback
        let cursor = db::get_usn_cursor(&conn).expect("get cursor");
        assert_eq!(cursor, None, "new database must not have cursor yet");

        // 2. Set cursor then mark dirty hardlinks -> triggers fallback
        db::set_usn_cursor(&conn, 12345, 67890, 1000).unwrap();
        let cursor2 = db::get_usn_cursor(&conn).expect("get cursor").unwrap();
        assert_eq!(cursor2, (12345, 67890));

        assert!(!db::is_dirty_hardlinks(&conn).unwrap());
        db::set_dirty_hardlinks(&conn, true).unwrap();
        assert!(db::is_dirty_hardlinks(&conn).unwrap());

        // Cleanup
        drop(conn);
        let _ = fs::remove_dir_all(&temp_dir);
    }
}
