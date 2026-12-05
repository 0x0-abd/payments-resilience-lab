---
status: decided
decide-by: Phase 4
decided: 2026-12-04
choice: Vault Community Edition
---

# OpenBao vs Vault

**Question:** Which secrets manager provides transit encryption (and HMAC) for card numbers, as the local stand-in for AWS KMS/HSM?

**Decision: HashiCorp Vault Community Edition**, single node, integrated (Raft) storage, Kubernetes auth.

## Comparison

| | Vault Community Edition | OpenBao |
|---|---|---|
| Origin | HashiCorp (part of IBM since 2025) | Fork of Vault 1.14 (the last MPL release), Linux Foundation project |
| Licence | BSL 1.1 since v1.15 (Aug 2023). Free to use; you just can't sell a competing hosted product | MPL 2.0 (OSI open source) |
| Cost here | Free | Free |
| Transit engine (encrypt, decrypt, HMAC, rotate, rewrap) | Yes | Yes, same API paths |
| Kubernetes auth method | Yes | Yes |
| Integrated Raft storage | Yes | Yes |
| CLI / env vars | `vault`, `VAULT_ADDR`, `VAULT_TOKEN` | `bao`, `BAO_ADDR` (also accepts `VAULT_*`) |
| Helm chart | `hashicorp/vault` | `openbao/openbao` |
| K8s integrations | Agent Injector, CSI provider, Vault Secrets Operator | Agent Injector, CSI provider; smaller ecosystem |
| Not in the free edition | Transform (tokenization / format-preserving encryption), namespaces, performance and DR replication, HSM (PKCS#11) auto-unseal, Sentinel | No paid tier, but has no Transform-style tokenization either |
| Documentation, tutorials, Q&A | Very large | Smaller; mostly Vault docs apply |
| Recognition in job postings | High: "Vault" is the name employers list | Low, but growing |
| Main risk | Licence/vendor direction is set by one company; enterprise features stay paid | Smaller community; features may diverge from Vault over time |

## Why Vault

- **It's the name employers use.** "Vault" on a CV and in a README is recognised immediately. Interviewers rarely ask about OpenBao.
- **Bigger ecosystem and documentation** (Helm chart, Vault Secrets Operator, tutorials). That matters while still learning Kubernetes.
- **The BSL doesn't affect this project.** It's a personal lab that uses Vault internally and doesn't offer it as a service.
- **Low lock-in.** The app only calls `transit/encrypt`, `transit/hmac` and `auth/kubernetes/login`. OpenBao serves the same paths, so switching means changing the address and the Helm chart, not the Rust code.

## What this commits us to

- Helm chart `hashicorp/vault`, standalone mode, Raft storage on a PVC. **Not `-dev` mode**, which loses data on restart and would break the DR drill.
- **Unsealing:** Shamir seal with a single key share. The unseal key goes in a gitignored local file, and a script unseals after restart. This is lab-only: production would auto-unseal with AWS KMS. **Unsealing is a manual step in the DR drill**, so it counts toward the measured RTO.
- **Policies:** `payments-api` may use only `transit/encrypt/card-pan` and `transit/hmac/card-pan`. Decrypt goes to a separate role nothing in the cluster uses by default.
- **README wording:** "Transit encryption with decrypt restricted to one role, as a free stand-in for tokenization." True tokenization (Transform) is Enterprise-only, so the README doesn't claim it.
- **Image pulls:** `hashicorp/vault` is on Docker Hub. Mirror it into the k3d registry to stay under the pull limits.

## Interview lines

- "I chose Vault Community for recognition and ecosystem. I evaluated OpenBao: it's API-compatible for everything I use, so the licence question is a one-line switch rather than a rewrite."
- "In AWS I wouldn't run Vault for this at all: card encryption would use KMS customer-managed keys (or CloudHSM if a dedicated HSM were required), and Vault would only be considered for dynamic secrets."
