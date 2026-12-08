//! `POST /v1/payments` and `GET /v1/payments/{id}`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use uuid::Uuid;

use crate::acquirer::Outcome;
use crate::domain::{CardNumber, Currency, PaymentStatus};
use crate::error::AppError;
use crate::repo::{Inserted, Payment};
use crate::{AppState, REQUEST_ID};

/// Request body. Currency and card number are validated while parsing.
/// No `Debug` derive is needed: `CardNumber` prints masked anyway.
#[derive(Deserialize)]
pub struct CreatePayment {
    amount_minor: i64,
    currency: Currency,
    card_number: CardNumber,
}

/// Validate, store as `pending` (or return the stored payment if the
/// idempotency key was seen), ask the acquirer, record its answer.
pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<CreatePayment>, JsonRejection>,
) -> Result<Response, AppError> {
    let key = idempotency_key(&headers)?;
    let Json(req) = body.map_err(|rejection| AppError::InvalidBody(rejection.status()))?;
    if req.amount_minor <= 0 {
        return Err(AppError::Unprocessable(
            "amount_minor must be a positive integer",
        ));
    }

    // Encrypted by Vault before anything is stored. If Vault is down: 503,
    // nothing stored, acquirer not called, so the client's retry with the
    // same key starts cleanly. (A replay also calls Vault: simpler, and cheap.)
    let card = state.vault.protect(&req.card_number).await?;

    // Stored as `pending` BEFORE calling the acquirer: the intent is on record
    // even if we crash mid-call. (Phase 6 reconciliation settles leftovers.)
    let payment = Payment {
        // v7: time-ordered, so inserts go to the end of the primary-key index.
        id: Uuid::now_v7(),
        amount_minor: req.amount_minor,
        currency: req.currency,
        card_last4: req.card_number.last4().to_owned(),
        status: PaymentStatus::Pending,
        acquirer_ref: None,
    };
    let payment = match state.repo.insert_or_get(key, payment, &card).await? {
        Inserted::New(p) => p,
        // Same key again: return what we have (possibly still pending from a
        // request in flight) and call the acquirer no second time.
        // Known gap: a reused key with a *different* body isn't detected (Backlog).
        Inserted::Existing(p) => {
            tracing::info!(payment_id = %p.id, status = p.status.as_str(), "idempotent replay");
            return Ok(respond(p, true));
        }
    };

    // Set by the request-id middleware before this handler runs.
    let request_id = headers
        .get(REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    let (status, acquirer_ref) = match state.acquirer.authorize(&payment, request_id).await {
        Outcome::Approved { acquirer_ref } => (PaymentStatus::Authorized, Some(acquirer_ref)),
        Outcome::Declined { acquirer_ref } => (PaymentStatus::Declined, Some(acquirer_ref)),
        Outcome::Rejected => (PaymentStatus::Failed, None),
        // Unknown is not failed: the card may have been charged. Stay pending.
        Outcome::Unknown => (PaymentStatus::Pending, None),
    };
    let payment = state
        .repo
        .settle(payment.id, status, acquirer_ref)
        .await?
        .unwrap_or(payment);

    metrics::counter!("payments_total", "status" => payment.status.as_str()).increment(1);
    // `card` is logged on purpose: it prints as ****1111, and a test checks that.
    tracing::info!(payment_id = %payment.id, card = %req.card_number, status = payment.status.as_str(), "payment processed");
    Ok(respond(payment, false))
}

/// 201 when the outcome is known (authorized, declined, failed).
/// 202 when it isn't (pending): "accepted, check back with GET".
fn respond(payment: Payment, replayed: bool) -> Response {
    let code = if payment.status == PaymentStatus::Pending {
        StatusCode::ACCEPTED
    } else {
        StatusCode::CREATED
    };
    let mut response = (code, Json(payment)).into_response();
    if replayed {
        response
            .headers_mut()
            .insert("idempotent-replayed", HeaderValue::from_static("true"));
    }
    response
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Payment>, AppError> {
    state
        .repo
        .get(id)
        .await?
        .map(Json)
        .ok_or(AppError::NotFound)
}

/// The client picks a unique key per payment attempt and reuses it on retries.
fn idempotency_key(headers: &HeaderMap) -> Result<&str, AppError> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| (1..=255).contains(&k.len()))
        .ok_or(AppError::BadRequest(
            "Idempotency-Key header is required (1-255 visible ASCII characters)",
        ))
}
