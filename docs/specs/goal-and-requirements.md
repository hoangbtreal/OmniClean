---
id: omnicleaner-goal
type: goal-and-requirements
status: draft
title: OmniCleaner — Goal and Requirements
tags: [omnicleaner, desktop, windows, tauri, rust]
---

# Goal

OmniCleaner is a Windows desktop utility for inspecting storage usage and performing guarded cleanup operations through a non-admin Tauri application and a narrowly scoped elevated helper.

# Requirements

- Index and inspect local storage metadata without treating it as MyOffice document data.
- Detect duplicate files, development residues, browser caches, startup entries, and uninstall leftovers through explicit allowlists and safety rules.
- Require dry-run/planning and reversible quarantine/undo flows before destructive actions.
- Keep privileged operations isolated in `crates/elevated-helper`.
- Keep storage and safety logic independent from the React/Tauri UI.
- Preserve frozen S00–S11 contracts and ADR decisions unless a new change request is approved.

# Non-goals

- MyOffice SaaS document storage, RBAC, AI/RAG, collaboration, or cloud synchronization.
- General-purpose administrator services.
- Destructive actions outside the storage-core action/quarantine boundary.
