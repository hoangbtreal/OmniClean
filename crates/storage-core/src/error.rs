//! Error types matching `docs/03-contracts/error-codes.md`.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("E-IDX-001: non-local or out-of-bounds DB path ({detail})")]
    NonLocalPath { detail: String },

    #[error("E-IDX-002: SQLite schema version mismatch (expected {expected}, found {found})")]
    SchemaVersionMismatch { expected: i64, found: i64 },

    #[error("E-IDX-003: scan already running on volume `{volume_key}`")]
    ScanAlreadyRunning { volume_key: String },

    #[error("E-IDX-004: volume `{volume_key}` not found")]
    VolumeNotFound { volume_key: String },

    #[error("E-IDX-005: scan cancelled on volume `{volume_key}`")]
    ScanCancelled { volume_key: String },

    #[error("E-IDX-006: DB write or swap error ({detail})")]
    DbWrite { detail: String },

    #[error("E-IDX-007: no complete index ready for volume `{volume_key}`")]
    IndexNotReady { volume_key: String },

    #[error("E-APP-001: appdata refused to delete file ({detail})")]
    AppDataDeleteDenied { detail: String },

    #[error("E-HLP-001: user declined UAC elevation prompt")]
    HelperUacDenied,

    #[error("E-HLP-002: elevated helper binary not found ({detail})")]
    HelperNotFound { detail: String },

    #[error("E-HLP-003: elevated helper exited with code {exit_code} ({detail})")]
    HelperFailed { exit_code: i32, detail: String },

    #[error("E-HLP-004: elevated helper timed out without progress ({detail})")]
    HelperTimeout { detail: String },

    #[error("E-HLP-005: elevated helper produced invalid DB ({detail})")]
    HelperDbInvalid { detail: String },

    #[error("E-MFT-001: volume `{volume_key}` is not fixed NTFS ({detail})")]
    NotFixedNtfs { volume_key: String, detail: String },

    #[error("E-MFT-002: failed to read MFT ({detail})")]
    MftReadFailed { detail: String },

    #[error("E-MFT-003: MFT orphan records exceeded 1% ({orphans} / {files})")]
    MftInconsistentOrphans { orphans: u64, files: u64 },

    #[error("E-HLP-006: elevated helper exited due to idle timeout")]
    HelperIdleTimeout,

    #[error("E-USN-001: USN change journal not active on volume `{volume_key}`")]
    UsnNotActive { volume_key: String },

    #[error("E-USN-002: USN cursor invalid or journal recreated ({detail})")]
    UsnCursorInvalid { detail: String },

    #[error("E-USN-003: delta records count {records} exceeds 200,000 threshold")]
    UsnThresholdExceeded { records: u64 },

    #[error("E-USN-004: delta record file_id {file_id} has orphan parent_id {parent_id}")]
    UsnOrphanParent { file_id: u64, parent_id: u64 },

    #[error("E-USN-005: hardlink event detected on file_id {file_id}")]
    UsnHardlinkDetected { file_id: u64 },

    #[error("E-PIPE-001: named pipe authentication failed ({detail})")]
    PipeAuthFailed { detail: String },

    #[error("E-PIPE-002: named pipe framing or protocol violation ({detail})")]
    PipeProtocolError { detail: String },

    #[error("E-PIPE-003: named pipe response timed out ({detail})")]
    PipeTimeout { detail: String },
    #[error("E-IDX-008: database operation error ({detail})")]
    DatabaseError { detail: String },

    #[error("E-IDX-009: file scan failed ({detail})")]
    ScanFailed { detail: String },
}

