#!/usr/bin/env bash
# End-to-end smoke test against a running cluster (local k3d or CI).
# Goes in through the real entrance (Traefik ingress, HTTPS) and checks the
# behaviour that matters for a payments API, then the security and
# monitoring wiring.
#
#   make e2e        (after `make platform vault-init vault-config deploy acquirer-deploy`)
#
# Needs: kubectl, curl, jq, openssl, and docker (k3s check, backup store).
#
# Only test card numbers. Creates a few test payments, one Velero backup and
# one Vault snapshot (both locked in the backup store for 7 days).
set -euo pipefail

API=${API_URL:-https://payments.localhost}
TEST_PAN=4111111111111111
RUN=e2e-$(date +%s)-$RANDOM            # unique idempotency keys per run
# A tiny image for the network and admission tests (pinned: Kyverno insists).
PROBE_IMAGE=busybox:1.37.0@sha256:a7dbc319b1438115a207e11930dc4bb3e643dcb3ec0bdd694bb36cd8fad289ec
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"; kubectl -n payments delete pod e2e-intruder --ignore-not-found --wait=false >/dev/null 2>&1' EXIT
# Prometheus through the Kubernetes API server's service proxy: no
# port-forward. (Not Vault: default-deny lets only the API reach it.)
PROM=/api/v1/namespaces/observability/services/kube-prometheus-stack-prometheus:9090/proxy/api/v1
# Our internal CA (public certificate), to verify the ingress certificate.
CA=$TMP/ca.crt
kubectl -n payments get configmap internal-ca -o jsonpath='{.data.ca\.crt}' > "$CA"

failures=0
pass() { printf '  \033[32mPASS\033[0m %s\n' "$1"; }
fail() { printf '  \033[31mFAIL\033[0m %s\n' "$1"; failures=$((failures + 1)); }
check() { if [ "$2" = "$3" ]; then pass "$1"; else fail "$1 (expected '$3', got '$2')"; fi; }

# req METHOD PATH [KEY] [BODY] → sets $code, body in $TMP/body, headers in $TMP/headers.
# No -k: the certificate must verify against our CA. If it doesn't (or the
# connection fails), curl exits non-zero and prints code 000: recorded as a
# failed check, never an abort of the whole script (set -e).
req() {
  local args=(-s --cacert "$CA" -o "$TMP/body" -D "$TMP/headers" -w '%{http_code}' -X "$1")
  [ -n "${3:-}" ] && args+=(-H "Idempotency-Key: $3")
  [ -n "${4:-}" ] && args+=(-H 'Content-Type: application/json' -d "$4")
  code=$(curl "${args[@]}" "$API$2") || true
}
field() { jq -r ".$1" "$TMP/body"; }
pay() { printf '{"amount_minor":%s,"currency":"EUR","card_number":"%s"}' "$1" "$TEST_PAN"; }

echo "== API through the ingress ($API)"

# Right after a deploy, cert-manager may still be issuing the ingress
# certificate (until then Traefik serves its own self-signed one), and
# Traefik needs a moment to load it. Wait for the certificate, then up to
# 60 s for a verified answer.
kubectl -n payments wait certificate/payments-tls --for=condition=Ready --timeout=120s >/dev/null \
  || fail "ingress certificate payments-tls not issued within 2 min"
for _ in $(seq 30); do req GET /healthz/ready; [ "$code" = 200 ] && break; sleep 2; done
check "ready, over HTTPS verified against our internal CA" "$code" 200
issuer=$(openssl s_client -connect 127.0.0.1:443 -servername payments.localhost </dev/null 2>/dev/null \
  | openssl x509 -noout -issuer 2>/dev/null || true)
case "$issuer" in *"payments-lab internal root CA"*) pass "  certificate issued by our internal CA" ;; *) fail "  certificate issuer: '$issuer'" ;; esac

req POST /v1/payments "$RUN-1" "$(pay 1999)"
check "payment approved: 201" "$code" 201
check "  status authorized" "$(field status)" authorized
check "  only last 4 digits stored" "$(field card_last4)" 1111
if grep -q "$TEST_PAN" "$TMP/body"; then fail "  full card number in response"; else pass "  no full card number in response"; fi
id=$(field id)

req POST /v1/payments "$RUN-1" "$(pay 1999)"
check "same key again: same payment (idempotency)" "$(field id)" "$id"
check "  marked as replay" "$(grep -i '^idempotent-replayed:' "$TMP/headers" | tr -d '\r' | awk '{print $2}')" true

req GET "/v1/payments/$id"
check "GET by id" "$code" 200
check "  same status" "$(field status)" authorized

