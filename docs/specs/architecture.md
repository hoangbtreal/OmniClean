---
id: omnicleaner-architecture
type: architecture-design
status: draft
title: OmniCleaner — Architecture
tags: [omnicleaner, architecture, tauri, rust]
parent: omnicleaner-goal
---

# System topology

- React/TypeScript UI in `src/`.
- Tauri application boundary in `src-tauri/`.
- `crates/storage-core` owns indexing, scan, hash, dedupe, devclean, browser, startup, WSL, uninstall, and action/quarantine logic.
- `crates/elevated-helper` owns narrowly scoped privileged MFT/USN and helper IPC operations.
- `xtask` owns static safety and project checks.

# Boundaries

- `storage-core` does not depend on the UI.
- The app does not run as Administrator; privileged work crosses the helper protocol.
- MyOffice is an external optional host/integration boundary, not a dependency or data authority.
- Local index databases remain local and are not MyOffice project databases.

# Verification surface

- `cargo metadata --no-deps --format-version 1`
- `cargo xtask check`
- Frontend `npm run build`
