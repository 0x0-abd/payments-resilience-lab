//! PCI-DSS check: no full card number in logs or responses.
//!
//! Kept in its own test binary on purpose. It captures logs with a per-test
//! subscriber, and tracing caches "nobody is listening" per log statement when
//! other tests run in parallel threads without one. Alone in its own process,
//! the capture is reliable.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::{TEST_PAN, app, create, send, valid_body};
use serde_json::json;

/// PCI-DSS: a full card number must never appear in logs or responses,
/// including in error messages for bad input.
#[tokio::test]
async fn card_numbers_never_appear_in_logs_or_responses() {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_current_span(true)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || SharedBuf(writer.clone()))
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let (app, _, _) = app().await;
    let bad_luhn = "4111111111111112";
    let bodies = [
        valid_body(),
        // Wrong JSON type: serde's own error would quote the number back.
        json!({ "amount_minor": 1999, "currency": "EUR", "card_number": 4111111111111111u64 })
            .to_string(),
        // PAN in the wrong field.
        json!({ "amount_minor": TEST_PAN, "currency": "EUR", "card_number": TEST_PAN }).to_string(),
        json!({ "amount_minor": 1999, "currency": "EUR", "card_number": bad_luhn }).to_string(),
    ];

    let mut responses = String::new();
    for (i, body) in bodies.iter().enumerate() {
        let (_, _, res) = send(&app, create(Some(&format!("pan-{i}")), body)).await;
        responses.push_str(&res);
    }

    let logs = String::from_utf8(logs.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("****1111"),
        "expected the masked card in the logs:\n{logs}"
    );
    for pan in [TEST_PAN, bad_luhn] {
        assert!(!logs.contains(pan), "card number found in logs:\n{logs}");
        assert!(
            !responses.contains(pan),
            "card number found in responses:\n{responses}"
        );
    }
}

/// Collects log output in memory.
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
