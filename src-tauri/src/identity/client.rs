//! The account service API, as the desktop app uses it: public client, no secret, no
//! `Authorization: Client`, no `clientIp`. Calls are made here in Rust, never from the webview
//! (the public door allows no browser origin).

use std::time::Duration;

use reqwest::Url;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zeroize::Zeroizing;

/// A token or ticket. Wiped from memory when dropped, never printed: `{:?}` shows `<redacted>`.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Secret::new)
    }
}

/// How a call to the service failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiFailure {
    /// The request provably never left this computer (DNS, connect refused, TLS).
    Network,
    /// The service did not answer within the call timeout: it may have received the request.
    Timeout,
    /// The connection broke after the request may have been written, or the answer was cut off.
    Lost,
    /// An answer that is not the service's own envelope, or a 5xx without a code.
    Server { status: u16 },
    /// The service refused with its error envelope.
    Refused(Box<ApiError>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub retry_after_sec: Option<u64>,
    /// `error.details.scope`: `email`, `network` or `global`.
    pub scope: Option<String>,
    pub attempts_left: Option<u64>,
    /// First `error.fields[].rule`, e.g. `min_length`, `common`, `same_as_current`.
    pub rule: Option<String>,
    /// First `error.fields[].field`, e.g. `refreshToken`.
    pub field: Option<String>,
}

impl ApiFailure {
    /// True only when the service itself said this refresh token / session is no longer valid.
    /// Anything else (a proxy answering 400, a 404, a 5xx) says nothing about the session, so it
    /// must not sign people out or delete what is remembered: it counts as "offline, retry".
    pub fn is_session_gone(&self) -> bool {
        match self {
            ApiFailure::Refused(e) => match e.code.as_str() {
                "SESSION_EXPIRED" | "AUTH_REQUIRED" | "TOKEN_EXPIRED" => true,
                "VALIDATION_FAILED" => e.field.as_deref() == Some("refreshToken"),
                _ => false,
            },
            _ => false,
        }
    }

    /// True when the service may have acted on the request although the answer is missing or
    /// unusable: a timeout, a connection lost after sending, any 5xx (except a `503` that is the
    /// service's own `UNAVAILABLE` envelope, answered before anything was rotated), or a 2xx
    /// that cannot be read. For a refresh this decides whether the same token is sent again.
    pub fn maybe_received(&self) -> bool {
        match self {
            ApiFailure::Network => false,
            ApiFailure::Timeout | ApiFailure::Lost => true,
            ApiFailure::Server { status } => *status >= 500 || (200..300).contains(status),
            ApiFailure::Refused(e) => {
                e.status >= 500 && !(e.status == 503 && e.code == "UNAVAILABLE")
            }
        }
    }

