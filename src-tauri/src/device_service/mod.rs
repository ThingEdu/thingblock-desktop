//! The ThingEdges device service as a child process (T-380).
//!
//! The service is a separate program (own runtime, closed Rogo SDK) that the shell starts with
//! `--control stdio`, talks to in JSON lines and stops by closing its stdin. It is a separate
//! process that only exchanges data with the shell, never linked into it. Rules kept here:
//! - the profile in `ready` must be the one this build expects (`test` build: `test`, `release`
//!   build: `release`); anything else stops the service and the Devices tile stays hidden;
//! - Rogo keys travel only in a private file in the child's working directory (`KEYS_PROPERTIES`),
//!   never in its environment or on its command line, never logged;
//! - a password is written to the service only at the moment the person types it and is wiped
//!   after the write; it is never stored;
//! - nothing outlives the app: stdin is closed, the exit awaited for `stop_wait` (10 s), then
//!   SIGTERM, 3 s, then SIGKILL; if the shell dies the service sees EOF on its stdin and stops by itself;
//! - no raw stdin or stdout line is ever logged.

pub mod admin;
pub mod bridge;
pub mod commands;
pub mod editor;
pub mod manifest;
pub mod pacer;
pub mod pairing;
pub mod protocol;
pub mod trace;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, watch, Mutex as AsyncMutex};
use zeroize::Zeroizing;

use protocol::{Event, Ready};

use bridge::{Device, Location, Place};

/// Where the service's executable sits inside its package.
pub const EXECUTABLE: &str = "bin/thingedges-device-service";

#[derive(Debug, Clone)]
pub struct Timing {
    /// How long to wait for `ready` (the service's own limit is 45 s; contract section 9: 60 s).
    pub ready_wait: Duration,
    /// How long to wait for the service to exit after its stdin was closed. The service waits up
    /// to 6 s for a running `sign_out`, so less than 8 s would cut it short.
    pub stop_wait: Duration,
    /// How long to wait after SIGTERM, before SIGKILL.
    pub term_wait: Duration,
    /// How long to wait after SIGKILL.
    pub kill_wait: Duration,
    /// After the service says another one runs on its data dir (exit 11): wait this long, then
    /// start once more. That only happens while an orphan is shutting itself down.
    pub retry_wait: Duration,
    /// How long one read of the local port may take.
    pub read_wait: Duration,
    /// How long a switch command may take: the service waits up to about 25 s for the device.
    pub control_wait: Duration,
    /// How long one read of the devices serves whoever asks (the Devices screen, the
    /// programming window): the service is read at most once in this time.
    pub read_share: Duration,
    /// How long the list waits for the locations.
    pub location_wait: Duration,
    /// How long opening another location may take.
    pub switch_wait: Duration,
    /// How long a rename, a move or a delete may take.
    pub edit_wait: Duration,
    /// How long a step of adding a device may take to be answered.
    pub pair_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            ready_wait: Duration::from_secs(60),
            stop_wait: Duration::from_secs(10),
            term_wait: Duration::from_secs(3),
            kill_wait: Duration::from_secs(3),
            retry_wait: Duration::from_secs(10),
            read_wait: Duration::from_secs(15),
            control_wait: Duration::from_secs(30),
            read_share: Duration::from_secs(1),
            location_wait: Duration::from_secs(2),
            switch_wait: Duration::from_secs(30),
            edit_wait: admin::EDIT_WAIT,
            pair_wait: pairing::STEP_WAIT,
        }
    }
}

/// The Rogo partner key set, in memory only.
#[derive(Clone)]
pub struct Keys {
    pub app_id: Zeroizing<String>,
    pub app_secret: Zeroizing<String>,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(<redacted>)")
    }
}

impl Keys {
    /// Java properties text: a backslash is written twice. Production Rogo, as before.
    pub fn properties(&self) -> Zeroizing<String> {
        let escaped = |value: &str| Zeroizing::new(value.replace('\\', "\\\\"));
        Zeroizing::new(format!(
            "THINGEDGES_APP_ID={}\nTHINGEDGES_APP_SECRET={}\nTHINGEDGES_PRODUCTION=true\n",
            escaped(&self.app_id).as_str(),
            escaped(&self.app_secret).as_str(),
        ))
    }

    /// The key set from KEY=VALUE text (`#` comments; the names `THINGEDGES_APP_ID` / `APP_ID` /
    /// `APP_KEY` and `THINGEDGES_APP_SECRET` / `APP_SECRET`). Both halves are needed.
    pub fn parse(text: &str) -> Option<Self> {
        let mut values: HashMap<String, String> = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                values
                    .entry(k.trim().to_string())
                    .or_insert_with(|| v.to_string());
            }
        }
        let pick = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| values.get(*n).filter(|v| !v.is_empty()).cloned())
        };
        let id = pick(&["THINGEDGES_APP_ID", "APP_ID", "APP_KEY"])?;
        let secret = pick(&["THINGEDGES_APP_SECRET", "APP_SECRET"])?;
        Some(Self {
            app_id: Zeroizing::new(id),
            app_secret: Zeroizing::new(secret),
        })
    }

    /// Where the key set comes from, strongest first:
    /// 1. the shell's own environment (both names);
    /// 2. the user's file in the app data dir, when it is a private plain file with both keys
    ///    (it WINS over the bundled one);
    /// 3. the defaults file inside the app (`default.env`, written at build time from a file outside
    ///    the repository; it is covered by the package manifest).
    ///
    /// A user file that is not private, not a plain file, or has no usable keys is refused and
    /// the bundled defaults are used instead (`user_file_refused` tells the caller, who traces it).
    pub fn resolve(
        env: &dyn Fn(&str) -> Option<String>,
        user_file: Option<&Path>,
        bundled: Option<&Path>,
    ) -> Resolved {
        if let (Some(id), Some(secret)) = (
            env("THINGEDGES_APP_ID").filter(|v| !v.is_empty()),
            env("THINGEDGES_APP_SECRET").filter(|v| !v.is_empty()),
        ) {
            return Resolved {
                keys: Some(Self {
                    app_id: Zeroizing::new(id),
                    app_secret: Zeroizing::new(secret),
                }),
                source: KeySource::Env,
                user_file_refused: false,
            };
        }
        let mut user_file_refused = false;
        if let Some(path) = user_file.filter(|p| std::fs::symlink_metadata(p).is_ok()) {
            let keys = keys_file_is_private(path)
                .then(|| std::fs::read_to_string(path).ok())
                .flatten()
                .and_then(|text| Self::parse(&text));
            match keys {
                Some(keys) => {
                    return Resolved {
                        keys: Some(keys),
                        source: KeySource::UserFile,
                        user_file_refused: false,
                    }
                }
                None => user_file_refused = true,
            }
        }
        let keys = bundled
            .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| Self::parse(&text));
        let source = if keys.is_some() {
            KeySource::Bundled
        } else {
            KeySource::None
        };
        Resolved {
            keys,
            source,
            user_file_refused,
        }
    }

    /// The user's file or the environment only (no bundled defaults).
    #[cfg(test)]
    pub fn load(env: &dyn Fn(&str) -> Option<String>, file: Option<&Path>) -> Option<Self> {
        Self::resolve(env, file, None).keys
    }
}

