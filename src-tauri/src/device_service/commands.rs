//! Wiring of the device service into the app: where its package is, when it starts, what the
//! home window may ask. Allowed in the `home` window only.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use super::{Config, DeviceService, Keys, Notify, PublicState, Timing};
use crate::identity::commands::IdentityState;
use crate::identity::Phase;
use crate::windows::HOME;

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
}

pub struct DeviceState {
    pub service: DeviceService,
    reconciling: AtomicBool,
}

/// The shell has no session (signed out, expired, disabled, never signed in): the device service
/// must not stay signed in as anyone. Called on every change of either side.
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
        if !identity.identity.is_restored() {
            return;
        }
        let shell = identity.identity.state().await;
        if matches!(shell.state, Phase::SignedIn | Phase::Offline) {
            return;
        }
        let service = devices.service.state();
        let holds_account = service.signed_in || service.thingedu_state != "none";
        let needs = (service.state == "ready" && holds_account) || service.state == "starting";
        if needs && !devices.reconciling.swap(true, Ordering::SeqCst) {
            devices.service.sign_out_or_owe().await;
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
    let keys = Keys::load(
        &|name| std::env::var(name).ok(),
        Some(&data_dir.join(KEYS_FILE)),
    );
    if keys.is_none() && !demo {
        return Err("no_keys");
    }
    Ok(Config {
        package_dir: dir,
        executable,
        data_dir: data_dir.join("device-service"),
        expected_profile,
        thingedu_url,
        keys,
        demo,
    })
}

/// The device list for the Devices screen.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicesList {
    pub devices: Vec<super::bridge::Device>,
}

/// `Err` carries a stable code the screen maps to a message: `not_ready`, `not_signed_in`, `unavailable`.
#[tauri::command]
pub async fn devices_list(state: State<'_, DeviceState>) -> Result<DevicesList, &'static str> {
    use super::BridgeError::*;
    state
        .service
        .list_devices()
        .await
        .map(|devices| DevicesList { devices })
        .map_err(|e| match e {
            NotReady => "not_ready",
            NotSignedIn => "not_signed_in",
            Http => "unavailable",
        })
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
