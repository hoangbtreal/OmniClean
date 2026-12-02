use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupScope {
    HkcuRun,
    HklmRun,
    HklmRun32,
    FolderUser,
    FolderCommon,
}

impl StartupScope {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::HkcuRun => "HKCU Run",
            Self::HklmRun => "HKLM Run (64-bit)",
            Self::HklmRun32 => "HKLM Run (32-bit)",
            Self::FolderUser => "Thư mục khởi động người dùng",
            Self::FolderCommon => "Thư mục khởi động chung",
        }
    }

    pub fn approved_sub_key(&self) -> &'static str {
        match self {
            Self::HkcuRun => {
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
            }
            Self::HklmRun => {
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
            }
            Self::HklmRun32 => {
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
            }
            Self::FolderUser => {
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
            }
            Self::FolderCommon => {
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recommendation {
    Safe,
    Tradeoff,
    Keep,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemState {
    Enabled,
    Disabled,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupItemDto {
    pub id: String,
    pub name: String,
    pub command: String,
    pub scope: StartupScope,
    pub scope_display: String,
    pub state: ItemState,
    pub can_toggle: bool,
    pub recommendation: Recommendation,
    pub reason: String,
    pub publisher: Option<String>,
    pub file_exists: bool,
    pub target_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupChangeDto {
    pub change_id: String,
    pub item_id: String,
    pub item_name: String,
    pub timestamp: String,
    pub action: String, // "enable" | "disable"
    pub old_bytes: Vec<u8>,
    pub new_bytes: Vec<u8>,
    pub reverted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceItemDto {
    pub service_name: String,
    pub display_name: String,
    pub status: String,     // "running" | "stopped" | "paused" | "other"
    pub start_type: String, // "boot" | "system" | "auto" | "demand" | "disabled" | "unknown"
    pub binary_path: Option<String>,
    pub is_microsoft: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemDto {
    pub task_name: String,
    pub task_path: String,
    pub enabled: bool,
    pub triggers: Vec<String>,
    pub actions: Vec<String>,
}