/// Which source the key set came from (a word for the trace; never the keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Env,
    UserFile,
    Bundled,
    None,
}

impl KeySource {
    pub fn word(self) -> &'static str {
        match self {
            KeySource::Env => "environment",
            KeySource::UserFile => "user_file",
            KeySource::Bundled => "bundled",
            KeySource::None => "none",
        }
    }
}

pub struct Resolved {
    pub keys: Option<Keys>,
    pub source: KeySource,
    /// A user file was there and was not usable (not private, not a plain file, no keys).
    pub user_file_refused: bool,
}

/// A file in the app data dir that switches the service to `delivered_if_online` (a command the box
/// took for an online device counts, marked as not confirmed). Read at each start of the service, so a
/// tester changes it with a restart of the app and no new build.
pub const CONFIRM_FLAG: &str = "device-service-delivered-if-online.flag";

/// The policy for the service's environment; `readback` unless the flag file is there.
fn confirm_policy(data_dir: &Path) -> &'static str {
    let flagged = data_dir
        .parent()
        .is_some_and(|app_data| app_data.join(CONFIRM_FLAG).is_file());
    if flagged {
        "delivered_if_online"
    } else {
        "readback"
    }
}

/// The file the service reads the keys from, once, before `ready`. It lies in the service's own
/// working directory (its private data dir) only that long: an environment variable would show in
/// every process listing.
pub const KEYS_PROPERTIES: &str = "local.properties";

/// Take the keys file away: after `ready`, after a start that failed, and at launch for what a
/// killed run left.
pub fn remove_keys_file(data_dir: &Path) {
    match std::fs::remove_file(data_dir.join(KEYS_PROPERTIES)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("could not remove the keys file of the device service: {e}"),
    }
}

/// A new file that only this user can read.
fn write_keys_file(data_dir: &Path, text: &str) -> std::io::Result<()> {
    remove_keys_file(data_dir);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(data_dir.join(KEYS_PROPERTIES))?;
    std::io::Write::write_all(&mut file, text.as_bytes())
}

/// The defaults file written into the package at build time.
pub const BUNDLED_KEYS: &str = "default.env";

#[derive(Debug, Clone)]
pub struct Config {
    /// File holding the `sub` the service is signed in as (0600); see `DeviceService::account_marker`.
    pub account_marker: Option<PathBuf>,
    /// The package folder (the one holding `MANIFEST.sha256`).
    pub package_dir: PathBuf,
    pub executable: PathBuf,
    pub data_dir: PathBuf,
    /// The profile this build must be paired with: `test` or `release`.
    pub expected_profile: &'static str,
    /// Only for the test pair: the ThingEdu API the TEST artifact is pointed at.
    pub thingedu_url: Option<String>,
    pub keys: Option<Keys>,
    /// Fake devices and account, no network (debug builds only).
    pub demo: bool,
}

impl Config {
    /// The command line: no secret ever goes here.
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            "--control".into(),
            "stdio".into(),
            "--data-dir".into(),
            self.data_dir.display().to_string(),
        ];
        if self.demo {
            args.push("--demo".into());
        }
        if let Some(url) = &self.thingedu_url {
            args.push("--thingedu-url".into());
            args.push(url.clone());
        }
        args
    }

    /// The keys as the service reads them from `local.properties` in its working directory.
    pub fn properties(&self) -> Option<Zeroizing<String>> {
        match (self.demo, &self.keys) {
            (false, Some(keys)) => Some(keys.properties()),
            _ => None,
        }
    }
}

/// What the home screen may know. Never a token, a code, a password or a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicState {
    /// `absent` (no package or no keys), `starting`, `ready`, `mismatch`, `failed`, `stopped`.
    pub state: &'static str,
    /// Why it is not ready: `no_package`, `no_keys`, `unsupported`, a service error code, ...
    pub reason: Option<String>,
    pub signed_in: bool,
    /// `none`, `opening`, `active` or `error`.
    pub thingedu_state: String,
    pub profile: Option<String>,
    /// The service's own back-off after too many ThingEdu sign-ins (`RATE_LIMITED`).
    pub retry_after_sec: Option<u64>,
    /// The shell is signing the service in right now: not the moment to ask for a password or
    /// to read the list.
    pub signing_in: bool,
}

impl PublicState {
    pub fn absent(reason: &str) -> Self {
        Self {
            state: "absent",
            reason: Some(reason.into()),
            signed_in: false,
            thingedu_state: "none".into(),
            profile: None,
            retry_after_sec: None,
            signing_in: false,
        }
    }

    /// The Devices tile exists only for a service that is up with the profile this build expects.
    pub fn tile_visible(&self) -> bool {
        self.state == "ready"
    }
}

pub trait Notify: Send + Sync {
    fn changed(&self, state: &PublicState);

    /// A step of the addition that is under way.
    fn pair(&self, _event: &pairing::PairEvent) {}
}

#[derive(Debug, PartialEq, Eq)]
pub enum CallError {
    /// No running service.
    NotRunning,
    Timeout,
    /// The service ended while the call was waiting.
    Closed,
}

/// The shell's own token for the service's local HTTP port (`local_token`). Memory only.
#[derive(Default)]
struct Bridge {
    token: Option<Zeroizing<String>>,
    /// The service's handle of the entry (for `revoke`).
    paired_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    NotReady,
    /// Signed in, but the account has no location (home) open: nothing to list.
    NoLocation,
    /// Nobody is signed in to the service (`not_signed_in`, `no_location`, HTTP 503).
    NotSignedIn,
    /// The service answered something that is not what the contract says.
    Http,
}

/// Why a switch command did not go through.
#[derive(Debug, PartialEq, Eq)]
pub enum ControlError {
    /// No token could be had, for the same reasons as the list.
    Bridge(BridgeError),
    /// 422: the device refused, or cannot do this.
    Refused,
    /// 429: too many commands for this device.
    Busy,
    /// 504: the device did not answer.
    NoAnswer,
    /// 404: no such device.
    NotFound,
    /// 409: a newer command for the same channel took its place. Nothing went wrong.
    Replaced,
    /// 200 with `confirmed:false`: the box took it, the device has not said it did it.
    Unconfirmed,
    /// Anything else, the local port not answering included.
    Unavailable,
    /// The person who pressed may no longer use these devices; carries the screen's code.
    NotAllowed(&'static str),
}

impl ControlError {
    /// The stable code the screen gets.
    pub fn code(&self) -> &'static str {
        match self {
            ControlError::Bridge(e) => e.code(),
            ControlError::Refused => "refused",
            ControlError::Busy => "busy",
            ControlError::NoAnswer => "no_answer",
            ControlError::NotFound => "not_found",
            ControlError::Replaced => "replaced",
            ControlError::Unconfirmed => "unconfirmed",
            ControlError::Unavailable => "unavailable",
            ControlError::NotAllowed(code) => code,
        }
    }
}

