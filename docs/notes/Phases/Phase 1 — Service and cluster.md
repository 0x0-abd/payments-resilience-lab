---
phase: 1
status: not-started
started:
finished:
---

# Phase 1 — Service and cluster

**Goal:** Rust `axum` API, Dockerfile, k3d cluster, plain YAML deploy.

**Done when:** `curl https://payments.localhost/healthz/live` answers from inside k3d.

## Tasks

- [ ] Repo layout, README skeleton (summary, status line, "run it locally")
- [ ] `app/`: `axum` server with `/healthz/live`, `/healthz/ready` (stub), `/metrics`, `POST /v1/payments` (in-memory stub); JSON logging
- [ ] Multi-stage Dockerfile → distroless runtime image
- [ ] `platform/local/k3d-config.yaml`: port 443 via k3d load balancer + local registry
- [ ] `Makefile`: `cluster`, `build`, `push`, `deploy`, `destroy`
- [ ] Plain YAML: Deployment (probes, limits, non-root), Service, Ingress
- [ ] `payments` namespace labelled `pod-security.kubernetes.io/enforce: restricted`; Deployment `securityContext` passes it (see [[Admission policy]])
- [ ] Verify `curl https://payments.localhost/...`

## Surprises / notes

