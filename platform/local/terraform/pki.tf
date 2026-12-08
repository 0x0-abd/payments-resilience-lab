# TLS certificates inside the cluster: cert-manager issues them from our own
# internal CA; trust-manager hands the CA certificate to the namespaces that
# must trust it. Mapped to PCI-DSS Req 4 (strong cryptography in transit) and
# Req 3.6/3.7 (key management). Design: docs/notes/Decisions/Security controls design.md

resource "kubernetes_namespace_v1" "cert_manager" {
  metadata {
    name = "cert-manager"
    # cert-manager and trust-manager run non-root with no capabilities.
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "cert-manager, trust-manager, internal root CA"
    }
  }
}

locals {
  cert_manager_ns = kubernetes_namespace_v1.cert_manager.metadata[0].name
}

resource "helm_release" "cert_manager" {
  name       = "cert-manager"
  namespace  = local.cert_manager_ns
  repository = "https://charts.jetstack.io"
  chart      = "cert-manager"
  version    = "v1.21.3"

  values = [file("${path.module}/values/cert-manager.yaml")]

  # Wait for the webhook: Certificates created before it answers are refused.
  wait    = true
  timeout = 300

  # Its ServiceMonitor needs the Prometheus Operator's CRDs.
  depends_on = [helm_release.kube_prometheus_stack]
}

resource "helm_release" "trust_manager" {
  name       = "trust-manager"
  namespace  = local.cert_manager_ns
  repository = "https://charts.jetstack.io"
  chart      = "trust-manager"
  version    = "v0.26.0"

  values = [file("${path.module}/values/trust-manager.yaml")]

  wait    = true
  timeout = 300

  # Its webhook certificate is issued by cert-manager, and it creates its
  # permissions inside the target namespaces, which must exist first.
  depends_on = [
    helm_release.cert_manager,
    kubernetes_namespace_v1.app,
    kubernetes_namespace_v1.vault,
  ]
}

# Our CA, the issuers, the trust bundle and Vault's certificate: plain
# cert-manager objects, packaged as a small local chart (charts/internal-pki)
# so Terraform can install them right after the CRDs exist. (Terraform's
# kubernetes_manifest needs CRDs at *plan* time, which a fresh cluster
# doesn't have yet.)
resource "helm_release" "internal_pki" {
  name      = "internal-pki"
  namespace = local.cert_manager_ns
  chart     = "${path.module}/charts/internal-pki"

  values = [yamlencode({
    trustNamespaces = local.trust_namespaces
  })]

  wait    = true
  timeout = 120

  depends_on = [
    helm_release.trust_manager,
    kubernetes_namespace_v1.app,
    kubernetes_namespace_v1.vault,
  ]
}

locals {
  # Namespaces that get ConfigMap `internal-ca`: clients of our TLS servers.
  # Must match trust-manager's targetNamespaces (values/trust-manager.yaml).
  trust_namespaces = ["payments", "vault"]
}
