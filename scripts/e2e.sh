#!/usr/bin/env bash
# End-to-end smoke test against a running cluster (local k3d or CI).
# Goes in through the real entrance (Traefik ingress, HTTPS) and checks the
# behaviour that matters for a payments API, then the monitoring wiring.
#
#   make e2e        (after `make platform deploy acquirer-deploy`)
#
# Only test card numbers. Creates a few test payments; nothing else changes.
set -euo pipefail

API=${API_URL:-https://payments.localhost}
TEST_PAN=4111111111111111
RUN=e2e-$(date +%s)-$RANDOM            # unique idempotency keys per run
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
# Prometheus through the Kubernetes API server's service proxy: no port-forward.
PROM=/api/v1/namespaces/observability/services/kube-prometheus-stack-prometheus:9090/proxy/api/v1

failures=0
pass() { printf '  \033[32mPASS\033[0m %s\n' "$1"; }
fail() { printf '  \033[31mFAIL\033[0m %s\n' "$1"; failures=$((failures + 1)); }
check() { if [ "$2" = "$3" ]; then pass "$1"; else fail "$1 (expected '$3', got '$2')"; fi; }

# req METHOD PATH [KEY] [BODY] → sets $code, body in $TMP/body, headers in $TMP/headers.
# -k: Traefik's default certificate is self-signed until cert-manager (Phase 4).
req() {
  local args=(-sk -o "$TMP/body" -D "$TMP/headers" -w '%{http_code}' -X "$1")
  [ -n "${3:-}" ] && args+=(-H "Idempotency-Key: $3")
  [ -n "${4:-}" ] && args+=(-H 'Content-Type: application/json' -d "$4")
  code=$(curl "${args[@]}" "$API$2")
}
field() { jq -r ".$1" "$TMP/body"; }
pay() { printf '{"amount_minor":%s,"currency":"EUR","card_number":"%s"}' "$1" "$TEST_PAN"; }

echo "== API through the ingress ($API)"

# The API may still be connecting right after a rollout: wait up to 60 s.
for _ in $(seq 30); do req GET /healthz/ready; [ "$code" = 200 ] && break; sleep 2; done
check "ready" "$code" 200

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
for ns in payments acquirer; do
  kubectl -n "$ns" logs --all-containers --prefix --tail=-1 -l 'app.kubernetes.io/name' > "$TMP/logs-$ns" 2>/dev/null || true
  lines=$(wc -l < "$TMP/logs-$ns")
  if grep -q "$TEST_PAN" "$TMP/logs-$ns"; then fail "full card number in $ns logs"; else pass "no full card number in $ns logs ($lines lines)"; fi
done
# Guard against a false pass on empty or wrong logs: this run's payment must be
# there, with the card masked.
if grep "$id" "$TMP/logs-payments" | grep -q '\*\*\*\*1111'; then pass "this run's payment is logged, card masked as ****1111"
else fail "this run's payment not found in the API logs (masked card)"; fi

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
alert=$(kubectl get --raw "$PROM/rules?type=alert" | jq -r '[.data.groups[].rules[].name] | index("PaymentsSLOBudgetBurn") != null')
check "SLO alert rule loaded" "$alert" true

echo
if [ "$failures" -eq 0 ]; then echo "e2e: all checks passed"; else echo "e2e: $failures check(s) failed"; exit 1; fi
