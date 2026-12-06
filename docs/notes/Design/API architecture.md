---
tags: [design, api, architecture]
status: draft
related: "[[API health and shutdown]]"
---

# API architecture (low level)

What `payments-api` talks to, on which port, with which credentials, and what happens inside one request. The diagrams show the **target state after Phase 6**. The phase column in each table shows when each piece arrives.

Related: [[API health and shutdown]], [[Kubernetes probes]], [[Mock acquirer design]], [[OpenBao vs Vault]], [[Terraform vs OpenTofu]], [[SeaweedFS over MinIO]]

---

## 1. Runtime view: request path and data dependencies

```mermaid
flowchart LR
  client["Client<br/>curl · k6"]

  subgraph ks["ns: kube-system"]
    traefik["Traefik ingress<br/>:443 TLS"]
    dns["CoreDNS :53"]
    kapi["kube-apiserver"]
  end

  subgraph pay["ns: payments"]
    svc["Service payments-api<br/>ClusterIP :8080"]
    api["payments-api<br/>Deployment, 2+ pods<br/>axum :8080<br/>SA payments-api"]
    db[("CNPG Cluster payments-db<br/>1 instance, 2 for failover test<br/>Service payments-db-rw :5432")]
    recon["CronJob reconcile<br/>Phase 6"]
  end

  subgraph vlt["ns: vault"]
    vault["Vault CE :8200<br/>Raft storage<br/>transit key card-pan<br/>kubernetes auth"]
  end

  subgraph acq["ns: acquirer"]
    mock["mock-acquirer :8080<br/>latency + error knobs<br/>authorization records"]
  end

  client -->|HTTPS 443| traefik
  traefik -->|HTTP 8080<br/>/v1/* and /healthz/*| svc
  svc --> api
  api -->|SQL over TLS 5432| db
  api -->|HTTPS 8200<br/>encrypt + hmac only| vault
  api -->|HTTP 8080<br/>authorize, refund| mock
  api -->|DNS 53| dns
  vault -->|TokenReview 6443| kapi
  recon -.->|pending payments| db
  recon -.->|look up authorizations| mock
```

**Notes**
- **`/metrics` is not routed through the Ingress.** Only Prometheus inside the cluster can scrape it. The Ingress exposes `/v1/*` and `/healthz/*` only.
- **The mock acquirer has its own namespace** so it behaves like an external third party: separate NetworkPolicy, separate outage drills. It's the DORA third-party-risk story.
- **Vault never sees the database, and the DB never sees plaintext.** The API is the only component that touches a card number, and only in memory.

---

## 2. Platform view: what operates around the API

```mermaid
flowchart LR
  subgraph pay["ns: payments"]
    api["payments-api pods"]
    db[("payments-db<br/>CNPG")]
  end

  subgraph obs["ns: observability"]
    prom["Prometheus<br/>ServiceMonitor scrape"]
    am["Alertmanager<br/>SLO burn-rate rules"]
    alloy["Grafana Alloy<br/>DaemonSet"]
    loki["Loki"]
    graf["Grafana"]
  end

  subgraph s3ns["ns: backup"]
    s3[("SeaweedFS S3 :8333<br/>bucket cnpg-backups<br/>bucket velero, Object Lock")]
    velero["Velero<br/>scheduled backups"]
  end

  subgraph ctl["control plane add-ons"]
    certm["cert-manager<br/>internal CA"]
    kyv["Kyverno<br/>admission policies"]
    cnpgop["CNPG operator<br/>ns cnpg-system"]
  end

  prom -->|scrape 8080 /metrics| api
  prom -->|scrape 9187 exporter| db
  prom --> am
  alloy -->|tail node log files<br/>JSON stdout| api
  alloy --> loki
  graf --> prom
  graf --> loki
  db -->|WAL archive + base backups<br/>S3 8333| s3
  velero -->|k8s objects + volumes<br/>S3 8333| s3
  cnpgop -->|status 8000, manages| db
  certm -.->|issues TLS certs| api
  kyv -.->|validates every pod| api
```

