#!/usr/bin/env bash
# Back up Vault: a Raft snapshot (all of Vault's data: transit keys,
# policies, auth config) uploaded to the `vault` bucket on the backup store
# (Object Lock: can't be deleted or overwritten for 7 days).
#
#   make vault-snapshot
#
# Why it matters: card numbers are stored as Vault ciphertext. Losing Vault's
# transit key means every stored card is unreadable forever.
#
# The snapshot is encrypted with Vault's own keys: restoring it needs the
# unseal key, which stays in .secrets/vault-init.json and is never uploaded.
# Restore (tested in the DR drill):
#   vault operator raft snapshot restore -force <file>   then unseal
#
# LAB ONLY: uses the root token and runs by hand. Production: a scheduled
# job with a token that may only take snapshots (Backlog), or Vault
# Enterprise's automated snapshots.
# Mapped to DORA Art. 12 and PCI-DSS Req 3.6/3.7 (key management: keys
# backed up securely).
set -euo pipefail

INIT_FILE=.secrets/vault-init.json
KEYS=.secrets/backup-store/keys.json
NET=${BACKUP_NET:-payments-lab}
IP=${BACKUP_STORE_IP:-172.29.0.250}
AWS_IMAGE=amazon/aws-cli:2.43.5@sha256:3919b7efc68a94246b3b602a2dfb80ebfe4335374bce8132ba2f5fea6892e184

[ -f "$INIT_FILE" ] || { echo "$INIT_FILE missing: run 'make vault-init' first"; exit 1; }
[ -f "$KEYS" ] || { echo "$KEYS missing: run 'make backup-store' first"; exit 1; }

NAME=vault-$(date -u +%Y%m%dT%H%M%SZ).snap
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

# 1. Take the snapshot, streamed out of the pod (nothing written inside it).
#    The token goes in on stdin, never on a command line.
echo "Taking a Raft snapshot of Vault..."
# shellcheck disable=SC2016  # $(cat) must expand inside the pod
jq -r .root_token "$INIT_FILE" | kubectl -n vault exec -i vault-0 -c vault -- \
  sh -c 'VAULT_TOKEN=$(cat) vault operator raft snapshot save /dev/stdout' > "$TMP/$NAME"

# 2. Check it before uploading: a broken upload would itself be locked for
#    7 days. A snapshot is a gzip'd tar with Vault's data and checksums.
contents=$(tar -tzf "$TMP/$NAME" 2>/dev/null || true)
for f in meta.json state.bin SHA256SUMS; do
  grep -qx "$f" <<<"$contents" \
    || { echo "Snapshot looks wrong (no $f inside); not uploading"; exit 1; }
done

# 3. Upload as the `vault` identity: it can only use the `vault` bucket.
docker run --rm --network "$NET" -v "$TMP:/snap:ro" \
  -e AWS_ACCESS_KEY_ID=vault -e AWS_SECRET_ACCESS_KEY="$(jq -r .vault "$KEYS")" \
  -e AWS_DEFAULT_REGION=us-east-1 "$AWS_IMAGE" --endpoint-url "http://$IP:8333" \
  s3 cp --only-show-errors "/snap/$NAME" "s3://vault/$NAME"

size=$(stat -c %s "$TMP/$NAME")
echo "Uploaded s3://vault/$NAME ($size bytes, locked for 7 days)"
