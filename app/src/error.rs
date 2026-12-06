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
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}
