# HashiCorp Vault: transit encryption of card numbers. This file only
# *installs* it. Vault starts sealed and empty:
#   make vault-init     initialise once (unseal key → .secrets/, gitignored), unseal
#   make vault-config   transit key, policies, Kubernetes login (platform/local/vault/)
# Decision: docs/notes/Decisions/OpenBao vs Vault.md

resource "kubernetes_namespace_v1" "vault" {
  metadata {
    name = "vault"
    # Vault runs non-root, no capabilities (mlock off, see values/vault.yaml).
    labels = merge(local.pod_security_restricted, {
      "app.kubernetes.io/managed-by" = "terraform"
    })
    annotations = {
      description = "HashiCorp Vault: transit encryption for card numbers"
    }
  }
}

resource "helm_release" "vault" {
  name       = "vault"
  namespace  = kubernetes_namespace_v1.vault.metadata[0].name
  repository = "https://helm.releases.hashicorp.com"
  chart      = "vault"
  version    = "0.35.0" # Vault 2.2.2

  values = [file("${path.module}/values/vault.yaml")]

  # Don't wait for Ready: a new Vault is sealed, and sealed is not Ready (by
  # design, values/vault.yaml). `make vault-init` waits for the pod instead.
  wait = false

  # The pod mounts the certificate cert-manager issues (internal-pki).
  depends_on = [helm_release.internal_pki]
}