impl BridgeError {
    /// The stable code the screen gets.
    pub fn code(&self) -> &'static str {
        match self {
            BridgeError::NotReady => "not_ready",
            BridgeError::NoLocation => "no_location",
            BridgeError::NotSignedIn => "not_signed_in",
            BridgeError::Http => "unavailable",
        }
    }
}

/// One read of the service, as both windows get it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub devices: Vec<Device>,
    pub location: Option<String>,
    pub location_id: Option<String>,
    pub locations: Vec<Location>,
}

struct Shared {
    at: tokio::time::Instant,
    changes: u64,
    result: Result<Reading, BridgeError>,
}

struct Inner {
    /// The addition of a device under way (see `pairing`).
    pairing: Mutex<pairing::Track>,
    /// The last read, shared (see `read`).
    shared_read: AsyncMutex<Option<Shared>>,
    /// Bumped by everything that makes a read somebody else's: a sign-in, a sign-out, a restart.
    changes: AtomicU64,
    bridge: Mutex<Bridge>,
    http: reqwest::Client,
    state: Mutex<PublicState>,
    port: Mutex<Option<u16>>,
    stdin: AsyncMutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next_req: AtomicU64,
    stopping: AtomicBool,
    exited: watch::Sender<bool>,
    kill: Mutex<Option<mpsc::UnboundedSender<()>>>,
    pid: Mutex<Option<u32>>,
    /// Bumped by every `start`: what an older child's tasks report no longer counts.
    generation: AtomicU64,
    /// One request for a local token at a time.
    token_gate: AsyncMutex<()>,
    /// Sign-ins to the service that are running right now (the shell must not read "signed in but
    /// not marked yet" as somebody else's account in that moment).
    signing_in: AtomicUsize,
    /// Where the account marker lives (see `account_marker`).
    marker_path: Mutex<Option<PathBuf>>,
    /// A sign-out the service still owes (the shell signed out before the service was ready).
    owed_signout: AtomicBool,
    /// The config of the running start, for the one restart after `already_running`.
    config: Mutex<Option<Config>>,
    retried: AtomicBool,
    /// Every child this shell started, and those it told to stop.
    children: Mutex<HashSet<u32>>,
    told_to_stop: Mutex<HashSet<u32>>,
    notify: Arc<dyn Notify>,
    timing: Timing,
}

#[derive(Clone)]
pub struct DeviceService {
    inner: Arc<Inner>,
}

impl DeviceService {
    pub fn new(notify: Arc<dyn Notify>, timing: Timing) -> Self {
        let (exited, _) = watch::channel(true);
        Self {
            inner: Arc::new(Inner {
                pairing: Mutex::default(),
                shared_read: AsyncMutex::new(None),
                changes: AtomicU64::new(0),
                bridge: Mutex::new(Bridge::default()),
                http: reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(timing.read_wait)
                    .build()
                    .expect("a plain client builds"),
                state: Mutex::new(PublicState::absent("not_started")),
                port: Mutex::new(None),
                stdin: AsyncMutex::new(None),
                pending: Mutex::new(HashMap::new()),
                next_req: AtomicU64::new(1),
                stopping: AtomicBool::new(false),
                exited,
                kill: Mutex::new(None),
                pid: Mutex::new(None),
                generation: AtomicU64::new(0),
                token_gate: AsyncMutex::new(()),
                signing_in: AtomicUsize::new(0),
                marker_path: Mutex::new(None),
                owed_signout: AtomicBool::new(false),
                config: Mutex::new(None),
                retried: AtomicBool::new(false),
                children: Mutex::new(HashSet::new()),
                told_to_stop: Mutex::new(HashSet::new()),
                notify,
                timing,
            }),
        }
    }

