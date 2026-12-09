---
tags: [backlog]
---

# Backlog

Ideas deliberately postponed. Re-evaluate at the start of each phase.

| Item | Why it's wanted | Why not now | Added |
|---|---|---|---|
| **`request_hash` on payments**: same `Idempotency-Key` with a different body → **422** | A client bug that reuses a key for a different payment currently gets the *first* payment back silently. See [[IDs and keys]] | Not needed for the core flow; adds a column and a hash of the canonical request body | 2026-12-06 |
| ~~**Separate metrics port** (e.g. 9090) for `/metrics`~~ **Done in Phase 4** (port 9090) | NetworkPolicies filter ports, not paths: on one port, any pod allowed to reach the API on 8080 can also read `/metrics`. A second port lets the rules say "8080 from Traefik, 9090 from Prometheus only" | Not needed until default-deny NetworkPolicies exist. **Re-evaluate in Phase 4** | 2026-12-06 |
| **Refine DB credential handling.** Options: Vault dynamic DB credentials (short-lived user per pod); app rebuilds its pool when the mounted file changes (rotation without restart); k3s Secrets encryption at rest (`--secrets-encryption`, also protects Velero backups) | The mounted file (Phase 2) stops accidental leaks, but the password is still long-lived and Secrets are only base64 in the datastore | Mounted file is enough to start; Vault arrives in Phase 4. **Re-evaluate in Phase 4** | 2026-12-06 |
| **PostgreSQL 18 → 19** (Renovate PR #10, closed) | Stay on supported majors; 19 brings performance and security work | A major upgrade needs `pg_upgrade` (CNPG supports it by changing `imageName`), a verified backup first and a rollback plan; 19.0 is brand new. Do it as a **planned change in Phase 5**, after backups exist, on 19.1+ | 2026-12-08 |
| **Verify image signatures at admission** (Kyverno `verifyImages`) | The cluster would refuse any image our CI didn't sign: closes incident scenario A in [[Image signing and supply chain]] | Needs deploying from GHCR instead of `k3d image import`. **Re-evaluate in Phase 4** with Kyverno | 2026-12-08 |
| **k3d, kubectl and Terraform versions in CI** updated by hand | Renovate can't update a pinned binary *and* its SHA-256 in one step with our current rules | Rare updates; done together with the k3s minor version (also manual) | 2026-12-08 |
| **Default-deny NetworkPolicies for the platform namespaces** (observability, cert-manager, cnpg-system, kyverno) | Phase 4 covers the card-data path (`payments`, `vault`, `acquirer`); an attacker in Grafana or Alloy can still reach anything not protected on the other side | Each chart's traffic (webhooks, API server, scraping, log shipping) must be mapped first; easy to break the platform | 2026-12-08 |
| **Resource limits for the observability stack**, then Kyverno Enforce there | 10 Audit findings in PolicyReports (Grafana, Alloy, Loki, Prometheus, Alertmanager lack requests or a memory limit) | Needs sizing from real usage (Prometheus/Loki memory grows with data); not on the card-data path | 2026-12-08 |
| **Scheduled Vault snapshots** with a snapshot-only token | `make vault-snapshot` is manual and uses the root token | Needs a CronJob image with vault + S3 client, its own Vault policy and S3 key, and a NetworkPolicy to the store | 2026-12-09 |
| **Clean up old backup versions** after their lock ends | On versioned buckets, expiry only adds delete markers: old versions and old `payments-db-<time>/` folders pile up | Lab size makes it harmless; AWS uses a lifecycle rule on noncurrent versions | 2026-12-09 |
