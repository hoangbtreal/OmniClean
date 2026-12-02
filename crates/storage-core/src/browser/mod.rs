//! S10 Browser Cache Cleaner module
//!
//! Provides safe inspection and cleanup of browser caches for Chrome, Edge, Brave, and Firefox.
//! All operations strictly adhere to explicit allowlists and S04 Action Engine.

pub mod allowlist;
pub mod error;
pub mod paths;
pub mod plan;
pub mod running;
pub mod scan;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use allowlist::{
    contains_forbidden_user_data_segment, is_allowed_rel_path, CHROMIUM_ALLOWED_REL_PATHS,
    FIREFOX_ALLOWED_REL_PATHS,
};
pub use error::BrowserError;
pub use paths::{BrowserPaths, SystemBrowserPaths, TestBrowserPaths};
pub use plan::browser_make_plan;
pub use running::browser_running;
pub use scan::browser_scan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserFamily {
    Chrome,
    Edge,
    Brave,
    Firefox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CleanMode {
    #[default]
    PurgeNow,
    Vault,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserDirInfo {
    pub rel_path: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserProfileInfo {
    pub name: String,
    pub path: PathBuf,
    pub dirs: Vec<BrowserDirInfo>,
    pub bytes: u64,
    pub indexeddb_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserInfo {
    pub family: BrowserFamily,
    pub name: String,
    pub running: bool,
    pub profiles: Vec<BrowserProfileInfo>,
    pub bytes: u64,
    pub indexeddb_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSelection {
    pub family: BrowserFamily,
    pub profile: String,
    pub rel_paths: Vec<String>,
}

#[cfg(test)]
mod tests;
