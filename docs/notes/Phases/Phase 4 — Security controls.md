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
- [x] Vault via `hashicorp/vault` Helm chart, standalone, Raft on PVC; unseal script with key in a gitignored file
- [x] Transit key `card-pan`; encrypt + HMAC policy for the API, decrypt in a separate role
- [x] Kubernetes auth method (no tokens in env vars or manifests); file or Raft storage, not `-dev`
- [x] cert-manager with internal CA, HTTPS on Traefik
- [ ] Default-deny NetworkPolicies; only API reaches DB / Vault / acquirer
- [ ] Kyverno: no `:latest` (tag or digest required), resource limits required. Audit mode first, then Enforce (no root is already covered by Pod Security Admission from Phase 1)
- [ ] Evidence: a bad pod rejected + a PolicyReport screenshot
- [x] Test: card numbers never appear in logs (since Phase 1; now also Vault's logs, and the database row)

## Surprises / notes

- **`vault operator unseal -` doesn't read stdin**: it needs a terminal and sent a literal `-` as the key. `vault write sys/unseal key=-` does (tested on a throwaway Vault first).
- **A sealed Vault is never Ready**, so Terraform installs it without waiting (`wait = false`); the init script waits instead.
- **The API's Vault tokens can't even revoke themselves**: `token_no_default_policy` removes Vault's default policy too. Intended: they expire after 15 minutes.
- **Adding a required column to a table with data:** old rows have no ciphertext and nothing to compute it from. `CHECK ... NOT VALID` enforces it for every new row without touching old ones.
- **HMACs change when the key rotates** (`vault:v1:` → `vault:v2:`): a search by card must compute the HMAC for each key version still in use.
- **rustls deprecated its `ring` backend** (no post-quantum key exchange). Kept it, as sqlx uses it too; `aws-lc-rs` would add a C library to the build.

