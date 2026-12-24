//! Against a fake account service and projects API (wiremock): no real server is ever called.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::client::{percent_encode, sha256_hex, ProjectsClient, Timing};
use super::*;
use crate::identity::client::ApiClient;
use crate::identity::store::fake::FakeStore;
use crate::identity::{Events, Identity};

const A: &str = "tu_aaaaaaaa";
const B: &str = "tu_bbbbbbbb";
const ID: &str = "11111111-2222-4333-8444-555555555555";
const BYTES: &[u8] = b"PK\x03\x04project";

struct Quiet;
impl Events for Quiet {
    fn changed(&self, _: &PublicState) {}
}

struct App {
    server: MockServer,
    identity: Identity,
    projects: Projects,
    _dir: tempfile::TempDir,
}

fn timing() -> Timing {
    Timing {
        call: Duration::from_secs(2),
        content: Duration::from_secs(5),
        unit: Duration::from_millis(100),
    }
}

async fn app() -> App {
    let server = MockServer::start().await;
    // A sign-in answers with the account named by the e-mail; its token says whose it is.
    Mock::given(method("POST"))
        .and(path("/v1/auth/adult/login"))
        .respond_with(|request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            let email = body["email"].as_str().unwrap();
            let sub = if email.starts_with('a') { A } else { B };
            let kind = if email.contains("student") {
                "student"
            } else {
                "adult"
            };
            ok(json!({
                "accessToken": {"token": format!("ACCESS-{sub}"), "expiresAt": now_ms() + 900_000},
                "refreshToken": format!("REFRESH-{sub}"),
                "account": {"sub": sub, "kind": kind, "displayName": "Cô Lan", "roles": []}
            }))
        })
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/logout"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let base: reqwest::Url = server.uri().parse().unwrap();
    let api = ApiClient::new(base.clone(), "9.9.9", Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::new(
        Some(api),
        Arc::new(FakeStore::default()),
        dir.path(),
        Arc::new(Quiet),
        crate::identity::Timing::default(),
    );
    identity.restore_and_announce().await;
    let projects = Projects::new(Some(ProjectsClient::new(base, "9.9.9", timing())));
    App {
        server,
        identity,
        projects,
        _dir: dir,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn ok(data: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"ok": true, "data": data}))
}

fn refused(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status)
        .set_body_json(json!({"ok": false, "error": {"code": code, "message": "x"}}))
}

fn stored(rev: u64) -> ResponseTemplate {
    ok(
        json!({"id": ID, "title": "Xe", "rev": rev, "sizeBytes": 11, "updatedAt": "2026-12-24T03:02:00Z"}),
    )
}

impl App {
    async fn sign_in(&self, email: &str) {
        self.identity.login(email, "pw").await.unwrap();
    }

    /// Every request to the projects API: method, path, headers.
    async fn calls(&self) -> Vec<Request> {
        self.server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.url.path().starts_with("/v1/projects"))
            .collect()
    }

    async fn on(&self, verb: &str, pattern: &str, response: ResponseTemplate, times: u64) {
        Mock::given(method(verb))
            .and(path_regex(pattern.to_string()))
            .respond_with(response)
            .up_to_n_times(times)
            .mount(&self.server)
            .await;
    }

    async fn save(&self, doc: Option<String>, overwrite: Option<u64>) -> Result<Saved, Problem> {
        let request = SaveRequest {
            title: "Xe dò line".into(),
            doc,
            overwrite_rev: overwrite,
        };
        self.projects
            .save(&self.identity, false, request, BYTES)
            .await
    }
}

fn header<'a>(request: &'a Request, name: &str) -> &'a str {
    request.headers.get(name).unwrap().to_str().unwrap()
}

/// For the editor's own contract test (`SHELL_CLOUD_CONTRACT_DIR`, see its `shell-cloud`).
fn contract_file(name: &str, value: &impl serde::Serialize) {
    if let Some(dir) = std::env::var_os("SHELL_CLOUD_CONTRACT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join(name),
            serde_json::to_vec_pretty(value).unwrap(),
        )
        .unwrap();
    }
}