req POST /v1/payments "$RUN-2" "$(pay 2051)"   # amounts ending in 51: the acquirer declines
check "decline is a final answer: 201" "$code" 201
check "  status declined" "$(field status)" declined

req POST /v1/payments "" "$(pay 1999)"
check "missing Idempotency-Key: 400" "$code" 400

req POST /v1/payments "$RUN-3" '{"amount_minor":1999,"currency":"eur","card_number":"4111111111111111"}'
check "invalid currency: 422" "$code" 422

req POST /v1/payments "$RUN-4" '{"amount_minor":1999,"currency":"EUR","card_number":"4111111111111112"}'
check "card number failing the Luhn check: 422" "$code" 422

req GET /metrics
check "/metrics not exposed on the ingress: 404" "$code" 404

echo "== No card numbers in logs (PCI-DSS Req 3.3/3.4)"
# Vault's logs include its audit log; it receives the number base64-encoded.
PAN_B64=$(printf %s "$TEST_PAN" | base64)
for ns in payments acquirer vault; do
  kubectl -n "$ns" logs --all-containers --prefix --tail=-1 -l 'app.kubernetes.io/name' > "$TMP/logs-$ns" 2>/dev/null || true
  lines=$(wc -l < "$TMP/logs-$ns")
  if grep -q -e "$TEST_PAN" -e "$PAN_B64" "$TMP/logs-$ns"; then fail "card number in $ns logs"; else pass "no card number in $ns logs ($lines lines)"; fi
done
# Guard against a false pass on empty or wrong logs: this run's payment must be
# there, with the card masked.
grep "$id" "$TMP/logs-payments" > "$TMP/this-payment" || true
if grep -q '\*\*\*\*1111' "$TMP/this-payment"; then pass "this run's payment is logged, card masked as ****1111"
else fail "this run's payment not found in the API logs (masked card)"; fi

echo "== Card data at rest (PCI-DSS Req 3.5)"
# This run's payment, read straight from Postgres inside the database pod.
db=$(kubectl -n payments get pod -l cnpg.io/cluster=payments-db,cnpg.io/instanceRole=primary -o name)
row=$(kubectl -n payments exec "$db" -c postgres -- psql -d payments -Atc \
  "SELECT row_to_json(p) FROM payments p WHERE id = '$id'" 2>/dev/null || true)
check "card stored as Vault ciphertext (vault:v1:...)" "$(jq -r '.card_ciphertext // "" | test("^vault:v[0-9]+:")' <<<"$row" 2>/dev/null)" true
check "  and as an HMAC fingerprint" "$(jq -r '.card_hmac // "" | test("^vault:v[0-9]+:")' <<<"$row" 2>/dev/null)" true
if grep -q "$TEST_PAN" <<<"$row"; then fail "  full card number in the database row"; else pass "  no full card number in the database row"; fi
grep -h '"transit/encrypt/card-pan"' "$TMP/logs-vault" > "$TMP/audit-encrypt" || true
if grep -q '"service_account_name":"payments-api"' "$TMP/audit-encrypt"; then pass "  Vault's audit log shows the API's encrypt calls"
else fail "  no encrypt call by service account payments-api in Vault's audit log"; fi

echo "== Vault: who may do what"
# login SERVICE_ACCOUNT [AUDIENCE] → Vault's answer to a login with that
# account's token (a fresh 10-minute one), as role payments-api.
login() {
  kubectl -n payments create token "$1" ${2:+--audience "$2"} --duration 10m \
    | kubectl -n vault exec -i vault-0 -c vault -- vault write -field=token auth/kubernetes/login role=payments-api jwt=- 2>&1 || true
}
api_token=$(login payments-api vault)
case "$api_token" in hvs.*) pass "the API's service account can log in" ;; *) fail "API login: $api_token" ;; esac
case "$(login default vault)" in *"service account name not authorized"*) pass "  any other service account is refused" ;; *) fail "  another service account was not refused" ;; esac
case "$(login payments-api)" in *"invalid audience"*) pass "  a token not issued for Vault is refused" ;; *) fail "  a token without audience vault was not refused" ;; esac
# The API's own Vault token, on this run's ciphertext. (Its tokens can't even
# revoke themselves: no default policy. It expires in 15 minutes.)
ciphertext=$(jq -r '.card_ciphertext // empty' <<<"$row" 2>/dev/null || true)
decrypt=$(printf %s "$api_token" | kubectl -n vault exec -i vault-0 -c vault -- \
  sh -c "VAULT_TOKEN=\$(cat) vault write transit/decrypt/card-pan ciphertext='$ciphertext'" 2>&1 || true)
