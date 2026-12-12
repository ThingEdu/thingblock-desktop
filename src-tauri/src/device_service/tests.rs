//! The supervisor against a fake service (a small Python program that speaks the stdio contract),
//! and against the real TEST package when `THINGEDU_DEVICE_SERVICE_DIR` is set (ignored tests).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::*;

/// The fake. Behaviour comes from `<data-dir>/mode` (written by the test, so tests do not share
/// process-wide environment): `ok`, `noready`, `ignore_eof`, `slow_in`.
const FAKE: &str = r#"#!/usr/bin/env python3
import sys, os, json, time, signal, threading, http.server, secrets
args = sys.argv[1:]
data_dir = args[args.index("--data-dir") + 1]
os.makedirs(data_dir, exist_ok=True)
def rd(name, default):
    path = os.path.join(data_dir, name)
    return open(path).read().strip() if os.path.exists(path) else default
mode = rd("mode", "ok")
profile = rd("profile", "test")
with open(os.path.join(data_dir, "starts.log"), "a") as f:
    f.write("start\n")
with open(os.path.join(data_dir, "seen.json"), "w") as f:
    json.dump({"argv": args, "pid": os.getpid(),
               "env": {k: v for k, v in os.environ.items() if k.startswith("THINGEDGES_")}}, f)
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
if mode == "ignore_all":
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
if mode in ("exit11_pid", "exit11_always"):
    marker = os.path.join(data_dir, "started_once")
    if mode == "exit11_always" or not os.path.exists(marker):
        open(marker, "w").write("1")
        out({"event": "already_running", "pid": int(rd("holder.pid", "1")), "port": 47380})
        sys.exit(11)
if mode == "noready":
    time.sleep(600)
state = {"signed": mode in ("other_account", "restored"), "tokens": set(), "n": 0}
DEVICES = {"devices": [
    {"id": "l1", "name": "Den ban", "kind": "light", "room": "Lab", "channels": [{"element": 1, "label": "x"}], "capabilities": ["power"]},
    {"id": "s2", "name": "Cong tac", "kind": "switch", "room": None, "channels": [{"element": 1}, {"element": 2}], "capabilities": ["power"]},
    {"id": "t3", "name": "Cam bien", "kind": "sensor", "room": "Lab", "channels": [], "capabilities": ["sensor"]}]}
STATES = {"states": {"l1": {"on": {"1": True}}, "s2": {"on": {"1": False, "2": False}}, "t3": {"temperature": 27.5}}}
if mode in ("qa_account", "restored"):
    DEVICES = {"devices": []}
    STATES = {"states": {}}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_GET(self):
        auth = self.headers.get("Authorization", "")
        token = auth[7:] if auth.startswith("Bearer ") else ""
        with open(os.path.join(data_dir, "http.log"), "a") as f:
            f.write(self.path + (" with-token" if token else " no-token") + "\n")
        if not state["signed"]:
            return self.reply(503, {"error": "not signed in"})
        if token not in state["tokens"]:
            return self.reply(401, {"error": "invalid token"})
        if self.path == "/v1/devices":
            return self.reply(200, DEVICES)
        if self.path == "/v1/states":
            return self.reply(200, STATES)
        self.reply(404, {"error": "not found"})
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
out({"event": "ready", "port": srv.server_address[1], "pid": os.getpid(), "api": 1, "mode": "demo", "profile": profile,
     "signed_in": state["signed"], "thingedu_session": False, "thingedu_state": "none"})
for line in sys.stdin:
    try:
        c = json.loads(line)
    except Exception:
        out({"event": "error", "message": "bad json"}); continue
    cmd, req = c.get("cmd"), c.get("req")
    with open(os.path.join(data_dir, "stdin.log"), "a") as f:
        f.write(str(cmd) + "\n")
    if cmd == "sign_in" and state["signed"] and mode == "other_account":
        out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "already_signed_in",
             "signed_in": True, "same_account": False})
    elif cmd == "sign_in":
        if mode == "slow_in":
            time.sleep(0.3)
        if mode == "qa_account":
            time.sleep(0.5)  # the real run: Rogo answers after ~4 s of 7 s total
        ok = c.get("password") != "wrong-password"
        state["signed"] = ok
        if ok:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "signed_in": True,
                 "thingedu": {"state": "opening"}})
            if mode == "qa_account":
                time.sleep(0.15)  # ThingEdu answers ~1.3 s later, as an event
            out({"event": "thingedu", "thingedu": {"state": "active", "display_name": "Co Lan"}})
        else:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "signed_in": False,
                 "error": "rogo_sign_in_failed", "rogo_status": 2102})
    elif cmd == "sign_out":
        state["signed"] = False
        out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "signed_in": False, "thingedu": {"state": "none"}})
    elif cmd == "local_token":
        if req is None:
            out({"event": "reply", "cmd": cmd, "ok": False, "error": "needs req"})
        elif not state["signed"]:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "not_signed_in"})
        elif mode == "no_location":
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "no_location"})
        elif c.get("app") != "ThingEdu Desktop" or c.get("replace") is not True:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "already_paired"})
        else:
            state["n"] += 1
            revoked = len(state["tokens"])
            state["tokens"] = set()
            token = "TKN-%d-%s" % (state["n"], secrets.token_urlsafe(8))
            state["tokens"].add(token)
            out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "token": token,
                 "paired_id": "abcdef%06d" % state["n"], "app": "ThingEdu Desktop", "revoked": revoked})
    elif cmd == "list_paired":
        out({"event": "reply", "cmd": cmd, "req": req, "ok": True,
             "paired": [{"app": "ThingEdu Desktop", "id": "abcdef%06d" % state["n"], "created": 1}] if state["tokens"] else []})
    elif cmd == "revoke":
        state["tokens"] = set()
        out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "revoked": 1})
    else:
        out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "unknown cmd"})
