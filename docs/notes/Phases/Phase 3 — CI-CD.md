---
phase: 3
status: not-started
started:
finished:
---

# Phase 3 — CI/CD

**Goal:** Full GitHub Actions pipeline + Renovate.

**Done when:** a PR with a known-vulnerable crate fails.

## Tasks

- [ ] App checks: `cargo fmt --check`, `clippy`, `test`, `audit`
- [ ] Image: distroless, tagged with commit SHA (never `latest`)
- [ ] Image security: Trivy (fail on HIGH/CRITICAL), Syft SBOM, cosign signature
- [ ] Terraform: `fmt -check`, `validate`, `tflint`, Checkov/Trivy config, `terraform test`
- [ ] E2E: k3d in the runner, apply Layer 1, smoke tests, tear down
- [ ] Renovate (crates, base images, Helm charts, Terraform providers)
- [ ] Weekly scheduled Trivy scan → `compliance/vuln-log.md`

## Surprises / notes

