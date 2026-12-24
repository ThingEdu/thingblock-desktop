//! Webview-facing commands of the sign-in module. Allowed in the `home` window only (see
//! `capabilities/home.json`); the editor window cannot call them.

use std::path::Path;
use std::sync::Arc;

use reqwest::Url;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use super::client::ApiClient;
use super::store::KeyringStore;
use super::{
    Events, Identity, IdentityError, LoginOutcome, PublicState, ResendResult, ResetResult, Timing,
    VerifyResult, CALL_TIMEOUT,
};
use crate::device_service::commands::DeviceState;
use crate::windows::HOME;

/// Event the home window listens to; carries a `PublicState`, never a token.
pub const CHANGED_EVENT: &str = "identity://changed";

/// Addresses of the account service and of Thing Notebook, fixed when the app is built
/// (`THINGEDU_API_BASE`, `THINGEDU_WEB_BASE`). Debug builds also read them from the environment,
/// so a developer can point the app at a local service without rebuilding.
pub struct Endpoints {
    pub api: Option<Url>,
    pub web: Option<Url>,
}

impl Endpoints {
    pub fn from_build() -> Self {
        Self {
            api: pick(option_env!("THINGEDU_API_BASE"), "THINGEDU_API_BASE"),
            web: pick(option_env!("THINGEDU_WEB_BASE"), "THINGEDU_WEB_BASE"),
        }
    }
}

fn pick(built_in: Option<&str>, var: &str) -> Option<Url> {
    let from_env = if cfg!(debug_assertions) {
        std::env::var(var).ok()
    } else {
        None
    };
    from_env
        .as_deref()
        .or(built_in)
        .filter(|value| !value.trim().is_empty())
        .and_then(parse_base)
}

/// `THINGEDU_DEV_CLIENT_IP_HEADER="CF-Connecting-IP: 127.0.0.1"`. Debug builds only: this code
/// does not exist in a release build.
#[cfg(debug_assertions)]
fn dev_setting() -> Option<String> {
    std::env::var("THINGEDU_DEV_CLIENT_IP_HEADER").ok()
}

/// Headers sent on every call: none in a release build.
fn client_headers(base: &Url) -> reqwest::header::HeaderMap {
    #[cfg(debug_assertions)]
    {
        dev_client_ip_header(base, dev_setting().as_deref())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = base;
        reqwest::header::HeaderMap::new()
    }
}

/// Local development only. The service's public door expects its proxy (Cloudflare) to add the
/// header that names the person's address, and answers 400 without it. With nothing in front of a
/// local service, a developer can have the app send that header itself. It is guarded three ways:
/// the setting is read only in debug builds (`dev_setting`), it is honoured only when the service
/// address is on this computer, and a real build never has a way to set it. In real use the app
/// must NOT send it: the proxy adds it, and an app-supplied value would be ignored or refused.
#[cfg(debug_assertions)]
pub fn dev_client_ip_header(base: &Url, setting: Option<&str>) -> reqwest::header::HeaderMap {
    use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
    let mut headers = HeaderMap::new();
    let local = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if let (true, Some((name, value))) = (local, setting.and_then(|s| s.split_once(':'))) {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.trim().as_bytes()),
            HeaderValue::from_str(value.trim()),
        ) {
            log::warn!("development: sending {name} to the local account service");
            headers.insert(name, value);
        }
    }
    headers
}

/// A base address must be https. Plain http is accepted only in a debug build and only for this
/// computer (a local service while developing); a release build refuses it.
pub fn parse_base(value: &str) -> Option<Url> {
    parse_base_with(value, cfg!(debug_assertions))
}

fn parse_base_with(value: &str, allow_local_http: bool) -> Option<Url> {
    let url = Url::parse(value.trim()).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    match url.scheme() {
        "https" => Some(url),
        "http" if local && allow_local_http => Some(url),
        _ => None,
    }
}

struct TauriEvents {
    app: AppHandle,
}

impl Events for TauriEvents {
    fn changed(&self, state: &PublicState) {
        if let Err(e) = self.app.emit_to(HOME, CHANGED_EVENT, state) {
            log::warn!("could not tell the home window about the sign-in change: {e}");
        }
        // The device service must follow: no session, no service account.
        crate::device_service::commands::reconcile(&self.app);
        // And the programming window: nothing of the account before goes to the next one.
        crate::windows::session_changed(&self.app);
    }

    fn restored(&self) {
        crate::device_service::commands::reconcile(&self.app);
    }
}

/// Managed state: the sign-in module and the web address.
pub struct IdentityState {
    pub identity: Identity,
    pub web: Option<Url>,
}

