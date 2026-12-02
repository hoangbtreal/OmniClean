use super::types::ItemState;
use std::time::{SystemTime, UNIX_EPOCH};

/// Hằng số số tick 100-nanosecond giữa 1601-01-01 và 1970-01-01 (Windows Epoch sang Unix Epoch)
pub const WINDOWS_TICK: u64 = 116_444_736_000_000_000;

/// Lấy Windows FILETIME hiện tại từ SystemTime
pub fn current_filetime() -> u64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs() * 10_000_000 + (dur.subsec_nanos() as u64 / 100) + WINDOWS_TICK,
        Err(_) => WINDOWS_TICK,
    }
}

/// Giải mã mảng byte từ khóa StartupApproved
/// Trả về: (ItemState, can_toggle, Option<filetime>)
pub fn decode_approved_bytes(bytes: Option<&[u8]>) -> (ItemState, bool, Option<u64>) {
    let Some(data) = bytes else {
        // Mặc định Windows: chưa có khóa thì mục khởi động đang bật
        return (ItemState::Enabled, true, None);
    };

    if data.is_empty() {
        return (ItemState::Enabled, true, None);
    }

    if data.len() < 4 {
        // Dữ liệu ngắn bất thường
        return (ItemState::Unknown, false, None);
    }

    let mut dword_bytes = [0u8; 4];
    dword_bytes.copy_from_slice(&data[0..4]);
    let dword = u32::from_le_bytes(dword_bytes);

    match dword {
        2 | 6 => (ItemState::Enabled, true, None),
        3 => {
            let filetime = if data.len() >= 12 {
                let mut ft_bytes = [0u8; 8];
                ft_bytes.copy_from_slice(&data[4..12]);
                Some(u64::from_le_bytes(ft_bytes))
            } else {
                None
            };
            (ItemState::Disabled, true, filetime)
        }
        _ => {
            // S08-AC-02: Nếu DWORD lạ khác 2, 6, 3 thì gắn nhãn Unknown và vô hiệu hóa nút bật/tắt
            (ItemState::Unknown, false, None)
        }
    }
}

/// Mã hóa cấu trúc 12-byte chuẩn Windows StartupApproved
pub fn encode_approved_bytes(enabled: bool, filetime: u64) -> [u8; 12] {
    let mut out = [0u8; 12];
    if enabled {
        out[0] = 0x02;
    } else {
        out[0] = 0x03;
        out[4..12].copy_from_slice(&filetime.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_none_and_empty() {
        let (state, can_toggle, ft) = decode_approved_bytes(None);
        assert_eq!(state, ItemState::Enabled);
        assert!(can_toggle);
        assert_eq!(ft, None);

        let (state2, can_toggle2, ft2) = decode_approved_bytes(Some(&[]));
        assert_eq!(state2, ItemState::Enabled);
        assert!(can_toggle2);
        assert_eq!(ft2, None);
    }

    #[test]
    fn test_decode_enabled_dword_2_and_6() {
        let bytes2 = [0x02, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let (state2, can_toggle2, ft2) = decode_approved_bytes(Some(&bytes2));
        assert_eq!(state2, ItemState::Enabled);
        assert!(can_toggle2);
        assert_eq!(ft2, None);

        let bytes6 = [0x06, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let (state6, can_toggle6, ft6) = decode_approved_bytes(Some(&bytes6));
        assert_eq!(state6, ItemState::Enabled);
        assert!(can_toggle6);
        assert_eq!(ft6, None);
    }

    #[test]
    fn test_decode_disabled_dword_3() {
        let timestamp: u64 = 133500000000000000;
        let mut bytes = [0u8; 12];
        bytes[0] = 0x03;
        bytes[4..12].copy_from_slice(&timestamp.to_le_bytes());

        let (state, can_toggle, ft) = decode_approved_bytes(Some(&bytes));
        assert_eq!(state, ItemState::Disabled);
        assert!(can_toggle);
        assert_eq!(ft, Some(timestamp));
    }

    #[test]
    fn test_decode_unknown_dword_and_can_toggle_false() {
        // DWORD 1 (như Docker Desktop thấy trong probe)
        let bytes1 = [0x01, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let (state1, can_toggle1, ft1) = decode_approved_bytes(Some(&bytes1));
        assert_eq!(state1, ItemState::Unknown);
        assert!(!can_toggle1);
        assert_eq!(ft1, None);

        // DWORD 99 lạ
        let bytes99 = [0x63, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let (state99, can_toggle99, _) = decode_approved_bytes(Some(&bytes99));
        assert_eq!(state99, ItemState::Unknown);
        assert!(!can_toggle99);

        // Dữ liệu ngắn hơn 4 byte
        let short = [0x02, 0x00];
        let (state_s, can_toggle_s, _) = decode_approved_bytes(Some(&short));
        assert_eq!(state_s, ItemState::Unknown);
        assert!(!can_toggle_s);
    }

    #[test]
    fn test_encode_and_roundtrip() {
        let ft = 133512345678900000u64;
        let enc_disabled = encode_approved_bytes(false, ft);
        assert_eq!(enc_disabled[0], 0x03);
        assert_eq!(enc_disabled[1..4], [0, 0, 0]);
        let (state, can_toggle, decoded_ft) = decode_approved_bytes(Some(&enc_disabled));
        assert_eq!(state, ItemState::Disabled);
        assert!(can_toggle);
        assert_eq!(decoded_ft, Some(ft));

        let enc_enabled = encode_approved_bytes(true, 0);
        assert_eq!(enc_enabled[0], 0x02);
        assert_eq!(enc_enabled[1..12], [0; 11]);
        let (state_en, can_toggle_en, decoded_ft_en) = decode_approved_bytes(Some(&enc_enabled));
        assert_eq!(state_en, ItemState::Enabled);
        assert!(can_toggle_en);
        assert_eq!(decoded_ft_en, None);
    }
}