impl IndexError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NonLocalPath { .. } => "E-IDX-001",
            Self::SchemaVersionMismatch { .. } => "E-IDX-002",
            Self::ScanAlreadyRunning { .. } => "E-IDX-003",
            Self::VolumeNotFound { .. } => "E-IDX-004",
            Self::ScanCancelled { .. } => "E-IDX-005",
            Self::DbWrite { .. } => "E-IDX-006",
            Self::IndexNotReady { .. } => "E-IDX-007",
            Self::AppDataDeleteDenied { .. } => "E-APP-001",
            Self::HelperUacDenied => "E-HLP-001",
            Self::HelperNotFound { .. } => "E-HLP-002",
            Self::HelperFailed { .. } => "E-HLP-003",
            Self::HelperTimeout { .. } => "E-HLP-004",
            Self::HelperDbInvalid { .. } => "E-HLP-005",
            Self::HelperIdleTimeout => "E-HLP-006",
            Self::NotFixedNtfs { .. } => "E-MFT-001",
            Self::MftReadFailed { .. } => "E-MFT-002",
            Self::MftInconsistentOrphans { .. } => "E-MFT-003",
            Self::UsnNotActive { .. } => "E-USN-001",
            Self::UsnCursorInvalid { .. } => "E-USN-002",
            Self::UsnThresholdExceeded { .. } => "E-USN-003",
            Self::UsnOrphanParent { .. } => "E-USN-004",
            Self::UsnHardlinkDetected { .. } => "E-USN-005",
            Self::PipeAuthFailed { .. } => "E-PIPE-001",
            Self::PipeProtocolError { .. } => "E-PIPE-002",
            Self::PipeTimeout { .. } => "E-PIPE-003",
            Self::DatabaseError { .. } => "E-IDX-008",
            Self::ScanFailed { .. } => "E-IDX-009",
        }
    }
}

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("E-QUA-001: target blocked by safety guard ({detail})")]
    BlockedByGuard { detail: String },

    #[error("E-QUA-002: cannot create quarantine vault on volume `{volume_key}` ({detail})")]
    CannotCreateVault { volume_key: String, detail: String },

    #[error("E-QUA-003: target metadata changed since plan ({detail})")]
    MetadataChanged { detail: String },

    #[error("E-QUA-004: plan hash mismatch (expected `{expected}`, got `{got}`)")]
    PlanHashMismatch { expected: String, got: String },

    #[error("E-QUA-005: plan expired or not found (`{plan_id}`)")]
    PlanExpired { plan_id: String },

    #[error("E-QUA-006: purge rejected: path outside vault or missing confirmation ({detail})")]
    PurgeRejected { detail: String },

    #[error("E-QUA-007: restore destination occupied ({detail})")]
    DestinationOccupied { detail: String },

    #[error("E-QUA-008: file or directory is locked by another process ({detail})")]
    Locked { detail: String },

    #[error("E-QUA-009: item unverified in recycle bin ({detail})")]
    RecycleUnverified { detail: String },

    #[error("E-QUA-010: cross-volume action denied (`{from}` -> `{to}`)")]
    CrossVolumeDenied { from: String, to: String },

    #[error("E-QUA-011: precondition failed for `{path}` ({detail})")]
    PreconditionFailed { path: String, detail: String },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

impl ActionError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BlockedByGuard { .. } => "E-QUA-001",
            Self::CannotCreateVault { .. } => "E-QUA-002",
            Self::MetadataChanged { .. } => "E-QUA-003",
            Self::PlanHashMismatch { .. } => "E-QUA-004",
            Self::PlanExpired { .. } => "E-QUA-005",
            Self::PurgeRejected { .. } => "E-QUA-006",
            Self::DestinationOccupied { .. } => "E-QUA-007",
            Self::Locked { .. } => "E-QUA-008",
            Self::RecycleUnverified { .. } => "E-QUA-009",
            Self::CrossVolumeDenied { .. } => "E-QUA-010",
            Self::PreconditionFailed { .. } => "E-QUA-011",
            Self::Io(_) => "E-QUA-006",
        }
    }
}

#[derive(Debug, Error)]
pub enum DupError {
    #[error("E-DUP-001: cannot delete all members of duplicate group ({group_id})")]
    AllMembersDeleted { group_id: i64 },

    #[error("E-DUP-002: group member changed or missing when planning ({path})")]
    MemberChangedOrMissing { path: String },

    #[error("E-DUP-003: duplicate scan already running on volume `{volume_key}`")]
    ScanAlreadyRunning { volume_key: String },

    #[error("E-DUP-004: no complete index ready for volume `{volume_key}`")]
    IndexNotReady { volume_key: String },

    #[error("Run not found: {run_id}")]
    RunNotFound { run_id: i64 },

    #[error("Group not found: {group_id}")]
    GroupNotFound { group_id: i64 },

    #[error("Scan cancelled")]
    Cancelled,

    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Action engine error: {0}")]
    Action(#[from] ActionError),

    #[error("Internal dedupe error: {0}")]
    Internal(String),
}

impl DupError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::AllMembersDeleted { .. } => "E-DUP-001",
            Self::MemberChangedOrMissing { .. } => "E-DUP-002",
            Self::ScanAlreadyRunning { .. } => "E-DUP-003",
            Self::IndexNotReady { .. } => "E-DUP-004",
            Self::Action(a) => a.code(),
            _ => "E-DUP-UNKNOWN",
        }
    }
}

#[derive(Debug, Error)]
pub enum DevError {
    #[error("E-DEV-001: no complete index ready for volume `{volume_key}` ({detail})")]
    NoCompleteIndex { volume_key: String, detail: String },

    #[error("E-DEV-002: git command timed out after 20s for project `{path}`")]
    GitTimeout { path: String, detail: String },

    #[error("E-DEV-003: candidate is no longer valid or changed ({path}): {detail}")]
    CandidateInvalid { path: String, detail: String },

    #[error("DevClean run `{run_id}` not found")]
    RunNotFound { run_id: i64 },

    #[error("Scan cancelled")]
    Cancelled,

    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Action engine error: {0}")]
    Action(#[from] ActionError),

    #[error("Internal devclean error: {0}")]
    Internal(String),
}

impl DevError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoCompleteIndex { .. } => "E-DEV-001",
            Self::GitTimeout { .. } => "E-DEV-002",
            Self::CandidateInvalid { .. } => "E-DEV-003",
            Self::RunNotFound { .. } => "E-DEV-003",
            Self::Cancelled => "E-DEV-CANCEL",
            Self::Db(_) => "E-DEV-DB",
            Self::Io(_) => "E-DEV-IO",
            Self::Action(a) => a.code(),
            Self::Internal(_) => "E-DEV-INTERNAL",
        }
    }
}

