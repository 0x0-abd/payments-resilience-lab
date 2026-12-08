//! One error type for handlers, turned into an HTTP status and a JSON body.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug)]
pub enum AppError {
    BadRequest(&'static str),
    Unprocessable(&'static str),
    /// The JSON body couldn't be read. Keeps the status axum chose (400, 415, 422)
    /// but never its message: serde errors quote the input, which may be a PAN.
    InvalidBody(StatusCode),
    NotFound,
    /// A dependency we can't work without is down (Vault): try again later.
    /// Nothing was stored, so a retry with the same Idempotency-Key is safe.
    Unavailable,
    /// Something on our side failed (e.g. the database). Details go to the
    /// logs, never to the client.
    Internal,
}

/// Lets handlers use `?` on database calls.
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        Self::Internal
    }
}

/// Card numbers are never stored unencrypted: no Vault, no payment.
impl From<crate::vault::VaultError> for AppError {
    fn from(e: crate::vault::VaultError) -> Self {
        tracing::error!(error = %e, "card encryption unavailable");
        Self::Unavailable
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Unprocessable(m) => (StatusCode::UNPROCESSABLE_ENTITY, m),
            Self::InvalidBody(status) => (
                status,
                "invalid body: expected JSON with amount_minor (positive integer), \
                 currency (3-letter ISO 4217 code) and card_number (string of 12-19 digits)",
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "not found"),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily unavailable, retry with the same Idempotency-Key",
            ),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}