#[tokio::test]
async fn a_first_save_creates_and_the_next_writes_on_top() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("PUT", "/content$", stored(1), 1).await;
    app.on("PUT", "/content$", stored(2), 1).await;

    let first = app.save(None, None).await.unwrap();
    assert_eq!(first.rev, 1);
    contract_file("saved-new.json", &first);
    let second = app.save(Some(first.doc.clone()), None).await.unwrap();
    assert_eq!((second.rev, &second.doc), (2, &first.doc));

    let calls = app.calls().await;
    let [one, two] = [&calls[0], &calls[1]];
    assert_eq!(header(one, "authorization"), format!("Bearer ACCESS-{A}"));
    assert_eq!(header(one, "x-base-rev"), "0");
    assert_eq!(header(two, "x-base-rev"), "1");
    assert_eq!(header(one, "content-type"), "application/octet-stream");
    assert_eq!(header(one, "x-content-sha256"), sha256_hex(BYTES));
    assert_eq!(header(one, "x-project-title"), percent_encode("Xe dò line"));
    assert_eq!(one.body, BYTES);
    assert_eq!(one.url.path(), two.url.path(), "the same project");
    let id = one.url.path().split('/').nth(3).unwrap();
    assert!(is_project_id(id), "{id}");
}

#[tokio::test]
async fn overwrite_uses_the_version_the_conflict_named() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("PUT", "/content$", stored(1), 1).await;
    let conflict = ResponseTemplate::new(409).set_body_json(json!({"ok": false, "error": {
        "code": "PROJECT_CONFLICT", "message": "x",
        "details": {"rev": 4, "updatedAt": "2026-12-24T03:02:00Z"}}}));
    app.on("PUT", "/content$", conflict, 1).await;
    app.on("PUT", "/content$", stored(5), 1).await;

    let first = app.save(None, None).await.unwrap();
    let problem = app.save(Some(first.doc.clone()), None).await.unwrap_err();
    assert_eq!(
        (problem.code.as_str(), problem.rev),
        ("PROJECT_CONFLICT", Some(4))
    );
    assert_eq!(problem.doc, None, "the page already has this card");
    contract_file("failure-conflict.json", &problem);
    let saved = app.save(Some(first.doc), Some(4)).await.unwrap();
    assert_eq!(saved.rev, 5);
    assert_eq!(header(&app.calls().await[2], "x-base-rev"), "4");
}

#[tokio::test]
async fn a_busy_service_is_asked_exactly_once_more() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let busy = refused(503, "UNAVAILABLE").insert_header("Retry-After", "2");
    app.on("PUT", "/content$", busy.clone(), 1).await;
    app.on("PUT", "/content$", stored(1), 1).await;
    let began = std::time::Instant::now();
    assert_eq!(app.save(None, None).await.unwrap().rev, 1);
    assert!(
        began.elapsed() >= Duration::from_millis(200),
        "waits Retry-After"
    );
    assert!(
        began.elapsed() < Duration::from_millis(1500),
        "plus at most two more"
    );
    let calls = app.calls().await;
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].url.path(), calls[1].url.path());
    assert_eq!(
        header(&calls[1], "x-base-rev"),
        "0",
        "the same request again"
    );

    app.server.reset().await;
    app.on("PUT", "/content$", busy, 10).await;
    let problem = app.save(None, None).await.unwrap_err();
    assert_eq!(problem.code, "UNAVAILABLE");
    assert_eq!(app.calls().await.len(), 2, "once, no more");
}

#[tokio::test]
async fn nothing_else_is_sent_again() {
    for (status, code, retry_after) in [
        (429, "RATE_LIMITED", true),
        (507, "STORAGE_FULL", false),
        (409, "PROJECT_CONFLICT", false),
        (503, "UNAVAILABLE", false),
    ] {
        let app = app().await;
        app.sign_in("a@example.com").await;
        let mut answer = refused(status, code);
        if retry_after {
            answer = answer.insert_header("Retry-After", "1");
        }
        app.on("PUT", "/content$", answer, 10).await;
        assert_eq!(app.save(None, None).await.unwrap_err().code, code);
        assert_eq!(app.calls().await.len(), 1, "{code}");
    }
}

#[tokio::test]
async fn every_error_of_the_service_reaches_the_page() {
    for (status, code) in [
        (413, "PROJECT_TOO_LARGE"),
        (409, "PROJECT_LIMIT_REACHED"),
        (404, "PROJECT_NOT_FOUND"),
        (400, "PROJECT_INVALID"),
        (400, "VALIDATION_FAILED"),
        (403, "PROJECTS_NOT_ALLOWED"),
        (507, "STORAGE_FULL"),
        (403, "ACCOUNT_DISABLED"),
    ] {
        let app = app().await;
        app.sign_in("a@example.com").await;
        app.on("PUT", "/content$", refused(status, code), 1).await;
        let problem = app.save(None, None).await.unwrap_err();
        assert_eq!(problem.code, code);
        if code == "PROJECT_LIMIT_REACHED" {
            assert_eq!(problem.max_projects, Some(100));
            contract_file("failure-limit.json", &problem);
        }
    }
}

