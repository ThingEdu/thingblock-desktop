//! Wiring of the device service into the app: where its package is, when it starts, what the
//! windows may ask. The `devices_*` commands are allowed in the `home` window only, the
//! `editor_devices_*` ones in the programming window only (ADR-12 D2).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tauri::ipc::{Invoke, InvokeBody, InvokeError};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use super::bridge::DeviceList;
use super::editor::{EditorDevices, Snapshot};
use super::{BridgeError, Config, DeviceService, Keys, Notify, PublicState, Reading, Timing};
use crate::editor_intent::{DeviceIntent, Intent, IntentSlot};
use crate::identity::commands::IdentityState;
use crate::identity::Phase;
use crate::windows::{self, EDITOR, HOME};

/// Event the home window listens to; carries a `PublicState`.
pub const CHANGED_EVENT: &str = "devices://changed";

/// The file with the key set, in the app data dir (untracked, put there by the installer or by
/// hand): `THINGEDGES_APP_ID=...` and `THINGEDGES_APP_SECRET=...` (or `APP_KEY` / `APP_SECRET`).
pub const KEYS_FILE: &str = "device-service.env";

struct TauriNotify(AppHandle);

impl Notify for TauriNotify {
    fn changed(&self, state: &PublicState) {
        if let Err(e) = self.0.emit_to(HOME, CHANGED_EVENT, state) {
            log::warn!("could not tell the home window about the device service: {e}");
        }
        reconcile(&self.0);
    }

    fn pair(&self, event: &super::pairing::PairEvent) {
        if let Err(e) = self.0.emit_to(HOME, super::pairing::PAIR_EVENT, event) {
            log::warn!("could not tell the home window about the new device: {e}");
        }
    }
}

pub struct DeviceState {
    pub service: DeviceService,
    reconciling: AtomicBool,
}

/// The marker file of the account the service is signed in as.
pub const ACCOUNT_MARKER: &str = "device-service-account";

/// Must the service be signed out? Yes when it holds an account (`signed_in` or a ThingEdu
/// state) that is not the shell's own: the shell has no session, or its `sub` differs from the
/// marker, or there is no marker at all. Also while it is still starting (the debt is recorded).
pub fn needs_sign_out(
    service: &PublicState,
    shell_sub: Option<&str>,
    marker: Option<&str>,
    sign_in_in_flight: bool,
) -> bool {
    // The shell is handing a password over right now: the marker is being written; wait.
    if sign_in_in_flight {
        return false;
    }
    // Still starting: with no shell session the sign-out is owed (done as soon as it is ready).
    // With a session NOTHING is owed: the service may be restoring that very account, and it is
    // judged by the marker once it says `ready` (owing it here signed the person out of the
    // device service at every launch).
    if service.state == "starting" {
        return shell_sub.is_none();
    }
    if service.state != "ready" {
        return false;
    }
    let holds_account = service.signed_in || service.thingedu_state != "none";
    match shell_sub {
        None => holds_account,
        Some(sub) => service.signed_in && marker != Some(sub),
    }
}

/// The same rule with no sign-in running (tests).
#[cfg(test)]
pub fn needs_sign_out_idle(
    service: &PublicState,
    shell_sub: Option<&str>,
    marker: Option<&str>,
) -> bool {
    needs_sign_out(service, shell_sub, marker, false)
}

/// The device list is for an adult whose `sub` is the one the service is signed in as.
pub fn may_list(shell: &crate::identity::PublicState, marker: Option<&str>) -> bool {
    matches!(shell.state, Phase::SignedIn | Phase::Offline)
        && shell.kind == Some(crate::identity::client::Kind::Adult)
        && shell.sub.as_deref().is_some_and(|sub| marker == Some(sub))
}

