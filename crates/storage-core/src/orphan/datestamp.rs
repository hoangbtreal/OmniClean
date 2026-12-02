//! Detector B: Date and version-stamped orphan file detector.
//!
//! Identifies files like `service_20241115.ts`, `ButtonV2.tsx`, `auth_new.ts`, `config_final.json`
//! and checks whether a primary/canonical original counterpart exists in the directory.

use std::path::Path;

use super::platform::names_equal;
use super::{OrphanConfidence, OrphanDetector, OrphanFile, ScanPlatform};

/// Checks if a string slice consists only of ASCII digits.
fn is_all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Parses date-stamped suffix in file stem:
/// e.g. `auth_20241115` -> base `auth`, date `20241115`
/// e.g. `service-2024-11-15` -> base `service`, date `2024-11-15`
fn extract_datestamp_suffix(stem: &str) -> Option<(&str, &str)> {
    let len = stem.len();

    // 1. Check 15-char timestamp: `YYYYMMDD_HHMMSS` (e.g. `_20241115_143022`)
    if len >= 16 {
        let sep = stem.as_bytes()[len - 16];
        if sep == b'_' || sep == b'-' {
            let candidate = &stem[len - 15..];
            let parts: Vec<&str> = candidate.split('_').collect();
            if parts.len() == 2
                && parts[0].len() == 8
                && parts[1].len() == 6
                && is_all_digits(parts[0])
                && is_all_digits(parts[1])
            {
                return Some((&stem[..len - 16], candidate));
            }
        }
    }

    // 2. Check 10-char date: `YYYY-MM-DD` (e.g. `-2023-12-31` or `_2023-12-31`)
    if len >= 11 {
        let sep = stem.as_bytes()[len - 11];
        if sep == b'_' || sep == b'-' {
            let candidate = &stem[len - 10..];
            let parts: Vec<&str> = candidate.split('-').collect();
            if parts.len() == 3
                && parts[0].len() == 4
                && parts[1].len() == 2
                && parts[2].len() == 2
                && is_all_digits(parts[0])
                && is_all_digits(parts[1])
                && is_all_digits(parts[2])
            {
                return Some((&stem[..len - 11], candidate));
            }
        }
    }

    // 3. Check 8-char date: `YYYYMMDD` (e.g. `_20241115` or `-20241115`)
    if len >= 9 {
        let sep = stem.as_bytes()[len - 9];
        if sep == b'_' || sep == b'-' {
            let candidate = &stem[len - 8..];
            if is_all_digits(candidate) && candidate.starts_with("20") {
                return Some((&stem[..len - 9], candidate));
            }
        }
    }

    None
}

/// Parses version/stage suffix in file stem:
/// e.g. `Button_v2`, `ButtonV2`, `auth_new`, `config_final`, `service_temp`
fn extract_version_stage_suffix(stem: &str) -> Option<(&str, &'static str)> {
    let lower_stem = stem.to_lowercase();

    // Suffix with separator: `_new`, `-new`, `_final`, `_temp`, `_v2`, `_v3`, etc.
    let stage_suffixes = [
        ("_new", "Tệp phiên bản mới tạm thời (_new)"),
        ("-new", "Tệp phiên bản mới tạm thời (-new)"),
        ("_final", "Tệp đánh dấu kết thúc (_final)"),
        ("-final", "Tệp đánh dấu kết thúc (-final)"),
        ("_temp", "Tệp tạm thời (_temp)"),
        ("-temp", "Tệp tạm thời (-temp)"),
        ("_draft", "Tệp bản thảo tạm (_draft)"),
        ("-draft", "Tệp bản thảo tạm (-draft)"),
        ("_bak", "Tệp sao lưu (_bak)"),
        ("_tmp", "Tệp tạm (_tmp)"),
    ];

    for (sfx, desc) in &stage_suffixes {
        if lower_stem.ends_with(sfx) {
            let prefix = &stem[..stem.len() - sfx.len()];
            if !prefix.is_empty() {
                return Some((prefix, desc));
            }
        }
    }

    // Numbered version: `_v2`, `_v3`, `-v2`, `-v3`
    for sep in ['_', '-'] {
        if let Some(pos) = stem.rfind(sep) {
            let sfx = &stem[pos + 1..];
            let lower_sfx = sfx.to_lowercase();
            if (lower_sfx.starts_with('v') || lower_sfx.starts_with("ver")) && sfx.len() >= 2 {
                let num_part = if lower_sfx.starts_with("ver") {
                    &sfx[3..]
                } else {
                    &sfx[1..]
                };
                if is_all_digits(num_part) {
                    let prefix = &stem[..pos];
                    if !prefix.is_empty() {
                        return Some((prefix, "Tệp phiên bản đánh số (_v2, -v3...)"));
                    }
                }
            }
        }
    }

    // CamelCase version: `ButtonV2`, `ServiceV3`
    if stem.len() >= 4 {
        let bytes = stem.as_bytes();
        let last_idx = stem.len() - 1;
        if bytes[last_idx].is_ascii_digit() && bytes[last_idx - 1] == b'V' {
            let prefix = &stem[..stem.len() - 2];
            if !prefix.is_empty() {
                return Some((prefix, "Tệp phiên bản gắn nhãn CamelCase (V2, V3...)"));
            }
        }
    }

    None
}

