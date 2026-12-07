# Evidence: images are scanned, signed by CI, and verifiable by anyone

**Control:** software supply chain: images built once in CI, scanned for vulnerabilities and secrets, published only from `develop` after all checks pass, signed keyless (Sigstore, GitHub OIDC identity), with a signed SBOM. Mapped to PCI-DSS Req 6.2/6.3 (secure development, vulnerability management) and DORA Art. 9 (ICT protection). Background: `docs/notes/Learning/Image signing and supply chain.md`.

**Run:** CI run [47886429962](https://github.com/0x0-abd/payments-resilience-lab/actions/runs/47886429962) on `develop`, commit `2221ae5` (merge of PR #4), 2026-12-07 18:05–18:09 UTC. All 7 jobs passed.

## Published images

| Image | Digest (what was signed) |
|---|---|
| `ghcr.io/0x0-abd/payments-api:2221ae533b99634f67a7626ab53c5061056ac208` | `sha256:748e67fa285ab5e5715f9bb7f50bf474d051ec7025181fefe43cbfee4bb383e5` |
| `ghcr.io/0x0-abd/mock-acquirer:2221ae533b99634f67a7626ab53c5061056ac208` | `sha256:28bc0143e9645aba447e4dec23c99a7f4c35f28adb368976e944d9a608084397` |

**Before publishing,** each image passed Trivy 0.77.0: no fixable HIGH or CRITICAL vulnerabilities and no secrets, in the Debian packages *and* in the Rust crates. Crate versions are embedded by `cargo auditable`; without it, scanners only see the 14 Debian packages.

## Verification (run from a laptop, no login, 2026-12-07)

```bash
cosign verify \
  --certificate-identity-regexp '^https://github.com/0x0-abd/payments-resilience-lab/\.github/workflows/ci\.yml@refs/heads/develop$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  ghcr.io/0x0-abd/payments-api:2221ae533b99634f67a7626ab53c5061056ac208
```

| Check | Expected | Result |
|---|---|---|
| Signature, identity = our `ci.yml` on `develop` (both images) | accepted | **accepted**: claims validated, transparency-log entry verified, certificate chains to Sigstore's CA |
| Same image, identity = `ci.yml` on `main` | rejected | **rejected**: `expected SAN … @refs/heads/main, got … @refs/heads/develop` |
| Same image, identity = another repository | rejected | **rejected**: `no matching CertificateIdentity found` |
| SBOM attestation (`verify-attestation --type spdxjson`, same identity) | accepted | **accepted**: SPDX document, **194 packages** (Debian + Rust crates), e.g. `serde_json 1.0.157`, `sqlx 0.9.1`, `axum 0.8.9` |

The negative checks matter: they show verification is pinned to *who* signed, not just "is there a signature".

## What this proves

- **No signing key exists to leak.** cosign used a throwaway key with a ~10-minute certificate tied to the workflow identity, and the signature is recorded in the public Rekor log.
- **Pull requests can't publish or sign.** Only the `publish` job has `packages: write` and `id-token: write`; it runs only on pushes to `develop`, after `rust`, `deps` and `images` passed.
- **The published image is the scanned image.** It's passed between jobs as a file and never rebuilt.

## Not covered yet

- **The cluster doesn't verify signatures yet.** Local deploys use `k3d image import`. Enforcing signatures at admission (Kyverno `verifyImages`) is an option for Phase 4.
- **Rekor monitoring** for unexpected signatures under our identity: the incident scenario B in the learning note.
