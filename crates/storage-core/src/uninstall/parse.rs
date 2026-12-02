//! Safe Uninstall command parser (`S11-AC-04`)
//!
//! Parses MSI and EXE uninstall strings without invoking any shell,
//! supports quoted paths and unquoted paths with spaces (longest existing file prefix),
//! and blocks all script interpreters (`cmd`, `powershell`, `wscript`, etc.).

use std::path::Path;

use super::error::UninstallError;

/// Blocked script/shell interpreters (`E-UNI-003`)
pub const BLOCKED_INTERPRETERS: &[&str] = &[
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
    "wscript",
    "wscript.exe",
    "cscript",
    "cscript.exe",
    "mshta",
    "mshta.exe",
    "rundll32",
    "rundll32.exe",
    "regsvr32",
    "regsvr32.exe",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUninstallCommand {
    pub exe: String,
    pub args: String,
    pub full_command: String,
    pub warnings: Vec<String>,
}

/// Expand common Windows environment variables like `%ProgramFiles%`, `%SystemRoot%`
fn expand_env_vars(input: &str) -> String {
    let mut out = input.to_string();
    let vars = [
        "%SystemRoot%",
        "%WINDIR%",
        "%ProgramFiles%",
        "%ProgramFiles(x86)%",
        "%ProgramData%",
        "%LOCALAPPDATA%",
        "%APPDATA%",
        "%USERPROFILE%",
    ];
    for var in vars {
        let key = var.trim_matches('%');
        if let Ok(val) = std::env::var(key) {
            // Case-insensitive replacement
            let lower_out = out.to_lowercase();
            let lower_var = var.to_lowercase();
            if let Some(idx) = lower_out.find(&lower_var) {
                let mut replaced = String::with_capacity(out.len() + val.len());
                replaced.push_str(&out[..idx]);
                replaced.push_str(&val);
                replaced.push_str(&out[idx + var.len()..]);
                out = replaced;
            }
        }
    }
    out
}

/// Check if executable basename is a blocked script interpreter
fn check_not_script_interpreter(exe: &str) -> Result<(), UninstallError> {
    let base = Path::new(exe)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(exe)
        .trim()
        .to_lowercase();

    if BLOCKED_INTERPRETERS.iter().any(|&b| b == base) {
        return Err(UninstallError::ScriptInterpreterBlocked { interpreter: base });
    }
    Ok(())
}

/// Check if the executable path is in an unusual location (outside Program Files, ProgramData, UserProfile, System32\msiexec.exe)
fn is_unusual_exe_location(exe: &str) -> bool {
    let lower = exe.to_lowercase();
    if lower.ends_with("\\msiexec.exe") || lower == "msiexec.exe" {
        return false;
    }
    let known_prefixes = [
        std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string()),
        std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string()),
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string()),
        std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users".to_string()),
    ];
    !known_prefixes
        .iter()
        .any(|pref| !pref.is_empty() && lower.starts_with(&pref.to_lowercase()))
}

