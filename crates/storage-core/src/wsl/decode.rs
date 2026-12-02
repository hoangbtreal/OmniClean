//! Bộ giải mã đầu ra linh hoạt cho `wsl.exe` và các lệnh Windows CLI.
//!
//! `wsl.exe` có thể xuất ra UTF-16LE (với hoặc không có BOM), UTF-8 (với hoặc không có BOM),
//! hoặc lẫn các ký tự null byte khi bị bắt luồng stdout qua pipe.
//! Module này chuẩn hóa đầu ra về `String` UTF-8 hợp lệ.

/// Giải mã byte slice từ tiến trình wsl.exe thành String UTF-8.
pub fn decode_wsl_output(raw: &[u8]) -> String {
    if raw.is_empty() {
        return String::new();
    }

    // 1. Kiểm tra UTF-16LE BOM: [0xFF, 0xFE]
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
        let u16_slice: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        return String::from_utf16_lossy(&u16_slice).trim().to_string();
    }

    // 2. Kiểm tra UTF-16BE BOM: [0xFE, 0xFF]
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let u16_slice: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect();
        return String::from_utf16_lossy(&u16_slice).trim().to_string();
    }

    // 3. Kiểm tra UTF-8 BOM: [0xEF, 0xBB, 0xBF]
    if raw.len() >= 3 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF {
        return String::from_utf8_lossy(&raw[3..]).trim().to_string();
    }

    // 4. Phát hiện UTF-16LE không có BOM (dạng điển hình của wsl.exe trên Windows)
    // Nếu có ít nhất 4 bytes và các byte lẻ là 0x00 hoặc xen kẽ ASCII
    if raw.len() >= 4 && raw.len().is_multiple_of(2) {
        let mut zero_count_odd = 0usize;
        let mut zero_count_even = 0usize;
        for (i, &b) in raw.iter().enumerate() {
            if b == 0 {
                if i % 2 == 1 {
                    zero_count_odd += 1;
                } else {
                    zero_count_even += 1;
                }
            }
        }

        let half_len = raw.len() / 2;
        // Nếu phần lớn các byte lẻ là 0 (chuẩn UTF-16LE của ký tự ASCII)
        if zero_count_odd > half_len / 2 && zero_count_even < half_len / 4 {
            let u16_slice: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                .collect();
            return String::from_utf16_lossy(&u16_slice).trim().to_string();
        }
    }

    // 5. Fallback chuẩn UTF-8
    String::from_utf8_lossy(raw).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s07_ac_03_decode_utf16_with_bom() {
        // "WSL version: 2.7" UTF-16LE with BOM
        let mut bytes = vec![0xFF, 0xFE];
        for ch in "WSL version: 2.7".encode_utf16() {
            bytes.extend_from_slice(&ch.to_le_bytes());
        }
        let decoded = decode_wsl_output(&bytes);
        assert_eq!(decoded, "WSL version: 2.7");
    }

    #[test]
    fn test_s07_ac_03_decode_utf16le_without_bom() {
        // "WSL version: 2.7.13.0" UTF-16LE raw without BOM (như wsl.exe xuất ra)
        let mut bytes = Vec::new();
        for ch in "WSL version: 2.7.13.0".encode_utf16() {
            bytes.extend_from_slice(&ch.to_le_bytes());
        }
        let decoded = decode_wsl_output(&bytes);
        assert_eq!(decoded, "WSL version: 2.7.13.0");
    }

    #[test]
    fn test_s07_ac_03_decode_utf8_with_bom() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("Đĩa ảo WSL2 Tiếng Việt".as_bytes());
        let decoded = decode_wsl_output(&bytes);
        assert_eq!(decoded, "Đĩa ảo WSL2 Tiếng Việt");
    }

    #[test]
    fn test_s07_ac_03_decode_utf8_plain() {
        let text = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/sdc 1055762868 25165824 976865208 3% /";
        let decoded = decode_wsl_output(text.as_bytes());
        assert_eq!(decoded, text);
    }
}