    fn pair_track(&self) -> std::sync::MutexGuard<'_, pairing::Track> {
        self.inner.pairing.lock().unwrap()
    }

    fn notify_pair(&self, event: &pairing::PairEvent) {
        self.inner.notify.pair(event);
    }

    pub fn state(&self) -> PublicState {
        self.inner.state.lock().unwrap().clone()
    }

    /// Port of the service's local HTTP API, once ready.
    #[allow(dead_code)] // the read-only device list (T-381) calls it
    pub fn port(&self) -> Option<u16> {
        *self.inner.port.lock().unwrap()
    }

    fn set(&self, change: impl FnOnce(&mut PublicState)) {
        let snapshot = {
            let mut state = self.inner.state.lock().unwrap();
            let before = state.clone();
            change(&mut state);
            (*state != before).then(|| state.clone())
        };
        if let Some(snapshot) = snapshot {
            self.inner.notify.changed(&snapshot);
        }
    }

    /// Record that there is nothing to start (no package, no keys, a platform without one).
    pub fn mark_absent(&self, reason: &str) {
        self.set(|s| *s = PublicState::absent(reason));
    }

    /// Start the service. Returns once the process is spawned; readiness comes through `state`.
    pub async fn start(&self, config: Config) -> std::io::Result<()> {
        self.inner.stopping.store(false, Ordering::SeqCst);
        let mut command = Command::new(&config.executable);
        command
            .args(config.args())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Last line of defence: if the shell is dropped without `stop`, the child is killed.
            .kill_on_drop(true);
        // A stale key set in the shell's own environment must not leak into a demo run, and the
        // names below are always set by us.
        for name in [
            "THINGEDGES_APP_ID",
            "THINGEDGES_APP_SECRET",
            "THINGEDGES_PRODUCTION",
        ] {
            command.env_remove(name);
        }
        // Always set, so nothing in the shell's own environment chooses it. As a variable: an
        // older service exits on an argument it does not know.
        let policy = confirm_policy(&config.data_dir);
        trace::note("confirm policy", &[("policy", policy)]);
        command.env("THINGEDGES_CONFIRM_POLICY", policy);
        ensure_private_dir(&config.data_dir)?;
        command.current_dir(&config.data_dir);
        match config.properties() {
            Some(text) => write_keys_file(&config.data_dir, &text)?,
            None => remove_keys_file(&config.data_dir),
        }
        let mut child: Child = command
            .spawn()
            .inspect_err(|_| remove_keys_file(&config.data_dir))?;
        *self.inner.pid.lock().unwrap() = child.id();
        if let Some(pid) = child.id() {
            self.inner.children.lock().unwrap().insert(pid);
        }
        *self.inner.config.lock().unwrap() = Some(config.clone());
        *self.inner.marker_path.lock().unwrap() = config.account_marker.clone();
        let generation = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current =
            move |this: &DeviceService| this.inner.generation.load(Ordering::SeqCst) == generation;
        let child_pid = child.id();
        let stdin = child.stdin.take().expect("stdin was piped");
        let stdout = child.stdout.take().expect("stdout was piped");
        let stderr = child.stderr.take().expect("stderr was piped");
        *self.inner.stdin.lock().await = Some(stdin);
        self.inner.exited.send_replace(false);
        self.set(|s| {
            *s = PublicState {
                state: "starting",
                reason: None,
                signed_in: false,
                thingedu_state: "none".into(),
                profile: None,
                retry_after_sec: None,
                signing_in: self.sign_in_in_flight(),
            }
        });

        // Owner of the child: waits for its exit, or kills it when asked.
        let (kill_tx, mut kill_rx) = mpsc::unbounded_channel::<()>();
        *self.inner.kill.lock().unwrap() = Some(kill_tx);
        let this = self.clone();
        tokio::spawn(async move {
            let status = tokio::select! {
                status = child.wait() => status,
                _ = kill_rx.recv() => {
                    let _ = child.start_kill();
                    child.wait().await
                }
            };
            log::info!("device service exited: {status:?}");
            // A reaped pid can be handed out again: it is nobody's "own child" any more.
            if let Some(pid) = child_pid {
                this.inner.children.lock().unwrap().remove(&pid);
                this.inner.told_to_stop.lock().unwrap().remove(&pid);
            }
            if current(&this) {
                this.inner.exited.send_replace(true);
                this.ended();
            }
        });

        // stderr is for humans: the service never writes secrets there, but it is kept out of the log
        // at info level anyway (request lines carry device ids).
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log::debug!("device service: {line}");
                trace::stderr_line(&line);
            }
        });

        let this = self.clone();
        let expected = config.expected_profile;
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(event) = protocol::parse_line(&line) {
                    if current(&this) {
                        this.on_event(event, expected).await;
                    }
                }
            }
            if current(&this) {
                this.ended();
            }
        });

        // `ready` must come in time.
        let this = self.clone();
        let wait = self.inner.timing.ready_wait;
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            if current(&this) && this.state().state == "starting" && !*this.inner.exited.borrow() {
                log::warn!("device service gave no ready line in {wait:?}");
                this.set(|s| {
                    s.state = "failed";
                    s.reason = Some("ready_timeout".into());
                });
                this.stop().await;
            }
        });
        Ok(())
    }

    async fn on_event(&self, event: Event, expected: &'static str) {
        trace::event(&event);
        match event {
            Event::Ready(Ready {
                port,
                profile,
                signed_in,
                thingedu_state,
                ..
            }) => {
                self.drop_keys_file();
                if profile != expected {
                    // A production shell must treat "test" as fatal, and the reverse: the pairs
                    // never mix (a hand-off code of one API means nothing to the other Notebook).
                    log::error!("device service profile is {profile}, this build expects {expected}: stopping it");
                    self.set(|s| {
                        s.state = "mismatch";
                        s.reason = Some(format!("profile_{profile}"));
                        s.profile = Some(profile.clone());
                    });
                    let this = self.clone();
                    tokio::spawn(async move { this.stop().await });
                    return;
                }
                *self.inner.port.lock().unwrap() = Some(port);
                self.inner.retried.store(false, Ordering::SeqCst);
                if self.inner.owed_signout.swap(false, Ordering::SeqCst) {
                    // The shell signed out while the service was still starting: whoever it
                    // had signed in must not stay signed in.
                    let this = self.clone();
                    tokio::spawn(async move {
                        let _ = this.sign_out("owed").await;
                    });
                }
                self.set(|s| {
                    s.state = "ready";
                    s.reason = None;
                    s.signed_in = signed_in;
                    s.thingedu_state = thingedu_state;
                    s.profile = Some(profile);
                });
            }
            Event::Reply {
                req: Some(req),
                body,
                cmd,
                ..
            } => {
                if cmd == "pair_start" {
                    self.on_pair_started(&body);
                }
                if let Some(sender) = self.inner.pending.lock().unwrap().remove(&req) {
                    let _ = sender.send(body.clone());
                }
                if let Some(signed_in) = body.get("signed_in").and_then(Value::as_bool) {
                    self.set(|s| s.signed_in = signed_in);
                }
                if let Some(state) = body.pointer("/thingedu/state").and_then(Value::as_str) {
                    let state = state.to_string();
                    self.set(|s| s.thingedu_state = state);
                }
            }
            Event::Status(body) => {
                if let Some(state) = body.pointer("/thingedu/state").and_then(Value::as_str) {
                    let state = state.to_string();
                    let retry = body
                        .pointer("/thingedu/retry_after_s")
                        .and_then(Value::as_u64);
                    self.set(|s| {
                        s.thingedu_state = state;
                        s.retry_after_sec = retry;
                    });
                }
                if let Some(signed_in) = body.get("signed_in").and_then(Value::as_bool) {
                    self.set(|s| s.signed_in = signed_in);
                }
            }
            Event::Error { code } if self.state().state == "starting" => {
                self.drop_keys_file();
                let code = code.unwrap_or_else(|| "error".into());
                self.set(|s| {
                    s.state = "failed";
                    s.reason = Some(code.to_lowercase());
                });
            }
            Event::AlreadyRunning { pid } => self.on_already_running(pid),
            Event::Pair(body) => self.on_pair(&body),
            _ => {}
        }
    }

    /// Ask the service for a token for the shell itself (`local_token`, stdio only, no pairing
    /// window). `replace:true` removes every earlier entry of this app, also the dormant one of
    /// another account. The token appears in exactly one reply line and goes into memory only.
    pub async fn issue_token(&self) -> Result<(), BridgeError> {
        let _one_at_a_time = self.inner.token_gate.lock().await;
        self.issue_token_locked().await
    }

    /// A token, asked for only when there is none: callers that arrive together share one request
    /// (a second `replace:true` would kill the token the first one just got).
    async fn ensure_token(&self) -> Result<Zeroizing<String>, BridgeError> {
        let _one_at_a_time = self.inner.token_gate.lock().await;
        if let Some(token) = self.inner.bridge.lock().unwrap().token.clone() {
            return Ok(token);
        }
        self.issue_token_locked().await?;
        self.inner
            .bridge
            .lock()
            .unwrap()
            .token
            .clone()
            .ok_or(BridgeError::Http)
    }

    async fn issue_token_locked(&self) -> Result<(), BridgeError> {
        let reply = self
            .request(
                |req| {
                    Zeroizing::new(protocol::command_line(
                        "local_token",
                        req,
                        json!({"app": bridge::APP_NAME, "replace": true}),
                    ))
                },
                Duration::from_secs(5),
            )
            .await
            .map_err(|e| match e {
                CallError::NotRunning => BridgeError::NotReady,
                _ => BridgeError::Http,
            })?;
        if reply.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(match protocol::error_of(&reply) {
                Some("not_signed_in") => BridgeError::NotSignedIn,
                Some("no_location") => BridgeError::NoLocation,
                _ => BridgeError::Http,
            });
        }
        let token = reply
            .get("token")
            .and_then(Value::as_str)
            .map(|t| Zeroizing::new(t.to_string()))
            .ok_or(BridgeError::Http)?;
        let paired_id = reply
            .get("paired_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut bridge = self.inner.bridge.lock().unwrap();
        bridge.token = Some(token);
        bridge.paired_id = paired_id;
        Ok(())
    }

    /// `(app, id)` of every paired client of the signed-in account.
    async fn list_paired(&self) -> Result<Vec<(String, String)>, CallError> {
        let reply = self
            .request(
                |req| Zeroizing::new(protocol::command_line("list_paired", req, json!({}))),
                Duration::from_secs(5),
            )
            .await?;
        Ok(reply
            .get("paired")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|p| {
                        Some((
                            p.get("app")?.as_str()?.to_string(),
                            p.get("id")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Revoke the entries named `ThingEdu Desktop*` (this app's own pairings, never anyone
    /// else's). With `forget_token` the shell's token goes too.
    async fn revoke_entries(&self, forget_token: bool) {
        if forget_token {
            let mut bridge = self.inner.bridge.lock().unwrap();
            bridge.token = None;
            bridge.paired_id = None;
        }
        let Ok(paired) = self.list_paired().await else {
            return;
        };
        for (app, id) in paired {
            if app.starts_with(bridge::APP_PREFIX) {
                let _ = self
                    .request(
                        |req| {
                            Zeroizing::new(protocol::command_line("revoke", req, json!({"id": id})))
                        },
                        Duration::from_secs(5),
                    )
                    .await;
            }
        }
    }

    /// The service refused this token: drop it, unless somebody else already replaced it.
    fn forget_token(&self, refused: &str) {
        let mut bridge = self.inner.bridge.lock().unwrap();
        if bridge.token.as_ref().is_some_and(|t| t.as_str() == refused) {
            bridge.token = None;
        }
    }

    /// The open location and the others (`GET /v1/info`, with the shell's token), empty when the
    /// service does not say. The list does not depend on it.
    #[cfg(test)]
    pub async fn place(&self) -> Place {
        self.try_place().await.unwrap_or_default()
    }

    /// `None` when the service could not be asked in time, which is not "no location is open".
    async fn try_place(&self) -> Option<Place> {
        tokio::time::timeout(self.inner.timing.location_wait, self.read_place())
            .await
            .ok()
            .flatten()
    }

    async fn read_place(&self) -> Option<Place> {
        let token = self.inner.bridge.lock().unwrap().token.clone()?;
        let port = self.port()?;
        let info: Value = self
            .inner
            .http
            .get(format!("http://127.0.0.1:{port}/v1/info"))
            .bearer_auth(token.as_str())
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .await
            .ok()?;
        Some(bridge::place_of(&info))
    }

    /// The locations over stdio: the way to them while none is open and there is no token.
    pub async fn locations(&self) -> Place {
        let reply = self
            .request(
                |req| Zeroizing::new(protocol::command_line("locations", req, json!({}))),
                Duration::from_secs(5),
            )
            .await;
        reply.map(|r| bridge::place_of(&r)).unwrap_or_default()
    }

    /// Open another location (stdio only; the service remembers it). `may_send` is asked right
    /// before the command leaves.
    pub async fn set_location<F, Fut>(&self, id: &str, may_send: F) -> Result<(), &'static str>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<(), &'static str>>,
    {
        if self.state().state != "ready" {
            return Err("not_ready");
        }
        may_send().await?;
        self.outdate_reads();
        let reply = self
            .request(
                |req| {
                    Zeroizing::new(protocol::command_line(
                        "set_location",
                        req,
                        json!({"id": id}),
                    ))
                },
                self.inner.timing.switch_wait,
            )
            .await;
        // Whatever the answer, what was read before it is not to be handed out again.
        self.outdate_reads();
        let reply = reply.map_err(|_| "unavailable")?;
        if reply.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        Err(match protocol::error_of(&reply) {
            Some("no such location" | "needs id") => "not_found",
            Some("not_signed_in") => "not_signed_in",
            Some("unknown cmd" | "unknown command") => "unsupported",
            _ => "unavailable",
        })
    }

    /// Have every device asked for its state again (stdio `refresh_states`). `may_send` is asked
    /// right before the command leaves. A service without the command has nothing to ask.
    pub async fn refresh_states<F, Fut>(&self, may_send: F) -> Result<(), &'static str>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<(), &'static str>>,
    {
        if self.state().state != "ready" {
            return Err("not_ready");
        }
        may_send().await?;
        let reply = self
            .request(
                |req| Zeroizing::new(protocol::command_line("refresh_states", req, json!({}))),
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| "unavailable")?;
        self.outdate_reads();
        match protocol::error_of(&reply) {
            None | Some("unknown cmd" | "unknown command") => Ok(()),
            Some("not_signed_in") => Err("not_signed_in"),
            Some(_) => Err("unavailable"),
        }
    }

    /// [`Self::control_power_if`] with nobody to ask (tests).
    #[cfg(test)]
    pub async fn control_power(
        &self,
        id: &str,
        element: Option<i64>,
        on: bool,
    ) -> Result<(), ControlError> {
        self.control_power_if(id, element, on, || std::future::ready(Ok(())))
            .await
    }

    /// Switch a device on or off: every channel, or only `element`.
    pub async fn control_power_if<F, Fut>(
        &self,
        id: &str,
        element: Option<i64>,
        on: bool,
        may_send: F,
    ) -> Result<(), ControlError>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<(), &'static str>>,
    {
        let mut command = json!({"action": "power", "on": on});
        if let Some(element) = element {
            command["element"] = element.into();
        }
        self.control_if(id, &command, may_send).await
    }

    /// Send one command of the service's `control` route. A refused token is replaced once and
    /// the command sent again (a 401 means it was not carried out). `may_send` is asked right
    /// before EVERY send, with the token already in hand: getting one takes time, and the
    /// account may have changed meanwhile.
    pub async fn control_if<F, Fut>(
        &self,
        id: &str,
        command: &Value,
        may_send: F,
    ) -> Result<(), ControlError>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<(), &'static str>>,
    {
        if self.state().state != "ready" {
            return Err(ControlError::Bridge(BridgeError::NotReady));
        }
        // The id comes from the webview. `.` and `..` would change the path instead of naming a
        // device.
        if id.is_empty() || id == "." || id == ".." {
            return Err(ControlError::NotFound);
        }
        for attempt in 0..2 {
            let token = self.ensure_token().await.map_err(ControlError::Bridge)?;
            let port = self
                .port()
                .ok_or(ControlError::Bridge(BridgeError::NotReady))?;
            let mut url = reqwest::Url::parse(&format!("http://127.0.0.1:{port}"))
                .expect("a loopback address parses");
            url.path_segments_mut()
                .expect("an http URL has a path")
                .extend(["v1", "devices", id, "control"]);
            may_send().await.map_err(ControlError::NotAllowed)?;
            // No error text is logged: it would carry the URL and with it the device id.
            let reply = self
                .inner
                .http
                .post(url)
                .bearer_auth(token.as_str())
                .json(command)
                .timeout(self.inner.timing.control_wait)
                .send()
                .await
                .map_err(|_| ControlError::Unavailable)?;
            return match reply.status().as_u16() {
                // Absent (an older service) means confirmed.
                200 => match reply.json::<Value>().await {
                    Ok(body) if body.get("confirmed") == Some(&Value::Bool(false)) => {
                        Err(ControlError::Unconfirmed)
                    }
                    _ => Ok(()),
                },
                401 if attempt == 0 => {
                    self.forget_token(token.as_str());
                    continue;
                }
                404 => Err(ControlError::NotFound),
                409 => Err(ControlError::Replaced),
                422 => Err(ControlError::Refused),
                429 => Err(ControlError::Busy),
                504 => Err(ControlError::NoAnswer),
                _ => Err(ControlError::Unavailable),
            };
        }
        Err(ControlError::Unavailable)
    }

    /// The next `read` asks the service again.
    pub fn outdate_reads(&self) {
        self.inner.changes.fetch_add(1, Ordering::SeqCst);
    }

    /// The devices and the location, read at most once per `read_share` whoever asks. Who may
    /// see them is the caller's question, asked before and after.
    pub async fn read(&self) -> Result<Reading, BridgeError> {
        let mut shared = self.inner.shared_read.lock().await;
        let changes = self.inner.changes.load(Ordering::SeqCst);
        if let Some(last) = shared.as_ref() {
            if last.changes == changes && last.at.elapsed() < self.inner.timing.read_share {
                return last.result.clone();
            }
        }
        // The location is read beside the list, with its own short limit (F64).
        let result = match self.ensure_token_if_ready().await {
            Ok(()) => {
                let (devices, place) = tokio::join!(self.list_devices(), self.try_place());
                devices.and_then(|devices| {
                    // Nothing listed and nothing known about the location: ask again later.
                    if devices.is_empty() && place.is_none() {
                        return Err(BridgeError::NotReady);
                    }
                    let place = place.unwrap_or_default();
                    Ok(Reading {
                        devices,
                        location: place.name,
                        location_id: place.id,
                        locations: place.locations,
                    })
                })
            }
            Err(e) => Err(e),
        };
        *shared = Some(Shared {
            at: tokio::time::Instant::now(),
            changes,
            result: result.clone(),
        });
        result
    }

    async fn ensure_token_if_ready(&self) -> Result<(), BridgeError> {
        if self.state().state != "ready" {
            return Err(BridgeError::NotReady);
        }
        self.ensure_token().await.map(|_| ())
    }

    /// The device list: `GET /v1/devices` and `GET /v1/states` with the shell's own
    /// token. It asks for a token when it has none (after a restart the service may still be
    /// signed in, the shell's token is gone), and once more when the token was refused.
    pub async fn list_devices(&self) -> Result<Vec<Device>, BridgeError> {
        if self.state().state != "ready" {
            return Err(BridgeError::NotReady);
        }
        for attempt in 0..2 {
            let token = self.ensure_token().await?;
            let port = self.port().ok_or(BridgeError::NotReady)?;
            let get = |path: &'static str| {
                let request = self
                    .inner
                    .http
                    .get(format!("http://127.0.0.1:{port}{path}"))
                    .bearer_auth(token.as_str());
                async move { request.send().await }
            };
            let (devices, states) = (get("/v1/devices").await, get("/v1/states").await);
            let (Ok(devices), Ok(states)) = (devices, states) else {
                return Err(BridgeError::Http);
            };
            if devices.status().as_u16() == 401 && attempt == 0 {
                // The token is not valid for the account that is signed in now: ask for a new one.
                self.forget_token(token.as_str());
                continue;
            }
            return match (devices.status().as_u16(), states.status().as_u16()) {
                (200, 200) => {
                    let devices: Value = devices.json().await.map_err(|_| BridgeError::Http)?;
                    let states: Value = states.json().await.map_err(|_| BridgeError::Http)?;
                    Ok(bridge::join(&devices, &states))
                }
                (503, _) | (_, 503) => Err(BridgeError::NotSignedIn),
                _ => Err(BridgeError::Http),
            };
        }
        Err(BridgeError::Http)
    }

    /// Exit 11: a live process holds the data dir. If it is this shell's own previous child, wait
    /// until it is gone (at most `retry_wait`; SIGKILL at the limit only if this shell told it to
    /// stop) and start ONCE more. A second 11, or a pid that is not ours: no loop, no kill; the
    /// screen says the service is already running (pid N).
    fn on_already_running(&self, pid: Option<u32>) {
        let own = pid.is_some_and(|p| self.inner.children.lock().unwrap().contains(&p));
        self.set(|s| {
            s.state = "failed";
            s.reason = Some(match pid {
                Some(p) => format!("already_running_{p}"),
                None => "already_running".into(),
            });
        });
        let first_time = !self.inner.retried.swap(true, Ordering::SeqCst);
        // Own previous child or an orphan of an earlier run of the app that is shutting itself down:
        // wait for that pid to go, start once. Only the shell's own child, and only after the
        // shell told it to stop, is ever killed.
        if let (Some(pid), true) = (pid, first_time) {
            self.clone().start_after_exit_of(pid, own);
        }
    }

    /// A plain function (not `async`) so that `start` and `on_event` do not contain each other's
    /// futures.
    fn start_after_exit_of(self, pid: u32, own: bool) {
        tokio::spawn(async move {
            let limit = tokio::time::Instant::now() + self.inner.timing.retry_wait;
            while process_alive(pid) && tokio::time::Instant::now() < limit {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            if process_alive(pid) {
                if own && self.inner.told_to_stop.lock().unwrap().contains(&pid) {
                    log::warn!("the previous device service did not exit in time; killing it");
                    kill_hard(pid);
                    tokio::time::sleep(Duration::from_millis(300)).await;
                } else {
                    return; // not ours to kill: the failure stays on screen
                }
            }
            let config = self.inner.config.lock().unwrap().clone();
            if let (Some(config), false) = (config, self.inner.stopping.load(Ordering::SeqCst)) {
                if let Err(e) = self.start(config).await {
                    log::warn!("second start of the device service failed: {e}");
                }
            }
        });
    }

    fn drop_keys_file(&self) {
        let data_dir = self
            .inner
            .config
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.data_dir.clone());
        if let Some(data_dir) = data_dir {
            remove_keys_file(&data_dir);
        }
    }

    /// The process is gone or its stdout ended: whatever was waiting is released.
    fn ended(&self) {
        self.drop_keys_file();
        self.inner.pending.lock().unwrap().clear();
        self.pair_lost();
        self.outdate_reads();
        *self.inner.port.lock().unwrap() = None;
        *self.inner.bridge.lock().unwrap() = Bridge::default();
        self.set(|s| {
            if s.state == "ready" || s.state == "starting" {
                s.state = if self.inner.stopping.load(Ordering::SeqCst) {
                    "stopped"
                } else {
                    "failed"
                };
                if s.state == "failed" {
                    s.reason = Some("exited".into());
                }
            } else if s.state == "mismatch" || s.state == "failed" {
                // keep the reason
            }
            s.signed_in = false;
            s.thingedu_state = "none".into();
        });
    }

    /// One command with a `req`, answered by its reply.
    pub async fn request(
        &self,
        line_for: impl FnOnce(u64) -> Zeroizing<String>,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        let req = self.inner.next_req.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().unwrap().insert(req, tx);
        {
            let mut stdin = self.inner.stdin.lock().await;
            let Some(stdin) = stdin.as_mut() else {
                self.inner.pending.lock().unwrap().remove(&req);
                return Err(CallError::NotRunning);
            };
            let line = line_for(req);
            trace::sent(&line);
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                self.inner.pending.lock().unwrap().remove(&req);
                return Err(CallError::Closed);
            }
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(body)) => Ok(body),
            Ok(Err(_)) => Err(CallError::Closed),
            Err(_) => {
                self.inner.pending.lock().unwrap().remove(&req);
                Err(CallError::Timeout)
            }
        }
    }

    pub(crate) fn timing(&self) -> &Timing {
        &self.inner.timing
    }

    /// [`Self::request`] for a command that changes something: `may_send` is asked with the stdin
    /// already in hand, so nothing can happen between the answer and the write.
    pub(crate) async fn request_if<F, Fut>(
        &self,
        may_send: F,
        cmd: &str,
        fields: Value,
        timeout: Duration,
    ) -> Result<Value, &'static str>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<(), &'static str>>,
    {
        if self.state().state != "ready" {
            return Err("not_ready");
        }
        let req = self.inner.next_req.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut stdin = self.inner.stdin.lock().await;
            let stdin = stdin.as_mut().ok_or("unavailable")?;
            may_send().await?;
            self.inner.pending.lock().unwrap().insert(req, tx);
            let line = protocol::command_line(cmd, req, fields);
            trace::sent(&line);
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                self.inner.pending.lock().unwrap().remove(&req);
                return Err("unavailable");
            }
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err("unavailable"),
            Err(_) => {
                self.inner.pending.lock().unwrap().remove(&req);
                Err("no_answer")
            }
        }
    }

    /// Hand the typed email and password to the service, once, now. The line holding the password
    /// is wiped after it is written; the shell never keeps the password.
    pub async fn sign_in(&self, email: &str, password: &str) -> Result<Value, CallError> {
        #[derive(Serialize)]
        struct SignIn<'a> {
            cmd: &'static str,
            req: u64,
            email: &'a str,
            password: &'a str,
        }
        self.request(
            |req| {
                let mut line = serde_json::to_string(&SignIn {
                    cmd: "sign_in",
                    req,
                    email,
                    password,
                })
                .expect("strings serialize");
                line.push('\n');
                Zeroizing::new(line)
            },
            Duration::from_secs(100),
        )
        .await
    }

    /// Sign out of the service and wait for its reply (at most 12 s; `pending` is a valid answer).
    pub async fn sign_out(&self, reason: &'static str) -> Result<Value, CallError> {
        // Every sign-out the shell sends is traced with its reason (fixed words, no account data).
        trace::note("sending sign_out", &[("reason", reason)]);
        self.outdate_reads();
        let reply = self
            .request(
                |req| Zeroizing::new(protocol::command_line("sign_out", req, json!({}))),
                Duration::from_secs(12),
            )
            .await?;
        if reply.get("ok").and_then(Value::as_bool) == Some(true)
            && reply.get("signed_in").and_then(Value::as_bool) == Some(false)
        {
            self.clear_marker();
        }
        Ok(reply)
    }

    /// The `sub` of the shell account the service is signed in as, or `None`. Written after the
    /// password was handed over, removed after a confirmed sign-out. A service that reports
    /// `signed_in` while this is missing or is not the shell's own `sub` is signed out.
    pub fn account_marker(&self) -> Option<String> {
        let path = self.inner.marker_path.lock().unwrap().clone()?;
        let text = std::fs::read_to_string(path).ok()?;
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }

    fn write_marker(&self, sub: &str) {
        let Some(path) = self.inner.marker_path.lock().unwrap().clone() else {
            return;
        };
        let tmp = path.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let written = options
            .open(&tmp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, sub.as_bytes()))
            .and_then(|()| std::fs::rename(&tmp, &path));
        if let Err(e) = written {
            log::warn!("could not write the device service account marker: {e}");
            let _ = std::fs::remove_file(&tmp);
        }
    }

    fn clear_marker(&self) {
        if let Some(path) = self.inner.marker_path.lock().unwrap().clone() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The shell has no session: the service must not stay signed in as anyone. Signs it out when
    /// it is ready, remembers the debt when it is still starting, does nothing when there is no
    /// service. Returns when the reply (or the 12 s limit) is in.
    pub async fn sign_out_or_owe(&self, reason: &'static str) {
        trace::note(
            "sign_out_or_owe",
            &[("reason", reason), ("service", self.state().state)],
        );
        match self.state().state {
            // No process (never started, no package): nothing is signed in anywhere.
            "absent" => {}
            "ready" => {
                self.cancel_pairing().await;
                // This app's own pairings end with the person's session.
                self.revoke_entries(true).await;
                // Done only when the service says `ok:true` (`pending` included: the service
                // guarantees it). A refusal leaves the account in, so the sign-out stays owed.
                match self.sign_out(reason).await {
                    Ok(reply) if reply.get("ok").and_then(Value::as_bool) == Some(true) => {}
                    other => {
                        log::warn!(
                            "device service sign-out not done: {:?}",
                            other.map(|_| "refused")
                        );
                        self.inner.owed_signout.store(true, Ordering::SeqCst);
                    }
                }
            }
            // Starting, failed, stopped, mismatch: the service may still hold an account that the
            // marker names; it is signed out as soon as it is ready (and at the next launch if
            // it never gets there: the marker no longer matches the shell's `sub`).
            _ => self.inner.owed_signout.store(true, Ordering::SeqCst),
        }
    }

    /// Hand the typed password to the service for THIS account. If the service is still signed
    /// in as somebody else (`already_signed_in`, `same_account:false`) it is signed out first and
    /// the sign-in sent once more; the password is wiped after the last write. A service that is
    /// already signed in as the same account is left alone.
    pub async fn sign_in_as(
        &self,
        email: &str,
        password: &str,
        sub: &str,
    ) -> Result<Value, CallError> {
        // Until this returns the service may be "signed in" before the marker says whose it is:
        // the shell's reconcile must wait (it would sign the new session out again). When the
        // guard goes, the state change runs the reconcile once more, on the settled marker.
        let _in_flight = self.begin_sign_in();
        self.outdate_reads();
        // The marker is written BEFORE the password is sent and put back if the sign-in fails, so
        // there is no moment in which the service holds the account without the marker naming it.
        let before = self.account_marker();
        self.write_marker(sub);
        trace::note("sign_in_as: marker written, sending sign_in", &[]);
        let result = self.sign_in_as_inner(email, password, sub).await;
        self.outdate_reads();
        let accepted = matches!(&result, Ok(reply) if sign_in_accepted(reply));
        trace::note(
            "sign_in_as: finished",
            &[("accepted", trace::flag(accepted))],
        );
        if accepted {
            // The service holds this account now: a sign-out owed for an earlier one is moot.
            self.inner.owed_signout.store(false, Ordering::SeqCst);
        } else {
            match before {
                Some(previous) => self.write_marker(&previous),
                None => self.clear_marker(),
            }
        }
        result
    }

    async fn sign_in_as_inner(
        &self,
        email: &str,
        password: &str,
        sub: &str,
    ) -> Result<Value, CallError> {
        let mut reply = self.sign_in(email, password).await?;
        let already = reply.get("error").and_then(Value::as_str) == Some("already_signed_in");
        if already && reply.get("same_account").and_then(Value::as_bool) == Some(false) {
            trace::note(
                "sign_in_as: another account is in, signing it out first",
                &[],
            );
            self.sign_out("other_account").await?;
            // The confirmed sign-out removed the marker; the account about to be signed in is ours.
            self.write_marker(sub);
            reply = self.sign_in(email, password).await?;
        }
        // After EVERY successful sign-in a new token with replace:true: the token of an earlier
        // sign-in of the same account would come back to life otherwise.
        if sign_in_accepted(&reply) {
            let issued = self.issue_token().await;
            trace::note(
                "sign_in_as: local_token",
                &[(
                    "result",
                    &issued
                        .as_ref()
                        .map_or_else(|e| format!("{e:?}"), |()| "ok".to_string()),
                )],
            );
            if let Err(e) = issued {
                log::warn!("no local token for the device list: {e:?}");
            }
        }
        Ok(reply)
    }

    /// A sign-in to the service is under way until the guard is dropped. Taken before the task
    /// that signs in is spawned, so there is no moment in which the screen sees neither.
    pub fn begin_sign_in(&self) -> SigningIn {
        self.inner.signing_in.fetch_add(1, Ordering::SeqCst);
        self.publish_signing_in();
        SigningIn(self.clone())
    }

    fn publish_signing_in(&self) {
        self.set(|s| s.signing_in = self.sign_in_in_flight());
    }

    /// Is a sign-in to the service running right now?
    pub fn sign_in_in_flight(&self) -> bool {
        self.inner.signing_in.load(Ordering::SeqCst) > 0
    }

    /// Close the service's stdin and wait for it to exit; SIGKILL after `stop_wait`. Safe to call
    /// at any time, any number of times.
    pub async fn stop(&self) {
        // While the stdin is still open: an addition under way is ended, not left to the exit.
        self.cancel_pairing().await;
        self.inner.stopping.store(true, Ordering::SeqCst);
        if let Some(pid) = *self.inner.pid.lock().unwrap() {
            self.inner.told_to_stop.lock().unwrap().insert(pid);
        }
        // Closing stdin is the normal stop ("exitOnEof"): the service finishes a running
        // sign_out (at most 6 s) and prints `shutdown`.
        *self.inner.stdin.lock().await = None;
        let mut exited = self.inner.exited.subscribe();
        if *exited.borrow() {
            return;
        }
        let graceful = tokio::time::timeout(self.inner.timing.stop_wait, exited.wait_for(|e| *e))
            .await
            .is_ok();
        if graceful {
            return;
        }
        log::warn!(
            "device service did not exit within {:?}; sending SIGTERM",
            self.inner.timing.stop_wait
        );
        let pid = *self.inner.pid.lock().unwrap();
        if let Some(pid) = pid {
            terminate(pid);
        }
        let terminated = tokio::time::timeout(self.inner.timing.term_wait, exited.wait_for(|e| *e))
            .await
            .is_ok();
        if terminated {
            return;
        }
        log::warn!("device service ignored SIGTERM; killing it");
        if let Some(kill) = self.inner.kill.lock().unwrap().as_ref() {
            let _ = kill.send(());
        }
        let _ = tokio::time::timeout(self.inner.timing.kill_wait, exited.wait_for(|e| *e)).await;
    }
}

