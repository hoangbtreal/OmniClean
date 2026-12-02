//! Error types for S11 Deep Uninstaller (`E-UNI-001` .. `E-UNI-007`)

use thiserror::Error;

use crate::error::ActionError;

#[derive(Debug, Error)]
pub enum UninstallError {
    #[error("E-UNI-001: Ứng dụng bị chặn không cho gỡ qua Omniclean: {reason}")]
    BlockedApp { reason: String },

    #[error("E-UNI-002: Không phân tích được lệnh gỡ ({detail})")]
    UnparseableCommand { detail: String },

    #[error("E-UNI-003: Lệnh gỡ sử dụng trình thông dịch script bị chặn ({interpreter})")]
    ScriptInterpreterBlocked { interpreter: String },

    #[error("E-UNI-004: Không thể khởi chạy trình gỡ cài đặt ({detail})")]
    LaunchFailed { detail: String },

    #[error("E-UNI-005: Quá trình gỡ cài đặt chưa hoàn tất hoặc bị hủy (khóa Uninstall vẫn còn)")]
    NotCompleted,

    #[error("E-UNI-006: Đường dẫn tàn dư nằm ngoài vị trí cho phép: {path}")]
    DisallowedLeftoverPath { path: String },

    #[error("E-UNI-007: Kế hoạch gỡ cài đặt đã hết hạn hoặc mã xác thực không khớp")]
    PlanInvalidOrExpired,

    #[error("Lỗi truy cập Registry: {0}")]
    Registry(String),

    #[error("Lỗi I/O: {0}")]
    Io(#[from] std::io::Error),

    #[error("Lỗi Action Engine (S04): {0}")]
    Action(#[from] ActionError),
}

impl UninstallError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::BlockedApp { .. } => "E-UNI-001",
            Self::UnparseableCommand { .. } => "E-UNI-002",
            Self::ScriptInterpreterBlocked { .. } => "E-UNI-003",
            Self::LaunchFailed { .. } => "E-UNI-004",
            Self::NotCompleted => "E-UNI-005",
            Self::DisallowedLeftoverPath { .. } => "E-UNI-006",
            Self::PlanInvalidOrExpired => "E-UNI-007",
            Self::Registry(_) => "E-UNI-002",
            Self::Io(_) => "E-UNI-002",
            Self::Action(_) => "E-QUA-000",
        }
    }
}
