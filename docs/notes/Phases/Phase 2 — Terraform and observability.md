---
phase: 2
status: not-started
started:
finished:
---

# Phase 2 — Terraform and observability

**Goal:** Move deploys to Terraform + Helm; kube-prometheus-stack, Loki, one SLO (e.g. 99.5% success).

**Done when:** a Grafana dashboard shows the SLO and a k6 test moves it.

## Tasks

- [x] Terraform in `platform/local/` with `helm` + `kubernetes` providers
- [x] Mock acquirer service in the `acquirer` namespace ([[Mock acquirer design]])
- [x] kube-prometheus-stack
- [x] Loki
- [ ] SLO + burn-rate alerts (Sloth or Pyrra)
- [ ] Grafana dashboard for the SLO
- [ ] k6 script that moves the SLO

## Surprises / notes

