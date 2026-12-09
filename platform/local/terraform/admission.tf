# Admission policy: Kyverno checks every new pod (and Deployment, StatefulSet,
# Job...) against our rules before Kubernetes stores it. Pod Security
# Admission already refuses root and privileges; Kyverno adds what PSA can't
# express: pinned images and resource limits. Mapped to PCI-DSS Req 2
# (secure configuration) and Req 6 (only known, reviewed software runs).
# Design: docs/notes/Decisions/Admission policy.md, Security controls design.md

resource "kubernetes_namespace_v1" "kyverno" {
  metadata {
    name = "kyverno"
    # Every Kyverno pod, hooks included, runs non-root with no capabilities.
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "Kyverno admission controller and policy reports"
    }
  }
}

resource "helm_release" "kyverno" {
  name       = "kyverno"
  namespace  = kubernetes_namespace_v1.kyverno.metadata[0].name
  repository = "https://kyverno.github.io/kyverno/"
  chart      = "kyverno"
  version    = "3.10.0"

  values = [file("${path.module}/values/kyverno.yaml")]

  # The webhook must answer before policies (and our workloads) arrive.
  wait    = true
  timeout = 300
}

# Our policies, as a local chart (same reason as internal-pki: the CRDs only
# exist once Kyverno is installed).
resource "helm_release" "admission_policies" {
  name      = "admission-policies"
  namespace = kubernetes_namespace_v1.kyverno.metadata[0].name
  chart     = "${path.module}/charts/admission-policies"

  values = [yamlencode({
    enforceNamespaces = local.enforce_namespaces
  })]

  wait    = true
  timeout = 120

  depends_on = [helm_release.kyverno]
}

locals {
  # Violations are refused here: our own workloads (and Vault). Everywhere
  # else they're only reported (PolicyReports), because third-party charts
  # don't always set limits and we don't control them.
  enforce_namespaces = ["payments", "acquirer", "vault"]
}
