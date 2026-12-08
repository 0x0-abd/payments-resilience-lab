---
status: decided
decide-by: Phase 4
decided: 2026-12-08
---

# Security controls design

**Question:** How do Phase 4's controls work in detail: card-data encryption, Vault setup, TLS, network isolation, admission policy? Goal: the database holds only ciphertext, and a pod outside the allow-list can't reach it.

**Starting point:** a full card number travels client → Traefik → API, and (new in Phase 4) API → Vault. The mock acquirer only receives the last 4 digits; API → Postgres is already TLS (`sslmode=require`).

**Options and decisions**

| # | Question | Options | Decision |
|---|---|---|---|
| 1 | What the database stores for the card | A: ciphertext + HMAC + last 4 · B: HMAC + last 4 only | **A** |
| 2 | How Vault is configured | A: Terraform installs it; a script initialises and unseals; a second Terraform config sets up transit, policies, Kubernetes auth · B: one shell script | **A** |
| 3 | How the API logs in to Vault | A: the API itself (Kubernetes auth with its service-account token) · B: Vault Agent sidecar | **A** |
| 4 | How far TLS goes | A: cert-manager for the ingress and Vault; Traefik → API plain inside the cluster · B: A + the API serves HTTPS · C: A + a service mesh (Linkerd, Istio ambient) for mTLS between all pods · D: A + Cilium transparent encryption | **A** (comparison below) |
| 5 | `/metrics` port | A: own port 9090 · B: stay on 8080 | **A** |
| 6 | Kyverno scope; image-signature check at admission | Rules: tag/digest required (no `:latest`), requests/limits required. Signatures: A: Backlog · B: now, deploying from GHCR | **Enforce** in `payments`, `acquirer`, `vault`; **Audit** elsewhere. Signatures: **A (Backlog)** |
| 7 | Encrypt Kubernetes Secrets at rest | A: k3s `--secrets-encryption` · B: Backlog | **A** |

**Why:**
1. **Ciphertext + HMAC** shows the full key-management story: the API can encrypt but not decrypt; decrypt belongs to a separate role nothing in the cluster uses; key rotation and rewrap (re-encrypt without seeing the plaintext) are tested in the Phase 5 drill. The HMAC (a keyed fingerprint: same card → same value) finds "all payments with this card" without decrypting. Honest caveat: our flow never reads the card back, so in production a payment provider's token would replace even the ciphertext (PCI-DSS: don't store card data without a business need). The HMAC is tied to a key version (`vault:v1:`): after rotation, a search by card computes it for each version still in use.
2. **Configuration as code** that can be reviewed and tested. Initialisation stays a script because it *creates* secret material (unseal key, root token) that must never reach Terraform state or Git. The root token passed to the Vault provider is not stored in state.
3. **Fewest moving parts:** no injector webhook, no extra container per pod. About 120 lines of Rust with `reqwest` (already a dependency). No token in env vars or manifests: the pod's own projected service-account token is the credential.
4. See the TLS section below.
5. **NetworkPolicies filter by port, not path.** On one port, letting Prometheus scrape `/metrics` also lets it send `POST /v1/payments`. On a separate port, Prometheus may reach only 9090 and only Traefik may reach 8080.
6. Enforce where our workloads live; Audit for third-party charts first (some ship without limits). **Signature verification needs images from a registry**; local deploys use `k3d image import`, so there's nothing to verify yet.
7. **Secrets are base64 in k3s's datastore**, not encrypted. One k3s flag; the cluster is recreated once (local test data only).

**Still deferred:** Vault dynamic database credentials, `request_hash` (see [[Backlog]]).

## TLS: cert-manager, app TLS, or a service mesh?

**cert-manager and a service mesh are not alternatives; they solve different problems.**

- **cert-manager** *issues and renews certificates*. It doesn't encrypt any traffic itself: Traefik and Vault use the certificates it creates. It's needed in every option, because a mesh doesn't secure the client → ingress hop, and most meshes use cert-manager for their own root certificate anyway.
- **A service mesh** (Linkerd, Istio) puts a proxy next to every pod. The proxies encrypt all pod-to-pod traffic with **mTLS** (both sides prove identity) automatically, without app changes.

| | **A: cert-manager only** (chosen) | B: + app serves HTTPS | C1: + Linkerd | C2: + Istio ambient | D: + Cilium encryption |
|---|---|---|---|---|---|
| Client → Traefik | TLS (internal CA) | TLS | TLS | TLS | TLS |
| Traefik → API (carries the card number) | **plain, inside the cluster** | TLS | mTLS | mTLS | encrypted between nodes only |
| API → Vault | TLS (Vault's cert from cert-manager) | TLS | TLS (+ mTLS) | TLS (+ mTLS) | TLS |
| Workload identity (who is calling) | no; NetworkPolicy by namespace/label | no | **yes** (per service account) | **yes** | partial |
| What it adds | 1 Helm chart, ~3 pods | TLS server + cert reload in Rust; probes and scraping over HTTPS | control plane + a proxy in **every** meshed pod (~20 MB each, extra latency); Traefik must be meshed | control plane + a `ztunnel` per node, CNI plugin | replaces k3s's network (flannel) entirely |
| Fit with Pod Security `restricted` | yes | yes | needs the **linkerd-cni** plugin, otherwise each pod's init container needs `NET_ADMIN` | CNI plugin and `ztunnel` need privileges in their own namespace | runs privileged as the network layer |
| Licence / availability | Apache 2.0 | — | open-source project ships **edge** releases only; stable releases come from a vendor (Buoyant), free only for small companies | Apache 2.0 | Apache 2.0 |
| Learning cost now | low | medium | high | high | high, and fiddly in k3d |

**Why A, with the gap stated openly:**
- **The one plain hop is Traefik → API, inside the cluster.** It is limited by default-deny NetworkPolicy: only Traefik may reach the API's port 8080. PCI-DSS Req 4 requires strong cryptography for card data over **open, public** networks; internal encryption is good practice, not that requirement. The gap is still documented as a known limitation rather than hidden.
- **A mesh is the right production answer, not a lab one.** It would double the number of moving parts, needs CNI work to stay under PSA `restricted`, and isn't something to bluff about in an interview after a weekend with it.
- **The production design (Phase 7)** states it: mTLS between services via a mesh (e.g. Istio ambient or Linkerd on EKS) or AWS VPC Lattice, TLS on the ALB, and card data that ideally never reaches our services at all (payment provider hosted fields).

## Interview lines

- "cert-manager issues certificates; a mesh encrypts traffic between pods. I used cert-manager for the ingress and Vault, and documented the one plain in-cluster hop, protected by default-deny NetworkPolicy. In production I'd add mTLS with a mesh."
- "The API can encrypt card numbers but can't decrypt them. Decrypt is a separate Vault role nothing in the cluster holds."
- "The HMAC lets you search by card without decrypting: same card, same fingerprint, but useless without the Vault key."
