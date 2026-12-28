use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::client::ApiClient;
use super::store::fake::FakeStore;
use super::store::{ProfileFile, StoredSession};
use super::*;

const SUB: &str = "tu_11111111-2222-3333-4444-555555555555";
const ACCESS: &str = "ACCESS-TOKEN-VALUE-aaaaaaaa";
const REFRESH: &str = "REFRESH-TOKEN-VALUE-bbbbbbb";
const PASSWORD: &str = "p4ssw0rd-secret";

#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<String>>,
}

impl Events for Recorder {
    fn changed(&self, state: &PublicState) {
        self.seen
            .lock()
            .unwrap()
            .push(serde_json::to_string(state).unwrap());
    }
}

impl Recorder {
    fn states(&self) -> Vec<Value> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }
    fn all_text(&self) -> String {
        self.seen.lock().unwrap().join("\n")
    }
}

struct Fixture {
    server: MockServer,
    identity: Identity,
    store: Arc<FakeStore>,
    events: Arc<Recorder>,
    dir: tempfile::TempDir,
}

fn timing() -> Timing {
    Timing {
        lead: Duration::from_secs(60),
        retry_base: Duration::from_secs(30),
        retry_max: Duration::from_secs(600),
        tick: Duration::from_secs(1),
        unit: Duration::from_millis(10),
        waiter_max: Duration::from_secs(2),
        store_wait: Duration::from_millis(300),
    }
}

async fn fixture() -> Fixture {
    let server = MockServer::start().await;
    let store = Arc::new(FakeStore::default());
    let events = Arc::new(Recorder::default());
    let dir = tempfile::tempdir().unwrap();
    let identity = new_identity(&server, &store, &events, &dir);
    Fixture {
        server,
        identity,
        store,
        events,
        dir,
    }
}

fn new_identity(
    server: &MockServer,
    store: &Arc<FakeStore>,
    events: &Arc<Recorder>,
    dir: &tempfile::TempDir,
) -> Identity {
    let api = ApiClient::new(
        server.uri().parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
    );
    Identity::new(
        Some(api),
        store.clone(),
        dir.path(),
        events.clone(),
        timing(),
    )
}

fn tokens(kind: &str, expires_in_ms: i64, refresh: &str) -> Value {
    json!({
        "accessToken": {"token": ACCESS, "expiresAt": now_ms() + expires_in_ms},
        "refreshToken": refresh,
        "account": {"sub": SUB, "kind": kind, "displayName": "Cô Lan", "roles": ["adult"]}
    })
}

fn ok(data: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"ok": true, "data": data}))
}

fn refused(status: u16, code: &str, extra: Value) -> ResponseTemplate {
    let mut error = json!({"code": code, "message": "x", "retryable": false});
    if let (Some(e), Some(x)) = (error.as_object_mut(), extra.as_object()) {
        e.extend(x.clone());
    }
    ResponseTemplate::new(status).set_body_json(json!({"ok": false, "error": error}))
}

async fn mock(server: &MockServer, verb: &str, route: &str, response: ResponseTemplate) {
    Mock::given(method(verb))
        .and(path(route))
        .respond_with(response)
        .mount(server)
        .await;
}

/// The refresh token held in the secret store (the item is a JSON blob, or a bare token from an
/// earlier version).
fn refresh_of(store: &FakeStore, account: &str) -> Option<String> {
    store
        .get(account)
        .map(|raw| StoredSession::from_blob(&raw).refresh)
}

fn count(server_requests: &[wiremock::Request], route: &str) -> usize {
    server_requests
        .iter()
        .filter(|r| r.url.path() == route)
        .count()
}

fn assert_no_secrets(text: &str) {
    for secret in [ACCESS, REFRESH, PASSWORD, "REFRESH-2", "123456", "ABC123"] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }
}

// ---- sign-in ----------------------------------------------------------------------------------

#[tokio::test]
async fn adult_login_asks_a_kept_session_and_sends_no_secret_or_address() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/login"))
        .and(body_partial_json(json!({
            "email": "co.lan@example.com",
            "client": "thingblock-desktop/9.9.9",
            "persist": true
        })))
        .respond_with(ok(tokens("adult", 900_000, REFRESH)))
        .expect(1)
        .mount(&f.server)
        .await;

    let outcome = f
        .identity
        .login(" co.lan@example.com ", PASSWORD)
        .await
        .unwrap();

    assert_eq!(outcome, LoginOutcome::SignedIn);
    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::SignedIn);
    assert_eq!(state.display_name.as_deref(), Some("Cô Lan"));
    assert!(state.remembered);
    assert_no_secrets(&f.events.all_text());
    // The request never carried a client secret or an address.
    let requests = f.server.received_requests().await.unwrap();
    let request = &requests[0];
    assert!(request.headers.get("authorization").is_none());
    assert!(request.headers.get("x-client-authorization").is_none());
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert!(body.get("clientIp").is_none());
}

#[tokio::test]
async fn remember_keeps_the_refresh_token_in_the_secret_store_and_a_profile_without_roles() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/login"))
        .and(body_partial_json(json!({"persist": true})))
        .respond_with(ok(tokens("adult", 900_000, REFRESH)))
        .mount(&f.server)
        .await;

    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();

    assert!(f.identity.state().await.remembered);
    assert_eq!(
        refresh_of(&f.store, SUB).as_deref(),
        Some(REFRESH),
        "account is the sub"
    );
    let profile = std::fs::read_to_string(f.dir.path().join("identity-profile.json")).unwrap();
    assert!(profile.contains(SUB) && profile.contains("Cô Lan"));
    assert!(!profile.contains("roles"), "no roles on disk");
    assert_no_secrets(&profile);
    assert_no_secrets(&f.events.all_text());
}

#[tokio::test]
async fn a_secret_store_that_refuses_means_not_remembered_and_still_signed_in() {
    let f = fixture().await;
    *f.store.fail.lock().unwrap() = true;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;

    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();

    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::SignedIn);
    assert!(!state.remembered);
    assert!(
        !ProfileFile::in_dir(f.dir.path()).exists(),
        "no profile without the secret"
    );
}

#[tokio::test]
async fn remembering_again_overwrites_an_item_left_by_a_refused_keychain() {
    // After "Deny" the profile is gone but the old Keychain item stays (the app may not delete
    // an item another identity created). The next remembered sign-in must replace its secret.
    let f = fixture().await;
    f.store.save(SUB, "stale-refresh-token").unwrap();
    assert!(!ProfileFile::in_dir(f.dir.path()).exists());
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;

    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();

    assert!(f.identity.state().await.remembered);
    assert_eq!(
        refresh_of(&f.store, SUB).as_deref(),
        Some(REFRESH),
        "secret replaced"
    );
    assert_eq!(f.store.len(), 1, "one item per account, not two");
    assert!(ProfileFile::in_dir(f.dir.path()).exists());
}

#[tokio::test]
async fn text_without_at_signs_in_as_a_student() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/student/login"))
        .and(body_partial_json(
            json!({"login": "tb100001", "persist": true}),
        ))
        .respond_with(ok({
            let mut t = tokens("student", 900_000, REFRESH);
            t["status"] = json!("ok");
            t
        }))
        .expect(1)
        .mount(&f.server)
        .await;

    assert_eq!(
        f.identity.login("tb100001", PASSWORD).await.unwrap(),
        LoginOutcome::SignedIn
    );
    assert_eq!(f.identity.state().await.kind, Some(Kind::Student));
}

#[tokio::test]
async fn an_email_that_has_not_used_its_code_goes_to_the_code_screen() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        refused(403, "EMAIL_NOT_VERIFIED", json!({})),
    )
    .await;

    let outcome = f
        .identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();

    assert_eq!(
        outcome,
        LoginOutcome::NeedCode {
            email: "co.lan@example.com".into()
        }
    );
    assert_eq!(f.identity.state().await.state, Phase::Guest);
}