/// The shell has no session (signed out, expired, disabled, never signed in), or a different one
/// than the service's account: the service must not stay signed in as somebody else. Called on
/// every change of either side.
pub fn reconcile(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Some(devices), Some(identity)) = (
            app.try_state::<DeviceState>(),
            app.try_state::<IdentityState>(),
        ) else {
            return;
        };
        // Until start-up has looked for the kept session, "no session" may just mean "not yet".
        let shell = identity.identity.state().await;
        // Until the kept session was looked for, "no session" may just mean "not yet"; a session
        // there is (a sign-in made without waiting) is judged at once.
        if !identity.identity.is_restored() && shell.sub.is_none() {
            return;
        }
        // Whoever started adding a device is no longer at the computer: it ends.
        devices.service.cancel_pairing_unless(&shell).await;
        let shell_sub = matches!(shell.state, Phase::SignedIn | Phase::Offline)
            .then(|| shell.sub.clone())
            .flatten();
        let marker = devices.service.account_marker();
        let in_flight = devices.service.sign_in_in_flight();
        let service_state = devices.service.state();
        let needs = needs_sign_out(
            &service_state,
            shell_sub.as_deref(),
            marker.as_deref(),
            in_flight,
        );
        super::trace::note(
            "reconcile",
            &[
                ("service", service_state.state),
                (
                    "service_signed_in",
                    super::trace::flag(service_state.signed_in),
                ),
                ("shell_session", super::trace::flag(shell_sub.is_some())),
                (
                    "marker",
                    match (marker.as_deref(), shell_sub.as_deref()) {
                        (None, _) => "none",
                        (Some(m), Some(s)) if m == s => "match",
                        _ => "differs",
                    },
                ),
                ("sign_in_in_flight", super::trace::flag(in_flight)),
                ("decision", if needs { "sign_out" } else { "leave" }),
            ],
        );
        if needs && !devices.reconciling.swap(true, Ordering::SeqCst) {
            devices.service.sign_out_or_owe("reconcile").await;
            devices.reconciling.store(false, Ordering::SeqCst);
        }
    });
}

/// The profile this build expects of the service, and the ThingEdu URL to pass (test pair only).
pub fn expectation(
    pair: Option<&str>,
    api_base: Option<&str>,
) -> Option<(&'static str, Option<String>)> {
    match pair? {
        "test" => Some(("test", Some(api_base?.trim_end_matches('/').to_string()))),
        "release" => Some(("release", None)),
        _ => None,
    }
}

/// Where the package is: next to the app's resources, or in a debug build the folder named by
/// `THINGEDU_DEVICE_SERVICE_DIR` (a release build never reads it).
fn package_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) {
        if let Some(dir) = std::env::var_os("THINGEDU_DEVICE_SERVICE_DIR") {
            return Some(dir.into());
        }
    }
    app.path()
        .resolve("device-service", tauri::path::BaseDirectory::Resource)
        .ok()
}

/// Build the module, manage it, and start the service when this build can use one.
pub fn install(app: &AppHandle, data_dir: &Path, api_base: Option<&str>) {
    let service = DeviceService::new(Arc::new(TauriNotify(app.clone())), Timing::default());
    app.manage(DeviceState {
        service: service.clone(),
        reconciling: AtomicBool::new(false),
    });
    let app = app.clone();
    let data_dir = data_dir.to_path_buf();
    // What a killed run left, also when this run starts no service.
    super::remove_keys_file(&data_dir.join("device-service"));
    let api_base = api_base.map(str::to_string);
    tauri::async_runtime::spawn(async move {
        let prepared = prepare(&app, &data_dir, api_base.as_deref());
        // Hash the whole package (45 MB) off the async threads before it is ever started.
        let prepared = match prepared {
            // A debug build pointed at a raw package by THINGEDU_DEVICE_SERVICE_DIR has no manifest.
            Ok(config)
                if cfg!(debug_assertions)
                    && std::env::var_os("THINGEDU_DEVICE_SERVICE_DIR").is_some() =>
            {
                Ok(config)
            }
            Ok(config) => {
                let dir = config.package_dir.clone();
                let profile = config.expected_profile;
                match tauri::async_runtime::spawn_blocking(move || {
                    super::manifest::verify(&dir, profile)
                })
                .await
                {
                    Ok(Ok(())) => Ok(config),
                    Ok(Err(e)) => {
                        log::error!("device service package refused: {e:?}");
                        Err("manifest_mismatch")
                    }
                    Err(_) => Err("manifest_mismatch"),
                }
            }
            Err(reason) => Err(reason),
        };
        match prepared {
            Ok(config) => {
                if let Err(e) = service.start(config).await {
                    log::warn!("could not start the device service: {e}");
                    service.mark_absent("spawn_failed");
                }
            }
            Err(reason) => {
                log::info!("no device service in this run: {reason}");
                service.mark_absent(reason);
            }
        }
    });
}

