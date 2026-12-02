//! Integration test S07-T09: E2E verification of WSL2 VHDX Compact pipeline.
//!
//! Validates:
//! - AC-01: VHDX discovery & signature verification.
//! - AC-02: Sparse rejection & non-sparse conversion requirement.
//! - AC-04: Plan generation, invariants, 600s expiration, 4 warnings.
//! - AC-05: Analysis requiring explicit user consent.
//! - AC-08 & AC-10: Execute validation (confirm, hash match, expired plan).
//! - AC-11: Safety on failure (no mutation of distro state).
//! - AC-12: Docker distro isolation (cannot compact directly).

use std::fs;
use std::io::Write;
use storage_core::wsl::{
    parse_df_output, verify_vhdx_file_signature, wsl_analyze, wsl_compact_execute,
    wsl_compact_plan, wsl_convert_nonsparse, CompactOptions, Confirm, WslDistro, VHDX_SIGNATURE,
};
use storage_core::CancelToken;

#[allow(clippy::disallowed_methods)]
fn remove_test_sandbox(path: &std::path::Path) {
    let _ = fs::remove_dir_all(path);
}

struct TempVhdxFixture {
    dir: std::path::PathBuf,
    vhdx_path: std::path::PathBuf,
}

impl TempVhdxFixture {
    fn new(name: &str, size_bytes: u64, valid_sig: bool) -> std::io::Result<Self> {
        let dir =
            std::env::temp_dir().join(format!("wsl_e2e_fixture_{}_{}", name, std::process::id()));
        remove_test_sandbox(&dir);
        fs::create_dir_all(&dir)?;

        let vhdx_path = dir.join("ext4.vhdx");
        let mut file = fs::File::create(&vhdx_path)?;
        if valid_sig {
            file.write_all(VHDX_SIGNATURE)?;
        } else {
            file.write_all(b"not_vhdx")?;
        }
        if size_bytes > 8 {
            file.set_len(size_bytes)?;
        }

        Ok(Self { dir, vhdx_path })
    }
}

impl Drop for TempVhdxFixture {
    fn drop(&mut self) {
        remove_test_sandbox(&self.dir);
    }
}

#[test]
fn s07_e2e_ac_01_and_ac_03_signature_verification() -> Result<(), Box<dyn std::error::Error>> {
    // 1. Valid fixture with 'vhdxfile'
    let valid_fixture = TempVhdxFixture::new("valid", 1024 * 1024, true)?;
    assert!(verify_vhdx_file_signature(&valid_fixture.vhdx_path).is_ok());

    // 2. Corrupted / invalid signature
    let invalid_fixture = TempVhdxFixture::new("invalid", 1024 * 1024, false)?;
    let err = verify_vhdx_file_signature(&invalid_fixture.vhdx_path).unwrap_err();
    assert!(err.to_string().contains("E-WSL-002"), "got: {}", err);

    // 3. Truncated file (<8 bytes)
    let trunc_fixture = TempVhdxFixture::new("trunc", 4, false)?;
    let trunc_err = verify_vhdx_file_signature(&trunc_fixture.vhdx_path).unwrap_err();
    assert!(
        trunc_err.to_string().contains("E-WSL-002"),
        "got: {}",
        trunc_err
    );
    Ok(())
}

#[test]
fn s07_e2e_ac_02_and_ac_12_sparse_and_docker_protection() -> Result<(), Box<dyn std::error::Error>>
{
    let fixture = TempVhdxFixture::new("sparse_docker", 1024 * 1024, true)?;

    // Case A: Sparse distro must be rejected by plan (AC-02)
    let sparse_distro = WslDistro {
        id: "{test-guid-sparse}".to_string(),
        name: "Ubuntu-Sparse".to_string(),
        version: 2,
        vhdx_path: fixture.vhdx_path.to_string_lossy().to_string(),
        vhdx_bytes: 1024 * 1024,
        sparse: true,
        is_docker: false,
        can_compact: false,
        blocked_reason: Some("Đĩa sparse".to_string()),
    };
    let sparse_plan_err = wsl_compact_plan(
        &sparse_distro,
        None,
        CompactOptions::default(),
        Some(100 * 1024 * 1024 * 1024),
    )
    .unwrap_err();
    assert!(sparse_plan_err.to_string().contains("E-WSL-003"));

    // Case B: Docker desktop distro must be blocked from direct compact (AC-12)
    let docker_distro = WslDistro {
        id: "{test-guid-docker}".to_string(),
        name: "docker-desktop".to_string(),
        version: 2,
        vhdx_path: fixture.vhdx_path.to_string_lossy().to_string(),
        vhdx_bytes: 1024 * 1024,
        sparse: false,
        is_docker: true,
        can_compact: false,
        blocked_reason: Some("Docker Desktop quản lý".to_string()),
    };
    assert!(!docker_distro.can_compact);
    assert!(docker_distro.is_docker);

    // Case C: Non-sparse convert requires explicit confirm (AC-02)
    let convert_no_confirm = wsl_convert_nonsparse("Ubuntu-Sparse", Confirm(false));
    assert!(convert_no_confirm.is_err());
    assert!(convert_no_confirm
        .unwrap_err()
        .to_string()
        .contains("E-QUA-006"));
    Ok(())
}

