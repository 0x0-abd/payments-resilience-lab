# Least privilege, split by job. Only `payments-api` is attached to anything
# in the cluster; the other two exist for people, used deliberately.

# The API: encrypt card numbers and compute their HMAC (fingerprint for
# "same card" lookups). It can NOT decrypt: a compromised API pod can't turn
# the database's ciphertext back into card numbers.
resource "vault_policy" "payments_api" {
  name   = "payments-api"
  policy = <<-EOT
    path "transit/encrypt/card-pan" {
      capabilities = ["update"]
    }
    path "transit/hmac/card-pan" {
      capabilities = ["update"]
    }
  EOT
}

# Decrypt: a separate role nothing in the cluster holds (e.g. a disputes
# process, with its own approval). Using it shows in the audit log.
resource "vault_policy" "card_decrypt" {
  name   = "card-decrypt"
  policy = <<-EOT
    path "transit/decrypt/card-pan" {
      capabilities = ["update"]
    }
  EOT
}

# Key custodian: rotate the key and rewrap old ciphertexts to the newest key
# version. Rewrap never reveals the plaintext. Can't decrypt or encrypt.
resource "vault_policy" "card_key_admin" {
  name   = "card-key-admin"
  policy = <<-EOT
    path "transit/keys/card-pan" {
      capabilities = ["read"]
    }
    path "transit/keys/card-pan/rotate" {
      capabilities = ["update"]
    }
    path "transit/rewrap/card-pan" {
      capabilities = ["update"]
    }
  EOT
}
