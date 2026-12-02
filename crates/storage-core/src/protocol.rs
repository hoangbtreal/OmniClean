//! IPC Named Pipe Framing and Protocol Codec for MyOffice OmniCleaner (S03).
//!
//! Provides binary length-prefixed JSON framing and structured message parsing
//! for communication between the unprivileged Tauri App and `elevated-helper`.
//!
//! Spec S03 §6.2, §6.3, ADR-006.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

/// Maximum allowed payload size per frame: 8 MiB.
pub const MAX_FRAME_LEN: usize = 8 * 1024 * 1024;

/// Supported IPC wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// IPC protocol errors.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("E-PIPE-002: Frame size {0} exceeds maximum limit 8 MiB")]
    FrameTooLarge(usize),

    #[error("E-PIPE-002: Unexpected EOF reading frame")]
    UnexpectedEof,

    #[error("E-PIPE-002: Invalid UTF-8 JSON payload: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),

    #[error("E-PIPE-002: JSON serialization or deserialization failed: {0}")]
    JsonError(#[from] serde_json::Error),

    #[error("E-PIPE-001: First command must be hello, received unexpected command")]
    CommandBeforeHello,

    #[error("E-PIPE-002: Unsupported protocol version {0}")]
    UnsupportedProtocol(u32),

    #[error("E-PIPE-002: I/O error during frame exchange: {0}")]
    Io(#[from] std::io::Error),
}

/// Commands sent from unprivileged App to `elevated-helper`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AppCommand {
    Hello {
        proto: u32,
        app_pid: u32,
    },
    Scan {
        volume_key: String,
        volume_id: String,
    },
    Delta {
        volume_key: String,
        journal_id: u64,
        usn_next: i64,
    },
    Status,
    Cancel,
    Shutdown,
    WslPrepare {
        distro_guid: String,
    },
    WslCompact,
}

/// A compact positional scan record item:
/// `[kind, file_id, parent_id, name, size, created_at, modified_at, attrs, nlink, link_secondary]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanRecordItem(
    pub u8,     // 0 = dir, 1 = file
    pub u64,    // file_id (48-bit MFT record)
    pub u64,    // parent_id
    pub String, // name
    pub u64,    // size in bytes
    pub i64,    // created_at seconds UTC
    pub i64,    // modified_at seconds UTC
    pub u32,    // file attributes
    pub u32,    // nlink
    pub bool,   // link_secondary (flag 16)
);

/// A compact positional delta event item:
/// `[op, file_id, parent_id, name, is_dir, size, created_at, modified_at, attrs, nlink]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaEventItem(
    pub u8,     // 0 = delete, 1 = create or update
    pub u64,    // file_id
    pub u64,    // parent_id
    pub String, // name
    pub bool,   // is_dir
    pub u64,    // size
    pub i64,    // created_at seconds UTC
    pub i64,    // modified_at seconds UTC
    pub u32,    // file attributes
    pub u32,    // nlink
);

/// Detailed completion payload returned by `elevated-helper`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DonePayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,

    // Fields for scan completion
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orphans: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardlink_secondary: Option<u64>,

    // Fields for USN Journal tracking (CR-003)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub journal_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usn_start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usn_next: Option<i64>,

    // Fields for delta completion
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_read: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_touched: Option<u64>,
}

/// Responses sent from `elevated-helper` to App.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "res", rename_all = "snake_case")]
pub enum HelperResponse {
    Ready {
        helper_version: String,
        proto: u32,
    },
    Progress {
        phase: String,
        files: u64,
        dirs: u64,
        bytes: u64,
        elapsed_ms: u64,
    },
    Records {
        data: Vec<ScanRecordItem>,
    },
    Events {
        data: Vec<DeltaEventItem>,
    },
    State {
        busy: bool,
        idle_secs: u64,
    },
    Prepared {
        vhdx_bytes: u64,
    },
    WslProgress {
        phase: String,
    },
    WslDone {
        size_before: u64,
        size_after: u64,
        duration_ms: u64,
    },
    Done(DonePayload),
    Error {
        code: String,
        message: String,
    },
}

/// Writes a 4-byte length-prefixed frame to the writer.
pub fn write_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), ProtocolError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let len_prefix = (payload.len() as u32).to_le_bytes();
    writer.write_all(&len_prefix)?;
    writer.write_all(payload)?;
    writer.flush()?;
    Ok(())
}