/// The data dir holds the Rogo SDK's tokens and app key: created 0700 (also the parents we
/// create), never a symlink, owned by this user, forced to 0700 when it already exists.
#[cfg(unix)]
fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(std::io::Error::other(
                    "the device service data dir is not a plain folder",
                ));
            }
            if meta.uid() != effective_uid() {
                return Err(std::io::Error::other(
                    "the device service data dir belongs to someone else",
                ));
            }
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir),
        Err(e) => Err(e),
    }
}

#[cfg(not(unix))]
fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

#[cfg(unix)]
extern "C" {
    fn geteuid() -> u32;
    fn kill(pid: i32, sig: i32) -> i32;
}

#[cfg(unix)]
fn effective_uid() -> u32 {
    // SAFETY: geteuid has no arguments and cannot fail.
    unsafe { geteuid() }
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    i32::try_from(pid).is_ok_and(|pid| unsafe { kill(pid, 0) } == 0)
}

#[cfg(not(unix))]
fn process_alive(_pid: u32) -> bool {
    false
}

#[cfg(unix)]
fn kill_hard(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: SIGKILL to a child this shell started and told to stop.
        unsafe { kill(pid, 9) };
    }
}

#[cfg(not(unix))]
fn kill_hard(_pid: u32) {}

/// SIGTERM to the service (it then waits up to 6 s for a running sign-out, as for stdin close).
#[cfg(unix)]
fn terminate(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: plain signal to a child we started.
        unsafe { kill(pid, 15) };
    }
}

