//! Card numbers are encrypted by Vault's transit engine: the key never leaves
//! Vault, and this service may only encrypt and HMAC, never decrypt (Vault
//! policy `payments-api`). See docs/notes/Decisions/Security controls design.md.
//!
//! Login uses the pod's own identity: Kubernetes mounts a short-lived
//! service-account token (audience `vault`), Vault checks it with Kubernetes
//! and returns a Vault token valid for 15 minutes. No secret is configured.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};

use crate::domain::CardNumber;

/// What is stored instead of the card number.
pub struct EncryptedCard {
    /// `vault:v1:...`: AES-256-GCM. Only Vault, for the `card-decrypt` role, can reverse it.
    pub ciphertext: String,
    /// `vault:v1:...`: HMAC-SHA256 with the same key. Same card, same value, so
    /// payments can be matched by card without decrypting anything.
    pub hmac: String,
}

/// Vault couldn't be used (down, sealed, login refused). Never contains card data.
#[derive(Debug)]
pub struct VaultError(String);

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone)]
pub struct VaultClient {
    http: reqwest::Client,
    addr: String,
    role: String,
    /// Re-read at every login: the kubelet replaces the token before it expires.
    jwt_file: PathBuf,
    token: Arc<Mutex<Option<Token>>>,
}

struct Token {
    value: String,
    renew_at: Instant,
}

impl VaultClient {
    /// `ca_pem`: the only CA trusted for Vault's certificate (our internal CA).
    pub fn new(
        addr: &str,
        role: &str,
        jwt_file: PathBuf,
        ca_pem: Option<&[u8]>,
    ) -> Result<Self, String> {
        crate::install_tls_backend();
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_millis(500))
            .timeout(Duration::from_secs(2));
        if let Some(pem) = ca_pem {
            let ca = reqwest::Certificate::from_pem(pem).map_err(|e| format!("Vault CA: {e}"))?;
            builder = builder.tls_certs_only([ca]);
        }
        Ok(Self {
            http: builder.build().map_err(|e| e.to_string())?,
            addr: addr.trim_end_matches('/').to_owned(),
            role: role.to_owned(),
            jwt_file,
            token: Arc::default(),
        })
    }

    /// Encrypts and fingerprints the card number: the only place it leaves this service.
    pub async fn protect(&self, card: &CardNumber) -> Result<EncryptedCard, VaultError> {
        let input = BASE64.encode(card.digits());
        Ok(EncryptedCard {
            ciphertext: self
                .transit("encrypt", json!({ "plaintext": input }), "ciphertext")
                .await?,
            hmac: self
                .transit("hmac", json!({ "input": input }), "hmac")
                .await?,
        })
    }

    async fn transit(
        &self,
        op: &'static str,
        body: Value,
        field: &str,
    ) -> Result<String, VaultError> {
        let start = Instant::now();
        let mut result = self.call(op, &body).await;
        // 403: our token was revoked or expired early (e.g. Vault restarted).
        // Log in again once.
        if matches!(result, Err(Some(403))) {
            *self.token.lock().unwrap() = None;
            result = self.call(op, &body).await;
        }
        let outcome = match &result {
            Ok(_) => "ok".to_owned(),
            Err(Some(code)) => code.to_string(),
            Err(None) => "unreachable".to_owned(),
        };
        metrics::counter!("vault_requests_total", "op" => op, "outcome" => outcome.clone())
            .increment(1);
        metrics::histogram!("vault_request_duration_seconds", "op" => op)
            .record(start.elapsed().as_secs_f64());

        let data = result.map_err(|_| VaultError(format!("transit {op}: {outcome}")))?;
        data["data"][field]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| VaultError(format!("transit {op}: no {field} in the answer")))
    }

    /// One transit call. `Err(Some(status))` for an HTTP error, `Err(None)` when
    /// Vault couldn't be reached or the login failed.
    async fn call(&self, op: &str, body: &Value) -> Result<Value, Option<u16>> {
        let token = self.token().await.map_err(|e| {
            tracing::warn!(error = %e, "Vault login failed");
            None
        })?;
        let response = self
            .http
            .post(format!("{}/v1/transit/{op}/card-pan", self.addr))
            .header("X-Vault-Token", token)
            .json(body)
            .send()
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "Vault unreachable");
                None
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(Some(status.as_u16()));
        }
        response.json().await.map_err(|_| Some(status.as_u16()))
    }

    /// The cached Vault token, or a fresh one from a Kubernetes login.
    async fn token(&self) -> Result<String, VaultError> {
        if let Some(t) = self.token.lock().unwrap().as_ref()
            && Instant::now() < t.renew_at
        {
            return Ok(t.value.clone());
        }
        let jwt = std::fs::read_to_string(&self.jwt_file)
            .map_err(|e| VaultError(format!("reading {}: {e}", self.jwt_file.display())))?;
        let response = self
            .http
            .post(format!("{}/v1/auth/kubernetes/login", self.addr))
            .json(&json!({ "role": self.role, "jwt": jwt.trim() }))
            .send()
            .await
            .map_err(|e| VaultError(e.to_string()))?;
        if !response.status().is_success() {
            return Err(VaultError(format!("login: {}", response.status())));
        }
        let auth: Value = response
            .json()
            .await
            .map_err(|e| VaultError(e.to_string()))?;
        let value = auth["auth"]["client_token"]
            .as_str()
            .ok_or_else(|| VaultError("login: no token in the answer".into()))?
            .to_owned();
        // Renew at 80 % of the lifetime, so a request never uses a token about to expire.
        let lease = auth["auth"]["lease_duration"].as_u64().unwrap_or(60);
        let renew_at = Instant::now() + Duration::from_secs(lease * 4 / 5);
        *self.token.lock().unwrap() = Some(Token {
            value: value.clone(),
            renew_at,
        });
        tracing::info!(role = %self.role, lease_secs = lease, "logged in to Vault");
        Ok(value)
    }
}