#[tokio::test]
async fn a_temporary_student_password_must_be_changed_before_signing_in() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/login",
        ok(json!({"status": "password_change_required", "changeToken": "CHANGE-TICKET", "expiresAt": now_ms() + 600_000})),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/student/password/complete-change"))
        .and(body_partial_json(
            json!({"changeToken": "CHANGE-TICKET", "newPassword": "mat-khau-moi", "persist": true}),
        ))
        .respond_with(ok(tokens("student", 900_000, REFRESH)))
        .expect(1)
        .mount(&f.server)
        .await;

    let outcome = f.identity.login("tb100001", "tam-thoi").await.unwrap();
    assert!(matches!(outcome, LoginOutcome::PasswordChange { .. }));
    assert_eq!(f.identity.state().await.state, Phase::Guest);
    assert!(
        !serde_json::to_string(&outcome)
            .unwrap()
            .contains("CHANGE-TICKET"),
        "the ticket stays in Rust"
    );

    f.identity
        .complete_password_change("mat-khau-moi")
        .await
        .unwrap();
    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::SignedIn);
    assert!(state.remembered);
}

#[tokio::test]
async fn a_change_ticket_that_ran_out_is_refused_without_calling_the_service() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/login",
        ok(json!({"status": "password_change_required", "changeToken": "T", "expiresAt": now_ms() - 1})),
    )
    .await;
    f.identity.login("tb100001", "x").await.unwrap();

    let error = f
        .identity
        .complete_password_change("mat-khau-moi")
        .await
        .unwrap_err();

    assert_eq!(error.code, "change_expired");
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(
        count(&requests, "/v1/auth/student/password/complete-change"),
        0
    );
}

#[tokio::test]
async fn a_weak_new_password_can_be_fixed_with_the_same_ticket() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/login",
        ok(json!({"status": "password_change_required", "changeToken": "T", "expiresAt": now_ms() + 600_000})),
    )
    .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/password/complete-change",
        refused(
            400,
            "WEAK_PASSWORD",
            json!({"fields": [{"field": "newPassword", "rule": "common"}]}),
        ),
    )
    .await;
    f.identity.login("tb100001", "x").await.unwrap();

    let error = f
        .identity
        .complete_password_change("123456")
        .await
        .unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.rule.as_deref()),
        ("weak_password", Some("common"))
    );

    // The ticket is still there for another try.
    f.server.reset().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/password/complete-change",
        ok(tokens("student", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .complete_password_change("mat-khau-tot")
        .await
        .unwrap();
}

#[tokio::test]
async fn the_code_from_the_mail_is_normalised_and_signs_in_with_persist() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/verify-email"))
        .and(body_partial_json(json!({"email": "co.lan@example.com", "code": "ABC123", "client": "thingblock-desktop/9.9.9", "persist": true})))
        .respond_with(ok({
            let mut t = tokens("adult", 900_000, REFRESH);
            t["status"] = json!("signed_in");
            t
        }))
        .expect(1)
        .mount(&f.server)
        .await;

    let result = f
        .identity
        .verify_email("co.lan@example.com", " abc-123 ")
        .await
        .unwrap();

    assert_eq!(result, VerifyResult::SignedIn);
    assert_eq!(f.identity.state().await.state, Phase::SignedIn);
}

#[tokio::test]
async fn a_code_of_the_wrong_shape_never_reaches_the_service() {
    let f = fixture().await;
    let error = f
        .identity
        .verify_email("co.lan@example.com", "12345")
        .await
        .unwrap_err();
    assert_eq!(error.code, "code_invalid");
    assert!(f.server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_right_code_without_a_session_sends_the_person_to_the_password() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/verify-email",
        ok(json!({"status": "verified", "next": "sign_in"})),
    )
    .await;
    let result = f
        .identity
        .verify_email("co.lan@example.com", "ABC123")
        .await
        .unwrap();
    assert_eq!(result, VerifyResult::SignIn);
    assert_eq!(f.identity.state().await.state, Phase::Guest);
}

#[tokio::test]
async fn resend_reports_the_wait_and_a_limit_carries_its_scope() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/verify-email/resend",
        ok(json!({"status": "accepted", "nextResendInSec": 60, "resendsLeftThisHour": 4})),
    )
    .await;
    let info = f.identity.resend_code("co.lan@example.com").await.unwrap();
    assert_eq!(
        (info.next_resend_in_sec, info.resends_left_this_hour),
        (Some(60), Some(4))
    );

    f.server.reset().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/verify-email/resend",
        refused(
            429,
            "RATE_LIMITED",
            json!({"retryAfterSec": 42, "details": {"scope": "email"}}),
        ),
    )
    .await;
    let error = f
        .identity
        .resend_code("co.lan@example.com")
        .await
        .unwrap_err();
    assert_eq!(
        (
            error.code.as_str(),
            error.retry_after_sec,
            error.scope.as_deref()
        ),
        ("rate_limited", Some(42), Some("email"))
    );
}

#[tokio::test]
async fn forgot_then_reset_signs_in_or_asks_for_the_activation_code() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/password/forgot",
        ok(json!({"status": "accepted"})),
    )
    .await;
    f.identity.forgot("co.lan@example.com").await.unwrap();

    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/password/reset"))
        .and(body_partial_json(json!({"code": "ABC123", "newPassword": "mat-khau-moi", "client": "thingblock-desktop/9.9.9", "persist": true})))
        .respond_with(ok({
            let mut t = tokens("adult", 900_000, REFRESH);
            t["status"] = json!("signed_in");
            t
        }))
        .mount(&f.server)
        .await;
    let result = f
        .identity
        .reset("co.lan@example.com", "abc123", "mat-khau-moi")
        .await
        .unwrap();
    assert_eq!(result, ResetResult::SignedIn);
    assert_eq!(f.identity.state().await.state, Phase::SignedIn);

    f.server.reset().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/password/reset",
        ok(json!({"status": "password_reset", "next": "verify_email", "codeSent": true})),
    )
    .await;
    let other = fixture().await;
    mock(
        &other.server,
        "POST",
        "/v1/auth/adult/password/reset",
        ok(json!({"status": "password_reset", "next": "verify_email", "codeSent": true})),
    )
    .await;
    let result = other
        .identity
        .reset("co.lan@example.com", "ABC123", "mat-khau-moi")
        .await
        .unwrap();
    assert_eq!(result, ResetResult::VerifyEmail);
    assert_eq!(other.identity.state().await.state, Phase::Guest);
}

#[test]
fn service_refusals_map_to_stable_codes() {
    let code = |status: u16, code: &str| {
        IdentityError::from_api(ApiFailure::Refused(Box::new(ApiError {
            status,
            code: code.into(),
            retry_after_sec: Some(900),
            ..Default::default()
        })))
    };
    assert_eq!(code(401, "INVALID_CREDENTIALS").code, "invalid_credentials");
    let locked = code(429, "LOGIN_LOCKED");
    assert_eq!(
        (locked.code.as_str(), locked.retry_after_sec),
        ("locked", Some(900))
    );
    assert_eq!(code(403, "ACCOUNT_DISABLED").code, "account_disabled");
    assert_eq!(code(409, "LINK_REQUIRES_SUPPORT").code, "account_support");
    assert_eq!(code(400, "CODE_INVALID_OR_EXPIRED").code, "code_invalid");
    assert_eq!(code(403, "PASSWORD_CHANGE_REQUIRED").code, "change_expired");
    assert_eq!(code(503, "PROVIDER_UNAVAILABLE").code, "busy");
    assert_eq!(
        code(409, "EMAIL_ALREADY_REGISTERED").code,
        "email_registered"
    );
    assert_eq!(code(403, "EMAIL_NOT_VERIFIED").code, "email_not_verified");
    assert_eq!(IdentityError::from_api(ApiFailure::Network).code, "offline");
    assert_eq!(IdentityError::from_api(ApiFailure::Timeout).code, "timeout");
    assert_eq!(
        IdentityError::from_api(ApiFailure::Server { status: 502 }).code,
        "busy"
    );
}

