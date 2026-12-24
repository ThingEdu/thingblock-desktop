//! Changing the devices: rename, move to a group, brightness and delete (T-448).
//!
//! The service only knows that a Rogo account is signed in and a location is open; WHO is at the
//! computer is decided here. Every command is for the adult the service is signed in as, checked
//! when it is pressed and again with the stdin of the service already in hand, right before the
//! line is written: the account may change while the list is read or another command is written.
//! These commands are granted to the `home` window only and have no HTTP route.

use std::future::Future;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use super::bridge::Device;
use super::commands::{allowed, DeviceState};
use super::{protocol, ControlError, DeviceService};
use crate::identity::commands::IdentityState;
use crate::identity::PublicState;

/// The one switch of renaming. On with a service that sends only what changes (F107: the SDK's own
/// label update also overwrote `fav`, `cdev` and `firmCode` on Rogo's server).
pub const RENAME_AVAILABLE: bool = true;

/// The longest name the service takes.
const MAX_NAME: usize = 64;

#[derive(Debug, Clone)]
pub enum Edit {
    Rename {
        id: String,
        name: String,
    },
    RenameChannel {
        id: String,
        element: i64,
        name: String,
    },
    Room {
        id: String,
        room: String,
    },
    /// `confirm` is the person's answer to the question on screen.
    Delete {
        id: String,
        confirm: bool,
    },
}

/// A group of the open location.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Room {
    pub id: String,
    pub name: String,
}

/// The screen's code for the service's `error` word.
pub(super) fn code_of(reply: &Value) -> &'static str {
    match protocol::error_of(reply) {
        Some("not_signed_in" | "sign_out running") => "not_signed_in",
        Some("no_location") => "no_location",
        Some("no such device" | "no such room" | "no such channel") => "not_found",
        Some("needs name") => "bad_name",
        Some("needs confirm") => "confirm",
        Some("not_allowed") => "not_allowed",
        // Sent, but whether it was saved could not be read back.
        Some("timeout" | "not_verified") => "no_answer",
        // The device's record could not be read, or lacks what a rename needs: nothing was sent.
        Some("cannot_read_record" | "record_incomplete") => "record_unread",
        // Saved, and the server changed other fields of the device with it.
        Some("server_changed_fields") => "server_changed",
        Some("pairing_running" | "pairing_busy") => "pairing_busy",
        Some("unknown cmd" | "unknown command") => "unsupported",
        _ => "failed",
    }
}

pub(super) fn ok(reply: &Value) -> bool {
    reply.get("ok").and_then(Value::as_bool) == Some(true)
}

fn an_id(id: &str) -> Result<(), &'static str> {
    (!id.is_empty() && id.len() <= 128)
        .then_some(())
        .ok_or("not_found")
}

/// A name as it is sent: trimmed, 1 to 64 characters, no control characters.
pub(super) fn a_name(typed: &str) -> Result<String, &'static str> {
    let name = typed.trim();
    if name.is_empty() {
        Err("empty_name")
    } else if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        Err("bad_name")
    } else {
        Ok(name.to_string())
    }
}

pub(super) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The adult who pressed may still use these devices, and is still the same person.
pub(super) fn still<F, Fut>(
    service: &DeviceService,
    current: &F,
    pressed: &PublicState,
) -> impl Future<Output = Result<(), &'static str>>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let shell = current();
    let sub = pressed.sub.clone();
    let service = service.clone();
    async move {
        let shell = shell.await;
        allowed(&service, &shell)?;
        if shell.sub != sub {
            return Err("not_signed_in");
        }
        Ok(())
    }
}

