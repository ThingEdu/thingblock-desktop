//! Sign-in for the home screen, entirely in Rust.
//!
//! Tokens never leave this module: the webview gets `PublicState` (who, never a token) and the
//! outcome of each call. The access token lives in memory only. The session is always kept: the
//! refresh token (with the server's retry window) goes to the OS secret store (see `store`); if the
//! store refuses, the session stays in memory and `remembered` is false. The session is refreshed shortly before the access token expires; running out of
//! network is "Ngoại tuyến", not a sign-out; a session the service no longer knows is "expired".

pub mod client;
pub mod commands;
pub mod refresh;
pub mod store;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::Mutex;

use client::{
    ApiClient, ApiError, ApiFailure, Kind, ResendInfo, ResetOutcome, Secret, StudentLogin, Tokens,
    VerifyOutcome,
};
use store::{Profile, ProfileFile, SecretStore, StoredSession};

/// Every call to the service waits at most this long.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Guest,
    SignedIn,
    Offline,
    Expired,
}

/// The only thing the webview ever learns about the session.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicState {
    pub state: Phase,
    pub sub: Option<String>,
    pub kind: Option<Kind>,
    pub display_name: Option<String>,
    /// An adult's own e-mail: the account screen shows it, and after a session ran out the
    /// sign-in box is filled with it.
    pub email: Option<String>,
    /// Whether this sign-in is kept on this computer ("Ghi nhớ tôi").
    pub remembered: bool,
    /// Why the session ended when it was not the person's doing: `disabled`.
    pub reason: Option<String>,
    /// The kept session is still being looked for: `guest` does not mean signed out yet.
    pub restoring: bool,
}

/// The e-mail is left out: it must not reach a log.
impl std::fmt::Debug for PublicState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicState")
            .field("state", &self.state)
            .field("sub", &self.sub)
            .field("kind", &self.kind)
            .field("display_name", &self.display_name)
            .field("remembered", &self.remembered)
            .field("reason", &self.reason)
            .field("restoring", &self.restoring)
            .finish_non_exhaustive()
    }
}

/// Receives every change of `PublicState`.
pub trait Events: Send + Sync {
    fn changed(&self, state: &PublicState);
    /// The kept session was looked for at start-up (found or not): from now on "signed out"
    /// means signed out.
    fn restored(&self) {}
}

#[derive(Debug, Clone)]
pub struct Timing {
    /// Refresh when the access token has this long left.
    pub lead: Duration,
    /// First retry delay after a network failure; doubles up to `retry_max`.
    pub retry_base: Duration,
    pub retry_max: Duration,
    /// How often the refresher looks at the clock (also what catches a wake from sleep).
    pub tick: Duration,
    /// One "second" of the retry schedule (see `refresh`): a real second, shortened only by tests.
    pub unit: Duration,
    /// How long a caller that needs an access token waits for a refresh that is running.
    pub waiter_max: Duration,
    /// How long a sign-in waits for the secret store to keep the session.
    pub store_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            lead: Duration::from_secs(60),
            retry_base: Duration::from_secs(30),
            retry_max: Duration::from_secs(600),
            tick: Duration::from_secs(15),
            unit: Duration::from_secs(1),
            waiter_max: Duration::from_secs(18),
            store_wait: Duration::from_secs(15),
        }
    }
}

impl Timing {
    /// Delay before retry number `attempt` (0-based): 30 s, 60 s, 120 s ... at most 10 minutes.
    pub fn retry_delay(&self, attempt: u32) -> Duration {
        let factor = 1u32.checked_shl(attempt.min(16)).unwrap_or(u32::MAX);
        self.retry_base
            .checked_mul(factor)
            .unwrap_or(self.retry_max)
            .min(self.retry_max)
    }
}

/// What the screens need to know when a call fails. `code` is stable; the wording is the UI's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityError {
    pub code: String,
    pub retry_after_sec: Option<u64>,
    pub scope: Option<String>,
    pub attempts_left: Option<u64>,
    pub rule: Option<String>,
}

impl IdentityError {
    fn code(code: &str) -> Self {
        Self {
            code: code.into(),
            retry_after_sec: None,
            scope: None,
            attempts_left: None,
            rule: None,
        }
    }