#[tokio::test]
async fn without_a_server_address_the_app_is_a_guest_and_says_so() {
    let store = Arc::new(FakeStore::default());
    let events = Arc::new(Recorder::default());
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::new(None, store, dir.path(), events, timing());
    let error = identity.login("a@b.co", "x").await.unwrap_err();
    assert_eq!(error.code, "not_configured");
    assert_eq!(identity.state().await.state, Phase::Guest);
}

#[tokio::test]
async fn an_unreachable_service_is_offline_not_a_crash() {
    let f = fixture().await;
    // A port nobody listens on.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let api = ApiClient::new(
        format!("http://127.0.0.1:{port}").parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
    );
    let identity = Identity::new(
        Some(api),
        f.store.clone(),
        f.dir.path(),
        f.events.clone(),
        timing(),
    );
    assert_eq!(
        identity.login("a@b.co", "x").await.unwrap_err().code,
        "offline"
    );
}

/// What the front page asks: the service refusing an unsigned call is a service that answers, a
/// gateway that cannot reach it is not.
#[tokio::test]
async fn the_front_page_reachability_tells_the_service_from_a_dead_gateway() {
    for (answer, reachable) in [
        (
            ResponseTemplate::new(401)
                .set_body_json(json!({"ok": false, "error": {"code": "AUTH_REQUIRED"}})),
            true,
        ),
        (ResponseTemplate::new(530), false),
    ] {
        let f = fixture().await;
        Mock::given(wiremock::matchers::method("GET"))
            .respond_with(answer)
            .mount(&f.server)
            .await;
        assert_eq!(f.identity.client().unwrap().reachable().await, reachable);
    }
}

#[tokio::test]
async fn a_call_that_takes_too_long_reports_a_timeout() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)).set_delay(Duration::from_secs(4)),
    )
    .await;
    assert_eq!(
        f.identity.login("a@b.co", "x").await.unwrap_err().code,
        "timeout"
    );
}

#[tokio::test]
async fn pressing_cancel_drops_the_answer_and_ends_the_session_at_the_service() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)).set_delay(Duration::from_millis(400)),
    )
    .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/logout",
        ResponseTemplate::new(204),
    )
    .await;

    let identity = f.identity.clone();
    let call = tokio::spawn(async move { identity.login("a@b.co", "x").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    f.identity.cancel();
    let result = call.await.unwrap();

    assert_eq!(result.unwrap_err().code, "cancelled");
    assert_eq!(f.identity.state().await.state, Phase::Guest);
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/logout"), 1);
}

#[tokio::test]
async fn extra_headers_are_sent_only_when_given() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/password/forgot",
        ok(json!({"status": "accepted"})),
    )
    .await;
    f.identity.forgot("a@b.co").await.unwrap();
    let plain = f.server.received_requests().await.unwrap();
    assert!(
        plain[0].headers.get("cf-connecting-ip").is_none(),
        "a normal client sends none"
    );

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("cf-connecting-ip", "127.0.0.1".parse().unwrap());
    let api = ApiClient::with_headers(
        f.server.uri().parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
        headers,
    );
    let identity = Identity::new(
        Some(api),
        f.store.clone(),
        f.dir.path(),
        f.events.clone(),
        timing(),
    );
    identity.forgot("a@b.co").await.unwrap();
    let all = f.server.received_requests().await.unwrap();
    assert_eq!(all[1].headers.get("cf-connecting-ip").unwrap(), "127.0.0.1");
}

// ---- refresh ----------------------------------------------------------------------------------

async fn signed_in_near_expiry(f: &Fixture) {
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 30_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    f.server.reset().await;
}

#[tokio::test]
async fn five_callers_that_need_a_refresh_cause_exactly_one() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .and(body_partial_json(json!({"refreshToken": REFRESH})))
        .respond_with(
            ok(json!({
                "accessToken": {"token": ACCESS, "expiresAt": now_ms() + 900_000},
                "refreshToken": "REFRESH-2"
            }))
            .set_delay(Duration::from_millis(150)),
        )
        .expect(1)
        .mount(&f.server)
        .await;

    let calls: Vec<_> = (0..5)
        .map(|_| {
            let identity = f.identity.clone();
            tokio::spawn(async move { identity.refresh(false).await })
        })
        .collect();
    for call in calls {
        call.await.unwrap();
    }

    assert_eq!(f.identity.state().await.state, Phase::SignedIn);
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 1);
}

#[tokio::test]
async fn a_token_with_plenty_of_time_left_is_not_refreshed() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    f.identity.tick().await;
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 0);
}

#[tokio::test]
async fn a_remembered_session_keeps_the_rotated_refresh_token_in_the_secret_store() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(json!({
            "accessToken": {"token": ACCESS, "expiresAt": now_ms() + 900_000},
            "refreshToken": "REFRESH-2"
        })),
    )
    .await;

    f.identity.tick().await;

    assert_eq!(refresh_of(&f.store, SUB).as_deref(), Some("REFRESH-2"));
}

#[tokio::test]
async fn a_session_the_service_no_longer_knows_expires_and_everything_is_forgotten() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        refused(401, "SESSION_EXPIRED", json!({})),
    )
    .await;

    f.identity.tick().await;

    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::Expired);
    assert_eq!(
        (state.sub, state.display_name, state.reason),
        (None, None, None)
    );
    assert_eq!(f.store.len(), 0, "secret store emptied");
    assert!(
        !ProfileFile::in_dir(f.dir.path()).exists(),
        "profile removed"
    );
    assert_no_secrets(&f.events.all_text());
}

