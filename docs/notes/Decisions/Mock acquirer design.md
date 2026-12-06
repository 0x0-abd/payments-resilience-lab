---
status: decided
decide-by: Phase 2
decided: 2026-12-06
choice: Small Rust axum service in its own namespace
---

# Mock acquirer design

**Question:** How do we simulate the acquirer, the third party that approves or declines card payments, so we can test timeouts, outages, SLO burn and reconciliation?

**Decision: a small second Rust `axum` service, `mock-acquirer`**, in its own `acquirer` namespace. It has runtime-adjustable fault injection and keeps a record of every authorization.

Originally "decide by Phase 6", moved to **Phase 2**: the SLO test needs a dependency that can be made to fail.

## Requirements

1. **Authorize, idempotently by our payment ID.** Our retries must never create a second authorization (see [[IDs and keys]]).
2. **Look up an authorization by payment ID**, so Phase 6 reconciliation can ask "did you charge this?"
3. **Faults that can be changed at runtime:** latency, errors, and the dangerous case, **"charged, but the response was lost"**. k6 tests and drills flip them without a redeploy.
4. **Behaves like a network dependency:** real timeouts, connection errors and slow responses, not an `if` inside our own API.
5. **Fits the existing pipeline:** image build, scanning and deploy.

## Options compared

| Option | Meets 1–2 (idempotency, lookup) | Meets 3 (runtime faults) | Cost | Verdict |
|---|---|---|---|---|
| **Small Rust `axum` service** | Yes, written exactly as needed | Yes, admin endpoint | ~200 lines of Rust; reuses Dockerfile, Makefile, CI | **Chosen** |
| WireMock / MockServer / Mountebank | Poorly: idempotency and lookup mean scripting stubs and querying the server's request log | Yes, built-in delays and faults | JVM: ~250 MB+ RAM, large image, more scan findings | Rejected: fights requirements 1–2 |
| Small Python service | Yes | Yes | Second language in CI (lint, tests, image, Renovate) | Strong alternative: would show Python from the job posting. Rejected to keep one toolchain |
| Toxiproxy in front of a stub | Needs a service behind it anyway | Network-level faults only | Extra component | Not a design on its own; possible add-on later for TCP-level faults |
| Fault switch inside our API | No real network, nothing to look up | Partly | Least code | Rejected: fails 2 and 4, loses the third-party story |

## Design

### Placement

- **Namespace `acquirer`**, Deployment `mock-acquirer`, ClusterIP Service on port **8080**, reached by the API at `http://mock-acquirer.acquirer.svc:8080`.
- **Its own namespace makes it a third party:**
  - our default-deny rules (Phase 4) need an explicit egress rule from `payments` to `acquirer`;
  - outage drills (`kubectl -n acquirer scale deploy/mock-acquirer --replicas=0`) never touch our resources;
  - it gets its own entry in `compliance/third-parties.md`, with an exit plan.
- **Admin endpoints on a separate port, 8081, listening on `127.0.0.1` inside the pod.** No other pod can reach it, not even the API, so nothing needs a NetworkPolicy for it. The only way in is `kubectl port-forward` (`make acquirer-forward`), which itself needs Kubernetes permission (`pods/portforward`). The k6 test (run from the laptop) uses the same port-forward. Same "separate port" reasoning as the metrics-port item in [[Backlog]].
- PSA `restricted` on the namespace, the same security context as the API, and the same distroless image pattern.

### API

| Endpoint | Port | Behaviour |
|---|---|---|
| `POST /authorize` | 8080 | Headers: `Idempotency-Key: <our payment id>`, `x-request-id`. Body: `amount_minor`, `currency`, `card_last4`. Same key again → **same stored response**, no new authorization. Response: `{"status": "approved" \| "declined", "acquirer_ref": "..."}` |
| `GET /authorizations/{payment_id}` | 8080 | The stored record, or **404 = never authorized**. Used by reconciliation (Phase 6) |
| `GET /healthz/live`, `/healthz/ready`, `/metrics` | 8080 | As in the API |
| `GET`/`POST /admin/faults` | 8081 | Read or set `latency_ms`, `error_rate`, `ambiguous_rate` (below). Defaults from env vars |

- **Declines are deterministic, using "magic amounts"**, like real acquirer sandboxes: e.g. an amount ending in `51` → `declined` (insufficient funds). Tests and k6 can then trigger declines on purpose, separately from faults.
- **No card number is sent**, only `card_last4`. A real acquirer receives the full card number (that's the point of sending it). The mock doesn't need it, and keeping card numbers out of a second service keeps it out of PCI scope. In a real integration, the PAN would be decrypted only for that call, by a separate role (see [[OpenBao vs Vault]]).

### Fault modes

| Fault | What the mock does | What our API sees | Why it matters |
|---|---|---|---|
| `latency_ms` | waits before answering | slow responses → latency SLI, p99 | timeouts, HPA scaling (Phase 6) |
| `error_rate` | **503 without recording** anything | an error; retry is safe | SLO burn, alerts, the postmortem scenario |
| `ambiguous_rate` | **records the authorization, then hangs** past our 2 s timeout | a timeout, so the outcome is **unknown** | the dangerous case: the card *was* charged. The API answers `202 pending` (see [[API architecture]] §4); reconciliation must find the record and settle to `authorized` |
| scaled to 0 / killed | connection refused | immediate errors | third-party outage drill (DORA) |

Every fault is counted in metrics (`acquirer_faults_injected_total{type}`), so dashboards can show "injected" versus "observed by the API".

### State

- **In memory for Phase 2:** a map from payment ID to the authorization.
- **Phase 6 needs records to survive a restart.** Otherwise a killed acquirer "forgets" its charges, and the "kill it mid-payment" test can't show reconciliation finding a real charge. To be decided then: an append-only file on a small volume, or its own tiny database.

## Consequences

- **Rust grows past the ~800-line guide** (API ~800 + mock ~200). Accepted 2026-12-06: the mock is test infrastructure, not the product, and building it is quicker to explain than configuring a generic mock server around requirements 1–2.
- A second image goes through the same pipeline: scanning, SBOM, signing (Phase 3).
- Repo layout: `mock-acquirer/` next to `app/`, its own crate, Dockerfile and manifests.

## Interview lines

- "I built a mock acquirer with runtime fault injection, including the nasty case: it records the charge and then never answers. That's what makes the API's `pending` status and reconciliation necessary, and testable."
- "It runs in its own namespace, so it's treated like a third party: separate egress rule, separate outage drills, its own exit-plan entry. That's DORA's third-party risk in practice."
- "Our payment ID is the acquirer's idempotency key, so retries after a timeout can't create a second authorization."
- "I considered WireMock, but idempotency and reconciliation lookups don't fit a stub server, and a JVM is a lot of memory and scan surface for a mock."
