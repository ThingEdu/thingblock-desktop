//! Editing and deleting devices (T-448): who may, what leaves the shell, what is never sent.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::device_service::admin::{self, Edit};
use crate::identity::client::Kind;
use crate::identity::{Phase, PublicState as Shell};

/// The lines of the edit commands the service got (without `req`).
fn written(config: &Config) -> Vec<Value> {
    std::fs::read_to_string(config.data_dir.join("admin.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn changes(config: &Config) -> Vec<Value> {
    written(config)
        .into_iter()
        .filter(|c| c["cmd"] != "rooms")
        .collect()
}

async fn home() -> Fixture {
    signed_in_fixture("places", fast()).await
}

async fn run(f: &Fixture, shell: &Shell, edit: Edit) -> Result<(), &'static str> {
    admin::edit_for_with(&f.service, || std::future::ready(shell.clone()), edit, true).await
}

fn rename(id: &str, name: &str) -> Edit {
    Edit::Rename {
        id: id.into(),
        name: name.into(),
    }
}

fn channel(element: i64, name: &str) -> Edit {
    Edit::RenameChannel {
        id: "athena".into(),
        element,
        name: name.into(),
    }
}

fn delete(id: &str, confirm: bool) -> Edit {
    Edit::Delete {
        id: id.into(),
        confirm,
    }
}

fn every_edit() -> Vec<Edit> {
    vec![
        rename("at20", "Den moi"),
        channel(2, "Quat"),
        Edit::Room {
            id: "at20".into(),
            room: "r1".into(),
        },
        delete("at20", true),
    ]
}

#[tokio::test]
async fn an_adult_renames_moves_and_deletes_and_the_next_read_shows_it() {
    let f = home().await;
    let shell = adult("tu_a");
    let rooms = admin::rooms_for(&f.service, || std::future::ready(shell.clone()))
        .await
        .unwrap();
    assert_eq!(rooms.len(), 2);
    run(&f, &shell, rename("at20", "  Den ban  "))
        .await
        .unwrap();
    run(&f, &shell, channel(2, "Quat")).await.unwrap();
    let room = Edit::Room {
        id: "at20".into(),
        room: "r2".into(),
    };
    run(&f, &shell, room).await.unwrap();
    let list = commands::list_for_shell(&f.service, &shell).await.unwrap();
    let lamp = list.devices.iter().find(|d| d.id == "at20").unwrap();
    assert_eq!(
        (lamp.name.as_str(), lamp.room.as_deref()),
        ("Den ban", Some("Goc robot"))
    );
    run(&f, &shell, delete("at20", true)).await.unwrap();
    let list = commands::list_for_shell(&f.service, &shell).await.unwrap();
    assert!(list.devices.iter().all(|d| d.id != "at20"));
    assert_eq!(
        changes(&f.config),
        [
            json!({"cmd": "rename_device", "id": "at20", "name": "Den ban"}),
            json!({"cmd": "rename_channel", "id": "athena", "element": 2, "name": "Quat"}),
            json!({"cmd": "set_device_room", "id": "at20", "room": "r2"}),
            json!({"cmd": "delete_device", "id": "at20", "confirm": true}),
        ]
    );
    f.service.stop().await;
}

#[tokio::test]
async fn an_empty_or_taken_name_is_refused_and_nothing_is_sent() {
    let f = home().await;
    let shell = adult("tu_a");
    for (edit, code) in [
        (rename("at20", "   "), "empty_name"),
        (rename("at20", &"a".repeat(65)), "bad_name"),
        (rename("at20", "a\nb"), "bad_name"),
        (rename("at20", " neo one-2 "), "name_taken"),
        (rename("at20", "CONG TAC ATHENA"), "name_taken"),
        (channel(2, ""), "empty_name"),
        (channel(2, "NUT 3"), "name_taken"),
        (channel(9, "Quat"), "not_found"),
        (rename("nobody", "Quat"), "not_found"),
    ] {
        assert_eq!(run(&f, &shell, edit).await, Err(code), "{code}");
    }
    assert!(changes(&f.config).is_empty());
    // Its own name in other letters is not somebody else's.
    run(&f, &shell, rename("at20", "DEN AM TRAN AT20"))
        .await
        .unwrap();
    f.service.stop().await;
}

#[tokio::test]
async fn delete_needs_the_confirmation_and_never_takes_the_controller() {
    let f = home().await;
    let shell = adult("tu_a");
    assert_eq!(run(&f, &shell, delete("at20", false)).await, Err("confirm"));
    assert_eq!(
        run(&f, &shell, delete("gw", true)).await,
        Err("not_allowed")
    );
    assert!(changes(&f.config).is_empty());
    f.service.stop().await;
}

#[tokio::test]
async fn nobody_but_the_adult_whose_account_the_service_holds_can_change_anything() {
    let f = home().await;
    let mut student = adult("tu_a");
    student.kind = Some(Kind::Student);
    let mut guest = adult("tu_a");
    guest.state = Phase::Guest;
    let mut expired = adult("tu_a");
    expired.state = Phase::Expired;
    for shell in [student, guest, expired, adult("tu_b")] {
        for edit in every_edit() {
            assert_eq!(run(&f, &shell, edit).await, Err("not_signed_in"));
        }
        let current = || std::future::ready(shell.clone());
        assert_eq!(
            admin::rooms_for(&f.service, current).await.err(),
            Some("not_signed_in")
        );
        assert_eq!(
            admin::brightness_for(&f.service, current, "at20", 40).await,
            Err("not_signed_in")
        );
    }
    assert!(written(&f.config).is_empty());
    assert!(posts(&f.config).is_empty());
    f.service.stop().await;
}

/// The session as it was when the button was pressed, then as `then` from the next look on.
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
    let mut signed_out = adult("tu_a");
    signed_out.state = Phase::Guest;
    let mut student = adult("tu_a");
    student.kind = Some(Kind::Student);
    for then in [adult("tu_b"), signed_out, student] {
        for edit in every_edit() {
            let result = admin::edit_for_with(&f.service, changing(then.clone()), edit, true).await;
            assert_eq!(result, Err("not_signed_in"));
        }
        assert_eq!(
            admin::rooms_for(&f.service, changing(then.clone()))
                .await
                .err(),
            Some("not_signed_in")
        );
        assert_eq!(
            admin::brightness_for(&f.service, changing(then.clone()), "at20", 40).await,
            Err("not_signed_in")
        );
    }
    assert!(written(&f.config).is_empty());
    assert!(posts(&f.config).is_empty());
    f.service.stop().await;
}

