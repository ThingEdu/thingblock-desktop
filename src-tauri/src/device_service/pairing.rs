//! Adding a Bluetooth Mesh device through a controller box (T-448).
//!
//! The service does the work and reports each step as a `pair` event; this is the thin layer that
//! decides who may drive it and ends it when the person can no longer be at it. The same rule as
//! for the other changes (`admin`): the adult the service is signed in as, asked again right before
//! each line is written. A session belongs to the account that started it.
//!
//! `pair_select` makes the service identify the device and then write it into the controller with
//! no further question, so it needs the person's confirmation before it is sent.
//!
//! Cancelled by: closing the screen, a reload of the home page, sign-out, another account, another
//! location, quit. Cancelling needs no permission: it only stops.

use std::future::Future;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use super::admin::{a_name, code_of, ok, same_name, still};
use super::commands::{allowed, DeviceState};
use super::{protocol, DeviceService};
use crate::identity::client::Kind;
use crate::identity::commands::IdentityState;
use crate::identity::{Phase, PublicState};

/// Event the home window listens to; carries a `PairEvent`.
pub const PAIR_EVENT: &str = "devices://pair";

/// How long the look for controllers may take (the service gives up at 30 s).
pub const HUBS_WAIT: Duration = Duration::from_secs(35);
/// The other commands are answered at once; the work is followed through the events.
pub const STEP_WAIT: Duration = Duration::from_secs(15);
const CANCEL_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub rssi: i64,
    /// The last four characters of its address, to tell alike devices apart.
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairEvent {
    pub session: String,
    /// `loading`, `scanning`, `choose`, `identifying`, `commissioning`, `naming`, `syncing`,
    /// `done`, `failed`, `cancelled`.
    pub step: String,
    pub percent: u64,
    /// Something may already have been written to the controller.
    pub may_have_changed: bool,
    pub candidates: Vec<Candidate>,
    pub error: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hub {
    pub id: String,
    pub name: String,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

impl PairEvent {
    fn of(body: &Value) -> Option<Self> {
        Some(Self {
            session: text(body, "session")?,
            step: text(body, "step")?,
            percent: body.get("percent").and_then(Value::as_u64).unwrap_or(0),
            may_have_changed: body.get("may_have_changed") == Some(&Value::Bool(true)),
            candidates: body
                .get("candidates")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|c| {
                            Some(Candidate {
                                id: text(c, "id")?,
                                name: text(c, "name")?,
                                rssi: c.get("rssi").and_then(Value::as_i64).unwrap_or(-127),
                                suffix: text(c, "suffix"),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            error: body.get("error").and_then(|e| text(e, "code")),
            device_id: text(body, "device_id"),
        })
    }

    fn over(&self) -> bool {
        matches!(self.step.as_str(), "done" | "failed" | "cancelled")
    }
}

/// The addition under way, if any.
#[derive(Default)]
pub(super) struct Track {
    /// Grows with every cancel: a start answered after one is cancelled at once.
    cancels: u64,
    /// `pair_start` is on its way: the value of `cancels` then, and who pressed.
    starting: Option<(u64, String)>,
    /// The session and the `sub` of the account that started it.
    session: Option<(String, String)>,
    /// A start that was not answered in time: its session, when it comes, is nobody's.
    abandoned: bool,
}

impl DeviceService {
    /// Note the session as its reply is read, before the events that follow it are.
    pub(super) fn on_pair_started(&self, reply: &Value) {
        let mut track = self.pair_track();
        // The late answer of a start given up, whatever it says: the next start is not it.
        if track.abandoned {
            track.abandoned = false;
            if let (true, Some(session)) = (ok(reply), text(reply, "session")) {
                let this = self.clone();
                tokio::spawn(async move { this.send_cancel(&session).await });
            }
            return;
        }
        if !ok(reply) {
            return;
        }
        let Some((cancels, sub)) = track.starting.clone() else {
            return;
        };
        if let (true, Some(session)) = (cancels == track.cancels, text(reply, "session")) {
            track.session = Some((session, sub));
        }
    }

    /// Pass a step on, if it belongs to the addition under way.
    pub(super) fn on_pair(&self, body: &Value) {
        let Some(event) = PairEvent::of(body) else {
            return;
        };
        {
            let mut track = self.pair_track();
            if track.session.as_ref().map(|(id, _)| id) != Some(&event.session) {
                return;
            }
            if event.over() {
                track.session = None;
            }
        }
        self.notify_pair(&event);
    }

    /// The service is gone with whatever it was doing.
    pub(super) fn pair_lost(&self) {
        let lost = self.pair_track().session.take();
        if let Some((session, _)) = lost {
            self.notify_pair(&PairEvent {
                session,
                step: "failed".into(),
                percent: 0,
                may_have_changed: true,
                candidates: Vec::new(),
                error: Some("shutdown".into()),
                device_id: None,
            });
        }
    }

    async fn send_cancel(&self, session: &str) {
        let _ = self
            .request(
                |req| {
                    zeroize::Zeroizing::new(protocol::command_line(
                        "pair_cancel",
                        req,
                        json!({"session": session}),
                    ))
                },
                CANCEL_WAIT,
            )
            .await;
    }

    /// End the addition under way (or being started). Nothing more is reported about it.
    pub async fn cancel_pairing(&self) {
        let session = {
            let mut track = self.pair_track();
            track.cancels += 1;
            track.starting = None;
            track.session.take()
        };
        if let Some((session, _)) = session {
            self.send_cancel(&session).await;
        }
    }

    /// End it unless the shell's session is still the adult who started it.
    pub async fn cancel_pairing_unless(&self, shell: &PublicState) {
        let owner = {
            let track = self.pair_track();
            let started = track.session.as_ref().map(|(_, sub)| sub);
            started
                .or(track.starting.as_ref().map(|(_, sub)| sub))
                .cloned()
        };
        let Some(owner) = owner else {
            return;
        };
        let same = matches!(shell.state, Phase::SignedIn | Phase::Offline)
            && shell.kind == Some(Kind::Adult)
            && shell.sub.as_ref() == Some(&owner);
        if !same {
            self.cancel_pairing().await;
        }
    }
}

/// The controllers of the open location that answer.
pub async fn hubs_for<F, Fut>(
    service: &DeviceService,
    current: &F,
) -> Result<Vec<Hub>, &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    let reply = service
        .request_if(
            || still(service, current, &pressed),
            "pair_hubs",
            json!({}),
            HUBS_WAIT,
        )
        .await?;
    still(service, current, &pressed).await?;
    if !ok(&reply) {
        return Err(code_of(&reply));
    }
    Ok(reply
        .get("hubs")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|h| {
                    Some(Hub {
                        id: text(h, "id")?,
                        name: text(h, "name")?,
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Start an addition through this controller; answers the session.
pub async fn start_for<F, Fut>(
    service: &DeviceService,
    current: &F,
    hub: &str,
) -> Result<String, &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    let sub = pressed.sub.clone().ok_or("not_signed_in")?;
    let cancels = service.pair_track().cancels;
    let reply = service
        .request_if(
            || async {
                still(service, current, &pressed).await?;
                let mut track = service.pair_track();
                if track.cancels != cancels {
                    return Err("cancelled");
                }
                if track.starting.is_some() || track.session.is_some() {
                    return Err("pairing_busy");
                }
                track.starting = Some((cancels, sub.clone()));
                Ok(())
            },
            "pair_start",
            json!({"hub": hub}),
            service.timing().pair_wait,
        )
        .await;
    {
        // Only the start that was written may be taken off again.
        let mut track = service.pair_track();
        if track
            .starting
            .as_ref()
            .is_some_and(|(at, _)| *at == cancels)
        {
            track.starting = None;
        }
    }
    if reply.as_ref().err() == Some(&"no_answer") {
        service.pair_track().abandoned = true;
    }
    let reply = reply?;
    if !ok(&reply) {
        return Err(code_of(&reply));
    }
    let session = text(&reply, "session").ok_or("failed")?;
    let may = still(service, current, &pressed).await;
    if service.pair_track().cancels != cancels {
        service.send_cancel(&session).await;
        return Err("cancelled");
    }
    if let Err(code) = may {
        service.cancel_pairing().await;
        return Err(code);
    }
    Ok(session)
}

#[derive(Debug, Clone)]
pub enum Step {
    /// Look for devices again.
    Scan { session: String },
    /// `confirm`: the person was told the device is written to the controller.
    Select {
        session: String,
        candidate: String,
        confirm: bool,
    },
    Finish {
        session: String,
        name: String,
        room: Option<String>,
    },
}

pub async fn step_for<F, Fut>(
    service: &DeviceService,
    current: &F,
    step: Step,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: Future<Output = PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    let (Step::Scan { session } | Step::Select { session, .. } | Step::Finish { session, .. }) =
        &step;
    let session = session.clone();
    let (cmd, fields) = match &step {
        Step::Scan { .. } => ("pair_scan", json!({"session": session})),
        Step::Select {
            candidate, confirm, ..
        } => {
            if !confirm {
                return Err("confirm");
            }
            (
                "pair_select",
                json!({"session": session, "candidate": candidate}),
            )
        }
        Step::Finish { name, room, .. } => {
            let name = a_name(name)?;
            let devices = service.read().await.map_err(|e| e.code())?.devices;
            if devices.iter().any(|d| same_name(&d.name, &name)) {
                return Err("name_taken");
            }
            let mut fields = json!({"session": session, "name": name});
            if let Some(room) = room {
                fields["room"] = room.as_str().into();
            }
            ("pair_finish", fields)
        }
    };
    let reply = service
        .request_if(
            || async {
                still(service, current, &pressed).await?;
                let owned = service
                    .pair_track()
                    .session
                    .as_ref()
                    .is_some_and(|(id, sub)| *id == session && pressed.sub.as_ref() == Some(sub));
                owned.then_some(()).ok_or("no_session")
            },
            cmd,
            fields,
            service.timing().pair_wait,
        )
        .await?;
    service.outdate_reads();
    still(service, current, &pressed).await?;
    if ok(&reply) {
        Ok(())
    } else {
        Err(match protocol::error_of(&reply) {
            Some("no such session") => "no_session",
            Some("no such candidate") => "gone",
            Some("wrong_step") => "wrong_step",
            _ => code_of(&reply),
        })
    }
}

#[tauri::command]
pub async fn devices_pair_hubs(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
) -> Result<Vec<Hub>, &'static str> {
    hubs_for(&state.service, &|| identity.identity.state()).await
}

#[tauri::command]
pub async fn devices_pair_start(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    hub: String,
) -> Result<String, &'static str> {
    start_for(&state.service, &|| identity.identity.state(), &hub).await
}

#[tauri::command]
pub async fn devices_pair_scan(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    session: String,
) -> Result<(), &'static str> {
    let step = Step::Scan { session };
    step_for(&state.service, &|| identity.identity.state(), step).await
}

#[tauri::command]
pub async fn devices_pair_select(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    session: String,
    candidate: String,
    confirm: bool,
) -> Result<(), &'static str> {
    let step = Step::Select {
        session,
        candidate,
        confirm,
    };
    step_for(&state.service, &|| identity.identity.state(), step).await
}

#[tauri::command]
pub async fn devices_pair_finish(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    session: String,
    name: String,
    room: Option<String>,
) -> Result<(), &'static str> {
    let step = Step::Finish {
        session,
        name,
        room,
    };
    step_for(&state.service, &|| identity.identity.state(), step).await
}

/// The screen closed: whatever it started ends.
#[tauri::command]
pub async fn devices_pair_cancel(state: State<'_, DeviceState>) -> Result<(), &'static str> {
    state.service.cancel_pairing().await;
    Ok(())
}