    pub fn is_account_disabled(&self) -> bool {
        matches!(self, ApiFailure::Refused(e) if e.code == "ACCOUNT_DISABLED")
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            ApiFailure::Refused(e) => Some(e.code.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Adult,
    Student,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessToken {
    /// Kept in memory only: used for the hand-off to Thing Notebook, never shown or stored.
    pub token: Secret,
    /// Epoch milliseconds.
    pub expires_at: i64,
}

/// `refreshRetryWindowSec`: an integer 0..=600. Anything else (absent, `20.5`, `"20"`, `1e2`,
/// `null`, `true`, an array, negative, above 600) counts as absent: 20.
pub const DEFAULT_RETRY_WINDOW_SEC: u32 = 20;

fn lenient_window<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let value = Value::deserialize(d)?;
    Ok(window_from(&value))
}

pub fn window_from(value: &Value) -> u32 {
    match value {
        Value::Number(n) => n
            .as_u64()
            .filter(|n| *n <= 600)
            .map_or(DEFAULT_RETRY_WINDOW_SEC, |n| n as u32),
        _ => DEFAULT_RETRY_WINDOW_SEC,
    }
}

fn default_window() -> u32 {
    DEFAULT_RETRY_WINDOW_SEC
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub sub: String,
    pub kind: Kind,
    pub display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access_token: AccessToken,
    pub refresh_token: Secret,
    pub account: Account,
    #[serde(default = "default_window", deserialize_with = "lenient_window")]
    pub refresh_retry_window_sec: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshedTokens {
    pub access_token: AccessToken,
    pub refresh_token: Secret,
    #[serde(default = "default_window", deserialize_with = "lenient_window")]
    pub refresh_retry_window_sec: u32,
}

/// How long the hand-off call may take.
pub const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffCode {
    pub code: Secret,
    #[allow(dead_code)]
    pub expires_in: Option<u64>,
}

#[derive(Debug)]
pub enum StudentLogin {
    Ok(Tokens),
    PasswordChangeRequired {
        change_token: Secret,
        expires_at: i64,
    },
}

#[derive(Debug)]
pub enum VerifyOutcome {
    SignedIn(Tokens),
    /// Code accepted, but no session: sign in with the password.
    Verified,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResetOutcome {
    SignedIn,
    /// The password changed and the account still needs the code from the mail.
    VerifyEmail,
    SignIn,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResendInfo {
    pub next_resend_in_sec: Option<u64>,
    pub resends_left_this_hour: Option<u64>,
}

fn first_field(error: Option<&Value>, key: &str) -> Option<String> {
    error
        .and_then(|e| e.get("fields"))
        .and_then(|f| f.get(0))
        .and_then(|f| f.get(key))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub struct ApiClient {
    http: reqwest::Client,
    base: Url,
    label: String,
}

impl ApiClient {
    #[cfg(test)]
    pub fn new(base: Url, version: &str, timeout: Duration) -> Self {
        Self::with_headers(base, version, timeout, reqwest::header::HeaderMap::new())
    }

    /// `headers` are sent on every call. Empty in a real build: the public door takes the
    /// person's address from the header its own proxy adds, never from the app.
    pub fn with_headers(
        base: Url,
        version: &str,
        timeout: Duration,
        headers: reqwest::header::HeaderMap,
    ) -> Self {
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(timeout)
            // A refresh token may be sent again only on purpose (see `refresh`): never let the
            // HTTP layer re-send a POST on a pooled connection the server has closed.
            .pool_max_idle_per_host(0)
            // A redirect would send the body again (a password, a refresh token) to wherever the
            // answer points, and for a refresh token that is a send outside the schedule.
            .redirect(reqwest::redirect::Policy::none())
            // Shorter than the whole call, so "could not connect" is told apart from "no answer".
            .connect_timeout((timeout * 2 / 3).min(Duration::from_secs(10)))
            .user_agent(format!("thingblock-desktop/{version}"))
            .build()
            .expect("a client with a timeout and a user agent always builds");
        Self {
            http,
            base,
            label: format!("thingblock-desktop/{version}"),
        }
    }

    /// Where the account service is, for the other modules that call it with their own limits.
    pub fn base(&self) -> &Url {
        &self.base
    }

    fn url(&self, path: &str) -> Url {
        let mut url = self.base.clone();
        let joined = format!("{}{}", url.path().trim_end_matches('/'), path);
        url.set_path(&joined);
        url
    }

    /// Is the service itself answering? Asked with no token at all, before a refresh token is
    /// put on the wire. `GET /v1/me` is a public route: without a token the service refuses it.
    /// A refusal (4xx) means the request gets through; no answer, a 5xx (the edge in front of a
    /// service that is down answers 530) or a page that is not the service's (a captive portal)
    /// means it does not.
    pub async fn reachable(&self) -> bool {
        match self.send(self.http.get(self.url("/v1/me"))).await {
            Ok(body) => body.get("ok").and_then(Value::as_bool).is_some(),
            Err(ApiFailure::Refused(e)) => e.status < 500,
            Err(ApiFailure::Server { status }) => (400..500).contains(&status),
            Err(ApiFailure::Network | ApiFailure::Timeout | ApiFailure::Lost) => false,
        }
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Value, ApiFailure> {
        let response = request.send().await.map_err(|e| {
            if e.is_connect() {
                // Never got a connection (refused, no route, or no answer in time): nothing was sent.
                ApiFailure::Network
            } else if e.is_timeout() {
                ApiFailure::Timeout
            } else {
                ApiFailure::Lost
            }
        })?;
        let status = response.status();
        let retry_header = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let bytes = response.bytes().await.map_err(|e| {
            if e.is_timeout() {
                ApiFailure::Timeout
            } else {
                ApiFailure::Lost
            }
        })?;
        let body: Option<Value> = serde_json::from_slice(&bytes).ok();
        if status.is_success() {
            return Ok(body.unwrap_or(Value::Null));
        }
        // The service's own envelope says `ok:false`; a 503 without it is a proxy or edge page.
        let enveloped = body
            .as_ref()
            .is_some_and(|b| b.get("ok").and_then(Value::as_bool) == Some(false));
        let error = body
            .as_ref()
            .filter(|_| enveloped || status.as_u16() != 503)
            .and_then(|b| b.get("error"));
        let Some(code) = error.and_then(|e| e.get("code")).and_then(Value::as_str) else {
            return Err(ApiFailure::Server {
                status: status.as_u16(),
            });
        };
        let details = error.and_then(|e| e.get("details"));
        Err(ApiFailure::Refused(Box::new(ApiError {
            status: status.as_u16(),
            code: code.to_string(),
            retry_after_sec: error
                .and_then(|e| e.get("retryAfterSec"))
                .and_then(Value::as_u64)
                .or(retry_header),
            scope: details
                .and_then(|d| d.get("scope"))
                .and_then(Value::as_str)
                .map(str::to_string),
            attempts_left: details
                .and_then(|d| d.get("attemptsLeft"))
                .and_then(Value::as_u64),
            rule: first_field(error, "rule"),
            field: first_field(error, "field"),
        })))
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, ApiFailure> {
        self.send(self.http.post(self.url(path)).json(&body)).await
    }

    fn data<T: DeserializeOwned>(value: Value) -> Result<T, ApiFailure> {
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        serde_json::from_value(data).map_err(|_| ApiFailure::Server { status: 200 })
    }

    pub async fn adult_login(&self, email: &str, password: &str) -> Result<Tokens, ApiFailure> {
        let body =
            json!({"email": email, "password": password, "client": self.label, "persist": true});
        Self::data(self.post("/v1/auth/adult/login", body).await?)
    }

    pub async fn student_login(
        &self,
        login: &str,
        password: &str,
    ) -> Result<StudentLogin, ApiFailure> {
        let body =
            json!({"login": login, "password": password, "client": self.label, "persist": true});
        let value = self.post("/v1/auth/student/login", body).await?;
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        match data.get("status").and_then(Value::as_str) {
            Some("password_change_required") => {
                let change_token = data
                    .get("changeToken")
                    .and_then(Value::as_str)
                    .map(|t| Secret::new(t.to_string()))
                    .ok_or(ApiFailure::Server { status: 200 })?;
                let expires_at = data.get("expiresAt").and_then(Value::as_i64).unwrap_or(0);
                Ok(StudentLogin::PasswordChangeRequired {
                    change_token,
                    expires_at,
                })
            }
            _ => serde_json::from_value(data)
                .map(StudentLogin::Ok)
                .map_err(|_| ApiFailure::Server { status: 200 }),
        }
    }

    pub async fn complete_password_change(
        &self,
        change_token: &str,
        new_password: &str,
    ) -> Result<Tokens, ApiFailure> {
        let body =
            json!({"changeToken": change_token, "newPassword": new_password, "persist": true});
        Self::data(
            self.post("/v1/auth/student/password/complete-change", body)
                .await?,
        )
    }

    pub async fn verify_email(&self, email: &str, code: &str) -> Result<VerifyOutcome, ApiFailure> {
        let body = json!({"email": email, "code": code, "client": self.label, "persist": true});
        let value = self.post("/v1/auth/adult/verify-email", body).await?;
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        match data.get("status").and_then(Value::as_str) {
            Some("signed_in") => serde_json::from_value(data)
                .map(VerifyOutcome::SignedIn)
                .map_err(|_| ApiFailure::Server { status: 200 }),
            _ => Ok(VerifyOutcome::Verified),
        }
    }

    pub async fn resend_code(&self, email: &str) -> Result<ResendInfo, ApiFailure> {
        let value = self
            .post(
                "/v1/auth/adult/verify-email/resend",
                json!({"email": email}),
            )
            .await?;
        let data = value.get("data");
        Ok(ResendInfo {
            next_resend_in_sec: data
                .and_then(|d| d.get("nextResendInSec"))
                .and_then(Value::as_u64),
            resends_left_this_hour: data
                .and_then(|d| d.get("resendsLeftThisHour"))
                .and_then(Value::as_u64),
        })
    }

    pub async fn forgot(&self, email: &str) -> Result<(), ApiFailure> {
        self.post("/v1/auth/adult/password/forgot", json!({"email": email}))
            .await
            .map(|_| ())
    }

    /// A10 with `client`: returns the session when the service signed the person in.
    pub async fn reset(
        &self,
        email: &str,
        code: &str,
        new_password: &str,
    ) -> Result<(ResetOutcome, Option<Tokens>), ApiFailure> {
        let body = json!({"email": email, "code": code, "newPassword": new_password, "client": self.label, "persist": true});
        let value = self.post("/v1/auth/adult/password/reset", body).await?;
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        match data.get("status").and_then(Value::as_str) {
            Some("signed_in") => {
                let tokens: Tokens =
                    serde_json::from_value(data).map_err(|_| ApiFailure::Server { status: 200 })?;
                Ok((ResetOutcome::SignedIn, Some(tokens)))
            }
            _ => match data.get("next").and_then(Value::as_str) {
                Some("verify_email") => Ok((ResetOutcome::VerifyEmail, None)),
                _ => Ok((ResetOutcome::SignIn, None)),
            },
        }
    }

    pub async fn refresh(&self, refresh_token: &str) -> Result<RefreshedTokens, ApiFailure> {
        Self::data(
            self.post("/v1/auth/refresh", json!({"refreshToken": refresh_token}))
                .await?,
        )
    }

    /// H1 (ADR-08): one attempt, Bearer access token, waits at most `HANDOFF_TIMEOUT`. The code is
    /// single use and the route is rate limited, so a failure is never repeated here.
    pub async fn handoff(&self, access_token: &str) -> Result<HandoffCode, ApiFailure> {
        let request = self
            .http
            .post(self.url("/v1/auth/handoff"))
            .bearer_auth(access_token)
            .timeout(HANDOFF_TIMEOUT)
            .json(&json!({"audience": "thing-notebook"}));
        Self::data(self.send(request).await?)
    }

    pub async fn logout(&self, refresh_token: &str) -> Result<(), ApiFailure> {
        self.post("/v1/auth/logout", json!({"refreshToken": refresh_token}))
            .await
            .map(|_| ())
    }
}
