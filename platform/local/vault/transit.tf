# Transit: "encryption as a service". The API sends a card number and gets
# back ciphertext (`vault:v1:...`); the key never leaves Vault. Local stand-in
# for AWS KMS. Mapped to PCI-DSS Req 3.5 (render card numbers unreadable),
# 3.6/3.7 (key management).
resource "vault_mount" "transit" {
  path        = "transit"
  type        = "transit"
  description = "Encryption as a service for card numbers"
}

resource "vault_transit_secret_backend_key" "card_pan" {
  backend = vault_mount.transit.path
  name    = "card-pan"
  type    = "aes256-gcm96" # AES-256 in GCM mode: encrypts and authenticates

  # The key can't be exported, backed up in plaintext or deleted.
  exportable             = false
  allow_plaintext_backup = false
  deletion_allowed       = false

  # Cryptoperiod (PCI-DSS 3.6.4): a new key version every 90 days. Old
  # ciphertexts still decrypt; `transit/rewrap` moves them to the new version
  # without exposing the card number (Phase 5 drill).
  auto_rotate_period = 90 * 24 * 3600
}
