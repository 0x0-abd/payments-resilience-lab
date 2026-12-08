-- Phase 4: the card number, encrypted by Vault (transit key card-pan).
-- Both values look like `vault:v1:...`; the number is the key version, so
-- rows stay readable (and rewrappable) after the key rotates.
--
-- card_ciphertext: only Vault can decrypt it, and the API's Vault role can't.
-- card_hmac:       a keyed fingerprint: the same card gives the same value
--                  (per key version), to find payments by card without
--                  decrypting.
ALTER TABLE payments
    ADD COLUMN card_ciphertext text CHECK (card_ciphertext ~ '^vault:v[0-9]+:'),
    ADD COLUMN card_hmac       text CHECK (card_hmac ~ '^vault:v[0-9]+:');

-- Every new row must have both. NOT VALID: existing rows (from before Phase 4,
-- when the number was never kept) aren't checked; there's nothing to backfill
-- them from. New inserts and updates are always checked.
ALTER TABLE payments
    ADD CONSTRAINT card_encrypted
    CHECK (card_ciphertext IS NOT NULL AND card_hmac IS NOT NULL) NOT VALID;

CREATE INDEX payments_card_hmac ON payments (card_hmac);
