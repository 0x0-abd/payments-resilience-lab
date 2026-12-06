---
tags: [learning, api, payments]
related: "[[API architecture]]"
---

# IDs and keys

Every identifier `payments-api` uses: who creates it, what it identifies, where it's stored, and how they link up. Also the two checks behind them: UUIDs and the Luhn checksum. Design context: [[API architecture]].

---

## The four IDs at a glance

| ID | Created by | Identifies | Lives for | Stored in | Phase |
|---|---|---|---|---|---|
| **Request ID** (`x-request-id`) | our middleware, or the caller | **one HTTP attempt** | seconds | logs only (span field `request_id`), response header | 1 |
| **Idempotency key** (`Idempotency-Key`) | **the client** | **one payment intent**, the same on every retry | as long as retries can happen | `payments.idempotency_key` (unique) | 1 |
| **Payment ID** (`id`) | **our API** | **the payment record** | forever | `payments.id` (primary key), API responses, logs | 1 |
| **Acquirer ref** (`acquirer_ref`) | the acquirer | the acquirer's record of the charge | forever | `payments.acquirer_ref` | 2 |

Each answers a different question:
- **Request ID:** "what happened during *this* attempt?" (debugging, Loki search)
- **Idempotency key:** "has the client already asked for this payment?" (no double charges)
- **Payment ID:** "which payment is this?" (lookups, refunds, reconciliation, the acquirer's idempotency key)
- **Acquirer ref:** "which charge is this at the acquirer?" (disputes, settlement matching)

### Example: one payment, three attempts

The client's network drops twice, so it sends the same payment three times:

```
attempt 1: x-request-id=aaa  Idempotency-Key=order-77  → creates payment p-123, response lost
attempt 2: x-request-id=bbb  Idempotency-Key=order-77  → replay of p-123, client times out
attempt 3: x-request-id=ccc  Idempotency-Key=order-77  → replay of p-123, 201 received
```

That gives **3 request IDs, 1 idempotency key, 1 payment ID**, and the card is charged once.

---

## Request ID

- **Code:** `lib.rs`.
  - `SetRequestIdLayer` keeps an incoming `x-request-id`, or generates a UUID v4 (`MakeRequestUuid`).
  - `PropagateRequestIdLayer` copies it onto the response.
  - `telemetry::make_span` puts it into the request's span, so **every log line written while handling that request carries `request_id`**.
- **Purpose:** log correlation. Searching Loki for one `request_id` shows everything that happened in that attempt. From Phase 2 the API also sends it to the mock acquirer as `x-request-id`, so the search spans both services. This replaces distributed tracing (OpenTelemetry was dropped, see [[API architecture]]).
- **Not stored in the database.** It identifies an attempt, not a payment.
- **No formal standard:** `x-request-id` is a convention (Heroku, nginx `$request_id`, Envoy). The standard for passing IDs between services is W3C Trace Context (`traceparent`), used by OpenTelemetry.

**Caveat: the caller's value is trusted.** A client can send any `x-request-id`, including the same value on every request. That's harmless here:
- it only affects log searches;
- the JSON logger escapes the value, so it can't forge log lines;
- hyper's header size limit bounds its length.

A stricter setup trusts the header only from our own proxy, or always generates our own ID and logs the caller's separately.

---

## Idempotency key

### What it's for

A client that gets no response can't tell whether the payment happened. The safe thing is to retry, but a plain retry could charge the card twice. The idempotency key makes retries safe: **the client sends the same key on every retry of one payment, and the server creates at most one payment per key.** If the key was seen before, the server returns the stored result and does nothing else.

### Who guarantees uniqueness?

Two separate guarantees, owned by different sides:

| Guarantee | Owner | How |
|---|---|---|
| **A new payment gets a new key** | **the client** | generate a UUID v4 (or a key from its own order ID) when it *decides* to pay, store it with the order, reuse it on every retry |
| **One key never creates two payments** | **the server** | the check and insert are atomic: one lock in `MemoryRepo::insert_or_get` (Phase 1), a `UNIQUE` constraint on `payments.idempotency_key` (Phase 2) |

**The server can't make client keys unique; it can only refuse to create a second payment for a key it has seen.** That's the guarantee that matters for money: whatever the client does, a key maps to at most one payment.

The atomic check matters under concurrency. Two retries can arrive at the same moment. If "is this key known?" and "insert" were separate steps, both could see "unknown" and both insert. With Postgres, the second insert fails on the unique constraint, and the API re-reads and returns the stored payment (see the sequence in [[API architecture]] §4).

### What goes wrong when the client gets it wrong

| Client mistake | Effect | Our protection |
|---|---|---|
| **New key on every retry** | each retry is a new payment: **double charge** | none at the key level. Possible later: flag same `card_hmac` + amount within a few minutes as a suspected duplicate. That's one reason the design stores `card_hmac` |
| **Same key for two different payments** | the second payment silently returns the first | proposed: store a hash of the request body; same key + different body → **422** (open proposal in [[API architecture]]) |
| **Key generated per HTTP attempt, not per payment** | same as "new key on every retry" | documentation: "one key per payment intent" |

### Collisions between clients

Our API has one implicit client, so keys are unique across the whole table. **A real payment API scopes keys per merchant:** `UNIQUE (merchant_id, idempotency_key)`. Otherwise two merchants who both pick `order-1` would collide, and one would get the other's payment back. That would be a data leak as well as a bug. With UUID v4 keys a collision is practically impossible, but the server shouldn't rely on clients choosing well.

### How long keys are kept

Real APIs expire keys, e.g. after 24 hours, because retries only happen within minutes or hours. We keep them as long as the payment row exists. That's simpler, and fine at this scale.

---

## Payment ID

- **Code:** `routes/payments.rs`, `create`: `id: Uuid::new_v4()`. It's created by the server, never by the client, so the client can't pick or guess another payment's ID.
- **Returned** in the 201 response, and used in `GET /v1/payments/{id}` and refunds.
- **Sent to the acquirer as *its* idempotency key** (Phase 2). Our retries to the acquirer then can't cause a second charge, and Phase 6 reconciliation looks the payment up at the acquirer by this ID.

### How the IDs link together

```
                    ┌──────────────── payments row (DB) ───────────────┐
Idempotency-Key ──► │ idempotency_key (UNIQUE) ──► id ──► acquirer_ref │
                    └─────────────────────────────┬────────────────────┘
                                                  │ payment_id in log fields
request_id (logs) ◄── same log line ──────────────┘
```

- **Idempotency key → payment ID:** in the database. The row stores both, and the unique index makes the lookup fast. In Phase 1, `MemoryRepo` keeps a `by_idempotency_key` map instead.
- **Payment ID → request IDs:** in the logs. The "payment created" and "idempotent replay" lines contain both `payment_id` (event field) and `request_id` (span field). So in Loki, searching `payment_id="p-123"` lists every attempt and its request ID, and searching a `request_id` shows which payment it touched.
- **Request ID is not in the database.** Optional Phase 2 addition: a `created_request_id` column, recording the request that created the payment, so you can go from a DB row straight to its logs.
- **Possible log addition:** include the idempotency key in those log lines, so support can search by the key a merchant quotes. Caution: it's client-chosen text, so a careless client could put personal data in it.

---

## UUIDs: v4 now, v7 for payment IDs

A **UUID** is a 128-bit ID, written as 32 hex digits: `296b78fd-e0f3-469d-9e3c-d0df6f5a2feb`. The standard is **RFC 9562** (2024, replaced RFC 4122). The digit after the second dash is the version (`4` above).

### v4: random

122 random bits; the other 6 encode the version and variant.

**Collision odds** (birthday problem, p ≈ n² / 2¹²³):

| IDs generated | Chance any two match |
|---|---|
| 1 billion (10⁹) | ~1 in 10¹⁹ |
| 1 trillion (10¹²) | ~1 in 10¹³ |
| 2.7 × 10¹⁸ | 50% |

A large payment platform makes around 10⁹ payments a year, so collisions aren't a practical concern. **No central counter is needed:** every pod generates IDs independently. For payment IDs, the database's primary key would reject a duplicate anyway.

### v7: time-ordered

The first 48 bits are a Unix timestamp in milliseconds; the remaining 74 bits are random. IDs sort roughly by creation time.

**Benefit: database index performance.** Postgres stores the primary key in a B-tree index, sorted by key.
- **v4 keys** land at random places in the tree. Each insert touches a random index page, pages split half-full, and the "hot" part of the index is the whole index, so it needs more memory and causes more writes (including WAL, which also means bigger backups).
- **v7 keys** always go at the end, like an auto-increment number. Inserts touch the same few pages, the index stays compact, and recent payments are next to each other, which helps queries like reconciliation's "pending payments from the last N minutes".

At our scale you won't measure the difference; at millions of rows per day it matters.

**Caveats:**
- **It reveals the creation time.** Anyone who sees a payment ID can read when it was created. Usually harmless (the response contains a timestamp anyway), but some teams avoid putting it in public URLs.
- **Fewer random bits** (74 instead of 122). They are still unguessable, and collisions only matter between IDs created in the same millisecond, so it's still not a practical concern.
- **The clock matters:** IDs sort by each pod's clock, so clock skew between pods makes the order only approximate. It's fine for indexing; don't use it as an exact event order.
- **Native Postgres support:** `uuidv7()` is built in from PostgreSQL 18. In Rust: `Uuid::now_v7()` with the `uuid` crate's `v7` feature.

**Decided (2026-12-06):** keep v4 for request IDs (order is irrelevant, and they're never indexed). **Use v7 for payment IDs from Phase 2**, when they become the Postgres primary key.

---

## Luhn checksum (card numbers)

Every card number's **last digit is a check digit**, chosen so that the calculation below gives a multiple of 10. Standard: **ISO/IEC 7812-1**, Annex B.

**Purpose:** catching typing mistakes before a request goes anywhere. It detects **every single-digit error** and **most swaps of two neighbouring digits**. **It's not security:** anyone can compute a valid check digit, and a valid Luhn number is not proof that the card exists.

### The rule

Starting from the **rightmost** digit:
1. Leave the 1st, 3rd, 5th, … digits as they are (the check digit is the 1st).
2. Double the 2nd, 4th, 6th, … digits. If the result is over 9, subtract 9 (7 → 14 → 5), which equals adding its two digits (1 + 4).
3. Add everything up. **Valid if the total is a multiple of 10.**

### Worked example: `4111111111111111`

```
digit, from right:  1  1  1  1  1  1  1  1  1  1  1  1  1  1  1  4
position (i):       0  1  2  3  4  5  6  7  8  9 10 11 12 13 14 15
doubled?            -  ×2 -  ×2 -  ×2 -  ×2 -  ×2 -  ×2 -  ×2 -  ×2
value:              1  2  1  2  1  2  1  2  1  2  1  2  1  2  1  8
```

Sum = 8 × 1 + 7 × 2 + 8 = **30** → valid.

`4111111111111112` changes only the check digit: sum **31** → invalid. The tests use it as the "looks real but isn't" number.

### In the code

`app/src/domain.rs`:
- `CardNumber::parse` requires 12–19 digits, only digits, and `luhn_valid`.
- `luhn_valid` implements the rule:

```rust
digits.bytes()                // ASCII bytes: '4' is byte 52
    .rev()                    // rightmost digit first
    .enumerate()              // (position, byte), position from 0
    .map(|(i, b)| {
        let d = u32::from(b - b'0');   // '7' (55) - '0' (48) = 7
        match (i % 2, d * 2) {
            (1, doubled) if doubled > 9 => doubled - 9,  // odd position, over 9
            (1, doubled) => doubled,                     // odd position
            _ => d,                                      // even position: as is
        }
    })
    .sum();                   // valid if sum.is_multiple_of(10)
```

`b - b'0'` is safe because `parse` checks that every character is a digit first.

**Where it runs:** while the JSON body is parsed, so an invalid number is rejected with **422** before the handler runs. The error message never repeats the number.

### Test card numbers

Standard test numbers that pass Luhn and are never real cards: `4111111111111111` (Visa), `5555555555554444` (Mastercard), `378282246310005` (Amex, 15 digits). The unit tests in `domain.rs` use these.

---

## Interview lines

- "Request IDs identify an attempt, idempotency keys identify an intent, payment IDs identify the record. A retried payment has several of the first, one of the others."
- "The client owns key uniqueness; the server owns at-most-once: a unique constraint makes 'one key, one payment' hold even under concurrent retries. In a multi-tenant API the constraint is per merchant."
- "Our payment ID doubles as the acquirer's idempotency key, so our own retries to the acquirer can't double-charge either."
- "UUID v7 for primary keys: time-ordered inserts keep the B-tree compact. The trade-off is that the ID leaks its creation time."
- "Luhn catches typos, not fraud: it's validation, not security."
