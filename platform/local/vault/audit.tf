# Audit log: every request and response, written to stdout, so Alloy ships it
# to Loki with all other logs. Sensitive values (card numbers, ciphertext,
# tokens) are HMAC-hashed in the log, never written in plaintext.
# Mapped to PCI-DSS Req 10 (audit trails), DORA Art. 10 (detection).
resource "vault_audit" "stdout" {
  type        = "file"
  path        = "stdout"
  description = "All requests, to stdout → Loki"
  options = {
    file_path = "stdout"
  }
}
