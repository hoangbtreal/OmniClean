//! Options and configuration for duplicate file scanner.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupOptions {
    pub volume: String,
    #[serde(default = "default_min_size")]
    pub min_size: u64,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub keep_folders: Vec<String>,
    #[serde(default)]
    pub include_appdata: bool,
    #[serde(default = "default_threads")]
    pub threads: usize,
}

fn default_min_size() -> u64 {
    1024 // 1 KiB
}

fn default_threads() -> usize {
    2
}

impl Default for DupOptions {
    fn default() -> Self {
        Self {
            volume: "C:".to_string(),
            min_size: default_min_size(),
            exclude: Vec::new(),
            keep_folders: Vec::new(),
            include_appdata: false,
            threads: default_threads(),
        }
    }
}
