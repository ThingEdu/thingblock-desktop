//! What the programming window may do with the devices (ADR-12): read one snapshot and send one
//! command at a time. The page never gets a token, an address or a password, and every limit is
//! enforced here: the page loads code from board packs and cannot be trusted with them.
//!
//! The devices are those of the adult the home screen is signed in as. Every command carries the
//! `epoch` of the snapshot it was made from: a sign-in, a sign-out, another account or another
//! location starts a new one, and commands of an older one are refused.

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::{json, Value};

use super::bridge::Device;
use super::commands::may_list;
use super::pacer::{Pace, Pacer, Sent};
use super::{BridgeError, ControlError, DeviceService, Reading};
use crate::identity::client::Kind;
use crate::identity::{Phase, PublicState};

/// The shell's session as a command finds it.
pub struct Caller {
    /// Changes with every sign-in and sign-out.
    pub generation: u64,
    pub shell: PublicState,
    /// The programming window holds another person's work (see `windows`).
    pub foreign: bool,
}

impl Caller {
    fn sub(&self) -> Option<&str> {
        matches!(self.shell.state, Phase::SignedIn | Phase::Offline)
            .then_some(self.shell.sub.as_deref())
            .flatten()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Loading,
    Student,
    SignedOut,
    NeedOpen,
    NoLocation,
    Unsupported,
    Unavailable,
}

/// What the device service can do that the editor asks about. None of it yet (ADR-12 D3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub saturation: bool,
    pub color_temp: bool,
    pub online: bool,
    pub contexts: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SnapshotChannel {
    pub element: i64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SnapshotDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub room: Option<String>,
    pub channels: Vec<SnapshotChannel>,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SnapshotState {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub on: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub status: Status,
    pub epoch: u64,
    pub features: Features,
    pub devices: Vec<SnapshotDevice>,
    pub states: BTreeMap<String, SnapshotState>,
}

impl Snapshot {
    pub fn empty(status: Status, epoch: u64) -> Self {
        Self {
            status,
            epoch,
            features: Features::default(),
            devices: Vec::new(),
            states: BTreeMap::new(),
        }
    }

    fn of(reading: &Reading, epoch: u64) -> Self {
        let mut snapshot = Self::empty(Status::Ok, epoch);
        for device in reading.devices.iter().filter(|d| for_blocks(d)) {
            snapshot.states.insert(device.id.clone(), state_of(device));
            snapshot.devices.push(SnapshotDevice {
                id: device.id.clone(),
                name: device.name.clone(),
                kind: device.kind.clone(),
                room: device.room.clone(),
                channels: device
                    .channels
                    .iter()
                    .map(|c| SnapshotChannel {
                        element: c.element,
                        label: c.label.clone(),
                    })
                    .collect(),
                capabilities: device.capabilities.clone(),
            });
        }
        snapshot
    }
}

/// The central controller is not switched by anything. The blocks write a channel as
/// `<id>#<element>`: an id with `#` cannot be named.
fn for_blocks(device: &Device) -> bool {
    device.kind != "gateway" && !device.id.contains('#')
}

fn state_of(device: &Device) -> SnapshotState {
    SnapshotState {
        on: device.on.clone(),
        brightness: device.brightness,
    }
}

/// The command the service gets, rebuilt from the fields of the four known kinds only. `None`
/// for anything else.
pub fn service_command(command: &Value) -> Option<Value> {
    let within = |key: &str, max: f64| {
        command
            .get(key)
            .and_then(Value::as_f64)
            .filter(|v| (0.0..=max).contains(v))
    };
    let mut out = match command.get("action")?.as_str()? {
        "power" => json!({"action": "power", "on": command.get("on")?.as_bool()?}),
        "toggle" => json!({"action": "toggle"}),
        "brightness" => {
            return Some(
                json!({"action": "brightness", "value": within("value", 100.0)?.round() as i64}),
            )
        }
        "color" => {
            within("hue", 360.0)?;
            within("saturation", 100.0)?;
            // As they were written: `120` stays `120`.
            return Some(json!({
                "action": "color",
                "hue": command.get("hue")?,
                "saturation": command.get("saturation")?,
            }));
        }
        _ => return None,
    };
    match command.get("element") {
        None | Some(Value::Null) => {}
        Some(element) => out["element"] = element.as_i64()?.into(),
    }
    Some(out)
}

#[derive(Default)]
struct Epoch {
    number: u64,
    /// Session, account and the service's account.
    session: Option<(u64, Option<String>, Option<String>)>,
    location: Option<Option<String>>,
    /// The device ids of the last read of this epoch, so that a command does not read again.
    known: HashSet<String>,
}

#[derive(Clone)]
pub struct EditorDevices {
    epoch: Arc<Mutex<Epoch>>,
    pub pacer: Pacer,
}

impl Default for EditorDevices {
    fn default() -> Self {
        Self::new(Pace::default())
    }
}

impl EditorDevices {
    pub fn new(pace: Pace) -> Self {
        Self {
            epoch: Arc::new(Mutex::new(Epoch {
                number: 1,
                ..Epoch::default()
            })),
            pacer: Pacer::new(pace),
        }
    }

    /// The epoch for this caller; a change of account also drops what waits to be sent.
    pub fn observe(&self, service: &DeviceService, caller: &Caller) -> u64 {
        let session = (
            caller.generation,
            caller.sub().map(str::to_string),
            service.account_marker(),
        );
        let mut epoch = self.epoch.lock().unwrap();
        match &epoch.session {
            Some(last) if *last != session => {
                epoch.number += 1;
                epoch.location = None;
                epoch.known.clear();
                self.pacer.stop();
                self.pacer.forget();
                service.outdate_reads();
            }
            _ => {}
        }
        epoch.session = Some(session);
        epoch.number
    }

    /// Another location is about to be opened: a new epoch at once, so that nothing made for the
    /// old one is sent while the window has not read again.
    pub fn leave_location(&self) {
        let mut epoch = self.epoch.lock().unwrap();
        epoch.number += 1;
        epoch.location = None;
        epoch.known.clear();
        self.pacer.stop();
        self.pacer.forget();
    }

    fn observe_location(&self, location: &Option<String>) -> u64 {
        let mut epoch = self.epoch.lock().unwrap();
        // A name that could not be read once is not another location.
        if let (Some(Some(last)), Some(now)) = (&epoch.location, location) {
            if last != now {
                epoch.number += 1;
                epoch.known.clear();
                self.pacer.stop();
                self.pacer.forget();
            }
        }
        if location.is_some() || epoch.location.is_none() {
            epoch.location = Some(location.clone());
        }
        epoch.number
    }

    fn remember(&self, reading: &Reading) {
        self.epoch.lock().unwrap().known = reading
            .devices
            .iter()
            .filter(|d| for_blocks(d))
            .map(|d| d.id.clone())
            .collect();
    }

    /// Is `id` in the list? The service is read only when the last list does not have it.
    async fn knows(&self, service: &DeviceService, id: &str) -> Result<(), &'static str> {
        if self.epoch.lock().unwrap().known.contains(id) {
            return Ok(());
        }
        let reading = service.read().await.map_err(|_| "unavailable")?;
        self.remember(&reading);
        if self.epoch.lock().unwrap().known.contains(id) {
            Ok(())
        } else {
            Err("not_found")
        }
    }

    /// Why this caller has no device list, or `None` when the service may be asked.
    fn closed_to(service: &DeviceService, caller: &Caller) -> Option<Status> {
        if caller.sub().is_none() || caller.foreign {
            // Still looking for the kept session: not signed out yet.
            return Some(if caller.shell.restoring {
                Status::Loading
            } else {
                Status::SignedOut
            });
        }
        if caller.shell.kind != Some(Kind::Adult) {
            return Some(Status::Student);
        }
        let state = service.state();
        match state.state {
            "ready" => {}
            "starting" => return Some(Status::Loading),
            "absent" => {
                return Some(match state.reason.as_deref() {
                    Some("not_started") => Status::Loading,
                    Some("unsupported" | "no_package" | "no_pair" | "no_keys") => {
                        Status::Unsupported
                    }
                    _ => Status::Unavailable,
                })
            }
            _ => return Some(Status::Unavailable),
        }
        if service.sign_in_in_flight() {
            return Some(Status::Loading);
        }
        if !state.signed_in || !may_list(&caller.shell, service.account_marker().as_deref()) {
            return Some(Status::NeedOpen);
        }
        None
    }

    pub async fn snapshot<F, Fut>(&self, service: &DeviceService, caller: F) -> Snapshot
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Caller>,
    {
        let before = caller().await;
        let epoch = self.observe(service, &before);
        if let Some(status) = Self::closed_to(service, &before) {
            return Snapshot::empty(status, epoch);
        }
        let read = service.read().await;
        // Asked again: the account may have changed while the service answered.
        let after = caller().await;
        let epoch = self.observe(service, &after);
        if let Some(status) = Self::closed_to(service, &after) {
            return Snapshot::empty(status, epoch);
        }
        if after.generation != before.generation {
            return Snapshot::empty(Status::Loading, epoch);
        }
        match read {
            // Nothing listed and nothing open: not the same as an empty location.
            Ok(reading) if reading.devices.is_empty() && reading.location.is_none() => {
                Snapshot::empty(Status::NoLocation, epoch)
            }
            Ok(reading) => {
                // By id where there is one: two locations may have the same name.
                let place = reading.location_id.clone().or(reading.location.clone());
                let epoch = self.observe_location(&place);
                self.remember(&reading);
                Snapshot::of(&reading, epoch)
            }
            Err(error) => Snapshot::empty(
                match error {
                    BridgeError::NotReady => Status::Loading,
                    BridgeError::NoLocation => Status::NoLocation,
                    BridgeError::NotSignedIn => Status::NeedOpen,
                    BridgeError::Http => Status::Unavailable,
                },
                epoch,
            ),
        }
    }

    /// May this caller command devices now?
    fn may_command(service: &DeviceService, caller: &Caller) -> Result<(), &'static str> {
        if caller.foreign || !may_list(&caller.shell, service.account_marker().as_deref()) {
            Err("not_allowed")
        } else if service.sign_in_in_flight() {
            Err("unavailable")
        } else {
            Ok(())
        }
    }

