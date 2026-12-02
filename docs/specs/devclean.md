---
id: omnicleaner-devclean
type: module-design
status: active
title: OmniCleaner — DevClean and Vibe Code Orphan Cleaner
tags: [omnicleaner, storage-core, devclean, s16, safety]
parent: omnicleaner-storage-core
---

# Responsibility

S06 DevClean and S16 Vibe Code Orphan Cleaner identify reproducible development residue and abandoned AI-assisted development artifacts on local storage. They produce explainable dry-run candidates and hand all state-changing work to the S04 Action Engine/Vault boundary.

S06 remains responsible for ecosystem build/dependency residue. S16 covers floating, malformed, orphaned, and agent-generated artifacts that cannot be established as ordinary ecosystem output. The modules may share evidence and guards, but neither owns direct deletion.

# Boundary

- Operates only on local filesystem/index data supplied by `storage-core`; no UI, MyOffice, remote service, model, or network dependency.
- Never treats a filename, age, or directory location alone as permission to remove content.
- Never traverses through a symlink or junction to mutate its target.
- Never proposes a Git worktree or nested repository for removal until repository state, unmerged commits, untracked files, and WIP changes have been inspected with `GIT_OPTIONAL_LOCKS=0`.
- Secret-like content, registry-referenced paths, symlink targets, tracked files, and unresolved repository state are blocked by default. A missing canonical root may be inferred for visibility with a warning, but the candidate is not instant-safe and requires explicit human confirmation before action.
- All new destructive outcomes are plans for S04 Vault/quarantine with manifest, preconditions, undo metadata, and explicit dry-run evidence. Direct filesystem deletion is outside this module boundary. The existing exported `orphan::safe_delete_orphan_file` is legacy/out of WP1; it is not expanded and its migration/removal requires a separate approved Change Request.
- ADR-008 remains the governing S06 decision; this draft extends its rules and requires an approved change request before implementation changes its frozen contract.

# Detection model

Every candidate carries its detector, evidence, confidence, content/metadata observations, repository context, canonical-path relationship when applicable, and the proposed disposition. A candidate is either:

1. **Review** — evidence is incomplete and no action is yet authorized;
2. **Instant-safe** — reproducible cache or zero-byte malformed/lock artifact with no protected references;
3. **Vault-quarantine** — uncertain or floating artifact held for a TTL and reversible through S04; or
4. **Blocked** — protected, referenced, secret-like, tracked, dirty/WIP repository, ambiguous content, or failed precondition.

The content-before-name gate runs before disposition for malformed names and extensionless files. Empty malformed files and Office lock files may be instant-safe; non-empty text, code, patch, archive, or binary content requires content evidence and is archived rather than directly removed when ambiguity remains.

# Candidate evidence contract

Versioned `DevArtifactCandidate` and `OrphanFileCandidate` wrappers carry additive, serde-defaulted `CandidateEvidence` while leaving the existing `DevArtifact` and `OrphanFile` structs source-compatible. Evidence records disposition, block reasons, warnings, canonical-path evidence, inferred-root status, content kind/line count, and repository state. Missing evidence defaults to `review`, never to an actionable disposition. The model validates that blocked evidence has a reason, actionable evidence has no block reason, and inferred roots carry a warning. The model is descriptive in this slice; detectors and S04 execution remain responsible for populating and enforcing it.

# Required capabilities

- Recognize AI indexer outputs such as `graphify-out/`, `.thinkrail-graphify-backups/`, and `.thinkrail-graphify-staging/`; use configured canonical paths when available, otherwise infer a likely root for a warned, human-confirmed candidate rather than silently treating it as removable.
- Harvest Git worktrees safely, including nested repositories: inspect worktree inventory, status, reachable/unmerged commits, untracked files, and WIP diff; create an Auto-Patch Backup in S04 Vault before any approved remove/prune operation.
- Apply content-before-name classification to malformed names, `~$` locks, zero-byte files, patches, and code-like content.
- Apply quarantine TTL classes: 7 days for temporary/log residue, 14–30 days for floating scripts/staging, and 90 days for archives/legacy backups. TTL expiry is another planned, guarded action, not silent deletion.
- Reuse S05/S05b hashing to identify exact duplicates outside a configured canonical path using both BLAKE3 and SHA-256 evidence, without choosing a canonical copy from heuristics alone.
- Run secret and registry-reference guards before a candidate enters `BatchKind::Devclean` or S16 planning; any secret-like path/content match blocks by default, as do indirect JSON/YAML/package/symlink references.

# Shared safety contract

Plans must be deterministic, explainable, cancellable, and idempotent. A scan must not mutate Git metadata, registry state, source content, or external link targets. A plan records the evidence snapshot and preconditions used to classify each candidate; execution refuses stale or changed preconditions and routes accepted moves through S04.

No implementation may add an AI/LLM inference path, weaken the existing Git safety rules, bypass quarantine, or broaden the root boundary without a separately approved change request. The approved policy is: inferred canonical roots are warning-only; secret matches are blocked; worktree Auto-Patch Backups use a full manifest and 90-day TTL; quarantine TTL uses UTC manifest timestamps and fails closed on invalid/backward time; canonical dedupe requires both BLAKE3 and SHA-256.

# Verification surface

- Unit tests for each detector, content gate, TTL class, canonical-hash decision, secret/registry guard, and blocked outcome.
- Integration tests in destructive sandboxes for dry-run → Vault → undo, stale preconditions, symlink/junction containment, nested repositories, dirty worktrees, WIP backup, and TTL expiry planning.
- Static safety audit proving no direct deletion path is introduced outside the approved quarantine/action boundary.
- `cargo fmt --all -- --check`, targeted Clippy with `-D warnings`, relevant storage-core tests, and `cargo xtask check`.
- Human review is required before changing this draft to `active` or implementing its frozen boundary.
