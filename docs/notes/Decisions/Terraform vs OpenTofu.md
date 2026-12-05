---
status: decided
decide-by: Phase 2
decided: 2026-12-04
choice: Terraform
---

# Terraform vs OpenTofu

**Question:** Which IaC CLI for Layer 1 (k3d contents via the `helm` + `kubernetes` providers) and Layer 3 (AWS design, validated only)?

**Decision: HashiCorp Terraform**, version pinned in `required_version` (≥ 1.7 for `mock_provider`).

## Comparison

| | Terraform | OpenTofu |
|---|---|---|
| Origin | HashiCorp (part of IBM since 2025) | Fork of Terraform 1.5.x, Linux Foundation project, GA Jan 2024 |
| Licence | BSL 1.1 since v1.6 (Aug 2023). Free to use; you just can't sell a competing product | MPL 2.0 (OSI open source) |
| Cost here | Free (CLI only, no HCP Terraform needed) | Free |
| HCL and providers | Reference implementation; `aws`, `helm`, `kubernetes` providers | Same HCL; same providers via the OpenTofu registry |
| `test` framework | `terraform test`; `mock_provider` since 1.7 | `tofu test`, with its own provider mocking |
| Distinct features | Ephemeral resources (1.10), write-only arguments (1.11), HCP Terraform / Stacks | Client-side state encryption (1.7), early variable evaluation (1.8), provider `for_each` and `-exclude` (1.9) |
| CI tooling | `hashicorp/setup-terraform`, tflint, Checkov, Trivy | `opentofu/setup-opentofu`; tflint, Checkov and Trivy work too |
| Recognition in job postings | Very high; most postings, including the one this project targets, say "Terraform" | Rising, mostly at companies that moved after the licence change |
| Main risk | Licence and product direction set by one company | Small feature divergences make moving back to Terraform harder over time |

## Why Terraform

- **The target role and most AWS job postings name it.** The project should show the tool the reviewer is looking for.
- **The builder already knows it well.** Effort goes into Kubernetes, which is the new part.
- **The validation plan was built around it:** `terraform test` with `mock_provider`, and a `plan` with dummy credentials posted as a PR comment.
- **The BSL doesn't apply here:** using the CLI to manage your own infrastructure is allowed.
- **State encryption, OpenTofu's strongest extra, barely matters here.** Layer 3 is never applied, so there's no real state. Layer 1 state is local and gitignored.

## What this commits us to

- Avoid OpenTofu-only syntax, and also avoid Terraform-only features we don't need (ephemeral resources, Stacks). Then the code still runs on `tofu` if someone wants that, and that portability is a point you can make in the README.
- Pin providers in `required_providers` and commit `.terraform.lock.hcl`. Renovate updates both.
- No remote backend for Layer 1 (local state, gitignored). The Layer 3 design documents an S3 backend with DynamoDB/S3 locking and KMS encryption, but it's never initialised.

## Interview lines

- "Terraform, because it's the industry default and what the team uses. I kept the code free of features only one of Terraform or OpenTofu supports, so moving to OpenTofu is just a different CLI binary if licensing ever becomes a concern."
- "Without an AWS account I validated the design with `terraform test` against a mocked provider and a plan with dummy credentials. Checkov and tflint run on every PR."
