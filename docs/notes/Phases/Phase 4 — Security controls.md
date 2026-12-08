---
phase: 4
status: in-progress
started: 2026-12-08
finished:
---

# Phase 4 — Security controls

**Goal:** Vault transit, cert-manager TLS, default-deny NetworkPolicies, Kyverno (see [[Admission policy]]). Design choices: [[Security controls design]].

**Done when:** the DB holds only ciphertext and a pod outside the allow-list can't reach it.

## Tasks

- [x] Decide [[OpenBao vs Vault]]: Vault Community Edition
- [ ] Vault via `hashicorp/vault` Helm chart, standalone, Raft on PVC; unseal script with key in a gitignored file
- [ ] Transit key `card-pan`; encrypt + HMAC policy for the API, decrypt in a separate role
- [ ] Kubernetes auth method (no tokens in env vars or manifests); file or Raft storage, not `-dev`
- [ ] cert-manager with internal CA, HTTPS on Traefik
- [ ] Default-deny NetworkPolicies; only API reaches DB / Vault / acquirer
- [ ] Kyverno: no `:latest` (tag or digest required), resource limits required. Audit mode first, then Enforce (no root is already covered by Pod Security Admission from Phase 1)
- [ ] Evidence: a bad pod rejected + a PolicyReport screenshot
- [ ] Test: card numbers never appear in logs

## Surprises / notes

