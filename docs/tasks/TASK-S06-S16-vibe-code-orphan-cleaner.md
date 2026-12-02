---
id: omnicleaner-task-s06-s16-vibe-code-orphan-cleaner
type: task-spec
status: active
title: Upgrade S06 DevClean / S16 Vibe Code Orphan Cleaner
tags: [omnicleaner, s06, s16, vibe-code, devclean, safety]
parent: omnicleaner-devclean
depends-on: [omnicleaner-devclean, omnicleaner-storage-core]
---

# Intent

Extend the accepted S06 DevClean safety model to cover AI-assisted development residue and establish S16 as the guarded Vibe Code Orphan Cleaner. The implementation must preserve the S04 Action Engine/Vault boundary, S05/S05b hashing, the local-only storage boundary, and the prohibition on AI/LLM inference for cleanup decisions.

Source evidence: `.thinkrail/context/HANDOFF_AFTER_TAKEOVER_02.md` and `docs/05-reports/20261201-semas-vibecode-devclean-synthesis.md`.

# Scope

Implement six detector/guard capabilities in `storage-core`, with UI/API exposure only after the core contract is approved:

1. **AI indexer caches** — detect `graphify-out/`, `.thinkrail-graphify-backups/`, and `.thinkrail-graphify-staging/`; protect configured canonical paths, or infer a likely root for a warning-only, human-confirmed candidate when configuration is absent.
2. **Git worktree harvester** — inspect `git worktree list`, repository status, reachable/unmerged commits, untracked files, and nested repositories under bounded timeouts with `GIT_OPTIONAL_LOCKS=0`. Any WIP, untracked file, or unmerged commit requires an Auto-Patch Backup in S04 Vault before an approved remove/prune action.
3. **Content-before-name gate** — classify zero-byte malformed names and `~$` locks separately from non-empty code/patch/text content. Content-like files over 100 lines are archived to Vault, never directly deleted by name heuristic.
4. **Quarantine TTL policy** — assign 7-day, 14–30-day, or 90-day TTL classes to temporary/log, floating script/staging, and archive/legacy residue. Expiry produces a new guarded plan and never silently deletes.
5. **Canonical dedupe** — reuse S05/S05b hash evidence to identify exact duplicates outside canonical paths using both SHA-256 and BLAKE3; require canonical-path evidence and preconditions before planning removal.
6. **Secret and registry guard** — block any secret-like path/content match (`sk-`, `AIza`, `TOKEN`, `.env*`) and inspect JSON/YAML/package/symlink references before admitting candidates to `BatchKind::Devclean` or S16 plans.

# Non-goals

- No changes to `D:\SEMAS\myoffice` or external NEXUS/SEMAS lifecycle files.
- No AI/LLM/model service, network lookup, cloud registry, or semantic inference.
- No direct deletion, Recycle Bin bypass, quarantine bypass, or privileged helper expansion. The existing exported `orphan::safe_delete_orphan_file` remains legacy/out of WP1 and is not expanded.
- No modification of frozen ADR-008, S04 contracts, S05/S05b contracts, or public API names without an approved Change Request.
- No automatic removal of dirty worktrees, WIP, tracked files, referenced paths, secrets, or unresolved nested repositories.

# Work packages

## WP1 — Evidence and candidate model

Add versioned candidate wrappers carrying detector evidence and disposition states without changing existing `DevArtifact`/`OrphanFile` source structs. Preserve deterministic serialization and explainable reasons. Add explicit blocked reasons for protected content, references, repository state, and stale preconditions. Evidence must validate that blocked states have reasons, actionable states have no block reasons, and inferred roots carry warnings.

## WP2 — Pre-flight repository and reference guards

Implement bounded, read-only Git/worktree inspection and nested-repository discovery. Add registry/reference and symlink/junction containment checks. Inspection must be side-effect free and must not write `.git/index` or mutate external targets.

## WP3 — Detection and classification

Implement AI-cache patterns, malformed-name content gate, TTL classification, and canonical duplicate evidence. Keep canonical roots explicit and fail closed when canonical ownership cannot be established.

## WP4 — S04 plan integration

For accepted candidates, create dry-run plans with manifest/preconditions and route moves through the existing S04 Vault. Worktree cleanup requires an Auto-Patch Backup containing the patch and untracked-file backup before remove/prune is even eligible. Undo must restore the original layout or report a bounded, auditable failure.

## WP5 — Verification and audit

Add unit/integration tests in destructive sandboxes, static safety checks, cancellation/timeout coverage, and evidence for byte accounting. Run the repository-required verification suite before implementation is considered complete.

# Acceptance criteria

- [ ] All six capability groups have deterministic detector evidence, confidence, disposition, and human-readable reason.
- [ ] A dirty or WIP worktree, unmerged commit, nested repository, tracked file, secret-like candidate, registry-referenced path, symlink/junction target, or uncertain content is blocked or vaulted with an explicit reason; it is never directly removed.
- [ ] Worktree backup is created and recorded in S04 Vault before any remove/prune plan can execute.
- [ ] Content-before-name tests prove a 0-byte malformed file can be classified independently from a non-empty patch/code file, which is archived rather than deleted.
- [ ] TTL classes are visible in dry-run output, use manifest timestamps, and require a later guarded plan after expiry.
- [ ] Exact duplicate planning requires hash equality plus canonical-path evidence and preserves S05/S05b preconditions.
- [ ] No scan or plan mutates Git metadata, registry state, source content, or symlink/junction targets.
- [ ] No direct deletion API is introduced outside the existing S04-approved boundary; `cargo xtask` safety audit remains green.
- [ ] Targeted tests, all-target Clippy with `-D warnings`, formatting, and `cargo xtask check` pass.

# Approved policy decisions

Human Owner approval recorded for this task:

1. Missing canonical roots may be inferred for visibility, but candidates receive a warning and require explicit human confirmation; they are not instant-safe.
2. Any secret-pattern match in path or content is BLOCKED; no archive or redact-and-delete path is automatic.
3. Auto-Patch Backup stores a full manifest with repository/HEAD/branch metadata, diff, untracked files, hashes, and original path, with a 90-day TTL in S04 Vault.
4. TTL uses UTC timestamps in the manifest and fails closed when time is invalid or moves backward.
5. Canonical dedupe requires both BLAKE3 and SHA-256 evidence for the first implementation slice.

# Verification plan

- **Unit:** detector patterns, content sniffing/line count, TTL classification, canonical-path matching, hash decision, secret/reference guards, and blocked dispositions.
- **Integration:** clean/dirty/WIP/nested Git repositories; untracked and unmerged worktree backup; malformed files; patch/code archive; symlink/junction escape attempts; stale preconditions; undo after Vault move; TTL dry-run and expiry.
- **Static:** `cargo xtask check` safety audit confirms allowed deletion/quarantine boundaries and no forbidden filesystem mutation.
- **Regression:** existing S06/S04/S05/S05b/orphan tests remain green; full relevant storage-core test suite and all-target Clippy pass.
- **Manual:** Human Owner reviews representative dry-run manifests and confirms no source, secret, tracked file, or indirect registry reference is classified as removable.

# Exit condition

This task is `active` after the approval decisions above. Split implementation into reviewable increments; after all acceptance criteria and verification evidence are complete, mark it `done` rather than deleting it.
