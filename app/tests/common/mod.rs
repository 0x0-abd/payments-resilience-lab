//! Helpers shared by the integration tests.
#![allow(dead_code)] // each test binary uses a different subset

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use payments_api::{
    AppState, acquirer::AcquirerClient, repo::PgRepo, telemetry, vault::VaultClient,
};
use serde_json::json;
use tower::ServiceExt;

pub const TEST_PAN: &str = "4111111111111111";

/// The throwaway test database started by `make test-db`. Override with
/// TEST_DATABASE_URL (CI in Phase 3 will use a service container).
const DEFAULT_TEST_DATABASE_URL: &str = "postgres://postgres:test@127.0.0.1:55432/postgres";

/// Added to every idempotency key, so runs don't collide: the test database
/// keeps its rows between runs. Within one run, the same key still collides
/// on purpose (that's what the idempotency tests check).
static RUN_ID: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().simple().to_string());

pub fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned())
}

pub async fn test_repo() -> PgRepo {
    // No TLS: the test container has none. Production uses `require`.
    PgRepo::connect(
        &test_database_url(),
        sqlx::postgres::PgSslMode::Disable,
        None,
        5,
    )
    .await
    .expect("connect to the test database; start it with `make test-db`")
}

/// Per-attempt acquirer timeout in tests: short, so timeout tests are quick.
pub const ACQUIRER_TIMEOUT: Duration = Duration::from_millis(200);
pub const ACQUIRER_RETRIES: u32 = 2;

/// How the fake acquirer answers.
#[derive(Clone, Copy, Debug)]
pub enum Behaviour {
    Approve,
    Decline,
    /// 503 on every attempt.
    Fail,
    /// Never answers in time.
    Hang,
}

/// A stand-in acquirer on a random local port, so tests need no cluster.
/// Records the headers of every call it receives.
#[derive(Clone)]
pub struct FakeAcquirer {
    pub behaviour: Arc<Mutex<Behaviour>>,
    /// (Idempotency-Key, x-request-id) of every call, in order.
    pub calls: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeAcquirer {
    pub fn set(&self, behaviour: Behaviour) {
        *self.behaviour.lock().unwrap() = behaviour;
    }

    pub fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }

