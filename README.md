# Payments Resilience Lab

A small payments API, run on local Kubernetes and wrapped in the operational controls a regulated EU payments company needs: monitoring and SLOs, encryption of card data, patching and vulnerability management, backup and DR drills, and incident response. Each control is mapped to DORA / PCI-DSS and linked to evidence.

> **Status:** the AWS layer is designed and validated, not deployed. The working system runs on k3d (local Kubernetes).
>
> Work in progress: Phase 1 of 7 done (API running on k3d). See [Roadmap](#roadmap).

## What's in the repo

| Path | What |
|---|---|
| `app/` | Rust (`axum`) payments API and its Dockerfile. One image, used everywhere |
| `mock-acquirer/` | Simulated card acquirer (third party) with switchable faults, for outage and reconciliation tests |
| `platform/local/` | Local platform on k3d: cluster config, manifests, then Terraform + Helm |
| `infra/aws/` | AWS production design in Terraform, validated without an AWS account |
| `.github/workflows/` | CI: tests, image scanning, signing, Terraform checks |
| `compliance/` | Control matrix, DR drill report, postmortems, runbooks |
| `docs/notes/` | Design notes, decisions and phase notes |

## Run it locally

Requirements: Docker, k3d, kubectl, Terraform, Rust. Development happens on Linux (WSL 2 Ubuntu, see [`docs/notes/Learning/WSL dev setup.md`](docs/notes/Learning/WSL%20dev%20setup.md)).

### On a local Kubernetes cluster

```bash
make cluster     # k3d cluster "payments": 1 server + 1 agent node
make platform    # Terraform: namespaces (later: database operator, monitoring)
make deploy      # build the image, import it into the nodes, apply the app manifests

curl -k https://payments.localhost/healthz/live
curl -k -X POST https://payments.localhost/v1/payments \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: demo-1' \
  -d '{"amount_minor": 1999, "currency": "EUR", "card_number": "4111111111111111"}'

make destroy     # delete the cluster
```

`-k` accepts Traefik's self-signed default certificate (cert-manager with an internal CA comes in Phase 4). `make help` lists all targets.

Payments are kept in memory until Phase 2 adds PostgreSQL, so the API runs as one replica and a restart clears them.

### Without a cluster

```bash
cd app
cargo run

curl localhost:8080/healthz/live
curl -X POST localhost:8080/v1/payments \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: demo-1' \
  -d '{"amount_minor": 1999, "currency": "EUR", "card_number": "4111111111111111"}'
```

Only test card numbers are ever used. The API never logs a full card number, and a test checks this.

## Roadmap

- [x] **Phase 1:** service and cluster: Rust API, container image, k3d, plain YAML deploy
- [ ] **Phase 2:** Terraform + Helm, PostgreSQL (CloudNativePG), Prometheus/Grafana/Loki, first SLO
- [ ] **Phase 3:** CI/CD: tests, Trivy, SBOM, image signing, Terraform checks, Renovate
- [ ] **Phase 4:** security controls: Vault transit encryption, TLS, default-deny NetworkPolicies, Kyverno
- [ ] **Phase 5:** resilience and evidence: Velero + Object Lock backups, DR drill, postmortem, control matrix
- [ ] **Phase 6:** payment correctness and scale: pending payments + reconciliation, autoscaling
- [ ] **Phase 7:** AWS design: Terraform modules, `terraform test`, mocked plan in CI

Controls are **mapped to** DORA and PCI-DSS v4.0.1 to show how they would support those requirements. This project makes no compliance claim.
