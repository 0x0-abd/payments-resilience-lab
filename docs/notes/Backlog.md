---
tags: [backlog]
---

# Backlog

Ideas deliberately postponed. Re-evaluate at the start of each phase.

| Item | Why it's wanted | Why not now | Added |
|---|---|---|---|
| **`request_hash` on payments**: same `Idempotency-Key` with a different body → **422** | A client bug that reuses a key for a different payment currently gets the *first* payment back silently. See [[IDs and keys]] | Not needed for the core flow; adds a column and a hash of the canonical request body | 2026-12-06 |
| **Separate metrics port** (e.g. 9090) for `/metrics` | NetworkPolicies filter ports, not paths: on one port, any pod allowed to reach the API on 8080 can also read `/metrics`. A second port lets the rules say "8080 from Traefik, 9090 from Prometheus only" | Not needed until default-deny NetworkPolicies exist. **Re-evaluate in Phase 4** | 2026-12-06 |
| **Refine DB credential handling.** Options: Vault dynamic DB credentials (short-lived user per pod); app rebuilds its pool when the mounted file changes (rotation without restart); k3s Secrets encryption at rest (`--secrets-encryption`, also protects Velero backups) | The mounted file (Phase 2) stops accidental leaks, but the password is still long-lived and Secrets are only base64 in the datastore | Mounted file is enough to start; Vault arrives in Phase 4. **Re-evaluate in Phase 4** | 2026-12-06 |
