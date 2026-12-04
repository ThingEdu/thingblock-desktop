use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::client::ApiClient;
use super::store::fake::FakeStore;
use super::store::ProfileFile;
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
async fn adult_login_without_remember_keeps_nothing_on_disk_and_asks_a_short_session() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/login"))
        .and(body_partial_json(json!({
            "email": "co.lan@example.com",
            "client": "thingblock-desktop/9.9.9",
            "persist": false
        })))
        .respond_with(ok(tokens("adult", 900_000, REFRESH)))
        .expect(1)
        .mount(&f.server)
        .await;

    let outcome = f
        .identity
        .login(" co.lan@example.com ", PASSWORD, false)
        .await
        .unwrap();

    assert_eq!(outcome, LoginOutcome::SignedIn);
    let state = f.identity.state().await;
    assert_eq!(state.state, Phase::SignedIn);
    assert_eq!(state.display_name.as_deref(), Some("Cô Lan"));
    assert!(!state.remembered);
    assert_eq!(f.store.len(), 0, "nothing in the secret store");
    assert!(
        !ProfileFile::in_dir(f.dir.path()).exists(),
        "no profile on disk"
    );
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
        .login("co.lan@example.com", PASSWORD, true)
        .await
        .unwrap();

    assert!(f.identity.state().await.remembered);
    assert_eq!(
        f.store.get(SUB).as_deref(),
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
        .login("co.lan@example.com", PASSWORD, true)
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
        .login("co.lan@example.com", PASSWORD, true)
        .await
        .unwrap();

    assert!(f.identity.state().await.remembered);
    assert_eq!(
        f.store.get(SUB).as_deref(),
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
            json!({"login": "tb100001", "persist": false}),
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
        f.identity.login("tb100001", PASSWORD, false).await.unwrap(),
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
        .login("co.lan@example.com", PASSWORD, false)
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

    let outcome = f
        .identity
        .login("tb100001", "tam-thoi", true)
        .await
        .unwrap();
    assert!(matches!(outcome, LoginOutcome::PasswordChange { .. }));
    assert_eq!(f.identity.state().await.state, Phase::Guest);
    assert!(
        !serde_json::to_string(&outcome)
            .unwrap()
            .contains("CHANGE-TICKET"),
        "the ticket stays in Rust"
    );

    f.identity
        .complete_password_change("mat-khau-moi", true)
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
    f.identity.login("tb100001", "x", false).await.unwrap();

    let error = f
        .identity
        .complete_password_change("mat-khau-moi", false)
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
    f.identity.login("tb100001", "x", false).await.unwrap();

    let error = f
        .identity
        .complete_password_change("123456", false)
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
        .complete_password_change("mat-khau-tot", false)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_code_from_the_mail_is_normalised_and_signs_in_with_persist() {
    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/verify-email"))
        .and(body_partial_json(json!({"email": "co.lan@example.com", "code": "ABC123", "client": "thingblock-desktop/9.9.9", "persist": false})))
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
        .verify_email("co.lan@example.com", " abc-123 ", false)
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
        .verify_email("co.lan@example.com", "12345", false)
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
        .verify_email("co.lan@example.com", "ABC123", false)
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
        .and(body_partial_json(json!({"code": "ABC123", "newPassword": "mat-khau-moi", "client": "thingblock-desktop/9.9.9", "persist": false})))
        .respond_with(ok({
            let mut t = tokens("adult", 900_000, REFRESH);
            t["status"] = json!("signed_in");
            t
        }))
        .mount(&f.server)
        .await;
    let result = f
        .identity
        .reset("co.lan@example.com", "abc123", "mat-khau-moi", false)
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
        .reset("co.lan@example.com", "ABC123", "mat-khau-moi", false)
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
    let error = identity.login("a@b.co", "x", false).await.unwrap_err();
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
        identity.login("a@b.co", "x", false).await.unwrap_err().code,
        "offline"
    );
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
        f.identity
            .login("a@b.co", "x", false)
            .await
            .unwrap_err()
            .code,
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
    let call = tokio::spawn(async move { identity.login("a@b.co", "x", false).await });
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

async fn signed_in_near_expiry(f: &Fixture, remember: bool) {
    mock(
        &f.server,
        "POST",
        "/v1/auth/adult/login",
        ok(tokens("adult", 30_000, REFRESH)),
    )
    .await;
    f.identity
        .login("co.lan@example.com", PASSWORD, remember)
        .await
        .unwrap();
    f.server.reset().await;
}

#[tokio::test]
async fn five_callers_that_need_a_refresh_cause_exactly_one() {
    let f = fixture().await;
    signed_in_near_expiry(&f, false).await;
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
        .login("co.lan@example.com", PASSWORD, false)
        .await
        .unwrap();
    f.identity.tick().await;
    let requests = f.server.received_requests().await.unwrap();
    assert_eq!(count(&requests, "/v1/auth/refresh"), 0);
}

#[tokio::test]
async fn a_remembered_session_keeps_the_rotated_refresh_token_in_the_secret_store() {
    let f = fixture().await;
    signed_in_near_expiry(&f, true).await;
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

    assert_eq!(f.store.get(SUB).as_deref(), Some("REFRESH-2"));
}

#[tokio::test]
async fn a_session_the_service_no_longer_knows_expires_and_everything_is_forgotten() {
    let f = fixture().await;
    signed_in_near_expiry(&f, true).await;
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
    signed_in_near_expiry(&f, false).await;
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ResponseTemplate::new(503),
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
    signed_in_near_expiry(f, true).await;
    mock(&f.server, "POST", "/v1/auth/refresh", response).await;
    f.identity.tick().await;
    f.identity.state().await
}

#[tokio::test]
async fn a_proxy_or_misconfiguration_answer_never_signs_anyone_out() {
    // 400 BAD_REQUEST (public door without its IP header), a bare 404, a 400 about another field,
    // a 502 page: none of these says the session ended.
    for response in [
        refused(400, "BAD_REQUEST", json!({})),
        ResponseTemplate::new(404),
        refused(
            400,
            "VALIDATION_FAILED",
            json!({"fields": [{"field": "email", "rule": "format"}]}),
        ),
        ResponseTemplate::new(502).set_body_string("<html>bad gateway</html>"),
        refused(429, "RATE_LIMITED", json!({})),
    ] {
        let f = fixture().await;
        let state = refresh_answered(&f, response).await;
        assert_eq!(state.state, Phase::Offline, "still signed in");
        assert_eq!(
            f.store.get(SUB).as_deref(),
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
    signed_in_near_expiry(&f, true).await;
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
        .login("co.lan@example.com", PASSWORD, true)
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
    assert_eq!(f.store.get(SUB).as_deref(), Some("REFRESH-2"));
}

#[tokio::test]
async fn start_up_without_network_shows_the_remembered_name_as_offline() {
    let f = fixture().await;
    remembered_on_disk(&f).await;
    let restarted = new_identity(&f.server, &f.store, &f.events, &f.dir);
    // No refresh route mounted: the mock server answers 404, which is not a network, so use 503.
    mock(
        &f.server,
        "POST",
        "/v1/auth/refresh",
        ResponseTemplate::new(503),
    )
    .await;

    restarted.restore().await;

    let state = restarted.state().await;
    assert_eq!(state.state, Phase::Offline);
    assert_eq!(state.display_name.as_deref(), Some("Cô Lan"));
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

    f.identity
        .login("khac@example.com", PASSWORD, false)
        .await
        .unwrap();

    assert_eq!(f.store.len(), 0, "the other person is no longer remembered");
    assert!(!ProfileFile::in_dir(f.dir.path()).exists());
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
    let wrong = identity
        .login(&email, "sai-mat-khau", false)
        .await
        .unwrap_err();
    assert!(
        matches!(wrong.code.as_str(), "invalid_credentials" | "busy"),
        "{wrong:?}"
    );

    // Not activated yet: the code screen. Then the code from the (fake) mailbox signs in.
    let outcome = identity.login(&email, "matkhau-1", true).await.unwrap();
    assert_eq!(
        outcome,
        LoginOutcome::NeedCode {
            email: email.clone()
        }
    );
    let code = outbox("verify").await;
    let result = identity
        .verify_email(&email, &code.to_lowercase(), true)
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
        .reset(&email, &reset_code, "mat-khau-moi-2", false)
        .await
        .unwrap();
    assert_eq!(result, ResetResult::SignedIn);
    assert_eq!(identity.state().await.state, Phase::SignedIn);
    assert_no_secrets(&events.all_text());
    println!("live flows ok for {email}");
}
