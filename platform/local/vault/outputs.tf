output "transit_key" {
  description = "Transit key used for card numbers."
  value       = "${vault_mount.transit.path}/keys/${vault_transit_secret_backend_key.card_pan.name}"
}

output "api_login_role" {
  description = "Kubernetes auth role the API logs in with."
  value       = vault_kubernetes_auth_backend_role.payments_api.role_name
}
