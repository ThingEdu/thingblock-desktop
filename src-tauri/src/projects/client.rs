//! The saved projects of the account service (`/v1/projects`, ADR-11 D3). The token is passed in
//! with every call and kept nowhere here; nothing that is sent or received is logged.

use std::time::Duration;

use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use crate::identity::client::Secret;

/// A content larger than this is not taken in, whatever the server says (its limit is 5 MiB).
const MAX_CONTENT: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Timing {
    /// A call without a content: the list, a new name, a deletion.
    pub call: Duration,
    /// A content, one way or the other; a save and its one retry fit in this together.
    pub content: Duration,
    /// One "second" of `Retry-After` (shortened only by tests).
    pub unit: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            call: Duration::from_secs(15),
            content: Duration::from_secs(60),
            unit: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub rev: u64,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_projects: u64,
    pub max_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub projects: Vec<Summary>,
    pub can_save: bool,
    #[serde(default)]
    pub limits: Option<Limits>,
}

#[derive(Debug)]
pub struct Content {
    pub bytes: Vec<u8>,
    pub rev: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub code: String,
    pub rev: Option<u64>,
    pub updated_at: Option<String>,
    pub retry_after_sec: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Never got a connection.
    Network,
    /// No answer, a lost one, or one that is not the service's (a gateway's page).
    NoAnswer,
    /// A `404` with no body: what the service's server answers for a path it does not have.
    Blank404,
    Refused(Refusal),
}

impl Failure {
    /// The code the pages get: the service's own, or `offline` / `UNAVAILABLE`.
    pub fn code(&self) -> &str {
        match self {
            Failure::Network => "offline",
            Failure::NoAnswer | Failure::Blank404 => "UNAVAILABLE",
            Failure::Refused(r) => &r.code,
        }
    }
}

pub struct ProjectsClient {
    http: reqwest::Client,
    base: Url,
    pub timing: Timing,
}

struct Answer {
    status: u16,
    rev: Option<u64>,
    sha256: Option<String>,
    bytes: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// As `encodeURIComponent`: the header `X-Project-Title`.
pub fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The service's envelope of a refusal, or nothing for any other body.
fn refusal(status: u16, retry_header: Option<u64>, bytes: &[u8]) -> Failure {
    let body: Option<Value> = serde_json::from_slice(bytes).ok();
    let error = body
        .as_ref()
        .filter(|b| b.get("ok").and_then(Value::as_bool) == Some(false))
        .and_then(|b| b.get("error"));
    let Some(code) = error.and_then(|e| e.get("code")).and_then(Value::as_str) else {
        return Failure::NoAnswer;
    };
    let detail = |key: &str| {
        error
            .and_then(|e| e.get("details"))
            .and_then(|d| d.get(key))
    };
    Failure::Refused(Refusal {
        status,
        code: code.to_string(),
        rev: detail("rev").and_then(Value::as_u64),
        updated_at: detail("updatedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
        retry_after_sec: retry_header.or_else(|| {
            error
                .and_then(|e| e.get("retryAfterSec"))
                .and_then(Value::as_u64)
        }),
    })
}

fn data<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Failure> {
    let body: Value = serde_json::from_slice(bytes).map_err(|_| Failure::NoAnswer)?;
    serde_json::from_value(body.get("data").cloned().unwrap_or(Value::Null))
        .map_err(|_| Failure::NoAnswer)
}

impl ProjectsClient {
    pub fn new(base: Url, version: &str, timing: Timing) -> Self {
        let http = reqwest::Client::builder()
            // A redirect would send the token and the project wherever the answer points.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(timing.call.min(Duration::from_secs(10)))
            .user_agent(format!("thingblock-desktop/{version}"))
            .build()
            .expect("a client with a timeout and a user agent always builds");
        Self { http, base, timing }
    }

    fn request(&self, method: Method, token: &Secret, tail: &[&str]) -> reqwest::RequestBuilder {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("an http address has a path")
            .pop_if_empty()
            .extend(["v1", "projects"])
            .extend(tail);
        self.http.request(method, url).bearer_auth(token.expose())
    }

    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        limit: Duration,
    ) -> Result<Answer, Failure> {
        let mut response = request.timeout(limit).send().await.map_err(|e| {
            if e.is_connect() {
                Failure::Network
            } else {
                Failure::NoAnswer
            }
        })?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let retry = header("retry-after").and_then(|v| v.parse().ok());
        let rev = header("x-project-rev").and_then(|v| v.parse().ok());
        let sha256 = header("x-content-sha256");
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::NoAnswer)? {
            if bytes.len() + chunk.len() > MAX_CONTENT {
                return Err(Failure::NoAnswer);
            }
            bytes.extend_from_slice(&chunk);
        }
        if status == 404 && bytes.is_empty() {
            return Err(Failure::Blank404);
        }
        if !(200..300).contains(&status) {
            return Err(refusal(status, retry, &bytes));
        }
        Ok(Answer {
            status,
            rev,
            sha256,
            bytes,
        })
    }

