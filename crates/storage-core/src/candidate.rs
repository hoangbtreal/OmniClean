//! Shared evidence and disposition model for guarded cleanup candidates.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CandidateDisposition {
    #[default]
    Review,
    InstantSafe,
    VaultQuarantine,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateBlockReason {
    SecretLike,
    RegistryReference,
    TrackedFile,
    DirtyRepository,
    UnresolvedRepository,
    SymlinkOrJunction,
    AmbiguousContent,
    StalePrecondition,
    CanonicalRootUnknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateEvidenceError {
    BlockedWithoutReason,
    BlockReasonOnActionableDisposition,
    InferredRootWithoutWarning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CandidateContentKind {
    #[default]
    Unknown,
    Empty,
    Text,
    Code,
    Patch,
    Archive,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateRepositoryState {
    Clean,
    Dirty,
    Wip,
    Unmerged,
    Nested,
    NoGit,
    Timeout,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CandidateEvidence {
    #[serde(default)]
    pub disposition: CandidateDisposition,
    #[serde(default)]
    pub block_reasons: Vec<CandidateBlockReason>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub canonical_path: Option<String>,
    #[serde(default)]
    pub canonical_root_inferred: bool,
    #[serde(default)]
    pub content_kind: CandidateContentKind,
    #[serde(default)]
    pub content_lines: Option<u64>,
    #[serde(default)]
    pub repository_state: Option<CandidateRepositoryState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateRecord<T> {
    pub item: T,
    #[serde(default)]
    pub evidence: CandidateEvidence,
}

impl<T> CandidateRecord<T> {
    pub fn new(item: T) -> Self {
        Self {
            item,
            evidence: CandidateEvidence::default(),
        }
    }
}

impl CandidateEvidence {
    pub fn validate(&self) -> Result<(), CandidateEvidenceError> {
        if self.disposition == CandidateDisposition::Blocked && self.block_reasons.is_empty() {
            return Err(CandidateEvidenceError::BlockedWithoutReason);
        }
        if self.disposition != CandidateDisposition::Blocked && !self.block_reasons.is_empty() {
            return Err(CandidateEvidenceError::BlockReasonOnActionableDisposition);
        }
        if self.canonical_root_inferred && self.warnings.is_empty() {
            return Err(CandidateEvidenceError::InferredRootWithoutWarning);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_evidence_is_review_only() {
        let evidence = CandidateEvidence::default();

        assert_eq!(evidence.disposition, CandidateDisposition::Review);
        assert!(evidence.block_reasons.is_empty());
        assert!(!evidence.canonical_root_inferred);
        assert_eq!(evidence.content_kind, CandidateContentKind::Unknown);
        assert!(evidence.validate().is_ok());
    }

    #[test]
    fn evidence_validation_rejects_inconsistent_states() {
        let blocked_without_reason = CandidateEvidence {
            disposition: CandidateDisposition::Blocked,
            ..CandidateEvidence::default()
        };
        assert_eq!(
            blocked_without_reason.validate(),
            Err(CandidateEvidenceError::BlockedWithoutReason)
        );

        let actionable_with_reason = CandidateEvidence {
            block_reasons: vec![CandidateBlockReason::SecretLike],
            ..CandidateEvidence::default()
        };
        assert_eq!(
            actionable_with_reason.validate(),
            Err(CandidateEvidenceError::BlockReasonOnActionableDisposition)
        );

        let inferred_without_warning = CandidateEvidence {
            canonical_root_inferred: true,
            ..CandidateEvidence::default()
        };
        assert_eq!(
            inferred_without_warning.validate(),
            Err(CandidateEvidenceError::InferredRootWithoutWarning)
        );
    }

    #[test]
    fn candidate_record_keeps_evidence_separate_from_legacy_item() {
        let record = CandidateRecord::new("legacy candidate".to_string());

        assert_eq!(record.item, "legacy candidate");
        assert_eq!(record.evidence.disposition, CandidateDisposition::Review);
    }

    #[test]
    fn evidence_serializes_safely() {
        let evidence = CandidateEvidence {
            disposition: CandidateDisposition::Blocked,
            block_reasons: vec![CandidateBlockReason::SecretLike],
            warnings: vec!["human review required".to_string()],
            canonical_path: None,
            canonical_root_inferred: false,
            content_kind: CandidateContentKind::Code,
            content_lines: Some(177),
            repository_state: Some(CandidateRepositoryState::Wip),
        };

        let json = serde_json::to_value(&evidence).expect("serialize evidence");

        assert_eq!(json["disposition"], "blocked");
        assert_eq!(json["block_reasons"][0], "secret_like");
        assert_eq!(json["content_kind"], "code");
        assert_eq!(json["repository_state"], "wip");
    }
}
