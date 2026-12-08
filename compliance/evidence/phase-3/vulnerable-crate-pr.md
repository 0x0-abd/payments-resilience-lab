# Evidence: a pull request adding a vulnerable crate fails CI

**Control:** dependency vulnerability gate on every pull request (cargo-deny, RustSec advisory database). Mapped to PCI-DSS Req 6.3 (identify and address vulnerabilities) and Req 6.2 (secure development), DORA Art. 9 (ICT protection). This is Phase 3's "done when".

**Pull request:** [#3 "DEMO: crate with a known vulnerability (must fail)"](https://github.com/0x0-abd/payments-resilience-lab/pull/3), opened 2026-12-07 17:49 UTC against `develop`, commit `82d38b5`. Not merged.

## The change

One line in `mock-acquirer/Cargo.toml`:

```toml
smallvec = "=0.6.13"
```

`smallvec` 0.6.13 has **RUSTSEC-2021-0003** (also CVE-2021-25900, GHSA-43w2-9j62-hq99): a heap buffer overflow in `SmallVec::insert_many`, CVSS 3.1 base score **9.8 (critical)**, fixed in 0.6.14 and 1.6.1. The crate compiles and nothing calls it, so the only thing standing between it and `develop` is the dependency check.

## Result

CI run [47883455134](https://github.com/0x0-abd/payments-resilience-lab/actions/runs/47883455134), finished in under a minute:

| Check | Result |
|---|---|
| `rust (fmt, clippy, tests)` | pass: the code is fine; cargo only warns that `smallvec` is unused |
| `deps (cargo-deny app)` | pass: the API isn't affected |
| `deps (cargo-deny mock-acquirer)` | **fail** |

From the failing job's log:

```
error[vulnerability]: Buffer overflow in SmallVec::insert_many
93 │ smallvec 0.6.13 registry+https://github.com/rust-lang/crates.io-index
   ├ ID: RUSTSEC-2021-0003
   ├ Advisory: https://rustsec.org/advisories/RUSTSEC-2021-0003
   ├ Announcement: https://github.com/servo/rust-smallvec/issues/252
   ├   - smallvec = '=0.6.13'
advisories FAILED, bans ok, licenses ok, sources ok
```

The check names the advisory, the exact line in `Cargo.lock`, and the fix.

## Merge blocked

At the time of this run, `develop` had no ruleset yet, so GitHub reported the PR as `mergeStateStatus: UNSTABLE`: failing, but still mergeable by hand. On 2026-12-08 the ruleset on `develop` made all 7 checks required (see `branch-protection.md`), so with this check failing the PR could no longer be merged by anyone, admins included. It was then closed unmerged (15:39 UTC).

## Real finding from the same gate

The gate's first run on our real dependencies (PR #2, the same day) found **RUSTSEC-2026-0649 and RUSTSEC-2026-0650** in `serde_json` 1.0.154, published the day before. They were fixed by updating to 1.0.157 before the check was merged. See `compliance/vuln-log.md`.

## How to reproduce

```bash
git switch -c demo/vulnerable-crate
(cd mock-acquirer && cargo add smallvec@=0.6.13)
make deny     # error[vulnerability] RUSTSEC-2021-0003, advisories FAILED
```
