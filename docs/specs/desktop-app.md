---
id: omnicleaner-desktop-app
type: module-design
status: draft
title: OmniCleaner — Tauri Desktop App
tags: [omnicleaner, tauri, react]
parent: omnicleaner-architecture
---

# Responsibility

Expose the OmniCleaner workflows through a non-admin Tauri v2 shell and React frontend.

# Boundary

The desktop app translates UI requests into validated Tauri commands. It must not bypass storage-core safeguards, directly perform destructive filesystem actions, or become a MyOffice SaaS backend.