/// Build the module, manage it and start its background refresher.
pub fn install(app: &AppHandle, data_dir: &Path) {
    let endpoints = Endpoints::from_build();
    let api = endpoints.api.map(|base| {
        let headers = client_headers(&base);
        ApiClient::with_headers(base, env!("CARGO_PKG_VERSION"), CALL_TIMEOUT, headers)
    });
    if api.is_none() {
        log::info!("no account server address in this build: sign-in is off, so no product opens");
    }
    let identity = Identity::new(
        api,
        Arc::new(KeyringStore),
        data_dir,
        Arc::new(TauriEvents { app: app.clone() }),
        Timing::default(),
    );
    app.manage(IdentityState {
        identity: identity.clone(),
        web: endpoints.web,
    });
    tauri::async_runtime::spawn(identity.run());
}

type Out<T> = Result<T, IdentityError>;

#[tauri::command]
pub async fn identity_state(state: State<'_, IdentityState>) -> Result<PublicState, ()> {
    Ok(state.identity.state().await)
}

#[tauri::command]
pub async fn identity_login(
    state: State<'_, IdentityState>,
    devices: State<'_, DeviceState>,
    login: String,
    password: String,
) -> Out<LoginOutcome> {
    // Wiped when it goes out of scope. It is sent to the device service only below, once, now.
    let password = zeroize::Zeroizing::new(password);
    // Said before the shell's own sign-in: its "signed in" reaches the screen first, and the
    // Devices screen must not ask for the password again in that moment.
    let signing_in = devices
        .service
        .state()
        .tile_visible()
        .then(|| devices.service.begin_sign_in());
    let outcome = state.identity.login(&login, &password).await;
    // An adult who has just typed their password is also signed in to the device service (it keeps
    // its own session). Students have no Rogo account and are not forwarded. A failure there
    // never undoes or delays the sign-in of the shell.
    if matches!(outcome, Ok(LoginOutcome::SignedIn))
        && state.identity.kind().await == Some(super::client::Kind::Adult)
    {
        let service = devices.service.clone();
        if service.state().tile_visible() {
            let signing_in = signing_in;
            let email = login.trim().to_string();
            let sub = state.identity.state().await.sub.unwrap_or_default();
            tauri::async_runtime::spawn(async move {
                let _signing_in = signing_in;
                match service.sign_in_as(&email, &password, &sub).await {
                    Ok(reply) => log::info!(
                        "device service sign-in answered ok={}",
                        reply
                            .get("ok")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                    ),
                    Err(e) => log::warn!("device service sign-in: {e:?}"),
                }
            });
        }
    }
    outcome
}

#[tauri::command]
pub async fn identity_verify_email(
    state: State<'_, IdentityState>,
    email: String,
    code: String,
) -> Out<VerifyResult> {
    state.identity.verify_email(&email, &code).await
}

#[tauri::command]
pub async fn identity_resend_code(
    state: State<'_, IdentityState>,
    email: String,
) -> Out<ResendResult> {
    state.identity.resend_code(&email).await
}

#[tauri::command]
pub async fn identity_forgot(state: State<'_, IdentityState>, email: String) -> Out<()> {
    state.identity.forgot(&email).await
}

#[tauri::command]
pub async fn identity_reset(
    state: State<'_, IdentityState>,
    email: String,
    code: String,
    new_password: String,
) -> Out<ResetResult> {
    state.identity.reset(&email, &code, &new_password).await
}

#[tauri::command]
pub async fn identity_complete_password_change(
    state: State<'_, IdentityState>,
    new_password: String,
) -> Out<()> {
    state.identity.complete_password_change(&new_password).await
}

#[tauri::command]
pub async fn identity_logout(
    state: State<'_, IdentityState>,
    devices: State<'_, DeviceState>,
) -> Result<(), ()> {
    // The device service first (its reply takes about 3 s, never more than 12 s), then the shell.
    // Not running yet: the sign-out is owed and done as soon as it is ready.
    devices.service.sign_out_or_owe("shell_logout").await;
    state.identity.logout().await;
    Ok(())
}

/// The Keychain has not answered: offer the sign-in now.
#[tauri::command]
pub async fn identity_restore_skip(state: State<'_, IdentityState>) -> Result<(), ()> {
    state.identity.give_up_restore().await;
    Ok(())
}

#[tauri::command]
pub fn identity_cancel(state: State<'_, IdentityState>) {
    state.identity.cancel();
}

#[derive(Debug, Serialize)]
pub struct OpenedWeb {
    pub url: String,
    pub opened: bool,
}

