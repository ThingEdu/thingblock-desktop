//! Adding a Mesh device (T-448): who may, what leaves the shell, and every way out cancels.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::device_service::pairing::{self, Step};
use crate::identity::client::Kind;
use crate::identity::{Phase, PublicState as Shell};

fn written(config: &Config) -> Vec<Value> {
    std::fs::read_to_string(config.data_dir.join("pair.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn commands_of(config: &Config) -> Vec<String> {
    written(config)
        .iter()
        .map(|c| c["cmd"].as_str().unwrap().to_string())
        .collect()
}

fn steps(f: &Fixture) -> Vec<String> {
    f.recorder
        .1
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.step.clone())
        .collect()
}

async fn home() -> Fixture {
    signed_in_fixture("places", fast()).await
}

fn always(shell: Shell) -> impl Fn() -> std::future::Ready<Shell> {
    move || std::future::ready(shell.clone())
}

async fn started(f: &Fixture) -> String {
    let current = always(adult("tu_a"));
    let hubs = pairing::hubs_for(&f.service, &current).await.unwrap();
    assert_eq!(hubs.len(), 1);
    let chosen = || steps(f).iter().filter(|s| *s == "choose").count();
    let before = chosen();
    let session = pairing::start_for(&f.service, &current, &hubs[0].id)
        .await
        .unwrap();
    until("the devices to choose from", || chosen() > before).await;
    session
}

fn every_step(session: &str) -> Vec<Step> {
    let session = session.to_string();
    vec![
        Step::Scan {
            session: session.clone(),
        },
        Step::Select {
            session: session.clone(),
            candidate: "c1".into(),
            confirm: true,
        },
        Step::Finish {
            session,
            name: "Den moi".into(),
            room: None,
        },
    ]
}

#[tokio::test]
async fn an_adult_adds_a_device_and_sees_each_step() {
    let f = home().await;
    let current = always(adult("tu_a"));
    let session = started(&f).await;
    let seen = f.recorder.1.lock().unwrap().last().cloned().unwrap();
    assert_eq!(seen.session, session);
    assert_eq!(seen.candidates[0].name, "AT20 moi");
    assert_eq!(seen.candidates[0].suffix.as_deref(), Some("9F01"));
    let select = Step::Select {
        session: session.clone(),
        candidate: "c1".into(),
        confirm: true,
    };
    pairing::step_for(&f.service, &current, select)
        .await
        .unwrap();
    until("naming", || steps(&f).iter().any(|s| s == "naming")).await;
    let finish = Step::Finish {
        session,
        name: "  Den moi ".into(),
        room: Some("r1".into()),
    };
    pairing::step_for(&f.service, &current, finish)
        .await
        .unwrap();
    until("done", || steps(&f).iter().any(|s| s == "done")).await;
    let done = f.recorder.1.lock().unwrap().last().cloned().unwrap();
    assert_eq!(done.device_id.as_deref(), Some("new1"));
    assert!(done.may_have_changed);
    let list = commands::list_for_shell(&f.service, &adult("tu_a"))
        .await
        .unwrap();
    assert!(list.devices.iter().any(|d| d.name == "Den moi"));
    assert_eq!(
        written(&f.config).last().unwrap(),
        &json!({"cmd": "pair_finish", "session": "p1", "name": "Den moi", "room": "r1"})
    );
    // Over: nothing is left to cancel.
    f.service.cancel_pairing().await;
    assert!(!commands_of(&f.config).contains(&"pair_cancel".to_string()));
    f.service.stop().await;
}

#[tokio::test]
async fn choosing_a_device_writes_to_the_controller_so_it_needs_the_confirmation() {
    let f = home().await;
    let session = started(&f).await;
    let select = Step::Select {
        session,
        candidate: "c1".into(),
        confirm: false,
    };
    assert_eq!(
        pairing::step_for(&f.service, &always(adult("tu_a")), select).await,
        Err("confirm")
    );
    assert!(!commands_of(&f.config).contains(&"pair_select".to_string()));
    f.service.stop().await;
}

#[tokio::test]
async fn an_empty_or_taken_name_is_not_sent() {
    let f = home().await;
    let session = started(&f).await;
    for (name, code) in [(" ", "empty_name"), ("neo one-2", "name_taken")] {
        let finish = Step::Finish {
            session: session.clone(),
            name: name.into(),
            room: None,
        };
        assert_eq!(
            pairing::step_for(&f.service, &always(adult("tu_a")), finish).await,
            Err(code)
        );
    }
    assert!(!commands_of(&f.config).contains(&"pair_finish".to_string()));
    f.service.stop().await;
}

fn others() -> Vec<Shell> {
    let mut student = adult("tu_a");
    student.kind = Some(Kind::Student);
    let mut guest = adult("tu_a");
    guest.state = Phase::Guest;
    vec![student, guest, adult("tu_b")]
}

#[tokio::test]
async fn nobody_else_can_look_for_start_or_drive_an_addition() {
    let f = home().await;
    for shell in others() {
        let current = always(shell);
        assert_eq!(
            pairing::hubs_for(&f.service, &current).await.err(),
            Some("not_signed_in")
        );
        assert_eq!(
            pairing::start_for(&f.service, &current, "gw").await.err(),
            Some("not_signed_in")
        );
    }
    assert!(written(&f.config).is_empty());
    let session = started(&f).await;
    let before = written(&f.config).len();
    for shell in others() {
        for step in every_step(&session) {
            assert_eq!(
                pairing::step_for(&f.service, &always(shell.clone()), step).await,
                Err("not_signed_in")
            );
        }
    }
    assert_eq!(written(&f.config).len(), before);
    f.service.stop().await;
}

fn changing(then: Shell) -> impl Fn() -> std::future::Ready<Shell> {
    let looks = AtomicUsize::new(0);
    move || {
        std::future::ready(match looks.fetch_add(1, Ordering::SeqCst) {
            0 => adult("tu_a"),
            _ => then.clone(),
        })
    }
}

#[tokio::test]
async fn an_account_that_changes_between_the_press_and_the_send_sends_nothing() {
    let f = home().await;
    for then in others() {
        assert_eq!(
            pairing::hubs_for(&f.service, &changing(then.clone()))
                .await
                .err(),
            Some("not_signed_in")
        );
    }
    assert!(written(&f.config).is_empty());
    let session = started(&f).await;
    let before = written(&f.config).len();
    for then in others() {
        assert_eq!(
            pairing::start_for(&f.service, &changing(then.clone()), "gw")
                .await
                .err(),
            Some("not_signed_in")
        );
        for step in every_step(&session) {
            assert_eq!(
                pairing::step_for(&f.service, &changing(then.clone()), step).await,
                Err("not_signed_in")
            );
        }
    }
    assert_eq!(written(&f.config).len(), before);
    f.service.stop().await;
}

fn cancels(f: &Fixture) -> usize {
    commands_of(&f.config)
        .iter()
        .filter(|c| *c == "pair_cancel")
        .count()
}

#[tokio::test]
async fn closing_the_screen_cancels_and_says_nothing_more() {
    let f = home().await;
    started(&f).await;
    let seen = steps(&f).len();
    f.service.cancel_pairing().await;
    f.service.cancel_pairing().await;
    assert_eq!(cancels(&f), 1);
    assert_eq!(steps(&f).len(), seen, "a cancelled session is not reported");
    f.service.stop().await;
}

#[tokio::test]
async fn another_account_or_no_session_cancels() {
    let f = home().await;
    started(&f).await;
    f.service.cancel_pairing_unless(&adult("tu_a")).await;
    assert_eq!(cancels(&f), 0);
    assert_eq!(
        pairing::start_for(&f.service, &always(adult("tu_a")), "gw")
            .await
            .err(),
        Some("pairing_busy")
    );
    f.service.cancel_pairing().await;
    for shell in others() {
        let session = started(&f).await;
        let before = cancels(&f);
        f.service.cancel_pairing_unless(&shell).await;
        assert_eq!(cancels(&f), before + 1, "{session}");
    }
    f.service.stop().await;
}

#[tokio::test]
async fn sign_out_another_location_and_quit_cancel_first() {
    let f = home().await;
    started(&f).await;
    let editor = EditorDevices::default();
    commands::set_location_for(&f.service, &editor, always(adult("tu_a")), "h-tt1")
        .await
        .unwrap();
    assert_eq!(cancels(&f), 1);
    commands::set_location_for(&f.service, &editor, always(adult("tu_a")), "h-test")
        .await
        .unwrap();
    started(&f).await;
    f.service.stop().await;
    assert_eq!(cancels(&f), 2, "quit");

    let f = home().await;
    started(&f).await;
    f.service.sign_out_or_owe("shell_logout").await;
    assert_eq!(cancels(&f), 1, "sign out");
    f.service.stop().await;
}

#[tokio::test]
async fn an_addition_closed_while_it_was_starting_is_cancelled_as_soon_as_it_exists() {
    let f = home().await;
    let current = always(adult("tu_a"));
    pairing::hubs_for(&f.service, &current).await.unwrap();
    std::fs::write(f.config.data_dir.join("pair_start_delay"), "0.4").unwrap();
    let (result, ()) = tokio::join!(pairing::start_for(&f.service, &current, "gw"), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        f.service.cancel_pairing().await;
    });
    assert_eq!(result.err(), Some("cancelled"));
    until("the cancel", || cancels(&f) == 1).await;
    f.service.stop().await;
}

