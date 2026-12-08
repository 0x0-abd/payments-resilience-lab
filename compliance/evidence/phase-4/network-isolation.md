# Evidence: a pod outside the allow-list can't reach the database (Phase 4 done-when)

**Control:** default-deny NetworkPolicies in `payments`, `vault` and `acquirer`: no traffic in or out of a pod unless a rule allows that exact source, destination and port. Mapped to PCI-DSS Req 1 (network security controls; restrict traffic to what's needed) and DORA Art. 9 (protection: network segmentation).

**Run:** local k3d cluster, 2026-12-08, same run as `card-data-encryption.md`. Rules: `platform/local/manifests/network-policies/`, applied by `make netpol` (part of `make apply`). Enforced by k3s's built-in network policy controller.

## The rules

```
$ kubectl get networkpolicy -A
NAMESPACE   NAME            POD-SELECTOR
acquirer    default-deny    <none>
acquirer    mock-acquirer   app.kubernetes.io/name=mock-acquirer
payments    allow-dns       <none>
payments    default-deny    <none>
payments    payments-api    app.kubernetes.io/name=payments-api
payments    payments-db     cnpg.io/cluster=payments-db
vault       default-deny    <none>
vault       vault           app.kubernetes.io/name=vault
```

| From | To | Why |
|---|---|---|
| Traefik (kube-system) | API :8080 | client requests |
| Prometheus (observability) | API :9090, DB :9187, acquirer :8080 | metrics only |
| API | DB :5432, Vault :8200, acquirer :8080 | its job |
| CloudNativePG operator | DB :8000 | instance status |
| DB, Vault | Kubernetes API server (node address :6443) | DB: its Secrets and status; Vault: login token checks |
| every pod in `payments`, Vault | DNS | name lookups |

`/metrics` moved to its own port (9090) for this: a policy can filter ports, not URL paths. On one port, allowing Prometheus to scrape would also allow it to create payments.

## The test

`scripts/e2e.sh` starts a pod in `payments` that no rule mentions (label `app.kubernetes.io/name=e2e-intruder`, restricted security context, pinned image) and tries a TCP connection to each service:

```
== Network isolation (default deny)
  PASS unlisted pod is running and can resolve names (DNS allowed)
  PASS   unlisted pod can't reach the database (payments-db-rw.payments:5432)
  PASS   unlisted pod can't reach the Vault (vault.vault:8200)
  PASS   unlisted pod can't reach the API (payments-api.payments:8080)
  PASS   unlisted pod can't reach the acquirer (mock-acquirer.acquirer:8080)
```

The allowed paths are proven by the same run: payments succeed through Traefik → API → DB/Vault/acquirer, and `Prometheus scrapes 4 targets` passes.

## Is the test meaningful?

- **The pod's network works:** its DNS lookup succeeds (allowed), so the refusals come from the policies, not a broken pod.
- **Negative control:** on a scratch cluster, the same check was run with the NetworkPolicies deleted. It failed as it should (`FAIL unlisted pod reached the database`).

## Limits (stated honestly)

- **Namespaces without policies** (observability, cert-manager, cnpg-system, kyverno, kube-system) are not default-deny yet. Our card-data path is covered; the platform namespaces are a follow-up.
- **The API server is allowed by IP address**, read from the cluster at apply time (one server node). With several servers, every address must be listed.
- **The rules filter by address and port, not identity.** Workload identity and mTLS between services need a service mesh (see the TLS comparison in the design note).
