# Kubernetes auth: a pod proves who it is with its service-account token;
# Vault asks the Kubernetes API whether the token is genuine (TokenReview) and
# returns a short-lived Vault token. No Vault token is ever stored in an env
# var, manifest or Secret.
resource "vault_auth_backend" "kubernetes" {
  type        = "kubernetes"
  description = "Pods log in with their service-account token"
}

# Vault runs in the cluster, so it uses its own pod's token and CA to call
# the Kubernetes API (the Helm chart grants it TokenReview rights).
resource "vault_kubernetes_auth_backend_config" "this" {
  backend         = vault_auth_backend.kubernetes.path
  kubernetes_host = "https://kubernetes.default.svc"
}

resource "vault_kubernetes_auth_backend_role" "payments_api" {
  backend   = vault_auth_backend.kubernetes.path
  role_name = "payments-api"

  # Only this service account in this namespace may log in as the API.
  bound_service_account_names      = ["payments-api"]
  bound_service_account_namespaces = ["payments"]
  # The token must be minted for Vault (audience "vault"): a token meant for
  # another service can't be replayed here.
  audience = "vault"

  token_policies = [vault_policy.payments_api.name]
  # Not even Vault's `default` policy: the API needs nothing else.
  token_no_default_policy = true
  # 15 minutes, then the API logs in again with a fresh pod token.
  token_ttl     = 900
  token_max_ttl = 900
}
