use crate::core::doc::models::{DocxDocument, ProofreadIssue};

// Bộ quy tắc sửa lỗi chính tả & văn phong Tiếng Việt
pub fn proofread_vietnamese(doc: &DocxDocument) -> Vec<ProofreadIssue> {
    let mut issues = Vec::new();

    // Danh sách các cặp lỗi gõ Telex/VNI phổ biến thường gặp
    let common_typos = [
        ("ddang", "đang", "Lỗi gõ thừa phụ âm Telex 'dd'"),
        ("nhaatj", "nhật", "Lỗi bộ gõ Telex chưa chuyển thành 'nhật'"),
        ("bieets", "biết", "Lỗi gõ thừa 'ee' trong Telex"),
        ("cuar", "của", "Lỗi gõ dấu hỏi 'r' chưa ăn vào từ"),
        ("vaf", "và", "Lỗi gõ dấu huyền 'f' chưa ăn vào từ"),
        ("nguwowfi", "người", "Lỗi bộ gõ Telex từ 'người'"),
        ("thuwcj", "thực", "Lỗi bộ gõ Telex từ 'thực'"),
        ("trwocs", "trước", "Lỗi bộ gõ Telex từ 'trước'"),
        ("tieeps", "tiếp", "Lỗi bộ gõ Telex từ 'tiếp'"),
        ("kế hoachj", "kế hoạch", "Lỗi gõ dấu nặng 'j'"),
        (
            "qui định",
            "quy định",
            "Chuẩn chính tả: nên dùng 'quy định' thay vì 'qui định'",
        ),
        (
            "bổ xung",
            "bổ sung",
            "Sai phụ âm: 'bổ sung' thay vì 'bổ xung'",
        ),
        (
            "sắp sếp",
            "sắp xếp",
            "Sai phụ âm: 'sắp xếp' thay vì 'sắp sếp'",
        ),
        (
            "sơ suất",
            "sơ xuất",
            "Sai phụ âm: 'sơ suất' thay vì 'sơ xuất'",
        ),
    ];

    for p in &doc.paragraphs {
        let text = &p.text;

        // 1. Kiểm tra khoảng trắng kép
        if text.contains("  ") {
            issues.push(ProofreadIssue {
                paragraph_id: p.id,
                issue_type: "Spacing".to_string(),
                matched_text: "  ".to_string(),
                suggested_text: " ".to_string(),
                explanation: "Khoảng trắng kép thừa giữa các từ".to_string(),
            });
        }

        // 2. Kiểm tra dấu câu bị cách rời (Lỗi: "từ , khác" hoặc "từ . khác")
        for punct in [",", ".", ":", ";", "!", "?"] {
            let faulty = format!(" {}", punct);
            if text.contains(&faulty) {
                issues.push(ProofreadIssue {
                    paragraph_id: p.id,
                    issue_type: "Punctuation".to_string(),
                    matched_text: faulty.clone(),
                    suggested_text: punct.to_string(),
                    explanation: format!("Dấu câu '{}' không được có dấu cách phía trước", punct),
                });
            }
        }

        // 3. Kiểm tra các lỗi gõ Telex phổ biến
        for (typo, fix, reason) in &common_typos {
            // Tìm theo ranh giới từ đơn giản
            for word in text.split_whitespace() {
                let clean_word = word
                    .trim_matches(|c: char| !c.is_alphabetic())
                    .to_lowercase();
                if clean_word == *typo {
                    issues.push(ProofreadIssue {
                        paragraph_id: p.id,
                        issue_type: "Spelling".to_string(),
                        matched_text: word.to_string(),
                        suggested_text: fix.to_string(),
                        explanation: reason.to_string(),
                    });
                }
            }
        }
    }

    issues
}