#[tokio::test]
async fn a_server_without_the_feature_only_takes_the_cloud_away() {
    for (status, code) in [
        (404, "FEATURE_DISABLED"),
        (404, "NOT_FOUND"),
        (403, "FORBIDDEN"),
    ] {
        let app = app().await;
        app.sign_in("a@example.com").await;
        app.on("GET", "^/v1/projects$", refused(status, code), 9)
            .await;
        app.on("PUT", "/content$", refused(status, code), 9).await;
        let state = app.projects.cloud_state(&app.identity, false).await;
        assert_eq!(
            (state.can_save, state.reason),
            (false, Some("unavailable")),
            "{code}"
        );
        assert_eq!(state.account_label.as_deref(), Some("a@example.com"));
        if code != "FORBIDDEN" {
            assert_eq!(
                app.projects.list(&app.identity).await.unwrap_err().code,
                "off"
            );
        }
    }
    // An old proxy that answers a bare page.
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("GET", "^/v1/projects$", ResponseTemplate::new(404), 9)
        .await;
    let state = app.projects.cloud_state(&app.identity, false).await;
    assert_eq!((state.can_save, state.reason), (false, Some("unavailable")));
}

/// F78: the real server answers `/v1/projects` with a 404 and no body at all. That is a server
/// without saved projects, so the home screen hides them; it is not a list that failed to load.
#[tokio::test]
async fn an_empty_404_to_the_list_means_the_server_has_no_saved_projects() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("GET", "^/v1/projects$", ResponseTemplate::new(404), 9)
        .await;
    assert_eq!(
        app.projects.list(&app.identity).await.unwrap_err().code,
        "off"
    );

    // A gateway's page is still an answer that says nothing.
    let other = self::app().await;
    other.sign_in("a@example.com").await;
    let page = ResponseTemplate::new(404).set_body_string("<html>Not Found</html>");
    other.on("GET", "^/v1/projects$", page, 9).await;
    assert_eq!(
        other.projects.list(&other.identity).await.unwrap_err().code,
        "UNAVAILABLE"
    );

    // Only the list decides that: a save that gets an empty 404 is still just not saved.
    let saving = self::app().await;
    saving.sign_in("a@example.com").await;
    saving
        .on("PUT", "/content$", ResponseTemplate::new(404), 9)
        .await;
    assert_eq!(
        saving.save(None, None).await.unwrap_err().code,
        "UNAVAILABLE"
    );
}

#[tokio::test]
async fn the_cloud_state_says_who_may_save() {
    let listing = |can: bool| {
        ok(
            json!({"projects": [], "canSave": can, "limits": {"maxProjects": 100, "maxBytes": 5242880}}),
        )
    };
    let app = app().await;
    let signed_out = app.projects.cloud_state(&app.identity, false).await;
    assert_eq!(signed_out.reason, Some("signed_out"));
    contract_file("state-signed-out.json", &signed_out);

    app.sign_in("a@example.com").await;
    app.on("GET", "^/v1/projects$", listing(true), 1).await;
    let can = app.projects.cloud_state(&app.identity, false).await;
    assert!(can.can_save);
    assert_eq!(can.account_label.as_deref(), Some("a@example.com"));
    contract_file("state-can-save.json", &can);

    app.on("GET", "^/v1/projects$", listing(false), 1).await;
    let cannot = app.projects.cloud_state(&app.identity, false).await;
    assert_eq!(cannot.reason, Some("not_allowed"));

    // F49: the window holds the work of somebody else.
    let before = app.calls().await.len();
    let foreign = app.projects.cloud_state(&app.identity, true).await;
    assert_eq!(
        (
            foreign.can_save,
            foreign.reason,
            foreign.account_label.clone()
        ),
        (false, Some("other_account"), None)
    );
    assert_eq!(app.calls().await.len(), before);
    contract_file("state-other-account.json", &foreign);

    let student = self::app().await;
    student.sign_in("a-student@example.com").await;
    student.on("GET", "^/v1/projects$", listing(false), 1).await;
    let state = student.projects.cloud_state(&student.identity, false).await;
    assert_eq!(state.reason, Some("student"));
    contract_file("state-student.json", &state);
}