fn prepare(
    app: &AppHandle,
    data_dir: &Path,
    api_base: Option<&str>,
) -> Result<Config, &'static str> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        // Only macOS arm64 has a package (no Intel, no Windows, no Linux).
        return Err("unsupported");
    }
    let (expected_profile, thingedu_url) =
        expectation(option_env!("THINGEDU_PAIR"), api_base).ok_or("no_pair")?;
    let dir = package_dir(app).ok_or("no_package")?;
    let executable = super::executable_in(&dir).ok_or("no_package")?;
    let demo = cfg!(debug_assertions) && std::env::var_os("THINGEDU_DEVICE_DEMO").is_some();
    let resolved = Keys::resolve(
        &|name| std::env::var(name).ok(),
        Some(&data_dir.join(KEYS_FILE)),
        Some(&dir.join(super::BUNDLED_KEYS)),
    );
    if resolved.user_file_refused {
        // The person's own file is not used (loose permissions, a symlink, no keys): the bundled
        // defaults are, if there are any. Said once in the trace, never with a value.
        super::trace::note("keys: the user file was refused", &[]);
    }
    super::trace::note("keys", &[("source", resolved.source.word())]);
    let keys = resolved.keys;
    if keys.is_none() && !demo {
        return Err("no_keys");
    }
    Ok(Config {
        account_marker: Some(data_dir.join(ACCOUNT_MARKER)),
        package_dir: dir,
        executable,
        data_dir: data_dir.join("device-service"),
        expected_profile,
        thingedu_url,
        keys,
        demo,
    })
}

/// `Err` carries a stable code the screen maps to a message: `not_ready`, `no_location`, `not_signed_in`, `unavailable`.
#[tauri::command]
pub async fn devices_list(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
) -> Result<DeviceList, &'static str> {
    let shell = identity.identity.state().await;
    list_for_shell(&state.service, &shell).await
}

/// Switch one device (or one of its channels). `Err` carries `refused`, `busy`, `no_answer`,
/// `not_found`, `unavailable`, or one of the list's codes.
#[tauri::command]
pub async fn devices_control(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    element: Option<i64>,
    on: bool,
) -> Result<(), &'static str> {
    control_for(
        &state.service,
        || identity.identity.state(),
        &id,
        element,
        on,
    )
    .await
}

/// The devices belong to the adult the service is signed in as: never a guest, a student or
/// somebody else's leftover account. While a sign-in runs the marker already names the new person
/// but the service may still hold the previous one, so nobody may use it then.
pub(super) fn allowed(
    service: &DeviceService,
    shell: &crate::identity::PublicState,
) -> Result<(), &'static str> {
    if service.sign_in_in_flight() {
        Err("not_ready")
    } else if !may_list(shell, service.account_marker().as_deref()) {
        Err("not_signed_in")
    } else {
        Ok(())
    }
}

/// The list, checked before the read and again after it, for a sign-in that started during it.
pub async fn list_for_shell(
    service: &DeviceService,
    shell: &crate::identity::PublicState,
) -> Result<DeviceList, &'static str> {
    allowed(service, shell)?;
    let mut no_locations = false;
    let reading = match service.read().await {
        Ok(reading) => reading,
        // No location is open, so there is no token: the list of them is asked over stdio.
        Err(BridgeError::NoLocation) => {
            let place = service.locations().await;
            no_locations = place.none;
            Reading {
                devices: Vec::new(),
                location: None,
                location_id: None,
                locations: place.locations,
            }
        }
        Err(e) => return Err(e.code()),
    };
    allowed(service, shell)?;
    Ok(DeviceList {
        devices: reading.devices,
        location: reading.location,
        location_id: reading.location_id,
        locations: reading.locations,
        no_locations,
    })
}

