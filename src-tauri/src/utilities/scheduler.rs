use std::process::Command;

pub fn create_silent_schedule(hour_twenty_four: &str) -> Result<String, String> {
    // Đăng ký một Task chính thống vào Windows Task Scheduler chạy OmniCleaner CLI
    let current_exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();

    let status = Command::new("schtasks")
        .args(&[
            "/Create",
            "/TN", "OmniCleanerSilentScan",
            "/TR", &format!("{} --silent", current_exe),
            "/SC", "WEEKLY",
            "/D", "SAT",
            "/ST", hour_twenty_four,
            "/F" // Ghi đè nếu đã tồn tại
        ])
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() {
        Ok("Đã thiết lập lịch hẹn tự động dọn dẹp vào thứ 7 hàng tuần thành công!".to_string())
    } else {
        Err("Không thể đăng ký lịch hẹn hệ thống. Cần quyền Administrator.".to_string())
    }
}