#[tokio::test]
async fn without_a_network_the_cloud_is_locked_and_says_offline() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let projects = Projects::new(Some(ProjectsClient::new(
        "http://127.0.0.1:1".parse().unwrap(),
        "9.9.9",
        timing(),
    )));
    let state = projects.cloud_state(&app.identity, false).await;
    assert_eq!(state.reason, Some("offline"));
    contract_file("state-offline.json", &state);
    let request = SaveRequest {
        title: "Xe".into(),
        ..SaveRequest::default()
    };
    let problem = projects
        .save(&app.identity, false, request, BYTES)
        .await
        .unwrap_err();
    assert_eq!(problem.code, "offline");
    assert!(problem.doc.is_some(), "a retry makes no second project");
    contract_file("failure-offline.json", &problem);
}

#[tokio::test]
async fn a_lost_save_is_sent_again_to_the_same_project() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("PUT", "/content$", ResponseTemplate::new(502), 1)
        .await;
    app.on("PUT", "/content$", stored(1), 1).await;
    let problem = app.save(None, None).await.unwrap_err();
    assert_eq!(problem.code, "UNAVAILABLE");
    let saved = app.save(problem.doc, None).await.unwrap();
    assert_eq!(saved.rev, 1);
    let calls = app.calls().await;
    assert_eq!(calls[0].url.path(), calls[1].url.path());
    assert_eq!(header(&calls[1], "x-base-rev"), "0");
}

#[tokio::test]
async fn what_one_person_saved_is_never_written_by_the_next() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("PUT", "/content$", stored(1), 9).await;
    let of_a = app.save(None, None).await.unwrap();
    app.identity.expire().await;
    let ended = app.save(Some(of_a.doc.clone()), None).await.unwrap_err();
    assert_eq!(ended.code, "SESSION_EXPIRED");
    app.sign_in("b@example.com").await;

    let problem = app.save(Some(of_a.doc.clone()), None).await.unwrap_err();
    assert_eq!(problem.code, "other_account");
    contract_file("failure-other-account.json", &problem);
    // The window itself is A's: not even a new project is made for B from it.
    let request = SaveRequest {
        title: "Xe".into(),
        ..SaveRequest::default()
    };
    let new = app
        .projects
        .save(&app.identity, true, request, BYTES)
        .await
        .unwrap_err();
    assert_eq!(new.code, "other_account");
    assert_eq!(app.calls().await.len(), 1, "only A's own save ever left");
}

#[tokio::test]
async fn an_account_that_changes_while_a_call_runs_gets_nothing_of_it() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let slow = ok(json!({"projects": [], "canSave": true})).set_delay(Duration::from_millis(400));
    app.on("GET", "^/v1/projects$", slow, 1).await;
    let (list, ()) = tokio::join!(app.projects.list(&app.identity), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        app.identity.expire().await;
        app.sign_in("b@example.com").await;
    });
    assert_eq!(list.unwrap_err().code, "other_account");
}

#[tokio::test]
async fn an_expired_token_is_refreshed_once_and_the_call_sent_again() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    Mock::given(method("GET"))
        .and(path("/v1/me"))
        .respond_with(refused(401, "AUTH_REQUIRED"))
        .mount(&app.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/auth/refresh"))
        .respond_with(ok(json!({
            "accessToken": {"token": "ACCESS-new", "expiresAt": now_ms() + 900_000},
            "refreshToken": "REFRESH-new",
            "account": {"sub": A, "kind": "adult", "displayName": "Cô Lan", "roles": []}
        })))
        .mount(&app.server)
        .await;
    app.on("GET", "^/v1/projects$", refused(401, "TOKEN_EXPIRED"), 1)
        .await;
    app.on(
        "GET",
        "^/v1/projects$",
        ok(json!({"projects": [], "canSave": true})),
        1,
    )
    .await;
    assert!(app.projects.list(&app.identity).await.unwrap().can_save);
    assert_eq!(
        header(&app.calls().await[1], "authorization"),
        "Bearer ACCESS-new"
    );
}

#[tokio::test]
async fn a_session_the_service_no_longer_knows_ends_in_the_app_too() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("GET", "^/v1/projects$", refused(401, "SESSION_EXPIRED"), 1)
        .await;
    assert_eq!(
        app.projects.list(&app.identity).await.unwrap_err().code,
        "SESSION_EXPIRED"
    );
    assert_eq!(app.identity.state().await.state, Phase::Expired);
}

