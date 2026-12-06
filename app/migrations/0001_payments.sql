-- Payments table. Applied by the API at startup (sqlx migrations): each file
-- runs once, in order, and is recorded in the _sqlx_migrations table.
-- Never edit a file that has been applied; add a new one instead.

CREATE TABLE payments (
    -- UUID v7: starts with a timestamp, so new rows land at the end of the
    -- primary-key index instead of at random places (see IDs and keys note).
    id              uuid        PRIMARY KEY,

    -- One payment per key, enforced by the database itself: two concurrent
    -- requests with the same key can't both insert.
    idempotency_key text        NOT NULL UNIQUE
                                CHECK (length(idempotency_key) BETWEEN 1 AND 255),

    -- Integer minor units (cents), never floating point.
    amount_minor    bigint      NOT NULL CHECK (amount_minor > 0),
    currency        char(3)     NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),

    -- Never the full card number. (Phase 4 adds encrypted card data.)
    card_last4      char(4)     NOT NULL CHECK (card_last4 ~ '^[0-9]{4}$'),

    status          text        NOT NULL
                                CHECK (status IN ('pending', 'authorized', 'declined', 'failed')),
    acquirer_ref    text,

    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

-- For Phase 6 reconciliation ("pending for more than 5 minutes"). A partial
-- index: only pending rows are in it, so it stays tiny.
CREATE INDEX payments_pending_created_at ON payments (created_at) WHERE status = 'pending';