#[tokio::test]
async fn losing_the_network_keeps_the_person_signed_in_and_retries_with_backoff() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        // The service's own "unavailable" envelope: answered before anything was rotated.
        refused(503, "UNAVAILABLE", json!({})),
    )
    .await;

    f.identity.tick().await;
    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::Offline);
    assert_eq!(
        state.display_name.as_deref(),
        Some("Cô Lan"),
        "still shows who"
    );

    // Not due yet: a second tick does not call again.
    f.identity.tick().await;
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 1);

    // The network comes back; when the retry is due the session is signed in again.
    f.server.reset().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(json!({
            "accessToken": {"token": ACCESS, "expiresAt": now_ms() + 900_000},
            "refreshToken": "REFRESH-2"
        })),
    )
    .await;
    f.identity.refresh(true).await;
    assert_eq!(f.identity.state().await.state, Phase::SignedIn);
    let phases: Vec<_> = f
        .events
        .states()
        .iter()
        .map(|s| s["state"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(phases, ["signed_in", "offline", "signed_in"]);
}

async fn refresh_answered(f: &Fixture, response: ResponseTemplate) -> PublicState {
    signed_in_near_expiry(f).await;
    mock(&f.server, "POST", "/v1/auth/refresh", response).await;
    f.identity.tick().await;
    f.identity.state().await
}

#[tokio::test]
async fn a_proxy_or_misconfiguration_answer_never_signs_anyone_out() {
    // 400 BAD_REQUEST (public door without its IP header), a bare 404, a 400 about another field,
    // a 429: none of these says the session ended (a 502 page is different: see below).
    for response in [
        refused(400, "BAD_REQUEST", json!({})),
        ResponseTemplate::new(404),
        refused(
            400,
            "VALIDATION_FAILED",
            json!({"fields": [{"field": "email", "rule": "format"}]}),
        ),
        refused(429, "RATE_LIMITED", json!({})),
    ] {
        let f = fixture().await;
        let state = refresh_answered(&f, response).await;
        assert_eq!(state.state, Phase::Offline, "still signed in");
        assert_eq!(
            refresh_of(&f.store, SUB).as_deref(),
            Some(REFRESH),
            "Keychain item kept"
        );
        assert!(ProfileFile::in_dir(f.dir.path()).exists(), "profile kept");
    }
}

#[tokio::test]
async fn only_the_services_own_session_codes_end_the_session() {
    for response in [
        refused(401, "SESSION_EXPIRED", json!({})),
        refused(401, "AUTH_REQUIRED", json!({})),
        refused(401, "TOKEN_EXPIRED", json!({})),
        refused(
            400,
            "VALIDATION_FAILED",
            json!({"fields": [{"field": "refreshToken", "rule": "format"}]}),
        ),
    ] {
        let f = fixture().await;
        let state = refresh_answered(&f, response).await;
        assert_eq!(state.state, Phase::Expired);
        assert_eq!(f.store.len(), 0);
    }
}

#[test]
fn tokens_never_show_in_debug_output() {
    let parsed: client::Tokens = serde_json::from_value(tokens("adult", 1000, REFRESH)).unwrap();
    let refreshed: client::RefreshedTokens = serde_json::from_value(json!({
        "accessToken": {"token": ACCESS, "expiresAt": 1},
        "refreshToken": REFRESH
    }))
    .unwrap();
    let ticket = client::StudentLogin::PasswordChangeRequired {
        change_token: client::Secret::new("CHANGE-TICKET".into()),
        expires_at: 1,
    };
    let text = format!(
        "{parsed:?} {refreshed:?} {ticket:?} {:?}",
        client::VerifyOutcome::SignedIn(
            serde_json::from_value(tokens("adult", 1000, REFRESH)).unwrap()
        )
    );
    for secret in [ACCESS, REFRESH, "CHANGE-TICKET"] {
        assert!(!text.contains(secret), "{secret} printed: {text}");
    }
    assert!(text.contains("<redacted>"));
}

#[test]
fn retry_delays_double_from_30_seconds_up_to_10_minutes() {
    let t = Timing::default();
    let secs: Vec<u64> = (0..7).map(|n| t.retry_delay(n).as_secs()).collect();
    assert_eq!(secs, [30, 60, 120, 240, 480, 600, 600]);
    assert_eq!(t.retry_delay(u32::MAX).as_secs(), 600);
}

#[tokio::test]
async fn a_disabled_account_ends_the_session_with_its_reason() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        refused(403, "ACCOUNT_DISABLED", json!({})),
    )
    .await;

    f.identity.tick().await;

    let state = f.identity.state().await;
    assert_eq!(
        (state.state, state.reason.as_deref()),
        (Phase::Expired, Some("disabled"))
    );
    assert_eq!(f.store.len(), 0);
}

// ---- start-up and sign-out --------------------------------------------------------------------

async fn remembered_on_disk(f: &Fixture) {
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    f.server.reset().await;
}

#[tokio::test]
async fn start_up_with_a_remembered_sign_in_refreshes_and_signs_in() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .and(body_partial_json(json!({"refreshToken": REFRESH})))
        .respond_with(ok(json!({
            "accessToken": {"token": ACCESS, "expiresAt": now_ms() + 900_000},
            "refreshToken": "REFRESH-2"
        })))
        .expect(1)
        .mount(&f.server)
        .await;

    restarted.restore().await;

    let state = restarted.state().await;
    assert_eq!((state.state, state.remembered), (Phase::SignedIn, true));
    assert_eq!(refresh_of(&f.store, SUB).as_deref(), Some("REFRESH-2"));
}

#[tokio::test]
async fn start_up_without_network_shows_the_remembered_name_as_offline() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    // The service says "unavailable" before rotating: nothing is lost, offline, try again later.
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        refused(503, "UNAVAILABLE", json!({})),
    )
    .await;

    restarted.restore().await;

    let state = restarted.state().await;
    assert_eq!(state.state, Phase::Offline);
    assert_eq!(state.display_name.as_deref(), Some("Cô Lan"));
}

/// Wi-Fi without a way to the server: the connection is never answered. Nothing was sent, so the
/// kept session must stay (review T-434, F43).
#[tokio::test]
async fn a_server_that_never_answers_the_connection_is_offline_and_keeps_the_session() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let kept = refresh_of(&f.store, SUB);
    // Not routed anywhere: the TCP handshake gets no reply.
    let api = ApiClient::new(
        "http://10.255.255.1:81".parse().unwrap(),
        "9.9.9",
        Duration::from_secs(3),
    );
    let restarted = Identity::new(
        Some(api),
        f.store.clone(),
        f.dir.path(),
        f.events.clone(),
        timing(),
    );

    let started = std::time::Instant::now();
    restarted.restore().await;

    assert_eq!(restarted.state().await.state, Phase::Offline);
    assert_eq!(refresh_of(&f.store, SUB), kept, "the session is kept");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "one connection attempt, not the re-send schedule: {:?}",
        started.elapsed()
    );
}

/// The account server is down but its front door answers (Cloudflare 530): no refresh token may
/// be shown to it, and the session is not lost (review T-434, F56).
#[tokio::test]
async fn an_error_page_in_front_of_the_service_is_offline_and_keeps_the_session() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let kept = f.store.get(SUB).unwrap();
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(530).set_body_string("<html>error code: 1033</html>"))
        .mount(&f.server)
        .await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);

    restarted.restore().await;

    assert_eq!(restarted.state().await.state, Phase::Offline);
    assert_eq!(f.store.get(SUB).unwrap(), kept, "no mark, same token");
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(
        count(&requests, "/v1/auth/refresh"),
        0,
        "the token is not sent"
    );
    assert!(requests
        .iter()
        .all(|r| !r.headers.contains_key("authorization")));
}

/// The app is quit while it is still reaching the server: the next start keeps the session
/// (review T-434, F57).
#[tokio::test]
async fn quitting_while_the_server_is_still_being_reached_keeps_the_session() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(1500)))
        .mount(&f.server)
        .await;
    let first = new_identity(&f.server, &f.store, &f.events, &f.dir);
    let running = tokio::spawn(async move { first.restore().await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.abort();
    let _ = running.await;
    assert_eq!(
        StoredSession::from_blob(&f.store.get(SUB).unwrap()).first_send_ms,
        None,
        "nothing was sent yet, so there is no mark"
    );

    f.server.reset().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", None)),
    )
    .await;
    let second = new_identity(&f.server, &f.store, &f.events, &f.dir);
    second.restore().await;
    assert_eq!(second.state().await.state, Phase::SignedIn);
}

/// The screen must not offer to sign in while the kept session is still being looked for
/// (review T-434, F44): every state says so, and one event follows however it ends.
#[tokio::test]
async fn until_the_kept_session_has_been_looked_for_the_state_says_restoring() {
    for kept in ["a session", "nothing"] {
        let f = fixture().await;
        if kept == "a session" {
            remembered_on_disk(&f).await;
            mock(
                &f.server,
                "POST",
                "/v1/auth/refresh",
                refused(503, "UNAVAILABLE", json!({})),
            )
            .await;
        }
        let events = Arc::new(Recorder::default());
        let restarted = new_identity(&f.server, &f.store, &events, &f.dir);
        assert!(restarted.state().await.restoring, "{kept}");

        restarted.restore_and_announce().await;

        assert!(!restarted.state().await.restoring, "{kept}");
        let last = events.states().pop().expect("an event however it ended");
        assert_eq!(last["restoring"], false, "{kept}: {last}");
        let expected = if kept == "a session" {
            "offline"
        } else {
            "guest"
        };
        assert_eq!(last["state"], expected, "{kept}");
    }
}