    fn from_api(failure: ApiFailure) -> Self {
        match failure {
            ApiFailure::Network => Self::code("offline"),
            ApiFailure::Timeout | ApiFailure::Lost => Self::code("timeout"),
            ApiFailure::Server { .. } => Self::code("busy"),
            ApiFailure::Refused(refused) => {
                let ApiError {
                    status,
                    code,
                    retry_after_sec,
                    scope,
                    attempts_left,
                    rule,
                    field: _,
                } = *refused;
                let mapped = match code.as_str() {
                    "INVALID_CREDENTIALS" => "invalid_credentials",
                    "LOGIN_LOCKED" => "locked",
                    "RATE_LIMITED" => "rate_limited",
                    "ACCOUNT_DISABLED" => "account_disabled",
                    "LINK_REQUIRES_SUPPORT" | "FORBIDDEN" => "account_support",
                    "CODE_INVALID_OR_EXPIRED" => "code_invalid",
                    "WEAK_PASSWORD" => "weak_password",
                    "VALIDATION_FAILED" | "BAD_REQUEST" => "validation",
                    "PASSWORD_CHANGE_REQUIRED" => "change_expired",
                    "EMAIL_ALREADY_REGISTERED" => "email_registered",
                    "EMAIL_NOT_VERIFIED" => "email_not_verified",
                    "PROVIDER_UNAVAILABLE"
                    | "PROVIDER_ERROR"
                    | "UNAVAILABLE"
                    | "INTERNAL"
                    | "SERVICE_MISCONFIGURED" => "busy",
                    _ if status >= 500 => "busy",
                    _ => "unknown",
                };
                Self {
                    code: mapped.into(),
                    retry_after_sec,
                    scope,
                    attempts_left,
                    rule,
                }
            }
        }
    }
}

type Outcome<T> = Result<T, IdentityError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "next", rename_all = "snake_case")]
pub enum LoginOutcome {
    SignedIn,
    /// The email has not used its code yet: show the code screen.
    NeedCode {
        email: String,
    },
    /// A student with a temporary password must choose a new one.
    PasswordChange {
        #[serde(rename = "expiresAt")]
        expires_at: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "next", rename_all = "snake_case")]
pub enum VerifyResult {
    SignedIn,
    /// The code was right but the service did not sign the person in: sign in with the password.
    SignIn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "next", rename_all = "snake_case")]
pub enum ResetResult {
    SignedIn,
    /// The password changed; one more step, the code from the mail.
    VerifyEmail,
    SignIn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResendResult {
    pub next_resend_in_sec: Option<u64>,
    pub resends_left_this_hour: Option<u64>,
}

impl From<ResendInfo> for ResendResult {
    fn from(info: ResendInfo) -> Self {
        Self {
            next_resend_in_sec: info.next_resend_in_sec,
            resends_left_this_hour: info.resends_left_this_hour,
        }
    }
}

struct PendingChange {
    token: Secret,
    expires_at_ms: i64,
}

struct Session {
    phase: Phase,
    profile: Option<Profile>,
    access_expires_ms: i64,
    /// The access token: in memory only, for the hand-off to Thing Notebook.
    access: Option<Secret>,
    refresh: Option<Secret>,
    /// `refreshRetryWindowSec` of the last token answer.
    window_sec: u32,
    /// Epoch ms of the first send of a refresh that was running when the app last stopped.
    resume_first_send_ms: Option<i64>,
    remembered: bool,
    reason: Option<&'static str>,
    /// The adult's e-mail of a session that ran out. In memory only: everything kept on disk is
    /// removed with the session. A sign-out or a new sign-in forgets it.
    expired_email: Option<String>,
    offline_attempts: u32,
    next_retry_ms: i64,
    /// Bumped whenever the session is replaced, so a slow call cannot write into a newer one.
    generation: u64,
}

impl Session {
    fn guest(generation: u64) -> Self {
        Self {
            phase: Phase::Guest,
            profile: None,
            access_expires_ms: 0,
            access: None,
            refresh: None,
            window_sec: client::DEFAULT_RETRY_WINDOW_SEC,
            resume_first_send_ms: None,
            remembered: false,
            reason: None,
            expired_email: None,
            offline_attempts: 0,
            next_retry_ms: 0,
            generation,
        }
    }

    /// The session `previous` ran out: nobody is signed in, only the adult's e-mail stays.
    fn expired(generation: u64, previous: &Session, reason: Option<&'static str>) -> Self {
        Self {
            phase: Phase::Expired,
            reason,
            expired_email: previous.email(),
            ..Self::guest(generation)
        }
    }

    /// Students have no e-mail here.
    fn email(&self) -> Option<String> {
        match &self.profile {
            Some(p) => p.email.clone().filter(|_| p.kind == Kind::Adult),
            None => self.expired_email.clone(),
        }
    }

