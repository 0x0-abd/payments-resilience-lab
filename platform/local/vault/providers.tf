# Address and CA come from variables; the token from the VAULT_TOKEN
# environment variable, set by scripts/vault-config.sh for this run only.
# Terraform never writes the provider's token to state.
provider "vault" {
  address      = var.vault_addr
  ca_cert_file = var.vault_ca_cert_file
}