# (Without a ciphertext the refusal would prove nothing: fail instead.)
if [ -n "$ciphertext" ] && grep -q "permission denied" <<<"$decrypt"; then pass "  the API's Vault token can't decrypt (403)"
else fail "  decrypt not tested or not denied: ${decrypt:-no ciphertext}"; fi

echo "== Security platform"
health=$(kubectl -n vault exec vault-0 -c vault -- vault status -format=json 2>/dev/null || true)
check "Vault initialised and unsealed" "$(jq -r '"\(.initialized) \(.sealed)"' <<<"$health" 2>/dev/null)" "true false"
# Only on k3d (the server node is a container): k3s's own status command.
if enc=$(docker exec k3d-payments-server-0 k3s secrets-encrypt status 2>/dev/null); then
  check "Kubernetes Secrets encrypted at rest" "$(grep -m1 '^Encryption Status:' <<<"$enc" | sed 's/.*: *//')" Enabled
fi

echo "== Network isolation (default deny)"
# A pod in `payments` that no allow rule mentions: it must reach nothing.
# (The Phase 4 done-when check.) DNS is allowed for every pod, so a working
# lookup first proves the pod's network works: the refusals are the policies.
# Restricted securityContext and resources: Pod Security and Kyverno apply.
pod_spec() { # pod_spec IMAGE RESOURCES → JSON for `kubectl run --overrides`
  printf '{"spec":{"containers":[{"name":"probe","image":"%s","command":["sleep","300"],"resources":%s,
    "securityContext":{"runAsNonRoot":true,"runAsUser":65532,"allowPrivilegeEscalation":false,
    "capabilities":{"drop":["ALL"]},"seccompProfile":{"type":"RuntimeDefault"}}}]}}' "$1" "$2"
}
LIMITS='{"requests":{"cpu":"10m","memory":"16Mi"},"limits":{"memory":"32Mi"}}'
kubectl -n payments run e2e-intruder --image="$PROBE_IMAGE" --restart=Never \
  --labels=app.kubernetes.io/name=e2e-intruder --overrides="$(pod_spec "$PROBE_IMAGE" "$LIMITS")" >/dev/null
kubectl -n payments wait pod/e2e-intruder --for=condition=Ready --timeout=90s >/dev/null || true
intruder() { kubectl -n payments exec e2e-intruder -- "$@" </dev/null >/dev/null 2>&1; }
if intruder nslookup payments-db-rw.payments.svc.cluster.local; then pass "unlisted pod is running and can resolve names (DNS allowed)"
else fail "unlisted pod not running or DNS blocked: the checks below would prove nothing"; fi
for target in "payments-db-rw.payments:5432 database" "vault.vault:8200 Vault" \
              "payments-api.payments:8080 API" "mock-acquirer.acquirer:8080 acquirer"; do
  read -r addr name <<<"$target"
  if intruder nc -w 3 "${addr%:*}" "${addr#*:}"; then fail "  unlisted pod reached the $name ($addr)"
  else pass "  unlisted pod can't reach the $name ($addr)"; fi
done
kubectl -n payments delete pod e2e-intruder --wait=false >/dev/null

echo "== Admission policy (Kyverno)"
# Server-side dry run: the API server runs every admission check, stores nothing.
admit() { # admit IMAGE RESOURCES → Kubernetes' answer
  kubectl -n payments run e2e-admission --image="$1" --dry-run=server \
    --overrides="$(pod_spec "$1" "$2")" 2>&1 || true
}
case "$(admit "$PROBE_IMAGE" "$LIMITS")" in *created*) pass "a compliant pod is accepted in payments" ;; *) fail "compliant pod refused: $(admit "$PROBE_IMAGE" "$LIMITS")" ;; esac
case "$(admit busybox:latest "$LIMITS")" in *require-pinned-images-enforce*) pass "  an image with :latest is refused" ;; *) fail "  :latest was not refused" ;; esac
case "$(admit "$PROBE_IMAGE" '{}')" in *require-resources-enforce*) pass "  a pod without requests and limits is refused" ;; *) fail "  missing limits were not refused" ;; esac

echo "== Monitoring"
# promq QUERY → the first result's value, or empty. URL-encoded by jq.
promq() {
  kubectl get --raw "$PROM/query?query=$(jq -rn --arg q "$1" '$q|@uri')" | jq -r '.data.result[0].value[1] // empty'
}
# New targets appear after service discovery and the first scrape (15 s): wait up to 2 min.
for _ in $(seq 24); do
  [ "$(promq 'count(up{namespace=~"payments|acquirer"} == 1)')" = 4 ] && break; sleep 5