/// Parse an uninstall command safely using a custom file existence predicate (for testability)
pub fn parse_uninstall_command_with<F>(
    windows_installer: bool,
    key_name: &str,
    uninstall_string: &str,
    quiet_uninstall_string: &str,
    silent: bool,
    file_exists: F,
) -> Result<ParsedUninstallCommand, UninstallError>
where
    F: Fn(&Path) -> bool,
{
    let mut warnings = Vec::new();

    // 1. MSI installer: always use `msiexec.exe /x {GUID}` using GUID from key name
    if windows_installer {
        let guid = key_name.trim();
        if !guid.starts_with('{') || !guid.ends_with('}') {
            return Err(UninstallError::UnparseableCommand {
                detail: format!("MSI key name '{}' is not a valid GUID", key_name),
            });
        }
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let exe = format!(r"{}\System32\msiexec.exe", system_root);
        let args = if silent {
            format!("/x {} /qn", guid)
        } else {
            format!("/x {}", guid)
        };
        let full_command = format!("\"{}\" {}", exe, args);
        return Ok(ParsedUninstallCommand {
            exe,
            args,
            full_command,
            warnings,
        });
    }

    // 2. Choose command string (QuietUninstallString only when `silent == true`)
    let raw_cmd = if silent && !quiet_uninstall_string.trim().is_empty() {
        quiet_uninstall_string.trim()
    } else {
        uninstall_string.trim()
    };

    if raw_cmd.is_empty() {
        return Err(UninstallError::UnparseableCommand {
            detail: "Chuỗi lệnh gỡ cài đặt rỗng".to_string(),
        });
    }

    let expanded = expand_env_vars(raw_cmd);
    let trimmed = expanded.trim();

    let (exe, args) = if let Some(rest) = trimmed.strip_prefix('"') {
        // Quoted executable path
        let end_quote = rest
            .find('"')
            .ok_or_else(|| UninstallError::UnparseableCommand {
                detail: "Thiếu dấu ngoặc kép đóng trong lệnh gỡ".to_string(),
            })?;
        let exe_part = rest[..end_quote].trim().to_string();
        let args_part = rest[end_quote + 1..].trim().to_string();
        if exe_part.is_empty() {
            return Err(UninstallError::UnparseableCommand {
                detail: "Đường dẫn tệp thực thi rỗng".to_string(),
            });
        }
        check_not_script_interpreter(&exe_part)?;
        if !file_exists(Path::new(&exe_part)) {
            return Err(UninstallError::UnparseableCommand {
                detail: format!("Không tìm thấy tệp thực thi: {}", exe_part),
            });
        }
        (exe_part, args_part)
    } else {
        // Unquoted path: try longest-prefix splitting at whitespace until a real file is found
        let mut split_positions: Vec<usize> = trimmed
            .match_indices(char::is_whitespace)
            .map(|(idx, _)| idx)
            .collect();
        split_positions.push(trimmed.len());

        // Try longest prefix first (most specific path with spaces)
        let mut found: Option<(String, String)> = None;
        for &pos in split_positions.iter().rev() {
            let candidate = trimmed[..pos].trim();
            if candidate.is_empty() {
                continue;
            }
            // Check interpreter block even before file existence check
            check_not_script_interpreter(candidate)?;
            if file_exists(Path::new(candidate)) {
                let rest_args = trimmed[pos..].trim().to_string();
                found = Some((candidate.to_string(), rest_args));
                break;
            }
        }

        // Also handle bare command name like `msiexec.exe /X{GUID}`
        if found.is_none() {
            let first_tok = trimmed.split_whitespace().next().unwrap_or("");
            check_not_script_interpreter(first_tok)?;
            if first_tok.eq_ignore_ascii_case("msiexec.exe")
                || first_tok.eq_ignore_ascii_case("msiexec")
            {
                let system_root =
                    std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
                let msi_exe = format!(r"{}\System32\msiexec.exe", system_root);
                let rest = trimmed[first_tok.len()..].trim().to_string();
                found = Some((msi_exe, rest));
            }
        }

        found.ok_or_else(|| UninstallError::UnparseableCommand {
            detail: format!("Không tìm thấy tệp thực thi hợp lệ trong lệnh: {}", trimmed),
        })?
    };

    check_not_script_interpreter(&exe)?;

    if is_unusual_exe_location(&exe) {
        warnings.push(format!(
            "Đường dẫn trình gỡ nằm ở vị trí bất thường: {}",
            exe
        ));
    }

    let full_command = if args.is_empty() {
        format!("\"{}\"", exe)
    } else {
        format!("\"{}\" {}", exe, args)
    };

    Ok(ParsedUninstallCommand {
        exe,
        args,
        full_command,
        warnings,
    })
}

/// Parse an uninstall command verifying executable existence on the real filesystem
pub fn parse_uninstall_command(
    windows_installer: bool,
    key_name: &str,
    uninstall_string: &str,
    quiet_uninstall_string: &str,
    silent: bool,
) -> Result<ParsedUninstallCommand, UninstallError> {
    parse_uninstall_command_with(
        windows_installer,
        key_name,
        uninstall_string,
        quiet_uninstall_string,
        silent,
        |p| p.is_file(),
    )
}
