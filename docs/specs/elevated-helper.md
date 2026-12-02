---
id: omnicleaner-elevated-helper
type: module-design
status: draft
title: OmniCleaner — elevated-helper
tags: [omnicleaner, helper, windows, privilege]
parent: omnicleaner-architecture
---

# Responsibility

Run the smallest privileged Windows operations required for MFT/USN inspection and approved helper modes, communicating through the frozen named-pipe protocol.

# Boundary

The helper does not own UI state, cleanup policy, or arbitrary path deletion. It accepts only protocol commands and validated inputs from the unprivileged application.
