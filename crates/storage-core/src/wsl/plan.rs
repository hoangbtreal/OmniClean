use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::types::{CompactOptions, WslDistro, WslError, WslPlan, WslUsage};

/// 8 byte chữ ký định danh tệp VHDX ("vhdxfile" trong chuẩn Microsoft VHDX File Format).
pub const VHDX_SIGNATURE: &[u8; 8] = b"vhdxfile";

/// Kiểm tra chữ ký 8 byte đầu của tệp VHDX.
pub fn verify_vhdx_file_signature(path: &Path) -> Result<(), WslError> {
    use std::fs::File;
    use std::io::Read;

    let mut file = File::open(path).map_err(|e| {
        WslError::InvalidVhdx(format!(
            "Không mở được tệp đĩa ảo '{}': {}",
            path.display(),
            e
        ))
    })?;

    let mut sig = [0u8; 8];
    file.read_exact(&mut sig).map_err(|e| {
        WslError::InvalidVhdx(format!(
            "Không đọc được chữ ký đầu tệp '{}': {}",
            path.display(),
            e
        ))
    })?;

    if &sig != VHDX_SIGNATURE {
        return Err(WslError::InvalidVhdx(format!(
            "Chữ ký tệp '{}' không khớp 'vhdxfile' (nhận được: {:?})",
            path.display(),
            String::from_utf8_lossy(&sig)
        )));
    }

    Ok(())
}

/// Lấy dung lượng còn trống (bytes) của ổ đĩa chứa đường dẫn tệp.
#[cfg(windows)]
pub fn get_disk_free_bytes(path: &Path) -> Result<u64, WslError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let path_str = path.to_string_lossy();
    let mut path_w: Vec<u16> = path_str.encode_utf16().collect();
    path_w.push(0);

    let mut free_bytes_available = 0u64;
    let mut total_bytes = 0u64;
    let mut total_free_bytes = 0u64;

    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(path_w.as_ptr()),
            Some(&mut free_bytes_available),
            Some(&mut total_bytes),
            Some(&mut total_free_bytes),
        )
    };

    if ok.is_err() {
        // Thử với thư mục cha nếu tệp chưa có
        if let Some(parent) = path.parent() {
            let parent_str = parent.to_string_lossy();
            let mut parent_w: Vec<u16> = parent_str.encode_utf16().collect();
            parent_w.push(0);
            let ok_parent = unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(parent_w.as_ptr()),
                    Some(&mut free_bytes_available),
                    Some(&mut total_bytes),
                    Some(&mut total_free_bytes),
                )
            };
            if ok_parent.is_ok() {
                return Ok(free_bytes_available);
            }
        }
        return Err(WslError::Io(std::io::Error::last_os_error()));
    }

    Ok(free_bytes_available)
}

#[cfg(not(windows))]
pub fn get_disk_free_bytes(_path: &Path) -> Result<u64, WslError> {
    Ok(100 * 1024 * 1024 * 1024)
}