#[tokio::test]
async fn an_opened_project_is_checked_and_saved_back_to_itself() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let content = |sha: String| {
        ResponseTemplate::new(200)
            .set_body_bytes(BYTES)
            .insert_header("X-Project-Rev", "3")
            .insert_header("X-Content-Sha256", sha.as_str())
    };
    app.on("GET", "/content$", content("0".repeat(64)), 1).await;
    assert_eq!(
        app.projects
            .open(&app.identity, ID, "Xe")
            .await
            .unwrap_err()
            .code,
        "UNAVAILABLE",
        "a damaged download is not opened"
    );
    app.on("GET", "/content$", content(sha256_hex(BYTES)), 1)
        .await;
    let intent = app.projects.open(&app.identity, ID, "Xe").await.unwrap();
    assert_eq!(intent.content, BYTES);
    contract_file(
        "open-project.json",
        &json!({"doc": intent.doc, "title": intent.title, "content": "UEsDBHByb2plY3Q="}),
    );
    app.on("PUT", "/content$", stored(4), 1).await;
    app.save(Some(intent.doc), None).await.unwrap();
    let calls = app.calls().await;
    let put = calls.last().unwrap();
    assert_eq!(put.url.path(), format!("/v1/projects/{ID}/content"));
    assert_eq!(header(put, "x-base-rev"), "3");
}

#[tokio::test]
async fn a_new_name_and_a_deletion_name_one_project() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    app.on("PATCH", "^/v1/projects/", stored(1), 1).await;
    app.on("DELETE", "^/v1/projects/", ResponseTemplate::new(204), 1)
        .await;
    assert_eq!(
        app.projects
            .rename(&app.identity, ID, "  Xe  ")
            .await
            .unwrap()
            .rev,
        1
    );
    app.projects.delete(&app.identity, ID).await.unwrap();
    let calls = app.calls().await;
    assert_eq!(calls[0].url.path(), format!("/v1/projects/{ID}"));
    assert_eq!(
        serde_json::from_slice::<Value>(&calls[0].body).unwrap(),
        json!({"title": "Xe"})
    );
    // The id comes from the webview: only the one spelling of a project id is used in a path.
    for bad in ["..", "x", "11111111-2222-4333-8444-55555555555A", ""] {
        assert!(
            app.projects.delete(&app.identity, bad).await.is_err(),
            "{bad}"
        );
    }
    assert!(app.projects.rename(&app.identity, ID, "   ").await.is_err());
    assert_eq!(app.calls().await.len(), 2);
}

#[tokio::test]
async fn a_project_over_the_limit_is_not_sent() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let big = vec![b'P'; 5 * 1024 * 1024 + 1];
    let request = SaveRequest {
        title: "Xe".into(),
        ..SaveRequest::default()
    };
    let problem = app
        .projects
        .save(&app.identity, false, request, &big)
        .await
        .unwrap_err();
    assert_eq!(problem.code, "PROJECT_TOO_LARGE");
    assert!(app.calls().await.is_empty());
}

#[tokio::test]
async fn a_cancel_after_the_bytes_arrived_still_counts() {
    let app = app().await;
    let round = app.projects.cancel_round();
    app.projects.cancel_open();
    assert_ne!(app.projects.cancel_round(), round);
    // The command hands this round to the window, which asks it last (F87).
    let command = include_str!("commands.rs");
    assert!(command.contains("projects.cancel_round() == round"));
    let windows = include_str!("../windows.rs");
    let open = windows
        .split("pub async fn open_editor_for")
        .nth(1)
        .unwrap();
    let wanted = open.find("if !still_wanted()").unwrap();
    assert!(wanted < open.find(".set(sub, intent)").unwrap());
}

#[tokio::test]
async fn an_open_that_was_cancelled_hands_over_nothing() {
    let app = app().await;
    app.sign_in("a@example.com").await;
    let id = "8e79b224-1eb5-4b39-b6ba-2e128cc8f8ee";
    let slow = ResponseTemplate::new(200)
        .set_body_bytes(BYTES)
        .insert_header("x-content-sha256", sha256_hex(BYTES).as_str())
        .insert_header("x-project-rev", "1")
        .set_delay(Duration::from_millis(300));
    app.on("GET", "/content$", slow, 2).await;
    let (opened, ()) = tokio::join!(app.projects.open(&app.identity, id, "Xe"), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        app.projects.cancel_open();
    });
    assert_eq!(opened.unwrap_err().code, "cancelled");
    // The next one is not touched by that.
    assert!(app.projects.open(&app.identity, id, "Xe").await.is_ok());
}
