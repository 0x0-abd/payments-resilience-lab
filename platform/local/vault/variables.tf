variable "vault_addr" {
  description = "Vault's address, through `kubectl port-forward` (scripts/vault-config.sh)."
  type        = string
  default     = "https://127.0.0.1:8200"

  # Safety catch, like kube_context in the platform: only the local Vault.
  validation {
    condition     = can(regex("^https://(127\\.0\\.0\\.1|localhost):[0-9]+$", var.vault_addr))
    error_message = "This configuration is for the local Vault only: vault_addr must be https://127.0.0.1:<port>."
  }
}

variable "vault_ca_cert_file" {
  description = "Our internal CA certificate, to verify Vault's TLS certificate."
  type        = string
  default     = "../../../.secrets/internal-ca.crt"
}
