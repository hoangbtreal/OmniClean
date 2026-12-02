use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

#[derive(Serialize, Clone)]
pub struct WslDistroReport {
    pub name: String,
    pub vhdx_path: String,
    pub size_gb: f64,
}

pub fn configure_wsl_config() -> std::io::Result<()> {
    // Spec S07: Tuyệt đối không bật sparseVhd để tránh nguy cơ hỏng dữ liệu người dùng
    Ok(())
}

pub fn find_active_wsl_distros() -> Vec<WslDistroReport> {
    let mut distros = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(lxss_key) = hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Lxss") {
        for subkey_name in lxss_key.enum_keys().map(|r| r.unwrap_or_default()) {
            if let Ok(distro_key) = lxss_key.open_subkey(&subkey_name) {
                let name: String = distro_key.get_value("DistributionName").unwrap_or_default();
                let mut base_path: String = distro_key.get_value("BasePath").unwrap_or_default();
                if !name.is_empty() && !base_path.is_empty() {
                    if base_path.starts_with(r"\\?\") {
                        base_path = base_path.replacen(r"\\?\", "", 1);
                    }
                    let mut vhdx_path = PathBuf::from(base_path);
                    vhdx_path.push("ext4.vhdx");
                    if vhdx_path.exists() {
                        let size_bytes = fs::metadata(&vhdx_path).map(|m| m.len()).unwrap_or(0);
                        distros.push(WslDistroReport {
                            name,
                            vhdx_path: vhdx_path.to_string_lossy().into_owned(),
                            size_gb: (size_bytes as f64) / 1_073_741_824.0,
                        });
                    }
                }
            }
        }
    }
    distros
}

pub fn shrink_wsl_distro(_name: &str) -> std::io::Result<()> {
    // Spec S07: Cấm tuyệt đối bật sparse hoặc dùng --allow-unsafe vì nguy cơ hỏng dữ liệu người dùng.
    // Thay thế hoàn toàn bằng wsl_compact_execute trong S07.
    Err(std::io::Error::new(
        std::io::ErrorKind::Other,
        "Chế độ shrink cũ bị cấm (nguy cơ hỏng đĩa). Vui lòng dùng quy trình thu gọn an toàn wsl_compact_execute.",
    ))
}
