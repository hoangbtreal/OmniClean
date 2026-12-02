---
id: omnicleaner-storage-core
type: module-design
status: draft
title: OmniCleaner — storage-core
tags: [omnicleaner, storage-core, safety]
parent: omnicleaner-architecture
---

# Responsibility

Provide synchronous local indexing, scanning, hashing, dedupe, cleanup planning, reversible action execution, and read-only system inspections.

# Boundary

Allowed dependencies are local filesystem/Windows adapters and approved Rust crates. The module must not import React/Tauri UI code, MyOffice document/RBAC logic, or remote services. Destructive file operations remain behind the action/quarantine safeguards.