    async fn start(behaviour: Behaviour) -> (Self, String) {
        let fake = Self {
            behaviour: Arc::new(Mutex::new(behaviour)),
            calls: Arc::default(),
        };
        let handler_fake = fake.clone();
        let router = Router::new().route(
            "/authorize",
            post(move |headers: HeaderMap| {
                let fake = handler_fake.clone();
                async move { fake.answer(&headers).await }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (fake, url)
    }

    async fn answer(&self, headers: &HeaderMap) -> Response {
        let header = |name| {
            headers
                .get(name)
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default()
        };
        self.calls
            .lock()
            .unwrap()
            .push((header("idempotency-key"), header("x-request-id")));
        let behaviour = *self.behaviour.lock().unwrap();
        match behaviour {
            Behaviour::Approve => {
                axum::Json(json!({ "status": "approved", "acquirer_ref": "acq_test" }))
                    .into_response()
            }
            Behaviour::Decline => {
                axum::Json(json!({ "status": "declined", "acquirer_ref": "acq_test" }))
                    .into_response()
            }
            Behaviour::Fail => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            Behaviour::Hang => {
                tokio::time::sleep(Duration::from_secs(5)).await;
                StatusCode::OK.into_response()
            }
        }
    }
}

/// A stand-in Vault on a random local port (plain HTTP): Kubernetes login
/// and transit encrypt/hmac, with fake but well-formed answers. The real
/// Vault, its policies and TLS are tested by `make e2e` on the cluster.
#[derive(Clone, Default)]
pub struct FakeVault {
    pub sealed: Arc<AtomicBool>,
    /// Tokens handed out and still valid. Clear to simulate a revoked token.
    pub tokens: Arc<Mutex<Vec<String>>>,
    pub logins: Arc<Mutex<u32>>,
    /// Request bodies of every transit call, in order.
    pub transit_calls: Arc<Mutex<Vec<serde_json::Value>>>,
}

pub const FAKE_JWT: &str = "fake-service-account-token";

impl FakeVault {
    pub fn logins(&self) -> u32 {
        *self.logins.lock().unwrap()
    }

    async fn start() -> (Self, String) {
        use axum::extract::Path;
        use serde_json::Value;
        let fake = Self::default();
        let (login, transit) = (fake.clone(), fake.clone());
        let router = Router::new()
            .route(
                "/v1/auth/kubernetes/login",
                post(move |axum::Json(body): axum::Json<Value>| {
                    let fake = login.clone();
                    async move {
                        if fake.sealed.load(std::sync::atomic::Ordering::Relaxed) {
                            return StatusCode::SERVICE_UNAVAILABLE.into_response();
                        }
                        if body["role"] != "payments-api" || body["jwt"] != FAKE_JWT {
                            return StatusCode::FORBIDDEN.into_response();
                        }
                        let mut logins = fake.logins.lock().unwrap();
                        *logins += 1;
                        let token = format!("fake-token-{logins}");
                        fake.tokens.lock().unwrap().push(token.clone());
                        axum::Json(
                            json!({ "auth": { "client_token": token, "lease_duration": 900 } }),
                        )
                        .into_response()
                    }
                }),
            )
            .route(
                "/v1/transit/{op}/card-pan",
                post(
                    move |Path(op): Path<String>,
                          headers: HeaderMap,
                          axum::Json(body): axum::Json<Value>| {
                        let fake = transit.clone();
                        async move {
                            if fake.sealed.load(std::sync::atomic::Ordering::Relaxed) {
                                return StatusCode::SERVICE_UNAVAILABLE.into_response();
                            }
                            let token = headers.get("x-vault-token").and_then(|v| v.to_str().ok());
                            if !fake
                                .tokens
                                .lock()
                                .unwrap()
                                .iter()
                                .any(|t| Some(t.as_str()) == token)
                            {
                                return StatusCode::FORBIDDEN.into_response();
                            }
                            fake.transit_calls.lock().unwrap().push(body);
                            let field = if op == "encrypt" {
                                "ciphertext"
                            } else {
                                "hmac"
                            };
                            axum::Json(json!({ "data": { field: format!("vault:v1:fake-{op}") } }))
                                .into_response()
                        }
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (fake, url)
    }
}

/// The service-account token file the API reads at login.
fn fake_jwt_file() -> std::path::PathBuf {
    static FILE: LazyLock<std::path::PathBuf> = LazyLock::new(|| {
        let path = std::env::temp_dir().join(format!("payments-api-test-jwt-{}", *RUN_ID));
        std::fs::write(&path, FAKE_JWT).unwrap();
        path
    });
    FILE.clone()
}

/// The API wired to a fake acquirer that approves everything.
pub async fn app() -> (Router, AppState, FakeAcquirer) {
    let (app, state, acquirer, _) = app_with_vault().await;
    (app, state, acquirer)
}

/// Same, plus the fake Vault, for the tests that inspect or break it.
pub async fn app_with_vault() -> (Router, AppState, FakeAcquirer, FakeVault) {
    let (acquirer, url) = FakeAcquirer::start(Behaviour::Approve).await;
    let (vault, vault_url) = FakeVault::start().await;
    let state = AppState {
        repo: test_repo().await,
        acquirer: AcquirerClient::new(&url, ACQUIRER_TIMEOUT, ACQUIRER_RETRIES),
        vault: VaultClient::new(&vault_url, "payments-api", fake_jwt_file(), None).unwrap(),
        metrics: telemetry::metrics_handle(),
        shutting_down: Arc::new(AtomicBool::new(false)),
    };
    (
        payments_api::router(state.clone(), Duration::from_secs(10)),
        state,
        acquirer,
        vault,
    )
}

pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Option<String>, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let replayed = res
        .headers()
        .get("idempotent-replayed")
        .map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, replayed, String::from_utf8(body.to_vec()).unwrap())
}

pub fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

pub fn create(key: Option<&str>, body: &str) -> Request<Body> {
    let mut req = Request::post("/v1/payments").header("content-type", "application/json");
    if let Some(key) = key {
        req = req.header("idempotency-key", format!("{key}-{}", *RUN_ID));
    }
    req.body(Body::from(body.to_owned())).unwrap()
}

pub fn valid_body() -> String {
    json!({ "amount_minor": 1999, "currency": "EUR", "card_number": TEST_PAN }).to_string()
}
