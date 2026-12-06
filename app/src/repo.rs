//! Payment storage. Phase 1 keeps payments in memory (lost on restart, one pod
//! only). Phase 2 replaces this with PostgreSQL via `sqlx`, keeping the same
//! method names, so the handlers don't change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use uuid::Uuid;

use crate::domain::{Currency, PaymentStatus};

/// What we store and return. No full card number: only the last four digits.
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

#[derive(Clone, Default)]
pub struct MemoryRepo {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    by_id: HashMap<Uuid, Payment>,
    by_idempotency_key: HashMap<String, Uuid>,
}

impl MemoryRepo {
    /// Stores the payment unless `key` was seen before. The check and the insert
    /// happen under one lock, so two concurrent requests with the same key can't
    /// both create a payment. Postgres will do this with a UNIQUE constraint.
    pub fn insert_or_get(&self, key: &str, payment: Payment) -> Inserted {
        let mut inner = self.inner.lock().expect("repo lock poisoned");
        if let Some(id) = inner.by_idempotency_key.get(key) {
            return Inserted::Existing(inner.by_id[id].clone());
        }
        inner.by_idempotency_key.insert(key.to_owned(), payment.id);
        inner.by_id.insert(payment.id, payment.clone());
        Inserted::New(payment)
    }

    /// Records the acquirer's answer, but only while the payment is still
    /// `pending`: a late answer can never overwrite one that is already settled.
    /// (Postgres: `UPDATE ... WHERE id = $1 AND status = 'pending'`. Matters in
    /// Phase 6, when the API and the reconciliation job can race.)
    /// Returns the payment as stored afterwards.
    pub fn settle(
        &self,
        id: Uuid,
        status: PaymentStatus,
        acquirer_ref: Option<String>,
    ) -> Option<Payment> {
        let mut inner = self.inner.lock().expect("repo lock poisoned");
        let payment = inner.by_id.get_mut(&id)?;
        if payment.status == PaymentStatus::Pending {
            payment.status = status;
            payment.acquirer_ref = acquirer_ref;
        }
        Some(payment.clone())
    }

    pub fn get(&self, id: Uuid) -> Option<Payment> {
        let inner = self.inner.lock().expect("repo lock poisoned");
        inner.by_id.get(&id).cloned()
    }
}