    pub async fn list(&self, token: &Secret) -> Result<Listing, Failure> {
        let request = self.request(Method::GET, token, &[]);
        let answer = self.send(request, self.timing.call).await;
        // For the list a path the server does not have means it has no saved projects.
        let answer = answer.map_err(|failure| match failure {
            Failure::Blank404 => Failure::Refused(Refusal {
                status: 404,
                code: "NOT_FOUND".into(),
                ..Refusal::default()
            }),
            other => other,
        })?;
        data(&answer.bytes)
    }

    /// The `.tb` bytes, checked against the hash the service sends with them.
    pub async fn content(&self, token: &Secret, id: &str) -> Result<Content, Failure> {
        let request = self.request(Method::GET, token, &[id, "content"]);
        let answer = self.send(request, self.timing.content).await?;
        let expected = answer.sha256.ok_or(Failure::NoAnswer)?;
        if !sha256_hex(&answer.bytes).eq_ignore_ascii_case(&expected) {
            return Err(Failure::NoAnswer);
        }
        Ok(Content {
            rev: answer.rev.ok_or(Failure::NoAnswer)?,
            bytes: answer.bytes,
        })
    }

    /// Save on top of version `base_rev` (0: a new project). A busy service (`503` with
    /// `Retry-After`) is asked exactly once more, after that wait and up to two seconds drawn at
    /// random, so that a class saving together does not come back together. Both fit in
    /// `timing.content`. Nothing else is ever sent again.
    pub async fn put(
        &self,
        token: &Secret,
        id: &str,
        base_rev: u64,
        title: &str,
        bytes: &[u8],
    ) -> Result<Summary, Failure> {
        let deadline = Instant::now() + self.timing.content;
        let sha = sha256_hex(bytes);
        let attempt = |limit: Duration| {
            let request = self
                .request(Method::PUT, token, &[id, "content"])
                .header("Content-Type", "application/octet-stream")
                .header("X-Base-Rev", base_rev.to_string())
                .header("X-Project-Title", percent_encode(title))
                .header("X-Content-Sha256", &sha)
                .body(bytes.to_vec());
            self.send(request, limit)
        };
        let failure = match attempt(self.timing.content).await {
            Ok(answer) => return saved(answer),
            Err(failure) => failure,
        };
        let Failure::Refused(Refusal {
            status: 503,
            retry_after_sec: Some(seconds),
            ..
        }) = &failure
        else {
            return Err(failure);
        };
        let wait = self.timing.unit.mul_f64(*seconds as f64 + jitter_seconds());
        if Instant::now() + wait >= deadline {
            return Err(failure);
        }
        tokio::time::sleep(wait).await;
        saved(attempt(deadline.saturating_duration_since(Instant::now())).await?)
    }

    pub async fn rename(&self, token: &Secret, id: &str, title: &str) -> Result<Summary, Failure> {
        let request = self
            .request(Method::PATCH, token, &[id])
            .json(&json!({ "title": title }));
        data(&self.send(request, self.timing.call).await?.bytes)
    }

    pub async fn delete(&self, token: &Secret, id: &str) -> Result<(), Failure> {
        let request = self.request(Method::DELETE, token, &[id]);
        let answer = self.send(request, self.timing.call).await?;
        // 204 from the service; a page that answers 200 is not it.
        (answer.status == 204)
            .then_some(())
            .ok_or(Failure::NoAnswer)
    }
}

fn saved(answer: Answer) -> Result<Summary, Failure> {
    data(&answer.bytes)
}

/// 0 to 2.
fn jitter_seconds() -> f64 {
    let random = uuid::Uuid::new_v4().as_u128();
    (random % 2001) as f64 / 1000.0
}
