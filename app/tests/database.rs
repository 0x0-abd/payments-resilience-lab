//! Behaviour that depends on PostgreSQL itself: constraints and conditional
//! updates. Needs the test database (`make test-db`).

mod common;

use common::{app, create, send, test_repo, valid_body};
use payments_api::domain::{Currency, PaymentStatus};
use payments_api::repo::{Inserted, Payment};
use payments_api::vault::EncryptedCard;
use serde_json::Value;
use uuid::Uuid;

/// Ten identical requests at the same moment (a client retrying aggressively):
/// the UNIQUE constraint lets exactly one create the payment, and the acquirer
/// is called exactly once. Before Postgres, a lock in memory did this.
#[tokio::test]
async fn concurrent_duplicates_create_one_payment() {
    let (app, _, acquirer) = app().await;
    let requests = (0..10).map(|_| {
        let app = app.clone();
        async move { send(&app, create(Some("concurrent-1"), &valid_body())).await }
    });
    let responses = futures_join_all(requests).await;

    let ids: Vec<String> = responses
        .iter()
        .map(|(_, _, body)| {
            serde_json::from_str::<Value>(body).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(
        ids.iter().all(|id| id == &ids[0]),
        "all ten got the same payment: {ids:?}"
    );
    assert_eq!(acquirer.calls().len(), 1, "the acquirer was asked once");
}

/// Once settled, a payment can't be changed by a late answer.
#[tokio::test]
async fn settled_payment_is_not_overwritten() {
    let repo = test_repo().await;
    let payment = Payment {
        id: Uuid::now_v7(),
        amount_minor: 1999,
        currency: Currency::parse("EUR").unwrap(),
        card_last4: "1111".to_owned(),
        status: PaymentStatus::Pending,
        acquirer_ref: None,
    };
    let key = Uuid::new_v4().to_string();
    assert!(matches!(
        repo.insert_or_get(&key, payment.clone(), &encrypted_card())
            .await
            .unwrap(),
        Inserted::New(_)
    ));

    let first = repo
        .settle(payment.id, PaymentStatus::Authorized, Some("acq_1".into()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.status, PaymentStatus::Authorized);

    let late = repo
        .settle(payment.id, PaymentStatus::Declined, Some("acq_2".into()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        late.status,
        PaymentStatus::Authorized,
        "late answer ignored"
    );
    assert_eq!(late.acquirer_ref.as_deref(), Some("acq_1"));
}

/// Payment IDs are UUID v7: they sort in creation order.
#[tokio::test]
async fn payment_ids_are_time_ordered() {
    let (app, _, _) = app().await;
    let (_, _, first) = send(&app, create(Some("order-1"), &valid_body())).await;
    let (_, _, second) = send(&app, create(Some("order-2"), &valid_body())).await;
    let id = |body: &str| {
        Uuid::parse_str(
            serde_json::from_str::<Value>(body).unwrap()["id"]
                .as_str()
                .unwrap(),
        )
        .unwrap()
    };
    assert_eq!(id(&first).get_version_num(), 7);
    assert!(id(&first) < id(&second));
}

/// Runs futures concurrently and collects their results (a tiny stand-in for
/// `futures::future::join_all`, to avoid another dependency).
async fn futures_join_all<F: std::future::Future + Send + 'static>(
    futures: impl Iterator<Item = F>,
) -> Vec<F::Output>
where
    F::Output: Send + 'static,
{
    let handles: Vec<_> = futures.map(tokio::spawn).collect();
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

fn encrypted_card() -> EncryptedCard {
    EncryptedCard {
        ciphertext: "vault:v1:test".to_owned(),
        hmac: "vault:v1:test".to_owned(),
    }
}