#[tokio::test]
async fn each_answer_of_the_service_has_a_stable_code() {
    let f = home().await;
    let shell = adult("tu_a");
    for (error, code) in [
        ("not_allowed", "not_allowed"),
        ("sdk_error", "failed"),
        // A delete the SDK accepted and did not carry out in 30 s.
        ("not_deleted", "failed"),
        // Renaming (F107): nothing was sent; sent but not read back; saved with other fields changed.
        ("cannot_read_record", "record_unread"),
        ("record_incomplete", "record_unread"),
        ("not_saved", "failed"),
        ("not_verified", "no_answer"),
        ("server_changed_fields", "server_changed"),
        ("timeout", "no_answer"),
        ("pairing_running", "pairing_busy"),
        ("no such device", "not_found"),
        ("no such room", "not_found"),
        ("no_location", "no_location"),
        ("not_signed_in", "not_signed_in"),
        ("unknown cmd", "unsupported"),
        ("internal_error", "failed"),
    ] {
        std::fs::write(f.config.data_dir.join("admin_error"), error).unwrap();
        assert_eq!(
            run(&f, &shell, delete("at20", true)).await,
            Err(code),
            "{error}"
        );
    }
    f.service.stop().await;
}

#[tokio::test]
async fn brightness_is_one_command_from_0_to_100() {
    let f = home().await;
    let shell = adult("tu_a");
    let current = || std::future::ready(shell.clone());
    assert_eq!(
        admin::brightness_for(&f.service, current, "at20", 101).await,
        Err("refused")
    );
    admin::brightness_for(&f.service, current, "at20", 40)
        .await
        .unwrap();
    let sent = posts(&f.config);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1], json!({"action": "brightness", "value": 40}));
    f.service.stop().await;
}