/// The command line of an edit, refused when the name is empty or taken, the device is not in the
/// open location, or it is the controller being deleted.
fn command_of(devices: &[Device], edit: &Edit) -> Result<(&'static str, Value), &'static str> {
    let find = |id: &str| devices.iter().find(|d| d.id == id).ok_or("not_found");
    Ok(match edit {
        Edit::Rename { id, name } => {
            let name = a_name(name)?;
            find(id)?;
            if devices
                .iter()
                .any(|d| d.id != *id && same_name(&d.name, &name))
            {
                return Err("name_taken");
            }
            ("rename_device", json!({"id": id, "name": name}))
        }
        Edit::RenameChannel { id, element, name } => {
            let name = a_name(name)?;
            let channels = &find(id)?.channels;
            if !channels.iter().any(|c| c.element == *element) {
                return Err("not_found");
            }
            if channels
                .iter()
                .any(|c| c.element != *element && same_name(&c.label, &name))
            {
                return Err("name_taken");
            }
            (
                "rename_channel",
                json!({"id": id, "element": element, "name": name}),
            )
        }
        Edit::Room { id, room } => {
            an_id(room)?;
            find(id)?;
            ("set_device_room", json!({"id": id, "room": room}))
        }
        Edit::Delete { id, confirm } => {
            if !confirm {
                return Err("confirm");
            }
            if find(id)?.kind == "gateway" {
                return Err("not_allowed");
            }
            ("delete_device", json!({"id": id, "confirm": true}))
        }
    })
}

/// Rename, move or delete one device. A `no_answer` means the outcome is not known: the list has
/// to be read again before anything is said.
pub async fn edit_for<F, Fut>(
    service: &DeviceService,
    current: F,
    edit: Edit,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    edit_for_with(service, current, edit, RENAME_AVAILABLE).await
}

/// [`edit_for`] with the rename switch given (the tests keep the renaming itself covered).
pub(super) async fn edit_for_with<F, Fut>(
    service: &DeviceService,
    current: F,
    edit: Edit,
    rename: bool,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    if !rename && matches!(edit, Edit::Rename { .. } | Edit::RenameChannel { .. }) {
        return Err("not_available");
    }
    let pressed = current().await;
    allowed(service, &pressed)?;
    let (Edit::Rename { id, .. }
    | Edit::RenameChannel { id, .. }
    | Edit::Room { id, .. }
    | Edit::Delete { id, .. }) = &edit;
    an_id(id)?;
    service.outdate_reads();
    let devices = service.read().await.map_err(|e| e.code())?.devices;
    let (cmd, fields) = command_of(&devices, &edit)?;
    let reply = service
        .request_if(
            || still(service, &current, &pressed),
            cmd,
            fields,
            service.timing().edit_wait,
        )
        .await;
    // Whatever the answer, what was read before it is not to be handed out again.
    service.outdate_reads();
    let reply = reply?;
    still(service, &current, &pressed).await?;
    if ok(&reply) {
        Ok(())
    } else {
        Err(code_of(&reply))
    }
}

/// The groups of the open location.
pub async fn rooms_for<F, Fut>(
    service: &DeviceService,
    current: F,
) -> Result<Vec<Room>, &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    let reply = service
        .request_if(
            || still(service, &current, &pressed),
            "rooms",
            json!({}),
            service.timing().edit_wait,
        )
        .await?;
    still(service, &current, &pressed).await?;
    if !ok(&reply) {
        return Err(code_of(&reply));
    }
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(reply
        .get("rooms")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|r| {
                    Some(Room {
                        id: text(r, "id")?,
                        name: text(r, "name")?,
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Set how bright a lamp is, 0 to 100: one command of the service's `control` route.
pub async fn brightness_for<F, Fut>(
    service: &DeviceService,
    current: F,
    id: &str,
    value: u32,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    if value > 100 {
        return Err("refused");
    }
    let command = json!({"action": "brightness", "value": value});
    let result = service
        .control_if(id, &command, || still(service, &current, &pressed))
        .await;
    service.outdate_reads();
    still(service, &current, &pressed).await?;
    result.map_err(|e: ControlError| e.code())
}

async fn edit_from_home(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    edit: Edit,
) -> Result<(), &'static str> {
    edit_for(&state.service, || identity.identity.state(), edit).await
}

#[tauri::command]
pub async fn devices_rooms(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
) -> Result<Vec<Room>, &'static str> {
    rooms_for(&state.service, || identity.identity.state()).await
}

#[tauri::command]
pub async fn devices_rename(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    name: String,
) -> Result<(), &'static str> {
    edit_from_home(state, identity, Edit::Rename { id, name }).await
}

#[tauri::command]
pub async fn devices_rename_channel(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    element: i64,
    name: String,
) -> Result<(), &'static str> {
    edit_from_home(state, identity, Edit::RenameChannel { id, element, name }).await
}

#[tauri::command]
pub async fn devices_set_room(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    room: String,
) -> Result<(), &'static str> {
    edit_from_home(state, identity, Edit::Room { id, room }).await
}

#[tauri::command]
pub async fn devices_delete(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    confirm: bool,
) -> Result<(), &'static str> {
    edit_from_home(state, identity, Edit::Delete { id, confirm }).await
}

#[tauri::command]
pub async fn devices_set_brightness(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    value: u32,
) -> Result<(), &'static str> {
    brightness_for(&state.service, || identity.identity.state(), &id, value).await
}

/// How long an edit may take: one rename takes the service up to 30 s (it reads the record, with a
/// second try, writes and reads it again), and edits run one after another.
pub const EDIT_WAIT: Duration = Duration::from_secs(45);
