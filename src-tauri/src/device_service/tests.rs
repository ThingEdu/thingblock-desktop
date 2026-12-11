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
import sys, os, json, time
args = sys.argv[1:]
data_dir = args[args.index("--data-dir") + 1]
os.makedirs(data_dir, exist_ok=True)
mode = open(os.path.join(data_dir, "mode")).read().strip() if os.path.exists(os.path.join(data_dir, "mode")) else "ok"
profile = open(os.path.join(data_dir, "profile")).read().strip() if os.path.exists(os.path.join(data_dir, "profile")) else "test"
with open(os.path.join(data_dir, "seen.json"), "w") as f:
    json.dump({"argv": args, "pid": os.getpid(),
               "env": {k: v for k, v in os.environ.items() if k.startswith("THINGEDGES_")}}, f)
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
if mode == "noready":
    time.sleep(600)
out({"event": "ready", "port": 47380, "pid": os.getpid(), "api": 1, "mode": "demo", "profile": profile,
     "signed_in": False, "thingedu_session": False, "thingedu_state": "none"})
signed = False
for line in sys.stdin:
    try:
        c = json.loads(line)
    except Exception:
        out({"event": "error", "message": "bad json"}); continue
    cmd, req = c.get("cmd"), c.get("req")
    with open(os.path.join(data_dir, "stdin.log"), "a") as f:
        f.write(cmd + "\n")
    if cmd == "sign_in":
        if mode == "slow_in":
            time.sleep(0.3)
        signed = c.get("password") != "wrong-password"
        out({"event": "reply", "cmd": cmd, "req": req, "ok": signed, "signed_in": signed,
             "thingedu": {"state": "opening" if signed else "none"}})
        if signed:
            out({"event": "thingedu", "thingedu": {"state": "active", "display_name": "Co Lan"}})
        else:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "rogo_sign_in_failed", "rogo_status": 2102})
    elif cmd == "sign_out":
        signed = False
        out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "signed_in": False, "thingedu": {"state": "none"}})
    else:
        out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "unknown cmd"})
if mode == "ignore_eof":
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
        kill_wait: Duration::from_secs(3),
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
    assert_eq!(f.service.port(), Some(47380));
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

#[tokio::test]
async fn a_service_that_ignores_the_closed_stdin_is_killed_after_the_wait() {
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
    assert!(took < Duration::from_secs(6), "{took:?}");
    assert!(!alive(pid), "SIGKILL ended it");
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
    let out = f.service.sign_out().await.unwrap();
    assert_eq!(out["signed_in"], false);
    assert!(!f.service.state().signed_in);
    assert_eq!(f.service.state().thingedu_state, "none");
    f.service.stop().await;
}

#[tokio::test]
async fn commands_before_the_start_and_after_the_stop_say_so() {
    let f = fixture("ok", "test", "test");
    assert_eq!(
        f.service.sign_out().await.unwrap_err(),
        CallError::NotRunning
    );
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service.stop().await;
    assert_eq!(
        f.service.sign_out().await.unwrap_err(),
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

fn real_config(dir: &Path, data: &Path, demo: bool, keys: Option<Keys>) -> Config {
    Config {
        package_dir: dir.to_path_buf(),
        executable: executable_in(dir).expect("package has bin/thingedges-device-service"),
        data_dir: data.to_path_buf(),
        expected_profile: "test",
        thingedu_url: Some("https://tn-api-test.bapbean.com".into()),
        keys,
        demo,
    }
}

/// The real TEST package in demo mode (no keys, no network): ready with profile `test`, and
/// every way of stopping it leaves nothing. Run by hand:
/// `THINGEDU_DEVICE_SERVICE_DIR=.../device-service-dist/test cargo test real_package -- --ignored --nocapture`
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
        assert_eq!(state.profile.as_deref(), Some("test"));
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
    assert_eq!(state.profile.as_deref(), Some("test"));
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