/// Reads a 4-byte length-prefixed frame from the reader.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<Vec<u8>, ProtocolError> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(ProtocolError::UnexpectedEof);
        }
        Err(e) => return Err(ProtocolError::Io(e)),
    }
    let frame_len = u32::from_le_bytes(len_buf) as usize;
    if frame_len > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge(frame_len));
    }

    let mut buf = vec![0u8; frame_len];
    reader.read_exact(&mut buf).map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            ProtocolError::UnexpectedEof
        } else {
            ProtocolError::Io(e)
        }
    })?;
    Ok(buf)
}

/// Serializes and sends an `AppCommand` as a framed message.
pub fn send_command<W: Write>(writer: &mut W, cmd: &AppCommand) -> Result<(), ProtocolError> {
    let bytes = serde_json::to_vec(cmd)?;
    write_frame(writer, &bytes)
}

/// Reads and deserializes an `AppCommand` from a framed message.
pub fn recv_command<R: Read>(reader: &mut R) -> Result<AppCommand, ProtocolError> {
    let frame = read_frame(reader)?;
    let cmd = serde_json::from_slice::<AppCommand>(&frame)?;
    Ok(cmd)
}

/// Serializes and sends a `HelperResponse` as a framed message.
pub fn send_response<W: Write>(writer: &mut W, res: &HelperResponse) -> Result<(), ProtocolError> {
    let bytes = serde_json::to_vec(res)?;
    write_frame(writer, &bytes)
}

/// Reads and deserializes a `HelperResponse` from a framed message.
pub fn recv_response<R: Read>(reader: &mut R) -> Result<HelperResponse, ProtocolError> {
    let frame = read_frame(reader)?;
    let res = serde_json::from_slice::<HelperResponse>(&frame)?;
    Ok(res)
}

/// Connection handshake state tracker on the helper side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperHandshakeState {
    AwaitingHello,
    Ready,
}

impl HelperHandshakeState {
    pub fn new() -> Self {
        Self::AwaitingHello
    }

    /// Validates an incoming command against handshake invariants.
    pub fn handle_command(&mut self, cmd: &AppCommand) -> Result<(), ProtocolError> {
        match (*self, cmd) {
            (Self::AwaitingHello, AppCommand::Hello { proto, .. }) => {
                if *proto != PROTOCOL_VERSION {
                    return Err(ProtocolError::UnsupportedProtocol(*proto));
                }
                *self = Self::Ready;
                Ok(())
            }
            (Self::AwaitingHello, _) => Err(ProtocolError::CommandBeforeHello),
            (Self::Ready, _) => Ok(()),
        }
    }
}

impl Default for HelperHandshakeState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn s03_ac_03_roundtrip_commands_and_responses() {
        let commands = vec![
            AppCommand::Hello {
                proto: 1,
                app_pid: 1234,
            },
            AppCommand::Scan {
                volume_key: "C:".to_string(),
                volume_id: "vol_1".to_string(),
            },
            AppCommand::Delta {
                volume_key: "C:".to_string(),
                journal_id: 999888,
                usn_next: 1234567,
            },
            AppCommand::Status,
            AppCommand::Cancel,
            AppCommand::Shutdown,
        ];

        for cmd in commands {
            let mut buf = Vec::new();
            send_command(&mut buf, &cmd).expect("send_command failed");
            let mut cursor = Cursor::new(buf);
            let decoded = recv_command(&mut cursor).expect("recv_command failed");
            assert_eq!(cmd, decoded);
        }

        let responses = vec![
            HelperResponse::Ready {
                helper_version: "0.1.0".to_string(),
                proto: 1,
            },
            HelperResponse::Progress {
                phase: "scanning".to_string(),
                files: 100,
                dirs: 10,
                bytes: 102400,
                elapsed_ms: 50,
            },
            HelperResponse::Records {
                data: vec![ScanRecordItem(
                    1,
                    1001,
                    5,
                    "test.txt".to_string(),
                    500,
                    1700000000,
                    1700000001,
                    32,
                    1,
                    false,
                )],
            },
            HelperResponse::Events {
                data: vec![DeltaEventItem(
                    1,
                    1001,
                    5,
                    "test.txt".to_string(),
                    false,
                    500,
                    1700000000,
                    1700000001,
                    32,
                    1,
                )],
            },
            HelperResponse::State {
                busy: false,
                idle_secs: 5,
            },
            HelperResponse::Done(DonePayload {
                files: Some(10),
                dirs: Some(2),
                bytes: Some(2048),
                journal_id: Some(42),
                usn_start: Some(100),
                ..Default::default()
            }),
            HelperResponse::Error {
                code: "E-USN-001".to_string(),
                message: "Journal not active".to_string(),
            },
        ];

