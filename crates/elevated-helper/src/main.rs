#![allow(clippy::disallowed_methods)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use storage_core::protocol::{
    self, AppCommand, DeltaEventItem, DonePayload, HelperHandshakeState, HelperResponse,
    ScanRecordItem, PROTOCOL_VERSION,
};
use storage_core::scan::{CancelToken, MftSource, Progress, ScanOptions, ScanSource};
use storage_core::writer::{IndexSink, ScanBatch};

#[allow(dead_code)]
const EXIT_SUCCESS: i32 = 0;
const EXIT_INVALID_ARGS: i32 = 2;
#[allow(dead_code)]
const EXIT_NOT_FIXED_NTFS: i32 = 3;
const EXIT_NOT_ELEVATED: i32 = 4;
#[allow(dead_code)]
const EXIT_MFT_ORPHAN_ERROR: i32 = 5;
#[allow(dead_code)]
const EXIT_CANCELLED: i32 = 6;
#[allow(dead_code)]
const EXIT_IO_DB_ERROR: i32 = 7;

#[derive(Debug, PartialEq, Eq)]
enum CliCommand {
    Scan {
        volume_key: String,
        volume_id: String,
        threads: Option<usize>,
    },
    Serve {
        pipe_hex: String,
        parent_pid: u32,
    },
    ServeWslCompact {
        pipe_hex: String,
        parent_pid: u32,
    },
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ProgressLine<'a> {
    phase: &'a str,
    files: u64,
    dirs: u64,
    bytes: u64,
    elapsed_ms: u64,
}

#[allow(dead_code)]
#[derive(Serialize)]
struct ResultPayload<'a> {
    schema: i64,
    volume_key: &'a str,
    files: u64,
    dirs: u64,
    bytes: u64,
    errors: u64,
    orphans: u64,
    hardlink_secondary: u64,
    started_at: i64,
    finished_at: i64,
    source: &'a str,
    crate_version: &'a str,
}

fn parse_cli_args(args: &[String]) -> Result<CliCommand, i32> {
    if args.len() < 2 {
        return Err(EXIT_INVALID_ARGS);
    }

    match args[1].as_str() {
        "scan" => {
            let mut volume_opt = None;
            let mut volume_id_opt = None;
            let mut threads_opt = None;

            let mut i = 2;
            while i < args.len() {
                let arg = &args[i];
                if arg == "--volume" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    volume_opt = Some(args[i + 1].clone());
                    i += 2;
                } else if arg == "--volume-id" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    volume_id_opt = Some(args[i + 1].clone());
                    i += 2;
                } else if arg == "--threads" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    let n = match args[i + 1].parse::<usize>() {
                        Ok(val) if val > 0 => val,
                        _ => return Err(EXIT_INVALID_ARGS),
                    };
                    threads_opt = Some(n);
                    i += 2;
                } else {
                    return Err(EXIT_INVALID_ARGS);
                }
            }

            let Some(raw_volume) = volume_opt else {
                return Err(EXIT_INVALID_ARGS);
            };
            let Some(volume_id) = volume_id_opt else {
                return Err(EXIT_INVALID_ARGS);
            };

            // Reject path characters in any argument
            if raw_volume.contains('/') || raw_volume.contains('\\') || raw_volume.contains("..") {
                return Err(EXIT_INVALID_ARGS);
            }
            if volume_id.contains('/')
                || volume_id.contains('\\')
                || volume_id.contains(':')
                || volume_id.contains("..")
            {
                return Err(EXIT_INVALID_ARGS);
            }
            if volume_id.trim().is_empty() {
                return Err(EXIT_INVALID_ARGS);
            }

            // Validate volume key format: single ASCII letter followed by colon
            let norm_vol = match storage_core::db::normalize_volume_key(&raw_volume) {
                Ok(v) => v,
                Err(_) => return Err(EXIT_INVALID_ARGS),
            };

            Ok(CliCommand::Scan {
                volume_key: norm_vol,
                volume_id,
                threads: threads_opt,
            })
        }
        "serve" => {
            let mut pipe_opt = None;
            let mut parent_pid_opt = None;
            let mut mode_opt = None;

            let mut i = 2;
            while i < args.len() {
                let arg = &args[i];
                if arg == "--pipe" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    pipe_opt = Some(args[i + 1].clone());
                    i += 2;
                } else if arg == "--parent-pid" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    let pid = match args[i + 1].parse::<u32>() {
                        Ok(val) if val > 0 => val,
                        _ => return Err(EXIT_INVALID_ARGS),
                    };
                    parent_pid_opt = Some(pid);
                    i += 2;
                } else if arg == "--mode" {
                    if i + 1 >= args.len() {
                        return Err(EXIT_INVALID_ARGS);
                    }
                    mode_opt = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Err(EXIT_INVALID_ARGS);
                }
            }

            let Some(pipe_hex) = pipe_opt else {
                return Err(EXIT_INVALID_ARGS);
            };
            let Some(parent_pid) = parent_pid_opt else {
                return Err(EXIT_INVALID_ARGS);
            };

            // Pipe name must be exactly 32 hex characters (128-bit random)
            if pipe_hex.len() != 32 || !pipe_hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(EXIT_INVALID_ARGS);
            }

            match mode_opt.as_deref() {
                Some("wsl-compact") => Ok(CliCommand::ServeWslCompact {
                    pipe_hex,
                    parent_pid,
                }),
                None => Ok(CliCommand::Serve {
                    pipe_hex,
                    parent_pid,
                }),
                _ => Err(EXIT_INVALID_ARGS),
            }
        }
        _ => Err(EXIT_INVALID_ARGS),
    }
}

