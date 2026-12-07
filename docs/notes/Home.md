---
tags: [home]
---

# Payments Resilience Lab

Small payments API on k3d, wrapped in the controls a regulated EU fintech expects, each mapped to DORA / PCI-DSS with evidence. AWS layer is designed and validated, not deployed.

## Phases

- [x] [[Phase 1 — Service and cluster]]
- [ ] [[Phase 2 — Terraform and observability]]
- [ ] [[Phase 3 — CI-CD]]
- [ ] [[Phase 4 — Security controls]]
- [ ] [[Phase 5 — Resilience and evidence]]
- [ ] [[Phase 6 — Payment correctness and scale]]
- [ ] [[Phase 7 — AWS design]]

Minimum strong version if time runs out: Phases 1–3 + 5 + control matrix.

## Decided

- [[OpenBao vs Vault]]: **Vault Community Edition**
- [[Terraform vs OpenTofu]]: **Terraform**
- [[SeaweedFS over MinIO]]: **SeaweedFS** for local S3
- [[Admission policy]]: **Pod Security Admission** (Phase 1) + **Kyverno** (Phase 4)
- [[Local Docker setup]]: **Docker Desktop** engine, work inside **WSL Ubuntu** (setup: [[WSL dev setup]])
- [[Mock acquirer design]]: small **Rust service** in its own `acquirer` namespace, runtime fault injection

## Open decisions

- [[SeaweedFS chart details]] (verify on install)

## Design

- [[API architecture]]: components, ports, request sequence, data model, NetworkPolicy allow-list
- [[API health and shutdown]]: liveness/readiness, graceful shutdown, timing budget
- [[Payments SLO]]: SLI definition, assumptions and limits, burn-rate alerts, dashboard

## Elsewhere

- [[Backlog]]: postponed ideas
- Work log: `Log/` (one note per day)
- Learning: [[Kubernetes]], [[Kubernetes probes]], [[Deployments and self-healing]], [[IDs and keys]]
- Claude context (local only): [[HANDOFF]], [[project-plan]], [[compliance-guide]]
