#!/usr/bin/env bash
# Initialise Vault (first time only) and unseal it (after every restart).
#
#   make vault-init
#
# A new Vault is sealed: its data is encrypted, and the key to open it is
# split into "unseal key shares". Lab setup: 1 share. The unseal key and the
# root token go to .secrets/vault-init.json (gitignored, readable by you only).
#
# LAB ONLY. Production: auto-unseal with AWS KMS (no key file at all), 5
# shares with a threshold of 3 held by different people, and the root token
# revoked right after setup.
set -euo pipefail

INIT_FILE=.secrets/vault-init.json
vault_cli() { kubectl -n vault exec -i vault-0 -c vault -- vault "$@"; }

echo "Waiting for the Vault pod..."
for _ in $(seq 60); do
  [ "$(kubectl -n vault get pod vault-0 -o jsonpath='{.status.phase}' 2>/dev/null)" = Running ] && break
  sleep 3
done
kubectl -n vault get pod vault-0 >/dev/null

# `vault status` exits 2 when sealed: that's an answer, not an error.
status() { vault_cli status -format=json || true; }

if [ "$(status | jq -r .initialized)" != true ]; then
  if [ -f "$INIT_FILE" ]; then
    echo "Vault is empty, but $INIT_FILE exists: it belongs to a Vault whose data is gone"
    echo "(new volume or new cluster). Move it away, then run this again."
    exit 1
  fi
  echo "Initialising Vault (1 key share, lab only)..."
  mkdir -p .secrets
  umask 077                          # the file is readable by you only
  vault_cli operator init -key-shares=1 -key-threshold=1 -format=json > "$INIT_FILE.tmp"
  mv "$INIT_FILE.tmp" "$INIT_FILE"
  echo "Unseal key and root token saved to $INIT_FILE"
fi

if [ "$(status | jq -r .sealed)" = true ]; then
  [ -f "$INIT_FILE" ] || { echo "Vault is sealed and $INIT_FILE is missing: can't unseal."; exit 1; }
  echo "Unsealing..."
  # The key goes in on stdin (`key=-`), never as a command-line argument,
  # which would be visible in process lists and API server logs.
  # (`vault operator unseal` can't read stdin: it wants a terminal.)
  jq -r '.unseal_keys_b64[0]' "$INIT_FILE" | vault_cli write sys/unseal key=- > /dev/null
fi

kubectl -n vault wait pod/vault-0 --for=condition=Ready --timeout=60s > /dev/null
status | jq -r '"Vault \(.version): initialised=\(.initialized), sealed=\(.sealed), storage=\(.storage_type)"'
