//! Payment storage in PostgreSQL. All SQL lives in this file.
//!
//! Queries are checked when they run, not at compile time (no `query!` macros),
//! so building needs no database. The integration tests run every query
//! against a real Postgres.

use std::str::FromStr;
use std::time::Duration;

use serde::Serialize;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgSslMode};
use uuid::Uuid;

use crate::domain::{Currency, PaymentStatus};
use crate::vault::EncryptedCard;

/// What we return. No card number: only the last four digits. The encrypted
/// card (`EncryptedCard`) is written once, at insert, and never read back.
#[derive(Clone, Debug, Serialize)]
pub struct Payment {
    pub id: Uuid,
    pub amount_minor: i64,
    pub currency: Currency,
    pub card_last4: String,
    pub status: PaymentStatus,
    /// The acquirer's reference, once it has answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acquirer_ref: Option<String>,
}

pub enum Inserted {
    New(Payment),
    /// The idempotency key was already used: this is the stored payment.
    Existing(Payment),
}

/// A connection pool: a few open connections shared by all requests, instead
/// of opening a new one per request (slow, and Postgres allows only ~100).
#[derive(Clone)]
pub struct PgRepo {
    pool: PgPool,
}

/// The columns every query returns, written once. `concat!` builds the full
/// SQL at compile time, so it stays a fixed string (sqlx refuses SQL built at
/// runtime unless you explicitly assert it's safe: a guard against injection).
macro_rules! columns {
    () => {
        "id, amount_minor, currency, card_last4, status, acquirer_ref"
    };
}

impl PgRepo {
    /// Opens the pool and applies any migrations not yet applied. Several pods
    /// starting at once is safe: sqlx takes a database lock while migrating.
    pub async fn connect(
        url: &str,
        ssl_mode: PgSslMode,
        ssl_root_cert: Option<&std::path::Path>,
        max_connections: u32,
    ) -> Result<Self, sqlx::Error> {
        let mut options = PgConnectOptions::from_str(url)?.ssl_mode(ssl_mode);
        if let Some(ca) = ssl_root_cert {
            options = options.ssl_root_cert(ca);
        }
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            // A request waiting longer than this for a free connection fails
            // instead of hanging: a full pool shows up as errors, not silence.
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options)
            .await?;
        sqlx::migrate!().run(&pool).await?;
        Ok(Self { pool })
    }

    /// Readiness check: can we run a query right now?
    pub async fn ping(&self) -> Result<(), sqlx::Error> {
        sqlx::query("SELECT 1")
            .execute(&self.pool)
            .await
            .map(|_| ())
    }

    /// Inserts the payment with its encrypted card unless `key` was used
    /// before; then returns the stored one. The UNIQUE constraint decides, so this is safe under concurrency:
    /// of two simultaneous inserts with the same key, exactly one wins.
    pub async fn insert_or_get(
        &self,
        key: &str,
        payment: Payment,
        card: &EncryptedCard,
    ) -> Result<Inserted, sqlx::Error> {
        let inserted: Option<PaymentRow> = sqlx::query_as(concat!(
            "INSERT INTO payments (id, idempotency_key, amount_minor, currency, card_last4, status, acquirer_ref, ",
            "card_ciphertext, card_hmac) ",
            "VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ",
            "ON CONFLICT (idempotency_key) DO NOTHING ",
            "RETURNING ",
            columns!()
        ))
        .bind(payment.id)
        .bind(key)
        .bind(payment.amount_minor)
        .bind(payment.currency.as_str())
        .bind(&payment.card_last4)
        .bind(payment.status.as_str())
        .bind(&payment.acquirer_ref)
        .bind(&card.ciphertext)
        .bind(&card.hmac)
        .fetch_optional(&self.pool)
        .await?;

        match inserted {
            Some(row) => Ok(Inserted::New(row.try_into()?)),
            None => {
                let row: PaymentRow = sqlx::query_as(concat!(
                    "SELECT ",
                    columns!(),
                    " FROM payments WHERE idempotency_key = $1"
                ))
                .bind(key)
                .fetch_one(&self.pool)
                .await?;
                Ok(Inserted::Existing(row.try_into()?))
            }
        }
    }

    /// Records the acquirer's answer, but only while the payment is still
    /// `pending` (`AND status = 'pending'`): a late answer can never overwrite
    /// one already settled. Matters in Phase 6, when the API and the
    /// reconciliation job can race. Returns the payment as stored afterwards.
    pub async fn settle(
        &self,
        id: Uuid,
        status: PaymentStatus,
        acquirer_ref: Option<String>,
    ) -> Result<Option<Payment>, sqlx::Error> {
        let updated: Option<PaymentRow> = sqlx::query_as(concat!(
            "UPDATE payments SET status = $2, acquirer_ref = $3, updated_at = now() ",
            "WHERE id = $1 AND status = 'pending' ",
            "RETURNING ",
            columns!()
        ))
        .bind(id)
        .bind(status.as_str())
        .bind(acquirer_ref)
        .fetch_optional(&self.pool)
        .await?;

        match updated {
            Some(row) => Ok(Some(row.try_into()?)),
            None => self.get(id).await,
        }
    }

    pub async fn get(&self, id: Uuid) -> Result<Option<Payment>, sqlx::Error> {
        let row: Option<PaymentRow> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM payments WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(Payment::try_from).transpose()
    }

    /// Closes all connections cleanly (on shutdown).
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

/// A row as Postgres returns it. Text columns are turned back into our
/// validated types in `try_from`, so a bad value in the database is an error,
/// never a silently invalid `Payment`.
#[derive(sqlx::FromRow)]
struct PaymentRow {
    id: Uuid,
    amount_minor: i64,
    currency: String,
    card_last4: String,
    status: String,
    acquirer_ref: Option<String>,
}

impl TryFrom<PaymentRow> for Payment {
    type Error = sqlx::Error;

    fn try_from(row: PaymentRow) -> Result<Self, Self::Error> {
        let bad =
            |what: &str| sqlx::Error::Decode(format!("invalid {what} in payments row").into());
        Ok(Payment {
            id: row.id,
            amount_minor: row.amount_minor,
            currency: Currency::parse(&row.currency).ok_or_else(|| bad("currency"))?,
            card_last4: row.card_last4,
            status: PaymentStatus::parse(&row.status).ok_or_else(|| bad("status"))?,
            acquirer_ref: row.acquirer_ref,
        })
    }
}
