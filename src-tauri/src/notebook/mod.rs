//! The Sổ tay tile: open Thing Notebook in the system browser as the signed-in adult
//! (ADR-08 H1/H2). The app asks the account service for a one-time code with its own session
//! and opens `<notebook>/auth/handoff#code=<code>&next=%2F`. The code travels only in the URL
//! fragment, is never logged and never reaches the webview. Anything that goes wrong opens the
//! ordinary `<notebook>/login` page instead.

use std::time::Duration;

use reqwest::Url;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::identity::client::{ApiFailure, Kind};
use crate::identity::commands::IdentityState;
use crate::identity::Identity;

/// The access token must have at least this long to live when it is used.
const MIN_TOKEN_LIFE: Duration = Duration::from_secs(120);

/// What the home screen is told. Never the code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenResult {
    /// `handoff` (straight in), `login` (the ordinary login page), `none` (nothing opened).
    pub opened: &'static str,
    /// `rate_limited`, `try_later`, `signed_out`, `not_configured`, `browser`.
    pub notice: Option<&'static str>,
    pub retry_after_sec: Option<u64>,
}

impl OpenResult {
    fn handoff() -> Self {
        Self {
            opened: "handoff",
            notice: None,
            retry_after_sec: None,
        }
    }
    fn login(notice: Option<&'static str>, retry_after_sec: Option<u64>) -> Self {
        Self {
            opened: "login",
            notice,
            retry_after_sec,
        }
    }
    fn none(notice: &'static str) -> Self {
        Self {
            opened: "none",
            notice: Some(notice),
            retry_after_sec: None,
        }
    }
}

/// Opens an address in the system browser. A trait so tests can look at what would be opened.
pub trait Browser: Send + Sync {
    fn open(&self, url: &str) -> bool;
}

struct SystemBrowser(AppHandle);

impl Browser for SystemBrowser {
    fn open(&self, url: &str) -> bool {
        match self.0.opener().open_url(url, None::<&str>) {
            Ok(()) => true,
            Err(e) => {
                // The address may hold a code: log the failure, not the address.
                log::warn!("could not open the browser: {e}");
                false
            }
        }
    }
}

fn is_code(code: &str) -> bool {
    (20..=256).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn page(web: &Url, path: &str) -> Url {
    let mut url = web.clone();
    let joined = format!("{}{}", url.path().trim_end_matches('/'), path);
    url.set_path(&joined);
    url
}

/// `<web>/auth/handoff#code=<code>&next=%2F`: the code after `#`, never after `?`.
pub fn handoff_url(web: &Url, code: &str) -> Option<Url> {
    if !is_code(code) {
        return None;
    }
    let mut url = page(web, "/auth/handoff");
    url.set_query(None);
    url.set_fragment(Some(&format!("code={code}&next=%2F")));
    Some(url)
}

pub fn login_url(web: &Url) -> Url {
    page(web, "/login")
}

/// Only the two Notebook pages on the build's own address may be opened, and only the handoff
/// page may carry a fragment.
fn allowed(web: &Url, url: &Url) -> bool {
    let same_origin = url.origin() == web.origin();
    let handoff = page(web, "/auth/handoff");
    let login = page(web, "/login");
    same_origin
        && url.query().is_none()
        && ((url.path() == handoff.path())
            || (url.path() == login.path() && url.fragment().is_none()))
}

fn open_checked(browser: &dyn Browser, web: &Url, url: &Url) -> bool {
    allowed(web, url) && browser.open(url.as_str())
}

/// One press of the tile.
pub async fn open_notebook(
    identity: &Identity,
    web: Option<&Url>,
    browser: &dyn Browser,
) -> OpenResult {
    let Some(web) = web else {
        return OpenResult::none("not_configured");
    };
    let login = |notice, retry| {
        if open_checked(browser, web, &login_url(web)) {
            OpenResult::login(notice, retry)
        } else {
            OpenResult::none("browser")
        }
    };
    match identity.kind().await {
        // Guests are sent to the sign-in box by the screen; students never get a code.
        None => return OpenResult::none("signed_out"),
        Some(Kind::Student) => return login(None, None),
        Some(Kind::Adult) => {}
    }
    let (Some(api), Some(token)) = (
        identity.client(),
        identity.access_token(MIN_TOKEN_LIFE).await,
    ) else {
        return OpenResult::none("signed_out");
    };
    // Exactly one attempt: the code is single use and the route is rate limited.
    match api.handoff(token.expose()).await {
        Ok(issued) => match handoff_url(web, issued.code.expose()) {
            Some(url) if open_checked(browser, web, &url) => OpenResult::handoff(),
            Some(_) => OpenResult::none("browser"),
            None => login(Some("try_later"), None),
        },
        Err(ApiFailure::Refused(e)) => match (e.status, e.code.as_str()) {
            (_, "SESSION_EXPIRED") => {
                identity.expire().await;
                OpenResult::none("signed_out")
            }
            (_, "RATE_LIMITED") => login(Some("rate_limited"), e.retry_after_sec),
            (404 | 405, _) | (_, "FEATURE_DISABLED" | "FORBIDDEN" | "VALIDATION_FAILED") => {
                login(None, None)
            }
            _ => login(Some("try_later"), None),
        },
        Err(ApiFailure::Server { status: 404 | 405 }) => login(None, None),
        Err(_) => login(Some("try_later"), None),
    }
}

#[tauri::command]
pub async fn notebook_open(
    app: AppHandle,
    state: State<'_, IdentityState>,
) -> Result<OpenResult, ()> {
    Ok(open_notebook(&state.identity, state.web.as_ref(), &SystemBrowser(app)).await)
}

#[cfg(test)]
mod tests;
