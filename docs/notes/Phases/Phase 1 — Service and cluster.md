---
phase: 1
status: done
started: 2026-12-05
finished: 2026-12-06
---

# Phase 1 — Service and cluster

**Goal:** Rust `axum` API, Dockerfile, k3d cluster, plain YAML deploy.

**Done when:** `curl https://payments.localhost/healthz/live` answers from inside k3d.

## Tasks

- [x] Repo layout, README skeleton (summary, status line, "run it locally")
- [x] `app/`: `axum` server with `/healthz/live`, `/healthz/ready` (stub), `/metrics`, `POST /v1/payments` (in-memory stub); JSON logging
- [x] Multi-stage Dockerfile → distroless runtime image
- [x] `platform/local/k3d-config.yaml`: port 443 via k3d load balancer ~~+ local registry~~ (replaced by `k3d image import`, see below)
- [x] `Makefile`: `cluster`, `build`, ~~`push`~~ `import`, `deploy`, `destroy` (+ `test`, `run`, `stop`, `start`, `undeploy`)
- [x] Plain YAML: Deployment (probes, limits, non-root), Service, Ingress
- [x] `payments` namespace labelled `pod-security.kubernetes.io/enforce: restricted`; Deployment `securityContext` passes it (see [[Admission policy]])
- [x] Verify `curl https://payments.localhost/...`: `curl -k https://payments.localhost/healthz/live` → 200

## What was built

- **API (`app/`):** ~620 lines of Rust plus tests. Lib + thin `main.rs`, so tests drive the real router in-process.
  - **Endpoints:** health, `/metrics`, `POST`/`GET /v1/payments`.
  - **Idempotency keys:** one payment per key.
  - **Card data:** `CardNumber` prints only as `****1111`.
  - **Request IDs** in every JSON log line.
  - **Graceful shutdown:** SIGTERM → readiness 503 → 5 s drain → exit.
  - Background: [[IDs and keys]].
- **Image:** two-stage build, `distroless/cc-debian13:nonroot`, **33.4 MB**, UID 65532, tagged with the git commit (`-dirty` if `app/` has uncommitted changes).
- **Cluster:** k3d `payments`, 1 server + 1 agent, k3s **v1.37.3** (pinned to match kubectl 1.37), host `127.0.0.1:443` → Traefik.
- **Manifests (`platform/local/manifests/`):** a namespace with PSA `restricted`, a Deployment (1 replica), a ClusterIP Service, and an Ingress for `/v1` and `/healthz` only, HTTPS only.

## Evidence collected

- `kubectl -n payments run bad --image=busybox` → **Forbidden**, `violates PodSecurity "restricted:latest"` (PCI-DSS Req 2; for the control matrix).
- `curl -k https://payments.localhost/metrics` → **404**: metrics aren't exposed outside the cluster.
- `tests/no_pan_in_logs.rs`: no full card number in logs or responses, including error responses. Verified to fail when masking is broken on purpose.
- Graceful shutdown: `docker stop` → clean exit after the ~5 s drain. In k8s, `rollout restart` → the new pod is Ready before the old one terminates.

## Surprises / notes

### Kubernetes
- **Self-healing and rolling updates are the same reconcile loop.** Deleting the pod → a new one within seconds. `rollout restart` → a new ReplicaSet (same image, new template hash), new pod Ready first, then the old one drained. Full write-up: [[Deployments and self-healing]].
- **In-memory state dies with the pod.** After `rollout restart`, `GET` on an earlier payment → 404. That's why `replicas: 1` until Postgres (Phase 2): with 2 pods, each would have its own store, and idempotency would only hold per pod.
- **Nodes don't share Docker's image store.** Each k3d node runs its own containerd, so the image must be imported (`make import`), and the Deployment uses `imagePullPolicy: Never` (clear `ErrImageNeverPull` if it's missing). **No local registry** for now: simpler, no registry DNS/naming quirks. Revisit if CI needs one.
- **The default k3s in k3d 5.9 is 1.35**, two versions behind kubectl 1.37 (only ±1 is supported). Pinned `rancher/k3s:v1.37.3-k3s1`.
- **HTTPS works before cert-manager:** Traefik serves its self-signed default certificate on 443, hence `curl -k`. cert-manager with an internal CA comes in Phase 4.
- **`curl` resolves `*.localhost` to 127.0.0.1 by itself:** no hosts-file entry needed.
- **The 404 before the Ingress existed was a good sign:** it proved host → load balancer → Traefik worked; Traefik just had no route.
- **Probe requests are logged** (readiness every 5 s, liveness every 10 s): noisy. During drain, the readiness 503 is logged at ERROR by tower-http. Quieten both before Loki alerting in Phase 2.

### Docker / WSL
- **`docker stop` waits only ~3 s on this engine** (measured with a container that ignores SIGTERM), shorter than our 5 s drain → `make: Error 137` (137 = 128 + SIGKILL 9). `make run` now passes `--stop-timeout 30`, matching the pod's `terminationGracePeriodSeconds`. Same lesson as Kubernetes: the grace period must exceed drain + longest request.
- **Docker Desktop not running gives a misleading error:** the Linux `docker` link (`/mnt/wsl/docker-desktop/...`) disappears, the Windows `docker.exe` on PATH runs instead → `npipe:////./pipe/dockerDesktopLinuxEngine ... cannot find the file`. Fix: start Docker Desktop.
- **Dockerfile dependency caching:** building against a placeholder `main.rs` first keeps compiled crates in a cached layer. `touch` on the real sources is needed, or cargo can keep the empty placeholder binary.

### Rust
- **serde error messages quote the input**, e.g. `invalid type: integer 4111111111111111`. Invalid JSON bodies therefore get a fixed error message, never axum's.
- **The no-PAN log test was flaky** (failed ~4 runs in 6) alongside parallel tests: tracing caches "nobody is listening" per log statement. Moved to its own test binary. The "masked card *must* appear" assertion is what caught it; without it, the test would have passed while checking nothing.
- **tower-http 0.7:** `TimeoutLayer::new` is deprecated → `TimeoutLayer::with_status_code`.
- **Metrics middleware sits outside the timeout**, so timed-out requests still count against the success SLI.

### Decisions made during the phase
- **UUID v7 for payment IDs from Phase 2** (request IDs stay v4). See [[IDs and keys]].
- **`k3d image import` instead of a local registry** (above).