        for res in responses {
            let mut buf = Vec::new();
            send_response(&mut buf, &res).expect("send_response failed");
            let mut cursor = Cursor::new(buf);
            let decoded = recv_response(&mut cursor).expect("recv_response failed");
            assert_eq!(res, decoded);
        }
    }

    #[test]
    fn s03_ac_03_rejects_oversized_frame_without_allocation() {
        // Create a 4-byte header indicating 9 MiB
        let oversized = (MAX_FRAME_LEN as u32 + 1024).to_le_bytes();
        let mut cursor = Cursor::new(oversized);
        let err = read_frame(&mut cursor).unwrap_err();
        match err {
            ProtocolError::FrameTooLarge(len) => assert_eq!(len, MAX_FRAME_LEN + 1024),
            other => panic!("expected FrameTooLarge, got {:?}", other),
        }
    }

    #[test]
    fn s03_ac_03_rejects_command_before_hello_or_unsupported_proto() {
        let mut state = HelperHandshakeState::new();

        // 1. Any command before hello must fail with CommandBeforeHello
        let scan_cmd = AppCommand::Scan {
            volume_key: "C:".to_string(),
            volume_id: "vol_1".to_string(),
        };
        let err = state.handle_command(&scan_cmd).unwrap_err();
        assert!(matches!(err, ProtocolError::CommandBeforeHello));

        // 2. Hello with unsupported proto must fail
        let bad_proto = AppCommand::Hello {
            proto: 99,
            app_pid: 100,
        };
        let err = state.handle_command(&bad_proto).unwrap_err();
        assert!(matches!(err, ProtocolError::UnsupportedProtocol(99)));

        // 3. Valid hello transitions to Ready
        let valid_hello = AppCommand::Hello {
            proto: 1,
            app_pid: 100,
        };
        state
            .handle_command(&valid_hello)
            .expect("valid hello should succeed");
        assert_eq!(state, HelperHandshakeState::Ready);

        // 4. In Ready state, other commands succeed
        state
            .handle_command(&scan_cmd)
            .expect("commands in Ready state should succeed");
    }

    #[test]
    fn s03_ac_03_fuzz_100k_random_payloads_never_panic() {
        // Fast deterministic LCG PRNG for fuzzing (no extra crate dependency)
        let mut rng_state: u64 = 0x853c49e6748fea9b;
        let mut next_u32 = || -> u32 {
            rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (rng_state >> 32) as u32
        };

        const ITERATIONS: usize = 100_000;
        let mut raw_buf = Vec::with_capacity(512);

        for _ in 0..ITERATIONS {
            raw_buf.clear();
            let mode = next_u32() % 4;

            match mode {
                0 => {
                    // Random length header + random bytes
                    let claimed_len = next_u32() % 2048;
                    raw_buf.extend_from_slice(&claimed_len.to_le_bytes());
                    let actual_len = (next_u32() % 256) as usize;
                    for _ in 0..actual_len {
                        raw_buf.push((next_u32() & 0xFF) as u8);
                    }
                }
                1 => {
                    // Valid length header + random non-JSON bytes
                    let actual_len = ((next_u32() % 128) + 1) as usize;
                    raw_buf.extend_from_slice(&(actual_len as u32).to_le_bytes());
                    for _ in 0..actual_len {
                        raw_buf.push((next_u32() & 0xFF) as u8);
                    }
                }
                2 => {
                    // Valid length header + malformed JSON strings
                    let malformed_snippets = [
                        r#"{"cmd": "unknown"}"#,
                        r#"{"cmd": 123}"#,
                        r#"{"res": "unknown_res"}"#,
                        r#"{"cmd": "hello""#,
                        r#"{"cmd": "scan", "volume_key": null}"#,
                        r#"null"#,
                        r#"[]"#,
                        r#""string""#,
                        r#"{"cmd": "hello", "proto": "one"}"#,
                    ];
                    let snippet =
                        malformed_snippets[(next_u32() as usize) % malformed_snippets.len()];
                    raw_buf.extend_from_slice(&(snippet.len() as u32).to_le_bytes());
                    raw_buf.extend_from_slice(snippet.as_bytes());
                }
                _ => {
                    // Truncated headers (0..3 bytes)
                    let header_len = (next_u32() % 4) as usize;
                    for _ in 0..header_len {
                        raw_buf.push((next_u32() & 0xFF) as u8);
                    }
                }
            }

            // Fuzz recv_command
            let mut cursor = Cursor::new(&raw_buf);
            let _ = recv_command(&mut cursor);

            // Fuzz recv_response
            let mut cursor = Cursor::new(&raw_buf);
            let _ = recv_response(&mut cursor);

            // Fuzz direct read_frame
            let mut cursor = Cursor::new(&raw_buf);
            let _ = read_frame(&mut cursor);
        }
    }
}