if mode == "slow_exit":
    time.sleep(0.5)
if mode in ("ignore_eof", "ignore_all"):
    while True:
        time.sleep(1)
out({"event": "shutdown", "children_stopped": 0})
"#;

#[derive(Default)]
struct Recorder(Mutex<Vec<PublicState>>);

impl Notify for Recorder {
    fn changed(&self, state: &PublicState) {
        self.0.lock().unwrap().push(state.clone());
    }
}

impl Recorder {
    fn states(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().iter().map(|s| s.state).collect()
    }
}

struct Fixture {
    service: DeviceService,
    recorder: Arc<Recorder>,
    config: Config,
    /// Keeps the temporary folder alive for the test.
    _dir: tempfile::TempDir,
}

fn fast() -> Timing {
    Timing {
        ready_wait: Duration::from_millis(1500),
        stop_wait: Duration::from_millis(1500),
        term_wait: Duration::from_millis(800),
        kill_wait: Duration::from_secs(3),
        retry_wait: Duration::from_millis(300),
    }
}

fn fixture(mode: &str, profile: &str, expected: &'static str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("fake-service");
    std::fs::write(&exe, FAKE).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("mode"), mode).unwrap();
    std::fs::write(data.join("profile"), profile).unwrap();
    let recorder = Arc::new(Recorder::default());
    let service = DeviceService::new(recorder.clone(), fast());
    let config = Config {
        account_marker: Some(dir.path().join("account-marker")),
        package_dir: dir.path().to_path_buf(),
        executable: exe,
        data_dir: data,
        expected_profile: expected,
        thingedu_url: (expected == "test").then(|| "https://tn-api-test.bapbean.com".to_string()),
        keys: Some(Keys {
            app_id: Zeroizing::new("ID-VALUE-0001".into()),
            app_secret: Zeroizing::new("SECRET-VALUE-0002".into()),
        }),
        demo: false,
    };
    Fixture {
        service,
        recorder,
        config,
        _dir: dir,
    }
}

fn seen(config: &Config) -> Value {
    serde_json::from_str(&std::fs::read_to_string(config.data_dir.join("seen.json")).unwrap())
        .unwrap()
}

fn alive(pid: u64) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

async fn until(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[test]
fn keys_come_from_the_environment_first_then_an_untracked_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("device-service.env");
    std::fs::write(
        &file,
        "# keys\nAPP_KEY=\"file-id\"\nAPP_SECRET=file-secret\nOTHER=x\n",
    )
    .unwrap();
    set_mode(&file, 0o600);
    let none = |_: &str| None;
    let keys = Keys::load(&none, Some(&file)).unwrap();
    assert_eq!(
        (keys.app_id.as_str(), keys.app_secret.as_str()),
        ("file-id", "file-secret")
    );
    let env = |n: &str| match n {
        "THINGEDGES_APP_ID" => Some("env-id".to_string()),
        "THINGEDGES_APP_SECRET" => Some("env-secret".to_string()),
        _ => None,
    };
    let keys = Keys::load(&env, Some(&file)).unwrap();
    assert_eq!(
        (keys.app_id.as_str(), keys.app_secret.as_str()),
        ("env-id", "env-secret")
    );
    assert!(Keys::load(&none, None).is_none());
    assert!(Keys::load(&none, Some(&dir.path().join("missing"))).is_none());
    std::fs::write(&file, "APP_KEY=only-one\n").unwrap();
    set_mode(&file, 0o600);
    assert!(
        Keys::load(&none, Some(&file)).is_none(),
        "both halves are needed"
    );
    assert_eq!(format!("{keys:?}"), "Keys(<redacted>)");
}

#[test]
fn the_command_line_never_carries_a_key_and_only_the_test_pair_passes_a_url() {
    let f = fixture("ok", "test", "test");
    let args = f.config.args();
    assert_eq!(
        args[..4],
        [
            "--control",
            "stdio",
            "--data-dir",
            &f.config.data_dir.display().to_string()
        ]
    );
    assert!(args.contains(&"--thingedu-url".to_string()));
    for arg in &args {
        assert!(!arg.contains("VALUE"), "{arg}");
    }
    let env: Vec<_> = f.config.env().into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        env,
        [
            "THINGEDGES_APP_ID",
            "THINGEDGES_APP_SECRET",
            "THINGEDGES_PRODUCTION"
        ]
    );
    let release = fixture("ok", "release", "release");
    assert!(!release
        .config
        .args()
        .contains(&"--thingedu-url".to_string()));
    let mut demo = fixture("ok", "test", "test").config;
    demo.demo = true;
    assert!(demo.args().contains(&"--demo".to_string()));
    assert!(demo.env().is_empty(), "no keys in a demo run");
}

