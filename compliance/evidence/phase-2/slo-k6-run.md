# Evidence: the payments SLO reacts to an acquirer outage and recovers

**Control:** service level monitoring with burn-rate alerting. Mapped to DORA Art. 10 (detection of anomalous activities) and PCI-DSS Req 10 (logging and monitoring). Design and assumptions: `docs/notes/Design/Payments SLO.md`.

**Date:** 2026-12-07 · **Environment:** local k3d cluster on a laptop · **Test:** `make load-slo` (`load/slo-burn.js`, k6 v2.4.0)

Laptop load numbers are relative, never capacity claims. The point of this test is that the SLI moves when it should and comes back.

## Setup

- **SLO:** 99.5 % of `POST /v1/payments` get a final answer (`201`) over 30 days; `202 pending` and `5xx` are bad, `4xx` isn't counted.
- **Traffic:** a constant 5 payments/s for 35 minutes (10,502 payments), about 10 % deliberately declined amounts.
- **Fault:** mock acquirer `error_rate` 0.7 from minute 5 to minute 25, switched by k6 through the acquirer's admin port. The API makes up to 3 attempts, so about 0.7³ ≈ 34 % of payments should end `pending`.
- **Prometheus was emptied just before the run** (to remove NaN samples from a fixed bug), so its history starts ~5 minutes before the fault. That matters for two results below.

## Timeline (UTC)

| Time | Event | Source |
|---|---|---|
| 16:27:35 | k6 starts, faults reset (baseline phase) | mock acquirer log `faults changed` |
| 16:32:35 | fault on: `error_rate` 0.7 | mock acquirer log |
| 16:33:45 | `PaymentsSLOBudgetBurn` **ticket** firing | Prometheus `ALERTS` |
| 16:34:15 | `PaymentsSLOBudgetBurn` **page** firing; burn rate ≥ 14.4 | Prometheus `ALERTS`, `slo:current_burn_rate:ratio` |
| 16:41:45 | peak burn rate **72.9×** (5-minute window) | `slo:current_burn_rate:ratio` |
| 16:52:35 | fault off: `error_rate` 0 (recovery phase) | mock acquirer log |
| 16:56:30 | burn rate back under 14.4 | `slo:current_burn_rate:ratio` |
| 17:02:35 | k6 ends, faults reset by teardown | mock acquirer log |
| ~17:23 (expected) | page alert clears: the outage leaves the 30-minute window of the 6 h / 30 min pair | rule definition |
| ~18:53 (expected) | ticket alert clears: the outage leaves the 2-hour window of the 1 d / 2 h pair | rule definition |

The dashboard screenshot (`payments-slo-dashboard-k6-run.png`) shows the same run; its time axis is in the browser's local time zone, not UTC.

## Results

**k6 thresholds (all passed):**

| Threshold | Expected | Measured |
|---|---|---|
| `sli_final_answer{scenario:baseline}` | ≥ 99.5 % | **100.00 %** (1,501 / 1,501) |
| `sli_final_answer{scenario:fault}` | < 90 % (SLO visibly broken) | **65.73 %** (3,944 / 6,000) |
| `sli_final_answer{scenario:recovery}` | ≥ 99.5 % | **100.00 %** (3,001 / 3,001) |
| `checks{check:no full card number}` | 100 % | **100.00 %** (10,502 responses) |

Other k6 totals: 21,004 checks, 0 failed; `http_req_failed` 0.00 % (every request got an HTTP answer; the bad ones were `202 pending`, by design). Latency p95 311 ms (includes retry backoff during the fault).

**Bad ratio during the fault:** 34.3 % measured by k6, matching the expected 0.7³ = 34.3 %. Prometheus's 5-minute ratio peaked at about 36 %.

**Error budget:** the run used **3.2 % of a 30-day budget** (dashboard panel *Budget used in last 24 h (30-day scale)*; the panel was added after this screenshot was taken). *Budget remaining (data so far)* reads far below zero (−3,711 % in the screenshot), because it's computed over the ~40 minutes of history Prometheus had. It's correct for that history and meaningless for a month (SLO note, limitation 4).

**Database:** payments created during the run: 7,591 authorized, 855 declined, **2,056 pending**. The pending ones stay pending; settling them is the reconciliation job (Phase 6). The acquirer recorded none of them (injected errors record nothing), so reconciliation should mark them failed.

## Deviations from the expected behaviour, and why

1. **The page alert fired 1 min 40 s after the fault, not ~13 min.** The 1-hour window held only ~5 minutes of healthy traffic (Prometheus had just been emptied), so the 1-hour bad ratio crossed 7.2 % almost at once. With a full hour of healthy history, the same fault takes ~13 minutes. Both are correct behaviour of the same rule.
2. **The alerts were still firing when the run ended**, 10 minutes after the fault stopped. The page alert has two window pairs: 1 h / 5 min stopped firing within ~5 minutes, but 6 h / 30 min keeps firing until the outage leaves the 30-minute window. The ticket alert (1 d / 2 h) keeps firing for ~2 hours. This is intended: slow-burn alerts are meant to stay up until the budget impact has passed. The earlier prediction ("clears within ~5 minutes") only considered the fast pair, and has been corrected in the SLO note.

## How to reproduce

```bash
make acquirer-forward    # terminal 1
make grafana             # terminal 2: Dashboards → Payments SLO
make load-slo            # terminal 3: ~35 min
```