#[cfg(windows)]
fn check_elevation() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned_size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned_size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
fn check_elevation() -> bool {
    false
}

#[cfg(windows)]
fn check_fixed_ntfs(volume_key: &str) -> bool {
    use windows::core::HSTRING;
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
fn check_fixed_ntfs(_volume_key: &str) -> bool {
    false
}

/// Sink that formats MFT scan batches and writes them over the IPC Named Pipe.
struct PipeRecordSink<W: Write + Send> {
    writer: Arc<Mutex<W>>,
}

impl<W: Write + Send> IndexSink for PipeRecordSink<W> {
    fn send_batch(&self, batch: ScanBatch) -> Result<(), storage_core::IndexError> {
        let mut data = Vec::with_capacity(batch.dirs.len() + batch.entries.len());
        for d in batch.dirs {
            let file_id = d.file_id.unwrap_or(d.id) as u64;
            data.push(ScanRecordItem(
                0, // 0 = dir
                file_id,
                d.parent_id as u64,
                d.name,
                0,
                0,
                d.modified_at,
                d.flags as u32,
                1,
                false,
            ));
        }
        for e in batch.entries {
            let file_id = e.file_id.unwrap_or(0) as u64;
            let is_sec = (e.flags & 16) != 0;
            data.push(ScanRecordItem(
                1, // 1 = file
                file_id,
                e.dir_id as u64,
                e.name,
                e.size as u64,
                e.created_at,
                e.modified_at,
                e.flags as u32,
                e.nlink as u32,
                is_sec,
            ));
        }

        let mut w = self
            .writer
            .lock()
            .map_err(|_| storage_core::IndexError::DbWrite {
                detail: "pipe sink lock failed".to_string(),
            })?;
        protocol::send_response(&mut *w, &HelperResponse::Records { data }).map_err(|e| {
            storage_core::IndexError::MftReadFailed {
                detail: format!("pipe send records failed: {}", e),
            }
        })?;
        Ok(())
    }
}

#[inline]
fn send_pipe_response<W: Write>(writer: &Arc<Mutex<W>>, res: &HelperResponse) {
    if let Ok(mut w) = writer.lock() {
        let _ = protocol::send_response(&mut *w, res);
    }
}

/// Helper resident daemon mode (`serve`) on Windows.
#[cfg(windows)]
fn run_serve_mode(pipe_hex: &str, parent_pid: u32) -> Result<(), i32> {
    use ntfs_reader::{
        HistorySize, Journal, JournalOptions, JournalPosition, NextUsn, NtfsReaderError, Reason,
        Volume,
    };
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    if !check_elevation() {
        return Err(EXIT_NOT_ELEVATED);
    }

    let pipe_path = format!(r"\\.\pipe\myoffice-cleaner-{}", pipe_hex);

    // Open connection to App's Named Pipe server via native Win32 handle
    use std::os::windows::io::FromRawHandle;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
    };

    let wide_pipe_path: Vec<u16> = pipe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide_pipe_path.as_ptr()),
            0x8000_0000 | 0x4000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    let pipe_file = match handle {
        Ok(h) if !h.is_invalid() => unsafe { std::fs::File::from_raw_handle(h.0) },
        _ => return Err(EXIT_INVALID_ARGS),
    };

    // Rào chắn 3 (mục 6.3): Helper kiểm tra Server PID của pipe khớp --parent-pid
    let mut server_pid = 0u32;
    let raw_handle = pipe_file.as_raw_handle();
    let pid_check = unsafe {
        GetNamedPipeServerProcessId(HANDLE(raw_handle as _), &mut server_pid as *mut u32)
    };
    if pid_check.is_err() || server_pid != parent_pid {
        return Err(EXIT_INVALID_ARGS);
    }

    // Monitor parent process to exit within 5 seconds if parent terminates (S03-AC-04)
    // Also monitor idle timeout of 600s (10 minutes)
    let parent_handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            parent_pid,
        )
    };

    let parent_handle_raw = parent_handle.map(|h| h.0 as usize);

    let running = Arc::new(AtomicBool::new(true));
    let running_monitor = Arc::clone(&running);
    let now_secs = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    };
    let last_activity = Arc::new(AtomicU64::new(now_secs()));
    let last_activity_monitor = Arc::clone(&last_activity);

    let monitor_thread = std::thread::spawn(move || {
        if let Ok(raw) = parent_handle_raw {
            let handle = HANDLE(raw as *mut _);
            while running_monitor.load(Ordering::Relaxed) {
                let wait_res = unsafe { WaitForSingleObject(handle, 1000) };
                if wait_res == WAIT_OBJECT_0 {
                    // Parent has terminated! Exit immediately within 5s
                    std::process::exit(EXIT_SUCCESS);
                }
                // Check 10-minute (600 seconds) idle timeout
                let idle_secs =
                    now_secs().saturating_sub(last_activity_monitor.load(Ordering::Relaxed));
                if idle_secs >= 600 {
                    std::process::exit(EXIT_SUCCESS);
                }
            }
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    });

    let pipe_reader_file = pipe_file.try_clone().map_err(|_| EXIT_IO_DB_ERROR)?;
    let mut reader = std::io::BufReader::new(pipe_reader_file);
    let writer = Arc::new(Mutex::new(pipe_file));

    let mut handshake_state = HelperHandshakeState::AwaitingHello;

    while running.load(Ordering::Relaxed) {
        let cmd = match protocol::recv_command(&mut reader) {
            Ok(c) => c,
            Err(protocol::ProtocolError::UnexpectedEof) => {
                // App closed the connection cleanly
                break;
            }
            Err(_) => {
                // Framing violation or invalid JSON: abort connection
                running.store(false, Ordering::Relaxed);
                return Err(EXIT_INVALID_ARGS);
            }
        };

        last_activity.store(now_secs(), Ordering::Relaxed);

        // Rào chắn 4: Lệnh đầu tiên bắt buộc phải là Hello
        if handshake_state == HelperHandshakeState::AwaitingHello {
            match cmd {
                AppCommand::Hello { proto, app_pid } => {
                    if proto != PROTOCOL_VERSION || app_pid != parent_pid {
                        running.store(false, Ordering::Relaxed);
                        return Err(EXIT_INVALID_ARGS);
                    }
                    handshake_state = HelperHandshakeState::Ready;
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Ready {
                            helper_version: "0.1.0".to_string(),
                            proto: PROTOCOL_VERSION,
                        },
                    );
                    continue;
                }
                _ => {
                    running.store(false, Ordering::Relaxed);
                    return Err(EXIT_INVALID_ARGS);
                }
            }
        }

        match cmd {
            AppCommand::Hello { .. } => {
                // Redundant hello when already authenticated
                send_pipe_response(
                    &writer,
                    &HelperResponse::Ready {
                        helper_version: "0.1.0".to_string(),
                        proto: PROTOCOL_VERSION,
                    },
                );
            }
            AppCommand::Status => {
                let idle_secs = now_secs().saturating_sub(last_activity.load(Ordering::Relaxed));
                send_pipe_response(
                    &writer,
                    &HelperResponse::State {
                        busy: false,
                        idle_secs,
                    },
                );
            }
            AppCommand::Cancel => {
                send_pipe_response(
                    &writer,
                    &HelperResponse::Done(DonePayload {
                        cancelled: Some(true),
                        ..Default::default()
                    }),
                );
            }
            AppCommand::Shutdown => {
                running.store(false, Ordering::Relaxed);
                break;
            }
            AppCommand::Scan {
                volume_key,
                volume_id: _,
            } => {
                if !check_fixed_ntfs(&volume_key) {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-MFT-001".to_string(),
                            message: format!("Volume {} is not a fixed NTFS volume", volume_key),
                        },
                    );
                    continue;
                }

                let norm_vol = match storage_core::db::normalize_volume_key(&volume_key) {
                    Ok(v) => v,
                    Err(_) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-MFT-001".to_string(),
                                message: format!("Invalid volume key {}", volume_key),
                            },
                        );
                        continue;
                    }
                };

                let device_path = format!(r"\\.\{}", norm_vol);

                // CR-003: Query USN Journal cursor before reading MFT
                let mut journal_id = None;
                let mut usn_start = None;
                if let Ok(vol) = Volume::new(&device_path) {
                    let jopts = JournalOptions {
                        reason_mask: Reason::ALL,
                        next_usn: NextUsn::Next,
                        max_history_size: HistorySize::Limited(0),
                    };
                    if let Ok(journal) = Journal::new(vol, jopts) {
                        journal_id = Some(journal.journal_id());
                        usn_start = Some(journal.next_usn());
                    }
                }

                let mft_source = match MftSource::for_volume(&norm_vol) {
                    Ok(s) => s,
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-MFT-002".to_string(),
                                message: format!("Failed to open MFT: {}", e),
                            },
                        );
                        continue;
                    }
                };

                let pipe_sink = PipeRecordSink {
                    writer: Arc::clone(&writer),
                };

                let writer_progress = Arc::clone(&writer);
                let on_progress = move |p: Progress| {
                    send_pipe_response(
                        &writer_progress,
                        &HelperResponse::Progress {
                            phase: "reading_mft".to_string(),
                            files: p.files,
                            dirs: p.dirs,
                            bytes: p.bytes,
                            elapsed_ms: p.elapsed_ms,
                        },
                    );
                };

                let opts = ScanOptions::default();
                let cancel_token = CancelToken::new();

                let scan_res = mft_source.run(&pipe_sink, &opts, &cancel_token, &on_progress);
                last_activity.store(now_secs(), Ordering::Relaxed);

                match scan_res {
                    Ok(c) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Done(DonePayload {
                                files: Some(c.files),
                                dirs: Some(c.dirs),
                                bytes: Some(c.bytes),
                                errors: Some(c.errors),
                                orphans: Some(0),
                                hardlink_secondary: Some(0),
                                journal_id,
                                usn_start,
                                ..Default::default()
                            }),
                        );
                    }
                    Err(storage_core::IndexError::ScanCancelled { .. }) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Done(DonePayload {
                                cancelled: Some(true),
                                ..Default::default()
                            }),
                        );
                    }
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-MFT-002".to_string(),
                                message: format!("MFT scan error: {}", e),
                            },
                        );
                    }
                }
            }
            AppCommand::Delta {
                volume_key,
                journal_id: target_journal_id,
                usn_next,
            } => {
                let norm_vol = match storage_core::db::normalize_volume_key(&volume_key) {
                    Ok(v) => v,
                    Err(_) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-002".to_string(),
                                message: format!("Invalid volume key: {}", volume_key),
                            },
                        );
                        continue;
                    }
                };

                let device_path = format!(r"\\.\{}", norm_vol);
                let vol = match Volume::new(&device_path) {
                    Ok(v) => v,
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-001".to_string(),
                                message: format!("Failed to open volume: {}", e),
                            },
                        );
                        continue;
                    }
                };

                let jopts = JournalOptions {
                    reason_mask: Reason::ALL,
                    next_usn: NextUsn::Custom(JournalPosition {
                        journal_id: target_journal_id,
                        usn: usn_next,
                    }),
                    max_history_size: HistorySize::Limited(0),
                };

                let mut journal = match Journal::new(vol, jopts) {
                    Ok(j) => j,
                    Err(NtfsReaderError::JournalIdMismatch)
                    | Err(NtfsReaderError::JournalEntryDeleted)
                    | Err(NtfsReaderError::JournalDeleteInProgress) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-002".to_string(),
                                message:
                                    "USN cursor invalid, wrapped around, or journal ID mismatch"
                                        .to_string(),
                            },
                        );
                        continue;
                    }
                    Err(NtfsReaderError::JournalNotActive) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-001".to_string(),
                                message: "USN journal not active on volume".to_string(),
                            },
                        );
                        continue;
                    }
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-001".to_string(),
                                message: format!("USN journal not available: {}", e),
                            },
                        );
                        continue;
                    }
                };

                let mut total_records_read = 0u64;
                let mut files_touched = 0u64;
                let mut delta_events = Vec::with_capacity(2048);
                let mut hit_hardlink = false;
                let mut hit_overflow = false;

                loop {
                    let read_res = match journal.read_sized(65536) {
                        Ok(r) => r,
                        Err(e) => {
                            send_pipe_response(
                                &writer,
                                &HelperResponse::Error {
                                    code: "E-USN-002".to_string(),
                                    message: format!("Failed reading USN journal: {}", e),
                                },
                            );
                            break;
                        }
                    };

                    for record in read_res.records {
                        total_records_read += 1;
                        if total_records_read > 200_000 {
                            hit_overflow = true;
                            break;
                        }

                        // Hardlink detected -> E-USN-005 (Spec S03, S03-AC-10)
                        if record.reason.intersects(Reason::HARD_LINK_CHANGE) {
                            hit_hardlink = true;
                            break;
                        }

                        let file_id = record
                            .file_id
                            .as_reference()
                            .map(|r| r & 0x0000_FFFF_FFFF_FFFF)
                            .unwrap_or(0);
                        let parent_id = record
                            .parent_id
                            .as_reference()
                            .map(|r| r & 0x0000_FFFF_FFFF_FFFF)
                            .unwrap_or(0);
                        let name = record.name.to_string_lossy().into_owned();
                        let is_dir = (record.file_attributes & 0x10) != 0;

                        if record.reason.intersects(Reason::FILE_DELETE) {
                            delta_events.push(DeltaEventItem(
                                0, // 0 = delete
                                file_id,
                                parent_id,
                                name,
                                is_dir,
                                0,
                                0,
                                0,
                                record.file_attributes,
                                0,
                            ));
                            files_touched += 1;
                        } else {
                            let mut size = 0u64;
                            let mut cr = 0i64;
                            let mut mo = 0i64;
                            let mut attrs = record.file_attributes;
                            let nlink = 1u32;

                            if let Some(rel_path) = journal.resolve_path(&record) {
                                let full_path =
                                    PathBuf::from(format!(r"{}\{}", norm_vol, rel_path.display()));
                                if let Ok(meta) = std::fs::symlink_metadata(&full_path) {
                                    size = meta.len();
                                    if let Ok(c) = meta.created() {
                                        cr = c
                                            .duration_since(UNIX_EPOCH)
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(0);
                                    }
                                    if let Ok(m) = meta.modified() {
                                        mo = m
                                            .duration_since(UNIX_EPOCH)
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(0);
                                    }
                                    #[cfg(windows)]
                                    {
                                        use std::os::windows::fs::MetadataExt;
                                        attrs = meta.file_attributes();
                                    }
                                }
                            }

                            delta_events.push(DeltaEventItem(
                                1, // 1 = create or update
                                file_id, parent_id, name, is_dir, size, cr, mo, attrs, nlink,
                            ));
                            files_touched += 1;
                        }

                        if delta_events.len() >= 2048 {
                            let batch =
                                std::mem::replace(&mut delta_events, Vec::with_capacity(2048));
                            send_pipe_response(&writer, &HelperResponse::Events { data: batch });
                        }
                    }

                    if hit_overflow {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-003".to_string(),
                                message: "Delta records exceeded 200,000 threshold".to_string(),
                            },
                        );
                        break;
                    }

                    if hit_hardlink {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-USN-005".to_string(),
                                message: "Hardlink change detected in USN journal".to_string(),
                            },
                        );
                        break;
                    }

                    if read_res.caught_up {
                        if !delta_events.is_empty() {
                            send_pipe_response(
                                &writer,
                                &HelperResponse::Events { data: delta_events },
                            );
                        }
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Done(DonePayload {
                                journal_id: Some(journal.journal_id()),
                                usn_next: Some(journal.next_usn()),
                                records_read: Some(total_records_read),
                                files_touched: Some(files_touched),
                                ..Default::default()
                            }),
                        );
                        break;
                    }
                }
            }
            AppCommand::WslPrepare { .. } | AppCommand::WslCompact => {
                send_pipe_response(
                    &writer,
                    &HelperResponse::Error {
                        code: "E-PIPE-002".to_string(),
                        message: "Lệnh thu gọn WSL2 chỉ được hỗ trợ trong chế độ một lần --mode wsl-compact"
                            .to_string(),
                    },
                );
            }
        }
    }

    running.store(false, Ordering::Relaxed);
    let _ = monitor_thread.join();
    Ok(())
}