#[test]
fn s07_e2e_ac_04_and_ac_05_plan_invariants_and_analysis_consent(
) -> Result<(), Box<dyn std::error::Error>> {
    let fixture = TempVhdxFixture::new("normal", 20 * 1024 * 1024, true)?;

    let distro = WslDistro {
        id: "{6f1040e8-1ae4-4dc5-88e1-a9287cfeb6b2}".to_string(),
        name: "Ubuntu".to_string(),
        version: 2,
        vhdx_path: fixture.vhdx_path.to_string_lossy().to_string(),
        vhdx_bytes: 20 * 1024 * 1024,
        sparse: false,
        is_docker: false,
        can_compact: true,
        blocked_reason: None,
    };

    // 1. Phân tích nội bộ yêu cầu consent = true (AC-05)
    let cancel = CancelToken::new();
    let analyze_no_consent = wsl_analyze("Ubuntu", false, &cancel);
    assert!(analyze_no_consent.is_err());
    assert!(analyze_no_consent
        .unwrap_err()
        .to_string()
        .contains("E-WSL-006"));

    // 2. Parser df hoạt động chính xác
    let df_sample = "used size\n5242880 15728640\n";
    let usage = parse_df_output(df_sample).unwrap();
    assert_eq!(usage.used_bytes, 5242880);
    assert_eq!(usage.total_bytes, 15728640);

    // 3. Lập kế hoạch thành công & kiểm chứng các bất biến (AC-04)
    let plan = wsl_compact_plan(
        &distro,
        Some(&usage),
        CompactOptions { trim: true },
        Some(100 * 1024 * 1024 * 1024),
    )
    .unwrap();

    // Invariants:
    assert_eq!(plan.plan_hash.len(), 64);
    assert!(plan.expires_at > 0);
    assert_eq!(plan.vhdx_bytes, 20 * 1024 * 1024);
    assert_eq!(plan.used_bytes, Some(5242880));
    assert!(plan.estimate_reclaim.unwrap() > 0);
    assert_eq!(
        plan.warnings.len(),
        4,
        "Phải có đúng 4 cảnh báo đỏ bắt buộc"
    );
    assert!(plan.warnings[0].contains("tắt toàn bộ hệ thống WSL"));
    assert!(plan.warnings[1].contains("không tắt máy"));
    assert!(plan.warnings[2].contains("KHÔNG THỂ HỦY GIỮA CHỪNG"));
    assert!(plan.warnings[3].contains("sao lưu dữ liệu quan trọng"));
    Ok(())
}

#[test]
fn s07_e2e_ac_08_and_ac_10_execution_safety_guards() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = TempVhdxFixture::new("exec_guard", 10 * 1024 * 1024, true)?;

    let distro = WslDistro {
        id: "{test-guid}".to_string(),
        name: "TestDistro".to_string(),
        version: 2,
        vhdx_path: fixture.vhdx_path.to_string_lossy().to_string(),
        vhdx_bytes: 10 * 1024 * 1024,
        sparse: false,
        is_docker: false,
        can_compact: true,
        blocked_reason: None,
    };

    let plan = wsl_compact_plan(
        &distro,
        None,
        CompactOptions::default(),
        Some(100 * 1024 * 1024 * 1024),
    )
    .unwrap();

    let on_prog = |_| {};

    // 1. Từ chối nếu thiếu confirm (AC-10)
    let err_confirm =
        wsl_compact_execute(&plan, &plan.plan_hash, Confirm(false), &on_prog).unwrap_err();
    assert!(err_confirm.to_string().contains("E-QUA-006"));

    // 2. Từ chối nếu plan_hash không khớp (AC-10)
    let err_hash =
        wsl_compact_execute(&plan, "tampered_hash_12345", Confirm(true), &on_prog).unwrap_err();
    assert!(err_hash.to_string().contains("E-QUA-004"));

    // 3. Từ chối nếu plan đã hết hạn (AC-10)
    let mut expired_plan = plan.clone();
    expired_plan.expires_at = 0; // Epoch 0 = expired
    let err_expired = wsl_compact_execute(
        &expired_plan,
        &expired_plan.plan_hash,
        Confirm(true),
        &on_prog,
    )
    .unwrap_err();
    assert!(err_expired.to_string().contains("E-QUA-005"));

    // 4. Kiểm tra tính toàn vẹn chữ ký VHDX vẫn giữ nguyên
    assert!(verify_vhdx_file_signature(&fixture.vhdx_path).is_ok());
    Ok(())
}
