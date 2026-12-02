use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

use super::plan::{get_disk_free_bytes, verify_vhdx_file_signature};
use super::types::{Confirm, WslError, WslPlan, WslProgress, WslResult};
use crate::helper::{find_helper_exe, HelperSession};
use crate::protocol::{AppCommand, HelperResponse};

/// Điều phối quy trình thu gọn đĩa ảo WSL2 an toàn.
///
/// BẮT BUỘC:
/// 1. Nâng quyền UAC trước (`E-WSL-009` nếu từ chối, không ảnh hưởng tới WSL).
/// 2. Chạy `fstrim -av` bên trong Linux để giải phóng khối trống.
/// 3. Chạy `wsl.exe --shutdown`, chờ tối đa 20s đến khi tệp nhả khóa (`E-WSL-005`).
/// 4. Gọi helper quyền cao chạy `diskpart` qua stdin và luôn detach sau cùng.
/// 5. Tự kiểm tra lại sau thu gọn (`E-WSL-008`).
pub fn wsl_compact_execute(
    plan: &WslPlan,
    plan_hash: &str,
    confirm: Confirm,
    on_progress: &dyn Fn(WslProgress),
) -> Result<WslResult, WslError> {
    // 1. Kiểm tra xác nhận từ người dùng
    if !confirm.0 {
        return Err(WslError::MissingConfirmation);
    }

    // 2. Kiểm tra băm kế hoạch
    if plan.plan_hash != plan_hash {
        return Err(WslError::PlanHashMismatch);
    }

    // 3. Kiểm tra hạn dùng kế hoạch (10 phút)
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if now > plan.expires_at {
        return Err(WslError::PlanExpired);
    }

    let vhdx_p = Path::new(&plan.vhdx_path);

    // 4. Pha nâng quyền UAC trước (Nâng quyền trước, Shutdown sau!)
    on_progress(WslProgress {
        phase: "elevating".into(),
        message: "Đang yêu cầu quyền Administrator qua UAC cho helper...".into(),
    });

    let helper_exe = find_helper_exe().ok_or_else(|| {
        WslError::HelperRejected("Không tìm thấy tệp thực thi elevated-helper.exe".into())
    })?;

    let mut session = match HelperSession::launch_and_connect_mode(&helper_exe, Some("wsl-compact"))
    {
        Ok(s) => s,
        Err(crate::error::IndexError::HelperUacDenied) => {
            // Người dùng bấm No/Cancel ở hộp thoại UAC -> WSL chưa bị tắt, chưa có gì thay đổi!
            return Err(WslError::UacDenied);
        }
        Err(e) => {
            return Err(WslError::HelperRejected(format!(
                "Không thể khởi động helper quyền cao: {}",
                e
            )));
        }
    };

    // Gửi lệnh wsl_prepare tới helper
    session
        .send_cmd(&AppCommand::WslPrepare {
            distro_guid: plan.distro_id.clone(),
        })
        .map_err(|e| WslError::HelperRejected(e.to_string()))?;

    let prep_res = session
        .recv_res()
        .map_err(|e| WslError::HelperRejected(e.to_string()))?;

    match prep_res {
        HelperResponse::Prepared { vhdx_bytes } => {
            info!("Helper đã chuẩn bị đĩa thành công: {} bytes", vhdx_bytes);
        }
        HelperResponse::Error { code, message } => {
            let _ = session.send_cmd(&AppCommand::Shutdown);
            return Err(WslError::HelperRejected(format!("{}: {}", code, message)));
        }
        other => {
            let _ = session.send_cmd(&AppCommand::Shutdown);
            return Err(WslError::HelperRejected(format!(
                "Phản hồi không mong muốn từ helper: {:?}",
                other
            )));
        }
    }

    // 5. Pha dọn dẹp Linux (fstrim)
    on_progress(WslProgress {
        phase: "trim".into(),
        message: "Đang chạy fstrim -av bên trong bản phân phối để giải phóng khối trống...".into(),
    });

    let trim_out = Command::new("wsl.exe")
        .args(["-d", &plan.distro_name, "-u", "root", "--", "fstrim", "-av"])
        .output();
    if let Err(e) = trim_out {
        warn!(
            "Chạy fstrim trong distro '{}' cảnh báo: {}",
            plan.distro_name, e
        );
    }

    // 6. Pha tắt WSL & chờ nhả đĩa
    on_progress(WslProgress {
        phase: "shutdown".into(),
        message: "Đang tắt hệ thống WSL (wsl.exe --shutdown)...".into(),
    });

    let shutdown_status = Command::new("wsl.exe").arg("--shutdown").status();
    if let Err(e) = shutdown_status {
        warn!("wsl --shutdown cảnh báo: {}", e);
    }

    on_progress(WslProgress {
        phase: "waiting_release".into(),
        message: "Đang chờ tệp đĩa ảo nhả khóa độc quyền (tối đa 20 giây)...".into(),
    });

    let mut disk_released = false;
    let poll_start = Instant::now();
    while poll_start.elapsed() < Duration::from_secs(20) {
        if std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(vhdx_p)
            .is_ok()
        {
            disk_released = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }

    if !disk_released {
        let _ = session.send_cmd(&AppCommand::Shutdown);
        return Err(WslError::ShutdownFailed(
            "Tệp đĩa ảo ext4.vhdx vẫn đang bị khóa sau 20 giây chờ nhả đĩa".into(),
        ));
    }

    // 7. Pha Compact (gọi helper thực thi diskpart)
    on_progress(WslProgress {
        phase: "compacting".into(),
        message: "Tiến trình diskpart đang thu gọn đĩa ảo (vui lòng không tắt máy hoặc rút sạc)..."
            .into(),
    });

    session
        .send_cmd(&AppCommand::WslCompact)
        .map_err(|e| WslError::DiskpartFailed(e.to_string()))?;

    let (size_before_res, size_after_res, duration_ms_res) = loop {
        let resp = match session.recv_res() {
            Ok(r) => r,
            Err(e) => {
                let _ = session.send_cmd(&AppCommand::Shutdown);
                return Err(WslError::DiskpartFailed(format!(
                    "Mất kết nối với helper khi đang compact: {}",
                    e
                )));
            }
        };

        match resp {
            HelperResponse::WslProgress { phase } => {
                let msg = match phase.as_str() {
                    "checking" => "Đang kiểm tra quyền truy cập đĩa ảo...",
                    "compacting" => "diskpart compact vdisk đang chạy...",
                    "verifying" => "Đang kiểm tra và detach đĩa sau thu gọn...",
                    _ => "Đang xử lý...",
                };
                on_progress(WslProgress {
                    phase,
                    message: msg.into(),
                });
            }
            HelperResponse::WslDone {
                size_before,
                size_after,
                duration_ms,
            } => {
                break (size_before, size_after, duration_ms);
            }
            HelperResponse::Error { code, message } => {
                let _ = session.send_cmd(&AppCommand::Shutdown);
                if code == "E-WSL-007" {
                    return Err(WslError::DiskpartFailed(message));
                } else if code == "E-WSL-008" {
                    return Err(WslError::PostVerificationFailed(message));
                } else {
                    return Err(WslError::Other(format!("{}: {}", code, message)));
                }
            }
            _ => {}
        }
    };

    // 8. Pha kiểm tra sau phía App (Post-verification)
    on_progress(WslProgress {
        phase: "verifying".into(),
        message: "Ứng dụng đang xác minh lại tệp đĩa ảo và dung lượng giải phóng...".into(),
    });

    // Kiểm tra chữ ký vhdxfile
    if let Err(e) = verify_vhdx_file_signature(vhdx_p) {
        let _ = session.send_cmd(&AppCommand::Shutdown);
        return Err(WslError::PostVerificationFailed(format!(
            "Chữ ký tệp đĩa ảo không hợp lệ sau khi thu gọn: {}",
            e
        )));
    }

    // Kiểm tra kích thước sau không lớn hơn trước
    if size_after_res > size_before_res {
        let _ = session.send_cmd(&AppCommand::Shutdown);
        return Err(WslError::PostVerificationFailed(format!(
            "Kích thước sau ({}) lớn hơn trước ({})",
            size_after_res, size_before_res
        )));
    }

    // Thoát helper sạch sẽ
    let _ = session.send_cmd(&AppCommand::Shutdown);

    let free_bytes_after = get_disk_free_bytes(vhdx_p).unwrap_or(0);
    let reclaimed_bytes = size_before_res.saturating_sub(size_after_res);

    Ok(WslResult {
        distro_name: plan.distro_name.clone(),
        size_before: size_before_res,
        size_after: size_after_res,
        reclaimed_bytes,
        free_bytes_after,
        duration_ms: duration_ms_res,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s07_ac_10_execute_validates_confirm() {
        let plan = WslPlan {
            plan_id: "plan-123".into(),
            plan_hash: "hash-123".into(),
            expires_at: 9999999999,
            distro_id: "{guid}".into(),
            distro_name: "Ubuntu".into(),
            vhdx_path: "C:\\ext4.vhdx".into(),
            vhdx_bytes: 1000,
            used_bytes: None,
            estimate_reclaim: None,
            steps: vec![],
            warnings: vec![],
            blocked: vec![],
        };
        let dummy_cb = |_| {};
        let res = wsl_compact_execute(&plan, "hash-123", Confirm(false), &dummy_cb);
        assert!(matches!(res, Err(WslError::MissingConfirmation)));
    }

    #[test]
    fn test_s07_ac_10_execute_validates_hash_mismatch() {
        let plan = WslPlan {
            plan_id: "plan-123".into(),
            plan_hash: "hash-real".into(),
            expires_at: 9999999999,
            distro_id: "{guid}".into(),
            distro_name: "Ubuntu".into(),
            vhdx_path: "C:\\ext4.vhdx".into(),
            vhdx_bytes: 1000,
            used_bytes: None,
            estimate_reclaim: None,
            steps: vec![],
            warnings: vec![],
            blocked: vec![],
        };
        let dummy_cb = |_| {};
        let res = wsl_compact_execute(&plan, "hash-tampered", Confirm(true), &dummy_cb);
        assert!(matches!(res, Err(WslError::PlanHashMismatch)));
    }

    #[test]
    fn test_s07_ac_10_execute_validates_plan_expired() {
        let plan = WslPlan {
            plan_id: "plan-123".into(),
            plan_hash: "hash-real".into(),
            expires_at: 1000, // Quá khứ
            distro_id: "{guid}".into(),
            distro_name: "Ubuntu".into(),
            vhdx_path: "C:\\ext4.vhdx".into(),
            vhdx_bytes: 1000,
            used_bytes: None,
            estimate_reclaim: None,
            steps: vec![],
            warnings: vec![],
            blocked: vec![],
        };
        let dummy_cb = |_| {};
        let res = wsl_compact_execute(&plan, "hash-real", Confirm(true), &dummy_cb);
        assert!(matches!(res, Err(WslError::PlanExpired)));
    }
}