done
check "Prometheus scrapes 4 targets (2 API pods, acquirer, database)" "$(promq 'count(up{namespace=~"payments|acquirer"} == 1)')" 4
for _ in $(seq 12); do [ -n "$(promq 'sum(payments_total)')" ] && break; sleep 5; done
if [ -n "$(promq 'sum(payments_total)')" ]; then pass "payment metrics reach Prometheus"; else fail "payment metrics reach Prometheus"; fi
rules=$(kubectl get --raw "$PROM/rules?type=alert" | jq -c '[.data.groups[].rules[].name]')
for a in PaymentsSLOBudgetBurn PostgresWALArchivingFailing VeleroBackupFailed; do
  check "alert rule $a loaded" "$(jq -r --arg a "$a" 'index($a) != null' <<<"$rules")" true
done

echo "== Backups (DORA Art. 12)"
# The database ships its WAL to the backup store continuously (CloudNativePG
# condition), and has at least one finished base backup (made on apply).
check "database WAL archiving works" \
  "$(kubectl -n payments get cluster payments-db -o jsonpath='{.status.conditions[?(@.type=="ContinuousArchiving")].status}')" True
done_pg=0
for _ in $(seq 36); do
  done_pg=$(kubectl -n payments get backups.postgresql.cnpg.io -o json | jq '[.items[] | select(.status.phase=="completed")] | length')
  [ "$done_pg" -gt 0 ] && break; sleep 5
done
if [ "$done_pg" -gt 0 ]; then pass "  a database base backup completed"; else fail "  no completed database base backup within 3 min"; fi

# Velero: back up the payments namespace's objects now and wait for it.
# (Both CloudNativePG and Velero define a `Backup` kind: always say which.)
check "Velero can reach the backup store" \
  "$(kubectl -n velero get backupstoragelocations.velero.io default -o jsonpath='{.status.phase}')" Available
VB=$RUN
printf '{"apiVersion":"velero.io/v1","kind":"Backup","metadata":{"name":"%s","namespace":"velero"},
  "spec":{"includedNamespaces":["payments"],"snapshotVolumes":false}}' "$VB" | kubectl apply -f - >/dev/null
phase=
for _ in $(seq 36); do
  phase=$(kubectl -n velero get backups.velero.io "$VB" -o jsonpath='{.status.phase}')
  case "$phase" in Completed|Failed|PartiallyFailed|FailedValidation) break ;; esac; sleep 5
done
check "  Velero backup of the payments namespace completed" "$phase" Completed

# Object Lock, tried for real: as Velero's own S3 identity (what an attacker
# with stolen cluster credentials would hold), delete the exact stored
# version of the backup just made. The store must refuse.
KEYS=.secrets/backup-store/keys.json
if [ -f "$KEYS" ] && command -v docker >/dev/null; then
  s3() { docker run --rm --network payments-lab -e AWS_ACCESS_KEY_ID=velero \
    -e AWS_SECRET_ACCESS_KEY="$(jq -r .velero "$KEYS")" -e AWS_DEFAULT_REGION=us-east-1 \
    amazon/aws-cli:2.43.5@sha256:3919b7efc68a94246b3b602a2dfb80ebfe4335374bce8132ba2f5fea6892e184 \
    --endpoint-url http://172.29.0.250:8333 s3api "$@" 2>&1; }
  obj=backups/$VB/velero-backup.json
  ver=$(s3 list-object-versions --bucket velero --prefix "$obj" --query 'Versions[0].VersionId' --output text)
  case "$(s3 delete-object --bucket velero --key "$obj" --version-id "$ver")" in
    *AccessDenied*) pass "  deleting a locked backup is refused (Object Lock)" ;;
    *) fail "  a locked backup version could be deleted" ;;
  esac
  case "$(s3 head-object --bucket velero --key "$obj" --version-id "$ver" --query ObjectLockMode --output text)" in
    COMPLIANCE) pass "  and it is still there, in COMPLIANCE mode" ;;
    *) fail "  locked backup missing or not in COMPLIANCE mode" ;;
  esac
  if out=$(bash scripts/vault-snapshot.sh 2>&1); then pass "Vault snapshot uploaded to the backup store"
  else fail "Vault snapshot: $(tail -1 <<<"$out")"; fi
else
  fail "backup store keys ($KEYS) or docker missing: Object Lock and Vault snapshot not checked"
fi

echo
if [ "$failures" -eq 0 ]; then echo "e2e: all checks passed"; else echo "e2e: $failures check(s) failed"; exit 1; fi