#[cfg(windows)]
fn read_reg_string(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_SZ};

    let mut val_name_w: Vec<u16> = val_name.encode_utf16().collect();
    val_name_w.push(0);

    let mut val_type = REG_SZ;
    let mut data_len = 0u32;

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut data_len),
        )
    };

    if status != ERROR_SUCCESS || data_len == 0 {
        return None;
    }

    let u16_count = (data_len as usize) / 2;
    let mut buf = vec![0u16; u16_count];

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut data_len),
        )
    };

    if status == ERROR_SUCCESS {
        while let Some(&0) = buf.last() {
            buf.pop();
        }
        Some(String::from_utf16_lossy(&buf))
    } else {
        None
    }
}

#[cfg(windows)]
fn read_reg_dword(hkey: windows::Win32::System::Registry::HKEY, val_name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD};

    let mut val_name_w: Vec<u16> = val_name.encode_utf16().collect();
    val_name_w.push(0);

    let mut val_type = REG_DWORD;
    let mut val = 0u32;
    let mut data_len = std::mem::size_of::<u32>() as u32;

    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut data_len),
        )
    };

    if status == ERROR_SUCCESS {
        Some(val)
    } else {
        None
    }
}

/// Helper chế độ thu gọn WSL2 một lần (`--mode wsl-compact`) qua UAC.
#[cfg(windows)]
fn run_wsl_compact_mode(pipe_hex: &str, parent_pid: u32) -> Result<(), i32> {
    use std::io::{BufReader, Write};
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
    };
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    if !check_elevation() {
        return Err(EXIT_NOT_ELEVATED);
    }

    let pipe_path = format!(r"\\.\pipe\myoffice-cleaner-{}", pipe_hex);
    let wide_pipe_path: Vec<u16> = pipe_path.encode_utf16().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide_pipe_path.as_ptr()),
            0x8000_0000 | 0x4000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };

    let pipe_file = match handle {
        Ok(h) if !h.is_invalid() => unsafe { std::fs::File::from_raw_handle(h.0) },
        _ => return Err(EXIT_IO_DB_ERROR),
    };

    // Rào chắn 3: Helper kiểm tra Server PID của pipe khớp --parent-pid
    let mut server_pid = 0u32;
    let raw_handle = pipe_file.as_raw_handle();
    let pid_check = unsafe {
        GetNamedPipeServerProcessId(HANDLE(raw_handle as _), &mut server_pid as *mut u32)
    };
    if pid_check.is_err() || server_pid != parent_pid {
        return Err(EXIT_INVALID_ARGS);
    }

    let pipe_reader_file = pipe_file.try_clone().map_err(|_| EXIT_IO_DB_ERROR)?;
    let mut reader = BufReader::new(pipe_reader_file);
    let writer = Arc::new(Mutex::new(pipe_file));

    // Bắt tay: Lệnh đầu tiên bắt buộc phải là Hello
    let hello_cmd = protocol::recv_command(&mut reader).map_err(|_| EXIT_INVALID_ARGS)?;
    match hello_cmd {
        AppCommand::Hello { proto, app_pid } => {
            if proto != PROTOCOL_VERSION || app_pid != parent_pid {
                return Err(EXIT_INVALID_ARGS);
            }
            send_pipe_response(
                &writer,
                &HelperResponse::Ready {
                    helper_version: "0.1.0".to_string(),
                    proto: PROTOCOL_VERSION,
                },
            );
        }
        _ => return Err(EXIT_INVALID_ARGS),
    }

    let mut prepared_vhdx: Option<(String, PathBuf, u64)> = None;

    loop {
        let cmd = match protocol::recv_command(&mut reader) {
            Ok(c) => c,
            Err(protocol::ProtocolError::UnexpectedEof) => break,
            Err(_) => return Err(EXIT_INVALID_ARGS),
        };

        match cmd {
            AppCommand::Shutdown => {
                break;
            }
            AppCommand::WslPrepare { distro_guid } => {
                // Kiểm tra định dạng GUID: bắt đầu với '{', kết thúc với '}', chỉ gồm hex và dấu gạch nối
                if !distro_guid.starts_with('{')
                    || !distro_guid.ends_with('}')
                    || distro_guid.len() < 36
                    || distro_guid.len() > 38
                {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: "Định dạng GUID không hợp lệ".to_string(),
                        },
                    );
                    continue;
                }

                // Tra cứu Registry: HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss\{GUID}
                let reg_sub_path = format!(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{}\0",
                    distro_guid
                );
                let wide_reg: Vec<u16> = reg_sub_path.encode_utf16().collect();
                let mut hkey = HKEY::default();
                let open_res = unsafe {
                    RegOpenKeyExW(
                        HKEY_CURRENT_USER,
                        PCWSTR(wide_reg.as_ptr()),
                        Some(0),
                        KEY_READ,
                        &mut hkey,
                    )
                };

                if open_res != ERROR_SUCCESS {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: format!("Không tìm thấy GUID {} trong Registry", distro_guid),
                        },
                    );
                    continue;
                }

                // Đọc Version (phải là 2)
                let version = read_reg_dword(hkey, "Version").unwrap_or(0);
                if version != 2 {
                    unsafe {
                        let _ = RegCloseKey(hkey);
                    }
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: format!(
                                "Bản phân phối Version = {} (không phải WSL2)",
                                version
                            ),
                        },
                    );
                    continue;
                }

                // Đọc BasePath
                let base_path = read_reg_string(hkey, "BasePath").unwrap_or_default();
                unsafe {
                    let _ = RegCloseKey(hkey);
                }

                if base_path.is_empty() {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: "BasePath rỗng trong Registry".to_string(),
                        },
                    );
                    continue;
                }

                // Chặn đường dẫn chứa ký tự nguy hiểm: dấu nháy kép, ký tự xuống dòng
                if base_path.contains('"') || base_path.contains('\n') || base_path.contains('\r') {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: "Đường dẫn BasePath chứa ký tự không an toàn".to_string(),
                        },
                    );
                    continue;
                }

                let clean_base = storage_core::wsl::normalize_base_path(&base_path);
                let vhdx_path = PathBuf::from(&clean_base).join("ext4.vhdx");

                // Kiểm tra tên tệp bắt buộc đúng ext4.vhdx
                if !vhdx_path
                    .file_name()
                    .map(|n| n == "ext4.vhdx")
                    .unwrap_or(false)
                {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: "Tên tệp đĩa ảo không phải ext4.vhdx".to_string(),
                        },
                    );
                    continue;
                }

                // Kiểm tra tồn tại
                if !vhdx_path.exists() {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-002".to_string(),
                            message: format!(
                                "Không tìm thấy tệp ext4.vhdx tại {}",
                                vhdx_path.display()
                            ),
                        },
                    );
                    continue;
                }

                // Kiểm tra thuộc tính
                if let Ok(meta) = std::fs::metadata(&vhdx_path) {
                    let attrs = meta.file_attributes();
                    // Reparse point (0x400)
                    if (attrs & 0x0000_0400) != 0 {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-010".to_string(),
                                message: "Tệp đĩa ảo là reparse point / junction / symlink"
                                    .to_string(),
                            },
                        );
                        continue;
                    }
                    // Sparse (0x200)
                    if (attrs & 0x0000_0200) != 0 {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-003".to_string(),
                                message: "Đĩa ảo có cờ sparse".to_string(),
                            },
                        );
                        continue;
                    }
                    // Compressed (0x800)
                    if (attrs & 0x0000_0800) != 0 {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-010".to_string(),
                                message: "Tệp đĩa ảo bị nén NTFS".to_string(),
                            },
                        );
                        continue;
                    }
                    // Encrypted (0x4000)
                    if (attrs & 0x0000_4000) != 0 {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-010".to_string(),
                                message: "Tệp đĩa ảo bị mã hóa EFS".to_string(),
                            },
                        );
                        continue;
                    }

                    // Kiểm tra chữ ký 8 byte vhdxfile
                    if let Err(e) = storage_core::wsl::verify_vhdx_file_signature(&vhdx_path) {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-002".to_string(),
                                message: format!("Chữ ký VHDX không hợp lệ: {}", e),
                            },
                        );
                        continue;
                    }

                    let vhdx_bytes = meta.len();
                    prepared_vhdx = Some((distro_guid, vhdx_path, vhdx_bytes));
                    send_pipe_response(&writer, &HelperResponse::Prepared { vhdx_bytes });
                } else {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-002".to_string(),
                            message: "Không đọc được metadata của tệp ext4.vhdx".to_string(),
                        },
                    );
                }
            }
            AppCommand::WslCompact => {
                let Some((_, vhdx_path, size_before)) = prepared_vhdx.clone() else {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-010".to_string(),
                            message: "Chưa gọi wsl_prepare trước khi compact".to_string(),
                        },
                    );
                    continue;
                };

                // Pha 1: Checking (kiểm tra độc quyền, tệp không bị khóa)
                send_pipe_response(
                    &writer,
                    &HelperResponse::WslProgress {
                        phase: "checking".to_string(),
                    },
                );

                let is_locked = std::fs::File::open(&vhdx_path).is_err();

                if is_locked {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-005".to_string(),
                            message: "Tệp đĩa ảo vẫn đang bị tiến trình khác khóa độc quyền (WSL chưa tắt hoàn toàn)"
                                .to_string(),
                        },
                    );
                    continue;
                }

                // Pha 2: Compacting
                send_pipe_response(
                    &writer,
                    &HelperResponse::WslProgress {
                        phase: "compacting".to_string(),
                    },
                );

                let start_time = std::time::Instant::now();
                let vhdx_str = vhdx_path.to_string_lossy();

                let script = format!(
                    "select vdisk file=\"{}\"\r\nattach vdisk readonly\r\ncompact vdisk\r\ndetach vdisk\r\nexit\r\n",
                    vhdx_str
                );

                let mut cmd = Command::new("diskpart.exe");
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());

                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-007".to_string(),
                                message: format!("Không thể khởi chạy diskpart: {}", e),
                            },
                        );
                        continue;
                    }
                };

                if let Some(mut stdin) = child.stdin.take() {
                    let mut b = script.as_bytes();
                    while !b.is_empty() {
                        if let Ok(n) = stdin.write(b) {
                            if n == 0 {
                                break;
                            }
                            b = &b[n..];
                        } else {
                            break;
                        }
                    }
                    let _ = stdin.flush();
                }

                let diskpart_out = child.wait_with_output();

                // Pha 3: Verifying & Dọn dẹp
                send_pipe_response(
                    &writer,
                    &HelperResponse::WslProgress {
                        phase: "verifying".to_string(),
                    },
                );

                // Luôn chạy thêm lượt detach vdisk để bảo đảm tệp không bị treo gắn kết
                let cleanup_script = format!(
                    "select vdisk file=\"{}\"\r\ndetach vdisk\r\nexit\r\n",
                    vhdx_str
                );
                let mut cleanup_cmd = Command::new("diskpart.exe");
                cleanup_cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                if let Ok(mut c_detach) = cleanup_cmd.spawn() {
                    if let Some(mut stdin) = c_detach.stdin.take() {
                        let mut b = cleanup_script.as_bytes();
                        while !b.is_empty() {
                            if let Ok(n) = stdin.write(b) {
                                if n == 0 {
                                    break;
                                }
                                b = &b[n..];
                            } else {
                                break;
                            }
                        }
                        let _ = stdin.flush();
                    }
                    let _ = c_detach.wait();
                }

                let (compact_ok, _msg) = match diskpart_out {
                    Ok(out) => {
                        let stdout_str = String::from_utf8_lossy(&out.stdout);
                        let is_success = out.status.success()
                            && !stdout_str.contains("DiskPart has encountered an error");
                        (is_success, stdout_str.to_string())
                    }
                    Err(e) => (false, e.to_string()),
                };

                if !compact_ok {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-007".to_string(),
                            message: "Lệnh diskpart compact vdisk thất bại".to_string(),
                        },
                    );
                    continue;
                }

                // Kiểm tra chữ ký vhdxfile sau thu gọn
                if let Err(e) = storage_core::wsl::verify_vhdx_file_signature(&vhdx_path) {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-008".to_string(),
                            message: format!("Kiểm tra chữ ký sau thu gọn thất bại: {}", e),
                        },
                    );
                    continue;
                }

                let size_after = match std::fs::metadata(&vhdx_path) {
                    Ok(m) => m.len(),
                    Err(e) => {
                        send_pipe_response(
                            &writer,
                            &HelperResponse::Error {
                                code: "E-WSL-008".to_string(),
                                message: format!("Không đọc được kích thước sau thu gọn: {}", e),
                            },
                        );
                        continue;
                    }
                };

                if size_after > size_before {
                    send_pipe_response(
                        &writer,
                        &HelperResponse::Error {
                            code: "E-WSL-008".to_string(),
                            message: format!(
                                "Kích thước đĩa ảo sau thu gọn ({}) lớn hơn trước ({})",
                                size_after, size_before
                            ),
                        },
                    );
                    continue;
                }

                let duration_ms = start_time.elapsed().as_millis() as u64;

                send_pipe_response(
                    &writer,
                    &HelperResponse::WslDone {
                        size_before,
                        size_after,
                        duration_ms,
                    },
                );
            }
            _ => {
                send_pipe_response(
                    &writer,
                    &HelperResponse::Error {
                        code: "E-WSL-010".to_string(),
                        message: "Lệnh không được hỗ trợ trong chế độ wsl-compact".to_string(),
                    },
                );
            }
        }
    }

    Ok(())
}