#[tokio::test]
async fn start_up_when_the_secret_store_is_denied_is_a_plain_guest() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    *f.store.fail.lock().unwrap() = true;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);

    restarted.restore().await;

    let state = restarted.state().await;
    assert_eq!((state.state, state.sub), (Phase::Guest, None));
    assert!(f.server.received_requests().await.unwrap().is_empty());
    // A person who refused access is not "remembered": no profile is left behind to ask again.
    assert!(
        !ProfileFile::in_dir(f.dir.path()).exists(),
        "no profile after a refusal"
    );
}

#[tokio::test]
async fn signing_out_clears_the_computer_at_once_and_tells_the_service() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/logout"))
        .and(body_partial_json(json!({"refreshToken": REFRESH})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&f.server)
        .await;

    let confirmation = f.identity.logout().await.unwrap();

    let state = f.identity.state().await;
    assert_eq!(
        (state.state, state.sub, state.display_name),
        (Phase::Guest, None, None)
    );
    assert_eq!(f.store.len(), 0);
    assert!(!ProfileFile::in_dir(f.dir.path()).exists());
    confirmation.await.unwrap();
    assert_no_secrets(&f.events.all_text());
}

#[tokio::test]
async fn a_new_sign_in_replaces_whoever_was_remembered() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;

    // A later run of the app that did not restore (it was not asked to): its sign-in replaces
    // whatever was kept.
    let later = new_identity(&f.server, &f.store, &f.events, &f.dir);
    later.login("khac@example.com", PASSWORD).await.unwrap();

    assert_eq!(f.store.len(), 1, "only the new person is remembered");
    assert_eq!(refresh_of(&f.store, SUB).as_deref(), Some(REFRESH));
}

// ---- against a real service ---------------------------------------------------------------------

/// Walks the adult flows against a running account service with the fake Rogo in "enforcing"
/// mode (see the service README). The app talks to the PUBLIC door only; sign-up and the fake
/// mailbox, which the public door does not serve, go to the main door. Not part of the normal run:
/// `THINGEDU_LIVE_API=http://localhost:8142 THINGEDU_LIVE_MAIN=http://localhost:8141
///  THINGEDU_DEV_CLIENT_IP_HEADER="CF-Connecting-IP: 127.0.0.1" cargo test live_ -- --ignored --nocapture`.
#[cfg(debug_assertions)]
#[tokio::test]
#[ignore = "needs a running account service"]
async fn live_adult_flows_against_the_account_service() {
    let base = std::env::var("THINGEDU_LIVE_API").expect("THINGEDU_LIVE_API");
    let main = std::env::var("THINGEDU_LIVE_MAIN").expect("THINGEDU_LIVE_MAIN");
    let url: reqwest::Url = base.parse().unwrap();
    let headers = || {
        super::commands::dev_client_ip_header(
            &url,
            std::env::var("THINGEDU_DEV_CLIENT_IP_HEADER")
                .ok()
                .as_deref(),
        )
    };
    let new_api =
        || ApiClient::with_headers(url.clone(), "live", Duration::from_secs(15), headers());
    let http = reqwest::Client::new();
    let email = format!("live.{}@example.com", now_ms());
    let post = |path: &str, body: Value| {
        let http = http.clone();
        let url = format!("{main}{path}");
        async move { http.post(url).json(&body).send().await.unwrap().status() }
    };
    let status = post(
        "/v1/auth/adult/signup",
        json!({"email": email, "password": "matkhau-1", "displayName": "Cô Live", "acceptTerms": true, "ageConfirmed": true}),
    )
    .await;
    assert!(status.is_success(), "signup: {status}");
    let outbox = |purpose: &'static str| {
        let http = http.clone();
        let url = format!("{main}/__dev/fake-rogo/outbox?to={email}");
        async move {
            let body: Value = http.get(url).send().await.unwrap().json().await.unwrap();
            assert_eq!(body["purpose"], purpose);
            body["code"].as_str().unwrap().to_string()
        }
    };

    let store = Arc::new(FakeStore::default());
    let events = Arc::new(Recorder::default());
    let dir = tempfile::tempdir().unwrap();
    let api = new_api();
    let identity = Identity::new(
        Some(api),
        store.clone(),
        dir.path(),
        events.clone(),
        timing(),
    );

    // Wrong password first: the service says so in its own words.
    let wrong = identity.login(&email, "sai-mat-khau").await.unwrap_err();
    assert!(
        matches!(wrong.code.as_str(), "invalid_credentials" | "busy"),
        "{wrong:?}"
    );

    // Not activated yet: the code screen. Then the code from the (fake) mailbox signs in.
    let outcome = identity.login(&email, "matkhau-1").await.unwrap();
    assert_eq!(
        outcome,
        LoginOutcome::NeedCode {
            email: email.clone()
        }
    );
    let code = outbox("verify").await;
    let result = identity
        .verify_email(&email, &code.to_lowercase())
        .await
        .unwrap();
    assert_eq!(result, VerifyResult::SignedIn);
    let state = identity.state().await;
    assert_eq!((state.state, state.remembered), (Phase::SignedIn, true));
    assert_eq!(state.display_name.as_deref(), Some("Cô Live"));
    assert_eq!(store.len(), 1);

    // Refresh rotates the token and the new one is what the secret store holds.
    let before = store.get(state.sub.as_deref().unwrap()).unwrap();
    identity.refresh(true).await;
    let after = store.get(state.sub.as_deref().unwrap()).unwrap();
    assert_ne!(before, after);
    assert_eq!(identity.state().await.state, Phase::SignedIn);

    // A restart brings the remembered person back.
    let api = new_api();
    let restarted = Identity::new(
        Some(api),
        store.clone(),
        dir.path(),
        events.clone(),
        timing(),
    );
    restarted.restore().await;
    assert_eq!(restarted.state().await.state, Phase::SignedIn);

    // Sign out clears the computer; the old refresh token no longer works at the service.
    restarted.logout().await.unwrap().await.unwrap();
    assert_eq!(restarted.state().await.state, Phase::Guest);
    assert_eq!(store.len(), 0);
    let api = new_api();
    let gone = api.refresh(&after).await.unwrap_err();
    assert!(gone.is_session_gone(), "{gone:?}");

    // Forgot password: the reset code signs in with the new password.
    identity.forgot(&email).await.unwrap();
    let reset_code = outbox("reset").await;
    let result = identity
        .reset(&email, &reset_code, "mat-khau-moi-2")
        .await
        .unwrap();
    assert_eq!(result, ResetResult::SignedIn);
    assert_eq!(identity.state().await.state, Phase::SignedIn);
    assert_no_secrets(&events.all_text());
    println!("live flows ok for {email}");
}

// ---- T-379: kept session, retry window, schedule ---------------------------------------------------

fn tokens_with_window(window: Value, refresh: &str) -> Value {
    let mut v = tokens("adult", 900_000, refresh);
    v["refreshRetryWindowSec"] = window;
    v
}

fn pair(refresh: &str, window: Option<Value>) -> Value {
    let mut v = json!({
        "accessToken": {"token": ACCESS, "expiresAt": now_ms() + 900_000},
        "refreshToken": refresh
    });
    if let Some(w) = window {
        v["refreshRetryWindowSec"] = w;
    }
    v
}

#[test]
fn the_retry_window_is_an_integer_from_0_to_600_and_anything_else_is_20() {
    use super::client::window_from;
    for (value, want) in [
        (json!(120), 120),
        (json!(0), 0),
        (json!(600), 600),
        (json!(601), 20),
        (json!(-1), 20),
        (json!(20.5), 20),
        (json!("20"), 20),
        (json!(1e2), 20),
        (json!(null), 20),
        (json!(true), 20),
        (json!([120]), 20),
    ] {
        assert_eq!(window_from(&value), want, "{value}");
    }
    // Absent altogether.
    let parsed: super::client::RefreshedTokens = serde_json::from_value(pair("R", None)).unwrap();
    assert_eq!(parsed.refresh_retry_window_sec, 20);
}

