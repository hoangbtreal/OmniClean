use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DocxParagraph {
    pub id: usize,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DocxDocument {
    pub path: String,
    pub file_name: String,
    pub paragraphs: Vec<DocxParagraph>,
    pub word_count: usize,
    pub char_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProofreadIssue {
    pub paragraph_id: usize,
    pub issue_type: String, // Spelling, Punctuation, Spacing, Grammar
    pub matched_text: String,
    pub suggested_text: String,
    pub explanation: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TextEdit {
    pub paragraph_id: usize,
    pub original_text: String,
    pub replacement_text: String,
}
