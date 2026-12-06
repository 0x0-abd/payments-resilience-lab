//! How the API handles each acquirer outcome, using the fake acquirer from
//! `common`. See docs/notes/Design/API architecture.md §4.

mod common;

use std::time::Instant;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{ACQUIRER_RETRIES, Behaviour, app, create, get, send, valid_body};
use serde_json::Value;

fn json(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

#[tokio::test]
async fn approved_payment_is_authorized_with_acquirer_ref() {
    let (app, _, _) = app().await;
    let (status, _, body) = send(&app, create(Some("a-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(json(&body)["status"], "authorized");
    assert_eq!(json(&body)["acquirer_ref"], "acq_test");
}

#[tokio::test]
async fn declined_payment_is_declined() {
    let (app, _, acquirer) = app().await;
    acquirer.set(Behaviour::Decline);
    let (status, _, body) = send(&app, create(Some("d-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(json(&body)["status"], "declined");
}

/// Every attempt fails: retried with the SAME idempotency key (our payment ID),
/// then answered 202 pending, never "failed": the card may have been charged.
#[tokio::test]
async fn acquirer_errors_are_retried_then_pending() {
    let (app, _, acquirer) = app().await;
    acquirer.set(Behaviour::Fail);
    let (status, _, body) = send(&app, create(Some("f-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let payment = json(&body);
    assert_eq!(payment["status"], "pending");
    assert!(payment.get("acquirer_ref").is_none());

    let calls = acquirer.calls();
    assert_eq!(calls.len(), 1 + ACQUIRER_RETRIES as usize);
    for (key, _) in &calls {
        assert_eq!(
            key,
            payment["id"].as_str().unwrap(),
            "every attempt uses the payment ID"
        );
    }

    let (_, _, stored) = send(
        &app,
        get(&format!("/v1/payments/{}", payment["id"].as_str().unwrap())),
    )
    .await;
    assert_eq!(json(&stored)["status"], "pending");
}

/// The acquirer never answers: each attempt times out, and the total time is
/// bounded (3 × 200 ms + backoff), far below the 10 s request timeout.
#[tokio::test]
async fn acquirer_timeouts_end_pending_within_the_budget() {
    let (app, state, acquirer) = app().await;
    acquirer.set(Behaviour::Hang);
    let start = Instant::now();
    let (status, _, body) = send(&app, create(Some("t-1"), &valid_body())).await;
    let elapsed = start.elapsed();

    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(json(&body)["status"], "pending");
    assert_eq!(acquirer.calls().len(), 1 + ACQUIRER_RETRIES as usize);
    assert!(
        elapsed < state.acquirer.max_duration() + std::time::Duration::from_millis(500),
        "took {elapsed:?}"
    );
}

/// A client retrying a pending payment gets the same pending payment back,
/// and the acquirer is not called again.
#[tokio::test]
async fn replay_of_pending_payment_does_not_call_acquirer_again() {
    let (app, _, acquirer) = app().await;
    acquirer.set(Behaviour::Fail);
    let (_, _, first) = send(&app, create(Some("r-1"), &valid_body())).await;
    let calls_before = acquirer.calls().len();

    acquirer.set(Behaviour::Approve);
    let (status, replayed, second) = send(&app, create(Some("r-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(replayed.as_deref(), Some("true"));
    assert_eq!(json(&first)["id"], json(&second)["id"]);
    assert_eq!(
        acquirer.calls().len(),
        calls_before,
        "no new acquirer call on replay"
    );
}

/// The caller's request ID reaches the acquirer, so one search finds both sides.
#[tokio::test]
async fn request_id_is_passed_to_the_acquirer() {
    let (app, _, acquirer) = app().await;
    let req = Request::post("/v1/payments")
        .header("content-type", "application/json")
        .header("idempotency-key", uuid::Uuid::new_v4().to_string())
        .header("x-request-id", "trace-me-123")
        .body(Body::from(valid_body()))
        .unwrap();
    send(&app, req).await;
    assert_eq!(acquirer.calls()[0].1, "trace-me-123");
}
