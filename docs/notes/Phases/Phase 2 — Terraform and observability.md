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

- [ ] Terraform in `platform/local/` with `helm` + `kubernetes` providers
- [ ] Mock acquirer service in the `acquirer` namespace ([[Mock acquirer design]])
- [ ] kube-prometheus-stack
- [ ] Loki
- [ ] SLO + burn-rate alerts (Sloth or Pyrra)
- [ ] Grafana dashboard for the SLO
- [ ] k6 script that moves the SLO

## Surprises / notes

