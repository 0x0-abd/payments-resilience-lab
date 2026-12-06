# Namespaces for our own workloads. A namespace groups related objects and is
# the boundary for access rules, quotas and network policies.
#
# Third-party tools get their own namespaces next to their Helm release (e.g.
# cnpg.tf). Some will need a less strict Pod Security level (node-exporter
# reads host files), so they aren't in this list.
locals {
  # Pod Security Admission (built into Kubernetes): the API server refuses any
  # pod that doesn't meet the "restricted" standard: non-root, no privilege
  # escalation, all capabilities dropped, seccomp RuntimeDefault.
  # Maps to PCI-DSS Req 2 (secure configuration).
  pod_security_restricted = {
    "pod-security.kubernetes.io/enforce" = "restricted"
    # Also warn in kubectl output and record in the audit log.
    "pod-security.kubernetes.io/warn"  = "restricted"
    "pod-security.kubernetes.io/audit" = "restricted"
  }

  app_namespaces = {
    payments = "Payments API and its database"
    acquirer = "Mock acquirer: simulated third party"
  }
}

resource "kubernetes_namespace_v1" "app" {
  for_each = local.app_namespaces

  metadata {
    name = each.key

    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })

    annotations = {
      description = each.value
    }
  }
}
