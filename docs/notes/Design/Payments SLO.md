---
tags: [design, slo, observability]
status: built
phase: 2
decided: 2026-12-07
related: "[[API architecture]], [[API health and shutdown]], [[Phase 2 — Terraform and observability]]"
---

# Payments SLO

The service level objective for `payments-api`: what we promise, how it's measured, how the alerts work, and what the numbers do **not** tell you. Mapped to DORA Art. 10 (detection of anomalies) and PCI-DSS Req 10 (logging and monitoring).

## Summary

| | |
|---|---|
| **SLI** (what we measure) | Share of `POST /v1/payments` that got a **final answer** (`201`), out of all requests except client errors (`4xx`) |
| **SLO** (the target) | **99.5 %** over a rolling **30 days** |
| **Error budget** | 0.5 % of requests may be bad: 50 in every 10,000 |
| **Alerts** | `PaymentsSLOBudgetBurn`: multi-window burn-rate alerts, severity `page` and `ticket` |
| **Tool** | [Sloth](https://github.com/slok/sloth) v0.16.0 generates the Prometheus rules from a short spec |
| **Dashboard** | Grafana → *Payments SLO* (uid `payments-slo`) |

| File | What |
|---|---|
| `platform/local/slo/payments-api.yaml` | The SLO spec. **The only file you edit.** |
| `platform/local/manifests/payments-api/slo-rules.yaml` | Generated `PrometheusRule` (`make slo`). Never edit by hand. |
| `platform/local/manifests/payments-api/dashboard-slo.json` | Grafana dashboard, loaded as ConfigMap `payments-slo-dashboard` by `make deploy` |

## The concepts, in plain terms

- **SLI (Service Level Indicator):** a measurement, always "good events ÷ valid events". Ours is "payment requests that got a final answer ÷ payment requests".
- **SLO (Service Level Objective):** the target for the SLI over a time window. "99.5 % over 30 days".
- **SLA:** a *contract* with penalties. We don't have one. An SLO is the internal target, normally stricter than any SLA.
- **Error budget:** `1 − SLO` = 0.5 %. It's the amount of failure we've agreed is acceptable. While budget is left, the team can ship changes and run experiments. When it's used up, reliability work comes first.
- **Burn rate:** how fast the budget is being spent, compared with "evenly over the window".

  ```
  burn rate = (bad ratio right now) ÷ (error budget)
  ```

  - Burn rate **1**: at this pace the budget lasts exactly 30 days.
  - Burn rate **14.4**: the budget is gone in 30 ÷ 14.4 ≈ **2 days**.
  - Example: 34 % of requests bad ÷ 0.5 % budget = burn rate **68**. The month's budget is gone in about 10 hours.

**Why an SLO and not "alert on any error":** some failure is normal (networks, third parties). Alerting on every error trains people to ignore alerts. An SLO turns "how bad is it?" into a number with an agreed threshold, and alerts only when the **budget** is at risk.

## The SLI in detail

### What counts

Measured on `POST /v1/payments`, from the API's own `http_requests_total` counter (labels `route`, `method`, `status`):

| Response | Meaning | In the SLI |
|---|---|---|
| `201` | Final outcome known: `authorized`, `declined` or `failed` | **good** |
| `202` | `pending`: the acquirer didn't answer after 3 attempts (timeouts, errors, ambiguous result) | **bad** |
| `5xx` | Our failure: database error (500), request timeout (503) | **bad** |
| `4xx` | Client's fault: missing idempotency key, invalid JSON, bad card number | **not counted** |
| a replay of a stored payment | Same rules by status: a replayed `201` is good, a replayed `202` is bad | counted |

In PromQL (what Sloth generates):

```
bad   = sum(rate(http_requests_total{route="/v1/payments", method="POST", status=~"202|5.."}[window])) or vector(0)
valid = sum(rate(http_requests_total{route="/v1/payments", method="POST", status!~"4.."}[window])) > 0
error ratio = bad / valid          SLI = 1 − error ratio
```

### Why these choices

- **`202 pending` counts as bad** (decided 2026-12-07, option B). From the customer's side, "pending" is not an answer: the checkout can't complete. Option A, "anything except 5xx is good", was rejected. Our API deliberately turns acquirer failures into `202` (an unknown outcome must not be reported as failed), so under A an acquirer outage would leave the SLO at 100 % while customers can't pay.
- **`declined` counts as good.** A decline is a correct, final answer ("insufficient funds"). The system worked; the card didn't.
- **`failed` counts as good.** It means the acquirer rejected our request (a 4xx from it), so the outcome is final. It should be rare. If it isn't, that's a bug for the *Payments by outcome* panel, not an availability problem.
- **`4xx` excluded.** A client sending invalid JSON isn't our unreliability. Counting it would let one broken client burn our budget.
- **Probes and `/metrics` never appear.** They're routed outside the metrics middleware (`routes::probes()` in the API; `/metrics` is on its own port since Phase 4), so roughly 30 always-successful probe requests a minute don't inflate the SLI. A test (`probes_are_not_counted`) guards this.
- **Timeouts are counted.** The metrics middleware sits *outside* the timeout layer, so a request cut off at 10 s is recorded as `503`. (See `router()` in `app/src/lib.rs`.)
- **`GET /v1/payments/{id}` isn't in the SLO.** Reads are cheap and don't involve the acquirer; the promise that matters is "you can pay". A read SLO could be added later as a second `slos:` entry.

## Assumptions and known limitations

Be ready to state these. An SLO is only as honest as its known gaps.

1. **Measured at the API, not at the edge.** Requests that never reach a pod aren't counted. Example: both API pods are unready because the database is down, so Traefik answers `503` itself. During a **total outage the SLI shows "no data", not 0 %.** That outage is caught instead by Kubernetes alerts from kube-prometheus-stack (`KubePodNotReady`, `KubeDeploymentReplicasMismatch`, both after 15 min). The fix is to also measure at Traefik (its own metrics): Backlog.
2. **Requests, not payments.** A client that retries a pending payment 5 times counts 5 bad requests. The SLI says how often clients *got* an answer, not how many payments ended pending. That's on the *Payments by outcome* panel (`payments_total`).
3. **Latency isn't part of the SLI.** A `201` after 6 s (acquirer retries) counts as good. The latency panel shows p50/p95/p99. A latency SLO ("99 % under 2 s") is a possible second SLO: Backlog.
4. **The 30-day numbers cover at most 3 days here.** Prometheus keeps 3 days (laptop disk), so `slo:sli_error:ratio_rate30d`, *SLI 30 d* and *Budget remaining* really mean "since the data starts, up to 3 days". The burn-rate **alerts** use windows of 3 days or less, so they work fully. In production, long-term storage (Thanos, Mimir or managed Prometheus) keeps the full window. Right after a Prometheus reset, "30 days" means minutes: during the first k6 run after the NaN cleanup, a 2-minute fault on 10 minutes of history showed *Budget remaining* −270 %. That's mathematically right for that history and meaningless for a month, which is why the dashboard also shows *Budget used in last 24 h (30-day scale)*.
5. **The 30-day ratio is a time average, not a request average.** Sloth computes it as the mean of the 5-minute ratios (`sum_over_time / count_over_time`). A bad 5 minutes at 3 a.m. with 10 requests weighs as much as a good 5 minutes at noon with 10,000. This is standard Sloth behaviour, and fine for a lab. For exact request-weighted numbers you'd sum `increase()` over 30 d instead.
6. **No traffic means no data.** With zero requests the ratio is empty, and the panels show "No data" rather than 100 %. That's deliberate: without requests there's nothing to measure. The `> 0` on the valid query makes sure an idle window produces *no sample*, not `0 ÷ 0 = NaN`. One NaN sample in the history makes the 30-day average (`sum_over_time`) NaN for the whole window, so *SLI 30 d* and *Budget remaining* break for days. (Bug found and fixed 2026-12-07, a few hours after limitation 7's fix introduced it; the poisoned history had to be deleted, see Operating it.)
7. **Counters only exist after their first increment.** Before the first `202` or `5xx` there is no "bad" series at all. `sum()` of nothing is *empty*, not 0, and every SLO number was empty on a healthy day. That's why the bad query ends in `or vector(0)` (bug found and fixed 2026-12-07).
8. **Pod restarts reset counters.** `rate()` handles resets, but a request counted just before a pod dies can be lost. That's negligible at this scale.
9. **Rolling window, not calendar month.** "Last 30 days" moves continuously. Budget spent 31 days ago comes back.
10. **Lab traffic only.** The curl loops and k6 runs aren't real customers. The point is that the SLO **moves when it should**, not the absolute value. Laptop numbers are never capacity claims.
11. **Alerts go nowhere yet.** Alertmanager has no receivers (e-mail, chat). Alerts are visible in Prometheus, Alertmanager and the dashboard. Receivers and runbooks come in Phase 5.

## How it works

```
platform/local/slo/payments-api.yaml           you edit this (≈25 lines)
            │  make slo  →  docker run ghcr.io/slok/sloth:v0.16.0 generate
            ▼
manifests/payments-api/slo-rules.yaml          PrometheusRule (generated, committed)
            │  make deploy (kubectl apply)
            ▼
Prometheus Operator ──► loads the rules into Prometheus
            │  every 30 s Prometheus evaluates:
            ▼
  1. SLI recordings     slo:sli_error:ratio_rate{5m,30m,1h,2h,6h,1d,3d,30d}
  2. meta recordings    objective, budget, burn rates, budget remaining
  3. alerts             PaymentsSLOBudgetBurn (page, ticket)
            │
            ├──► Grafana "Payments SLO" dashboard reads the recordings
            └──► Alertmanager receives firing alerts
```

### 1. SLI recording rules

A **recording rule** is a query that Prometheus runs on a schedule (here every 30 s), saving the result as a new metric. Dashboards and alerts then read one cheap, precomputed series, instead of each one re-running `rate()` over days of raw data.

Sloth writes one per window, all with the same name and a `sloth_window` label:

| Metric | Window | Used by |
|---|---|---|
| `slo:sli_error:ratio_rate5m` | 5 min | page alert (short), *Burn rate now*, 30-day average |
| `slo:sli_error:ratio_rate30m` | 30 min | page alert (short, slow variant) |
| `slo:sli_error:ratio_rate1h` | 1 h | page alert (long) |
| `slo:sli_error:ratio_rate2h` | 2 h | ticket alert (short) |
| `slo:sli_error:ratio_rate6h` | 6 h | page alert (long, slow variant), ticket alert (short, slow variant) |
| `slo:sli_error:ratio_rate1d` | 1 day | ticket alert (long) |
| `slo:sli_error:ratio_rate3d` | 3 days | ticket alert (long, slow variant) |
| `slo:sli_error:ratio_rate30d` | 30 days | *SLI 30 d*, budget remaining (average of the 5 m values) |

All are **error** ratios (0 = perfect). The SLI is `1 − error ratio`.

### 2. Meta recording rules

| Metric | Value | Meaning |
|---|---|---|
| `slo:objective:ratio` | 0.995 | the target |
| `slo:error_budget:ratio` | 0.005 | `1 − objective` |
| `slo:time_period:days` | 30 | the window |
| `slo:current_burn_rate:ratio` | `ratio_rate5m ÷ budget` | burn rate right now |
| `slo:period_burn_rate:ratio` | `ratio_rate30d ÷ budget` | share of the budget used in the window (1 = all of it) |
| `slo:period_error_budget_remaining:ratio` | `1 − period_burn_rate` | budget left: 1 = untouched, 0 = used up, negative = SLO missed |
| `sloth_slo_info` | 1 | labels describing the SLO (version, objective) |

### 3. Alerts: multi-window, multi-burn-rate

This is the method from Google's *SRE Workbook*, chapter "Alerting on SLOs". Each alert condition needs **two windows above the same threshold**:

- the **long window** proves the problem is big enough to matter: not one bad minute;
- the **short window** proves it's *still* happening, so the alert clears within minutes of a fix instead of hours.

| Severity | Long window | Short window | Burn rate ≥ | Error ratio ≥ | Budget used by the time it fires | Budget gone in |
|---|---|---|---|---|---|---|
| **page** | 1 h | 5 min | 14.4 | 7.2 % | 2 % | ~2 days |
| **page** | 6 h | 30 min | 6 | 3 % | 5 % | 5 days |
| **ticket** | 1 day | 2 h | 3 | 1.5 % | 10 % | 10 days |
| **ticket** | 3 days | 6 h | 1 | 0.5 % | 10 % | 30 days |

"Budget used by the time it fires" = burn rate × long window ÷ 30 days. For example, 14.4 × 1 h ÷ 720 h = 2 %.

- **page:** someone acts now. Fast burns (an outage) trip the 1 h pair quickly; the 6 h pair catches a serious but slower problem.
- **ticket:** a slow leak, fixed during working hours, before it eats the month.

Both severities use the same alert name, `PaymentsSLOBudgetBurn`, with labels `severity` / `sloth_severity` = `page` or `ticket`, so Alertmanager can route them differently later.

**Worked example** (mock acquirer `error_rate` 0.7, steady traffic, at least an hour of good history before):
- **Bad ratio:** a request ends pending only if all 3 attempts fail: 0.7³ ≈ **34 %**. Burn rate ≈ **69**.
- **After 1–2 min:** the 5 m ratio is above 7.2 %.
- **After ~13 min:** the 1 h ratio reaches 7.2 % (34 % × 13/60 ≈ 7.4 %), and the **page alert fires**.
- **The 6 h / 30 min pair** needs 3 % over 6 h, which takes about 32 min at 34 %. So it fires later; the 1 h pair wins for a fast burn.
- **After the reset** (`error_rate` 0): the 5 m ratio drops below 7.2 % within ~5 min, so the **1 h / 5 m pair** stops firing, even though the 1 h ratio is still high. That's the short window doing its job.
- **But the page alert as a whole stays up for ~30 min more.** It's an OR of two pairs. By the end of the outage, the slower **6 h / 30 min pair** has also been triggered, and it fires until the outage leaves the 30-minute window. Likewise the **ticket** alert (1 d / 2 h) stays up for about 2 hours. That's intended: a slow-burn alert should stay up until the budget impact has passed. (Corrected 2026-12-07 after the first full k6 run; the first version of this note said the page alert clears after ~5 min.)
- **On a short history it fires much sooner.** In the first full k6 run Prometheus had just been emptied, so the 1 h window held only ~5 min of good traffic, and the page alert fired **1 min 40 s** after the fault. Same rule, different history. Evidence: `compliance/evidence/phase-2/slo-k6-run.md`.

## The dashboard

Grafana → **Dashboards → Payments SLO**. Hover the ⓘ on each panel for its description.

| Row | Panel | Read it as |
|---|---|---|
| 1 | **SLI (30 d window, data so far)** | Red below 99.5 %. Covers only the history Prometheus holds (≤ 3 days; minutes after a reset), limitation 4. |
| 1 | **Budget remaining (data so far)** | 100 % = untouched; orange at 0–25 %; red when used up (negative). On a short history one outage sends it far below zero, e.g. −270 % with 10 minutes of data. |
| 1 | **Budget used in last 24 h (30-day scale)** | The honest size of an incident: the share of a *full 30-day* budget the last 24 h used, assuming the rest of the month is perfect. A 20-minute outage at 34 % bad ≈ 3 %. Orange from 2 % (page level), red from 10 %. |
| 1 | **Burn rate now (5 m)** | Green < 1, orange ≥ 1 (spending faster than sustainable), red ≥ 14.4 (page-level). |
| 1 | **SLO alerts firing** | Count of firing `PaymentsSLOBudgetBurn` alerts. |
| 2 | **Bad-request ratio vs page threshold** | 5 m and 1 h error ratios with the 7.2 % line dashed. The page alert needs both lines above it. |
| 2 | **Payment requests by HTTP status** | Stacked: `201` good, `202`/`5xx` bad, `4xx` not counted. The "what". |
| 3 | **Payments by outcome** | `payments_total` by status: what new payments ended as (limitation 2). |
| 3 | **Acquirer calls by outcome** | Every attempt from the API, retries included: timeouts, errors, approved… |
| 3 | **Latency POST /v1/payments** | p50/p95/p99. Up to ~6.3 s when the acquirer doesn't answer (limitation 3). |
| 4 | **Faults injected (mock acquirer)** | The cause, from the acquirer's side: injected errors and ambiguous outcomes. |
| 4 | **API warnings and errors** | Loki logs (`WARN`/`ERROR`). Each line has a `request_id` to follow across services. |

**How to read an incident top-down:**
1. **Row 1:** is the budget at risk?
2. **Row 2:** what are clients getting?
3. **Row 3:** why? Is it the acquirer, the database or latency?
4. **Row 4:** cause and logs.

## Operating it

**Change the SLO** (objective, queries, alert labels):
1. Edit `platform/local/slo/payments-api.yaml`.
2. `make slo`: regenerates `slo-rules.yaml` (needs Docker).
3. `git diff`: the review shows exactly which rules and thresholds change.
4. `make deploy`, or just `kubectl apply -f platform/local/manifests/payments-api/slo-rules.yaml`.

**Check the generated file is current:** `make slo-check` (regenerates and diffs, and fails if they differ). Phase 3's CI runs it, so nobody can hand-edit the rules or forget to regenerate.

**Verify in Prometheus** (`make prometheus` → http://localhost:9090):
- **Status → Rule health:** three groups `sloth-slo-sli-recordings-…`, `…-meta-recordings-…`, `…-alerts-…`, all OK.
- **Alerts:** `PaymentsSLOBudgetBurn` (2 rules), normally Inactive.
- **A query to try:** `slo:current_burn_rate:ratio`.

**If *SLI 30 d* / *Budget remaining* show NaN:** a NaN sample got into the 5 m history (see limitation 6). Recording rules can't rewrite the past, so the history must go: delete Prometheus's data volume (all lab metrics start fresh), or enable the admin API and `delete_series` for `slo:sli_error:ratio_rate5m`. Check with `count_over_time((slo:sli_error:ratio_rate5m != slo:sli_error:ratio_rate5m)[3d:30s])` (NaN is the only value not equal to itself).

**Invalid rules are rejected at apply time:** the Prometheus Operator's admission webhook checks the PromQL (`kubectl apply --dry-run=server -f …` to test).

## Testing that the SLO moves

**Manually:**
1. Open the acquirer's admin port with `make acquirer-forward`.
2. Run:
   ```bash
   curl -s -X POST localhost:8181/admin/faults -H 'Content-Type: application/json' -d '{"error_rate":0.7}'
   ```
3. Keep traffic flowing and watch the dashboard. Reset with `{"error_rate":0}`.

Rule of thumb: with acquirer error rate *p*, about *p*³ of requests end pending (3 attempts).

| `error_rate` | Bad ratio ≈ | Burn rate ≈ | Page alert (1 h / 5 m)? |
|---|---|---|---|
| 0.2 | 0.8 % | 1.6 | no; the 3 d / 6 h ticket after ~2 days |
| 0.4 | 6.4 % | 13 | not quite (needs 7.2 %); the 6 h / 30 min page fires after ~3 h |
| 0.5 | 12.5 % | 25 | yes, after ~35 min |
| 0.7 | 34 % | 69 | yes, after ~13 min |

**k6 (Phase 2, last step):** a scripted run that does the same reproducibly and is kept as evidence.

## Interview questions to expect

- **"Why does `pending` count as bad when your server didn't fail?"** The customer didn't get an answer. The SLI measures the user's experience, not our process's health. Under the alternative, an acquirer outage leaves the SLO at 100 %.
- **"Why not alert when the error rate is above X %?"** A fixed threshold either pages on harmless blips or misses slow leaks. Burn rate ties the alert to budget impact, and the two windows give both fast detection and fast reset.
- **"Where does 14.4 come from?"** It's the burn rate that spends 2 % of a 30-day budget in 1 hour: 0.02 × 720 h ÷ 1 h = 14.4.
- **"What does your SLI miss?"** Edge failures when no pod is ready, latency, and per-payment vs per-request (limitations 1–3).
- **"Why Sloth?"** SLO as code: a short spec, generated rules committed to Git and reviewed as a diff, nothing extra running in the cluster. Pyrra would add an operator and a UI.
- **"Why is the window 30 days if you keep 3?"** 30 days is the standard and matches how budgets are discussed. The lab's retention limits the long-window panels, not the alerts. Production uses long-term storage.

## Possible next steps (→ [[Backlog]] if wanted)

- Measure at the edge too (Traefik metrics) so a total outage shows as 0 %, not "no data".
- Latency SLO (e.g. 99 % of `POST /v1/payments` under 2 s).
- Alertmanager receivers and runbooks linked from the alert annotation (Phase 5).
- Request-weighted 30-day ratio, if exact numbers matter.
