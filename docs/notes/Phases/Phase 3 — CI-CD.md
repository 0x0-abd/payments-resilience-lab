---
phase: 3
status: in-progress
started: 2026-12-07
finished:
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
- [ ] Renovate (crates, base images, Helm charts, Terraform providers)
- [ ] Weekly scheduled Trivy scan → `compliance/vuln-log.md`

## Surprises / notes

