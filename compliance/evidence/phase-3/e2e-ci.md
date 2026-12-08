# Evidence: every change is tested end to end on a real cluster before it's published

**Control:** before an image is signed and published, CI deploys it on a throwaway Kubernetes cluster built from the same Terraform and manifests as the local environment, and tests it through the ingress like a client. Mapped to PCI-DSS Req 6.2 (secure development, including testing before release) and Req 3.3/3.4 (no full card number in responses or logs), DORA Art. 8–9 (ICT protection) and Art. 25 (testing of ICT tools and systems).

**Run:** CI run [47893019708](https://github.com/0x0-abd/payments-resilience-lab/actions/runs/47893019708) on `develop`, commit `1c8bd91` (merge of PR #6), 2026-12-07. Job `e2e (k3d cluster)` 18:41–18:45 UTC (about 4 minutes). `publish` started only after it passed.

## What the job does

1. Creates a k3d cluster (k3s, Kubernetes 1.37) on the CI machine: `make cluster`. `k3d` and `kubectl` are pinned and checked against their published SHA-256.
2. Applies the whole platform with Terraform: namespaces with Pod Security "restricted", CloudNativePG, Prometheus, Loki, Alloy. Result: `Apply complete! Resources: 8 added`.
3. Imports **the images Trivy scanned in the same run** (passed between jobs as files, never rebuilt).
4. Deploys the mock acquirer, the Postgres cluster and the API with the same make targets used on the laptop (`make acquirer-apply apply`).
5. Runs `scripts/e2e.sh` (`make e2e`).

## Result

```
  PASS ready
  PASS payment approved: 201
  PASS   status authorized
  PASS   only last 4 digits stored
  PASS   no full card number in response
  PASS same key again: same payment (idempotency)
  PASS   marked as replay
  PASS GET by id
  PASS   same status
  PASS decline is a final answer: 201
  PASS   status declined
  PASS missing Idempotency-Key: 400
  PASS invalid currency: 422
  PASS card number failing the Luhn check: 422
  PASS /metrics not exposed on the ingress: 404
  PASS no full card number in payments logs (91 lines)
  PASS no full card number in acquirer logs (3 lines)
  PASS this run's payment is logged, card masked as ****1111
  PASS Prometheus scrapes 4 targets (2 API pods, acquirer, database)
  PASS payment metrics reach Prometheus
  PASS SLO alert rule loaded
e2e: all checks passed
```

## Limits (stated honestly)

- **A smoke test, not a load or resilience test.** It proves the release works and is wired correctly. Load (k6) and failure drills stay manual and local; see Phase 2 and Phase 5 evidence.
- **The CI cluster is not production-like in size:** one CI machine, two k3d nodes, a single Postgres instance.
- **The TLS certificate is Traefik's self-signed default** (`curl -k`) until cert-manager in Phase 4.
