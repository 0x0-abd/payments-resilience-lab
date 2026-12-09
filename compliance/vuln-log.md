# Vulnerability log

Every known vulnerability found in our code, dependencies or images, and what was done about it. Mapped to PCI-DSS Req 6.3 (identify and address vulnerabilities) and DORA Art. 9 (ICT protection).

**Sources:** `cargo-deny` (RustSec advisories, every PR and push), Trivy (images and configuration, every PR and push), the weekly scan (`.github/workflows/weekly-scan.yml`: published images including unfixed CVEs, advisories, configuration), Renovate update PRs.

**Time to fix** = from the advisory's publication to the fix being merged. That's the number to watch: our target is **≤ 7 days for critical and high, ≤ 30 days for the rest**. An accepted risk (not fixed) needs a reason, an owner and a review date, and the matching `ignore` entry in `deny.toml` or `.trivyignore`.

| ID | Component | Severity | Published | Found | Found by | Fixed | Time to fix | Action |
|---|---|---|---|---|---|---|---|---|
| RUSTSEC-2026-0649 | `serde_json` 1.0.154 (both crates) | not rated; JSON validation skipped for `RawValue` from a map | 2026-12-06 | 2026-12-07 | cargo-deny, first run | 2026-12-07 | ≤ 1 day | Updated to 1.0.157 (`cargo update -p serde_json`). We don't use `RawValue`; patched anyway. |
| RUSTSEC-2026-0650 | `serde_json` 1.0.154 (both crates) | denial of service; stack overflow when parsing untrusted input | 2026-12-06 | 2026-12-07 | cargo-deny, first run | 2026-12-07 | ≤ 1 day | Updated to 1.0.157. Relevant: the API parses untrusted JSON request bodies. |
| CVE-2026-136270 | `libc6` 2.41-12+deb13u5 in the base image `gcr.io/distroless/cc-debian13:nonroot` (both images) | HIGH; glibc passes `OUTPUT_CHARSET` to setuid programs: local privilege escalation | 2026-12-08 | 2026-12-09 | Trivy, CI image scan on `develop` (merge of #15) | open | | **Accepted until 2026-12-15** (see below). Fixed in Debian (2.41-12+deb13u6, DSA-6693-1) but the newest distroless image still ships deb13u5. Fix = rebuild once distroless publishes the update (the Dockerfiles follow the `nonroot` tag, so any CI run picks it up), then remove the `.trivyignore` line. |

## Accepted risks

| ID | Why accepted | Compensating controls | Owner | Review by |
|---|---|---|---|---|
| CVE-2026-136270 (libc6, base image) | No fixed base image exists yet: Debian fixed it, distroless hasn't rebuilt. Not exploitable in our containers: it needs a setuid program, and the image has none (checked: 0 setuid files). | Pods run non-root with `allowPrivilegeEscalation: false` (setuid couldn't raise privileges anyway), read-only root filesystem, no shell; enforced by Pod Security `restricted`. | builder | **2026-12-15**: the `.trivyignore` entry expires that day and CI fails again. Then: rebuild if distroless has the fix; otherwise decide (extend with reason, or build the runtime image from `debian:trixie-slim` with security updates). |

## Demonstrations (not real findings)

| Date | What | Result |
|---|---|---|
| 2026-12-07 | Demo PR #3 adding `smallvec` 0.6.13 (RUSTSEC-2021-0003, CVE-2021-25900, CVSS 9.8) to prove the gate works | `deps (cargo-deny mock-acquirer)` failed; not merged. See `compliance/evidence/phase-3/vulnerable-crate-pr.md` |

## Scan history

Weekly scans (and manual runs). A run with findings links to its `security` issue.

| Date | Run | Images scanned (commit) | Result |
|---|---|---|---|
| 2026-12-08 | [48105287551](https://github.com/0x0-abd/payments-resilience-lab/actions/runs/48105287551) (manual, first run) | `340514b` | No findings: images clean (HIGH/CRITICAL, incl. unfixed), advisories ok, config 0 |