#[tokio::test]
async fn every_sign_in_keeps_the_session_and_stores_the_window_with_the_token() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let blob = StoredSession::from_blob(&f.store.get(SUB).unwrap());
    assert_eq!(
        (blob.refresh.as_str(), blob.window_sec, blob.first_send_ms),
        (REFRESH, 120, None)
    );
    assert!(f.identity.state().await.remembered);
}

#[tokio::test]
async fn a_refused_keychain_keeps_the_session_in_memory_and_is_not_asked_again() {
    let f = fixture().await;
    *f.store.fail.lock().unwrap() = true;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 30_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let state = f.identity.state().await;
    assert_eq!((state.state, state.remembered), (Phase::SignedIn, false));
    // The store comes back, but this run does not ask it again (no second prompt).
    *f.store.fail.lock().unwrap() = false;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", Some(json!(120)))),
    )
    .await;
    f.identity.refresh(true).await;
    assert_eq!(f.store.len(), 0);
    assert_eq!(f.identity.state().await.state, Phase::SignedIn);
}

#[tokio::test]
async fn a_rotated_pair_replaces_the_stored_token_and_overwrites_the_window() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", None)),
    )
    .await;
    f.identity.refresh(true).await;
    let blob = StoredSession::from_blob(&f.store.get(SUB).unwrap());
    assert_eq!(
        (blob.refresh.as_str(), blob.window_sec),
        ("REFRESH-2", 20),
        "an answer without the field resets to 20"
    );
}

#[tokio::test]
async fn a_lost_answer_is_sent_again_with_the_same_token_and_the_session_survives() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>bad gateway</html>"))
        .up_to_n_times(1)
        .mount(&f.server)
        .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", Some(json!(120)))),
    )
    .await;

    f.identity.refresh(true).await;

    assert_eq!(f.identity.state().await.state, Phase::SignedIn);
    let requests = f.server.received_requests().await.unwrap();
    let sent: Vec<Value> = requests
        .iter()
        .filter(|r| r.url.path() == "/v1/auth/refresh")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1], "the same token both times");
    assert_eq!(sent[0], json!({"refreshToken": REFRESH}));
    assert_eq!(refresh_of(&f.store, SUB).as_deref(), Some("REFRESH-2"));
    assert_eq!(
        StoredSession::from_blob(&f.store.get(SUB).unwrap()).first_send_ms,
        None,
        "the mark is cleared"
    );
}

#[tokio::test]
async fn when_no_re_send_can_start_the_session_is_dropped_and_the_spent_token_is_never_shown_again()
{
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ResponseTemplate::new(502),
    )
    .await;

    f.identity.refresh(true).await;

    let state = f.identity.state().await;
    assert_eq!(
        (state.state, state.reason.as_deref()),
        (Phase::Expired, Some("refresh_uncertain"))
    );
    assert_eq!(f.store.len(), 0, "nothing kept");
    assert!(!ProfileFile::in_dir(f.dir.path()).exists());
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(
        count(&requests, "/v1/auth/refresh"),
        3,
        "window 20: the first send and the 2 s and 8 s points"
    );
    // Later ticks and token requests do not present the spent token again, and sign-out
    // does not use it for a logout.
    f.identity.tick().await;
    assert!(f
        .identity
        .access_token(Duration::from_secs(120))
        .await
        .is_none());
    f.identity.logout().await;
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 3);
    assert_eq!(count(&requests, "/v1/auth/logout"), 0);
}

#[tokio::test]
async fn a_window_of_zero_never_sends_a_spent_token_again() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(0), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ResponseTemplate::new(500),
    )
    .await;
    f.identity.refresh(true).await;
    assert_eq!(f.identity.state().await.state, Phase::Expired);
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 1);
}

#[tokio::test]
async fn the_first_send_time_is_stored_before_the_request_leaves() {
    // The refresh route answers only after we have looked into the store.
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .respond_with(ok(pair("REFRESH-2", Some(json!(120)))).set_delay(Duration::from_millis(600)))
        .mount(&f.server)
        .await;
    let identity = f.identity.clone();
    let call = tokio::spawn(async move { identity.refresh(true).await });
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mid = StoredSession::from_blob(&f.store.get(SUB).unwrap());
    assert!(
        mid.first_send_ms.is_some(),
        "mark written while the call is in the air"
    );
    assert_eq!(mid.refresh, REFRESH);
    call.await.unwrap();
    assert_eq!(
        StoredSession::from_blob(&f.store.get(SUB).unwrap()).first_send_ms,
        None
    );
}

async fn kept_with_mark(f: &Fixture, first_send_ms: i64, window: u32) {
    f.store
        .save(
            SUB,
            &StoredSession {
                refresh: REFRESH.into(),
                window_sec: window,
                first_send_ms: Some(first_send_ms),
            }
            .to_blob(),
        )
        .unwrap();
    ProfileFile::in_dir(f.dir.path())
        .write(&super::store::Profile {
            sub: SUB.into(),
            kind: Kind::Adult,
            display_name: Some("Cô Lan".into()),
            email: None,
        })
        .unwrap();
}

#[tokio::test]
async fn a_restart_in_the_middle_resumes_with_the_same_token_when_still_before_the_deadline() {
    let f = fixture().await;
    kept_with_mark(&f, now_ms() - 40_000, 120).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", Some(json!(120)))),
    )
    .await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    restarted.restore().await;
    assert_eq!(restarted.state().await.state, Phase::SignedIn);
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 1);
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[0].body).unwrap(),
        json!({"refreshToken": REFRESH})
    );
}

#[tokio::test]
async fn a_restart_past_the_deadline_or_with_the_clock_set_back_drops_the_session_without_a_call() {
    for first in [now_ms() - 116_000, now_ms() + 60_000] {
        let f = fixture().await;
        kept_with_mark(&f, first, 120).await;
        let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
        restarted.restore().await;
        let state = restarted.state().await;
        assert_eq!(
            (state.state, state.reason.as_deref()),
            (Phase::Expired, Some("refresh_uncertain"))
        );
        assert_eq!(f.store.len(), 0);
        assert!(f.server.received_requests().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn an_item_written_by_the_earlier_version_is_just_a_refresh_token() {
    let f = fixture().await;
    f.store.save(SUB, REFRESH).unwrap();
    ProfileFile::in_dir(f.dir.path())
        .write(&super::store::Profile {
            sub: SUB.into(),
            kind: Kind::Adult,
            display_name: None,
            email: None,
        })
        .unwrap();
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", None)),
    )
    .await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    restarted.restore().await;
    assert_eq!(restarted.state().await.state, Phase::SignedIn);
}

#[tokio::test]
async fn the_access_token_is_for_the_handoff_only_and_never_in_the_public_state() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let token = f
        .identity
        .access_token(Duration::from_secs(120))
        .await
        .unwrap();
    assert_eq!(token.expose(), ACCESS);
    assert_eq!(format!("{token:?}"), "<redacted>");
    assert_no_secrets(&f.events.all_text());
}

#[tokio::test]
async fn a_call_with_the_connection_closed_after_the_request_arrives_reaches_the_server_once() {
    // A raw TCP server reads the request and closes without answering: the HTTP layer must not
    // send the POST again on its own (a refresh token may be shown again only by the schedule).
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let counter = counter.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut got = 0;
                loop {
                    match stream.read(&mut buf[got..]).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => {
                            got += n;
                            if buf[..got].windows(4).any(|w| w == b"\r\n\r\n") {
                                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                return; // dropped: closed without an answer
                            }
                        }
                    }
                }
            });
        }
    });
    let api = ApiClient::new(
        format!("http://{addr}").parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
    );
    let err = api.refresh("TOKEN").await.unwrap_err();
    assert!(
        err.maybe_received(),
        "a closed connection after sending may have been received: {err:?}"
    );
    let err = api.logout("TOKEN").await.unwrap_err();
    assert!(err.maybe_received());
    let err = api.adult_login("a@b.co", "x").await.unwrap_err();
    assert!(err.maybe_received());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        seen.load(std::sync::atomic::Ordering::SeqCst),
        3,
        "one request per call, none repeated"
    );
}

