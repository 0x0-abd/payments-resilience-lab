// k6 test: does the payments SLO react to an acquirer outage, and recover?
//
//   baseline  healthy traffic                     → SLI should stay ≥ 99.5 %
//   fault     mock acquirer fails 70 % of calls   → ~34 % of requests end
//             (set through its admin port)           pending: SLI drops, burn
//                                                    rate ~69x, page alert fires
//   recovery  fault switched off                  → back to ≥ 99.5 %
//
// k6 checks the expected SLI per phase itself (thresholds below), so a passing
// run is evidence that the SLO moves when it should.
//
// HONEST NUMBERS: a laptop generating and serving the load at once measures
// nothing about capacity. The rate is deliberately low; what matters is the
// SLI's direction, not throughput or latency.
//
// Needs `make acquirer-forward` running (admin port on 127.0.0.1:8181).
// Run with `make load-slo`. Shorter demo: BASELINE=2m FAULT=15m RECOVERY=5m.
// Explained in docs/notes/Design/Payments SLO.md.

import http from 'k6/http';
import { check, fail } from 'k6';
import exec from 'k6/execution';
import { Rate, Counter } from 'k6/metrics';

const API = __ENV.API_URL || 'https://payments.localhost';
const ADMIN = __ENV.ADMIN_URL || 'http://127.0.0.1:8181';
const RATE = parseInt(__ENV.RATE || '5', 10); // requests per second
const ERROR_RATE = parseFloat(__ENV.ERROR_RATE || '0.7');
const BASELINE = __ENV.BASELINE || '5m';
const FAULT = __ENV.FAULT || '20m';
const RECOVERY = __ENV.RECOVERY || '10m';

const TEST_PAN = '4111111111111111'; // test card only

// Our SLI, as k6 sees it: 201 = final answer (good); 202 or 5xx = bad;
// 4xx isn't counted. Same definition as platform/local/slo/payments-api.yaml.
const finalAnswer = new Rate('sli_final_answer');
const responses = new Counter('payment_responses');

// "5m" → 300 (seconds), to compute when each phase starts.
function seconds(d) {
  const m = /^(\d+)(s|m|h)$/.exec(d);
  if (!m) throw new Error(`bad duration "${d}": use e.g. 30s, 5m, 1h`);
  return parseInt(m[1], 10) * { s: 1, m: 60, h: 3600 }[m[2]];
}
const t1 = seconds(BASELINE);
const t2 = t1 + seconds(FAULT);

// One traffic scenario per phase, so every result is tagged with its phase.
// constant-arrival-rate: k6 starts RATE requests per second whatever the
// response time, like real customers (they don't wait for each other).
function traffic(startTime, duration) {
  return {
    executor: 'constant-arrival-rate',
    exec: 'pay',
    rate: RATE,
    timeUnit: '1s',
    startTime,
    duration,
    preAllocatedVUs: 20,
    maxVUs: 100, // slow answers (up to ~6.3 s with retries) need more VUs
  };
}

// A one-off action at a given time (switch the fault on or off).
function once(exec, startTime) {
  return { executor: 'shared-iterations', exec, vus: 1, iterations: 1, startTime };
}

export const options = {
  // Traefik's default certificate is self-signed (cert-manager comes in
  // Phase 4). Only acceptable for this local test.
  insecureSkipTLSVerify: true,
  // curl maps *.localhost to 127.0.0.1 by itself; k6 asks the system DNS,
  // which may not. Pin it (the k3d load balancer listens on 127.0.0.1:443).
  hosts: { 'payments.localhost': '127.0.0.1' },
  scenarios: {
    baseline: traffic('0s', BASELINE),
    fault_on: once('faultOn', `${t1}s`),
    fault: traffic(`${t1}s`, FAULT),
    fault_off: once('faultOff', `${t2}s`),
    recovery: traffic(`${t2}s`, RECOVERY),
  },
  thresholds: {
    // Healthy phases meet the SLO...
    'sli_final_answer{scenario:baseline}': ['rate>=0.995'],
    'sli_final_answer{scenario:recovery}': ['rate>=0.995'],
    // ...and the fault phase visibly breaks it. If this passes, the SLO moved.
    'sli_final_answer{scenario:fault}': ['rate<0.9'],
    // Never a full card number in a response (no PAN exposure).
    'checks{check:no full card number}': ['rate==1'],
  },
};

function setFaults(body) {
  const res = http.post(`${ADMIN}/admin/faults`, JSON.stringify(body), {
    headers: { 'Content-Type': 'application/json' },
    tags: { name: 'admin' },
  });
  if (res.status !== 200) {
    fail(`could not set faults (status ${res.status}): is \`make acquirer-forward\` running?`);
  }
  console.log(`acquirer faults now: ${res.body}`);
}

// Once, before any traffic: fail fast if the admin port isn't reachable, and
// start from a clean state.
export function setup() {
  setFaults({});
}

export function faultOn() {
  setFaults({ error_rate: ERROR_RATE });
}

export function faultOff() {
  setFaults({});
}

// At the end, also after Ctrl-C: never leave the acquirer broken.
export function teardown() {
  setFaults({});
}

export function pay() {
  // ~10 % of amounts end in 51: the mock acquirer declines those. A decline
  // is a final answer, so still good for the SLI.
  const amount = Math.random() < 0.1 ? 2051 : 1999;
  const res = http.post(
    `${API}/v1/payments`,
    JSON.stringify({ amount_minor: amount, currency: 'EUR', card_number: TEST_PAN }),
    {
      headers: {
        'Content-Type': 'application/json',
        // A new key per request: each one is a new payment, never a replay.
        // Unique across runs (time) and within a run (VU + its iteration).
        'Idempotency-Key': `k6-${Date.now()}-${exec.vu.idInTest}-${exec.vu.iterationInInstance}`,
      },
      // Above the API's own 10 s request timeout, so the API answers first.
      timeout: '15s',
      tags: { name: 'POST /v1/payments' },
    },
  );

  responses.add(1, { status: String(res.status) });
  // Same rule as the SLO: 4xx isn't counted. (Status 0 = no response at all,
  // e.g. connection refused or timeout: counted as bad.)
  if (res.status < 400 || res.status >= 500) {
    finalAnswer.add(res.status === 201);
  }

  check(res, {
    'answered 201 or 202': (r) => r.status === 201 || r.status === 202,
    'no full card number': (r) => !String(r.body).includes(TEST_PAN),
  });
}