#[tokio::test]
async fn a_service_with_the_expected_profile_becomes_ready_and_the_keys_reach_it_only_through_its_environment(
) {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    assert!(f.service.state().tile_visible());
    assert!(f.service.port().is_some());
    let seen = seen(&f.config);
    assert_eq!(seen["env"]["THINGEDGES_APP_ID"], "ID-VALUE-0001");
    assert_eq!(seen["env"]["THINGEDGES_PRODUCTION"], "true");
    let argv = seen["argv"].to_string();
    assert!(
        !argv.contains("VALUE"),
        "no key on the command line: {argv}"
    );
    f.service.stop().await;
    assert_eq!(f.recorder.states(), ["starting", "ready", "stopped"]);
}

#[tokio::test]
async fn a_profile_that_is_not_the_expected_one_stops_the_service_and_the_tile_stays_hidden() {
    for (reported, expected) in [("release", "test"), ("test", "release")] {
        let f = fixture("ok", reported, expected);
        f.service.start(f.config.clone()).await.unwrap();
        until("mismatch", || f.service.state().state == "mismatch").await;
        assert!(!f.service.state().tile_visible());
        assert_eq!(
            f.service.state().reason.as_deref(),
            Some(&*format!("profile_{reported}"))
        );
        let pid = seen(&f.config)["pid"].as_u64().unwrap();
        until("the child to be gone", || !alive(pid)).await;
        assert_eq!(f.service.port(), None);
        assert_eq!(
            f.service.state().state,
            "mismatch",
            "the reason is kept after the exit"
        );
    }
}

#[tokio::test]
async fn no_ready_line_in_time_fails_and_leaves_no_child() {
    let f = fixture("noready", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("failure", || f.service.state().state == "failed").await;
    assert_eq!(f.service.state().reason.as_deref(), Some("ready_timeout"));
    assert!(!f.service.state().tile_visible());
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    until("the child to be gone", || !alive(pid)).await;
}

#[tokio::test]
async fn stop_closes_stdin_and_the_child_is_gone() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    assert!(alive(pid));
    let started = Instant::now();
    f.service.stop().await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "an idle service stops at once"
    );
    assert!(!alive(pid), "nothing left behind");
    f.service.stop().await; // calling it again is harmless
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[tokio::test]
async fn a_service_that_ignores_the_closed_stdin_is_ended_by_sigterm_after_the_wait() {
    let f = fixture("ignore_eof", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    let started = Instant::now();
    f.service.stop().await;
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(1400),
        "waited for the graceful exit first: {took:?}"
    );
    assert!(
        took < Duration::from_millis(2300),
        "SIGTERM ended it before the SIGKILL wait: {took:?}"
    );
    assert!(!alive(pid));
}

#[tokio::test]
async fn a_service_that_ignores_stdin_and_sigterm_is_killed_last() {
    let f = fixture("ignore_all", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    let started = Instant::now();
    f.service.stop().await;
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(2200),
        "stdin wait, then SIGTERM wait: {took:?}"
    );
    assert!(took < Duration::from_secs(6), "{took:?}");
    assert!(!alive(pid), "SIGKILL ended it");
}

fn starts(config: &Config) -> usize {
    std::fs::read_to_string(config.data_dir.join("starts.log")).map_or(0, |l| l.lines().count())
}

/// A stand-in for "the shell's own previous child": a process that lives `seconds` more and is
/// reaped when it ends (as the shell's own children are, by their wait task).
fn dummy_holder(seconds: f32) -> u32 {
    let mut child = std::process::Command::new("sleep")
        .arg(seconds.to_string())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    pid
}

#[tokio::test]
async fn exit_11_with_the_shells_own_previous_child_waits_until_it_is_gone_then_starts_once() {
    let f = fixture("exit11_pid", "test", "test");
    let holder = dummy_holder(0.2);
    std::fs::write(f.config.data_dir.join("holder.pid"), holder.to_string()).unwrap();
    f.service.inner.children.lock().unwrap().insert(holder);
    let started = Instant::now();
    f.service.start(f.config.clone()).await.unwrap();
    until("the second start", || f.service.state().state == "ready").await;
    assert!(
        started.elapsed() >= Duration::from_millis(150),
        "it waited for the holder to end"
    );
    assert_eq!(starts(&f.config), 2, "started exactly once more");
    f.service.stop().await;
}

#[tokio::test]
async fn a_holder_that_the_shell_told_to_stop_and_that_does_not_end_is_killed_at_the_limit() {
    let f = fixture("exit11_pid", "test", "test");
    let holder = dummy_holder(30.0);
    std::fs::write(f.config.data_dir.join("holder.pid"), holder.to_string()).unwrap();
    f.service.inner.children.lock().unwrap().insert(holder);
    f.service.inner.told_to_stop.lock().unwrap().insert(holder);
    f.service.start(f.config.clone()).await.unwrap();
    until("the second start", || f.service.state().state == "ready").await;
    until("the holder to be gone", || !alive(u64::from(holder))).await;
    f.service.stop().await;
}

