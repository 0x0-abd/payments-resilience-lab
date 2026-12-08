# Evidence: `develop` only changes through reviewed, fully tested pull requests

**Control:** change management for the release branch. Every change reaches `develop` through a pull request, after all CI checks pass on the latest `develop`. Direct pushes are refused, for admins too. Mapped to PCI-DSS Req 6.5.1–6.5.2 (change control) and Req 6.2 (secure development), DORA Art. 9(4)(e) (ICT change management: controlled, recorded, tested changes).

**Ruleset:** `develop` (id 29029836), created 2026-12-08 15:34 UTC from [`.github/rulesets/develop.json`](../../../.github/rulesets/develop.json), so the rules are reviewed like code. Enforcement: active. Bypass list: **empty**.

| Rule | Effect |
|---|---|
| `pull_request` | Changes only through a PR. Squash merge only; review threads must be resolved. Approvals required: **0**, because this is a single-maintainer project and GitHub doesn't allow approving your own PR. With a team this would be ≥ 1, plus CODEOWNERS on `.github/`. |
| `required_status_checks` | 7 checks must pass: `rust`, `deps` ×2, `infra`, `image` ×2, `e2e`. Strict: they must have run against the current `develop`. |
| `required_linear_history` | No merge commits: one commit per PR. |
| `deletion` | `develop` can't be deleted. |

The repository also allows only squash merges and deletes merged branches automatically. (There is no separate force-push rule; the `pull_request` rule already refuses any direct update, forced or not.)

## Test 1: a direct push to `develop` is refused

Pushed a commit straight to `develop` as the repository admin, 2026-12-08 15:35 UTC. GitHub's rule log (rule suite 5660235479):

| Rule | Result |
|---|---|
| `pull_request` | **fail**: "Changes must be made through a pull request." |
| `required_status_checks` | **fail**: "7 of 7 required status checks are expected." |
| `required_linear_history` | pass |
| `deletion` | pass |
| secret scanning (push protection) | pass |

**Overall: fail. The push was rejected; `develop` didn't change.**

## Test 2: the same change through a pull request is accepted

The same commit went in as PR #7, merged 2026-12-08 15:56 UTC as `cdd8a03` after all 7 required checks passed. Rule suite 5660783417: `pull_request`, `required_status_checks`, `required_linear_history` and `deletion` all **pass**.

## Test 3: the vulnerable-crate PR can't be merged

Demo PR #3 (`smallvec` 0.6.13, RUSTSEC-2021-0003) had a failing required check, `deps (cargo-deny mock-acquirer)`, so under the ruleset it couldn't be merged. It was closed unmerged on 2026-12-08 15:39 UTC. See `vulnerable-crate-pr.md`.

## Break-glass

If CI itself is broken, the fix still goes through a PR. In a real emergency an admin can set the ruleset's enforcement to `disabled`. That change is recorded in the organisation/repository audit log with who and when, and must be followed by an incident record and re-enabling it. It is never done to "get a change in quickly".