**Notes**
- **Logs:** Alloy reads the container log files on the node. There's no network path from the API to Loki; the API just writes JSON to stdout. (Promtail reached end of life in 2026; Alloy replaces it.)
- **Two backup paths, for different jobs:**
  - CNPG → S3 gives database point-in-time recovery (PITR).
  - Velero → S3 restores the Kubernetes objects (Deployments, Secrets, CRs).
  - The DR drill uses both.
- **Who gets certs:** cert-manager issues the Traefik ingress cert (Phase 4) and the Vault server cert. CNPG makes its own CA for Postgres TLS.
- **No distributed tracing (decided 2026-12-05).** Every log line carries `request_id`, and the API passes it to the acquirer as `x-request-id`. Searching Loki for one id shows a payment's whole path. At scale: OpenTelemetry SDK → collector → Tempo/X-Ray, for per-hop timings across dozens of services.

---

## 3. Inside the API process

```mermaid
flowchart TB
  listener["TCP listener :8080<br/>axum::serve + graceful shutdown"]

  subgraph layers["tower middleware, outer to inner"]
    rid["SetRequestId / PropagateRequestId<br/>x-request-id"]
    trace["TraceLayer<br/>JSON log per request, span per request"]
    tmo["TimeoutLayer 10 s"]
    met["metrics middleware<br/>http_requests_total, duration histogram"]
  end

  subgraph routes["Router"]
    rp["POST /v1/payments<br/>GET /v1/payments/:id"]
    rr["POST /v1/payments/:id/refunds"]
    rh["GET /healthz/live<br/>GET /healthz/ready"]
    rm["GET /metrics"]
  end

  subgraph state["AppState, shared via Arc"]
    repo["Repo<br/>sqlx PgPool, max 10 conns"]
    card["CardVault<br/>reqwest client + Vault token"]
    acqc["AcquirerClient<br/>reqwest, timeout 2 s<br/>2 retries, circuit breaker Phase 6"]
    promh["PrometheusHandle"]
    flag["shutting_down: AtomicBool"]
  end

  subgraph bg["background tasks"]
    renew["Vault token renewer<br/>re-login before TTL expires"]
  end

  listener --> rid --> trace --> tmo --> met --> routes
  rp --> repo
  rp --> card
  rp --> acqc
  rr --> repo
  rr --> acqc
  rh --> repo
  rh --> card
  rh --> flag
  rm --> promh
  renew --> card
```

### Module layout (keeps Rust ~500–800 lines)

```
app/
├── Cargo.toml
├── migrations/            sqlx migrations (0001_payments.sql, 0002_refunds.sql, ...)
└── src/
    ├── main.rs            config, telemetry, state, router, serve + shutdown
    ├── config.rs          env vars → typed Config (fails fast on missing values)
    ├── error.rs           AppError → HTTP status + JSON body
    ├── domain.rs          Money (i64 minor units), Currency, PaymentStatus, CardNumber
    ├── routes/
    │   ├── payments.rs    create, get
    │   ├── refunds.rs
    │   └── health.rs      live, ready
    ├── repo.rs            all SQL lives here
    ├── vault.rs           login, encrypt, hmac, token renewal
    └── acquirer.rs        authorize, refund, lookup; retries; breaker
```

**`CardNumber` is a newtype whose `Debug` and `Display` print `****1111`.** A card number can then never reach the logs by accident, even through `?` or `tracing::debug!(?req)`. The "no PAN in logs" test checks this.

---

## 4. Sequence: `POST /v1/payments`