/// "Làm mới": ask the devices again. Only the adult the service is signed in as, checked when it
/// is pressed and right before the command leaves.
pub async fn refresh_for<F, Fut>(service: &DeviceService, current: F) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = crate::identity::PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    service
        .refresh_states(|| {
            let shell = current();
            let sub = pressed.sub.clone();
            async move {
                let shell = shell.await;
                allowed(service, &shell)?;
                (shell.sub == sub).then_some(()).ok_or("not_signed_in")
            }
        })
        .await
}

#[tauri::command]
pub async fn devices_refresh(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
) -> Result<(), &'static str> {
    refresh_for(&state.service, || identity.identity.state()).await
}

/// Open another location, for the home window.
#[tauri::command]
pub async fn devices_set_location(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    editor: State<'_, EditorDevices>,
    id: String,
) -> Result<(), &'static str> {
    set_location_for(&state.service, &editor, || identity.identity.state(), &id).await
}

/// Only the adult the service is signed in as, checked before, right before the command leaves
/// (still the same person) and after. What the programming window holds or waits to send belongs
/// to the old location from the moment this starts.
pub async fn set_location_for<F, Fut>(
    service: &DeviceService,
    editor: &EditorDevices,
    current: F,
    id: &str,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = crate::identity::PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    if id.is_empty() || id.len() > 128 {
        return Err("not_found");
    }
    // A device being added goes to the location that is open: it ends first.
    service.cancel_pairing().await;
    let result = service
        .set_location(id, || {
            let shell = current();
            let sub = pressed.sub.clone();
            let editor = editor.clone();
            async move {
                let shell = shell.await;
                allowed(service, &shell)?;
                if shell.sub != sub {
                    return Err("not_signed_in");
                }
                editor.leave_location();
                Ok(())
            }
        })
        .await;
    allowed(service, &current().await)?;
    result
}

/// The command, under the same checks as the list: before, after, and again right before each
/// send, where the account must also still be the one that pressed. `current` reads the shell's
/// session as it is at that moment.
pub async fn control_for<F, Fut>(
    service: &DeviceService,
    current: F,
    id: &str,
    element: Option<i64>,
    on: bool,
) -> Result<(), &'static str>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = crate::identity::PublicState>,
{
    let pressed = current().await;
    allowed(service, &pressed)?;
    let result = service
        .control_power_if(id, element, on, || {
            let shell = current();
            let sub = pressed.sub.clone();
            async move {
                let shell = shell.await;
                allowed(service, &shell)?;
                if shell.sub != sub {
                    return Err("not_signed_in");
                }
                Ok(())
            }
        })
        .await;
    allowed(service, &current().await)?;
    result.map_err(|e| e.code())
}

/// [`control_for`] for a session that does not change while it runs (tests).
#[cfg(test)]
pub async fn control_for_shell(
    service: &DeviceService,
    shell: &crate::identity::PublicState,
    id: &str,
    element: Option<i64>,
    on: bool,
) -> Result<(), &'static str> {
    control_for(
        service,
        || std::future::ready(shell.clone()),
        id,
        element,
        on,
    )
    .await
}

// ---- the programming window (ADR-12) ------------------------------------------------------

/// The command answered by [`control_from_editor`] instead of `generate_handler!`.
pub const EDITOR_CONTROL: &str = "editor_devices_control";

fn editor_only(window: &WebviewWindow) -> Result<(), &'static str> {
    (window.label() == EDITOR)
        .then_some(())
        .ok_or("not_allowed")
}

#[tauri::command]
pub async fn editor_devices_snapshot(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DeviceState>,
    editor: State<'_, EditorDevices>,
) -> Result<Snapshot, &'static str> {
    editor_only(&window)?;
    Ok(editor
        .snapshot(&state.service, || windows::caller(&app))
        .await)
}

/// The stop button: nothing that waits is sent. Not `async`: it takes effect as it arrives.
#[tauri::command]
pub fn editor_devices_stop(
    window: WebviewWindow,
    editor: State<'_, EditorDevices>,
) -> Result<(), &'static str> {
    editor_only(&window)?;
    editor.pacer.stop();
    Ok(())
}

#[derive(Serialize)]
pub struct DeviceTarget {
    kind: &'static str,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    element: Option<i64>,
}

