---
phase: 4
status: done
started: 2026-12-08
finished: 2026-12-08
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
- [x] Default-deny NetworkPolicies; only API reaches DB / Vault / acquirer
- [x] Kyverno: no `:latest` (tag or digest required), resource limits required. Audit mode first, then Enforce (no root is already covered by Pod Security Admission from Phase 1)
- [x] Evidence: a bad pod rejected + a PolicyReport (as text, `compliance/evidence/phase-4/admission-policy.md`)
- [x] Test: card numbers never appear in logs (since Phase 1; now also Vault's logs, and the database row)

## What was built

Three PRs (#12, #13, this one), plus one fix (#14):

```
client ──TLS (internal CA)──► Traefik ──plain, NetworkPolicy──► API ──TLS──► Vault (transit: encrypt + HMAC only)
                                                                 ├──TLS verify-full──► PostgreSQL (ciphertext + HMAC + last 4)
                                                                 └──► mock acquirer (last 4 only)
```

- **TLS:** cert-manager + trust-manager, our own root CA, HTTPS ingress verified with `--cacert`; Vault's certificate from the same CA. API → PostgreSQL `verify-full`.
- **Vault:** Helm (Terraform), Raft storage, TLS, non-root; `make vault-init` (init once, unseal after restarts); `make vault-config` (second Terraform root: transit key `card-pan`, 3 policies, Kubernetes login, audit log to Loki).
- **API:** logs in with its own service-account token (audience `vault`), stores ciphertext + HMAC + last 4; Vault down → 503, nothing stored. Migration 0002 makes encryption mandatory for new rows. `/metrics` on port 9090.
- **Kubernetes Secrets** encrypted at rest (k3s `--secrets-encryption`).
- **NetworkPolicies:** default deny in `payments`, `vault`, `acquirer`, then only the connections in the evidence table.
- **Kyverno:** pinned images and resource requests/limits; Enforce in our 3 namespaces, Audit elsewhere; PolicyReports.
- **e2e:** 41 checks (21 in Phase 3), including the database row, Vault permissions, the intruder pod and Kyverno refusals.

## Evidence collected

All in `compliance/evidence/phase-4/`:

- **Done-when, part 1 — the DB holds only ciphertext** (`card-data-encryption.md`): 8 encrypted rows, 0 rows with the card number; the API's Vault token is refused decrypt (403); audit log shows the API's encrypt calls without the data.
- **Done-when, part 2 — a pod outside the allow-list can't reach it** (`network-isolation.md`): an unlisted pod resolves names but can't reach the database, Vault, the API or the acquirer; the same check fails with the policies removed.
- **Admission** (`admission-policy.md`): `:latest` and missing limits refused in `payments`; PolicyReports show 19 real findings, all in third-party/k3s workloads (Audit).
- **Full e2e run** (`e2e-local.md`).

## Surprises / notes

- **`vault operator unseal -` doesn't read stdin**: it needs a terminal and sent a literal `-` as the key. `vault write sys/unseal key=-` does (tested on a throwaway Vault first).
- **A sealed Vault is never Ready**, so Terraform installs it without waiting (`wait = false`); the init script waits instead.
- **The API's Vault tokens can't even revoke themselves**: `token_no_default_policy` removes Vault's default policy too. Intended: they expire after 15 minutes.
- **Adding a required column to a table with data:** old rows have no ciphertext and nothing to compute it from. `CHECK ... NOT VALID` enforces it for every new row without touching old ones.
- **HMACs change when the key rotates** (`vault:v1:` → `vault:v2:`): a search by card must compute the HMAC for each key version still in use.
- **e2e passed on the PRs but failed on `develop`** (curl exit 60): the run started while cert-manager was still issuing the ingress certificate, and Traefik served its self-signed default. The 60 s retry loop never ran, because a failing `curl` inside `code=$(...)` ends a `set -e` script. Hidden before Phase 4 because `curl -k` never failed. Fixed in #14: wait for the Certificate, and record a failed curl as code 000.
- **The Kubernetes API server isn't a pod**, so a NetworkPolicy can't select it by label: the rule names the server node's address (filled in by `make netpol`). Tested on a scratch cluster: allowing `node:6443` also covers the service address `10.43.0.1:443`, because the rule is checked after the address is translated.
- **Not network traffic, so default-deny doesn't affect it:** `kubectl exec`, `kubectl port-forward` and the kubelet's health probes. But the API server's *service proxy* is network traffic: e2e now checks Vault's health with `kubectl exec` instead.
- **Kyverno 1.20 deprecated its YAML `ClusterPolicy`**: the replacement, `ValidatingPolicy`, is written in CEL, like Kubernetes' own ValidatingAdmissionPolicy (see [[Admission policy]]).
- **A test that only passes proves little:** the "unlisted pod can't reach the database" check was also run with the policies removed, and failed as it should.
- **rustls deprecated its `ring` backend** (no post-quantum key exchange). Kept it, as sqlx uses it too; `aws-lc-rs` would add a C library to the build.

