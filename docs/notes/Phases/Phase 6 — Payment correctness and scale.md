---
phase: 6
status: not-started
started:
finished:
---

# Phase 6 — Payment correctness and scale

**Goal:** Acquirer timeouts + circuit breaker, `pending` status, reconciliation job (no outbox: see [[API architecture#Transactional outbox at scale]]); HPA + k6 ramp, PodDisruptionBudget. (No OpenTelemetry/Tempo: request IDs in logs cover tracing. No local pooler: the HPA cap keeps connections in budget, and RDS Proxy is in the AWS design.)

**Done when:** killing the mock acquirer mid-payment leaves no lost or double-charged payment after reconciliation.

## Tasks

- [x] Decide [[Mock acquirer design]] (decided early, 2026-12-06, because Phase 2 needs it; still to decide here: how its records survive a restart)
- [ ] Timeouts, retries, circuit breaker
- [ ] `pending` row written before the acquirer call; conditional updates (`WHERE status = 'pending'`)
- [ ] Reconciliation CronJob against acquirer records (`concurrencyPolicy: Forbid`, 5 min threshold)
- [ ] HPA + k6 ramp (relative results only); `maxReplicas` sized to the DB connection budget (see [[API architecture]] §7)
- [ ] PodDisruptionBudget (`minAvailable: 1`)
- [ ] Pass `x-request-id` to the mock acquirer and log it there, so one Loki query follows a payment end to end

## Surprises / notes

