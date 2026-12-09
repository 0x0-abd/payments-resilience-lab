# Evidence: unpinned images and pods without limits are refused

**Control:** Kyverno checks every new pod, and every Deployment, StatefulSet, Job or CronJob, before Kubernetes stores it. In `payments`, `acquirer` and `vault` violations are refused; everywhere else they're reported. Pod Security Admission (`restricted`, since Phase 1) already refuses root and privileges. Mapped to PCI-DSS Req 2 (secure configuration standards) and Req 6 (only known, versioned software runs); DORA Art. 9.

**Run:** local k3d cluster, 2026-12-08. Kyverno 1.20.0 (chart 3.10.0), policies in `platform/local/terraform/charts/admission-policies/`, installed by `make platform`. Design: `docs/notes/Decisions/Admission policy.md`.

## The policies

```
$ kubectl get validatingpolicies
NAME                            READY
require-pinned-images-audit     true
require-pinned-images-enforce   true
require-resources-audit         true
require-resources-enforce       true
```

- **require-pinned-images:** every image has a version tag or a digest; no `:latest`, no missing tag.
- **require-resources:** every container has CPU and memory requests and a memory limit.
- **Enforce** copies: Deny in `payments`, `acquirer`, `vault`; if Kyverno can't answer, refuse (fail closed). **Audit** copies: everywhere else, report only; if Kyverno can't answer, allow (fail open).

## Refusals

A pod that passes Pod Security (non-root, no capabilities) but breaks our rules:

```
$ kubectl -n payments run bad --image=busybox:latest ...
Error from server: admission webhook "vpol.validate.kyverno.svc-fail-be4bef80" denied the request:
Policy require-pinned-images-enforce failed: Every container image must be pinned to a version tag
or a digest (no ":latest", no missing tag).

$ kubectl -n payments run bad --image=busybox:1.37.0 ...   (no resources)
Error from server: admission webhook "vpol.validate.kyverno.svc-fail-be4bef80" denied the request:
Policy require-resources-enforce failed: Every container needs CPU and memory requests and a memory limit.

$ kubectl -n payments create deployment bad --image=nginx:1.29
error: failed to create deployment: admission webhook "vpol.validate.kyverno.svc-fail-be4bef80" denied
the request: Policy require-resources-enforce failed: Every container needs CPU and memory requests and a memory limit.

$ kubectl -n default run bad --image=busybox:latest ...    (Audit namespace)
pod/bad created (server dry run)
```

All server-side dry runs: every admission check runs, nothing is stored. The Deployment is refused at `kubectl apply`, not later when it tries to create pods. Also checked on every e2e run:

```
== Admission policy (Kyverno)
  PASS a compliant pod is accepted in payments
  PASS   an image with :latest is refused
  PASS   a pod without requests and limits is refused
```

## PolicyReports (Audit and background scan)

Kyverno re-checks what already runs and writes a PolicyReport per resource. Summary (`kubectl get policyreport -A`):

| Namespace | Resources checked | Failing |
|---|---|---|
| payments, acquirer, vault | 8 | 0 |
| cert-manager, cnpg-system, kyverno | 14 | 0 |
| observability | 14 | 10: requests or memory limit missing (Grafana, Alloy, Loki, Prometheus, Alertmanager) |
| kube-system | 17 | 9: no requests/limits (k3s's Traefik, metrics-server, local-path-provisioner, svclb) |

**Every failure is `require-resources-audit` in third-party or k3s-managed workloads.** That's what Audit is for: these are real findings, visible without breaking the cluster. Follow-up: set limits in our observability Helm values, then consider Enforce there. kube-system is k3s's own and is never blocked by the webhook.

## Limits (stated honestly)

- **Image signatures aren't verified at admission yet:** local images are imported into the nodes, not pulled from a registry (Backlog: Kyverno `verifyImages` with our cosign signatures).
- **One Kyverno replica** (lab). If it's down, new pods in the three Enforce namespaces are refused until it's back. Production: 3 replicas.
