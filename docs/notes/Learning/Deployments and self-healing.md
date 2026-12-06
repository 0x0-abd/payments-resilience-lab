---
tags: [learning, kubernetes]
related: "[[Kubernetes probes]]"
---

# Deployments and self-healing

How Kubernetes keeps the API running, replaces it without downtime, and what it *can't* fix. Seen in practice in [[Phase 1 — Service and cluster]]. Probes and the termination sequence: [[Kubernetes probes]], [[API health and shutdown]].

---

## The core idea: desired state + reconcile loops

You never tell Kubernetes "start a pod". You store a **desired state** ("1 pod from this template") in the API server. **Controllers** run loops that compare desired with actual state and act on the difference:

```
loop forever:
  desired = what the object's spec says
  actual  = what exists right now
  if different: create / delete something to close the gap
```

Self-healing and rolling updates are both this one loop:
- **Self-healing:** actual state drifts (a pod dies), and the loop puts it back.
- **Rolling update:** desired state changes (new template), and the loop moves actual towards it step by step.

That's also why `kubectl apply` is **declarative**: you describe the end state, and applying the same file twice changes nothing.

---

## The chain: Deployment → ReplicaSet → Pod

```
Deployment payments-api                       ← you write this
  │ owns one ReplicaSet per version of the pod template
  ├─ ReplicaSet payments-api-bd999f89c   (0 pods)   ← old version, kept for rollback
  └─ ReplicaSet payments-api-65495cc57f  (1 pod)    ← current version
        └─ Pod payments-api-65495cc57f-xz8kb
```

| Object | Its controller's job |
|---|---|
| **Deployment** | manages *versions*: creates a new ReplicaSet when the pod template changes, shifts pods from old to new, keeps old ReplicaSets for rollback |
| **ReplicaSet** | keeps *exactly N* pods matching its template running. Knows nothing about versions or updates |
| **Pod** | one or more containers on one node. Pods are **disposable**: they are never moved or repaired, only replaced |

- **The suffix `65495cc57f` is the `pod-template-hash`**, a hash of the pod template. Any change to the template (image, env, probes, even an annotation) gives a new hash, so a new ReplicaSet.
- **Changes outside the template don't create a new ReplicaSet:** `replicas` only scales the current one.
- **`revisionHistoryLimit: 5`** keeps the last 5 old ReplicaSets, scaled to 0, so `kubectl rollout undo` can go back.
- The pod name is `<replicaset>-<random>`, so you can tell which version a pod belongs to.

**Seen in Phase 1:** after `kubectl rollout restart`, there were two ReplicaSets with the **same image** `payments-api:eeb18e8`. `rollout restart` doesn't change the image. It adds a `kubectl.kubernetes.io/restartedAt` annotation to the pod template, which changes the hash, which forces a new ReplicaSet and new pods.

---

## Rolling update, step by step

Our settings: `replicas: 1`, `maxSurge: 1`, `maxUnavailable: 0`.
- **`maxSurge`:** how many pods *above* `replicas` may exist during the update.
- **`maxUnavailable`:** how many pods *below* `replicas` may be not-Ready.

With 0 unavailable, an old pod is removed only after a new one is Ready:

```
t0  old pod Ready, serving                           new ReplicaSet created, scaled to 1
t1  old Ready                new pod starting       (2 pods: surge of 1)
t2  old Ready                new pod Running, 0/1   (readiness probe not yet passing)
t3  old Ready                new pod 1/1 Ready      → added to the Service's endpoints
t4  old pod: SIGTERM, readiness → 503, draining 5 s; removed from endpoints
t5  old pod exits                                    old ReplicaSet scaled to 0
```

- **Readiness gates the whole rollout.** If the new pod never becomes Ready (bad config, crash), the rollout **stalls at t2**. The old pod keeps serving, and `kubectl rollout status` times out (we use 120 s). Nothing breaks for clients. Fix it, or run `kubectl rollout undo`.
- **Readiness also decides traffic.** The Service's EndpointSlice lists only Ready pods, so Traefik never sends requests to a pod that's still starting or already draining.
- **Graceful shutdown (t4) is what makes this zero-downtime.** Removing the old pod from endpoints takes a moment to reach Traefik, so requests may still arrive after SIGTERM. The 5 s drain keeps serving them. Without it, every deploy would drop a few requests. Details: [[API health and shutdown]].
- **The other strategy, `Recreate`,** kills all old pods first, then starts new ones. There's guaranteed downtime, so it's only used when two versions must never run at the same time (e.g. an incompatible DB migration).
- **With more replicas,** e.g. 4 with `maxSurge: 25%` and `maxUnavailable: 0`, it replaces one pod at a time, always keeping 4 Ready.

### Rollout commands

```bash
kubectl -n payments rollout status deployment/payments-api     # wait for / watch progress
kubectl -n payments rollout history deployment/payments-api    # revisions (one per ReplicaSet)
kubectl -n payments rollout undo deployment/payments-api       # back to the previous revision
kubectl -n payments rollout restart deployment/payments-api    # new pods, same image
kubectl -n payments get rs                                     # see the versions
```

`CHANGE-CAUSE` in `rollout history` shows `<none>` unless the template has a `kubernetes.io/change-cause` annotation. In CI (Phase 3) we could set it to the commit SHA.

---

## Self-healing: what fails, who notices, what happens

