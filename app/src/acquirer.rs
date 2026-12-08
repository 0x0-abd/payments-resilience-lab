//! Client for the card acquirer: the third party that approves or declines.
//! Locally that's the mock acquirer (namespace `acquirer`).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::domain::Currency;
use crate::repo::Payment;

#[derive(Clone)]
pub struct AcquirerClient {
    http: reqwest::Client,
    authorize_url: String,
    /// Per attempt.
    timeout: Duration,
    /// Extra attempts after the first.
    retries: u32,
}

/// What we know after talking to the acquirer.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Approved {
        acquirer_ref: String,
    },
    Declined {
        acquirer_ref: String,
    },
    /// The acquirer refused the request itself (4xx): nothing was charged.
    Rejected,
    /// No definite answer after every attempt. The card may or may not have
    /// been charged, so this is NOT a failure: the payment stays `pending`.
    Unknown,
}

#[derive(Serialize)]
struct AuthorizeBody<'a> {
    amount_minor: i64,
    currency: &'a Currency,
    /// Only the last four digits ever leave this service.
    card_last4: &'a str,
}

#[derive(Deserialize)]
struct AuthorizeResponse {
    status: String,
    acquirer_ref: String,
}

impl AcquirerClient {
    pub fn new(base_url: &str, timeout: Duration, retries: u32) -> Self {
        crate::install_tls_backend();
        let http = reqwest::Client::builder()
            // Fail fast if the acquirer isn't even reachable.
            .connect_timeout(Duration::from_millis(500))
            .build()
            .expect("build HTTP client");
        Self {
            http,
            authorize_url: format!("{}/authorize", base_url.trim_end_matches('/')),
            timeout,
            retries,
        }
    }

    /// Longest `authorize` can take: every attempt times out, plus the pauses
    /// between them. The request timeout must be longer (checked at startup).
    pub fn max_duration(&self) -> Duration {
        self.timeout * (self.retries + 1) + (1..=self.retries).map(backoff).sum::<Duration>()
    }

    /// Asks the acquirer to authorize `payment`, retrying when there's no
    /// definite answer. Retrying is safe because our payment ID is sent as the
    /// acquirer's idempotency key: a repeat can't create a second charge.
    pub async fn authorize(&self, payment: &Payment, request_id: &str) -> Outcome {
        let body = AuthorizeBody {
            amount_minor: payment.amount_minor,
            currency: &payment.currency,
            card_last4: &payment.card_last4,
        };

        for attempt in 0..=self.retries {
            if attempt > 0 {
                tokio::time::sleep(backoff(attempt)).await;
            }
            let start = Instant::now();
            let result = self
                .http
                .post(&self.authorize_url)
                .timeout(self.timeout)
                .header("idempotency-key", payment.id.to_string())
                // Same id in both services' logs: one Loki search shows both sides.
                .header("x-request-id", request_id)
                .json(&body)
                .send()
                .await;
            let (label, outcome) = classify(result).await;

            metrics::counter!("acquirer_requests_total", "outcome" => label).increment(1);
            metrics::histogram!("acquirer_request_duration_seconds", "op" => "authorize")
                .record(start.elapsed().as_secs_f64());

            match outcome {
                Some(outcome) => return outcome,
                None => {
                    tracing::warn!(payment_id = %payment.id, attempt, outcome = label, "no definite answer from acquirer")
                }
            }
        }
        Outcome::Unknown
    }
}

/// Pause before retry n: 100 ms, 200 ms, ... Short, because the caller is
/// waiting; long enough not to hammer an acquirer that is struggling.
fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(100 * u64::from(attempt))
}

/// Turns one attempt into (metrics label, outcome). `None` means "no definite
/// answer": worth retrying, and if it never changes, the outcome is unknown.
async fn classify(result: reqwest::Result<reqwest::Response>) -> (&'static str, Option<Outcome>) {
    let response = match result {
        Ok(response) => response,
        Err(e) if e.is_timeout() => return ("timeout", None),
        Err(e) if e.is_connect() => return ("connect_error", None),
        Err(_) => return ("error", None),
    };
    let status = response.status();
    if status.is_server_error() {
        return ("server_error", None);
    }
    if status.is_client_error() {
        return ("rejected", Some(Outcome::Rejected));
    }
    match response.json::<AuthorizeResponse>().await {
        Ok(r) if r.status == "approved" => (
            "approved",
            Some(Outcome::Approved {
                acquirer_ref: r.acquirer_ref,
            }),
        ),
        Ok(r) if r.status == "declined" => (
            "declined",
            Some(Outcome::Declined {
                acquirer_ref: r.acquirer_ref,
            }),
        ),
        // An answer we can't read is no answer: it might hide a charge.
        _ => ("bad_response", None),
    }
}
