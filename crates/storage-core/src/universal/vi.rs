/// Canonical Vietnamese text normalization conforming to UPGRADE_SPEC Section 5.2.
/// Returns:
/// 1. `text_vi`: NFC precomposed lowercase string preserving diacritics.
/// 2. `text_ascii`: Unaccented lowercase ASCII string (`đ` -> `d`, `Đ` -> `d`, all tones removed).
pub fn normalize_vi(s: &str) -> (String, String) {
    let lower = s.to_lowercase();
    let nfc = canonicalize_vietnamese_nfc(&lower);
    let ascii = strip_vietnamese_diacritics(&nfc);
    (nfc, ascii)
}

/// Canonicalizes decomposed Vietnamese vowels (NFD: vowel + combining tone/accent)
/// into standard precomposed NFC characters.
pub fn canonicalize_vietnamese_nfc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        // Look ahead for combining marks (U+0300..U+0323)
        let mut base = ch;
        while let Some(&next) = chars.peek() {
            if is_combining_mark(next) {
                if let Some(composed) = compose_vietnamese_char(base, next) {
                    base = composed;
                    chars.next();
                    continue;
                }
            }
            break;
        }
        out.push(base);
    }
    out
}

fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{0323}')
}

fn compose_vietnamese_char(base: char, mark: char) -> Option<char> {
    match (base, mark) {
        // e / ê combinations
        ('e', '\u{0300}') => Some('è'),
        ('e', '\u{0301}') => Some('é'),
        ('e', '\u{0303}') => Some('ẽ'),
        ('e', '\u{0309}') => Some('ẻ'),
        ('e', '\u{0323}') => Some('ẹ'),
        ('e', '\u{0302}') => Some('ê'),
        ('ê', '\u{0300}') => Some('ề'),
        ('ê', '\u{0301}') => Some('ế'),
        ('ê', '\u{0303}') => Some('ễ'),
        ('ê', '\u{0309}') => Some('ể'),
        ('ê', '\u{0323}') => Some('ệ'),

        // a / â / ă combinations
        ('a', '\u{0300}') => Some('à'),
        ('a', '\u{0301}') => Some('á'),
        ('a', '\u{0303}') => Some('ã'),
        ('a', '\u{0309}') => Some('ả'),
        ('a', '\u{0323}') => Some('ạ'),
        ('a', '\u{0302}') => Some('â'),
        ('a', '\u{0306}') => Some('ă'),
        ('â', '\u{0300}') => Some('ầ'),
        ('â', '\u{0301}') => Some('ấ'),
        ('â', '\u{0303}') => Some('ẫ'),
        ('â', '\u{0309}') => Some('ẩ'),
        ('â', '\u{0323}') => Some('ậ'),
        ('ă', '\u{0300}') => Some('ằ'),
        ('ă', '\u{0301}') => Some('ắ'),
        ('ă', '\u{0303}') => Some('ẵ'),
        ('ă', '\u{0309}') => Some('ẳ'),
        ('ă', '\u{0323}') => Some('ặ'),

        // o / ô / ơ combinations
        ('o', '\u{0300}') => Some('ò'),
        ('o', '\u{0301}') => Some('ó'),
        ('o', '\u{0303}') => Some('õ'),
        ('o', '\u{0309}') => Some('ỏ'),
        ('o', '\u{0323}') => Some('ọ'),
        ('o', '\u{0302}') => Some('ô'),
        ('o', '\u{031B}') => Some('ơ'),
        ('ô', '\u{0300}') => Some('ồ'),
        ('ô', '\u{0301}') => Some('ố'),
        ('ô', '\u{0303}') => Some('ỗ'),
        ('ô', '\u{0309}') => Some('ổ'),
        ('ô', '\u{0323}') => Some('ộ'),
        ('ơ', '\u{0300}') => Some('ờ'),
        ('ơ', '\u{0301}') => Some('ớ'),
        ('ơ', '\u{0303}') => Some('ỡ'),
        ('ơ', '\u{0309}') => Some('ở'),
        ('ơ', '\u{0323}') => Some('ợ'),

        // u / ư combinations
        ('u', '\u{0300}') => Some('ù'),
        ('u', '\u{0301}') => Some('ú'),
        ('u', '\u{0303}') => Some('ũ'),
        ('u', '\u{0309}') => Some('ủ'),
        ('u', '\u{0323}') => Some('ụ'),
        ('u', '\u{031B}') => Some('ư'),
        ('ư', '\u{0300}') => Some('ừ'),
        ('ư', '\u{0301}') => Some('ứ'),
        ('ư', '\u{0303}') => Some('ữ'),
        ('ư', '\u{0309}') => Some('ử'),
        ('ư', '\u{0323}') => Some('ự'),

        // i combinations
        ('i', '\u{0300}') => Some('ì'),
        ('i', '\u{0301}') => Some('í'),
        ('i', '\u{0303}') => Some('ĩ'),
        ('i', '\u{0309}') => Some('ỉ'),
        ('i', '\u{0323}') => Some('ị'),

        // y combinations
        ('y', '\u{0300}') => Some('ỳ'),
        ('y', '\u{0301}') => Some('ý'),
        ('y', '\u{0303}') => Some('ỹ'),
        ('y', '\u{0309}') => Some('ỷ'),
        ('y', '\u{0323}') => Some('ỵ'),

        _ => None,
    }
}

/// Converts a Vietnamese string into plain ASCII:
/// Maps 'đ' / 'Đ' -> 'd', removes all accents from vowels, strips combining diacritics.
pub fn strip_vietnamese_diacritics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());

    for ch in s.chars() {
        match ch {
            'a' | 'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
            | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' => out.push('a'),
            'e' | 'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => {
                out.push('e')
            }
            'i' | 'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' => out.push('i'),
            'o' | 'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' => out.push('o'),
            'u' | 'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => {
                out.push('u')
            }
            'y' | 'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => out.push('y'),
            'd' | 'đ' => out.push('d'),
            // Skip any residual combining diacritical marks
            '\u{0300}'..='\u{036F}' => {}
            other => out.push(other),
        }
    }

    out
}
