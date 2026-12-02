use std::process::Command;
use tracing::info;

use super::decode::decode_wsl_output;
use super::types::{Confirm, WslError};

/// Chuyển đổi đĩa ảo WSL2 từ chế độ sparse về chế độ thường (non-sparse).
///
/// Lệnh: `wsl.exe --manage <distro_name> --set-sparse false`
/// Yêu cầu xác nhận rõ ràng từ người dùng (`confirm = Confirm(true)`).
pub fn wsl_convert_nonsparse(distro_name: &str, confirm: Confirm) -> Result<(), WslError> {
    if !confirm.0 {
        return Err(WslError::MissingConfirmation);
    }

    info!(
        "Chuyển đổi đĩa ảo distro '{}' từ sparse về thường qua wsl --manage",
        distro_name
    );

    let output = Command::new("wsl.exe")
        .args(["--manage", distro_name, "--set-sparse", "false"])
        .output()
        .map_err(|e| WslError::Other(format!("Không thể khởi chạy wsl.exe: {}", e)))?;

    let raw_out = if !output.stdout.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };

    let decoded = decode_wsl_output(raw_out);

    if !output.status.success() {
        if decoded.contains("Invalid command line option: --manage") || decoded.contains("--manage")
        {
            return Err(WslError::Other(format!(
                "Phiên bản WSL hiện tại không hỗ trợ '--manage'. Vui lòng cập nhật WSL bằng 'wsl --update'. (Chi tiết: {})",
                decoded
            )));
        }
        return Err(WslError::Other(format!(
            "Lệnh wsl --set-sparse false thất bại với mã {:?}: {}",
            output.status.code(),
            decoded
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s07_ac_02_convert_requires_confirm() {
        let res = wsl_convert_nonsparse("Ubuntu", Confirm(false));
        assert!(matches!(res, Err(WslError::MissingConfirmation)));
    }
}
