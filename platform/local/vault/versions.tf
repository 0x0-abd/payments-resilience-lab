# What lives *inside* Vault: the transit key for card numbers, who may use it,
# and how pods log in. Applied by `make vault-config` after `make vault-init`.
# A separate configuration from platform/local/terraform: Vault must be
# installed, initialised and unsealed before any of this can be written.
terraform {
  required_version = ">= 1.17"

  required_providers {
    vault = {
      source  = "hashicorp/vault"
      version = "~> 5.14"
    }
  }
  # Local state (gitignored), like the platform. It holds names and policies,
  # never key material: transit keys can't be read out of Vault.
}
