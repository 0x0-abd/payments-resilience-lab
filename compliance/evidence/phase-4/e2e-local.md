# Evidence: full end-to-end run after Phase 4

**Run:** `make e2e` on the local k3d cluster, 2026-12-08, after `make platform deploy acquirer-deploy` with all Phase 4 changes. The same script runs in CI on a fresh cluster before any image is published (see `../phase-3/e2e-ci.md`). 41 checks (21 at the end of Phase 3).

```
== API through the ingress (https://payments.localhost)
  PASS ready, over HTTPS verified against our internal CA
  PASS   certificate issued by our internal CA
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
== No card numbers in logs (PCI-DSS Req 3.3/3.4)
  PASS no card number in payments logs (137 lines)
  PASS no card number in acquirer logs (5 lines)
  PASS no card number in vault logs (415 lines)
  PASS this run's payment is logged, card masked as ****1111
== Card data at rest (PCI-DSS Req 3.5)
  PASS card stored as Vault ciphertext (vault:v1:...)
  PASS   and as an HMAC fingerprint
  PASS   no full card number in the database row
  PASS   Vault's audit log shows the API's encrypt calls
== Vault: who may do what
  PASS the API's service account can log in
  PASS   any other service account is refused
  PASS   a token not issued for Vault is refused
  PASS   the API's Vault token can't decrypt (403)
== Security platform
  PASS Vault initialised and unsealed
  PASS Kubernetes Secrets encrypted at rest
== Network isolation (default deny)
  PASS unlisted pod is running and can resolve names (DNS allowed)
  PASS   unlisted pod can't reach the database (payments-db-rw.payments:5432)
  PASS   unlisted pod can't reach the Vault (vault.vault:8200)
  PASS   unlisted pod can't reach the API (payments-api.payments:8080)
  PASS   unlisted pod can't reach the acquirer (mock-acquirer.acquirer:8080)
== Admission policy (Kyverno)
  PASS a compliant pod is accepted in payments
  PASS   an image with :latest is refused
  PASS   a pod without requests and limits is refused
== Monitoring
  PASS Prometheus scrapes 4 targets (2 API pods, acquirer, database)
  PASS payment metrics reach Prometheus
  PASS SLO alert rule loaded

e2e: all checks passed
```