    fn public(&self) -> PublicState {
        PublicState {
            state: self.phase,
            sub: self.profile.as_ref().map(|p| p.sub.clone()),
            kind: self.profile.as_ref().map(|p| p.kind),
            display_name: self.profile.as_ref().and_then(|p| p.display_name.clone()),
            email: self.email(),
            remembered: self.remembered,
            reason: self.reason.map(str::to_string),
            restoring: false,
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `sub` shortened for logs: enough to tell people apart, not enough to be an identifier.
fn short(sub: &str) -> &str {
    sub.get(..11).unwrap_or(sub)
}

/// Turn what a person pasted into the shape the service expects: upper case, no spaces or
/// hyphens, exactly six letters or digits.
pub fn normalize_code(raw: &str) -> Option<String> {
    let code: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_uppercase)
        .collect();
    (code.chars().count() == 6 && code.chars().all(|c| c.is_ascii_alphanumeric())).then_some(code)
}

struct Shared {
    restored: AtomicBool,
    /// The person did not wait for the kept session (see `give_up_restore`).
    given_up: AtomicBool,
    /// One `establish` at a time, so the "is there a session" check and the write are one step.
    establish_gate: Mutex<()>,
    /// Set once the secret store has refused: it is not asked again during this run.
    store_refused: AtomicBool,
    api: Option<ApiClient>,
    store: Arc<dyn SecretStore>,
    profile_file: ProfileFile,
    events: Arc<dyn Events>,
    timing: Timing,
    session: Mutex<Session>,
    pending_change: Mutex<Option<PendingChange>>,
    /// One refresh at a time (single flight).
    refresh_gate: Mutex<()>,
    /// Bumped by `cancel` and `logout`; a sign-in that started before is dropped when it ends.
    epoch: AtomicU64,
    generation: AtomicU64,
}

#[derive(Clone)]
pub struct Identity {
    shared: Arc<Shared>,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f)
        .await
        .expect("secret store calls do not panic")
}

impl Identity {
    /// `api` is `None` when the build has no account server address: nobody can then sign in.
    pub fn new(
        api: Option<ApiClient>,
        store: Arc<dyn SecretStore>,
        data_dir: &Path,
        events: Arc<dyn Events>,
        timing: Timing,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                restored: AtomicBool::new(false),
                given_up: AtomicBool::new(false),
                establish_gate: Mutex::new(()),
                store_refused: AtomicBool::new(false),
                api,
                store,
                profile_file: ProfileFile::in_dir(data_dir),
                events,
                timing,
                session: Mutex::new(Session::guest(0)),
                pending_change: Mutex::new(None),
                refresh_gate: Mutex::new(()),
                epoch: AtomicU64::new(0),
                generation: AtomicU64::new(0),
            }),
        }
    }

    pub async fn state(&self) -> PublicState {
        let mut state = self.shared.session.lock().await.public();
        state.restoring = self.is_restoring();
        state
    }

    /// The session as it is now, with its number: every sign-in, sign-out and ended session
    /// gets a new one, so "the same person again" can be told from "never left".
    pub async fn who(&self) -> (u64, PublicState) {
        let session = self.shared.session.lock().await;
        let mut state = session.public();
        state.restoring = self.is_restoring();
        (session.generation, state)
    }

    /// An access token together with whose it is, so that one person's work is never sent with
    /// another's token. `None` when there is no usable session.
    pub async fn token_for(&self, min_left: Duration) -> Option<(Secret, String, u64)> {
        let token = self.access_token(min_left).await?;
        let session = self.shared.session.lock().await;
        // The session may have been replaced between the two looks.
        let current = session.access.as_ref()?;
        if current.expose() != token.expose() {
            return None;
        }
        let sub = session.profile.as_ref()?.sub.clone();
        Some((token, sub, session.generation))
    }

    pub fn client(&self) -> Option<&ApiClient> {
        self.shared.api.as_ref()
    }

    /// A sign-in is refused while a session exists (or is being restored): signing in over it
    /// would leave the old refresh token open at the service and everything tied to the earlier
    /// person (the device service, a Notebook hand-off) in place. Sign out first.
    async fn api_for_sign_in(&self) -> Outcome<&ApiClient> {
        if self.shared.session.lock().await.refresh.is_some() {
            return Err(IdentityError::code("already_signed_in"));
        }
        self.api()
    }

    fn api(&self) -> Outcome<&ApiClient> {
        self.shared
            .api
            .as_ref()
            .ok_or_else(|| IdentityError::code("not_configured"))
    }

    fn emit(&self, state: &PublicState) {
        let mut state = state.clone();
        state.restoring = self.is_restoring();
        self.shared.events.changed(&state);
    }

    // ---- sign-in calls -------------------------------------------------------------------

    /// One box for everyone: text with `@` is an adult's email, anything else a student's login.
    pub async fn login(&self, login: &str, password: &str) -> Outcome<LoginOutcome> {
        let api = self.api_for_sign_in().await?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let login = login.trim();
        if login.contains('@') {
            match api.adult_login(login, password).await {
                Ok(tokens) => {
                    self.establish(tokens, Some(login), epoch).await?;
                    Ok(LoginOutcome::SignedIn)
                }
                Err(f) if f.code() == Some("EMAIL_NOT_VERIFIED") => Ok(LoginOutcome::NeedCode {
                    email: login.to_string(),
                }),
                Err(f) => Err(IdentityError::from_api(f)),
            }
        } else {
            match api
                .student_login(login, password)
                .await
                .map_err(IdentityError::from_api)?
            {
                StudentLogin::Ok(tokens) => {
                    self.establish(tokens, None, epoch).await?;
                    Ok(LoginOutcome::SignedIn)
                }
                StudentLogin::PasswordChangeRequired {
                    change_token,
                    expires_at,
                } => {
                    *self.shared.pending_change.lock().await = Some(PendingChange {
                        token: change_token,
                        expires_at_ms: expires_at,
                    });
                    Ok(LoginOutcome::PasswordChange { expires_at })
                }
            }
        }
    }

    pub async fn complete_password_change(&self, new_password: &str) -> Outcome<()> {
        let api = self.api_for_sign_in().await?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let pending = self.shared.pending_change.lock().await.take();
        let Some(pending) = pending.filter(|p| p.expires_at_ms > now_ms()) else {
            return Err(IdentityError::code("change_expired"));
        };
        match api
            .complete_password_change(pending.token.expose(), new_password)
            .await
        {
            Ok(tokens) => self.establish(tokens, None, epoch).await,
            Err(f) => {
                // A refused password can be fixed and sent again with the same ticket; a ticket
                // the service no longer accepts cannot.
                let error = IdentityError::from_api(f);
                if matches!(
                    error.code.as_str(),
                    "weak_password" | "validation" | "offline" | "timeout" | "busy"
                ) {
                    *self.shared.pending_change.lock().await = Some(pending);
                }
                Err(error)
            }
        }
    }

    pub async fn verify_email(&self, email: &str, code: &str) -> Outcome<VerifyResult> {
        let api = self.api_for_sign_in().await?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let code = normalize_code(code).ok_or_else(|| IdentityError::code("code_invalid"))?;
        match api
            .verify_email(email.trim(), &code)
            .await
            .map_err(IdentityError::from_api)?
        {
            VerifyOutcome::SignedIn(tokens) => {
                self.establish(tokens, Some(email), epoch).await?;
                Ok(VerifyResult::SignedIn)
            }
            VerifyOutcome::Verified => Ok(VerifyResult::SignIn),
        }
    }

    pub async fn resend_code(&self, email: &str) -> Outcome<ResendResult> {
        self.api()?
            .resend_code(email.trim())
            .await
            .map(Into::into)
            .map_err(IdentityError::from_api)
    }

    pub async fn forgot(&self, email: &str) -> Outcome<()> {
        self.api()?
            .forgot(email.trim())
            .await
            .map_err(IdentityError::from_api)
    }

    pub async fn reset(&self, email: &str, code: &str, new_password: &str) -> Outcome<ResetResult> {
        let api = self.api_for_sign_in().await?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let code = normalize_code(code).ok_or_else(|| IdentityError::code("code_invalid"))?;
        let (outcome, tokens) = api
            .reset(email.trim(), &code, new_password)
            .await
            .map_err(IdentityError::from_api)?;
        if let Some(tokens) = tokens {
            self.establish(tokens, Some(email), epoch).await?;
        }
        Ok(match outcome {
            ResetOutcome::SignedIn => ResetResult::SignedIn,
            ResetOutcome::VerifyEmail => ResetResult::VerifyEmail,
            ResetOutcome::SignIn => ResetResult::SignIn,
        })
    }

    /// The person pressed "Huỷ" while a call was running: whatever it brings back is dropped.
    pub fn cancel(&self) {
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Forget the session on this computer at once, then tell the service (best effort, in the
    /// background). The returned handle is for tests.
    pub async fn logout(&self) -> Option<tokio::task::JoinHandle<()>> {
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        *self.shared.pending_change.lock().await = None;
        let (token, state) = {
            let mut session = self.shared.session.lock().await;
            let token = session.refresh.take();
            let generation = self.next_generation();
            *session = Session::guest(generation);
            (token, session.public())
        };
        self.forget_stored().await;
        self.emit(&state);
        let token = token?;
        let this = self.clone();
        Some(tokio::spawn(async move {
            // Best effort, a few tries: a person who signs out expects the session to end at
            // the service too. // T-380: the device service's `sign_out` goes here, before this.
            let Some(api) = this.shared.api.as_ref() else {
                return;
            };
            let unit = this.shared.timing.unit;
            for (attempt, wait_sec) in [0u32, 2, 8].into_iter().enumerate() {
                tokio::time::sleep(unit * wait_sec).await;
                match api.logout(token.expose()).await {
                    Ok(()) => return,
                    Err(f) if f.is_session_gone() => return,
                    Err(f) => log::warn!(
                        "sign-out was not confirmed by the account service (try {}): {f:?}",
                        attempt + 1
                    ),
                }
            }
        }))
    }

    fn next_generation(&self) -> u64 {
        self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    // ---- session ---------------------------------------------------------------------------

    /// Install a new session from the service's answer.
    async fn establish(&self, tokens: Tokens, email: Option<&str>, epoch: u64) -> Outcome<()> {
        let _one_at_a_time = self.shared.establish_gate.lock().await;
        if self.shared.epoch.load(Ordering::SeqCst) != epoch {
            // The person cancelled while this was in flight: do not sign in, and do not leave
            // a live session at the service behind.
            if let Some(api) = self.shared.api.as_ref() {
                let _ = api.logout(tokens.refresh_token.expose()).await;
            }
            return Err(IdentityError::code("cancelled"));
        }
        // Another sign-in finished while this one was in flight: keep the first, close this one.
        if self.shared.session.lock().await.refresh.is_some() {
            if let Some(api) = self.shared.api.as_ref() {
                let _ = api.logout(tokens.refresh_token.expose()).await;
            }
            return Err(IdentityError::code("already_signed_in"));
        }
        let profile = Profile {
            sub: tokens.account.sub.clone(),
            kind: tokens.account.kind,
            display_name: tokens.account.display_name.clone(),
            email: email
                .filter(|_| tokens.account.kind == Kind::Adult)
                .map(|e| e.trim().to_string()),
        };
        // A new sign-in replaces whoever was kept on this computer.
        let stored = StoredSession {
            refresh: tokens.refresh_token.expose().to_string(),
            window_sec: tokens.refresh_retry_window_sec,
            first_send_ms: None,
        };
        // A secret store that does not answer must not hold the sign-in: the session is then
        // for this run only.
        let remembered = tokio::time::timeout(self.shared.timing.store_wait, async {
            self.forget_stored().await;
            self.persist(&profile, &stored).await
        })
        .await
        .unwrap_or(false);
        let state = {
            let mut session = self.shared.session.lock().await;
            *session = Session {
                phase: Phase::SignedIn,
                profile: Some(profile.clone()),
                access_expires_ms: tokens.access_token.expires_at,
                access: Some(tokens.access_token.token),
                refresh: Some(tokens.refresh_token),
                window_sec: tokens.refresh_retry_window_sec,
                resume_first_send_ms: None,
                remembered,
                reason: None,
                expired_email: None,
                offline_attempts: 0,
                next_retry_ms: 0,
                generation: self.next_generation(),
            };
            session.public()
        };
        log::info!(
            "signed in {} (kept on this computer: {remembered})",
            short(&profile.sub)
        );
        self.emit(&state);
        Ok(())
    }

    /// Write the session blob. `false` when the store refuses (then it is not asked again during
    /// this run, so a denied Keychain prompt does not come back) or already refused.
    async fn store_save(&self, account: &str, stored: &StoredSession) -> bool {
        if self.shared.store_refused.load(Ordering::SeqCst) {
            return false;
        }
        let store = self.shared.store.clone();
        let account = account.to_string();
        let blob = stored.to_blob();
        match blocking(move || store.save(&account, &blob)).await {
            Ok(()) => true,
            Err(e) => {
                log::warn!("the secret store refused the session, keeping it in memory: {e}");
                self.shared.store_refused.store(true, Ordering::SeqCst);
                false
            }
        }
    }

    /// Keep the session and the display profile on this computer. Any failure leaves nothing
    /// behind and means "not kept" (`remembered: false`): the session still works in memory.
    async fn persist(&self, profile: &Profile, stored: &StoredSession) -> bool {
        if !self.store_save(&profile.sub, stored).await {
            return false;
        }
        if let Err(e) = self.shared.profile_file.write(profile) {
            log::warn!("could not write the profile, not keeping the session: {e}");
            self.forget_stored().await;
            return false;
        }
        true
    }

    /// Remove whatever is kept on this computer.
    async fn forget_stored(&self) {
        let mut accounts: Vec<String> = Vec::new();
        if let Some(profile) = self.shared.profile_file.read() {
            accounts.push(profile.sub);
        }
        if let Some(profile) = self.shared.session.lock().await.profile.as_ref() {
            accounts.push(profile.sub.clone());
        }
        accounts.sort();
        accounts.dedup();
        if !self.shared.store_refused.load(Ordering::SeqCst) {
            for account in accounts {
                let store = self.shared.store.clone();
                let name = account.clone();
                if let Err(e) = blocking(move || store.delete(&name)).await {
                    log::warn!(
                        "could not remove the stored sign-in of {}: {e}",
                        short(&account)
                    );
                }
            }
        }
        self.shared.profile_file.remove();
    }

    /// At start-up: bring back the kept session, if there is one.
    pub async fn restore(&self) {
        let Some(profile) = self.shared.profile_file.read() else {
            return;
        };
        let store = self.shared.store.clone();
        let account = profile.sub.clone();
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let asked = std::time::Instant::now();
        let loaded = blocking(move || store.load(&account)).await;
        timed("restore: keychain", asked, "done");
        if self.overtaken(epoch).await {
            return;
        }
        let raw = match loaded {
            Ok(Some(raw)) => zeroize::Zeroizing::new(raw),
            Ok(None) => {
                self.shared.profile_file.remove();
                return;
            }
            Err(e) => {
                // Locked or denied: carry on as a guest, the person can sign in again. The profile
                // goes too, so a refusal is not kept and the person is not asked at every start.
                log::warn!("the secret store would not give the kept session: {e}");
                self.shared.store_refused.store(true, Ordering::SeqCst);
                self.shared.profile_file.remove();
                return;
            }
        };
        let stored = StoredSession::from_blob(&raw);
        let mut resume = None;
        if let Some(first) = stored.first_send_ms {
            // A refresh was in flight when the app stopped. It may resume only while the
            // service still tolerates the same token: before the deadline, and not from the future
            // (a clock set back).
            let deadline =
                first + (i64::from(stored.window_sec) - refresh::MARGIN_SEC as i64) * 1000;
            let now = now_ms();
            if first > now || now >= deadline {
                log::warn!(
                    "a refresh of {} may have been lost and cannot be sent again: session dropped",
                    short(&profile.sub)
                );
                let state = {
                    let mut session = self.shared.session.lock().await;
                    let previous = Session {
                        profile: Some(profile),
                        ..Session::guest(0)
                    };
                    *session = Session::expired(
                        self.next_generation(),
                        &previous,
                        Some("refresh_uncertain"),
                    );
                    session.public()
                };
                self.forget_stored().await;
                self.emit(&state);
                return;
            }
            resume = Some(first);
        }
        {
            let mut session = self.shared.session.lock().await;
            *session = Session {
                phase: Phase::Guest,
                profile: Some(profile),
                access_expires_ms: 0,
                access: None,
                refresh: Some(Secret::new(stored.refresh.clone())),
                window_sec: stored.window_sec,
                resume_first_send_ms: resume,
                remembered: true,
                reason: None,
                expired_email: None,
                offline_attempts: 0,
                next_retry_ms: 0,
                generation: self.next_generation(),
            };
        }
        self.refresh(true).await;
    }

    /// Exchange the refresh token for a new pair (see `refresh_with`).
    pub async fn refresh(&self, force: bool) {
        self.refresh_with(force, self.shared.timing.lead).await;
    }

    /// One call at a time: callers that arrive while one is running wait for it and then see a
    /// fresh token, so they do not send another. When the answer may have been lost the SAME token
    /// is sent again on the schedule of `refresh::run`; when no send can start any more the session
    /// is dropped here and never shows the spent token again.
    async fn refresh_with(&self, force: bool, lead: Duration) {
        let Some(api) = self.shared.api.as_ref() else {
            return;
        };
        let _gate = self.shared.refresh_gate.lock().await;
        let lead_ms = lead.as_millis() as i64;
        let (token, generation, window_sec, resume_first, sub, remembered) = {
            let session = self.shared.session.lock().await;
            let Some(token) = session.refresh.clone() else {
                return;
            };
            if !force
                && session.phase == Phase::SignedIn
                && session.access_expires_ms - now_ms() > lead_ms
            {
                return;
            }
            (
                token,
                session.generation,
                session.window_sec,
                session.resume_first_send_ms,
                session.profile.as_ref().map(|p| p.sub.clone()),
                session.remembered,
            )
        };
        let unit = self.shared.timing.unit;
        let resume = resume_first.map(|first| {
            // The schedule counts in `unit`s: express the real time already spent the same way.
            let elapsed_ms = (now_ms() - first).max(0) as u64;
            unit.mul_f64(elapsed_ms as f64 / 1000.0)
        });
        let superseded = || self.shared.generation.load(Ordering::SeqCst) != generation;
        // Before the token is marked as sent: is the service there at all? A front door answering
        // for a service that is down, or a quit while still connecting, must not leave a mark that
        // costs the session. A refresh already marked is a re-send and follows the schedule.
        let asked = std::time::Instant::now();
        let answers = resume_first.is_some() || api.reachable().await;
        timed(
            "refresh: service asked",
            asked,
            if answers { "yes" } else { "no" },
        );
        let outcome = if !answers {
            refresh::Outcome::NotRotated(ApiFailure::Network)
        } else {
            let mark = resume_first.unwrap_or_else(now_ms);
            // The mark is written BEFORE the first request leaves, so a restart in the middle can
            // tell whether a re-send is still allowed.
            if superseded() {
                return;
            }
            if let (true, Some(sub), None) = (remembered, sub.as_ref(), resume_first) {
                let marked = StoredSession {
                    refresh: token.expose().to_string(),
                    window_sec,
                    first_send_ms: Some(mark),
                };
                self.store_save(sub, &marked).await;
                // Signed out between the check above and the write: take back what was just written.
                if superseded() && self.shared.session.lock().await.profile.is_none() {
                    self.forget_stored().await;
                    return;
                }
            }
            let schedule = refresh::Schedule { unit, window_sec };
            refresh::run(schedule, resume, superseded, || async {
                let sent = std::time::Instant::now();
                let answer = api.refresh(token.expose()).await;
                let word = if answer.is_ok() { "ok" } else { "failed" };
                timed("refresh: sent", sent, word);
                answer
            })
            .await
        };

        let mut session = self.shared.session.lock().await;
        if session.generation != generation {
            // Signed out (or replaced) while the refresh was running. A pair that came back
            // belongs to nobody now: close it at the service instead of leaving it orphaned.
            drop(session);
            if let refresh::Outcome::Rotated(tokens) = outcome {
                let _ = api.logout(tokens.refresh_token.expose()).await;
            }
            return;
        }
        let before = session.public();
        let mut forget = false;
        let mut save: Option<(String, StoredSession)> = None;
        // The stored mark of this refresh is cleared (or the item replaced) on every outcome.
        let clear = |session: &Session| {
            session
                .profile
                .as_ref()
                .filter(|_| session.remembered)
                .map(|p| {
                    (
                        p.sub.clone(),
                        StoredSession {
                            refresh: token.expose().to_string(),
                            window_sec,
                            first_send_ms: None,
                        },
                    )
                })
        };
        match outcome {
            refresh::Outcome::Cancelled => return,
            refresh::Outcome::Rotated(tokens) => {
                session.phase = Phase::SignedIn;
                session.access_expires_ms = tokens.access_token.expires_at;
                session.access = Some(tokens.access_token.token);
                session.window_sec = tokens.refresh_retry_window_sec;
                session.resume_first_send_ms = None;
                session.offline_attempts = 0;
                save = session
                    .profile
                    .as_ref()
                    .filter(|_| session.remembered)
                    .map(|p| {
                        (
                            p.sub.clone(),
                            StoredSession {
                                refresh: tokens.refresh_token.expose().to_string(),
                                window_sec: tokens.refresh_retry_window_sec,
                                first_send_ms: None,
                            },
                        )
                    });
                session.refresh = Some(tokens.refresh_token);
            }
            refresh::Outcome::Gone(f) => {
                let disabled = f.is_account_disabled();
                log::warn!(
                    "session of {} ended: {:?}",
                    session.profile.as_ref().map_or("?", |p| short(&p.sub)),
                    f.code()
                );
                *session = Session::expired(
                    self.next_generation(),
                    &session,
                    disabled.then_some("disabled"),
                );
                forget = true;
            }
            refresh::Outcome::Uncertain(f) => {
                log::warn!(
                    "a refresh of {} may have been lost and cannot be sent again ({f:?}): session dropped",
                    session.profile.as_ref().map_or("?", |p| short(&p.sub))
                );
                *session =
                    Session::expired(self.next_generation(), &session, Some("refresh_uncertain"));
                forget = true;
            }
            refresh::Outcome::NotRotated(f) => {
                // No network, a busy service, a limit: keep the person signed in.
                if session.profile.is_none() {
                    return;
                }
                let delay = self.shared.timing.retry_delay(session.offline_attempts);
                session.phase = Phase::Offline;
                session.resume_first_send_ms = None;
                session.offline_attempts = session.offline_attempts.saturating_add(1);
                session.next_retry_ms = now_ms() + delay.as_millis() as i64;
                save = clear(&session);
                log::info!("refresh failed ({f:?}), offline, next try in {delay:?}");
            }
        }
        let after = session.public();
        drop(session);
        if forget {
            self.forget_stored().await;
        }
        if let Some((account, stored)) = save {
            if !self.store_save(&account, &stored).await {
                let mut session = self.shared.session.lock().await;
                session.remembered = false;
                let state = session.public();
                drop(session);
                self.emit(&state);
            }
        }
        if before != after {
            self.emit(&after);
        }
    }

    /// The access token for one call to the service (the hand-off), with at least `min_left` of
    /// life; refreshes first when it has less. `None` when there is no usable session. Never
    /// cached by callers, never stored, never shown.
    pub async fn access_token(&self, min_left: Duration) -> Option<Secret> {
        let left = |s: &Session| s.access_expires_ms - now_ms() > min_left.as_millis() as i64;
        {
            let session = self.shared.session.lock().await;
            if session.phase == Phase::SignedIn {
                if let (Some(token), true) = (session.access.clone(), left(&session)) {
                    return Some(token);
                }
            } else if session.refresh.is_none() {
                return None;
            }
        }
        // Callers that arrive while a refresh runs share it; none waits longer than `waiter_max`.
        // The refresh runs in its own task: a waiter that gives up must never cut the resend
        // schedule short (the first-send mark would be lost and the spent token could be shown
        // again after the service's window).
        let this = self.clone();
        let refreshing = tokio::spawn(async move { this.refresh_with(false, min_left).await });
        let _ = tokio::time::timeout(self.shared.timing.waiter_max, refreshing).await;
        let session = self.shared.session.lock().await;
        match (session.phase, session.access.clone()) {
            (Phase::SignedIn, Some(token)) if left(&session) => Some(token),
            _ => None,
        }
    }

    /// The e-mail the signed-in adult typed (or the one kept with the session), if known.
    pub async fn email(&self) -> Option<String> {
        let session = self.shared.session.lock().await;
        session.profile.as_ref().and_then(|p| p.email.clone())
    }

    /// Is the screen still to wait for the kept session?
    fn is_restoring(&self) -> bool {
        !self.is_restored() && !self.shared.given_up.load(Ordering::SeqCst)
    }

    /// "Đăng nhập lại" while the secret store does not answer (on macOS a Keychain password box
    /// after an update of an ad-hoc signed app): the sign-in is offered at once. Nothing is
    /// removed: an answer that comes before anyone signed in still restores the session, one that
    /// comes after is dropped.
    pub async fn give_up_restore(&self) {
        if self.is_restored() || self.shared.given_up.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.state().await;
        self.emit(&state);
    }

    /// Someone signed in (or out) while the kept session was still being read.
    async fn overtaken(&self, epoch: u64) -> bool {
        self.shared.given_up.load(Ordering::SeqCst)
            && (self.shared.epoch.load(Ordering::SeqCst) != epoch
                || self.shared.session.lock().await.refresh.is_some())
    }

    /// Whether start-up has finished looking for a kept session.
    pub fn is_restored(&self) -> bool {
        self.shared.restored.load(Ordering::SeqCst)
    }

    /// The kind of account signed in right now.
    pub async fn kind(&self) -> Option<Kind> {
        let session = self.shared.session.lock().await;
        (session.phase == Phase::SignedIn)
            .then(|| session.profile.as_ref().map(|p| p.kind))
            .flatten()
    }

    /// The service says the session is over (the hand-off answered `SESSION_EXPIRED`).
    pub async fn expire(&self) {
        let state = {
            let mut session = self.shared.session.lock().await;
            *session = Session::expired(self.next_generation(), &session, None);
            session.public()
        };
        self.forget_stored().await;
        self.emit(&state);
    }

    /// Look at the clock once: refresh when the token is about to run out or a retry is due.
    pub async fn tick(&self) {
        let due = {
            let session = self.shared.session.lock().await;
            let lead = self.shared.timing.lead.as_millis() as i64;
            match session.phase {
                Phase::SignedIn => session.access_expires_ms - now_ms() <= lead,
                Phase::Offline => now_ms() >= session.next_retry_ms,
                _ => false,
            }
        };
        if due {
            self.refresh(false).await;
        }
    }

    /// Look for the kept session and say that it was done, found or not: the screen waits for
    /// this before it offers to sign in.
    pub async fn restore_and_announce(&self) {
        let started = std::time::Instant::now();
        self.restore().await;
        timed("restore: finished", started, "done");
        self.shared.restored.store(true, Ordering::SeqCst);
        self.shared.events.restored();
        let state = self.state().await;
        self.emit(&state);
    }

    /// Restore, then keep the session fresh for as long as the app runs.
    pub async fn run(self) {
        // Beside the loop: a sign-in made while the secret store is silent is refreshed too.
        let restoring = self.clone();
        tokio::spawn(async move { restoring.restore_and_announce().await });
        loop {
            tokio::time::sleep(self.shared.timing.tick).await;
            self.tick().await;
        }
    }
}

/// How long a step of getting the session back took, in the opt-in trace (see
/// `device_service::trace`): a word and milliseconds, nothing of the account. A slow "checking the
/// sign-in" can be the Keychain, the service or a lost answer being sent again.
fn timed(step: &'static str, since: std::time::Instant, result: &'static str) {
    let ms = since.elapsed().as_millis().to_string();
    crate::device_service::trace::note(step, &[("ms", &ms), ("result", result)]);
}

#[cfg(test)]
mod tests;
