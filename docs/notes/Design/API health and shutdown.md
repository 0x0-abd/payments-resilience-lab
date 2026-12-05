---
tags: [design, api, kubernetes]
status: planned
phase: 1
related: "[[Kubernetes probes]]"
---

# API health and shutdown

How `payments-api` tells Kubernetes it's healthy, and how it stops without dropping requests. Background: [[Kubernetes probes]].

## Endpoints

| Endpoint | Returns 200 when | Returns 503 when | Checks |
|---|---|---|---|
| `GET /healthz/live` | the handler runs at all | never (no answer = failure) | nothing outside the process: no DB, no locks, no awaits that can hang |
| `GET /healthz/ready` | DB and Vault reachable, not shutting down | a dependency fails, or shutdown has started | `SELECT 1` on the pool; Vault `sys/health` |

- Each readiness check has its own timeout (~500 ms), **shorter than the probe's `timeoutSeconds` (2 s)**, so the API answers with a clear 503 instead of the probe timing out.
- **Phase 1:** no DB yet, so `/ready` only checks the shutdown flag.
- **Phase 4:** add the Vault check.

## Why graceful shutdown matters

After SIGTERM, requests can **still arrive** for a few seconds: removing the pod from the endpoint list takes time to reach Traefik (see [[Kubernetes probes#Pod termination sequence]]). There may also be requests already in progress.

If the API exits straight away:
- new requests that were already routed to it get connection errors;
- in-progress requests are cut off.

For a payments API the second case is the dangerous one. A request cut off **during the call to the acquirer** may have charged the card while our side never recorded the result. That's the exact problem Phase 6's `pending` status and reconciliation job exist for.

Graceful shutdown makes it **rare**. Reconciliation makes it **safe** when it does happen (SIGKILL, node crash, OOM). We need both.

## Shutdown sequence

1. **SIGTERM** (or Ctrl-C locally) arrives.
2. Set the `shutting_down` flag, so `/healthz/ready` returns **503**. Log "shutdown started".
3. **Keep serving normally for ~5 s.** This gives Traefik time to drop the pod. New requests that still arrive are handled, not refused.
4. **Stop accepting new connections** and wait for in-progress requests to finish. Close idle keep-alive connections.
5. Close the DB pool, flush logs, exit 0.

## Timing budget

`terminationGracePeriodSeconds` must exceed the sum of:

```
drain delay (5 s) + longest request (request timeout, e.g. 10 s) + margin
```

The default of 30 s fits.

- The **request timeout** (`tower-http` `TimeoutLayer`) bounds step 4. Without it, one hung request holds shutdown until SIGKILL.
- The request timeout must also exceed `acquirer timeout × retries`. Otherwise we'd give up on a request while the acquirer call is still running.
- Write these numbers down in one place (Deployment YAML comments) so changing one prompts checking the others.

## Gotchas

- **PID 1 ignores SIGTERM unless you handle it.** In a distroless image the Rust binary is PID 1, and the kernel doesn't apply default signal actions to PID 1. Without a handler, SIGTERM does nothing, Kubernetes waits the full 30 s, then sends SIGKILL. Every deploy gets 30 s slower and still drops requests.
- **Use exec-form `ENTRYPOINT ["/payments-api"]`** so the binary itself is PID 1 and receives the signal. (Distroless has no shell, so shell form wouldn't work anyway.)
- **Do the delay in the app, not in a `preStop: exec: sleep 5` hook.** Distroless has no `sleep` binary. Newer Kubernetes has a built-in `preStop: sleep:` action, but the in-app delay works everywhere.
- **`tokio::signal::unix` doesn't compile on Windows.** Put it behind `#[cfg(unix)]` and use `ctrl_c()` only on Windows, so `cargo run` still works locally.

## Code sketch (axum)

```rust
#[derive(Clone)]
struct AppState {
    shutting_down: Arc<AtomicBool>,
    // pool, vault client, ...
}

async fn live() -> StatusCode {
    StatusCode::OK
}

async fn ready(State(s): State<AppState>) -> StatusCode {
    if s.shutting_down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE;
    }
    // Phase 2+: tokio::time::timeout(500ms, sqlx::query("SELECT 1").execute(&s.pool))
    // Phase 4:  Vault sys/health, same timeout
    StatusCode::OK
}

async fn shutdown_signal(flag: Arc<AtomicBool>) {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(
            tokio::signal::unix::SignalKind::terminate(),
        )
        .expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = term.recv() => {},
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await.ok();

    flag.store(true, Ordering::Relaxed);              // readiness → 503
    tracing::info!("shutdown started, draining");
    tokio::time::sleep(Duration::from_secs(5)).await; // still serving
}                                                     // returning = stop accepting, finish in-flight

// main:
axum::serve(listener, app)
    .with_graceful_shutdown(shutdown_signal(state.shutting_down.clone()))
    .await?;
pool.close().await;
```

## Deployment settings

```yaml
spec:
  terminationGracePeriodSeconds: 30   # ≥ 5 s drain + 10 s request timeout + margin
  containers:
    - name: payments-api
      livenessProbe:  { httpGet: { path: /healthz/live,  port: 8080 }, periodSeconds: 10, timeoutSeconds: 2, failureThreshold: 3 }
      readinessProbe: { httpGet: { path: /healthz/ready, port: 8080 }, periodSeconds: 5,  timeoutSeconds: 2, failureThreshold: 2 }
```

## How to prove it works (evidence)

- [ ] **Deploy under load:** run k6 at a steady rate, then `kubectl rollout restart deploy/payments-api`. Expect **zero** failed requests. Repeat with the drain delay set to 0 and record the errors. The before/after comparison is the evidence.
- [ ] **Logs:** each old pod logs "shutdown started" and exits well before 30 s. If termination takes exactly 30 s, SIGTERM isn't being handled.
- [ ] **DB outage (Phase 2+):** scale CNPG to 0. Pods go `0/1 Ready` with **0 restarts**, endpoints empty, and traffic returns on its own afterwards.
- [ ] **Bad deploy:** deploy an image with a wrong DB URL. The rollout stalls, old pods keep serving, then `kubectl rollout undo`.
- [ ] **Mid-payment kill (Phase 6):** SIGKILL a pod during the acquirer call. Reconciliation settles the payment with no lost or double charge.