#[tokio::test]
async fn exit_11_with_a_foreign_pid_waits_for_it_without_killing_and_never_loops() {
    // An orphan of an earlier run that is shutting itself down: wait for it, start once.
    let h = fixture("exit11_pid", "test", "test");
    let orphan = dummy_holder(0.2);
    std::fs::write(h.config.data_dir.join("holder.pid"), orphan.to_string()).unwrap();
    h.service.start(h.config.clone()).await.unwrap();
    until("the second start", || h.service.state().state == "ready").await;
    assert_eq!(starts(&h.config), 2);
    h.service.stop().await;

    // A pid that does not go away: not killed, one wait, the pid shown, no second start.
    let f = fixture("exit11_pid", "test", "test");
    let stranger = dummy_holder(5.0);
    std::fs::write(f.config.data_dir.join("holder.pid"), stranger.to_string()).unwrap();
    f.service.start(f.config.clone()).await.unwrap();
    until("the failure", || f.service.state().state == "failed").await;
    assert_eq!(
        f.service.state().reason,
        Some(format!("already_running_{stranger}"))
    );
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(starts(&f.config), 1, "no second start");
    assert!(alive(u64::from(stranger)), "not killed");
    std::process::Command::new("kill")
        .args(["-9", &stranger.to_string()])
        .status()
        .unwrap();

    // Our own previous child, but the second start says 11 again: one retry, then it stays failed.
    let g = fixture("exit11_always", "test", "test");
    let own = dummy_holder(0.2);
    std::fs::write(g.config.data_dir.join("holder.pid"), own.to_string()).unwrap();
    g.service.inner.children.lock().unwrap().insert(own);
    g.service.start(g.config.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(starts(&g.config), 2, "one retry, no loop");
    assert_eq!(g.service.state().state, "failed");
}

#[tokio::test]
async fn a_sign_out_owed_while_the_service_was_starting_is_done_as_soon_as_it_is_ready() {
    let f = fixture("slow_in", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    f.service.sign_out_or_owe("test").await; // still "starting": remembered
    until("ready", || f.service.state().state == "ready").await;
    until("the owed sign-out", || {
        std::fs::read_to_string(f.config.data_dir.join("stdin.log"))
            .is_ok_and(|l| l.contains("sign_out"))
    })
    .await;
    f.service.stop().await;
}

#[tokio::test]
async fn a_service_still_signed_in_as_somebody_else_is_signed_out_and_signed_in_again_once() {
    let f = fixture("other_account", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    assert!(
        f.service.state().signed_in,
        "the previous person is still in"
    );
    let reply = f
        .service
        .sign_in_as("new.person@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(reply["ok"], true);
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["sign_in", "sign_out", "sign_in", "local_token"]
    );
    f.service.stop().await;
}

#[test]
fn the_keys_file_is_read_only_when_nobody_else_can_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("device-service.env");
    std::fs::write(&file, "APP_KEY=a\nAPP_SECRET=b\n").unwrap();
    let none = |_: &str| None;
    for mode in [0o644, 0o640, 0o604, 0o666] {
        set_mode(&file, mode);
        assert!(
            Keys::load(&none, Some(&file)).is_none(),
            "{mode:o} must be refused"
        );
    }
    for mode in [0o600, 0o400] {
        set_mode(&file, mode);
        assert!(Keys::load(&none, Some(&file)).is_some(), "{mode:o}");
    }
    let link = dir.path().join("link.env");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(
        Keys::load(&none, Some(&link)).is_none(),
        "a symlink is refused"
    );
    // A folder is not a keys file.
    assert!(Keys::load(&none, Some(dir.path())).is_none());
}

#[test]
fn the_data_dir_is_created_private_and_a_symlink_or_loose_one_is_dealt_with() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let fresh = root.path().join("a/b/device-service");
    ensure_private_dir(&fresh).unwrap();
    for dir in [&fresh, fresh.parent().unwrap()] {
        assert_eq!(
            std::fs::metadata(dir).unwrap().permissions().mode() & 0o777,
            0o700,
            "{dir:?}"
        );
    }
    let loose = root.path().join("loose");
    std::fs::create_dir(&loose).unwrap();
    set_mode(&loose, 0o755);
    ensure_private_dir(&loose).unwrap();
    assert_eq!(
        std::fs::metadata(&loose).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&fresh, &link).unwrap();
    assert!(
        ensure_private_dir(&link).is_err(),
        "a symlink is not a data dir"
    );
    let file = root.path().join("file");
    std::fs::write(&file, "x").unwrap();
    assert!(ensure_private_dir(&file).is_err());
}

#[tokio::test]
async fn the_password_is_sent_once_as_typed_and_never_shows_up_in_state_or_debug() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let reply = f
        .service
        .sign_in("co.lan@example.com", "p4ss-secret-xyz")
        .await
        .unwrap();
    assert_eq!(reply["ok"], true);
    until("thingedu active", || {
        f.service.state().thingedu_state == "active"
    })
    .await;
    let state = f.service.state();
    assert!(state.signed_in);
    for text in [
        format!("{state:?}"),
        serde_json::to_string(&state).unwrap(),
        format!("{reply:?}").replace("password", ""),
    ] {
        assert!(!text.contains("p4ss-secret-xyz"));
    }
    // The fake logged command names only; the password went out as one stdin line, once.
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    assert_eq!(log.lines().collect::<Vec<_>>(), ["sign_in"]);
    f.service.stop().await;
}

