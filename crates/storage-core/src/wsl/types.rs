use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WslDistro {
    pub id: String, // GUID ví dụ: {a1b2c3d4-...}
    pub name: String,
    pub version: u32,
    pub vhdx_path: String,
    pub vhdx_bytes: u64,
    pub sparse: bool,
    pub is_docker: bool,
    pub can_compact: bool,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslUsage {
    pub used_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactOptions {
    pub trim: bool,
}

impl Default for CompactOptions {
    fn default() -> Self {
        Self { trim: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm(pub bool);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslPlan {
    pub plan_id: String,
    pub plan_hash: String,
    pub expires_at: i64,
    pub distro_id: String,
    pub distro_name: String,
    pub vhdx_path: String,
    pub vhdx_bytes: u64,
    pub used_bytes: Option<u64>,
    pub estimate_reclaim: Option<u64>,
    pub steps: Vec<String>,
    pub warnings: Vec<String>,
    pub blocked: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslProgress {
    pub phase: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslResult {
    pub distro_name: String,
    pub size_before: u64,
    pub size_after: u64,
    pub reclaimed_bytes: u64,
    pub free_bytes_after: u64,
    pub duration_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum WslError {
    #[error("E-WSL-001: Không có WSL hoặc không có bản phân phối WSL2: {0}")]
    NoDistro(String),

    #[error("E-WSL-002: Không tìm thấy đĩa ảo hoặc tệp không phải VHDX hợp lệ: {0}")]
    InvalidVhdx(String),

    #[error("E-WSL-003: Đĩa là sparse, cần chuyển về thường trước bằng 'wsl --manage <distro> --set-sparse false'")]
    IsSparse(String),

    #[error("E-WSL-004: Không đủ dung lượng trống trên ổ chứa đĩa ảo (cần tối thiểu {needed} bytes, còn trống {free} bytes)")]
    InsufficientDiskSpace { needed: u64, free: u64 },

    #[error("E-WSL-005: wsl --shutdown thất bại hoặc đĩa chưa nhả sau 20 giây: {0}")]
    ShutdownFailed(String),

    #[error("E-WSL-006: Phân tích thất bại (bản phân phối không khởi động được): {0}")]
    AnalysisFailed(String),

    #[error("E-WSL-007: diskpart thất bại: {0}")]
    DiskpartFailed(String),

    #[error(
        "E-WSL-008: Kiểm tra sau thất bại (chữ ký sai, kích thước tăng, hoặc tệp bị khóa): {0}"
    )]
    PostVerificationFailed(String),

    #[error("E-WSL-009: Người dùng từ chối cấp quyền Administrator qua UAC")]
    UacDenied,

    #[error("E-WSL-010: Helper từ chối: {0}")]
    HelperRejected(String),

    #[error("E-QUA-004: Băm kế hoạch không khớp với bản đã lập")]
    PlanHashMismatch,

    #[error("E-QUA-005: Kế hoạch đã hết hạn (>10 phút)")]
    PlanExpired,

    #[error("E-QUA-006: Thiếu xác nhận rõ ràng từ người dùng (confirm = true)")]
    MissingConfirmation,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}