| Failure | Who notices | Action | Seen as |
|---|---|---|---|
| **Process crashes** (exit ≠ 0, OOM) | kubelet on the node | restarts the **container** in the same pod (`restartPolicy: Always`) | `RESTARTS` count goes up |
| **Process hangs** (deadlock) | kubelet, via the **liveness probe** (3 failures × 10 s) | restarts the container | `RESTARTS` up; event `Liveness probe failed` |
| **Dependency down** (later: DB) | kubelet, via the **readiness probe** | **no restart**: pod is removed from the Service until it recovers | `0/1 Ready`, `RESTARTS` 0 |
| **Pod deleted** (by hand, eviction) | ReplicaSet controller | creates a **new pod** (new name, new IP) | new pod name |
| **Node lost** | node controller: no heartbeat, then marks the node `NotReady` | after ~5 min (default `tolerationSeconds: 300`) pods are evicted, and the ReplicaSet recreates them on another node | pods `Terminating`/`Unknown`, then new pods elsewhere |

**Seen in Phase 1:** `kubectl delete pod -l app.kubernetes.io/name=payments-api` gave a new pod with a new name within seconds, because the ReplicaSet saw 0 pods where it wanted 1.

### Restarts back off

If a container keeps crashing, the kubelet waits longer each time, doubling up to a cap (classically 10 s, 20 s, 40 s … 5 min; newer versions tune these numbers). That's **`CrashLoopBackOff`**. It's not a cause in itself, just a sign the container keeps exiting. Find the cause with:

```bash
kubectl -n payments logs <pod> --previous   # logs of the crashed attempt
kubectl -n payments describe pod <pod>      # events, exit code, "Last State: Terminated, Reason: OOMKilled"
```

### What self-healing can't do

- **Fix a bad image or config.** Kubernetes restarts it, it crashes again: `CrashLoopBackOff`. Recovery means a fix or a rollback, done by a person or a pipeline.
- **Keep in-memory data.** A replacement pod starts empty. **Seen in Phase 1:** after `rollout restart`, `GET` on a payment created earlier returned **404**. That's why payments move to Postgres in Phase 2, and why the API must be stateless to scale.
- **Avoid downtime with one replica.** Rolling updates are safe (surge first), but if the one pod's **node** dies, there's an outage until rescheduling, up to ~5 min. Phase 6 adds replicas ≥ 2, spread across nodes, and a **PodDisruptionBudget**, which stops voluntary actions like node drains from removing too many pods at once.
- **Make a hanging liveness check meaningful.** Liveness must check only the process itself. If it checked the DB, a DB outage would restart every pod, making things worse. See [[Kubernetes probes]].

---

## Labels and selectors: how the pieces find each other

Nothing refers to pods by name. Everything uses **labels**:
- The Deployment's `selector.matchLabels` picks *its* pods: `app.kubernetes.io/name: payments-api`. It must match the template's labels, and it can't be changed after creation.
- The ReplicaSet adds `pod-template-hash`, so each version selects only its own pods.
- The Service's `selector` matches the same `app.kubernetes.io/name` label and so spans **all versions**. During a rollout, both old and new Ready pods receive traffic.
- The Ingress refers to the Service by **name**, and the Service tracks pods by **label**. Pods can come and go freely.

`app.kubernetes.io/name` is one of Kubernetes' recommended labels; tools like Helm charts and dashboards understand it.

---

## Pod Security Admission: rejected before it exists

The `payments` namespace has `pod-security.kubernetes.io/enforce: restricted`. **Seen in Phase 1:** `kubectl -n payments run bad --image=busybox` was refused by the API server (`violates PodSecurity "restricted:latest"`), so no pod was created and no image pulled. The check happens at **admission**, before the object is stored, so it also stops a manual `kubectl apply`, not just CI. Decision: [[Admission policy]].

Our Deployment passes because of its two `securityContext` blocks:
- **Pod level:** `runAsNonRoot`, `runAsUser: 65532`, `seccompProfile: RuntimeDefault`.
- **Container level:** `allowPrivilegeEscalation: false`, `capabilities.drop: [ALL]`, `readOnlyRootFilesystem: true`. The last one isn't required by `restricted`, but the app writes nothing to disk, so it's free hardening.

---

## Resources: requests vs limits

| | `requests` | `limits` |
|---|---|---|
| Used by | the **scheduler**: a node must have this much unreserved | the **kernel** (cgroups), at runtime |
| CPU | guaranteed share | above it: **throttled** (slowed, not killed) |
| Memory | guaranteed amount | above it: **OOMKilled**, then restarted by the kubelet |

- Ours: requests 50m CPU / 32 Mi, limits 500m / 128 Mi.
- **CPU limits are debated:** throttling can hurt p99 latency even when the node has idle CPU. Many teams set CPU requests but no CPU limit. We keep one because the Phase 4 Kyverno policy requires limits, and it's a defensible choice either way.
- Measure real usage with `kubectl top pod -n payments` (metrics-server).

---

## Interview lines

- "Kubernetes is a set of reconcile loops: I declare the desired state, controllers close the gap. Self-healing and rolling updates are the same mechanism."
- "Deployment manages versions, ReplicaSet manages count, pods are disposable. `rollout undo` works because old ReplicaSets are kept at zero."
- "With `maxUnavailable: 0`, a bad release can't take the service down: the new pod never gets Ready, the rollout stalls, and the old pod keeps serving."
- "Readiness controls traffic, liveness controls restarts. Never check dependencies in liveness, or a DB outage restarts the whole fleet."
- "Self-healing doesn't fix bad config or bring back in-memory state. That's why the service is stateless and the data is in Postgres."
