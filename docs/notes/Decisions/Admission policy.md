---
status: decided
decide-by: Phase 1
decided: 2026-12-05
choice: Pod Security Admission (Phase 1) + Kyverno (Phase 4)
---

# Admission policy

**Question:** How do we stop unsafe pods (running as root, `:latest` image, no resource limits) from ever starting?

**Decision:**
- **Phase 1:** built-in **Pod Security Admission** (PSA), `restricted` level, on the `payments` namespace.
- **Phase 4:** **Kyverno** for the rules PSA doesn't cover: no `:latest`, and resource limits required.

## What admission control is

Every `kubectl apply` (or Helm/Terraform install) goes to the Kubernetes API server. Before saving anything, the API server asks **admission controllers** whether the resource is allowed. If one says no, the resource is refused with a message, and the pod never exists.

This is different from scanning in CI: **CI checks only what goes through the pipeline. Admission control also catches a manual `kubectl apply`.**

## The rules and who enforces them

| Rule | Why | Enforced by |
|---|---|---|
| Run as non-root, no privilege escalation, drop all Linux capabilities, seccomp `RuntimeDefault` | An attacker who breaks into the container isn't root | PSA `restricted` (Phase 1) |
| Image must have a pinned tag or digest, never `:latest` | Every running pod is a known, scanned, traceable version | Kyverno (Phase 4) |
| CPU and memory requests/limits set | One runaway pod can't starve the others | Kyverno (Phase 4) |

Maps to **PCI-DSS Req 2** (secure configuration standards) and Req 6 (only approved, scanned images).

## Options compared

| | Built-in: PSA + ValidatingAdmissionPolicy | Kyverno |
|---|---|---|
| Install | Nothing, already in Kubernetes | One Helm chart, ~400 MB RAM, ns `kyverno` |
| Non-root | PSA: one namespace label | Policy file |
| `:latest`, limits | ValidatingAdmissionPolicy: rules written in CEL (an expression language) | Policy written in plain YAML |
| Audit mode (warn without blocking) | Yes | Yes |
| Evidence | Rejection messages | Rejection messages **plus PolicyReports** (a pass/fail list per resource) |
| Other abilities | Validation only | Can also mutate (add defaults) and generate resources (e.g. a default-deny NetworkPolicy in every new namespace) |
| Recognition | Kubernetes-native | Common in platform and fintech teams |

## Why this split

- **PSA from day one costs one line.** It forces you to write a correct `securityContext` while the Deployment is still small, rather than retrofitting it in Phase 4. Distroless images already run as non-root.
- **Kyverno for the rest:**
  - Its policies are YAML, the same as everything else you'll be writing, so they're easier to learn than CEL.
  - PolicyReports give ready-made evidence for the control matrix.
  - Memory isn't a concern on 16 GB.
- **No duplication:** non-root stays with PSA. Kyverno doesn't re-check it.

## How to roll it out safely

1. Start Kyverno policies in **Audit** mode. They report violations without blocking.
2. Fix what the reports flag. Expect some system charts, such as monitoring exporters, to need exceptions or their own namespace rules.
3. Switch to **Enforce** for `payments` (and other app namespaces).
4. Evidence: `kubectl run bad --image=nginx:latest -n payments` is refused. Screenshot it alongside the PolicyReport.

## Interview lines

- "PSA `restricted` covers the pod-security baseline natively. I used Kyverno only for organisation rules PSA can't express, and kept the two from overlapping."
- "Admission control is the last line of defence: CI scanning can be bypassed by someone with `kubectl` access, admission control can't."