/// Lập kế hoạch thu gọn đĩa ảo WSL2 (Chạy thử - Dry run, không thay đổi đĩa).
pub fn wsl_compact_plan(
    distro: &WslDistro,
    usage: Option<&WslUsage>,
    opts: CompactOptions,
    disk_free_override: Option<u64>,
) -> Result<WslPlan, WslError> {
    // 1. Chặn đĩa Docker Desktop
    if distro.is_docker {
        return Err(WslError::Other(
            "Đĩa của Docker Desktop được quản lý riêng bởi Docker, không thể thu gọn qua công cụ này"
                .into(),
        ));
    }

    // 2. Chặn đĩa sparse (AC-02, E-WSL-003)
    if distro.sparse {
        return Err(WslError::IsSparse(distro.name.clone()));
    }

    let vhdx_p = Path::new(&distro.vhdx_path);

    // 3. Kiểm tra tệp tồn tại và chữ ký (nếu tệp có trên đĩa vật lý)
    if vhdx_p.exists() {
        verify_vhdx_file_signature(vhdx_p)?;
    } else if distro.vhdx_bytes > 0 {
        return Err(WslError::InvalidVhdx(format!(
            "Tệp đĩa ảo '{}' không tồn tại trên đĩa",
            distro.vhdx_path
        )));
    }

    // 4. Kiểm tra dung lượng trống trên ổ: tối thiểu max(2 GiB, 5% kích thước đĩa)
    let needed_free = std::cmp::max(
        2 * 1024 * 1024 * 1024, // 2 GiB
        distro.vhdx_bytes / 20, // 5% kích thước đĩa
    );

    let actual_free = if let Some(free) = disk_free_override {
        free
    } else {
        get_disk_free_bytes(vhdx_p).unwrap_or(u64::MAX)
    };

    if actual_free < needed_free {
        return Err(WslError::InsufficientDiskSpace {
            needed: needed_free,
            free: actual_free,
        });
    }

    // 5. Sinh plan_id, expires_at (10 phút) và plan_hash
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let expires_at = now + 600; // 10 phút

    // Sinh plan_id dạng UUID v4 ngẫu nhiên đơn giản
    let plan_id = format!("plan-wsl-{:016x}{:016x}", now as u64, distro.vhdx_bytes);

    let hash_content = format!(
        "{}:{}:{}:{}",
        plan_id, distro.id, distro.vhdx_bytes, expires_at
    );
    let plan_hash = blake3::hash(hash_content.as_bytes()).to_hex().to_string();

    let estimate_reclaim = usage.map(|u| distro.vhdx_bytes.saturating_sub(u.used_bytes));

    let warnings = vec![
        "Thao tác sẽ tắt toàn bộ hệ thống WSL và các tiến trình đang chạy trong Linux (kể cả Docker, VS Code Remote).".into(),
        "Tuyệt đối không tắt máy, rút nguồn sạc hay khởi động lại trong khi đang thu gọn đĩa.".into(),
        "Thao tác này KHÔNG THỂ HOÀN TÁC và KHÔNG THỂ HỦY GIỮA CHỪNG một khi tiến trình diskpart đã bắt đầu.".into(),
        "Khuyến nghị sao lưu dữ liệu quan trọng trước khi tiến hành thu gọn đĩa.".into(),
    ];

    let mut steps = Vec::new();
    steps.push("1. Nâng quyền Administrator qua UAC và xác thực kết nối helper một lần".into());
    if opts.trim {
        steps.push(
            "2. Chạy fstrim -av bên trong bản phân phối để giải phóng khối trống ext4".into(),
        );
    }
    steps.push("3. Tắt toàn bộ hệ thống WSL (wsl --shutdown) và chờ nhả khóa độc quyền tệp".into());
    steps.push("4. Gọi diskpart compact vdisk qua helper quyền cao (truyền lệnh qua stdin)".into());
    steps.push("5. Luôn chạy detach vdisk dọn dẹp và kiểm tra sau (chữ ký, dung lượng)".into());

    let blocked = Vec::new();

    Ok(WslPlan {
        plan_id,
        plan_hash,
        expires_at,
        distro_id: distro.id.clone(),
        distro_name: distro.name.clone(),
        vhdx_path: distro.vhdx_path.clone(),
        vhdx_bytes: distro.vhdx_bytes,
        used_bytes: usage.map(|u| u.used_bytes),
        estimate_reclaim,
        steps,
        warnings,
        blocked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = std::fs::remove_dir_all(path);
    }

    fn create_mock_vhdx_file(temp_dir: &Path) -> std::path::PathBuf {
        let vhdx_path = temp_dir.join("ext4.vhdx");
        let mut f = std::fs::File::create(&vhdx_path).expect("Tạo temp vhdx");
        f.write_all(VHDX_SIGNATURE).expect("Ghi chữ ký vhdxfile");
        // Ghi thêm đệm để file có kích thước
        let padding = [0u8; 512];
        f.write_all(&padding).expect("Ghi padding");
        vhdx_path
    }

    fn mock_distro(
        name: &str,
        sparse: bool,
        is_docker: bool,
        size: u64,
        vhdx_path: &Path,
    ) -> WslDistro {
        WslDistro {
            id: "{11111111-2222-3333-4444-555555555555}".into(),
            name: name.into(),
            version: 2,
            vhdx_path: vhdx_path.to_string_lossy().into_owned(),
            vhdx_bytes: size,
            sparse,
            is_docker,
            can_compact: !sparse && !is_docker,
            blocked_reason: None,
        }
    }

    #[test]
    fn test_s07_ac_02_plan_rejects_sparse() {
        let tmp = std::env::temp_dir().join("wsl_test_sparse");
        let _ = std::fs::create_dir_all(&tmp);
        let vhdx_path = create_mock_vhdx_file(&tmp);

        let distro = mock_distro("Ubuntu", true, false, 10 * 1024 * 1024 * 1024, &vhdx_path);
        let res = wsl_compact_plan(
            &distro,
            None,
            CompactOptions::default(),
            Some(50 * 1024 * 1024 * 1024),
        );
        assert!(matches!(res, Err(WslError::IsSparse(name)) if name == "Ubuntu"));
        remove_test_sandbox(&tmp);
    }

    #[test]
    fn test_s07_ac_04_plan_rejects_insufficient_disk_space() {
        let tmp = std::env::temp_dir().join("wsl_test_space");
        let _ = std::fs::create_dir_all(&tmp);
        let vhdx_path = create_mock_vhdx_file(&tmp);

        // Đĩa 40 GiB -> cần max(2 GiB, 5% của 40 GiB = 2 GiB) = 2 GiB = 2,147,483,648 bytes
        let distro = mock_distro("Ubuntu", false, false, 40 * 1024 * 1024 * 1024, &vhdx_path);
        // Giả lập ổ đĩa chỉ còn trống 1 GiB (< 2 GiB)
        let res = wsl_compact_plan(
            &distro,
            None,
            CompactOptions::default(),
            Some(1024 * 1024 * 1024),
        );
        assert!(
            matches!(res, Err(WslError::InsufficientDiskSpace { needed, free }) if needed > free)
        );
        remove_test_sandbox(&tmp);
    }

    #[test]
    fn test_s07_ac_04_plan_success_and_invariants() {
        let tmp = std::env::temp_dir().join("wsl_test_success");
        let _ = std::fs::create_dir_all(&tmp);
        let vhdx_path = create_mock_vhdx_file(&tmp);

        // Đĩa 20 GiB, trống 50 GiB
        let distro = mock_distro("Ubuntu", false, false, 20 * 1024 * 1024 * 1024, &vhdx_path);
        let usage = WslUsage {
            used_bytes: 8 * 1024 * 1024 * 1024,
            total_bytes: 100 * 1024 * 1024 * 1024,
        };
        let plan = wsl_compact_plan(
            &distro,
            Some(&usage),
            CompactOptions::default(),
            Some(50 * 1024 * 1024 * 1024),
        )
        .expect("Lập kế hoạch phải thành công");

        assert_eq!(plan.distro_name, "Ubuntu");
        assert_eq!(plan.vhdx_bytes, 20 * 1024 * 1024 * 1024);
        // Ước tính lấy lại = 20 GiB - 8 GiB = 12 GiB
        assert_eq!(plan.estimate_reclaim, Some(12 * 1024 * 1024 * 1024));
        assert_eq!(plan.warnings.len(), 4);
        assert!(plan.warnings[0].contains("tắt toàn bộ hệ thống WSL"));
        assert!(plan.warnings[2].contains("KHÔNG THỂ HOÀN TÁC"));
        assert!(!plan.plan_hash.is_empty());
        assert!(plan.expires_at > 0);
        remove_test_sandbox(&tmp);
    }
}