/// The one switch (F107): the service of this build sends the label alone, so it is on. Off, no
/// rename line leaves the shell.
#[tokio::test]
async fn renaming_follows_its_one_switch() {
    const { assert!(admin::RENAME_AVAILABLE) };
    let f = home().await;
    let shell = adult("tu_a");
    for edit in [rename("at20", "Den moi"), channel(2, "Quat")] {
        let current = || std::future::ready(shell.clone());
        assert_eq!(
            admin::edit_for_with(&f.service, current, edit, false).await,
            Err("not_available")
        );
    }
    assert!(changes(&f.config).is_empty());
    let current = || std::future::ready(shell.clone());
    admin::edit_for(&f.service, current, rename("at20", "Den moi"))
        .await
        .unwrap();
    assert_eq!(changes(&f.config).len(), 1);
    f.service.stop().await;
}

/// The two command words are written in one place, so the switch there closes every way.
#[test]
fn only_one_place_of_the_shell_writes_a_rename() {
    for (file, text) in [
        ("mod.rs", include_str!("../mod.rs")),
        ("commands.rs", include_str!("../commands.rs")),
        ("editor.rs", include_str!("../editor.rs")),
        ("pairing.rs", include_str!("../pairing.rs")),
        ("lib.rs", include_str!("../../lib.rs")),
    ] {
        assert!(!text.contains("\"rename_"), "{file}");
    }
}

#[test]
fn only_the_home_window_has_the_commands_that_change_devices() {
    for command in [
        "devices_delete",
        "devices_rename",
        "devices_rename_channel",
        "devices_rooms",
        "devices_set_brightness",
        "devices_set_room",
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
        assert!(include_str!("../../lib.rs").contains(&format!("admin::{command}")));
    }
}

/// The pinned package in demo mode (fake devices, no account, no network): the exact lines the
/// shell writes are the ones it answers.
#[tokio::test]
#[ignore = "needs a ThingEdges package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_renames_moves_and_deletes_its_fake_devices() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let data = tempfile::tempdir().unwrap();
    let service = DeviceService::new(Arc::new(Recorder::default()), Timing::default());
    let mut config = real_config(&dir, &data.path().join("ds"), true, None);
    config.account_marker = Some(data.path().join("marker"));
    service.start(config).await.unwrap();
    until("real ready", || service.state().state == "ready").await;
    service
        .sign_in_as("demo@example.com", "demo-password", "tu_a")
        .await
        .unwrap();
    let shell = adult("tu_a");
    let current = || std::future::ready(shell.clone());
    let run = |edit: Edit| admin::edit_for_with(&service, current, edit, true);
    let rooms = admin::rooms_for(&service, current).await.unwrap();
    println!("rooms: {rooms:?}");
    let kitchen = rooms.iter().find(|r| r.name == "Kitchen").unwrap();
    run(rename("demo-light", "Bench lamp")).await.unwrap();
    run(Edit::RenameChannel {
        id: "demo-sw".into(),
        element: 2,
        name: "Fan".into(),
    })
    .await
    .unwrap();
    run(Edit::Room {
        id: "demo-light".into(),
        room: kitchen.id.clone(),
    })
    .await
    .unwrap();
    admin::brightness_for(&service, current, "demo-light", 40)
        .await
        .unwrap();
    assert_eq!(run(delete("demo-gateway", true)).await, Err("not_allowed"));
    run(delete("demo-sensor", true)).await.unwrap();
    let list = commands::list_for_shell(&service, &shell).await.unwrap();
    let find = |id: &str| list.devices.iter().find(|d| d.id == id);
    let lamp = find("demo-light").unwrap();
    assert_eq!(
        (lamp.name.as_str(), lamp.room.as_deref()),
        ("Bench lamp", Some("Kitchen"))
    );
    assert_eq!(find("demo-sw").unwrap().channels[1].label, "Fan");
    assert!(find("demo-sensor").is_none() && find("demo-gateway").is_some());
    service.stop().await;
    assert!(leftover_java(&dir).is_empty(), "{:?}", leftover_java(&dir));
}