    /// One command of the page: `"sent"`, `"dropped"`, or one of the six codes of ADR-12 D2.
    /// `stops` is the pacer's count when the command arrived.
    #[allow(clippy::too_many_arguments)]
    pub async fn control<F, Fut>(
        &self,
        service: &DeviceService,
        caller: F,
        stops: u64,
        epoch: u64,
        id: &str,
        command: &Value,
        retry: bool,
    ) -> Result<&'static str, &'static str>
    where
        F: Fn() -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = Caller> + Send,
    {
        let now = caller().await;
        // Before every other code: the page then reads again.
        if self.observe(service, &now) != epoch {
            return Err("stale");
        }
        Self::may_command(service, &now)?;
        let command = service_command(command).ok_or("refused")?;
        if service.state().state != "ready" {
            return Err("unavailable");
        }
        self.knows(service, id).await?;
        // A read takes time: a stop pressed meanwhile wins, the pacer sees it.
        let send = {
            let this = self.clone();
            let service = service.clone();
            let id = id.to_string();
            async move {
                let may_send = || {
                    let caller = caller.clone();
                    let this = this.clone();
                    let service = service.clone();
                    async move {
                        if this.pacer.stops() != stops {
                            return Err("dropped");
                        }
                        let now = caller().await;
                        if this.observe(&service, &now) != epoch {
                            return Err("stale");
                        }
                        Self::may_command(&service, &now)
                    }
                };
                match service.control_if(&id, &command, may_send).await {
                    Ok(()) => Sent::Done,
                    Err(error) => sent_of(error),
                }
            }
        };
        match self.pacer.run(id, retry, stops, send).await {
            Sent::Done => Ok("sent"),
            Sent::Dropped => Ok("dropped"),
            Sent::NoAnswer => Err("no_answer"),
            Sent::Failed(code) => Err(code),
        }
    }
}

