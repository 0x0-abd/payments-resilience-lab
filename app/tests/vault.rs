//! Card encryption with the fake Vault from `common`: what is stored, and
//! what happens when Vault is down or our token stops working.

mod common;

use std::sync::atomic::Ordering;

use axum::http::StatusCode;
use base64::Engine;
use common::{TEST_PAN, app_with_vault, create, send, test_database_url, valid_body};
use serde_json::Value;

/// The whole stored row, as JSON text, straight from Postgres.
async fn stored_row(where_clause: &str, value: &str) -> Option<String> {
    let pool = sqlx::PgPool::connect(&test_database_url()).await.unwrap();
    let sql = format!("SELECT row_to_json(p)::text FROM payments p WHERE {where_clause} = $1");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(value)
        .fetch_optional(&pool)
        .await
        .unwrap()
}

/// PCI-DSS Req 3.5: the database holds the card only as Vault ciphertext and
/// HMAC, never the number itself. Only Vault ever receives it.
#[tokio::test]
async fn card_is_stored_only_encrypted() {
    let (app, _, _, vault) = app_with_vault().await;
    let (status, _, body) = send(&app, create(Some("v-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let row = stored_row("id::text", &id).await.unwrap();
    let row_json: Value = serde_json::from_str(&row).unwrap();
    assert_eq!(row_json["card_ciphertext"], "vault:v1:fake-encrypt");
    assert_eq!(row_json["card_hmac"], "vault:v1:fake-hmac");
    assert_eq!(row_json["card_last4"], "1111");
    assert!(!row.contains(TEST_PAN), "card number in the row: {row}");

    // Vault got the number (base64, as its API expects) for encrypt and hmac.
    let sent = base64::engine::general_purpose::STANDARD.encode(TEST_PAN);
    let calls = vault.transit_calls.lock().unwrap().clone();
    assert_eq!(calls[0]["plaintext"], sent);
    assert_eq!(calls[1]["input"], sent);
}

/// No Vault, no payment: 503, nothing stored, the acquirer not asked. The
/// client's retry with the same key then works normally.
#[tokio::test]
async fn vault_down_means_503_and_nothing_stored() {
    let (app, _, acquirer, vault) = app_with_vault().await;
    vault.sealed.store(true, Ordering::Relaxed);

    let request = || create(Some("v-sealed"), &valid_body());
    let (status, _, body) = send(&app, request()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!body.contains(TEST_PAN));
    assert!(acquirer.calls().is_empty(), "acquirer must not be called");

    vault.sealed.store(false, Ordering::Relaxed);
    let (status, replayed, _) = send(&app, request()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(replayed, None, "the first attempt stored nothing");
}

/// One login, then the token is reused. If Vault stops accepting it (revoked,
/// Vault restarted), the API logs in again and the payment still succeeds.
#[tokio::test]
async fn token_is_reused_and_renewed_when_refused() {
    let (app, _, _, vault) = app_with_vault().await;
    send(&app, create(Some("v-t1"), &valid_body())).await;
    send(&app, create(Some("v-t2"), &valid_body())).await;
    assert_eq!(vault.logins(), 1);

    vault.tokens.lock().unwrap().clear();
    let (status, _, _) = send(&app, create(Some("v-t3"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(vault.logins(), 2);
}
