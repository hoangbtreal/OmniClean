//! S10 Browser Paths abstraction (`BrowserPaths`)

use std::path::PathBuf;

pub trait BrowserPaths: Send + Sync {
    fn local_appdata(&self) -> Option<PathBuf>;
    fn roaming_appdata(&self) -> Option<PathBuf>;
}

/// Real Windows paths using environment variables
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemBrowserPaths;

impl BrowserPaths for SystemBrowserPaths {
    fn local_appdata(&self) -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }

    fn roaming_appdata(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
}

/// Mock paths for sandbox integration testing
#[derive(Debug, Clone)]
pub struct TestBrowserPaths {
    pub local: PathBuf,
    pub roaming: PathBuf,
}

impl TestBrowserPaths {
    pub fn new(local: PathBuf, roaming: PathBuf) -> Self {
        Self { local, roaming }
    }
}

impl BrowserPaths for TestBrowserPaths {
    fn local_appdata(&self) -> Option<PathBuf> {
        Some(self.local.clone())
    }

    fn roaming_appdata(&self) -> Option<PathBuf> {
        Some(self.roaming.clone())
    }
}