impl From<DeviceIntent> for DeviceTarget {
    fn from(intent: DeviceIntent) -> Self {
        Self {
            kind: "device",
            id: intent.id,
            element: intent.element,
        }
    }
}

/// The device the person chose to program on the home screen, once.
#[tauri::command]
pub async fn editor_devices_take_intent(
    app: AppHandle,
    window: WebviewWindow,
    intents: State<'_, IntentSlot>,
) -> Result<Option<DeviceTarget>, &'static str> {
    editor_only(&window)?;
    let caller = windows::caller(&app).await;
    if caller.foreign {
        return Ok(None);
    }
    Ok(intents
        .take_device(windows::signed_in_sub(&caller.shell))
        .map(DeviceTarget::from))
}

/// The arguments of `editor_devices_control`; `command` is judged later, after `epoch`.
fn control_arguments(body: &InvokeBody) -> Option<(u64, String, Value, bool)> {
    let InvokeBody::Json(body) = body else {
        return None;
    };
    Some((
        body.get("epoch")?.as_u64()?,
        body.get("id")?.as_str()?.to_string(),
        body.get("command")?.clone(),
        body.get("retry").and_then(Value::as_bool).unwrap_or(false),
    ))
}

/// `editor_devices_control`, taken from the invoke handler itself: the count of stops has to be
/// read the moment the command arrives, in the order the page sent them (an `async` command only
/// starts later, possibly after a stop that followed it). The capability files are applied before
/// the invoke handler is reached.
pub fn control_from_editor(invoke: Invoke) -> bool {
    let Invoke {
        message, resolver, ..
    } = invoke;
    let webview = message.webview_ref();
    let app = webview.app_handle().clone();
    if webview.label() != EDITOR {
        resolver.reject("not_allowed");
        return true;
    }
    let editor = app.state::<EditorDevices>().inner().clone();
    let stops = editor.pacer.stops();
    let arguments = control_arguments(message.payload());
    resolver.respond_async(async move {
        let Some((epoch, id, command, retry)) = arguments else {
            return Err(InvokeError::from("refused"));
        };
        let service = app.state::<DeviceState>().service.clone();
        let caller = {
            let app = app.clone();
            move || {
                let app = app.clone();
                async move { windows::caller(&app).await }
            }
        };
        editor
            .control(&service, caller, stops, epoch, &id, &command, retry)
            .await
            .map_err(InvokeError::from)
    });
    true
}

/// "Lập trình" on a device card: open the programming window with that device chosen.
#[tauri::command]
pub async fn devices_program(
    app: AppHandle,
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    id: String,
    element: Option<i64>,
) -> Result<(), &'static str> {
    let shell = identity.identity.state().await;
    allowed(&state.service, &shell)?;
    if id.is_empty() || id.len() > 128 || id.contains('#') {
        return Err("not_found");
    }
    let intent = Intent::Device(DeviceIntent { id, element });
    windows::open_editor_for(&app, Some(intent), || true)
        .await
        .map_err(|_| "unavailable")
}

/// The service's answer to `sign_in` as the Devices screen needs it: `Ok`, or a stable code.
/// `wrong_password` (Rogo status 2102), `busy` (another sign-in or a sign-out is running),
/// `unavailable` (anything else).
pub fn sign_in_result(reply: &serde_json::Value) -> Result<(), &'static str> {
    use serde_json::Value;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    let error = super::protocol::error_of(reply);
    if error == Some("already_signed_in")
        && reply.get("same_account").and_then(Value::as_bool) == Some(true)
    {
        return Ok(());
    }
    match (error, reply.get("rogo_status").and_then(Value::as_i64)) {
        (Some("rogo_sign_in_failed"), Some(2102)) => Err("wrong_password"),
        (Some(e), _) if e.contains("already running") || e.contains("sign_out running") => {
            Err("busy")
        }
        _ => Err("unavailable"),
    }
}

