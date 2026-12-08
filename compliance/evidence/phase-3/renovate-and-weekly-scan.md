# Evidence: dependencies are kept current, and published images are rescanned weekly

**Control:** patch management and regular vulnerability scanning. Dependency updates arrive as pull requests that go through the full CI and the `develop` ruleset; published images, crates and configuration are rescanned every week against the latest vulnerability data. Mapped to PCI-DSS Req 6.3.3 (install security patches), Req 11.3 (regular vulnerability scans) and DORA Art. 9 (ICT protection), Art. 28 (third-party risk: Renovate is an ICT third-party service with write access to the repository).

## Renovate

Installed 2026-12-08 as a GitHub App, on this repository only. Configuration: [`renovate.json`](../../../renovate.json). Validated with Renovate 45.22.0 (`renovate-config-validator --strict`); a local dry run found 75 dependencies in 15 files: Rust crates, the Rust toolchain, base images, GitHub Actions, Helm charts, Terraform providers, and (custom rules) CI tool images, Sloth, k3s and the PostgreSQL images.

| Setting | Why |
|---|---|
| Mondays 00:00–06:00 (Europe/Berlin), ≤ 2 new PRs/hour, ≤ 5 open | Updates in one batch, reviewable |
| **Minimum release age 3 days**, except vulnerability fixes | A malicious or broken release is usually pulled within days; security fixes don't wait |
| **Majors need explicit approval** | E.g. a database major is a data migration, not a bump |
| Base images and actions **pinned by digest** | Reproducible builds; Renovate keeps the digests current |
| Grouped PRs | Rust crates; Rust toolchain (`rust-toolchain.toml` + build image); CI tooling; PostgreSQL in all three places together |

**First PRs (2026-12-08):**

| PR | Update | Outcome |
|---|---|---|
| #9 | kube-prometheus-stack 94.5.0 → 94.6.0 (minor) | All CI checks pass. Held by `renovate/stability-days`: released 15:51 UTC, PR opened 16:14 UTC (23 minutes later). Merge after 2026-12-11 ~15:52 UTC. |
| #10 | PostgreSQL 18.7 → 19.0 (major; cluster, CI service, test DB) | **Closed, not merged.** CI passes, but only on an empty database. A major upgrade of a database with data needs `pg_upgrade`, a backup and a rollback plan: deferred to Phase 5 as a planned change (`docs/notes/Backlog.md`). Renovate recorded the ignore. |

**Open point:** no Dependency Dashboard issue had been created by the end of the phase; to investigate in the Mend job log.

## Weekly scan

Workflow [`.github/workflows/weekly-scan.yml`](../../../.github/workflows/weekly-scan.yml): Mondays 06:00 UTC, and on demand.

First run: [48105287551](https://github.com/0x0-abd/payments-resilience-lab/actions/runs/48105287551), 2026-12-08 16:23 UTC (manual dispatch), **passed in about 1.5 minutes**:

| Step | Result |
|---|---|
| Find the latest published commit | `340514b` (last successful CI run on `develop`) |
| Verify signatures (cosign, identity = `ci.yml` on `develop`) | both images verified |
| Trivy, both images: HIGH/CRITICAL, **including unfixed** | none |
| cargo-deny advisories, both crates | `advisories ok` ×2 |
| Trivy config (Terraform, Kubernetes YAML, Dockerfiles) | 0 findings in 15 files |
| Findings issue | not opened (nothing found) |

On a finding, the workflow fails (GitHub emails the owner) and opens or comments on one issue labelled `security`. Each finding is then fixed or accepted with a reason, owner and review date in `compliance/vuln-log.md`.

**Limit:** GitHub disables scheduled workflows in a public repository after 60 days without commits; re-enable it in the Actions tab if the project goes quiet.
