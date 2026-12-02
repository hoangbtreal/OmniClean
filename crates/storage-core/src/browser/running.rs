//! S10 Browser Process Detection (`browser_running`)

use super::{BrowserError, BrowserFamily};

/// Check if any process of the specified browser family is currently running
pub fn browser_running(family: BrowserFamily) -> Result<bool, BrowserError> {
    #[cfg(windows)]
    {
        windows_browser_running(family)
    }
    #[cfg(not(windows))]
    {
        let _ = family;
        Ok(false)
    }
}

#[cfg(windows)]
fn windows_browser_running(family: BrowserFamily) -> Result<bool, BrowserError> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let target_exes: &[&str] = match family {
        BrowserFamily::Chrome => &["chrome.exe"],
        // Invariant: Do NOT match msedgewebview2.exe! Only msedge.exe!
        BrowserFamily::Edge => &["msedge.exe"],
        BrowserFamily::Brave => &["brave.exe"],
        BrowserFamily::Firefox => &["firefox.exe"],
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| std::io::Error::other(e.to_string()))?;

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();

                for &target in target_exes {
                    if exe_name == target {
                        let _ = CloseHandle(snapshot);
                        return Ok(true);
                    }
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
    }

    Ok(false)
}
