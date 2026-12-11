//! Sign-in for the home screen, entirely in Rust.
//!
//! Tokens never leave this module: the webview gets `PublicState` (who, never a token) and the
//! outcome of each call. The access token and, when "Ghi nhớ tôi" is off, the refresh token live
//! in memory only; when it is on the refresh token is also kept in the OS secret store (see
//! `store`). The session is refreshed shortly before the access token expires; running out of
//! network is "Ngoại tuyến", not a sign-out; a session the service no longer knows is "expired".

pub mod client;
pub mod commands;
pub mod store;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::Mutex;

use client::{
    ApiClient, ApiError, ApiFailure, Kind, ResendInfo, ResetOutcome, Secret, StudentLogin, Tokens,
    VerifyOutcome,
};
use store::{Profile, ProfileFile, SecretStore};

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicState {
    pub state: Phase,
    pub sub: Option<String>,
    pub kind: Option<Kind>,
    pub display_name: Option<String>,
    /// Whether this sign-in is kept on this computer ("Ghi nhớ tôi").
    pub remembered: bool,
    /// Why the session ended when it was not the person's doing: `disabled`.
    pub reason: Option<String>,
}

/// Receives every change of `PublicState`.
pub trait Events: Send + Sync {
    fn changed(&self, state: &PublicState);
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
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            lead: Duration::from_secs(60),
            retry_base: Duration::from_secs(30),
            retry_max: Duration::from_secs(600),
            tick: Duration::from_secs(15),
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
    remembered: bool,
    reason: Option<&'static str>,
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
            remembered: false,
            reason: None,
            offline_attempts: 0,
            next_retry_ms: 0,
            generation,
        }
    }

    fn public(&self) -> PublicState {
        PublicState {
            state: self.phase,
            sub: self.profile.as_ref().map(|p| p.sub.clone()),
            kind: self.profile.as_ref().map(|p| p.kind),
            display_name: self.profile.as_ref().and_then(|p| p.display_name.clone()),
            remembered: self.remembered,
            reason: self.reason.map(str::to_string),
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
    /// Whether the session is also kept in the secret store. The shell runs with `false` until
    /// the Keychain flow of T-379 is finished: closing the app then signs the person out.
    keep: bool,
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
    /// `api` is `None` when the build has no account server address: the app then runs as a guest.
    #[cfg(test)]
    pub fn new(
        api: Option<ApiClient>,
        store: Arc<dyn SecretStore>,
        data_dir: &Path,
        events: Arc<dyn Events>,
        timing: Timing,
    ) -> Self {
        Self::with_keep(api, store, data_dir, events, timing, true)
    }

    pub fn with_keep(
        api: Option<ApiClient>,
        store: Arc<dyn SecretStore>,
        data_dir: &Path,
        events: Arc<dyn Events>,
        timing: Timing,
        keep: bool,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                keep,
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
        self.shared.session.lock().await.public()
    }

    pub fn client(&self) -> Option<&ApiClient> {
        self.shared.api.as_ref()
    }

    fn api(&self) -> Outcome<&ApiClient> {
        self.shared
            .api
            .as_ref()
            .ok_or_else(|| IdentityError::code("not_configured"))
    }

    fn emit(&self, state: &PublicState) {
        self.shared.events.changed(state);
    }

    // ---- sign-in calls -------------------------------------------------------------------

    /// One box for everyone: text with `@` is an adult's email, anything else a student's login.
    pub async fn login(&self, login: &str, password: &str) -> Outcome<LoginOutcome> {
        let api = self.api()?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let login = login.trim();
        if login.contains('@') {
            match api.adult_login(login, password).await {
                Ok(tokens) => {
                    self.establish(tokens, epoch).await?;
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
                    self.establish(tokens, epoch).await?;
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
        let api = self.api()?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let pending = self.shared.pending_change.lock().await.take();
        let Some(pending) = pending.filter(|p| p.expires_at_ms > now_ms()) else {
            return Err(IdentityError::code("change_expired"));
        };
        match api
            .complete_password_change(pending.token.expose(), new_password)
            .await
        {
            Ok(tokens) => self.establish(tokens, epoch).await,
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
        let api = self.api()?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let code = normalize_code(code).ok_or_else(|| IdentityError::code("code_invalid"))?;
        match api
            .verify_email(email.trim(), &code)
            .await
            .map_err(IdentityError::from_api)?
        {
            VerifyOutcome::SignedIn(tokens) => {
                self.establish(tokens, epoch).await?;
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
        let api = self.api()?;
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        let code = normalize_code(code).ok_or_else(|| IdentityError::code("code_invalid"))?;
        let (outcome, tokens) = api
            .reset(email.trim(), &code, new_password)
            .await
            .map_err(IdentityError::from_api)?;
        if let Some(tokens) = tokens {
            self.establish(tokens, epoch).await?;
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
            if let Some(api) = this.shared.api.as_ref() {
                if let Err(e) = api.logout(token.expose()).await {
                    log::warn!("sign-out was not confirmed by the account service: {e:?}");
                }
            }
        }))
    }

    fn next_generation(&self) -> u64 {
        self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    // ---- session ---------------------------------------------------------------------------

    /// Install a new session from the service's answer.
    async fn establish(&self, tokens: Tokens, epoch: u64) -> Outcome<()> {
        if self.shared.epoch.load(Ordering::SeqCst) != epoch {
            // The person cancelled while this was in flight: do not sign in, and do not leave
            // a live session at the service behind.
            if let Some(api) = self.shared.api.as_ref() {
                let _ = api.logout(tokens.refresh_token.expose()).await;
            }
            return Err(IdentityError::code("cancelled"));
        }
        let profile = Profile {
            sub: tokens.account.sub.clone(),
            kind: tokens.account.kind,
            display_name: tokens.account.display_name.clone(),
        };
        // A new sign-in replaces whoever was remembered on this computer.
        self.forget_stored().await;
        let remembered =
            self.shared.keep && self.persist(&profile, tokens.refresh_token.expose()).await;
        let state = {
            let mut session = self.shared.session.lock().await;
            *session = Session {
                phase: Phase::SignedIn,
                profile: Some(profile.clone()),
                access_expires_ms: tokens.access_token.expires_at,
                access: Some(tokens.access_token.token),
                refresh: Some(tokens.refresh_token),
                remembered,
                reason: None,
                offline_attempts: 0,
                next_retry_ms: 0,
                generation: self.next_generation(),
            };
            session.public()
        };
        log::info!(
            "signed in {} (remembered: {remembered})",
            short(&profile.sub)
        );
        self.emit(&state);
        Ok(())
    }

    /// Keep the refresh token and the display profile on this computer. Any failure leaves
    /// nothing behind and means "not remembered".
    async fn persist(&self, profile: &Profile, refresh_token: &str) -> bool {
        let store = self.shared.store.clone();
        let account = profile.sub.clone();
        let secret = zeroize::Zeroizing::new(refresh_token.to_string());
        let saved = blocking(move || store.save(&account, &secret)).await;
        if let Err(e) = saved {
            log::warn!("the secret store refused the sign-in, not remembering: {e}");
            return false;
        }
        if let Err(e) = self.shared.profile_file.write(profile) {
            log::warn!("could not write the profile, not remembering: {e}");
            self.forget_stored().await;
            return false;
        }
        true
    }

    /// Remove whatever is remembered on this computer.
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
        self.shared.profile_file.remove();
    }

    /// At start-up: bring back a remembered sign-in, if there is one.
    pub async fn restore(&self) {
        let Some(profile) = self.shared.profile_file.read() else {
            return;
        };
        let store = self.shared.store.clone();
        let account = profile.sub.clone();
        let loaded = blocking(move || store.load(&account)).await;
        let token = match loaded {
            Ok(Some(token)) => token,
            Ok(None) => {
                self.shared.profile_file.remove();
                return;
            }
            Err(e) => {
                // Locked or denied: carry on as a guest, the person can sign in again. The profile
                // goes too, so a refusal is not remembered and the person is not asked at every start.
                log::warn!("the secret store would not give the remembered sign-in: {e}");
                self.shared.profile_file.remove();
                return;
            }
        };
        {
            let mut session = self.shared.session.lock().await;
            *session = Session {
                phase: Phase::Guest,
                profile: Some(profile),
                access_expires_ms: 0,
                access: None,
                refresh: Some(Secret::new(token)),
                remembered: true,
                reason: None,
                offline_attempts: 0,
                next_retry_ms: 0,
                generation: self.next_generation(),
            };
        }
        self.refresh(true).await;
    }

    /// Exchange the refresh token for a new pair. One call at a time: callers that arrive while
    /// one is running wait for it and then see a fresh token, so they do not send another.
    pub async fn refresh(&self, force: bool) {
        let Some(api) = self.shared.api.as_ref() else {
            return;
        };
        let _gate = self.shared.refresh_gate.lock().await;
        let lead = self.shared.timing.lead.as_millis() as i64;
        let (token, generation) = {
            let session = self.shared.session.lock().await;
            let Some(token) = session.refresh.clone() else {
                return;
            };
            if !force
                && session.phase == Phase::SignedIn
                && session.access_expires_ms - now_ms() > lead
            {
                return;
            }
            (token, session.generation)
        };
        let result = api.refresh(token.expose()).await;
        let mut session = self.shared.session.lock().await;
        if session.generation != generation {
            return;
        }
        let before = session.public();
        let mut forget = false;
        let mut save: Option<(String, String)> = None;
        match result {
            Ok(tokens) => {
                if let (true, Some(profile)) = (session.remembered, session.profile.as_ref()) {
                    save = Some((
                        profile.sub.clone(),
                        tokens.refresh_token.expose().to_string(),
                    ));
                }
                session.phase = Phase::SignedIn;
                session.access_expires_ms = tokens.access_token.expires_at;
                session.access = Some(tokens.access_token.token);
                session.refresh = Some(tokens.refresh_token);
                session.offline_attempts = 0;
            }
            Err(f) if f.is_account_disabled() || f.is_session_gone() => {
                let reason = f.is_account_disabled().then_some("disabled");
                log::warn!(
                    "session of {} ended: {:?}",
                    session.profile.as_ref().map_or("?", |p| short(&p.sub)),
                    f.code()
                );
                *session = Session::guest(self.next_generation());
                session.phase = Phase::Expired;
                session.reason = reason;
                forget = true;
            }
            Err(f) => {
                // No network, a busy service, a limit: keep the person signed in.
                if session.profile.is_none() {
                    return;
                }
                let delay = self.shared.timing.retry_delay(session.offline_attempts);
                session.phase = Phase::Offline;
                session.offline_attempts = session.offline_attempts.saturating_add(1);
                session.next_retry_ms = now_ms() + delay.as_millis() as i64;
                log::info!("refresh failed ({f:?}), offline, next try in {delay:?}");
            }
        }
        let after = session.public();
        drop(session);
        if forget {
            self.forget_stored().await;
        }
        if let Some((account, secret)) = save {
            let store = self.shared.store.clone();
            if let Err(e) = blocking(move || store.save(&account, &secret)).await {
                log::warn!("could not keep the rotated sign-in in the secret store: {e}");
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
        self.refresh(true).await;
        let session = self.shared.session.lock().await;
        match (session.phase, session.access.clone()) {
            (Phase::SignedIn, Some(token)) if left(&session) => Some(token),
            _ => None,
        }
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
            *session = Session::guest(self.next_generation());
            session.phase = Phase::Expired;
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

    /// Restore, then keep the session fresh for as long as the app runs.
    pub async fn run(self) {
        self.restore().await;
        loop {
            tokio::time::sleep(self.shared.timing.tick).await;
            self.tick().await;
        }
    }
}

#[cfg(test)]
mod tests;