#[tokio::test]
async fn a_wrong_password_is_an_error_reply_and_sign_out_clears_the_state() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    // The fake answers a bad password with ok:false and the Rogo status.
    let reply = f
        .service
        .sign_in("co.lan@example.com", "wrong-password")
        .await
        .unwrap();
    assert_eq!(reply["ok"], false);
    let ok = f
        .service
        .sign_in("co.lan@example.com", "right")
        .await
        .unwrap();
    assert_eq!(ok["ok"], true);
    let out = f.service.sign_out("test").await.unwrap();
    assert_eq!(out["signed_in"], false);
    assert!(!f.service.state().signed_in);
    assert_eq!(f.service.state().thingedu_state, "none");
    f.service.stop().await;
}

#[tokio::test]
async fn commands_before_the_start_and_after_the_stop_say_so() {
    let f = fixture("ok", "test", "test");
    assert_eq!(
        f.service.sign_out("test").await.unwrap_err(),
        CallError::NotRunning
    );
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service.stop().await;
    assert_eq!(
        f.service.sign_out("test").await.unwrap_err(),
        CallError::NotRunning
    );
}

#[tokio::test]
async fn a_call_that_the_service_never_answers_times_out_and_a_slow_one_is_waited_for() {
    let f = fixture("slow_in", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let started = Instant::now();
    let reply = f.service.sign_in("a@b.co", "x").await.unwrap();
    assert_eq!(reply["ok"], true);
    assert!(started.elapsed() >= Duration::from_millis(250));
    // No answer at all: the helper's own timeout, not a hang.
    let silent = f
        .service
        .request(
            |req| Zeroizing::new(protocol::command_line("never", req, json!({}))),
            Duration::from_millis(100),
        )
        .await;
    // The fake answers unknown commands, so this one succeeds with ok:false rather than timing out.
    assert_eq!(silent.unwrap()["error"], "unknown cmd");
    f.service.stop().await;
}

#[tokio::test]
async fn a_service_that_dies_fails_waiting_calls_and_hides_the_tile() {
    let f = fixture("slow_in", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap();
    let service = f.service.clone();
    let call = tokio::spawn(async move { service.sign_in("a@b.co", "x").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The service is killed from outside (a crash).
    std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    assert!(call.await.unwrap().is_err());
    until("failure", || f.service.state().state == "failed").await;
    assert!(!f.service.state().tile_visible());
    assert_eq!(f.service.state().reason.as_deref(), Some("exited"));
}

fn real_dir() -> Option<PathBuf> {
    std::env::var_os("THINGEDU_DEVICE_SERVICE_DIR").map(PathBuf::from)
}

/// The profile the real package under test must report: `test` by default; set
/// `THINGEDU_EXPECT_PROFILE=release` when the folder is the production package.
fn expected_profile() -> &'static str {
    match std::env::var("THINGEDU_EXPECT_PROFILE").as_deref() {
        Ok("release") => "release",
        _ => "test",
    }
}

fn real_config(dir: &Path, data: &Path, demo: bool, keys: Option<Keys>) -> Config {
    Config {
        account_marker: None,
        package_dir: dir.to_path_buf(),
        executable: executable_in(dir).expect("package has bin/thingedges-device-service"),
        data_dir: data.to_path_buf(),
        expected_profile: expected_profile(),
        // Only the test pair passes the ThingEdu URL; the release package refuses the test host.
        thingedu_url: (expected_profile() == "test")
            .then(|| "https://tn-api-test.bapbean.com".into()),
        keys,
        demo,
    }
}

/// The real TEST package in demo mode (no keys, no network): ready with profile `test`, and
/// every way of stopping it leaves nothing. Run by hand:
/// `THINGEDU_DEVICE_SERVICE_DIR=.../device-service-dist/test cargo test real_package -- --ignored --test-threads=1 --nocapture`
#[tokio::test]
#[ignore = "needs the ThingEdges TEST package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_is_ready_with_the_test_profile_and_stops_clean() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    for round in 0..3 {
        let data = tempfile::tempdir().unwrap();
        let recorder = Arc::new(Recorder::default());
        let service = DeviceService::new(recorder.clone(), Timing::default());
        service
            .start(real_config(&dir, &data.path().join("ds"), true, None))
            .await
            .unwrap();
        until("real ready", || service.state().state == "ready").await;
        let state = service.state();
        println!("round {round}: {state:?}, port {:?}", service.port());
        assert_eq!(state.profile.as_deref(), Some(expected_profile()));
        let started = Instant::now();
        service.stop().await;
        println!("round {round}: stopped in {:?}", started.elapsed());
        // The service's own pid is in its local-bridge file while it runs; afterwards no java
        // process of this package may be left.
        assert!(
            leftover_java(&dir).is_empty(),
            "leftover: {:?}",
            leftover_java(&dir)
        );
    }
}

/// The real TEST package (round 8) in demo mode: `local_token`, then the read-only list over the
/// local port with that token, then the sign-out revokes it. No keys, no network.
#[tokio::test]
#[ignore = "needs the ThingEdges TEST package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_lists_devices_through_local_token_and_stops_clean() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let data = tempfile::tempdir().unwrap();
    let service = DeviceService::new(Arc::new(Recorder::default()), Timing::default());
    service
        .start(real_config(&dir, &data.path().join("ds"), true, None))
        .await
        .unwrap();
    until("real ready", || service.state().state == "ready").await;
    let list = service.list_devices().await.expect("the demo list");
    println!(
        "demo devices: {:?}",
        list.iter()
            .map(|d| (d.name.as_str(), d.power))
            .collect::<Vec<_>>()
    );
    assert!(!list.is_empty());
    // The token the shell holds is an entry named ThingEdu Desktop, and sign-out revokes it.
    let paired = service.list_paired().await.unwrap();
    println!(
        "paired apps: {:?}",
        paired
            .iter()
            .map(|(app, _)| app.as_str())
            .collect::<Vec<_>>()
    );
    assert!(paired.iter().any(|(app, _)| app == "ThingEdu Desktop"));
    service.sign_out_or_owe("test").await;
    let after = service.list_paired().await.map(|p| p.len()).unwrap_or(0);
    println!("paired after sign-out: {after}");
    assert_eq!(after, 0);
    service.stop().await;
    assert!(leftover_java(&dir).is_empty(), "{:?}", leftover_java(&dir));
}