#[cfg(not(unix))]
fn terminate(_pid: u32) {}

/// The keys file is read only when it is a plain file of this user that nobody else can read.
#[cfg(unix)]
pub fn keys_file_is_private(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(path) {
        Ok(m) => m.is_file() && m.uid() == effective_uid() && m.mode() & 0o077 == 0,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
pub fn keys_file_is_private(path: &Path) -> bool {
    path.is_file()
}

/// A sign-in that is running (`DeviceService::begin_sign_in`); it ends when this is dropped.
pub struct SigningIn(DeviceService);

impl Drop for SigningIn {
    fn drop(&mut self) {
        self.0.inner.signing_in.fetch_sub(1, Ordering::SeqCst);
        self.0.publish_signing_in();
    }
}

/// The service accepted the account: `ok:true`, or it already held this very account.
fn sign_in_accepted(reply: &Value) -> bool {
    reply.get("ok").and_then(Value::as_bool) == Some(true)
        || (reply.get("error").and_then(Value::as_str) == Some("already_signed_in")
            && reply.get("same_account").and_then(Value::as_bool) == Some(true))
}

/// The service's package: `<dir>/bin/thingedges-device-service`, a regular file.
pub fn executable_in(dir: &Path) -> Option<PathBuf> {
    let exe = dir.join(EXECUTABLE);
    exe.is_file().then_some(exe)
}

#[cfg(test)]
mod tests;