/// The adult types the password once, here: the shell account's e-mail (kept with the session, or
/// typed once if an older session has none) and that password go to the service's `sign_in`, then
/// the service gives the shell its token and the marker is written. The password is wiped after
/// the write and never stored. The shell's own session is not touched, whatever the answer:
/// a wrong password changes nothing but this box.
#[tauri::command]
pub async fn devices_sign_in(
    state: State<'_, DeviceState>,
    identity: State<'_, IdentityState>,
    password: String,
    email: Option<String>,
) -> Result<(), &'static str> {
    let password = zeroize::Zeroizing::new(password);
    let shell = identity.identity.state().await;
    let adult = matches!(shell.state, Phase::SignedIn | Phase::Offline)
        && shell.kind == Some(crate::identity::client::Kind::Adult);
    if !adult {
        return Err("not_allowed");
    }
    if state.service.state().state != "ready" {
        return Err("not_ready");
    }
    let sub = shell.sub.clone().unwrap_or_default();
    let email = match identity.identity.email().await {
        Some(e) => e,
        None => match email
            .map(|e| e.trim().to_string())
            .filter(|e| e.contains('@'))
        {
            Some(e) => e,
            None => return Err("need_email"),
        },
    };
    let reply = state
        .service
        .sign_in_as(&email, &password, &sub)
        .await
        .map_err(|_| "unavailable")?;
    let result = sign_in_result(&reply);
    super::trace::note(
        "devices_sign_in",
        &[("result", result.err().unwrap_or("ok"))],
    );
    result
}

#[tauri::command]
pub fn devices_state(state: State<'_, DeviceState>) -> PublicState {
    state.service.state()
}

