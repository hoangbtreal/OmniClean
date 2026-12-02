//! Detector A: Pattern-based orphan file detector.
//!
//! Matches file name patterns such as `*.backup.*`, `*.bak`, `*.old`, `*_old.*`, `*~`, `.swp`,
//! and identifies potential original files in the same directory.

use std::path::Path;

use super::platform::names_equal;
use super::{OrphanConfidence, OrphanDetector, OrphanFile, ScanPlatform};

/// Evaluates a single file name against orphan patterns.
/// If matched, returns `(reason, suggested_original_filename)`.
#[must_use]
pub fn check_pattern_orphan(
    file_name: &str,
    platform: &ScanPlatform,
) -> Option<(&'static str, Option<String>)> {
    let lower = file_name.to_lowercase();

    // 1. Emacs autosave / lock files (Linux / WSL2 specific)
    if platform.is_case_sensitive() {
        if file_name.starts_with(".#") {
            return Some(("Tệp khóa tạm Emacs (.#*)", None));
        }
        if file_name.starts_with('#') && file_name.ends_with('#') && file_name.len() > 2 {
            let orig = file_name[1..file_name.len() - 1].to_string();
            return Some(("Tệp tự động lưu Emacs (#*#)", Some(orig)));
        }
    }

    // 2. Trailing tilde (Editor backup: gedit, nano, vim, emacs)
    if file_name.ends_with('~') && file_name.len() > 1 {
        let orig = file_name[..file_name.len() - 1].to_string();
        return Some(("Tệp sao lưu tạm kết thúc bằng ~", Some(orig)));
    }

    // 3. Vim swap files: .<name>.swp, .<name>.swo, .<name>.swn
    if (lower.ends_with(".swp") || lower.ends_with(".swo") || lower.ends_with(".swn"))
        && file_name.starts_with('.')
        && file_name.len() > 5
    {
        let orig = file_name[1..file_name.len() - 4].to_string();
        return Some(("Tệp swap tạm của Vim (.swp/.swo)", Some(orig)));
    }

    // 4. OS metadata junk
    if lower == "thumbs.db" || lower == ".ds_store" || lower == "desktop.ini" {
        return Some(("Tệp siêu dữ liệu rác hệ thống (OS metadata)", None));
    }

    // 5. Extensions: .bak, .backup, .orig, .old
    let exts = [
        (".bak", "Tệp sao lưu .bak"),
        (".backup", "Tệp sao lưu .backup"),
        (".orig", "Tệp gốc tàn dư sau merge .orig"),
        (".old", "Tệp cũ .old"),
    ];
    for (ext, reason) in &exts {
        if lower.ends_with(ext) {
            let orig = file_name[..file_name.len() - ext.len()].to_string();
            return Some((reason, if orig.is_empty() { None } else { Some(orig) }));
        }
    }

    // 6. Embedded tags: `name.backup.ext`, `name.old.ext`, `name.bak.ext`
    let embedded_tags = [
        (".backup.", "Tệp sao lưu .backup.*"),
        (".old.", "Tệp cũ .old.*"),
        (".bak.", "Tệp sao lưu .bak.*"),
        ("_old.", "Tệp cũ _old.*"),
        ("_bak.", "Tệp sao lưu _bak.*"),
        ("_backup.", "Tệp sao lưu _backup.*"),
        ("_copy.", "Tệp sao chép _copy.*"),
        (" - copy.", "Tệp sao chép Windows (' - Copy')"),
        (" - copy (", "Tệp sao chép nhân bản Windows"),
    ];

    for (tag, reason) in &embedded_tags {
        if let Some(pos) = lower.find(tag) {
            // Reconstruct original: prefix before tag + dot + extension after tag
            let prefix = &file_name[..pos];
            let after_tag_idx = pos + tag.len();
            let ext_with_dot = if tag.ends_with('.') {
                &file_name[after_tag_idx - 1..]
            } else if let Some(dot_pos) = file_name[after_tag_idx..].find('.') {
                &file_name[after_tag_idx + dot_pos..]
            } else {
                ""
            };
            let orig = format!("{}{}", prefix, ext_with_dot);
            return Some((reason, if orig.is_empty() { None } else { Some(orig) }));
        }
    }

    None
}

/// Checks a file entry and constructs an `OrphanFile` if it matches pattern criteria.
#[must_use]
pub fn inspect_file_for_pattern(
    file_path: &Path,
    size: u64,
    modified_at: u64,
    platform: &ScanPlatform,
    sibling_names: &[String],
) -> Option<OrphanFile> {
    let file_name = file_path.file_name()?.to_str()?;
    let (reason, suggested_orig) = check_pattern_orphan(file_name, platform)?;

    // Check if suggested original actually exists among siblings in the same directory
    let case_sens = platform.is_case_sensitive();
    let mut related_file = None;
    if let Some(ref orig) = suggested_orig {
        if sibling_names
            .iter()
            .any(|s| names_equal(s, orig, case_sens))
        {
            related_file = Some(orig.clone());
        }
    }

    let display_path = super::platform::normalize_display_path(&file_path.to_string_lossy());

    Some(OrphanFile {
        path: file_path.to_string_lossy().to_string(),
        display_path,
        size,
        modified_at,
        detector: OrphanDetector::Pattern,
        confidence: OrphanConfidence::High,
        reason: reason.to_string(),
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
    fn test_pattern_detection() {
        let win = ScanPlatform::Windows;
        let wsl = ScanPlatform::Wsl2 {
            distro: "Ubuntu".to_string(),
        };

        // .backup.
        let res = check_pattern_orphan("auth.backup.ts", &win).unwrap();
        assert_eq!(res.1, Some("auth.ts".to_string()));

        // _old.
        let res = check_pattern_orphan("Button_old.tsx", &win).unwrap();
        assert_eq!(res.1, Some("Button.tsx".to_string()));

        // .bak
        let res = check_pattern_orphan("database.sqlite.bak", &win).unwrap();
        assert_eq!(res.1, Some("database.sqlite".to_string()));

        // Tilde
        let res = check_pattern_orphan("index.ts~", &win).unwrap();
        assert_eq!(res.1, Some("index.ts".to_string()));

        // Linux Emacs autosave
        let res = check_pattern_orphan("#main.rs#", &wsl).unwrap();
        assert_eq!(res.1, Some("main.rs".to_string()));

        // Normal files should not match
        assert!(check_pattern_orphan("main.rs", &win).is_none());
        assert!(check_pattern_orphan("App.tsx", &win).is_none());
        assert!(check_pattern_orphan("button.test.tsx", &win).is_none());
    }
}