fn main() {
    let args_raw: Vec<String> = std::env::args().collect();
    let cli = match parse_cli_args(&args_raw) {
        Ok(c) => c,
        Err(code) => std::process::exit(code),
    };

    match cli {
        CliCommand::Scan { .. } => {
            eprintln!("Error: Legacy scan mode is disabled in S03. Use serve mode via Named Pipe.");
            std::process::exit(EXIT_INVALID_ARGS);
        }
        CliCommand::Serve {
            pipe_hex,
            parent_pid,
        } => {
            #[cfg(windows)]
            {
                if let Err(code) = run_serve_mode(&pipe_hex, parent_pid) {
                    std::process::exit(code);
                }
            }
            #[cfg(not(windows))]
            {
                let _ = (pipe_hex, parent_pid);
                std::process::exit(EXIT_INVALID_ARGS);
            }
        }
        CliCommand::ServeWslCompact {
            pipe_hex,
            parent_pid,
        } => {
            #[cfg(windows)]
            {
                if let Err(code) = run_wsl_compact_mode(&pipe_hex, parent_pid) {
                    std::process::exit(code);
                }
            }
            #[cfg(not(windows))]
            {
                let _ = (pipe_hex, parent_pid);
                std::process::exit(EXIT_INVALID_ARGS);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s02_ac_01_parse_args_strictly() {
        let good = vec![
            "elevated-helper.exe".to_string(),
            "scan".to_string(),
            "--volume".to_string(),
            "C:".to_string(),
            "--volume-id".to_string(),
            "1".to_string(),
        ];
        let res = parse_cli_args(&good).expect("good args");
        assert_eq!(
            res,
            CliCommand::Scan {
                volume_key: "C:".to_string(),
                volume_id: "1".to_string(),
                threads: None,
            }
        );

        let good_threads = vec![
            "elevated-helper.exe".to_string(),
            "scan".to_string(),
            "--volume".to_string(),
            "D:".to_string(),
            "--volume-id".to_string(),
            "vol42".to_string(),
            "--threads".to_string(),
            "4".to_string(),
        ];
        let res2 = parse_cli_args(&good_threads).expect("good threads");
        assert_eq!(
            res2,
            CliCommand::Scan {
                volume_key: "D:".to_string(),
                volume_id: "vol42".to_string(),
                threads: Some(4),
            }
        );

        // Rejections (exit code 2)
        let bad_path = vec![
            "elevated-helper.exe".to_string(),
            "scan".to_string(),
            "--volume".to_string(),
            "C:\\Windows".to_string(),
            "--volume-id".to_string(),
            "1".to_string(),
        ];
        assert_eq!(parse_cli_args(&bad_path).unwrap_err(), EXIT_INVALID_ARGS);

        let bad_vol_id = vec![
            "elevated-helper.exe".to_string(),
            "scan".to_string(),
            "--volume".to_string(),
            "C:".to_string(),
            "--volume-id".to_string(),
            "..\\hack".to_string(),
        ];
        assert_eq!(parse_cli_args(&bad_vol_id).unwrap_err(), EXIT_INVALID_ARGS);

        let missing_flag = vec![
            "elevated-helper.exe".to_string(),
            "scan".to_string(),
            "--volume".to_string(),
            "C:".to_string(),
        ];
        assert_eq!(
            parse_cli_args(&missing_flag).unwrap_err(),
            EXIT_INVALID_ARGS
        );

        let unknown_cmd = vec![
            "elevated-helper.exe".to_string(),
            "delete".to_string(),
            "--volume".to_string(),
            "C:".to_string(),
        ];
        assert_eq!(parse_cli_args(&unknown_cmd).unwrap_err(), EXIT_INVALID_ARGS);
    }

    #[test]
    fn s03_ac_01_parse_serve_args() {
        let good = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "1234".to_string(),
        ];
        let res = parse_cli_args(&good).expect("good serve args");
        assert_eq!(
            res,
            CliCommand::Serve {
                pipe_hex: "0123456789abcdef0123456789abcdef".to_string(),
                parent_pid: 1234,
            }
        );

        // Bad hex length (must be exactly 32)
        let bad_len = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "1234".to_string(),
        ];
        assert_eq!(parse_cli_args(&bad_len).unwrap_err(), EXIT_INVALID_ARGS);

        // Non-hex character in pipe
        let bad_chars = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdeg".to_string(),
            "--parent-pid".to_string(),
            "1234".to_string(),
        ];
        assert_eq!(parse_cli_args(&bad_chars).unwrap_err(), EXIT_INVALID_ARGS);

        // Invalid or zero parent-pid
        let bad_pid = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "0".to_string(),
        ];
        assert_eq!(parse_cli_args(&bad_pid).unwrap_err(), EXIT_INVALID_ARGS);

        // Extra unexpected arguments rejected
        let extra_arg = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "1234".to_string(),
            "--extra".to_string(),
        ];
        assert_eq!(parse_cli_args(&extra_arg).unwrap_err(), EXIT_INVALID_ARGS);
    }

    #[test]
    fn s02_ac_02_elevation_and_fixed_ntfs_checks() {
        let elevated = check_elevation();
        let z_fixed = check_fixed_ntfs("Z:");
        assert!(!z_fixed, "non-existent drive Z: must not be fixed NTFS");
        let _ = elevated;
    }

    #[test]
    fn s02_ac_03_progress_and_result_serialization() {
        let p = Progress {
            files: 100,
            dirs: 20,
            bytes: 50000,
            errors: 0,
            elapsed_ms: 1234,
        };
        let p_line = ProgressLine {
            phase: "reading_mft",
            files: p.files,
            dirs: p.dirs,
            bytes: p.bytes,
            elapsed_ms: p.elapsed_ms,
        };
        let p_json = serde_json::to_string(&p_line).expect("progress json");
        assert!(p_json.contains("\"phase\":\"reading_mft\""));
        assert!(p_json.contains("\"files\":100"));

        let res = ResultPayload {
            schema: 3,
            volume_key: "C:",
            files: 100,
            dirs: 20,
            bytes: 50000,
            errors: 0,
            orphans: 0,
            hardlink_secondary: 5,
            started_at: 1000,
            finished_at: 2000,
            source: "mft",
            crate_version: "0.6.0",
        };
        let res_json = serde_json::to_string(&res).expect("result json");
        assert!(res_json.contains("\"schema\":3"));
        assert!(res_json.contains("\"volume_key\":\"C:\""));
        assert!(res_json.contains("\"hardlink_secondary\":5"));
        assert!(res_json.contains("\"source\":\"mft\""));
    }

    #[test]
    fn test_s07_ac_06_parse_cli_serve_wsl_compact_args() {
        let valid_wsl_compact = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--mode".to_string(),
            "wsl-compact".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "4321".to_string(),
        ];
        let cmd = parse_cli_args(&valid_wsl_compact).expect("Phải parse được wsl-compact");
        assert_eq!(
            cmd,
            CliCommand::ServeWslCompact {
                pipe_hex: "0123456789abcdef0123456789abcdef".to_string(),
                parent_pid: 4321,
            }
        );

        // Chế độ không hợp lệ
        let invalid_mode = vec![
            "elevated-helper.exe".to_string(),
            "serve".to_string(),
            "--mode".to_string(),
            "hack-system".to_string(),
            "--pipe".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
            "--parent-pid".to_string(),
            "4321".to_string(),
        ];
        assert_eq!(
            parse_cli_args(&invalid_mode).unwrap_err(),
            EXIT_INVALID_ARGS
        );
    }
}