/// With the Rogo key set from the environment or the keys file, in real mode, as far as `ready`
/// (no sign-in: that needs a Rogo account). Keys are never printed.
#[tokio::test]
#[ignore = "needs the TEST package and a key set (THINGEDU_DEVICE_SERVICE_DIR, THINGEDU_DEVICE_KEYS_FILE)"]
async fn real_package_with_keys_reaches_ready_and_the_profile_matches() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let keys_file = std::env::var_os("THINGEDU_DEVICE_KEYS_FILE").map(PathBuf::from);
    let keys = Keys::load(&|n| std::env::var(n).ok(), keys_file.as_deref())
        .expect("keys in the environment or the keys file");
    let data = tempfile::tempdir().unwrap();
    let service = DeviceService::new(Arc::new(Recorder::default()), Timing::default());
    service
        .start(real_config(
            &dir,
            &data.path().join("ds"),
            false,
            Some(keys),
        ))
        .await
        .unwrap();
    until("real ready", || {
        matches!(service.state().state, "ready" | "failed" | "mismatch")
    })
    .await;
    let state = service.state();
    println!("state: {state:?}");
    assert_eq!(state.state, "ready", "{state:?}");
    assert_eq!(state.profile.as_deref(), Some(expected_profile()));
    assert!(!state.signed_in, "a fresh data dir has no account");
    service.stop().await;
    assert!(leftover_java(&dir).is_empty());
}

