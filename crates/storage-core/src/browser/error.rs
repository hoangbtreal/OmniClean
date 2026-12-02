//! S10 Browser Cleaner Error definitions

use std::path::PathBuf;
use thiserror::Error;

use super::BrowserFamily;
use crate::error::ActionError;

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("E-BRW-001: Trình duyệt họ {0:?} đang chạy, vui lòng đóng hẳn trình duyệt")]
    ProcessRunning(BrowserFamily),

    #[error("E-BRW-002: Không nhận diện được hồ sơ hợp lệ tại {0}")]
    InvalidProfile(PathBuf),

    #[error("E-BRW-003: Mục chọn không còn hợp lệ khi lập kế hoạch: {0}")]
    SelectionExpired(PathBuf),

    #[error("E-BRW-004: Đường dẫn nằm ngoài danh sách cho phép (Allowlist): {0}")]
    DisallowedPath(PathBuf),

    #[error("Lỗi I/O khi thao tác trên trình duyệt: {0}")]
    Io(#[from] std::io::Error),

    #[error("Lỗi Action Engine (S04): {0}")]
    Action(#[from] ActionError),
}

impl BrowserError {
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::ProcessRunning(_) => "E-BRW-001",
            Self::InvalidProfile(_) => "E-BRW-002",
            Self::SelectionExpired(_) => "E-BRW-003",
            Self::DisallowedPath(_) => "E-BRW-004",
            Self::Io(_) => "E-IO-001",
            Self::Action(_) => "E-QUA-000",
        }
    }
}
