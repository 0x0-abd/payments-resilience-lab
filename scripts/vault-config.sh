#!/usr/bin/env bash
# Apply platform/local/vault (transit key, policies, Kubernetes login) to the
# running Vault, through a temporary port-forward on 127.0.0.1:8200.
#
#   make vault-config            shows the plan, asks before applying
#   AUTO_APPROVE=1 make vault-config    (CI)
#
# The root token is read from .secrets/vault-init.json into an environment
# variable of this process only: never printed, never in Terraform state.
set -euo pipefail

INIT_FILE=.secrets/vault-init.json
CA_FILE=.secrets/internal-ca.crt
TF="terraform -chdir=platform/local/vault"

[ -f "$INIT_FILE" ] || { echo "$INIT_FILE not found: run make vault-init first."; exit 1; }

# Our CA certificate (public), to verify Vault's TLS certificate.
mkdir -p .secrets
kubectl -n vault get configmap internal-ca -o jsonpath='{.data.ca\.crt}' > "$CA_FILE"

kubectl -n vault port-forward svc/vault 8200:8200 > /dev/null &
PF=$!
trap 'kill $PF 2>/dev/null || true' EXIT
for _ in $(seq 30); do
  curl -sf --cacert "$CA_FILE" https://127.0.0.1:8200/v1/sys/health > /dev/null && break
  sleep 1
done

VAULT_TOKEN=$(jq -r .root_token "$INIT_FILE")
export VAULT_TOKEN

$TF init -input=false > /dev/null
$TF apply -input=false ${AUTO_APPROVE:+-auto-approve}