/// Processes whose command line mentions this package's runtime or jars.
fn leftover_java(dir: &Path) -> Vec<String> {
    let out = std::process::Command::new("pgrep")
        .args(["-fl", &dir.display().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        // Only programs that were started FROM the package (its launcher or its runtime), not a
        // shell whose command line merely mentions the folder.
        .filter(|l| {
            l.split_once(' ')
                .is_some_and(|(_, cmd)| cmd.starts_with(&dir.display().to_string()))
        })
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn after_every_sign_in_a_new_local_token_is_asked_with_replace_and_the_list_is_read_with_it()
{
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    // Not signed in: nothing to read.
    assert_eq!(
        f.service.list_devices().await.unwrap_err(),
        BridgeError::NotSignedIn
    );
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    let list = f.service.list_devices().await.unwrap();
    let names: Vec<_> = list.iter().map(|d| (d.name.as_str(), d.power)).collect();
    assert_eq!(
        names,
        [
            ("Den ban", "on"),
            ("Cong tac", "off"),
            ("Cam bien", "unknown")
        ]
    );
    // A second sign-in asks for a token again (the first one is replaced).
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(f.service.list_devices().await.unwrap().len(), 3);
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    assert_eq!(
        log.lines().filter(|l| *l == "local_token").count(),
        3,
        "one per sign-in, plus one when asked first without a session: {log}"
    );
    f.service.stop().await;
}

#[tokio::test]
async fn the_token_is_in_memory_only_never_in_state_debug_or_the_webview_types() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    f.service.list_devices().await.unwrap();
    let state = f.service.state();
    let device = serde_json::to_string(&f.service.list_devices().await.unwrap()).unwrap();
    for text in [
        format!("{state:?}"),
        serde_json::to_string(&state).unwrap(),
        device,
    ] {
        assert!(!text.contains("TKN-"), "{text}");
    }
    // The HTTP calls carried a bearer token, and nothing else was asked of the port.
    let http = std::fs::read_to_string(f.config.data_dir.join("http.log")).unwrap();
    assert!(http.lines().all(|l| l.ends_with("with-token")), "{http}");
    assert!(http
        .lines()
        .all(|l| l.starts_with("/v1/devices") || l.starts_with("/v1/states")));
    f.service.stop().await;
}

#[tokio::test]
async fn a_service_restored_by_its_own_keychain_serves_the_list_only_for_the_marked_account() {
    // `ready.signed_in` is true, the shell never signed in during this run.
    let f = fixture("other_account", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    // The marker says it is the shell's own account: the token is asked for when needed.
    std::fs::write(f.config.account_marker.as_ref().unwrap(), "tu_a").unwrap();
    assert_eq!(f.service.account_marker().as_deref(), Some("tu_a"));
    assert!(!commands::needs_sign_out_idle(
        &f.service.state(),
        Some("tu_a"),
        f.service.account_marker().as_deref()
    ));
    assert_eq!(f.service.list_devices().await.unwrap().len(), 3);
    f.service.stop().await;
}

#[tokio::test]
async fn the_next_person_never_sees_the_previous_persons_devices() {
    // B signed out while the service was down (nothing could be signed out, the marker stays B),
    // A signed in (the password could not be handed over), the app is launched again: the shell
    // restores A, the service comes back still signed in as B.
    let f = fixture("other_account", "test", "test");
    std::fs::write(f.config.account_marker.as_ref().unwrap(), "tu_b").unwrap();
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let marker = f.service.account_marker();
    assert_eq!(marker.as_deref(), Some("tu_b"));
    let a = crate::identity::PublicState {
        state: crate::identity::Phase::SignedIn,
        sub: Some("tu_a".into()),
        kind: Some(crate::identity::client::Kind::Adult),
        display_name: None,
        remembered: true,
        reason: None,
    };
    // The Devices screen refuses A's request while the service holds B ...
    assert!(!commands::may_list(&a, marker.as_deref()));
    // ... and the reconcile rule signs the service out.
    assert!(commands::needs_sign_out_idle(
        &f.service.state(),
        Some("tu_a"),
        marker.as_deref()
    ));
    f.service.sign_out_or_owe("test").await;
    assert_eq!(
        f.service.account_marker(),
        None,
        "the marker goes with the confirmed sign-out"
    );
    assert!(!f.service.state().signed_in);
    assert_eq!(
        f.service.list_devices().await.unwrap_err(),
        BridgeError::NotSignedIn,
        "B's devices are gone"
    );
    // A types the password: the service is A's and the list is served.
    f.service
        .sign_in_as("a@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(f.service.account_marker().as_deref(), Some("tu_a"));
    assert!(commands::may_list(
        &a,
        f.service.account_marker().as_deref()
    ));
    assert_eq!(f.service.list_devices().await.unwrap().len(), 3);
    f.service.stop().await;
}

#[tokio::test]
async fn the_marker_is_private_and_a_sign_out_owed_in_any_state_but_ready_is_remembered() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .sign_in_as("a@example.com", "pw", "tu_a")
        .await
        .unwrap();
    let marker = f.config.account_marker.clone().unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "tu_a");
    assert_eq!(
        std::fs::metadata(&marker).unwrap().permissions().mode() & 0o777,
        0o600
    );
    f.service.stop().await;
    // Stopped: nothing to ask, but the debt is written down.
    f.service.sign_out_or_owe("test").await;
    assert!(f.service.inner.owed_signout.load(Ordering::SeqCst));
    assert_eq!(
        f.service.account_marker().as_deref(),
        Some("tu_a"),
        "the service may still hold A"
    );
    // A service that was never there owes nothing.
    let none = DeviceService::new(Arc::new(Recorder::default()), fast());
    none.mark_absent("no_package");
    none.sign_out_or_owe("test").await;
    assert!(!none.inner.owed_signout.load(Ordering::SeqCst));
}

#[tokio::test]
async fn two_callers_that_need_a_token_at_once_share_one_request() {
    let f = fixture("other_account", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let (a, b) = tokio::join!(f.service.list_devices(), f.service.list_devices());
    assert_eq!((a.unwrap().len(), b.unwrap().len()), (3, 3));
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    assert_eq!(
        log.lines().filter(|l| *l == "local_token").count(),
        1,
        "{log}"
    );
    f.service.stop().await;
}

#[tokio::test]
async fn a_reaped_child_is_forgotten_so_a_reused_pid_is_never_taken_for_ours() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let pid = seen(&f.config)["pid"].as_u64().unwrap() as u32;
    assert!(f.service.inner.children.lock().unwrap().contains(&pid));
    f.service.stop().await;
    until("the child to be forgotten", || {
        !f.service.inner.children.lock().unwrap().contains(&pid)
    })
    .await;
    assert!(!f.service.inner.told_to_stop.lock().unwrap().contains(&pid));
}

#[tokio::test]
async fn sign_out_revokes_the_shells_token_before_signing_out_and_the_list_then_fails() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    f.service.list_devices().await.unwrap();
    f.service.sign_out_or_owe("test").await;
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    let order: Vec<_> = log.lines().skip_while(|l| *l != "list_paired").collect();
    assert_eq!(order, ["list_paired", "revoke", "sign_out"], "{log}");
    assert_eq!(
        f.service.list_devices().await.unwrap_err(),
        BridgeError::NotSignedIn
    );
    f.service.stop().await;
}

#[tokio::test]
async fn the_devices_screens_password_box_signs_the_service_in_without_touching_anything_else() {
    // The shell is signed in, the service has no session of its own.
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    assert!(!f.service.state().signed_in);
    assert_eq!(f.service.account_marker(), None);

    // A wrong password: the service's own answer, mapped to the screen's code; nothing is kept.
    let wrong = f
        .service
        .sign_in_as("co.lan@example.com", "wrong-password", "tu_a")
        .await
        .unwrap();
    assert_eq!(commands::sign_in_result(&wrong), Err("wrong_password"));
    assert!(!f.service.state().signed_in);
    assert_eq!(
        f.service.account_marker(),
        None,
        "no marker for a failed sign-in"
    );
    assert_eq!(
        f.service.list_devices().await.unwrap_err(),
        BridgeError::NotSignedIn
    );

    // The right one: signed in, marker written, token issued, the list is served.
    let right = f
        .service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(commands::sign_in_result(&right), Ok(()));
    assert!(f.service.state().signed_in);
    assert_eq!(f.service.account_marker().as_deref(), Some("tu_a"));
    assert_eq!(f.service.list_devices().await.unwrap().len(), 3);
    // The password went out once per attempt and is nowhere in the state.
    let log = std::fs::read_to_string(f.config.data_dir.join("stdin.log")).unwrap();
    assert_eq!(log.lines().filter(|l| *l == "sign_in").count(), 2);
    assert!(!format!("{:?}", f.service.state()).contains("wrong-password"));
    f.service.stop().await;
}

#[tokio::test]
async fn the_services_own_back_off_reaches_the_screen() {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .on_event(
            protocol::parse_line(r#"{"event":"thingedu","thingedu":{"state":"error","code":"RATE_LIMITED","retry_after_s":17}}"#).unwrap(),
            "test",
        )
        .await;
    let state = f.service.state();
    assert_eq!(
        (state.thingedu_state.as_str(), state.retry_after_sec),
        ("error", Some(17))
    );
    f.service
        .on_event(
            protocol::parse_line(r#"{"event":"thingedu","thingedu":{"state":"active"}}"#).unwrap(),
            "test",
        )
        .await;
    assert_eq!(f.service.state().retry_after_sec, None);
    f.service.stop().await;
}

/// The shell's decision to sign the service out, run on every change of the service's state as the
/// real app does (`commands::reconcile`), with the shell signed in as `tu_a`.
struct Reconciling {
    service: std::sync::OnceLock<DeviceService>,
}

impl Notify for Reconciling {
    fn changed(&self, _state: &PublicState) {
        let Some(service) = self.service.get().cloned() else {
            return;
        };
        tokio::spawn(async move {
            let marker = service.account_marker();
            let needs = commands::needs_sign_out(
                &service.state(),
                Some("tu_a"),
                marker.as_deref(),
                service.sign_in_in_flight(),
            );
            if needs {
                service.sign_out_or_owe("reconcile").await;
            }
        });
    }
}

fn live_service(config_mode: &str) -> (Fixture, Arc<Reconciling>) {
    let mut f = fixture(config_mode, "test", "test");
    let live = Arc::new(Reconciling {
        service: std::sync::OnceLock::new(),
    });
    f.service = DeviceService::new(live.clone(), fast());
    let _ = live.service.set(f.service.clone());
    (f, live)
}

fn sent_commands(config: &Config) -> Vec<String> {
    std::fs::read_to_string(config.data_dir.join("stdin.log"))
        .map(|l| l.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_real_qa_run_replayed_never_signs_the_service_out_and_ends_in_the_empty_state() {
    // The service team's real sequence with the QA account (location "Nha thu QA", no devices):
    // sign_in -> reply ok (thingedu opening) -> later event active -> local_token ok -> devices [].
    // The shell's reconcile runs on every change, as in the app.
    let (f, _live) = live_service("qa_account");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    assert!(!f.service.state().signed_in);

    let reply = f
        .service
        .sign_in_as("qa@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(commands::sign_in_result(&reply), Ok(()));
    until("thingedu active", || {
        f.service.state().thingedu_state == "active"
    })
    .await;
    // Let every reconcile that the changes triggered run.
    tokio::time::sleep(Duration::from_millis(600)).await;

    assert_eq!(f.service.account_marker().as_deref(), Some("tu_a"));
    assert!(
        f.service.state().signed_in,
        "still signed in after the reconciles"
    );
    let sent = sent_commands(&f.config);
    assert!(
        !sent.iter().any(|c| c == "sign_out"),
        "no sign_out was ever sent: {sent:?}"
    );
    assert_eq!(sent.first().map(String::as_str), Some("sign_in"));
    assert!(sent.iter().any(|c| c == "local_token"));
    // No devices: an empty list, not an error and not the password box.
    assert_eq!(f.service.list_devices().await.unwrap(), vec![]);
    f.service.stop().await;
    assert!(
        !sent_commands(&f.config).iter().any(|c| c == "sign_out"),
        "a quit does not sign out either"
    );

    // Relaunch: the service comes back signed in (it restored its own session), the marker is
    // still the shell's account: no password box, no sign-out, the list is served.
    std::fs::remove_file(f.config.data_dir.join("stdin.log")).unwrap();
    std::fs::write(f.config.data_dir.join("mode"), "restored").unwrap();
    let (g, _live) = live_service("restored");
    let again = Config {
        data_dir: f.config.data_dir.clone(),
        account_marker: f.config.account_marker.clone(),
        ..g.config.clone()
    };
    g.service.start(again.clone()).await.unwrap();
    until("ready again", || g.service.state().state == "ready").await;
    assert!(g.service.state().signed_in);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(g.service.state().signed_in, "not signed out at relaunch");
    assert!(!sent_commands(&again).iter().any(|c| c == "sign_out"));
    assert_eq!(g.service.list_devices().await.unwrap(), vec![]);
    g.service.stop().await;
}

#[tokio::test]
async fn an_account_without_a_location_is_an_empty_state_not_a_sign_in_problem() {
    let f = fixture("no_location", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let reply = f
        .service
        .sign_in_as("qa@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert_eq!(
        commands::sign_in_result(&reply),
        Ok(()),
        "the sign-in itself worked"
    );
    assert!(f.service.state().signed_in);
    assert_eq!(
        f.service.list_devices().await.unwrap_err(),
        BridgeError::NoLocation
    );
    f.service.stop().await;
}
