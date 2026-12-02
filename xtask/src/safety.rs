use anyhow::{bail, Result};
use std::fs;
use std::path::Path;

const FORBIDDEN_TOKENS: &[&str] = &[
    "open_stream",
    "create_dir",
    "remove_file",
    "remove_dir",
    "File::create",
    "fs::write",
    "write_all(",
    "write(true)",
];

const FORBIDDEN_WSL_TOKENS: &[&str] = &["--allow-unsafe", "--set-sparse true"];

const FORBIDDEN_STARTUP_TOKENS: &[&str] = &[
    "ChangeServiceConfig",
    "ControlService",
    "DeleteService",
    "CreateService",
];

/// Audits `crates/elevated-helper/src` to guarantee the elevated daemon
/// contains zero file write, create, or delete calls, and zero `open_stream` (S03-AC-15).
pub fn audit_elevated_helper_source(src_dir: &Path) -> Result<()> {
    if !src_dir.exists() {
        bail!("Source dir {:?} does not exist", src_dir);
    }
    let mut files = Vec::new();
    collect_rs_files(src_dir, &mut files)?;

    for file in &files {
        let content = fs::read_to_string(file)?;
        check_source_content(&content, &file.display().to_string())?;
    }
    Ok(())
}

/// Audits `crates/` and `src-tauri/` to guarantee zero forbidden WSL operations (S07-AC-13).
pub fn audit_wsl_safety(src_dir: &Path) -> Result<()> {
    if !src_dir.exists() {
        bail!("Source dir {:?} does not exist", src_dir);
    }
    let mut files = Vec::new();
    collect_code_files(src_dir, &mut files)?;

    for file in &files {
        let file_str = file.display().to_string();
        if file_str.contains("safety.rs")
            || file_str.contains("docs")
            || file_str.contains("target")
        {
            continue;
        }
        let content = fs::read_to_string(file)?;
        let stripped = strip_comments(&content);
        for token in FORBIDDEN_WSL_TOKENS {
            if stripped.contains(token) {
                bail!(
                    "S07-AC-13 VIOLATION in {}: forbidden token `{}` found in source code",
                    file_str,
                    token
                );
            }
        }
    }
    Ok(())
}

/// Audits `crates/` and `src-tauri/` to guarantee zero forbidden Startup / Service mutations (S08-AC-09, S08-AC-10).
pub fn audit_startup_safety(src_dir: &Path) -> Result<()> {
    if !src_dir.exists() {
        bail!("Source dir {:?} does not exist", src_dir);
    }
    let mut files = Vec::new();
    collect_code_files(src_dir, &mut files)?;

    for file in &files {
        let file_str = file.display().to_string();
        if file_str.contains("safety.rs")
            || file_str.contains("docs")
            || file_str.contains("target")
        {
            continue;
        }
        let content = fs::read_to_string(file)?;
        let stripped = strip_comments(&content);
        for token in FORBIDDEN_STARTUP_TOKENS {
            if stripped.contains(token) {
                bail!(
                    "S08 SAFETY VIOLATION in {}: forbidden mutating service API `{}` found in source code",
                    file_str,
                    token
                );
            }
        }
    }
    Ok(())
}

fn collect_code_files(dir: &Path, list: &mut Vec<std::path::PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name != "target" && name != "node_modules" && name != ".git" {
                collect_code_files(&path, list)?;
            }
        } else {
            let ext = path.extension().and_then(|s| s.to_str());
            if ext == Some("rs") || ext == Some("ts") || ext == Some("tsx") {
                list.push(path);
            }
        }
    }
    Ok(())
}

fn collect_rs_files(dir: &Path, list: &mut Vec<std::path::PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, list)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            list.push(path);
        }
    }
    Ok(())
}

pub fn check_source_content(content: &str, file_name: &str) -> Result<()> {
    let stripped = strip_comments(content);
    for token in FORBIDDEN_TOKENS {
        if stripped.contains(token) {
            bail!(
                "S03-AC-15 VIOLATION in {}: forbidden token `{}` found in elevated-helper",
                file_name,
                token
            );
        }
    }
    Ok(())
}

fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' {
            if let Some(&'/') = chars.peek() {
                chars.next();
                for next_c in chars.by_ref() {
                    if next_c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
                continue;
            } else if let Some(&'*') = chars.peek() {
                chars.next();
                while let Some(next_c) = chars.next() {
                    if next_c == '*' && chars.peek() == Some(&'/') {
                        chars.next();
                        break;
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// S11-AC-05 & S11-AC-10: Audit `uninstall` module:
/// - Zero registry write/delete APIs (`RegSetValue`, `RegDeleteKey`, `RegDeleteValue`, `RegCreateKey`)
/// - Zero `cmd /c`
/// - `ShellExecuteExW` only allowed inside `uninstall/run.rs`
pub fn audit_uninstall_safety(crates_dir: &Path) -> Result<()> {
    if !crates_dir.exists() {
        return Ok(());
    }
    let mut files = Vec::new();
    collect_rs_files(crates_dir, &mut files)?;

    let forbidden_reg_write = [
        "RegSetValue",
        "RegDeleteKey",
        "RegDeleteValue",
        "RegCreateKey",
        "cmd /c",
    ];

    for file in files {
        let p_str = file.to_string_lossy().replace('\\', "/");
        if p_str.contains("/tests.rs") {
            continue;
        }
        let content = fs::read_to_string(&file)?;
        let stripped = strip_comments(&content);

        if p_str.contains("/uninstall/") {
            for token in forbidden_reg_write {
                if stripped.contains(token) {
                    bail!(
                        "S11-AC-10 VIOLATION in {}: forbidden token `{}` in uninstall module",
                        file.display(),
                        token
                    );
                }
            }
        } else if !p_str.ends_with("/helper.rs") && stripped.contains("ShellExecuteExW") {
            bail!(
                "S11-AC-05 VIOLATION in {}: `ShellExecuteExW` is only allowed in uninstall module (and UAC helper.rs)",
                file.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn s03_ac_15_safety_audit_rejects_forbidden_tokens() {
        let bad_code_1 = "let stream = ntfs.open_stream();";
        assert!(check_source_content(bad_code_1, "test.rs").is_err());
        let bad_code_2 = "let f = File::create(\"hack.txt\");";
        assert!(check_source_content(bad_code_2, "test.rs").is_err());
        let bad_code_3 = "std::fs::remove_file(\"target.txt\");";
        assert!(check_source_content(bad_code_3, "test.rs").is_err());
        let bad_code_4 = "fs::create_dir_all(\"new_dir\");";
        assert!(check_source_content(bad_code_4, "test.rs").is_err());
        let good_code = "// This comment mentions open_stream and remove_file safely\nlet x = 42;";
        assert!(check_source_content(good_code, "test.rs").is_ok());
    }

    #[test]
    fn s03_ac_15_elevated_helper_crate_is_strictly_read_only() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let helper_src = manifest_dir
            .parent()
            .unwrap()
            .join("crates")
            .join("elevated-helper")
            .join("src");
        assert!(audit_elevated_helper_source(&helper_src).is_ok());
    }

    #[test]
    fn s07_ac_13_wsl_safety_audit() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root_dir = manifest_dir.parent().unwrap();
        assert!(audit_wsl_safety(&root_dir.join("crates")).is_ok());
        assert!(audit_wsl_safety(&root_dir.join("src-tauri")).is_ok());

        let bad_code_1 = "let cmd = \"wsl --allow-unsafe\";";
        let temp_dir = std::env::temp_dir().join(format!("safety_test_bad_{}", std::process::id()));
        remove_test_sandbox(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(temp_dir.join("bad.rs"), bad_code_1).unwrap();
        assert!(audit_wsl_safety(&temp_dir).is_err());
        remove_test_sandbox(&temp_dir);
    }

    #[test]
    fn s08_startup_safety_audit() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root_dir = manifest_dir.parent().unwrap();
        assert!(audit_startup_safety(&root_dir.join("crates")).is_ok());
        assert!(audit_startup_safety(&root_dir.join("src-tauri")).is_ok());
    }

    #[test]
    fn s11_uninstall_safety_audit() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root_dir = manifest_dir.parent().unwrap();
        assert!(audit_uninstall_safety(&root_dir.join("crates")).is_ok());
    }
}