/// App quit, by any path: stop the service and wait for it (at most 10 s, then SIGKILL).
pub fn stop_blocking(app: &AppHandle) {
    if let Some(state) = app.try_state::<DeviceState>() {
        tauri::async_runtime::block_on(state.service.stop());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::client::Kind;

    fn service(state: &'static str, signed_in: bool, thingedu: &str) -> PublicState {
        PublicState {
            state,
            reason: None,
            signed_in,
            thingedu_state: thingedu.into(),
            profile: Some("test".into()),
            retry_after_sec: None,
            signing_in: false,
        }
    }

    #[test]
    fn the_services_answer_to_a_sign_in_maps_to_the_screens_codes() {
        use serde_json::json;
        assert_eq!(
            sign_in_result(&json!({"ok": true, "signed_in": true})),
            Ok(())
        );
        assert_eq!(
            sign_in_result(
                &json!({"ok": false, "error": "already_signed_in", "same_account": true})
            ),
            Ok(())
        );
        assert_eq!(
            sign_in_result(
                &json!({"ok": false, "error": "rogo_sign_in_failed", "rogo_status": 2102})
            ),
            Err("wrong_password")
        );
        assert_eq!(
            sign_in_result(
                &json!({"ok": false, "error": "rogo_sign_in_failed", "rogo_status": -1})
            ),
            Err("unavailable")
        );
        assert_eq!(
            sign_in_result(&json!({"ok": false, "error": "sign_out running"})),
            Err("busy")
        );
        assert_eq!(
            sign_in_result(&json!({"ok": false, "error": "sign_in already running"})),
            Err("busy")
        );
        assert_eq!(sign_in_result(&json!({"ok": false})), Err("unavailable"));
    }

    #[test]
    fn an_intent_is_the_shape_the_editor_reads() {
        let target = DeviceTarget::from(DeviceIntent {
            id: "at20".into(),
            element: Some(2),
        });
        assert_eq!(
            serde_json::to_value(&target).unwrap(),
            serde_json::json!({"kind": "device", "id": "at20", "element": 2})
        );
        // For the editor's own contract test (`SHELL_CONTRACT_DIR`).
        if let Some(dir) = std::env::var_os("SHELL_CONTRACT_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            let file = Path::new(&dir).join("intent-device.json");
            std::fs::write(file, serde_json::to_vec_pretty(&target).unwrap()).unwrap();
        }
    }

    use super::needs_sign_out_idle;

    #[test]
    fn nothing_is_signed_out_while_the_shell_is_handing_a_password_over() {
        let ready_in = service("ready", true, "active");
        // The service reports the account before the marker is written: without this guard the
        // new session was signed out again (the correct password never led to a list).
        assert!(needs_sign_out_idle(&ready_in, Some("tu_a"), None));
        assert!(!needs_sign_out(&ready_in, Some("tu_a"), None, true));
        assert!(!needs_sign_out(&ready_in, None, Some("tu_b"), true));
        assert!(!needs_sign_out(
            &service("starting", false, "none"),
            None,
            None,
            true
        ));
    }

    #[test]
    fn the_service_is_signed_out_unless_it_holds_exactly_the_shells_account() {
        let ready_in = service("ready", true, "active");
        // No shell session: any account in the service goes.
        assert!(needs_sign_out_idle(&ready_in, None, Some("tu_a")));
        assert!(needs_sign_out_idle(
            &service("ready", false, "active"),
            None,
            None
        ));
        assert!(!needs_sign_out_idle(
            &service("ready", false, "none"),
            None,
            None
        ));
        // A shell session: only the matching marker keeps the service's account.
        assert!(!needs_sign_out_idle(&ready_in, Some("tu_a"), Some("tu_a")));
        assert!(
            needs_sign_out_idle(&ready_in, Some("tu_a"), Some("tu_b")),
            "another person's marker"
        );
        assert!(
            needs_sign_out_idle(&ready_in, Some("tu_a"), None),
            "no marker at all"
        );
        assert!(
            !needs_sign_out_idle(&service("ready", false, "none"), Some("tu_a"), None),
            "nobody in the service: nothing to do"
        );
        // While it is starting the debt is recorded only when the shell has no session; with one,
        // nothing is owed (the service may be restoring that very account).
        assert!(needs_sign_out_idle(
            &service("starting", false, "none"),
            None,
            None
        ));
        assert!(!needs_sign_out_idle(
            &service("starting", false, "none"),
            Some("tu_a"),
            Some("tu_a")
        ));
        assert!(!needs_sign_out_idle(
            &service("starting", false, "none"),
            Some("tu_a"),
            None
        ));
        for state in ["absent", "failed", "stopped", "mismatch"] {
            assert!(
                !needs_sign_out_idle(&service(state, true, "active"), None, None),
                "{state}"
            );
        }
    }

    fn shell(
        state: crate::identity::Phase,
        kind: Option<Kind>,
        sub: Option<&str>,
    ) -> crate::identity::PublicState {
        crate::identity::PublicState {
            state,
            sub: sub.map(str::to_string),
            kind,
            display_name: None,
            email: None,
            remembered: true,
            reason: None,
            restoring: false,
        }
    }

    #[test]
    fn the_list_is_only_for_the_adult_whose_account_the_service_holds() {
        use crate::identity::Phase::*;
        let adult = shell(SignedIn, Some(Kind::Adult), Some("tu_a"));
        assert!(may_list(&adult, Some("tu_a")));
        assert!(may_list(
            &shell(Offline, Some(Kind::Adult), Some("tu_a")),
            Some("tu_a")
        ));
        assert!(
            !may_list(&adult, Some("tu_b")),
            "the service holds somebody else"
        );
        assert!(!may_list(&adult, None), "no marker");
        assert!(
            !may_list(
                &shell(SignedIn, Some(Kind::Student), Some("tu_a")),
                Some("tu_a")
            ),
            "a student"
        );
        assert!(
            !may_list(&shell(Guest, None, None), Some("tu_a")),
            "a guest"
        );
        assert!(
            !may_list(
                &shell(Expired, Some(Kind::Adult), Some("tu_a")),
                Some("tu_a")
            ),
            "an ended session"
        );
    }

    #[test]
    fn each_pair_expects_its_own_profile_and_only_the_test_pair_passes_a_url() {
        assert_eq!(
            expectation(Some("test"), Some("https://tn-api-test.bapbean.com/")),
            Some(("test", Some("https://tn-api-test.bapbean.com".to_string())))
        );
        assert_eq!(
            expectation(Some("release"), Some("https://id.thing.ai.vn")),
            Some(("release", None))
        );
        assert_eq!(expectation(Some("local"), Some("http://localhost:1")), None);
        assert_eq!(expectation(None, None), None);
        assert_eq!(expectation(Some("test"), None), None);
    }
}