impl From<rusqlite::Error> for IndexError {
    fn from(err: rusqlite::Error) -> Self {
        Self::DbWrite {
            detail: err.to_string(),
        }
    }
}

#[derive(Debug, Error)]
pub enum StartupError {
    #[error("E-STU-001: Không được phép tắt mục khởi động được đánh dấu giữ lại ({detail})")]
    KeepViolation { detail: String },

    #[error(
        "E-STU-002: Thao tác ghi registry ngoài phạm vi StartupApproved bị từ chối ({detail})"
    )]
    DisallowedRegistryWrite { detail: String },

    #[error("E-STU-003: Trạng thái mục khởi động đã thay đổi ngoài dự kiến (kỳ vọng `{expected}`, thực tế `{actual}`)")]
    ConcurrentModification { expected: String, actual: String },

    #[error(
        "E-STU-004: Tệp cấu hình tri thức khởi động bị hỏng hoặc không đúng định dạng ({detail})"
    )]
    InvalidKnowledgeBase { detail: String },

    #[error("E-STU-005: Không thể đọc cấu hình dịch vụ hoặc tác vụ ({detail})")]
    ReadFailed { detail: String },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl StartupError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::KeepViolation { .. } => "E-STU-001",
            Self::DisallowedRegistryWrite { .. } => "E-STU-002",
            Self::ConcurrentModification { .. } => "E-STU-003",
            Self::InvalidKnowledgeBase { .. } => "E-STU-004",
            Self::ReadFailed { .. } => "E-STU-005",
            Self::Io(_) => "E-STU-IO",
            Self::Json(_) => "E-STU-JSON",
            Self::Internal(_) => "E-STU-INTERNAL",
        }
    }
}

#[derive(Debug, Error)]
pub enum DupxError {
    #[error("E-DUPX-001: volume rejected: `{volume_key}` ({detail})")]
    VolumeRejected { volume_key: String, detail: String },

    #[error("E-DUPX-002: volume `{volume_key}` changed (serial mismatch or missing): `{detail}`")]
    VolumeChanged { volume_key: String, detail: String },

    #[error("E-DUPX-003: volume `{volume_key}` has incomplete index ({detail})")]
    IndexNotReady { volume_key: String, detail: String },

    #[error("E-DUPX-004: group `{group_id}` only has keep member on removable volume; requires explicit user choice")]
    NeedsChoiceRemovable { group_id: i64 },

    #[error("E-DUPX-005: cross-volume dedupe scan already running ({detail})")]
    ScanAlreadyRunning { detail: String },

    #[error("E-DUP-001: cannot delete all members of group `{group_id}`")]
    AllMembersDeleted { group_id: i64 },

    #[error("E-DUP-002: group member changed or missing when planning (`{path}`)")]
    MemberChangedOrMissing { path: String },

    #[error("Run not found: {run_id}")]
    RunNotFound { run_id: i64 },

    #[error("Group not found: {group_id}")]
    GroupNotFound { group_id: i64 },

    #[error("Scan cancelled")]
    Cancelled,

    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Action engine error: {0}")]
    Action(#[from] ActionError),

    #[error("Internal cross-dedupe error: {0}")]
    Internal(String),
}

impl DupxError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::VolumeRejected { .. } => "E-DUPX-001",
            Self::VolumeChanged { .. } => "E-DUPX-002",
            Self::IndexNotReady { .. } => "E-DUPX-003",
            Self::NeedsChoiceRemovable { .. } => "E-DUPX-004",
            Self::ScanAlreadyRunning { .. } => "E-DUPX-005",
            Self::AllMembersDeleted { .. } => "E-DUP-001",
            Self::MemberChangedOrMissing { .. } => "E-DUP-002",
            Self::Action(a) => a.code(),
            _ => "E-DUPX-UNKNOWN",
        }
    }
}

#[derive(Debug, Error)]
pub enum OrphanError {
    #[error("E-ORPH-001: Target path not found or invalid: {detail}")]
    InvalidPath { detail: String },

    #[error("E-ORPH-002: WSL command error: {detail}")]
    WslError { detail: String },

    #[error("E-ORPH-CANCEL: Scan cancelled")]
    Cancelled,

    #[error("E-ORPH-LOCKED: Item locked by another process: {detail}")]
    Locked { detail: String },

    #[error("E-ORPH-TRASH: Trash operation failed: {detail}")]
    TrashFailed { detail: String },

    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl OrphanError {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPath { .. } => "E-ORPH-001",
            Self::WslError { .. } => "E-ORPH-002",
            Self::Cancelled => "E-ORPH-CANCEL",
            Self::Locked { .. } => "E-ORPH-LOCKED",
            Self::TrashFailed { .. } => "E-ORPH-TRASH",
            Self::Db(_) => "E-ORPH-DB",
            Self::Io(_) => "E-ORPH-IO",
            Self::Internal(_) => "E-ORPH-INTERNAL",
        }
    }
}
