use std::process::Command;
use tracing::info;

use super::decode::decode_wsl_output;
use super::types::{WslError, WslUsage};
use crate::scan::CancelToken;

/// Phân tích đầu ra của lệnh df (hỗ trợ cả GNU `df -B1 --output=used,size /` và POSIX `df -P -k /`).
pub fn parse_df_output(output: &str) -> Result<WslUsage, WslError> {
    let lines: Vec<&str> = output
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();

    if lines.len() < 2 {
        return Err(WslError::AnalysisFailed(format!(
            "Đầu ra lệnh df không đủ dòng (cần tối thiểu 2 dòng): '{}'",
            output
        )));
    }

    let parts: Vec<&str> = lines[1].split_whitespace().collect();
    if parts.len() < 2 {
        return Err(WslError::AnalysisFailed(format!(
            "Dòng dữ liệu của df không hợp lệ: '{}'",
            lines[1]
        )));
    }

    // Trường hợp 1: Định dạng GNU `df -B1 --output=used,size /` (2 cột: used, size theo bytes)
    if parts.len() == 2 {
        let used_bytes = parts[0].parse::<u64>().map_err(|e| {
            WslError::AnalysisFailed(format!("Không đọc được used_bytes '{}': {}", parts[0], e))
        })?;

        let total_bytes = parts[1].parse::<u64>().map_err(|e| {
            WslError::AnalysisFailed(format!("Không đọc được total_bytes '{}': {}", parts[1], e))
        })?;

        return Ok(WslUsage {
            used_bytes,
            total_bytes,
        });
    }

    // Trường hợp 2: Định dạng POSIX/BusyBox `df -P -k /` hoặc `df -k /`
    // Cột: Filesystem, Total 1K-blocks, Used, Available, Capacity/Use%, Mounted on
    if parts.len() >= 4 {
        let total_kb = parts[1].parse::<u64>().map_err(|e| {
            WslError::AnalysisFailed(format!("Không đọc được total_kb '{}': {}", parts[1], e))
        })?;

        let used_kb = parts[2].parse::<u64>().map_err(|e| {
            WslError::AnalysisFailed(format!("Không đọc được used_kb '{}': {}", parts[2], e))
        })?;

        return Ok(WslUsage {
            used_bytes: used_kb * 1024,
            total_bytes: total_kb * 1024,
        });
    }

    Err(WslError::AnalysisFailed(format!(
        "Không thể phân tích định dạng bảng df: '{}'",
        lines[1]
    )))
}

/// Khởi động bản phân phối WSL2 và đo dung lượng thực dùng bên trong bằng `df`.
///
/// BẮT BUỘC phải có sự đồng ý của người dùng (`consent = true`) vì thao tác này
/// sẽ khởi động máy ảo WSL2.
pub fn wsl_analyze(
    distro_name: &str,
    consent: bool,
    cancel: &CancelToken,
) -> Result<WslUsage, WslError> {
    if !consent {
        return Err(WslError::AnalysisFailed(
            "Yêu cầu sự đồng ý rõ ràng từ người dùng trước khi khởi động bản phân phối (consent = true)".into(),
        ));
    }

    if cancel.is_cancelled() {
        return Err(WslError::AnalysisFailed(
            "Thao tác phân tích đã bị hủy".into(),
        ));
    }

    info!(
        "Khởi động bản phân phối '{}' để phân tích dung lượng thực tế qua df",
        distro_name
    );

    // Chạy GNU df trước: wsl.exe -d <distro_name> -- df -B1 --output=used,size /
    let mut output = Command::new("wsl.exe")
        .args([
            "-d",
            distro_name,
            "--",
            "df",
            "-B1",
            "--output=used,size",
            "/",
        ])
        .output();

    // Fallback sang POSIX BusyBox `df -P -k /` nếu GNU --output không được hỗ trợ (như trên Docker/Alpine)
    let needs_fallback = match &output {
        Ok(out) => !out.status.success(),
        Err(_) => true,
    };

    if needs_fallback {
        if let Ok(fallback_out) = Command::new("wsl.exe")
            .args(["-d", distro_name, "--", "df", "-P", "-k", "/"])
            .output()
        {
            if fallback_out.status.success() {
                output = Ok(fallback_out);
            }
        }
    }

    let output = output
        .map_err(|e| WslError::AnalysisFailed(format!("Không thể thực thi wsl.exe: {}", e)))?;

    if cancel.is_cancelled() {
        return Err(WslError::AnalysisFailed(
            "Thao tác phân tích đã bị hủy".into(),
        ));
    }

    let raw_out = if !output.stdout.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };

    let decoded = decode_wsl_output(raw_out);

    if !output.status.success() {
        return Err(WslError::AnalysisFailed(format!(
            "Lệnh wsl df thoát với mã {:?}: {}",
            output.status.code(),
            decoded
        )));
    }

    parse_df_output(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s07_ac_05_parse_df_output_success() {
        let mock_df = "    Used        1B-blocks\n25165824000 1073741824000\n";
        let usage = parse_df_output(mock_df).expect("Phải parse được");
        assert_eq!(usage.used_bytes, 25_165_824_000);
        assert_eq!(usage.total_bytes, 1_073_741_824_000);
    }

    #[test]
    fn test_s07_ac_05_analyze_requires_consent() {
        let cancel = CancelToken::new();
        let res = wsl_analyze("Ubuntu", false, &cancel);
        assert!(
            matches!(res, Err(WslError::AnalysisFailed(msg)) if msg.contains("consent = true"))
        );
    }
}
