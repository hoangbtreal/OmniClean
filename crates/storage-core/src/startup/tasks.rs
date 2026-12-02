use super::types::TaskItemDto;
use crate::error::StartupError;
use std::process::Command;

/// Phân tích dữ liệu CSV trả về từ lệnh `schtasks.exe /query /fo CSV /v`
pub fn parse_schtasks_csv(csv_content: &str) -> Vec<TaskItemDto> {
    let mut items = Vec::new();
    let mut lines = csv_content.lines();

    let header_line = match lines.next() {
        Some(h) => h,
        None => return items,
    };

    let headers: Vec<String> = parse_csv_line(header_line);
    let name_idx = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("TaskName"));
    let status_idx = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("Status"));
    let sched_idx = headers.iter().position(|h| {
        h.eq_ignore_ascii_case("Schedule Type") || h.eq_ignore_ascii_case("Schedule")
    });
    let action_idx = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("Task To Run") || h.eq_ignore_ascii_case("Action"));

    for line in lines {
        let cols = parse_csv_line(line);
        if cols.is_empty() {
            continue;
        }

        let task_name_raw = name_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .unwrap_or_default();
        if task_name_raw.is_empty() || task_name_raw == "TaskName" {
            continue;
        }

        let status_str = status_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.as_str())
            .unwrap_or("Ready");
        let enabled = !status_str.eq_ignore_ascii_case("Disabled");

        let sched_type = sched_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .unwrap_or_default();
        let action = action_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .unwrap_or_default();

        let sched_lower = sched_type.to_ascii_lowercase();

        // Chỉ lọc các tác vụ kích hoạt lúc đăng nhập (Logon) hoặc khởi động máy (Startup/Boot)
        let is_startup_relevant = sched_lower.contains("logon")
            || sched_lower.contains("startup")
            || sched_lower.contains("boot")
            || sched_lower.contains("khi đăng nhập")
            || sched_lower.contains("khi khởi động");

        if is_startup_relevant {
            let task_name = task_name_raw
                .rsplit('\\')
                .next()
                .unwrap_or(&task_name_raw)
                .to_string();

            items.push(TaskItemDto {
                task_name,
                task_path: task_name_raw,
                enabled,
                triggers: if sched_type.is_empty() {
                    Vec::new()
                } else {
                    vec![sched_type]
                },
                actions: if action.is_empty() {
                    Vec::new()
                } else {
                    vec![action]
                },
            });
        }
    }

    items
}

/// Tách một dòng CSV hỗ trợ trường bọc trong dấu ngoặc kép
fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    // Double quote inside quoted field -> escape
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(current.trim().to_string());
                current.clear();
            }
            _ => {
                current.push(c);
            }
        }
    }
    fields.push(current.trim().to_string());
    fields
}

/// Liệt kê các tác vụ lập lịch chỉ-đọc kích hoạt khi khởi động hoặc đăng nhập (S08-AC-10)
pub fn tasks_list() -> Result<Vec<TaskItemDto>, StartupError> {
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }

    #[cfg(windows)]
    {
        // Gọi schtasks.exe ở chế độ chỉ đọc không quyền cao
        let output = match Command::new("schtasks.exe")
            .args(["/query", "/fo", "CSV", "/v"])
            .output()
        {
            Ok(out) => out,
            Err(e) => {
                tracing::warn!("Không thể gọi schtasks.exe: {}", e);
                return Ok(Vec::new());
            }
        };

        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr);
            tracing::warn!("schtasks.exe trả về mã lỗi: {}", err_msg);
            return Ok(Vec::new());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_schtasks_csv(&stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_schtasks_csv() {
        let sample_csv = r#""HostName","TaskName","Next Run Time","Status","Logon Mode","Author","Task To Run","Start In","Comment","Scheduled Task State","Idle Time","Power Management","Run As User","Delete Task If Not Rescheduled","Stop Task If Runs X Hours and X Mins","Schedule Type","Start Time","Start Date","End Date","Days","Months","Repeat: Every","Repeat: Until: Time","Repeat: Until: Duration","Repeat: Stop If Still Running"
"DESKTOP-PC","\Microsoft\Windows\OneDrive\OneDrive Standalone Update Task-S-1-5-21","N/A","Ready","Interactive only","Microsoft Corporation","%localappdata%\Microsoft\OneDrive\OneDriveStandaloneUpdater.exe","N/A","N/A","Enabled","Disabled","Stop On Battery Mode, No Start On Battery","DESKTOP-PC\User","Disabled","Disabled","At logon time","N/A","N/A","N/A","N/A","N/A","Disabled","Disabled","Disabled","Disabled"
"DESKTOP-PC","\GoogleUpdateTaskMachineUA","11/19/2026 3:00:00 PM","Ready","Interactive/Background","Google LLC","C:\Program Files (x86)\Google\Update\GoogleUpdate.exe /ua /installsource scheduler","N/A","N/A","Enabled","Disabled","Stop On Battery Mode, No Start On Battery","SYSTEM","Disabled","Disabled","Daily","3:00:00 PM","1/1/2020","N/A","Every 1 day(s)","N/A","Disabled","Disabled","Disabled","Disabled"
"DESKTOP-PC","\MyCustomStartupTask","N/A","Disabled","Interactive only","User","C:\app.exe","N/A","N/A","Disabled","Disabled","Stop On Battery Mode, No Start On Battery","User","Disabled","Disabled","At system startup","N/A","N/A","N/A","N/A","N/A","Disabled","Disabled","Disabled","Disabled"
"#;

        let tasks = parse_schtasks_csv(sample_csv);
        // Chỉ lọc các task có schedule type là Logon hoặc Startup (2 task: OneDrive và MyCustomStartupTask)
        assert_eq!(tasks.len(), 2);

        let onedrive = &tasks[0];
        assert_eq!(
            onedrive.task_name,
            "OneDrive Standalone Update Task-S-1-5-21"
        );
        assert!(onedrive.enabled);
        assert_eq!(onedrive.triggers, vec!["At logon time"]);
        assert!(onedrive.actions[0].contains("OneDriveStandaloneUpdater.exe"));

        let custom = &tasks[1];
        assert_eq!(custom.task_name, "MyCustomStartupTask");
        assert!(!custom.enabled); // Status = Disabled
        assert_eq!(custom.triggers, vec!["At system startup"]);
    }

    #[test]
    fn test_tasks_list_smoke() {
        let res = tasks_list();
        assert!(res.is_ok());
    }
}
