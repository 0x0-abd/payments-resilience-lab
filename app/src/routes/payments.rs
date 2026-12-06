//! `POST /v1/payments` and `GET /v1/payments/{id}`.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::domain::{CardNumber, Currency, PaymentStatus};
use crate::error::AppError;
use crate::repo::{Inserted, Payment};

/// Request body. Currency and card number are validated while parsing.
/// No `Debug` derive is needed: `CardNumber` prints masked anyway.
#[derive(Deserialize)]
pub struct CreatePayment {
    amount_minor: i64,
    currency: Currency,
    card_number: CardNumber,
}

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

    // Phase 1 stub: there is no acquirer yet, so every valid payment is authorized.
    // Phase 2 calls the mock acquirer here; Phase 4 encrypts the card number with Vault.
    let payment = Payment {
        id: Uuid::new_v4(),
        amount_minor: req.amount_minor,
        currency: req.currency,
        card_last4: req.card_number.last4().to_owned(),
        status: PaymentStatus::Authorized,
    };

    match state.repo.insert_or_get(key, payment) {
        Inserted::New(p) => {
            metrics::counter!("payments_total", "status" => p.status.as_str()).increment(1);
            // `card` is logged on purpose: it prints as ****1111, and a test checks that.
            tracing::info!(payment_id = %p.id, card = %req.card_number, status = p.status.as_str(), "payment created");
            Ok((StatusCode::CREATED, Json(p)).into_response())
        }
        // Same key again: return the original result, create nothing.
        // Known gap: a reused key with a *different* body is not detected yet
        // (proposed: store a request hash and answer 422).
        Inserted::Existing(p) => {
            tracing::info!(payment_id = %p.id, "idempotent replay");
            Ok((
                StatusCode::CREATED,
                [("idempotent-replayed", "true")],
                Json(p),
            )
                .into_response())
        }
    }
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Payment>, AppError> {
    state.repo.get(id).map(Json).ok_or(AppError::NotFound)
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