#[tokio::test]
async fn a_connection_that_is_refused_never_left_the_computer() {
    let api = ApiClient::new(
        "http://127.0.0.1:1".parse().unwrap(),
        "9.9.9",
        Duration::from_secs(2),
    );
    let err = api.refresh("TOKEN").await.unwrap_err();
    assert_eq!(err, super::client::ApiFailure::Network);
    assert!(!err.maybe_received());
}

// ---- review F1, F2, F11 ----------------------------------------------------------------------------

#[tokio::test]
async fn a_waiter_that_gives_up_does_not_cut_the_resend_schedule_short() {
    // Window 120; the first answer is lost; the waiter's own limit is far shorter than the
    // schedule. The schedule must still finish: same token, no send after it, pair stored.
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let mut timing = timing();
    timing.waiter_max = Duration::from_millis(5);
    timing.lead = Duration::from_secs(3600); // the access token is always "about to expire"
    let identity = {
        let api = ApiClient::new(
            f.server.uri().parse().unwrap(),
            "9.9.9",
            Duration::from_secs(2),
        );
        let it = Identity::new(
            Some(api),
            f.store.clone(),
            f.dir.path(),
            f.events.clone(),
            timing,
        );
        it.restore().await; // brings the kept session (window 120) back; no refresh route yet
        it
    };
    f.server.reset().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .respond_with(ResponseTemplate::new(502))
        .up_to_n_times(2)
        .mount(&f.server)
        .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", Some(json!(120)))),
    )
    .await;

    let token = identity.access_token(Duration::from_secs(3000)).await;
    assert!(token.is_none(), "the waiter gave up after 5 ms");
    until_stored(&f, "REFRESH-2").await;
    let requests = f.server.received_requests().await.unwrap();
    let bodies: Vec<Value> = requests
        .iter()
        .filter(|r| r.url.path() == "/v1/auth/refresh")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect();
    assert_eq!(bodies.len(), 3, "two lost answers, then the pair");
    assert!(
        bodies
            .iter()
            .all(|b| b == &json!({"refreshToken": REFRESH})),
        "always the same token"
    );
}

async fn until_stored(f: &Fixture, want: &str) {
    for _ in 0..200 {
        if refresh_of(&f.store, SUB).as_deref() == Some(want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the stored token never became {want}");
}

#[tokio::test]
async fn a_redirect_is_never_followed_and_is_not_a_send_of_the_refresh_token() {
    let elsewhere = MockServer::start().await;
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    for status in [301u16, 302, 307, 308] {
        f.server.reset().await;
        mock(
            &f.server,
            "POST",
            "/v1/auth/refresh",
            ResponseTemplate::new(status).insert_header(
                "location",
                format!("{}/v1/auth/refresh", elsewhere.uri()).as_str(),
            ),
        )
        .await;
        f.identity.refresh(true).await;
        // Not rotated, not in the schedule: offline, one request, the token kept.
        assert_eq!(f.identity.state().await.state, Phase::Offline, "{status}");
        assert_eq!(
            count(
                &f.server.received_requests().await.unwrap(),
                "/v1/auth/refresh"
            ),
            1
        );
    }
    assert!(
        elsewhere.received_requests().await.unwrap().is_empty(),
        "nothing was sent to the redirect target"
    );
    // The same for a password.
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ResponseTemplate::new(307).insert_header(
            "location",
            format!("{}/v1/auth/adult/login", elsewhere.uri()).as_str(),
        ),
    )
    .await;
    let g = fixture().await;
    mock(
        &g.server,
        "POST",
        "/v1/auth/adult/login",
        ResponseTemplate::new(307)
            .insert_header("location", format!("{}/x", elsewhere.uri()).as_str()),
    )
    .await;
    assert!(g
        .identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .is_err());
    assert!(elsewhere.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn signing_out_while_a_refresh_is_running_leaves_no_orphan_session_and_no_keychain_item() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens_with_window(json!(120), REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    // The refresh answers slowly with a good pair while the person signs out.
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .respond_with(ok(pair("REFRESH-2", Some(json!(120)))).set_delay(Duration::from_millis(500)))
        .mount(&f.server)
        .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/logout",
        ResponseTemplate::new(204),
    )
    .await;
    let identity = f.identity.clone();
    let refreshing = tokio::spawn(async move { identity.refresh(true).await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    f.identity.logout().await;
    refreshing.await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(f.identity.state().await.state, Phase::Guest);
    assert_eq!(f.store.len(), 0, "no Keychain item left");
    let requests = f.server.received_requests().await.unwrap();
    let logged_out: Vec<Value> = requests
        .iter()
        .filter(|r| r.url.path() == "/v1/auth/logout")
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect();
    let tokens: Vec<&str> = logged_out
        .iter()
        .filter_map(|b| b["refreshToken"].as_str())
        .collect();
    assert!(
        tokens.contains(&"REFRESH-2"),
        "the pair that came back was closed too: {tokens:?}"
    );
}

#[tokio::test]
async fn the_profile_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let mode = std::fs::metadata(f.dir.path().join("identity-profile.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

// ---- review F13 -----------------------------------------------------------------------------------

#[tokio::test]
async fn signing_in_while_a_session_exists_is_refused_before_anything_is_sent() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/login",
        ok(tokens("student", 900_000, "STUDENT-REFRESH")),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD)
        .await
        .unwrap();
    let before = f.identity.state().await;

    // A student (or anybody) over the adult: refused at the Rust layer, whatever the screen does.
    for who in ["tb100001", "other@example.com"] {
        let error = f.identity.login(who, "pw").await.unwrap_err();
        assert_eq!(error.code, "already_signed_in");
    }
    assert_eq!(
        f.identity
            .complete_password_change("x")
            .await
            .unwrap_err()
            .code,
        "already_signed_in"
    );
    assert_eq!(
        f.identity
            .verify_email("a@b.co", "ABC123")
            .await
            .unwrap_err()
            .code,
        "already_signed_in"
    );
    assert_eq!(
        f.identity
            .reset("a@b.co", "ABC123", "newpass")
            .await
            .unwrap_err()
            .code,
        "already_signed_in"
    );

    assert_eq!(
        f.identity.state().await,
        before,
        "still the adult, nothing replaced"
    );
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(
        count(&requests, "/v1/auth/student/login"),
        0,
        "nothing reached the service"
    );
    assert_eq!(count(&requests, "/v1/auth/adult/login"), 1);
    assert_eq!(
        refresh_of(&f.store, SUB).as_deref(),
        Some(REFRESH),
        "the adult's kept session is untouched"
    );

    // After signing out a student can sign in.
    f.identity.logout().await;
    f.identity.login("tb100001", "pw").await.unwrap();
    assert_eq!(f.identity.state().await.kind, Some(Kind::Student));
}

#[tokio::test]
async fn two_sign_ins_racing_keep_the_first_and_close_the_second() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/login"))
        .respond_with(ok(tokens("adult", 900_000, REFRESH)).set_delay(Duration::from_millis(200)))
        .mount(&f.server)
        .await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/logout",
        ResponseTemplate::new(204),
    )
    .await;
    let a = f.identity.clone();
    let b = f.identity.clone();
    let (x, y) = tokio::join!(
        a.login("co.lan@example.com", "p"),
        b.login("co.lan@example.com", "p")
    );
    assert_eq!(
        [x.is_ok(), y.is_ok()].iter().filter(|ok| **ok).count(),
        1,
        "exactly one signed in"
    );
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(
        count(&requests, "/v1/auth/logout"),
        1,
        "the loser's session was closed at the service"
    );
}

#[tokio::test]
async fn an_adults_email_is_kept_with_the_session_a_students_is_not_and_old_files_have_none() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 900_000, REFRESH)),
    )
    .await;
    f.identity
        .login(" co.lan@example.com ", PASSWORD)
        .await
        .unwrap();
    assert_eq!(
        f.identity.email().await.as_deref(),
        Some("co.lan@example.com")
    );
    let file = std::fs::read_to_string(f.dir.path().join("identity-profile.json")).unwrap();
    assert!(file.contains("co.lan@example.com") && !file.contains(PASSWORD));
    // A restart brings the e-mail back with the session.
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(pair("REFRESH-2", None)),
    )
    .await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    restarted.restore().await;
    assert_eq!(
        restarted.email().await.as_deref(),
        Some("co.lan@example.com")
    );

    // A student has no e-mail to keep.
    let g = fixture().await;
    mock(
        &g.server,
        "POST",
        "/v1/auth/student/login",
        ok(tokens("student", 900_000, REFRESH)),
    )
    .await;
    g.identity.login("tb100001", "pw").await.unwrap();
    assert_eq!(g.identity.email().await, None);

    // A profile file written before this field existed still reads.
    let old: super::store::Profile =
        serde_json::from_str(r#"{"sub":"tu_1","kind":"adult","displayName":"Cô Lan"}"#).unwrap();
    assert_eq!(old.email, None);
}

