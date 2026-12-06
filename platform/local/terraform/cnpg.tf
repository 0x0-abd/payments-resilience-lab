# CloudNativePG: a Kubernetes *operator* for PostgreSQL.
#
# An operator is a program running in the cluster that knows how to run one
# kind of software. It adds a new object type, `Cluster` (a CRD: custom
# resource definition). We write a short `Cluster` YAML ("a Postgres with 1
# instance, 1 Gi disk"); the operator creates and keeps running the pods,
# disk, Services, passwords and TLS certificates, and handles failover,
# backups and upgrades.
#
# Terraform installs the operator (platform). Our database's `Cluster` YAML is
# app config, applied by `make deploy` (see the platform/app split decision).

resource "kubernetes_namespace_v1" "cnpg_system" {
  metadata {
    name = "cnpg-system"
    # The operator already runs non-root with a read-only filesystem and no
    # capabilities, so it meets "restricted" like our own namespaces.
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "CloudNativePG operator"
    }
  }
}

resource "helm_release" "cnpg" {
  name       = "cnpg"
  namespace  = kubernetes_namespace_v1.cnpg_system.metadata[0].name
  repository = "https://cloudnative-pg.io/charts"
  chart      = "cloudnative-pg"
  # Pinned: chart 0.29.2 installs operator 1.30.2. Upgrades are deliberate
  # (Renovate will propose them in Phase 3), never a surprise on `apply`.
  version = "0.29.2"

  # Wait until the operator is running, so a `Cluster` applied right after
  # finds its webhook ready instead of failing.
  wait    = true
  timeout = 300

  values = [yamlencode({
    # The chart sets no resources by default. Requests let the scheduler
    # reserve room; limits stop a runaway operator starving the node.
    # (Kyverno will require limits on every pod in Phase 4.)
    resources = {
      requests = { cpu = "50m", memory = "64Mi" }
      limits   = { cpu = "500m", memory = "256Mi" }
    }
  })]
}
