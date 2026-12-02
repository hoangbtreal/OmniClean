use super::types::Recommendation;
use crate::error::StartupError;
use serde::Deserialize;
use std::path::Path;
use std::sync::OnceLock;

static DEFAULT_KB: OnceLock<StartupKnowledgeBase> = OnceLock::new();

#[derive(Debug, Clone, Deserialize)]
pub struct KbEntry {
    pub pattern: String,
    pub match_type: String, // "exact_filename" | "contains_name"
    pub recommendation: Recommendation,
    pub reason: String,
    pub risk: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StartupKnowledgeBase {
    pub schema_version: u32,
    pub updated_at: String,
    pub items: Vec<KbEntry>,
}

impl StartupKnowledgeBase {
    /// Nạp cơ sở tri thức mặc định được nhúng sẵn từ tệp JSON
    pub fn load_embedded() -> Result<Self, StartupError> {
        let raw = include_str!("data/startup-kb.json");
        serde_json::from_str(raw).map_err(|e| StartupError::InvalidKnowledgeBase {
            detail: format!("Lỗi phân tích JSON cơ sở tri thức nhúng: {}", e),
        })
    }

    /// Lấy tham chiếu singleton của cơ sở tri thức mặc định
    pub fn global() -> &'static Self {
        DEFAULT_KB.get_or_init(|| {
            Self::load_embedded().unwrap_or_else(|e| {
                tracing::error!("Không thể nạp KB nhúng: {}", e);
                Self {
                    schema_version: 1,
                    updated_at: String::new(),
                    items: Vec::new(),
                }
            })
        })
    }

    /// Đánh giá một mục khởi động dựa trên tên và đường dẫn tệp thực thi
    pub fn match_item(
        &self,
        item_name: &str,
        target_path: Option<&str>,
    ) -> (Recommendation, String, Option<String>) {
        let file_name = target_path
            .and_then(|p| Path::new(p).file_name())
            .and_then(|f| f.to_str())
            .unwrap_or(item_name);

        let file_name_lower = file_name.to_ascii_lowercase();
        let item_name_lower = item_name.to_ascii_lowercase();

        for entry in &self.items {
            let pat_lower = entry.pattern.to_ascii_lowercase();
            let matched = match entry.match_type.as_str() {
                "exact_filename" => {
                    file_name_lower == pat_lower
                        || file_name_lower == format!("{}.exe", pat_lower)
                        || item_name_lower == pat_lower
                }
                "contains_name" => {
                    file_name_lower.contains(&pat_lower) || item_name_lower.contains(&pat_lower)
                }
                _ => file_name_lower == pat_lower,
            };

            if matched {
                return (
                    entry.recommendation,
                    entry.reason.clone(),
                    Some(entry.risk.clone()),
                );
            }
        }

        (
            Recommendation::Unknown,
            "Chưa có trong cơ sở tri thức nhận diện".to_string(),
            None,
        )
    }
}

/// Kiểm tra quy tắc bất biến: Tuyệt đối không cho phép tắt mục có nhãn `keep` (S08-AC-04)
pub fn ensure_can_toggle(
    item_name: &str,
    recommendation: Recommendation,
    desired_enabled: bool,
) -> Result<(), StartupError> {
    if !desired_enabled && recommendation == Recommendation::Keep {
        return Err(StartupError::KeepViolation {
            detail: format!(
                "Mục '{}' được gắn nhãn 'keep' (bảo vệ hệ thống thiết yếu), cấm người dùng hoặc phần mềm tắt",
                item_name
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_kb_parses_valid() {
        let kb = StartupKnowledgeBase::load_embedded().expect("Nạp KB nhúng thành công");
        assert_eq!(kb.schema_version, 1);
        assert!(kb.items.len() >= 16);
    }

    #[test]
    fn test_matching_seeds() {
        let kb = StartupKnowledgeBase::global();

        // 1. Safe: Spotify
        let (rec_sp, reason_sp, _) = kb.match_item(
            "Spotify",
            Some(r"C:\Users\DELL\AppData\Roaming\Spotify\Spotify.exe"),
        );
        assert_eq!(rec_sp, Recommendation::Safe);
        assert!(reason_sp.contains("Spotify"));

        // 2. Keep: SecurityHealthSystray
        let (rec_sec, _, risk_sec) = kb.match_item(
            "SecurityHealth",
            Some(r"C:\Windows\System32\SecurityHealthSystray.exe"),
        );
        assert_eq!(rec_sec, Recommendation::Keep);
        assert!(risk_sec.is_some());

        // 3. Tradeoff: OneDrive
        let (rec_od, _, _) = kb.match_item(
            "OneDrive",
            Some(r"C:\Program Files\Microsoft OneDrive\OneDrive.exe"),
        );
        assert_eq!(rec_od, Recommendation::Tradeoff);

        // 4. Unknown: CustomApp
        let (rec_unk, reason_unk, _) = kb.match_item("MyRandomApp", Some(r"C:\Tools\custom.exe"));
        assert_eq!(rec_unk, Recommendation::Unknown);
        assert!(reason_unk.contains("Chưa có"));
    }

    #[test]
    fn test_keep_invariant_guard_ac04() {
        // Cho phép bật mục keep
        assert!(ensure_can_toggle("SecurityHealth", Recommendation::Keep, true).is_ok());

        // CẤM tắt mục keep (S08-AC-04 -> E-STU-001)
        let err = ensure_can_toggle("SecurityHealth", Recommendation::Keep, false).unwrap_err();
        assert_eq!(err.code(), "E-STU-001");

        // Cho phép tắt mục safe
        assert!(ensure_can_toggle("Spotify", Recommendation::Safe, false).is_ok());

        // Cho phép tắt mục tradeoff
        assert!(ensure_can_toggle("OneDrive", Recommendation::Tradeoff, false).is_ok());
    }
}