/// F106: the shell stops waiting, the service goes on and would stay busy for minutes.
#[tokio::test]
async fn a_start_answered_too_late_is_cancelled() {
    let mut timing = fast();
    timing.pair_wait = Duration::from_millis(200);
    let f = signed_in_fixture("places", timing).await;
    let current = always(adult("tu_a"));
    pairing::hubs_for(&f.service, &current).await.unwrap();
    std::fs::write(f.config.data_dir.join("pair_start_delay"), "0.6").unwrap();
    assert_eq!(
        pairing::start_for(&f.service, &current, "gw").await.err(),
        Some("no_answer")
    );
    until("the cancel", || cancels(&f) == 1).await;
    assert!(steps(&f).is_empty());
    f.service.stop().await;
}

/// The late answer is a refusal: there is nothing to cancel, and the next start is not taken for it.
#[tokio::test]
async fn a_late_refusal_of_a_start_leaves_the_next_one_alone() {
    let mut timing = fast();
    timing.pair_wait = Duration::from_millis(200);
    let f = signed_in_fixture("places", timing).await;
    let current = always(adult("tu_a"));
    pairing::hubs_for(&f.service, &current).await.unwrap();
    let delay = f.config.data_dir.join("pair_start_delay");
    let error = f.config.data_dir.join("pair_error");
    std::fs::write(&delay, "0.6").unwrap();
    std::fs::write(&error, "pairing_busy").unwrap();
    assert_eq!(
        pairing::start_for(&f.service, &current, "gw").await.err(),
        Some("no_answer")
    );
    // The refusal arrives.
    tokio::time::sleep(Duration::from_millis(800)).await;
    std::fs::remove_file(&delay).unwrap();
    std::fs::remove_file(&error).unwrap();
    pairing::start_for(&f.service, &current, "gw")
        .await
        .unwrap();
    until("the devices", || steps(&f).iter().any(|s| s == "choose")).await;
    assert_eq!(cancels(&f), 0);
    f.service.stop().await;
}

