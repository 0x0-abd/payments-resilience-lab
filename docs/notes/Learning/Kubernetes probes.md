---
tags: [learning, kubernetes]
related: "[[API health and shutdown]]"
---

# Kubernetes probes

How Kubernetes decides whether to **restart** a container or **stop sending it traffic**. How this project applies it: [[API health and shutdown]].

## Who runs them

The **kubelet** (the agent on each node) runs probes itself, on a timer. For an HTTP probe it sends a request to the pod's IP and port.

- **200–399** = pass. Anything else = failure: a 500, connection refused, or no answer within `timeoutSeconds`.
- It only acts after `failureThreshold` failures **in a row**, so one slow GC pause or network blip doesn't trigger anything.
- Worst-case reaction time ≈ `periodSeconds × failureThreshold`.

```yaml
livenessProbe:
  httpGet: { path: /healthz/live, port: 8080 }
  periodSeconds: 10
  timeoutSeconds: 2
  failureThreshold: 3      # ~30 s to restart
readinessProbe:
  httpGet: { path: /healthz/ready, port: 8080 }
  periodSeconds: 5
  timeoutSeconds: 2
  failureThreshold: 2      # ~10 s to pull from traffic
  successThreshold: 1
```

Other probe types: `tcpSocket` (port open?), `exec` (run a command; needs a shell, so it won't work on distroless), `grpc`.

## Liveness: "is the process broken in a way a restart fixes?"

**When it fails:**
1. The kubelet kills the container (SIGTERM, then SIGKILL after the grace period).
2. It restarts the container in the same pod (same name, IP and node).
3. If it keeps failing, restarts back off exponentially (10 s → 20 s → 40 s … max 5 min). This shows up as `CrashLoopBackOff`.

**Catches:** deadlocks, a blocked async runtime, leaked file handles or memory. In each case the process is "Running" and the port is open, but no request ever completes.

**Rule:** check **only the process itself**, never the DB or other services. A restart can't fix something outside the process.

## Readiness: "should this pod get requests right now?"

**When it fails:**
1. The pod condition `Ready` becomes `False`.
2. The EndpointSlice controller removes the pod IP from the Service.
3. kube-proxy and the ingress (Traefik) stop routing new requests to it.
4. **No restart.** The kubelet keeps probing. When the probe passes again, the IP is added back.

**Catches:**
- **Starting up:** migrations, warming caches, opening the connection pool.
- **This pod's dependency path is broken:** e.g. it can't reach the DB or Vault.
- **Shutting down:** it should get no new requests.

Watch it: `kubectl get endpointslices -n payments -w`

## Why not one `/health` for both

- **One endpoint that checks the DB:** Postgres blips for 60 s → every pod fails liveness → all restart → CrashLoopBackOff. When Postgres comes back, pods sit in backoff for up to 5 min. A 60 s blip becomes a multi-minute outage, plus dropped requests.
- **One endpoint that checks nothing:** traffic reaches pods with no DB pool yet → users get 500s.

## Readiness also controls deploys

A rolling update only counts a new pod as available once it's **ready**, and only then removes an old one (within `maxUnavailable` / `maxSurge`).

If a bad config means new pods can't reach the DB:
- they never become ready, so the rollout stalls;
- the old pods keep serving;
- run `kubectl rollout undo`.

**Readiness is what makes a bad deploy harmless.**

## Pod termination sequence

When a pod is deleted (deploy, scale-down, node drain), these happen **at about the same time**, not in order:

- the pod is marked `Terminating` and removed from the endpoint list (this takes a moment to reach kube-proxy and Traefik);
- the `preStop` hook runs (if any), then the container gets **SIGTERM**;
- after `terminationGracePeriodSeconds` (default 30 s), whatever is still running gets **SIGKILL**.

Because removal from the endpoint list is slow to reach the routers, **requests can still arrive after SIGTERM**. An app that exits immediately on SIGTERM drops them. The fix is to keep serving briefly: see [[API health and shutdown]].

## Startup probes

`startupProbe` holds off liveness and readiness until it has passed once. Use it for slow starters so liveness doesn't kill them mid-boot. A Rust binary starts in milliseconds, so it's probably not needed here.

## Interview nuance

If readiness checks a **shared** dependency (one Postgres for all pods) and it goes down:
- every pod becomes unready at once;
- the Service has zero endpoints;
- Traefik returns 503s.

That's about the same as the app returning 503 itself, so readiness gains little in that case. Where it helps is **one pod** with a problem (broken pool, bad node, just started): Kubernetes routes around it while the others serve.

Some teams therefore keep readiness narrow and handle shared outages in the app (fast 503s, circuit breaker).
