use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiskKind {
    Hdd,
    Ssd,
    Unknown,
}

impl fmt::Display for DiskKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hdd => write!(f, "hdd"),
            Self::Ssd => write!(f, "ssd"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

impl DiskKind {
    pub fn from_str_case(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "hdd" => Self::Hdd,
            "ssd" => Self::Ssd,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KindSource {
    Detected,
    Override,
}

impl fmt::Display for KindSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Detected => write!(f, "detected"),
            Self::Override => write!(f, "override"),
        }
    }
}

impl KindSource {
    pub fn from_str_case(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "override" => Self::Override,
            _ => Self::Detected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub volume_id: i64,
    pub serial: String,
    pub mount_hint: Option<String>,
    pub disk_kind: DiskKind,
    pub kind_source: KindSource,
    pub fs_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileMeta {
    pub volume_id: i64,
    pub file_id: Option<u64>,
    pub path: String,
    pub name: String,
    pub ext: Option<String>,
    pub size: u64,
    pub mtime_ns: i64,
    pub nlink: u32,
    pub is_cloud_stub: bool,
    pub phys_hint: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanStats {
    pub total_files: u64,
    pub total_bytes: u64,
    pub scanned_files: u64,
    pub skipped_files: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanCommitStats {
    pub inserted: u64,
    pub updated: u64,
    pub deleted: u64,
    pub unchanged: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HashUpdate {
    pub volume_id: i64,
    pub path: String,
    pub partial_hash: Option<[u8; 32]>,
    pub full_hash: Option<[u8; 32]>,
    pub hash_algo_ver: Option<i32>,
}