#[tokio::test]
async fn a_service_that_dies_in_the_middle_ends_the_addition() {
    let f = home().await;
    started(&f).await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    until("the failure", || steps(&f).iter().any(|s| s == "failed")).await;
}

#[test]
fn only_the_home_window_can_add_and_a_reload_cancels() {
    for command in [
        "devices_pair_cancel",
        "devices_pair_finish",
        "devices_pair_hubs",
        "devices_pair_scan",
        "devices_pair_select",
        "devices_pair_start",
    ] {
        let allow = format!("\"allow-{}\"", command.replace('_', "-"));
        assert!(
            include_str!("../../../capabilities/home.json").contains(&allow),
            "{command}"
        );
        assert!(
            !include_str!("../../../capabilities/editor.json").contains(&allow),
            "{command}"
        );
        assert!(include_str!("../../../build.rs").contains(&format!("\"{command}\"")));
        assert!(include_str!("../../lib.rs").contains(&format!("pairing::{command}")));
    }
    assert!(include_str!("../../lib.rs").contains("on_page_load"));
    assert!(include_str!("../commands.rs").contains("cancel_pairing_unless"));
}

/// The pinned package in demo mode: the whole addition with its simulated controller.
#[tokio::test]
#[ignore = "needs a ThingEdges package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_adds_a_device() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let data = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let service = DeviceService::new(recorder.clone(), Timing::default());
    let mut config = real_config(&dir, &data.path().join("ds"), true, None);
    config.account_marker = Some(data.path().join("marker"));
    service.start(config).await.unwrap();
    until("real ready", || service.state().state == "ready").await;
    service
        .sign_in_as("demo@example.com", "demo-password", "tu_a")
        .await
        .unwrap();
    let current = always(adult("tu_a"));
    let last = |step: &str| {
        recorder
            .1
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|e| e.step == step)
            .cloned()
    };
    let hubs = pairing::hubs_for(&service, &current).await.unwrap();
    println!("hubs: {hubs:?}");
    let session = pairing::start_for(&service, &current, &hubs[0].id)
        .await
        .unwrap();
    // The demo scans for 8 s.
    for _ in 0..3 {
        if last("choose").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
    let found = last("choose").expect("choose").candidates;
    println!("found: {found:?}");
    let pick = |id: &str| Step::Select {
        session: session.clone(),
        candidate: id.into(),
        confirm: true,
    };
    pairing::step_for(&service, &current, pick("demo-new-light"))
        .await
        .unwrap();
    until("naming", || last("naming").is_some()).await;
    let finish = Step::Finish {
        session: session.clone(),
        name: "New lamp".into(),
        room: None,
    };
    pairing::step_for(&service, &current, finish).await.unwrap();
    until("done", || last("done").is_some()).await;
    let added = last("done").unwrap().device_id.expect("an id");
    let list = commands::list_for_shell(&service, &adult("tu_a"))
        .await
        .unwrap();
    assert!(list.devices.iter().any(|d| d.id == added));
    // A second one, closed in the middle.
    pairing::hubs_for(&service, &current).await.unwrap();
    pairing::start_for(&service, &current, &hubs[0].id)
        .await
        .unwrap();
    service.cancel_pairing().await;
    pairing::hubs_for(&service, &current).await.unwrap();
    service.stop().await;
    assert!(leftover_java(&dir).is_empty(), "{:?}", leftover_java(&dir));
}
