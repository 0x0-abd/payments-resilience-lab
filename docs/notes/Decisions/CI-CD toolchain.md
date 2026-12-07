---
status: decided
decide-by:
decided: 2026-12-07
---

# CI-CD toolchain

**Question:** Which tools and workflow for Phase 3's pipeline? (GitHub Actions on a public repo: free runners, but logs are public, so no stored secrets.)

**Options and decisions**

| # | Question | Options | Decision |
|---|---|---|---|
| 1 | Check crates for known vulnerabilities | `cargo-audit` (RustSec advisories) · `cargo-deny` (advisories + licences + banned/duplicate crates + allowed sources) | **cargo-deny** |
| 2 | Where images go, how they're signed | A: GHCR + cosign key pair (private key as a GitHub secret) · B: GHCR + **keyless** cosign (Sigstore, GitHub OIDC identity) · C: no registry, sign a tarball | **B: GHCR, pushed from `develop` only; keyless cosign; SBOM as a signed attestation** |
| 3 | Misconfiguration scanning (Terraform, Kubernetes YAML) | Trivy for everything · Checkov | **Trivy now**; Checkov added in Phase 7 for the AWS design (its "done when") |
| 4 | Branch flow | push to `develop`, CI only reports · short-lived branches + PRs into protected `develop` | **PRs**: a ruleset on `develop` requires green checks, no direct or force pushes |
| 5 | Dependency updates | Dependabot (built in) · Renovate (GitHub App) | **Renovate**: also updates Helm chart versions inside Terraform, image tags in YAML, Terraform providers and pinned actions |

**Why:**
1. **cargo-deny** does everything `cargo audit` does, and also enforces a licence allow-list and crates.io-only sources (supply chain, PCI-DSS Req 6). The cost is one `deny.toml`.
2. **Keyless signing leaves no long-lived signing key** to protect, rotate or leak. Trust is tied to "built by `ci.yml` in this repo on `develop`", and every signature is in a public transparency log. Full explanation and incident scenarios: [[Image signing and supply chain]]. Local `make deploy` is unchanged (still `k3d image import`).
3. **Trivy is one tool and one report format** for images, Terraform and manifests. Checkov stays in Phase 7, where the plan names it.
4. **A PR is the change record** (PCI-DSS Req 6 change control), and the "done when" (a PR with a vulnerable crate fails) needs PRs anyway. Same gate for every change, even with one author.
5. **Dependabot can't see** the `helm_release` chart versions in Terraform or the CNPG Postgres image tag, which are our most important platform versions.

**Consequences:**
- workflows need explicit minimal `permissions:` per job (`id-token: write` and `packages: write` only for publishing);
- third-party actions are pinned to commit hashes, which Renovate keeps current;
- the Renovate GitHub App and the `develop` ruleset are set up by hand in GitHub settings (documented in the Phase 3 note);
- GHCR package visibility is chosen once in GitHub settings (public, so anyone can pull and verify).