```mermaid
sequenceDiagram
  autonumber
  participant C as Client
  participant T as Traefik
  participant A as payments-api
  participant DB as Postgres
  participant V as Vault
  participant Q as Mock acquirer

  C->>T: POST /v1/payments<br/>Idempotency-Key, JSON body
  T->>A: forward over HTTP 8080
  A->>A: validate: amount_minor > 0, ISO 4217 currency,<br/>PAN digits + Luhn, hash the request body
  A->>DB: SELECT by idempotency_key
  alt key seen, same request hash
    DB-->>A: stored payment
    A-->>C: original status + body, no side effects
  else key seen, different request hash
    A-->>C: 422 key reused with a different body
  else new key
    A->>V: transit/encrypt/card-pan
    V-->>A: vault:v1:ciphertext
    A->>V: transit/hmac/card-pan
    V-->>A: hmac
    A->>DB: INSERT status=pending<br/>unique idempotency_key
    Note over A,DB: Concurrent duplicate loses the unique race:<br/>re-read and return the stored result
    A->>Q: POST /authorize, acquirer idempotency key = payment id<br/>timeout 2 s, retries reuse the same key
    alt approved or declined
      Q-->>A: result + acquirer_ref
      A->>DB: UPDATE status, acquirer_ref
      A-->>C: 201 id, status, card_last4
    else timeout or 5xx after retries
      Note over A,Q: Unknown outcome: the card may be charged
      A-->>C: 202 status=pending
      Note over A,DB: Phase 6 reconciliation settles it later.<br/>Before Phase 6 this is the known gap.
    end
  end
```

**Why the acquirer idempotency key matters:** a retry after a timeout must not create a second charge. Sending our payment id as the acquirer's idempotency key makes retries safe, and reconciliation uses the same key to look the payment up.

### Phase 6: reconciliation

The `pending` row is written **before** the acquirer call, so it already records the intent. If the API crashes or times out at any point, the row is left `pending`, and the reconciliation job settles it.

```mermaid
sequenceDiagram
  participant R as Reconcile CronJob
  participant DB as Postgres
  participant Q as Mock acquirer

  R->>DB: SELECT payments pending longer than 5 min
  loop each pending payment
    R->>Q: GET /authorizations/{payment id}
    alt acquirer has a record
      R->>DB: settle to authorized or declined, store acquirer_ref
    else acquirer has no record
      R->>DB: mark failed, never charged
    end
  end
```

- **Every crash point is covered:**
  - API dies before calling the acquirer → no acquirer record → `failed`, correctly.
  - API dies after the acquirer charged → record exists → `authorized`, so no lost payment.
  - Retries reuse the payment id as the acquirer's idempotency key, so there's never a double charge.
- **The 5-minute threshold** keeps reconciliation away from requests still in flight. It must exceed the API's request timeout (10 s) by a wide margin.
- Set **`concurrencyPolicy: Forbid`** on the CronJob so two runs never settle the same payment at once. Make each UPDATE conditional (`WHERE status = 'pending'`) so a late API response and reconciliation can't overwrite each other.

### Transactional outbox at scale

*Documented, not built.*

Not needed here: there's one downstream system (the acquirer), and the pending row + reconciliation already cover the crash gap. A real payment platform adds an outbox when:

1. **Several systems must hear about every payment** (ledger, fraud, merchant webhooks, notifications, analytics), usually through Kafka.
   - Without an outbox, "DB committed, publish failed" leaves the ledger missing a payment.
   - With one, the event row is written **in the same transaction** as the payment, and a relay publishes it (polling, or CDC with Debezium reading the Postgres WAL). Delivery is at least once, so consumers drop duplicates by event id.
2. **The acquirer is slow at high traffic.**
   - Synchronous calls fill every API pod with waiting requests, so the acquirer's outage becomes ours.
   - With an outbox, the API commits and returns `202` in milliseconds, and workers drain the queue at the rate the acquirer can handle.
3. **Retries and rate limits need one owner.** Workers enforce the acquirer's TPS limits and back off. They also resume after deploys.
4. **Reconciliation by per-payment lookup doesn't scale.** Real reconciliation matches the acquirer's daily settlement files. The outbox keeps the number of unknown outcomes small.

The outbox brings its own costs at scale:
- the table gets very busy, so it's partitioned and sent rows are cleaned up;
- several workers need `FOR UPDATE SKIP LOCKED` (or CDC);
- events for one payment must stay in order, so Kafka partitions are keyed by payment id.

**Interview line:** "My pending row is effectively the outbox, and reconciliation closes the crash gap. With multiple downstream consumers I'd add a transactional outbox with CDC into Kafka, so the database commit and the event can never disagree."