/// Checks a file entry for date or version stamp orphan patterns.
#[must_use]
pub fn inspect_file_for_datestamp(
    file_path: &Path,
    size: u64,
    modified_at: u64,
    platform: &ScanPlatform,
    sibling_names: &[String],
) -> Option<OrphanFile> {
    let file_name = file_path.file_name()?.to_str()?;
    let path_obj = Path::new(file_name);
    let stem = path_obj.file_stem()?.to_str()?;
    let ext = path_obj.extension().and_then(|e| e.to_str()).unwrap_or("");

    let mut potential_orig_stem = None;
    let mut reason = String::new();

    if let Some((orig_stem, date_str)) = extract_datestamp_suffix(stem) {
        potential_orig_stem = Some(orig_stem);
        reason = format!("Tệp gắn nhãn ngày tháng ({})", date_str);
    } else if let Some((orig_stem, stage_desc)) = extract_version_stage_suffix(stem) {
        potential_orig_stem = Some(orig_stem);
        reason = stage_desc.to_string();
    }

    let orig_stem = potential_orig_stem?;
    let expected_orig_name = if ext.is_empty() {
        orig_stem.to_string()
    } else {
        format!("{}.{}", orig_stem, ext)
    };

    // Check if the expected original file actually exists in the same directory
    let case_sens = platform.is_case_sensitive();
    let original_exists = sibling_names
        .iter()
        .any(|s| names_equal(s, &expected_orig_name, case_sens));

    // If original exists -> High confidence.
    // If not, but has clear date/version stamp -> Medium confidence.
    let confidence = if original_exists {
        OrphanConfidence::High
    } else {
        OrphanConfidence::Medium
    };

    let related_file = if original_exists {
        Some(expected_orig_name)
    } else {
        None
    };

    let display_path = super::platform::normalize_display_path(&file_path.to_string_lossy());

    Some(OrphanFile {
        path: file_path.to_string_lossy().to_string(),
        display_path,
        size,
        modified_at,
        detector: OrphanDetector::DateStamp,
        confidence,
        reason,
        related_file,
        git_tracked: false,
        platform: platform.clone(),
    })
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_datestamp() {
        assert_eq!(
            extract_datestamp_suffix("service_20241115"),
            Some(("service", "20241115"))
        );
        assert_eq!(
            extract_datestamp_suffix("backup-2023-12-31"),
            Some(("backup", "2023-12-31"))
        );
        assert_eq!(extract_datestamp_suffix("normal_file"), None);
    }

    #[test]
    fn test_extract_version_stage() {
        assert_eq!(
            extract_version_stage_suffix("Button_v2").map(|(p, _)| p),
            Some("Button")
        );
        assert_eq!(
            extract_version_stage_suffix("ButtonV2").map(|(p, _)| p),
            Some("Button")
        );
        assert_eq!(
            extract_version_stage_suffix("auth_new").map(|(p, _)| p),
            Some("auth")
        );
        assert_eq!(
            extract_version_stage_suffix("config_final").map(|(p, _)| p),
            Some("config")
        );
    }

    #[test]
    fn test_inspect_file_for_datestamp_with_original_present() {
        let win = ScanPlatform::Windows;
        let p = Path::new("D:\\SEMAS\\myoffice\\ButtonV2.tsx");
        let siblings = vec!["Button.tsx".to_string(), "ButtonV2.tsx".to_string()];

        let orphan = inspect_file_for_datestamp(p, 1024, 1000, &win, &siblings).unwrap();
        assert_eq!(orphan.confidence, OrphanConfidence::High);
        assert_eq!(orphan.related_file, Some("Button.tsx".to_string()));
    }
}
