# Payments Resilience Lab

A small payments API, run on local Kubernetes and wrapped in the operational controls a regulated EU payments company needs: monitoring and SLOs, encryption of card data, patching and vulnerability management, backup and DR drills, and incident response. Each control is mapped to DORA / PCI-DSS and linked to evidence.

> **Status:** the AWS layer is designed and validated, not deployed. The working system runs on k3d (local Kubernetes).
>
> Work in progress: Phase 4 of 7 done (Postgres, observability, a tested SLO, a CI/CD pipeline that scans, tests on a real cluster and signs every image, and security controls: card numbers encrypted by Vault, internal TLS, default-deny networking, admission policy). See [Roadmap](#roadmap).

## What's in the repo

| Path | What |
|---|---|
| `app/` | Rust (`axum`) payments API and its Dockerfile. One image, used everywhere |
| `mock-acquirer/` | Simulated card acquirer (third party) with switchable faults, for outage and reconciliation tests |
| `platform/local/` | Local platform on k3d: cluster config, manifests, then Terraform + Helm |
| `load/` | k6 test that checks the SLO reacts to an acquirer outage and recovers |
| `infra/aws/` | AWS production design in Terraform, validated without an AWS account |
| `.github/workflows/` | CI: tests, image scanning, signing, Terraform checks |
| `scripts/` | End-to-end checks, Vault initialisation and configuration |
| `compliance/` | Control matrix, DR drill report, postmortems, runbooks |
| `docs/notes/` | Design notes, decisions and phase notes |

## Run it locally

Requirements: Docker, k3d, kubectl, Terraform, Rust, k6. Development happens on Linux (WSL 2 Ubuntu, see [`docs/notes/Learning/WSL dev setup.md`](docs/notes/Learning/WSL%20dev%20setup.md)).

### On a local Kubernetes cluster

```bash
make cluster       # k3d cluster "payments": 1 server + 1 agent node (Secrets encrypted at rest),
                   # on Docker network payments-lab
make platform      # backup store first (SeaweedFS outside the cluster, Object Lock buckets, keys →
                   # .secrets/backup-store/), then Terraform: namespaces, PostgreSQL operator,
                   # Prometheus/Grafana/Loki/Alloy, cert-manager + internal CA, Vault, Kyverno, Velero
make vault-init    # once: initialise Vault (keys → .secrets/, gitignored) and unseal it;
                   # again after every restart (Vault starts sealed)
make vault-config  # transit key, policies and Kubernetes login (Terraform, platform/local/vault)
make acquirer-deploy   # the mock acquirer
make deploy        # NetworkPolicies, PostgreSQL (CloudNativePG, WAL archived to the backup store),
                   # then the API
make e2e           # end-to-end checks through the ingress

make ca            # our internal CA certificate → .secrets/internal-ca.crt
curl --cacert .secrets/internal-ca.crt https://payments.localhost/healthz/live
curl --cacert .secrets/internal-ca.crt -X POST https://payments.localhost/v1/payments \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: demo-1' \
  -d '{"amount_minor": 1999, "currency": "EUR", "card_number": "4111111111111111"}'

make grafana     # dashboards ("Payments SLO") and logs on http://localhost:3000 (prints the password)

make acquirer-forward  # in another terminal: the load test switches acquirer faults
make load-slo    # k6, ~35 min: healthy → acquirer outage → recovery; checks the SLO moves

make vault-snapshot  # Vault's data → the locked `vault` bucket

make destroy     # delete the cluster; the backup store and its backups stay
```

The certificate is issued by our own CA (cert-manager), so curl verifies it: no `-k`. `make help` lists all targets.

### Without a cluster

```bash
make test        # fmt, clippy and all tests; starts a throwaway Postgres itself
```

The tests replace Vault and the acquirer with small fakes, so they need only Docker. Running the API itself needs Vault (it never stores a card number unencrypted), so use the cluster for that.

Only test card numbers are ever used. The API never logs a full card number, and a test checks this.

## CI/CD

Every pull request runs: Rust checks and tests, cargo-deny, Terraform/TFLint/Trivy config checks, image build + Trivy scan + SBOM, and an end-to-end test on a throwaway k3d cluster with the whole platform. `develop` accepts changes only through pull requests with all of these green. After a merge, the scanned images are published to GHCR and signed keyless with cosign. Renovate proposes dependency updates weekly; a weekly scan rechecks what's published.

Check that an image was built and signed by this repository's CI:

```bash
cosign verify \
  --certificate-identity-regexp '^https://github.com/0x0-abd/payments-resilience-lab/\.github/workflows/ci\.yml@refs/heads/develop$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  ghcr.io/0x0-abd/payments-api:<commit>
```

## Roadmap

- [x] **Phase 1:** service and cluster: Rust API, container image, k3d, plain YAML deploy
- [x] **Phase 2:** Terraform + Helm, PostgreSQL (CloudNativePG), Prometheus/Grafana/Loki, first SLO (evidence: [`compliance/evidence/phase-2/`](compliance/evidence/phase-2/slo-k6-run.md))
- [x] **Phase 3:** CI/CD: tests, cargo-deny, Trivy, SBOM, keyless image signing, Terraform checks, e2e on k3d, Renovate, weekly scan (evidence: [`compliance/evidence/phase-3/`](compliance/evidence/phase-3/vulnerable-crate-pr.md), [`compliance/vuln-log.md`](compliance/vuln-log.md))
- [x] **Phase 4:** security controls: card numbers encrypted with Vault transit (the API can't decrypt), cert-manager TLS, default-deny NetworkPolicies, Kyverno, Secrets encrypted at rest (evidence: [`compliance/evidence/phase-4/`](compliance/evidence/phase-4/))
- [ ] **Phase 5:** resilience and evidence: Velero + Object Lock backups, DR drill, postmortem, control matrix
- [ ] **Phase 6:** payment correctness and scale: pending payments + reconciliation, autoscaling
- [ ] **Phase 7:** AWS design: Terraform modules, `terraform test`, mocked plan in CI

Controls are **mapped to** DORA and PCI-DSS v4.0.1 to show how they would support those requirements. This project makes no compliance claim.
