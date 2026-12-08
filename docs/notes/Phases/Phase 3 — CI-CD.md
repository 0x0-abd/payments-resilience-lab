---
phase: 3
status: done
started: 2026-12-07
finished: 2026-12-08
---

# Phase 3 — CI/CD

**Goal:** Full GitHub Actions pipeline + Renovate.

**Done when:** a PR with a known-vulnerable crate fails.

## Tasks

- [x] App checks: `cargo fmt --check`, `clippy`, `test`, ~~`audit`~~ `cargo-deny` ([[CI-CD toolchain]])
- [x] Image: distroless, tagged with commit SHA (never `latest`)
- [x] Image security: Trivy (fail on HIGH/CRITICAL), Syft SBOM, cosign signature (keyless; see [[Image signing and supply chain]])
- [x] Terraform: `fmt -check`, `validate`, `tflint`, ~~Checkov~~/Trivy config, `terraform test`
- [x] E2E: k3d in the runner, apply Layer 1, smoke tests (`scripts/e2e.sh`), tear down (the runner is thrown away)
- [x] Renovate (crates, base images, Helm charts, Terraform providers)
- [x] Weekly scheduled Trivy scan → `compliance/vuln-log.md` (plus cargo-deny advisories and config; findings open a `security` issue)

## What was built

One workflow (`.github/workflows/ci.yml`) on every PR and every push to `develop`; publishing only on `develop`, only after everything passed:

```
rust ─┐
deps ─┤ (×2 crates)
infra ┤ terraform fmt/validate/test · TFLint · Trivy config · SLO rules up to date · actionlint
image ┴► (×2) build (cargo auditable) → Trivy (fixable HIGH/CRITICAL, secrets) → Syft SBOM
          └► e2e: k3d + whole platform via Terraform + the scanned images → scripts/e2e.sh (20 checks)
               └► publish (develop only): GHCR → cosign keyless sign → signed SBOM → verify
```

- **Dependencies:** cargo-deny (`deny.toml`): RustSec advisories, licence allow-list, crates.io only.
- **Images:** tagged with the full commit SHA; build once, the scanned image is the tested and published one. `cargo auditable` embeds crate versions so Trivy and Syft see the Rust dependencies, not just the 14 Debian packages.
- **Signing:** keyless cosign with the workflow's GitHub OIDC identity; no stored key. See [[Image signing and supply chain]].
- **E2E:** a throwaway k3d cluster in the runner, the same make targets as the laptop (`make cluster`, Terraform apply, `make acquirer-apply apply`, `make e2e`).
- **`develop` ruleset** (`.github/rulesets/develop.json`): PRs only, 7 required checks, up to date, squash only, no deletion, no bypass (admins included).
- **Renovate** (`renovate.json`): weekly grouped PRs, 3-day minimum release age (not for security fixes), majors need approval, base images and actions pinned by digest; custom rules for CI tool images, the k3s image and the Postgres images.
- **Weekly scan** (`weekly-scan.yml`): verifies and rescans the latest *published* images (including unfixed CVEs), cargo-deny advisories, Trivy config; findings open one `security` issue.
- **Vulnerability log** (`compliance/vuln-log.md`): every finding, time to fix, accepted risks, scan history.

## Evidence collected

All in `compliance/evidence/phase-3/`:

- **Done-when — a PR with a known-vulnerable crate fails** (`vulnerable-crate-pr.md`): PR #3 added `smallvec` 0.6.13 (RUSTSEC-2021-0003, CVSS 9.8) → `deps (cargo-deny mock-acquirer)` failed; under the ruleset it couldn't be merged; closed unmerged. Locally, Trivy also caught the same CVE inside the built image.
- **A real finding on day one:** cargo-deny's first run found RUSTSEC-2026-0649/0650 in `serde_json`, published the day before; fixed in under a day (`vuln-log.md`).
- **Signing** (`image-signing.md`): both images verify from a laptop with no login; wrong branch and wrong repo are rejected; signed SBOM with 194 packages.
- **E2E** (`e2e-ci.md`): 20/20 checks on a fresh cluster in about 4 minutes, before publishing.
- **Branch protection** (`branch-protection.md`): a direct push as admin rejected by GitHub's rule log; the same change accepted as a PR.
- **Renovate and weekly scan** (`renovate-and-weekly-scan.md`): first Renovate PRs, a deferred Postgres major, a clean scan.

## Surprises / notes

### Supply chain
- **A new check finds real problems first.** cargo-deny's first run flagged two `serde_json` advisories one day old, before the planned demo. Trivy config's first run found no `USER` in the Dockerfiles (the `:nonroot` base already ran as 65532; now explicit).
- **Scanners only see what's recorded in the image.** Without `cargo auditable`, Trivy and Syft saw 14 Debian packages and none of our 179 crates.
- **A clean scan proves nothing on its own.** Zero findings in 13 files looked too good, so I scanned a deliberately bad pod (3 HIGH) and pushed a vulnerable crate (PR #3). Test the alarm, not just the silence.
- **The newest commit isn't always published.** The weekly scan first targeted `develop`'s HEAD, which may still be in CI or have failed; it now scans the last successful run's images.

### CI and GitHub
- **`cargo deny check --config` doesn't exist** in 0.22: `--config` is a top-level flag, and `./deny.toml` is the default anyway.
- **WSL repos often have `core.fileMode = false`:** the script was executable on disk but committed as `100644`, so CI couldn't run it. `make e2e` runs `bash scripts/e2e.sh` now, and git stores `100755`.
- **The Prometheus image has no `wget` or `curl`.** The API server's service proxy reaches it without a port-forward: `kubectl get --raw /api/v1/namespaces/observability/services/<svc>:9090/proxy/api/v1/query?...`.
- **GitHub's rule log is evidence by itself:** every push is evaluated and recorded with each rule's result (`gh api repos/<repo>/rulesets/rule-suites`).
- **0 required approvals** is the honest setting for a single maintainer (you can't approve your own PR). With a team: ≥ 1 approval and CODEOWNERS on `.github/`.

### Renovate
- **The 3-day release age earns its keep immediately:** kube-prometheus-stack 94.6.0 was 23 minutes old when Renovate proposed it. The wait shows as a `renovate/stability-days` check, which the ruleset doesn't require, so waiting is a discipline.
- **A database major isn't a dependency bump.** PostgreSQL 19 passed e2e on an *empty* cluster, which says nothing about upgrading data. Closed; it's a planned change for Phase 5 (see [[Backlog]]).
- **No Dependency Dashboard issue appeared** after installing the app. Without it, majors can't be approved from GitHub. Open question; check the Mend job log.

### Decisions made during the phase
- cargo-deny over cargo-audit, GHCR, keyless cosign, Renovate over Dependabot: see [[CI-CD toolchain]].
- Trivy over Checkov for config scanning: one tool for images and configuration.
- E2E applies the **whole** platform, not a slimmed one: slower (about 4 min) but tests what really runs.