---

## 5. Data model

```mermaid
erDiagram
  PAYMENTS ||--o{ REFUNDS : has
  PAYMENTS {
    uuid id PK
    text idempotency_key UK
    bytea request_hash
    bigint amount_minor "integer minor units, never float"
    char3 currency "ISO 4217"
    text card_ciphertext "vault:v1:..."
    text card_hmac "indexed, duplicate-card lookups"
    char4 card_last4
    text status
    text acquirer_ref
    timestamptz created_at
    timestamptz updated_at
  }
  REFUNDS {
    uuid id PK
    uuid payment_id FK
    text idempotency_key UK
    bigint amount_minor
    text status
    text acquirer_ref
    timestamptz created_at
  }
```

- **Constraints:** `CHECK (amount_minor > 0)`, `CHECK (status IN (...))`, `CHECK (currency ~ '^[A-Z]{3}$')`.
- **Indexes:**
  - `payments (card_hmac)`
  - partial index `payments (created_at) WHERE status = 'pending'`, for the reconciliation query
  - `refunds (payment_id)`
- **Refund rule:** in one transaction, `SELECT ... FOR UPDATE` the payment, check that the sum of refunds plus the new amount ≤ `amount_minor`, then insert. The row lock stops two parallel partial refunds from over-refunding.

### Payment status

```mermaid
stateDiagram-v2
  [*] --> pending
  pending --> authorized: acquirer approved
  pending --> declined: acquirer declined
  pending --> failed: confirmed never charged
  authorized --> partially_refunded
  authorized --> refunded
  partially_refunded --> refunded
```

`pending` means "outcome unknown". It's never turned into `failed` on a timeout, only after the acquirer confirms there's no charge.

---

## 6. Connections and NetworkPolicy allow-list

With default-deny in `payments`, **every row below needs an explicit rule**. Anything not listed is blocked.

| From | To | Port | Protocol | Auth | Phase |
|---|---|---|---|---|---|
| Client | Traefik | 443 | HTTPS (Traefik default cert, then cert-manager) | none (demo) | 1 / 4 |
| Traefik (kube-system) | payments-api | 8080 | HTTP | none | 1 |
| payments-api | CoreDNS (kube-system) | 53 UDP+TCP | DNS | none | 1 |
| payments-api | mock-acquirer (acquirer) | 8080 | HTTP | none (could add API key) | 2 |
| payments-api | payments-db-rw | 5432 | Postgres, TLS | user/pass from CNPG secret `payments-db-app`, mounted as file | 2 |
| Prometheus (observability) | payments-api | 8080 `/metrics` | HTTP | none | 2 |
| Prometheus | payments-db | 9187 | HTTP | none | 2 |
| payments-api | Vault (vault) | 8200 | HTTPS | Kubernetes auth: projected SA token → short-lived Vault token | 4 |
| Vault | kube-apiserver | 6443 | HTTPS TokenReview | Vault's own SA | 4 |
| CNPG operator (cnpg-system) | payments-db pods | 8000 | HTTP status | operator certs | 2 |
| payments-db standby (failover test only) | payments-db primary | 5432 | streaming replication | CNPG-managed certs | 5 |
| payments-db | SeaweedFS (backup) | 8333 | S3 HTTP | S3 key from Secret | 5 |
| Velero | SeaweedFS | 8333 | S3 HTTP | S3 key from Secret | 5 |
| reconcile CronJob | payments-db-rw, mock-acquirer | 5432, 8080 | as API | own SA + DB role | 6 |

**Gotchas when default-deny goes on (Phase 4):**
- **Forgetting the DNS egress rule** breaks every outbound call, with confusing "name resolution" errors.
- **Forgetting the CNPG operator → port 8000 rule** makes the database cluster look unhealthy to the operator, and failover breaks.

---

## 7. Configuration (env vars)

