use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::identity::client::ApiClient;
use crate::identity::store::fake::FakeStore;
use crate::identity::{Events, PublicState, Timing};

const CODE: &str = "Zx9Qk2mP4vL8nR1tY6uB3wE5aD7fG0hJ_cIoKs-MXyZ";
const ACCESS: &str = "ACCESS-TOKEN-for-handoff-0001";

struct Quiet;
impl Events for Quiet {
    fn changed(&self, _: &PublicState) {}
}

#[derive(Default)]
struct Opened(Mutex<Vec<String>>);
impl Browser for Opened {
    fn open(&self, url: &str) -> bool {
        self.0.lock().unwrap().push(url.to_string());
        true
    }
}
impl Opened {
    fn urls(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

fn web() -> Url {
    Url::parse("https://tn-test.example.com").unwrap()
}

fn login_body(kind: &str) -> serde_json::Value {
    json!({"ok": true, "data": {
        "accessToken": {"token": ACCESS, "expiresAt": now() + 900_000},
        "refreshToken": "REFRESH-xyz",
        "account": {"sub": "tu_1", "kind": kind, "displayName": "Cô Lan"}}})
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn signed_in(server: &MockServer, kind: &str) -> (Identity, tempfile::TempDir) {
    let route = if kind == "adult" {
        "/v1/auth/adult/login"
    } else {
        "/v1/auth/student/login"
    };
    Mock::given(method("POST"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(login_body(kind)))
        .mount(server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let api = ApiClient::new(
        server.uri().parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
    );
    let identity = Identity::new(
        Some(api),
        Arc::new(FakeStore::default()),
        dir.path(),
        Arc::new(Quiet),
        Timing::default(),
    );
    let who = if kind == "adult" {
        "co.lan@example.com"
    } else {
        "tb100001"
    };
    identity.login(who, "pw").await.unwrap();
    (identity, dir)
}

#[test]
fn the_code_goes_after_the_hash_and_never_after_a_question_mark() {
    let url = handoff_url(&web(), CODE).unwrap();
    assert_eq!(
        url.as_str(),
        format!("https://tn-test.example.com/auth/handoff#code={CODE}&next=%2F")
    );
    assert_eq!(url.query(), None);
    assert!(handoff_url(&web(), "short").is_none());
    assert!(handoff_url(&web(), &format!("{CODE}&x=y")).is_none());
    let under = Url::parse("https://tn.example.com/app/").unwrap();
    assert_eq!(
        handoff_url(&under, CODE).unwrap().path(),
        "/app/auth/handoff"
    );
}

#[test]
fn only_the_two_notebook_pages_may_be_opened() {
    let web = web();
    assert!(allowed(&web, &handoff_url(&web, CODE).unwrap()));
    assert!(allowed(&web, &login_url(&web)));
    for bad in [
        "https://evil.example.com/auth/handoff#code=x",
        "https://tn-test.example.com/other",
        "https://tn-test.example.com/auth/handoff?code=abc",
        "https://tn-test.example.com/login#code=abc",
        "http://tn-test.example.com/login",
    ] {
        assert!(!allowed(&web, &Url::parse(bad).unwrap()), "{bad}");
    }
}

#[tokio::test]
async fn an_adult_goes_straight_in_with_one_call_and_the_code_only_in_the_fragment() {
    let server = MockServer::start().await;
    let (identity, _dir) = signed_in(&server, "adult").await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/handoff"))
        .and(header("authorization", format!("Bearer {ACCESS}").as_str()))
        .and(wiremock::matchers::body_json(
            json!({"audience": "thing-notebook"}),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": true, "data": {"code": CODE, "expiresIn": 60}})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let browser = Opened::default();
    let web = web();

    let result = open_notebook(&identity, Some(&web), &browser).await;

    assert_eq!(result.opened, "handoff");
    assert_eq!(
        browser.urls(),
        vec![format!(
            "https://tn-test.example.com/auth/handoff#code={CODE}&next=%2F"
        )]
    );
    assert!(
        !format!("{result:?}").contains(CODE),
        "the screen never learns the code"
    );
}

#[tokio::test]
async fn every_failure_opens_the_ordinary_login_page_after_one_attempt() {
    let cases: Vec<(ResponseTemplate, &str, Option<&str>)> = vec![
        (ResponseTemplate::new(404).set_body_json(json!({"ok": false, "error": {"code": "FEATURE_DISABLED", "message": "x"}})), "login", None),
        (ResponseTemplate::new(404), "login", None),
        (ResponseTemplate::new(403).set_body_json(json!({"ok": false, "error": {"code": "FORBIDDEN", "message": "x"}})), "login", None),
        (ResponseTemplate::new(429).set_body_json(json!({"ok": false, "error": {"code": "RATE_LIMITED", "message": "x", "retryAfterSec": 30}})), "login", Some("rate_limited")),
        (ResponseTemplate::new(502), "login", Some("try_later")),
        (ResponseTemplate::new(500).set_body_json(json!({"ok": false, "error": {"code": "INTERNAL", "message": "x"}})), "login", Some("try_later")),
        (ResponseTemplate::new(200).set_body_string("not json"), "login", Some("try_later")),
    ];
    for (response, opened, notice) in cases {
        let server = MockServer::start().await;
        let (identity, _dir) = signed_in(&server, "adult").await;
        Mock::given(method("POST"))
            .and(path("/v1/auth/handoff"))
            .respond_with(response)
            .expect(1)
            .mount(&server)
            .await;
        let browser = Opened::default();
        let web = web();
        let result = open_notebook(&identity, Some(&web), &browser).await;
        assert_eq!((result.opened, result.notice), (opened, notice));
        assert_eq!(
            browser.urls(),
            vec!["https://tn-test.example.com/login".to_string()]
        );
    }
}

#[tokio::test]
async fn a_session_the_service_ended_opens_nothing_and_asks_to_sign_in_again() {
    let server = MockServer::start().await;
    let (identity, _dir) = signed_in(&server, "adult").await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/handoff"))
        .respond_with(ResponseTemplate::new(401).set_body_json(
            json!({"ok": false, "error": {"code": "SESSION_EXPIRED", "message": "x"}}),
        ))
        .mount(&server)
        .await;
    let browser = Opened::default();
    let web = web();
    let result = open_notebook(&identity, Some(&web), &browser).await;
    assert_eq!((result.opened, result.notice), ("none", Some("signed_out")));
    assert!(browser.urls().is_empty());
    assert_eq!(
        identity.state().await.state,
        crate::identity::Phase::Expired
    );
}

#[tokio::test]
async fn a_student_gets_the_login_page_without_calling_the_service() {
    let server = MockServer::start().await;
    let (identity, _dir) = signed_in(&server, "student").await;
    let browser = Opened::default();
    let web = web();
    let result = open_notebook(&identity, Some(&web), &browser).await;
    assert_eq!(result.opened, "login");
    assert_eq!(
        browser.urls(),
        vec!["https://tn-test.example.com/login".to_string()]
    );
    let calls = server.received_requests().await.unwrap();
    assert!(calls.iter().all(|r| r.url.path() != "/v1/auth/handoff"));
}

#[tokio::test]
async fn a_guest_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::new(
        None,
        Arc::new(FakeStore::default()),
        dir.path(),
        Arc::new(Quiet),
        Timing::default(),
    );
    let browser = Opened::default();
    let web = web();
    let result = open_notebook(&identity, Some(&web), &browser).await;
    assert_eq!((result.opened, result.notice), ("none", Some("signed_out")));
    assert!(browser.urls().is_empty());
}
