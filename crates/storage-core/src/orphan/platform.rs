//! Platform detection and path conversions for Windows, WSL2, and Linux.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanPlatform {
    Windows,
    Wsl2 { distro: String },
    UbuntuNative,
}

impl ScanPlatform {
    /// Returns true if this platform enforces case-sensitive filesystem matching.
    #[must_use]
    pub fn is_case_sensitive(&self) -> bool {
        match self {
            Self::Windows => false,
            Self::Wsl2 { .. } | Self::UbuntuNative => true,
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Windows => "windows".to_string(),
            Self::Wsl2 { distro } => format!("wsl2:{}", distro),
            Self::UbuntuNative => "ubuntu_native".to_string(),
        }
    }
}

/// Detects the target platform from a file or folder path.
#[must_use]
pub fn detect_platform(path_str: &str) -> ScanPlatform {
    let norm = path_str.replace('/', "\\");

    // Check UNC WSL path: `\\wsl$\<distro>` or `\\wsl.localhost\<distro>`
    let prefixes = [r"\\wsl$\", r"\\wsl.localhost\"];
    for prefix in &prefixes {
        if let Some(rest) = norm.strip_prefix(prefix) {
            let distro = rest.split('\\').next().unwrap_or("").trim();
            if !distro.is_empty() {
                return ScanPlatform::Wsl2 {
                    distro: distro.to_string(),
                };
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        ScanPlatform::UbuntuNative
    }

    #[cfg(not(target_os = "linux"))]
    {
        ScanPlatform::Windows
    }
}

/// Normalizes path for UI display (always uses forward slashes `/`).
#[must_use]
pub fn normalize_display_path(path: &str) -> String {
    path.replace('\\', "/")
}

/// Converts a Windows UNC WSL path (`\\wsl$\Ubuntu\home\user\...`) to Linux path (`/home/user/...`).
#[must_use]
pub fn wsl_unc_to_linux_path(unc_path: &str, distro: &str) -> Option<String> {
    let norm = unc_path.replace('/', "\\");
    let prefixes = [
        format!(r"\\wsl$\{}\", distro),
        format!(r"\\wsl.localhost\{}\", distro),
        format!(r"\\wsl$\{}", distro),
        format!(r"\\wsl.localhost\{}", distro),
    ];

    for prefix in &prefixes {
        if let Some(rest) = norm.strip_prefix(prefix) {
            let clean_rest = rest.trim_start_matches('\\').replace('\\', "/");
            return Some(format!("/{}", clean_rest));
        }
    }
    None
}

/// Converts a Linux path (`/home/user/...`) in a WSL distro to Windows UNC path (`\\wsl$\distro\home\user\...`).
#[must_use]
pub fn linux_to_wsl_unc_path(distro: &str, linux_path: &str) -> PathBuf {
    let clean = linux_path.trim_start_matches('/').replace('/', "\\");
    PathBuf::from(format!(r"\\wsl$\{}\{}", distro, clean))
}

/// Compares two path strings respecting case-sensitivity of the platform.
#[must_use]
pub fn paths_equal(a: &str, b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.eq_ignore_ascii_case(b)
    }
}

/// Tests whether a candidate base name equals a target, respecting case-sensitivity.
#[must_use]
pub fn names_equal(a: &str, b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.eq_ignore_ascii_case(b)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_platform_windows() {
        assert_eq!(
            detect_platform(r"D:\SEMAS\myoffice\src"),
            ScanPlatform::Windows
        );
        assert_eq!(
            detect_platform(r"C:\Users\DELL\test"),
            ScanPlatform::Windows
        );
    }

    #[test]
    fn test_detect_platform_wsl2() {
        assert_eq!(
            detect_platform(r"\\wsl$\Ubuntu\home\user\project"),
            ScanPlatform::Wsl2 {
                distro: "Ubuntu".to_string()
            }
        );
        assert_eq!(
            detect_platform(r"\\wsl.localhost\docker-desktop\data"),
            ScanPlatform::Wsl2 {
                distro: "docker-desktop".to_string()
            }
        );
    }

    #[test]
    fn test_wsl_unc_to_linux_path() {
        let unc = r"\\wsl$\Ubuntu\home\user\dev\app.ts";
        assert_eq!(
            wsl_unc_to_linux_path(unc, "Ubuntu"),
            Some("/home/user/dev/app.ts".to_string())
        );
    }

    #[test]
    fn test_linux_to_wsl_unc_path() {
        let linux = "/home/user/dev/app.ts";
        assert_eq!(
            linux_to_wsl_unc_path("Ubuntu", linux),
            PathBuf::from(r"\\wsl$\Ubuntu\home\user\dev\app.ts")
        );
    }

    #[test]
    fn test_paths_equal() {
        assert!(paths_equal("Button.tsx", "button.tsx", false));
        assert!(!paths_equal("Button.tsx", "button.tsx", true));
    }
}