// ---- the e-mail in the public state -----------------------------------------------------------

const EMAIL: &str = "co.lan@example.com";

/// What the last event told the screen.
fn last_event(f: &Fixture) -> (Value, Value) {
    let state = f.events.states().pop().expect("an event");
    (state["state"].clone(), state["email"].clone())
}

/// The session ran out: the screen gets the e-mail to fill in, and nothing of it stays on disk.
async fn assert_expired_with_email(f: &Fixture, identity: &Identity) {
    let state = identity.state().await;
    assert_eq!(state.state, Phase::Expired);
    assert_eq!(state.email.as_deref(), Some(EMAIL));
    assert_eq!(last_event(f), (json!("expired"), json!(EMAIL)));
    assert!(!ProfileFile::in_dir(f.dir.path()).exists());
    assert_eq!(f.store.len(), 0);
    assert!(!format!("{state:?}").contains(EMAIL), "not in a log line");
    // It is not an account the device service could sign in with.
    assert_eq!(identity.email().await, None);
}

async fn expired_by_refresh(answer: ResponseTemplate) -> Fixture {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    assert_eq!(f.identity.state().await.email.as_deref(), Some(EMAIL));
    mock(&f.server, "POST", "/v1/auth/refresh", answer).await;
    f.identity.tick().await;
    f
}

#[tokio::test]
async fn a_session_that_is_gone_keeps_the_email_to_fill_in() {
    let f = expired_by_refresh(refused(401, "SESSION_EXPIRED", json!({}))).await;
    assert_expired_with_email(&f, &f.identity).await;
    let f = expired_by_refresh(refused(403, "ACCOUNT_DISABLED", json!({}))).await;
    assert_expired_with_email(&f, &f.identity).await;
}

#[tokio::test]
async fn a_dropped_refresh_keeps_the_email_to_fill_in() {
    // A proxy's answer: the service may have rotated, and no re-send fits a window of 0.
    let f = fixture().await;
    let mut pair = tokens("adult", 30_000, REFRESH);
    pair["refreshRetryWindowSec"] = json!(0);
    mock(&f.server, "POST", "/v1/auth/adult/login", ok(pair)).await;
    f.identity.login(EMAIL, PASSWORD).await.unwrap();
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ResponseTemplate::new(502),
    )
    .await;
    f.identity.tick().await;
    assert_eq!(
        f.identity.state().await.reason.as_deref(),
        Some("refresh_uncertain")
    );
    assert_expired_with_email(&f, &f.identity).await;
}

#[tokio::test]
async fn a_restart_past_the_resend_deadline_keeps_the_email_to_fill_in() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let profile = ProfileFile::in_dir(f.dir.path()).read().unwrap();
    kept_with_mark(&f, now_ms() - 120_000, 20).await;
    // That helper writes a profile of an older app; put back the one with the e-mail.
    ProfileFile::in_dir(f.dir.path()).write(&profile).unwrap();
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    restarted.restore().await;
    assert_expired_with_email(&f, &restarted).await;
}

#[tokio::test]
async fn expiring_from_the_hand_off_keeps_the_email_and_a_second_time_does_not_lose_it() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    f.identity.expire().await;
    assert_expired_with_email(&f, &f.identity).await;
    f.identity.expire().await;
    assert_expired_with_email(&f, &f.identity).await;
}

#[tokio::test]
async fn signing_out_or_signing_in_again_forgets_the_email_of_the_session_that_ran_out() {
    let f = fixture().await;
    signed_in_near_expiry(&f).await;
    f.identity.expire().await;
    f.identity.logout().await;
    assert_eq!(f.identity.state().await.email, None);
    assert_eq!(last_event(&f), (json!("guest"), Value::Null));

    let g = fixture().await;
    signed_in_near_expiry(&g).await;
    g.identity.expire().await;
    g.server.reset().await;
    mock(
        &g.server,
        "POST",
        "/v1/auth/student/login",
        ok(tokens("student", 900_000, REFRESH)),
    )
    .await;
    g.identity.login("tb100001", "pw").await.unwrap();
    assert_eq!(g.identity.state().await.email, None);
}

#[tokio::test]
async fn a_student_has_no_email_even_after_the_session_ran_out() {
    let f = fixture().await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/student/login",
        ok(tokens("student", 900_000, REFRESH)),
    )
    .await;
    f.identity.login("tb100001", "pw").await.unwrap();
    assert_eq!(f.identity.state().await.email, None);
    f.identity.expire().await;
    assert_eq!(f.identity.state().await.email, None);
}

/// An update of an ad-hoc signed app makes macOS ask for the Keychain password; until it is
/// answered the kept session cannot be read. The person can go on without it.
#[tokio::test]
async fn a_keychain_that_does_not_answer_can_be_left_for_a_new_sign_in() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    f.store.hold(true);
    let restoring = {
        let identity = restarted.clone();
        tokio::spawn(async move { identity.restore_and_announce().await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(restarted.state().await.restoring);
    restarted.give_up_restore().await;
    let state = restarted.state().await;
    assert_eq!((state.state, state.restoring), (Phase::Guest, false));
    // A new sign-in does not wait for the same box either; it is then not kept.
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 600_000, "REFRESH-NEW")),
    )
    .await;
    let started = std::time::Instant::now();
    restarted.login("co.lan@example.com", "pw").await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
    let state = restarted.state().await;
    assert_eq!((state.state, state.remembered), (Phase::SignedIn, false));
    // The answer that comes later does not put the old session over the new one.
    f.store.hold(false);
    restoring.await.unwrap();
    let state = restarted.state().await;
    assert_eq!((state.state, state.remembered), (Phase::SignedIn, false));
}

#[tokio::test]
async fn a_keychain_answered_after_the_wait_was_left_still_restores() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ok(tokens("adult", 600_000, "REFRESH-2")),
    )
    .await;
    f.store.hold(true);
    let restoring = {
        let identity = restarted.clone();
        tokio::spawn(async move { identity.restore_and_announce().await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    restarted.give_up_restore().await;
    f.store.hold(false);
    restoring.await.unwrap();
    assert_eq!(restarted.state().await.state, Phase::SignedIn);
}