/// Open a page of Thing Notebook in the system browser. Only the two pages the sign-in needs, on
/// the address configured at build time, can be opened: the webview cannot name a URL.
#[tauri::command]
pub async fn identity_open_web(
    app: AppHandle,
    state: State<'_, IdentityState>,
    page: String,
) -> Out<OpenedWeb> {
    let url =
        web_page(state.web.as_ref(), &page).ok_or_else(|| IdentityError::code("not_configured"))?;
    let opened = match app.opener().open_url(url.as_str(), None::<&str>) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("could not open the browser: {e}");
            false
        }
    };
    Ok(OpenedWeb { url, opened })
}

/// `register` -> `<web>/register?from=thingblock`; `join` -> `<web>/join`.
pub fn web_page(base: Option<&Url>, page: &str) -> Option<String> {
    let mut url = base?.clone();
    let path = format!(
        "{}/{}",
        url.path().trim_end_matches('/'),
        match page {
            "register" => "register",
            "join" => "join",
            _ => return None,
        }
    );
    url.set_path(&path);
    if page == "register" {
        url.set_query(Some("from=thingblock"));
    }
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_build_accepts_https_only() {
        let release = |v: &str| parse_base_with(v, false);
        assert!(release("https://api.example.com").is_some());
        assert!(release("http://localhost:8141").is_none());
        assert!(release("http://127.0.0.1:8141").is_none());
        assert!(release("http://api.example.com").is_none());
        assert!(release("file:///etc").is_none());
        assert!(release("not a url").is_none());
    }

    #[test]
    fn a_debug_build_also_accepts_http_on_this_computer() {
        let debug = |v: &str| parse_base_with(v, true);
        assert!(debug("http://localhost:8141").is_some());
        assert!(debug("http://127.0.0.1:8141").is_some());
        assert!(debug("http://api.example.com").is_none());
        assert!(debug("https://api.example.com").is_some());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_development_ip_header_is_sent_only_to_a_local_service() {
        let local = Url::parse("http://localhost:8142").unwrap();
        let remote = Url::parse("https://api.example.com").unwrap();
        let header = "CF-Connecting-IP: 127.0.0.1";
        let sent = dev_client_ip_header(&local, Some(header));
        assert_eq!(sent.get("cf-connecting-ip").unwrap(), "127.0.0.1");
        assert!(dev_client_ip_header(&remote, Some(header)).is_empty());
        assert!(dev_client_ip_header(&local, None).is_empty());
        assert!(dev_client_ip_header(&local, Some("no colon")).is_empty());
    }

    #[test]
    fn web_pages_are_fixed() {
        let base = Url::parse("https://tn.example.com/app/").unwrap();
        assert_eq!(
            web_page(Some(&base), "register").as_deref(),
            Some("https://tn.example.com/app/register?from=thingblock")
        );
        assert_eq!(
            web_page(Some(&base), "join").as_deref(),
            Some("https://tn.example.com/app/join")
        );
        assert_eq!(web_page(Some(&base), "https://evil.example"), None);
        assert_eq!(web_page(None, "register"), None);
    }
}

/// Whether the account service answers. A build without one has nothing to reach.
#[tauri::command]
pub async fn identity_server_reachable(state: State<'_, IdentityState>) -> Result<bool, ()> {
    Ok(match state.identity.client() {
        Some(client) => client.reachable().await,
        None => true,
    })
}

#[derive(Debug, Serialize)]
pub struct Capabilities {
    /// The device service is bundled and wired (not yet in this build).
    pub devices: bool,
    /// The build has the device service, running or not: the front page introduces it.
    #[serde(rename = "devicesBundled")]
    pub devices_bundled: bool,
    /// Notebook needs both addresses of the build's server pair.
    pub notebook: bool,
    /// `test`, `release`, `local`, or none for a guest-only build.
    pub pair: Option<&'static str>,
    /// Devices and channels can be renamed (see `device_service::admin::RENAME_AVAILABLE`).
    #[serde(rename = "deviceRename")]
    pub device_rename: bool,
}

/// What this build can do, for the home screen: which tiles may exist.
#[tauri::command]
pub fn shell_capabilities(
    state: State<'_, IdentityState>,
    devices: State<'_, DeviceState>,
) -> Capabilities {
    Capabilities {
        devices: devices.service.state().tile_visible(),
        devices_bundled: devices.service.state().state != "absent",
        notebook: state.web.is_some() && state.identity.client().is_some(),
        pair: option_env!("THINGEDU_PAIR"),
        device_rename: crate::device_service::admin::RENAME_AVAILABLE,
    }
}
