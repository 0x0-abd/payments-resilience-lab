# Evidence: the database holds card numbers only as Vault ciphertext

**Control:** the API never stores a card number. It sends it over TLS to Vault's transit engine, which encrypts it with a key that never leaves Vault, and stores only the ciphertext, a keyed fingerprint (HMAC) and the last 4 digits. The API's Vault identity can encrypt but not decrypt. Mapped to PCI-DSS Req 3.5 (PAN unreadable wherever stored), Req 3.6/3.7 (key management: restricted access, rotation), Req 4 (strong cryptography in transit) and Req 10 (audit log of key use); DORA Art. 9 (protection: encryption and access control).

**Run:** local k3d cluster, 2026-12-08, commit `8067fcf` plus the uncommitted Phase 4 PR C changes (image `payments-api:8067fcf-dirty`). Design: `docs/notes/Decisions/Security controls design.md`.

## What is stored

Straight from PostgreSQL, inside the database pod:

```
$ psql -d payments -c "SELECT count(*) FILTER (WHERE card_ciphertext IS NOT NULL) AS encrypted,
                              count(*) FILTER (WHERE card_ciphertext IS NULL)     AS before_phase4,
                              count(*) FILTER (WHERE row_to_json(p)::text LIKE '%4111111111111111%') AS with_pan
                       FROM payments p"
encrypted | before_phase4 | with_pan
        8 |             2 |        0

$ psql -d payments -c "SELECT id, card_last4, card_ciphertext, card_hmac, status ... LIMIT 2"   (values shortened)
01a25753-a521-76be-a020-15ad804ba3e9 | 1111 | vault:v1:y0ZUgnbxq1w3F8S… | vault:v1:duvmYPCoaxwTVPQ… | declined
01a25753-a4e6-736c-9dce-9c8e9fb556b7 | 1111 | vault:v1:X+9Mbg+IOUI7CMw… | vault:v1:duvmYPCoaxwTVPQ… | authorized
```

- **No row contains the card number.** The 2 older rows were created before Phase 4 and hold only the last 4 digits.
- **Same card, different ciphertext, same HMAC:** encryption is randomised, the fingerprint is not. Payments can be matched by card without decrypting.
- **The database refuses a new row without encryption** (`CHECK ... NOT VALID`: checked for every new row, not for the 2 old ones) and refuses a value that isn't Vault ciphertext (`^vault:v[0-9]+:`). Both refusals were tested on a throwaway Postgres.

## The key and who may use it

```
$ vault read transit/keys/card-pan
type=aes256-gcm96  exportable=false  allow_plaintext_backup=false  deletion_allowed=false
auto_rotate_period=7776000 (90 days)  latest_version=1  min_decryption_version=1

$ vault policy read payments-api
path "transit/encrypt/card-pan" { capabilities = ["update"] }
path "transit/hmac/card-pan"    { capabilities = ["update"] }
```

Checked live by `scripts/e2e.sh` on every run (local and CI):

```
== Vault: who may do what
  PASS the API's service account can log in
  PASS   any other service account is refused
  PASS   a token not issued for Vault is refused
  PASS   the API's Vault token can't decrypt (403)
```

- **Login uses the pod's own identity:** a Kubernetes service-account token for audience `vault`, valid 10 minutes, mounted as a file. No secret is configured anywhere.
- **Decrypt** is a separate policy (`card-decrypt`) that nothing in the cluster holds. `terraform test` (`platform/local/vault/tests/`) fails if anyone adds decrypt to the API's policy.

## Logs and audit

```
== No card numbers in logs (PCI-DSS Req 3.3/3.4)
  PASS no card number in payments logs (137 lines)
  PASS no card number in acquirer logs (5 lines)
  PASS no card number in vault logs (415 lines)
== Card data at rest (PCI-DSS Req 3.5)
  PASS card stored as Vault ciphertext (vault:v1:...)
  PASS   and as an HMAC fingerprint
  PASS   no full card number in the database row
  PASS   Vault's audit log shows the API's encrypt calls
```

Vault's logs include its audit log, so they were searched for the number in plain and in base64 (the form Vault receives). The audit log records every request with request values hashed (`hmac-sha256:...`), so it proves *who* used the key without containing the data.

## In transit

| Hop | Protection |
|---|---|
| Client → Traefik | TLS, certificate from our internal CA (cert-manager); e2e verifies it with `--cacert`, no `-k` |
| API → Vault | TLS, Vault's certificate from the same CA; the API trusts only that CA and refuses to start with a non-`https://` address |
| API → PostgreSQL | TLS 1.3 (`TLS_AES_256_GCM_SHA384`, from `pg_stat_ssl`), `sslmode=verify-full`: the server's certificate is checked against the database's own CA and hostname |
| Traefik → API | **plain HTTP inside the cluster**, reachable only from Traefik (NetworkPolicy). Documented gap; mTLS via a service mesh is the production answer |

Kubernetes Secrets (database password, TLS keys) are also encrypted at rest in k3s's datastore: `k3s secrets-encrypt status` → `Encryption Status: Enabled`.

## Limits (stated honestly)

- **One unseal key, held by the builder,** and the root token is kept locally (`.secrets/`, gitignored). Production: several key holders or KMS auto-unseal, root token revoked after setup.
- **Our flow never needs the number back**, so in production a payment provider's token would replace even the ciphertext (don't store card data without a business need).
- **Single Vault pod:** if it's down or sealed, new payments get 503 (nothing is stored unencrypted), and the alert `CardEncryptionFailing` fires.
