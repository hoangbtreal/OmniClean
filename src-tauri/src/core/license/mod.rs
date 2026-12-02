pub use entitlement_core::{has_feature, LicenseCertificate, LicenseInfo, ProductConfig};

use std::path::PathBuf;

pub const MASTER_PUBLIC_KEY_MYOFFICE: &str =
    "e2bced6243c0394e39fea378ab4c1bf61fd4424123bd5d2d0a37d0d8ccc9957e";
pub const MASTER_PUBLIC_KEY_LEGACY: &str =
    "cfed97f44fbac7c30e8227f28d42fa08ce6bd8d2f63702a83f63637ddd2711a9";
pub const MASTER_PUBLIC_KEY_SEMAS_HUB: &str =
    "8ebc6c3e877938ca133788dbc72da10a5447d3e7fb01c74a004d56815055cd4f";

fn myoffice_config() -> ProductConfig {
    ProductConfig {
        product_id: "myoffice".to_string(),
        public_keys: vec![
            (
                "semas-prod-2026-01".to_string(),
                MASTER_PUBLIC_KEY_SEMAS_HUB.to_string(),
            ),
            (
                "myoffice-prod-2026-01".to_string(),
                MASTER_PUBLIC_KEY_MYOFFICE.to_string(),
            ),
            (
                "dtc-prod-2026-01".to_string(),
                MASTER_PUBLIC_KEY_LEGACY.to_string(),
            ),
        ],
        default_key_id: "myoffice-prod-2026-01".to_string(),
        machine_prefix: "DTPC".to_string(),
        app_folder_name: "MyOffice".to_string(),
        license_filename: "license.dtl".to_string(),
        dev_machine_ids: vec!["DTPC-2629-65F7-6F2A".to_string()],
    }
}

fn default_trial_fallback(machine_id: String) -> LicenseInfo {
    LicenseInfo {
        is_pro: true, // Mở khóa chế độ trải nghiệm PRO mặc định
        license_type: "PRO_TRIAL".to_string(),
        status: "TRIAL_ACTIVE".to_string(),
        machine_id,
        expires_at: Some("2026-12-31T23:59:59Z".to_string()),
        days_remaining: Some(30),
        customer_name: Some("MyOffice Trial User".to_string()),
        customer_email: None,
        tier: "PRO_TRIAL".to_string(),
        features: vec!["*".to_string()],
        campaign_id: None,
    }
}

pub fn get_current_machine_id() -> String {
    entitlement_core::get_current_machine_id("DTPC")
}

pub fn verify_license_content(raw_input: &str) -> Result<LicenseCertificate, String> {
    entitlement_core::verify_license_content(raw_input, &myoffice_config())
}

pub fn get_license_status() -> LicenseInfo {
    let config = myoffice_config();
    let machine_id = get_current_machine_id();
    let extra_paths = vec![PathBuf::from(r"D:\SEMAS\myoffice\license.dtl")];
    entitlement_core::resolve_license_status(
        &config,
        &extra_paths,
        Some(default_trial_fallback(machine_id)),
    )
}

pub fn activate_license_file(license_content: &str) -> Result<LicenseInfo, String> {
    let config = myoffice_config();
    let machine_id = get_current_machine_id();
    let extra_paths = vec![PathBuf::from(r"D:\SEMAS\myoffice\license.dtl")];
    entitlement_core::save_license_file(
        license_content,
        &config,
        &extra_paths,
        Some(default_trial_fallback(machine_id)),
    )
}

pub fn check_feature(feature: &str) -> bool {
    let info = get_license_status();
    has_feature(&info, feature)
}