fn sent_of(error: ControlError) -> Sent {
    match error {
        ControlError::Busy | ControlError::Replaced | ControlError::NotAllowed("dropped") => {
            Sent::Dropped
        }
        // To the program the same as no answer: it is not told that it worked.
        ControlError::NoAnswer | ControlError::Unconfirmed => Sent::NoAnswer,
        ControlError::Refused => Sent::Failed("refused"),
        ControlError::NotFound => Sent::Failed("not_found"),
        ControlError::NotAllowed("stale") => Sent::Failed("stale"),
        ControlError::NotAllowed("unavailable") => Sent::Failed("unavailable"),
        ControlError::NotAllowed(_) => Sent::Failed("not_allowed"),
        ControlError::Bridge(_) | ControlError::Unavailable => Sent::Failed("unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_editor_sends_is_a_command_the_service_knows() {
        let requests: Vec<Value> =
            serde_json::from_str(include_str!("fixtures/control-requests.json")).unwrap();
        assert!(requests.len() >= 7);
        for request in requests {
            let command = &request["command"];
            assert_eq!(
                service_command(command).as_ref(),
                Some(command),
                "passed on as it is"
            );
        }
    }

    #[test]
    fn anything_else_is_not_a_command() {
        for bad in [
            json!({"action": "color_temp", "kelvin": 4000}),
            json!({"action": "ir", "key": "power"}),
            json!({"action": "power"}),
            json!({"action": "power", "on": "true"}),
            json!({"action": "power", "on": true, "element": "1"}),
            json!({"action": "brightness", "value": 101}),
            json!({"action": "brightness", "value": -1}),
            json!({"action": "color", "hue": 361, "saturation": 0}),
            json!({"action": "color", "hue": 10}),
            json!({}),
            json!("toggle"),
        ] {
            assert_eq!(service_command(&bad), None, "{bad}");
        }
        // Fields the kind does not have never reach the service.
        assert_eq!(
            service_command(&json!({"action": "toggle", "element": null, "path": "/x"})),
            Some(json!({"action": "toggle"}))
        );
    }
}