| Variable | Example | Source |
|---|---|---|
| `LISTEN_ADDR` | `0.0.0.0:8080` | Deployment |
| `DATABASE_URL_FILE` | `/etc/db/uri` | CNPG Secret `payments-db-app`, mounted as volume |
| `DB_MAX_CONNECTIONS` | `10` | Deployment |
| `VAULT_ADDR` | `https://vault.vault.svc:8200` | Deployment |
| `VAULT_ROLE` | `payments-api` | Deployment |
| `VAULT_TRANSIT_KEY` | `card-pan` | Deployment |
| `ACQUIRER_URL` | `http://mock-acquirer.acquirer.svc:8080` | Deployment |
| `ACQUIRER_TIMEOUT_MS` / `ACQUIRER_RETRIES` | `2000` / `2` | Deployment |
| `REQUEST_TIMEOUT_MS` | `10000` (must exceed acquirer timeout × attempts) | Deployment |
| `SHUTDOWN_DRAIN_SECS` | `5` | Deployment |
| `RUST_LOG` | `info,payments_api=debug` | Deployment |

No secrets are in env vars: the DB credentials come from a mounted file, and the Vault token is fetched at runtime.

**Connection budget (no pooler locally, decided 2026-12-05):** every pod opens up to `DB_MAX_CONNECTIONS`, so the HPA's `maxReplicas` caps the total.
- Rule: `maxReplicas × DB_MAX_CONNECTIONS + reconcile job + headroom ≤ max_connections (100)`.
- With a pool of 10, `maxReplicas: 6` gives 60, leaving room for reconciliation, CNPG's own connections and `psql` sessions.
- Write this down next to the HPA so raising one prompts checking the other.

**At scale:** RDS Proxy in front of RDS/Aurora pools connections as ECS scales out and keeps clients connected through a Multi-AZ failover. See the `database` module in [[Phase 7 — AWS design]].

---

## 8. Metrics the API exposes

| Metric | Type | Labels | Used for |
|---|---|---|---|
| `http_requests_total` | counter | `route`, `method`, `status` | SLI: success ratio |
| `http_request_duration_seconds` | histogram | `route` | SLI: latency, p99 |
| `payments_total` | counter | `status` | business view |
| `acquirer_requests_total` | counter | `outcome` (ok, declined, timeout, error) | third-party health, alerts |
| `acquirer_request_duration_seconds` | histogram | `op` | acquirer latency |
| `vault_requests_total` | counter | `op`, `outcome` | Vault dependency health |
| `db_pool_connections` | gauge | `state` (idle, used) | pool saturation |
| `circuit_breaker_state` | gauge | `dependency` | Phase 6 |

**Label rule:** use the **route template** (`/v1/payments/:id`), never the raw path. Raw paths put every payment id into a label, which creates unbounded label combinations and can overload Prometheus.

---

## Proposed beyond the handoff (decide before building)

These details aren't in HANDOFF yet. Accept or change each one:

- [x] `refunds` table (the refunds endpoint needs somewhere to store refunds). **Accepted 2026-12-06.**
- [ ] `request_hash` on payments, so the API returns 422 when an idempotency key is reused with a different body. **Deferred 2026-12-06** → [[Backlog]], re-evaluate later.
- [x] Mock acquirer in its own `acquirer` namespace. **Accepted 2026-12-06** (over: same namespace, outside the cluster, in-app fault switch).
- [x] `/metrics` not routed through the Ingress. **Accepted 2026-12-06** (built in Phase 1). Separate metrics port → [[Backlog]], re-evaluate in Phase 4.
- [x] Grafana Alloy for log shipping (instead of Promtail). **Accepted 2026-12-06** (Promtail is end of life; Fluent Bit belongs in the AWS design: ECS FireLens → CloudWatch).
- [x] DB credentials from the CNPG Secret, mounted as a file. **Accepted 2026-12-06** (keeps them out of env vars, so out of logs and crash dumps; rotation = rolling restart). Refinements → [[Backlog]].
- [x] 202 + `pending` response when the acquirer outcome is unknown. **Accepted 2026-12-06** (an acquirer timeout means *unknown*, not *failed*; reconciliation settles it in Phase 6).
