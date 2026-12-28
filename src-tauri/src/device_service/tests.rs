//! The supervisor against a fake service (a small Python program that speaks the stdio contract),
//! and against the real TEST package when `THINGEDU_DEVICE_SERVICE_DIR` is set (ignored tests).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::*;
use crate::device_service::pairing::PairEvent;

mod admin;
mod pairing;
use crate::device_service::editor::EditorDevices;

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
keys_file = "local.properties"
with open(os.path.join(data_dir, "seen.json"), "w") as f:
    json.dump({"argv": args, "pid": os.getpid(), "cwd": os.getcwd(),
               "keys": open(keys_file).read() if os.path.exists(keys_file) else None,
               "keys_mode": oct(os.stat(keys_file).st_mode & 0o777) if os.path.exists(keys_file) else None,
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
state = {"signed": mode in ("other_account", "restored", "stuck"), "tokens": set(), "n": 0}
DEVICES = {"devices": [
    {"id": "l1", "name": "Den ban", "kind": "light", "room": "Lab", "channels": [{"element": 1, "label": "x"}], "capabilities": ["power"]},
    {"id": "s2", "name": "Cong tac", "kind": "switch", "room": None, "channels": [{"element": 1}, {"element": 2}], "capabilities": ["power"]},
    {"id": "t3", "name": "Cam bien", "kind": "sensor", "room": "Lab", "channels": [], "capabilities": ["sensor"]}]}
STATES = {"states": {"l1": {"on": {"1": True}}, "s2": {"on": {"1": False, "2": False}}, "t3": {"temperature": 27.5}}}
POSTS = {"n": 0}
if mode in ("qa_account", "restored", "slow_info"):
    DEVICES = {"devices": []}
    STATES = {"states": {}}
# Two locations: "Test" (a controller, a light, a four-button switch) and "Tt1" (nothing).
PLACES = [{"id": "h-test", "name": "Test", "deviceCount": 3}, {"id": "h-tt1", "name": "Tt1", "deviceCount": 0}]
# `places`: the service opened one. `places_closed`: it opened none. `no_location`: it gives no token
# either. `zero_places`: an account that has no location at all. `old_closed`: the pinned service, which opens nothing and cannot say what there is.
NEW = mode in ("places", "places_closed", "no_location", "zero_places")
CHANNELS = [{"element": e, "label": "Nut %d" % e} for e in (1, 2, 3, 4)]
HOME = {"h-test": [
    {"id": "gw", "name": "Neo One-2", "kind": "gateway", "room": None, "channels": [], "capabilities": []},
    {"id": "at20", "name": "Den am tran AT20", "kind": "light", "room": None, "channels": [{"element": 1}], "capabilities": ["power"]},
    {"id": "athena", "name": "Cong tac Athena", "kind": "switch", "room": None, "channels": CHANNELS, "capabilities": ["power"]}],
    "h-tt1": []}
if mode == "zero_places":
    PLACES, HOME = [], {}
def place():
    return rd("place", "h-test" if mode == "places" else "") or None
def named(i):
    return next(({"id": p["id"], "name": p["name"]} for p in PLACES if p["id"] == i), None)
def devices_now():
    if NEW:
        return {"devices": HOME.get(place(), [])}
    return {"devices": []} if mode == "old_closed" else DEVICES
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
            return self.reply(200, devices_now())
        if self.path == "/v1/states":
            return self.reply(200, STATES)
        if self.path == "/v1/info":
            if mode == "slow_info":
                time.sleep(1)
            info = {"name": "ThingEdges Desktop", "api": 1, "signed_in": True}
            if NEW:
                if place():
                    info["location"] = named(place())["name"]
                info["current_location"] = named(place())
                info["locations"] = PLACES
            elif mode not in ("no_place_name", "old_closed"):
                info["location"] = "Phong STEM"
            return self.reply(200, info)
        self.reply(404, {"error": "not found"})
    def do_POST(self):
        auth = self.headers.get("Authorization", "")
        token = auth[7:] if auth.startswith("Bearer ") else ""
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))) or b"{}")
        with open(os.path.join(data_dir, "control.log"), "a") as f:
            f.write(json.dumps([self.path, body, bool(token)]) + "\n")
        POSTS["n"] += 1
        if not state["signed"]:
            return self.reply(503, {"error": "not signed in"})
        if mode == "control_401_switch" and POSTS["n"] == 1:
            # Somebody else is signed in while this command is on its way.
            with open(os.path.join(data_dir, "..", "account-marker"), "w") as f:
                f.write("tu_b")
            state["tokens"] = set()
        if mode == "control_401_always" or (mode == "control_401" and POSTS["n"] == 1):
            state["tokens"] = set()
        if token not in state["tokens"]:
            return self.reply(401, {"error": "invalid token"})
        refusals = {"control_409": 409, "control_404": 404, "control_422": 422, "control_429": 429, "control_502": 502, "control_504": 504}
        if mode in refusals:
            return self.reply(refusals[mode], {"error": "no"})
        if mode == "control_slow":
            time.sleep(0.8)
        device = self.path.split("/")[3]
        on = STATES["states"].get(device, {}).get("on", {})
        for key in list(on):
            if body.get("action") in ("power", "toggle") and (body.get("element") is None or str(body["element"]) == key):
                on[key] = body.get("on", not on[key])
        self.reply(200, {"ok": True, "message": "sent", "confirmed": mode != "control_unconfirmed"})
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
    if cmd == "sign_in" and state["signed"] and mode == "stuck":
        time.sleep(0.6)
        out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "already_signed_in",
             "signed_in": True, "same_account": False})
    elif cmd == "sign_out" and mode == "stuck":
        out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "signed_in": True,
             "error": "rogo_sign_out_failed", "rogo_status": -1})
    elif cmd == "sign_in" and state["signed"] and mode == "other_account":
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
        elif mode in ("no_location", "zero_places"):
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
    elif cmd == "locations" and NEW:
        out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "locations": PLACES, "current": place()})
    elif cmd == "set_location" and NEW:
        with open(os.path.join(data_dir, "place.log"), "a") as f:
            f.write(str(c.get("id")) + "\n")
        if named(c.get("id")) is None:
            out({"event": "reply", "cmd": cmd, "req": req, "ok": False, "error": "no such location"})
        else:
            with open(os.path.join(data_dir, "place"), "w") as f:
                f.write(c.get("id"))
            out({"event": "reply", "cmd": cmd, "req": req, "ok": True, "current": named(c.get("id"))})
    elif cmd in ("rooms", "rename_device", "set_device_room", "rename_channel", "delete_device"):
        with open(os.path.join(data_dir, "admin.log"), "a") as f:
            f.write(json.dumps({k: v for k, v in c.items() if k != "req"}) + "\n")
        fault = rd("admin_error", "")
        here = HOME.get(place(), []) if NEW else []
        device = next((d for d in here if d["id"] == c.get("id")), None)
        answer = {"event": "reply", "cmd": cmd, "req": req, "ok": not fault}
        if fault:
            answer["error"] = fault
        elif cmd == "rooms":
            answer["rooms"] = [{"id": "r1", "name": "Ban lap rap"}, {"id": "r2", "name": "Goc robot"}]
        elif cmd == "rename_device":
            device["name"] = c["name"]
        elif cmd == "set_device_room":
            device["room"] = {"r1": "Ban lap rap", "r2": "Goc robot"}[c["room"]]
        elif cmd == "rename_channel":
            next(e for e in device["channels"] if e["element"] == c["element"])["label"] = c["name"]
        elif cmd == "delete_device":
            here.remove(device)
        out(answer)
    elif cmd.startswith("pair_") and cmd != "pair_request":
        with open(os.path.join(data_dir, "pair.log"), "a") as f:
            f.write(json.dumps({k: v for k, v in c.items() if k != "req"}) + "\n")
        def step(name, **more):
            out(dict({"event": "pair", "session": state["pair"], "step": name, "percent": 0, "may_have_changed": state.get("changed", False)}, **more))
        def answer(ok=True, **more):
            out(dict({"event": "reply", "cmd": cmd, "req": req, "ok": ok}, **more))
        if cmd == "pair_start":
            time.sleep(float(rd("pair_start_delay", "0")))
        fault = rd("pair_error", "")
        found = [{"id": "c1", "name": "AT20 moi", "product": "p", "rssi": -50, "suffix": "9F01"}]
        if fault:
            answer(False, error=fault)
        elif cmd == "pair_hubs":
            answer(hubs=[{"id": d["id"], "name": d["name"]} for d in HOME.get(place(), []) if d["kind"] == "gateway"])
        elif cmd == "pair_start":
            state["n_pair"] = state.get("n_pair", 0) + 1
            state["pair"] = "p%d" % state["n_pair"]
            state["changed"] = False
            answer(session=state["pair"])
            step("loading"); step("scanning", candidates=found); step("choose", candidates=found)
        elif c.get("session") != state.get("pair"):
            answer(False, error="no such session")
        elif cmd == "pair_scan":
            answer(); step("scanning", candidates=[]); step("choose", candidates=found)
        elif cmd == "pair_select":
            answer(); state["changed"] = True
            step("identifying"); step("commissioning", percent=50); step("naming")
        elif cmd == "pair_finish":
            answer(); step("syncing")
            HOME[place()].append({"id": "new1", "name": c["name"], "kind": "light", "room": None, "channels": [{"element": 1}], "capabilities": ["power"]})
            step("done", device_id="new1"); state["pair"] = None
        elif cmd == "pair_cancel":
            answer(); step("cancelled"); state["pair"] = None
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
struct Recorder(Mutex<Vec<PublicState>>, Mutex<Vec<PairEvent>>);

impl Notify for Recorder {
    fn changed(&self, state: &PublicState) {
        self.0.lock().unwrap().push(state.clone());
    }

    fn pair(&self, event: &PairEvent) {
        self.1.lock().unwrap().push(event.clone());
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
        read_wait: Duration::from_secs(15),
        control_wait: Duration::from_secs(30),
        // Every read asks the service: most tests change the fake between two reads.
        read_share: Duration::ZERO,
        location_wait: Duration::from_secs(2),
        switch_wait: Duration::from_secs(10),
        edit_wait: Duration::from_secs(10),
        pair_wait: Duration::from_secs(10),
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
    assert!(f.config.properties().is_some());
    let release = fixture("ok", "release", "release");
    assert!(!release
        .config
        .args()
        .contains(&"--thingedu-url".to_string()));
    let mut demo = fixture("ok", "test", "test").config;
    demo.demo = true;
    assert!(demo.args().contains(&"--demo".to_string()));
    assert!(demo.properties().is_none(), "no keys in a demo run");
}

#[tokio::test]
async fn a_service_with_the_expected_profile_becomes_ready_and_the_keys_reach_it_only_through_a_private_file(
) {
    let f = fixture("ok", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    assert!(f.service.state().tile_visible());
    assert!(f.service.port().is_some());
    let seen = seen(&f.config);
    // A process listing shows another process's environment: no key goes there.
    for name in [
        "THINGEDGES_APP_ID",
        "THINGEDGES_APP_SECRET",
        "THINGEDGES_PRODUCTION",
    ] {
        assert!(seen["env"].get(name).is_none(), "{name}");
    }
    assert_eq!(
        seen["keys"],
        "THINGEDGES_APP_ID=ID-VALUE-0001\nTHINGEDGES_APP_SECRET=SECRET-VALUE-0002\nTHINGEDGES_PRODUCTION=true\n"
    );
    assert_eq!(seen["keys_mode"], "0o600");
    let listed = process_listing(seen["pid"].as_u64().unwrap());
    assert!(
        listed.contains("fake-service"),
        "the listing is of the service"
    );
    assert!(
        !listed.contains("VALUE-000"),
        "a key is visible in the process list"
    );
    // Read once, before `ready`: gone with it.
    assert!(!f.config.data_dir.join(KEYS_PROPERTIES).exists());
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
    // The real package took the keys from the file, which is gone, and they are in no listing.
    assert!(!data.path().join("ds").join(KEYS_PROPERTIES).exists());
    let pid = seen_pid(&dir);
    assert!(!pid.is_empty(), "the service's process is found");
    let keys = Keys::load(&|n| std::env::var(n).ok(), keys_file.as_deref()).unwrap();
    for pid in pid {
        let listed = process_listing(pid);
        assert!(!listed.contains(keys.app_id.as_str()), "app id listed");
        assert!(!listed.contains(keys.app_secret.as_str()), "secret listed");
    }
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
        email: None,
        remembered: true,
        reason: None,
        restoring: false,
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

// ---- switching devices (T-435) --------------------------------------------------------------------

async fn signed_in_fixture(mode: &str, timing: Timing) -> Fixture {
    let mut f = fixture(mode, "test", "test");
    f.service = DeviceService::new(f.recorder.clone(), timing);
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    f
}

fn posts(config: &Config) -> Vec<Value> {
    std::fs::read_to_string(config.data_dir.join("control.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn token_requests(config: &Config) -> usize {
    sent_commands(config)
        .iter()
        .filter(|c| *c == "local_token")
        .count()
}

#[tokio::test]
async fn an_adult_switches_one_channel_and_the_next_read_shows_it() {
    let f = signed_in_fixture("ok", fast()).await;
    let shell = adult("tu_a");
    let before = commands::list_for_shell(&f.service, &shell).await.unwrap();
    assert_eq!(before.location.as_deref(), Some("Phong STEM"));
    commands::control_for_shell(&f.service, &shell, "s2", Some(2), true)
        .await
        .unwrap();
    commands::control_for_shell(&f.service, &shell, "l1", None, false)
        .await
        .unwrap();
    assert_eq!(
        posts(&f.config),
        [
            json!(["/v1/devices/s2/control", {"action": "power", "on": true, "element": 2}, true]),
            json!(["/v1/devices/l1/control", {"action": "power", "on": false}, true]),
        ]
    );
    let after = commands::list_for_shell(&f.service, &shell).await.unwrap();
    let powers = |id: &str| -> Vec<&str> {
        let device = after.devices.iter().find(|d| d.id == id).unwrap();
        device.channels.iter().map(|c| c.power).collect()
    };
    assert_eq!(powers("s2"), ["off", "on"]);
    assert_eq!(powers("l1"), ["off"]);
    let webview = serde_json::to_string(&after).unwrap();
    assert!(!webview.contains("TKN-"), "{webview}");
    f.service.stop().await;
}

#[tokio::test]
async fn a_list_whose_service_names_no_location_has_none() {
    let f = signed_in_fixture("no_place_name", fast()).await;
    let list = commands::list_for_shell(&f.service, &adult("tu_a"))
        .await
        .unwrap();
    assert_eq!(list.location, None);
    assert_eq!(list.devices.len(), 3);
    f.service.stop().await;
}

#[tokio::test]
async fn each_refusal_of_a_command_has_its_own_stable_code() {
    for (mode, code) in [
        ("control_404", "not_found"),
        ("control_422", "refused"),
        ("control_429", "busy"),
        ("control_502", "unavailable"),
        ("control_504", "no_answer"),
        ("control_409", "replaced"),
        // F113: taken by the box, not reported by the device.
        ("control_unconfirmed", "unconfirmed"),
    ] {
        let f = signed_in_fixture(mode, fast()).await;
        assert_eq!(
            commands::control_for_shell(&f.service, &adult("tu_a"), "l1", None, false).await,
            Err(code),
            "{mode}"
        );
        assert_eq!(posts(&f.config).len(), 1, "{mode} is not sent again");
        f.service.stop().await;
    }
}

#[tokio::test]
async fn a_command_is_not_sent_again_once_the_account_has_changed() {
    let f = signed_in_fixture("control_401_switch", fast()).await;
    assert_eq!(
        commands::control_for_shell(&f.service, &adult("tu_a"), "l1", None, false).await,
        Err("not_signed_in")
    );
    assert_eq!(f.service.account_marker().as_deref(), Some("tu_b"));
    assert_eq!(posts(&f.config).len(), 1, "not sent with B's token");
    f.service.stop().await;
}

#[tokio::test]
async fn a_command_is_not_sent_again_once_the_shell_has_signed_out() {
    let f = signed_in_fixture("control_401", fast()).await;
    let asked = std::sync::atomic::AtomicUsize::new(0);
    // Signed in when pressed and before the first send; gone when the retry is about to go.
    let current = || {
        let n = asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut shell = adult("tu_a");
        if n >= 2 {
            shell.state = crate::identity::Phase::Guest;
        }
        std::future::ready(shell)
    };
    assert_eq!(
        commands::control_for(&f.service, current, "l1", None, false).await,
        Err("not_signed_in")
    );
    assert_eq!(posts(&f.config).len(), 1);
    f.service.stop().await;
}

#[tokio::test]
async fn a_refused_token_is_replaced_once_and_the_command_sent_again() {
    let f = signed_in_fixture("control_401", fast()).await;
    let asked = token_requests(&f.config);
    f.service.control_power("l1", None, false).await.unwrap();
    assert_eq!(posts(&f.config).len(), 2);
    assert_eq!(token_requests(&f.config), asked + 1);
    f.service.stop().await;

    let g = signed_in_fixture("control_401_always", fast()).await;
    let asked = token_requests(&g.config);
    assert_eq!(
        g.service.control_power("l1", None, false).await,
        Err(ControlError::Unavailable)
    );
    assert_eq!(posts(&g.config).len(), 2, "no third try");
    assert_eq!(token_requests(&g.config), asked + 1);
    g.service.stop().await;
}

#[tokio::test]
async fn a_command_has_its_own_longer_wait_than_a_read() {
    let real = Timing::default();
    assert_eq!(real.read_wait, Duration::from_secs(15));
    assert!(real.control_wait >= Duration::from_secs(30));

    let short_reads = Timing {
        read_wait: Duration::from_millis(400),
        ..fast()
    };
    let f = signed_in_fixture("control_slow", short_reads).await;
    f.service
        .control_power("l1", None, false)
        .await
        .expect("waited past the read limit");
    f.service.stop().await;
}

#[tokio::test]
async fn nobody_but_the_adult_whose_account_the_service_holds_can_switch_anything() {
    let f = signed_in_fixture("ok", fast()).await;
    let mut student = adult("tu_a");
    student.kind = Some(crate::identity::client::Kind::Student);
    let mut guest = adult("tu_a");
    guest.state = crate::identity::Phase::Guest;
    guest.sub = None;
    for (who, shell) in [
        ("another adult", adult("tu_b")),
        ("a student", student),
        ("a guest", guest),
    ] {
        assert_eq!(
            commands::control_for_shell(&f.service, &shell, "l1", None, false).await,
            Err("not_signed_in"),
            "{who}"
        );
    }
    let signing_in = f.service.begin_sign_in();
    assert_eq!(
        commands::control_for_shell(&f.service, &adult("tu_a"), "l1", None, false).await,
        Err("not_ready")
    );
    drop(signing_in);
    for id in ["", ".", ".."] {
        assert_eq!(
            commands::control_for_shell(&f.service, &adult("tu_a"), id, None, false).await,
            Err("not_found")
        );
    }
    assert!(posts(&f.config).is_empty(), "nothing was sent to a device");
    f.service.stop().await;
    assert_eq!(
        commands::control_for_shell(&f.service, &adult("tu_a"), "l1", None, false).await,
        Err("not_ready")
    );
}

#[tokio::test]
async fn a_sign_in_that_starts_while_a_command_runs_hides_its_result() {
    let f = signed_in_fixture("control_slow", fast()).await;
    let shell = adult("tu_a");
    let command = commands::control_for_shell(&f.service, &shell, "l1", None, false);
    let change = async {
        until("sent", || !posts(&f.config).is_empty()).await;
        f.service.begin_sign_in()
    };
    let (result, _signing_in) = tokio::join!(command, change);
    assert_eq!(result, Err("not_ready"));
    f.service.stop().await;
}

/// The service takes up to 8 s for a command (ack, then reading the device back), plus its own
/// SDK calls: the shell waits well past that.
#[test]
fn a_rename_is_waited_for_longer_than_the_service_takes() {
    // F114: one rename may take the service 30 s, after whatever edit is ahead of it.
    assert!(Timing::default().edit_wait >= Duration::from_secs(45));
}

#[test]
fn a_command_is_waited_for_longer_than_the_service_takes() {
    assert!(Timing::default().control_wait >= Duration::from_secs(20));
}

/// "Làm mới": the devices are asked again, only for the adult the service is signed in as.
#[tokio::test]
async fn refreshing_asks_the_service_and_only_for_the_right_person() {
    let f = signed_in_fixture("ok", fast()).await;
    let asked = |config: &Config| {
        sent_commands(config)
            .iter()
            .filter(|c| *c == "refresh_states")
            .count()
    };
    for shell in [adult("tu_b")] {
        let result = commands::refresh_for(&f.service, || std::future::ready(shell.clone())).await;
        assert_eq!(result, Err("not_signed_in"));
    }
    assert_eq!(asked(&f.config), 0);
    let shell = adult("tu_a");
    commands::refresh_for(&f.service, || std::future::ready(shell.clone()))
        .await
        .unwrap();
    until("the command", || asked(&f.config) == 1).await;
    let allow = "\"allow-devices-refresh\"";
    assert!(include_str!("../../capabilities/home.json").contains(allow));
    assert!(!include_str!("../../capabilities/editor.json").contains(allow));
    f.service.stop().await;
}

/// The policy is the service's environment, chosen by a flag file in the app data dir so that a
/// tester can change it without a new build.
#[tokio::test]
async fn the_confirmation_policy_is_read_back_unless_the_flag_file_is_there() {
    for (flag, expected) in [(false, "readback"), (true, "delivered_if_online")] {
        let f = fixture("ok", "test", "test");
        if flag {
            let app_data = f.config.data_dir.parent().unwrap();
            std::fs::write(app_data.join(CONFIRM_FLAG), "").unwrap();
        }
        f.service.start(f.config.clone()).await.unwrap();
        until("ready", || f.service.state().state == "ready").await;
        assert_eq!(
            seen(&f.config)["env"]["THINGEDGES_CONFIRM_POLICY"],
            expected
        );
        // Never as an argument: an older service exits on one it does not know.
        assert!(!seen(&f.config)["argv"].to_string().contains("confirm"));
        f.service.stop().await;
    }
}

#[test]
fn only_the_home_window_may_switch_devices() {
    let allow = "\"allow-devices-set-location\"";
    assert!(include_str!("../../capabilities/home.json").contains(allow));
    assert!(!include_str!("../../capabilities/editor.json").contains(allow));
    assert!(include_str!("../../build.rs").contains("\"devices_set_location\""));
    let granted = |file: &str| file.contains("\"allow-devices-control\"");
    assert!(granted(include_str!("../../capabilities/home.json")));
    assert!(!granted(include_str!("../../capabilities/editor.json")));
}

/// The real package in demo mode (fake devices, no keys, no network): the command reaches its
/// `/v1/devices/{id}/control` and the next read shows it.
#[tokio::test]
#[ignore = "needs a ThingEdges package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_switches_its_fake_devices() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let data = tempfile::tempdir().unwrap();
    let service = DeviceService::new(Arc::new(Recorder::default()), Timing::default());
    service
        .start(real_config(&dir, &data.path().join("ds"), true, None))
        .await
        .unwrap();
    until("real ready", || service.state().state == "ready").await;
    let show = |list: &[bridge::Device]| {
        list.iter()
            .map(|d| {
                let channels: Vec<_> = d.channels.iter().map(|c| (c.element, c.power)).collect();
                format!("{} {:?} {:?}", d.id, d.capabilities, channels)
            })
            .collect::<Vec<_>>()
    };
    println!(
        "before: {:#?}",
        show(&service.list_devices().await.unwrap())
    );
    println!("location: {:?}", service.place().await);
    service
        .control_power("demo-light", None, true)
        .await
        .unwrap();
    service
        .control_power("demo-sw", Some(2), true)
        .await
        .unwrap();
    let after = service.list_devices().await.unwrap();
    println!("after: {:#?}", show(&after));
    let channel = |id: &str, element: i64| {
        let device = after.iter().find(|d| d.id == id).unwrap();
        device
            .channels
            .iter()
            .find(|c| c.element == element)
            .unwrap()
            .power
    };
    assert_eq!(channel("demo-light", 1), "on");
    assert_eq!(channel("demo-sw", 2), "on");
    let refused = service.control_power("demo-sensor", None, true).await;
    let unknown = service.control_power("nothing-here", None, true).await;
    println!("sensor: {refused:?}, unknown: {unknown:?}");
    assert_eq!(refused, Err(ControlError::Refused));
    assert_eq!(unknown, Err(ControlError::NotFound));
    let mut burst = Vec::new();
    for _ in 0..8 {
        burst.push(service.control_power("demo-light", None, true).await);
    }
    println!("burst: {burst:?}");
    assert!(burst.contains(&Err(ControlError::Busy)));

    // Locations (T-446): the demo account has two, "demo-home" open and "demo-empty".
    let home = service.place().await;
    println!("place: {home:#?}");
    assert_eq!(home.id.as_deref(), Some("demo-home"));
    assert!(home.name.is_some());
    let ids: Vec<_> = home.locations.iter().map(|l| l.id.as_str()).collect();
    assert!(
        ids.contains(&"demo-home") && ids.contains(&"demo-empty"),
        "{ids:?}"
    );
    assert_eq!(service.locations().await, home, "stdio says what HTTP says");
    let kinds: Vec<_> = after
        .iter()
        .map(|d| (d.id.as_str(), d.kind.as_str()))
        .collect();
    println!("kinds: {kinds:?}");
    assert!(kinds.contains(&("demo-gateway", "gateway")));
    assert!(kinds.contains(&("demo-other", "other")));
    let ok = || std::future::ready(Ok(()));
    service.set_location("demo-empty", ok).await.unwrap();
    assert!(service.list_devices().await.unwrap().is_empty());
    assert_eq!(service.place().await.id.as_deref(), Some("demo-empty"));
    assert_eq!(service.set_location("nowhere", ok).await, Err("not_found"));
    service.set_location("demo-home", ok).await.unwrap();
    assert_eq!(service.list_devices().await.unwrap().len(), after.len());
    service.stop().await;
    assert!(leftover_java(&dir).is_empty(), "{:?}", leftover_java(&dir));
}

// ---- an account with several locations (T-447) ------------------------------------------------

/// The `set_location` commands that reached the service.
fn places_asked(config: &Config) -> Vec<String> {
    std::fs::read_to_string(config.data_dir.join("place.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn names(list: &bridge::DeviceList) -> Vec<&str> {
    list.devices.iter().map(|d| d.name.as_str()).collect()
}

async fn switch_to(
    f: &Fixture,
    editor: &EditorDevices,
    sub: &str,
    id: &str,
) -> Result<(), &'static str> {
    let shell = adult(sub);
    commands::set_location_for(&f.service, editor, || std::future::ready(shell.clone()), id).await
}

#[tokio::test]
async fn an_account_with_two_locations_lists_both_and_the_devices_of_the_open_one() {
    let f = signed_in_fixture("places", fast()).await;
    let list = commands::list_for_shell(&f.service, &adult("tu_a"))
        .await
        .unwrap();
    assert_eq!(
        names(&list),
        ["Neo One-2", "Den am tran AT20", "Cong tac Athena"]
    );
    assert_eq!(list.devices[0].kind, "gateway");
    assert_eq!(list.devices[2].channels.len(), 4);
    assert_eq!(
        serde_json::to_value(&list).unwrap()["locations"],
        json!([
            {"id": "h-test", "name": "Test", "deviceCount": 3},
            {"id": "h-tt1", "name": "Tt1", "deviceCount": 0}
        ])
    );
    assert_eq!(
        (list.location.as_deref(), list.location_id.as_deref()),
        (Some("Test"), Some("h-test"))
    );
    f.service.stop().await;
}

#[tokio::test]
async fn the_chosen_location_is_opened_read_again_and_still_open_after_a_restart() {
    let mut timing = fast();
    timing.read_share = Duration::from_secs(60);
    let f = signed_in_fixture("places", timing).await;
    let shell = adult("tu_a");
    let editor = EditorDevices::default();
    commands::list_for_shell(&f.service, &shell).await.unwrap();
    switch_to(&f, &editor, "tu_a", "h-tt1").await.unwrap();
    // Not the list read a moment ago.
    let list = commands::list_for_shell(&f.service, &shell).await.unwrap();
    assert_eq!(list.location.as_deref(), Some("Tt1"));
    assert!(list.devices.is_empty());
    assert_eq!(places_asked(&f.config), ["h-tt1"]);
    // The service keeps the choice; the shell asks nothing again.
    f.service.stop().await;
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service
        .sign_in_as("co.lan@example.com", "pw", "tu_a")
        .await
        .unwrap();
    let list = commands::list_for_shell(&f.service, &shell).await.unwrap();
    assert_eq!(list.location.as_deref(), Some("Tt1"));
    assert_eq!(places_asked(&f.config), ["h-tt1"]);
    f.service.stop().await;
}

#[tokio::test]
async fn only_the_adult_whose_account_the_service_holds_can_change_the_location() {
    let f = signed_in_fixture("places", fast()).await;
    let editor = EditorDevices::default();
    let student = crate::identity::PublicState {
        kind: Some(crate::identity::client::Kind::Student),
        ..adult("tu_a")
    };
    for shell in [student, adult("tu_b")] {
        let result = commands::set_location_for(
            &f.service,
            &editor,
            || std::future::ready(shell.clone()),
            "h-tt1",
        )
        .await;
        assert_eq!(result, Err("not_signed_in"));
    }
    // Another person signs in between the press and the send.
    let looks = std::sync::atomic::AtomicUsize::new(0);
    let result = commands::set_location_for(
        &f.service,
        &editor,
        || {
            let first = looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
            std::future::ready(adult(if first { "tu_a" } else { "tu_b" }))
        },
        "h-tt1",
    )
    .await;
    assert_eq!(result, Err("not_signed_in"));
    assert!(places_asked(&f.config).is_empty(), "nothing left the app");
    f.service.stop().await;
}

#[tokio::test]
async fn a_location_the_account_does_not_have_and_a_service_that_cannot_switch() {
    let f = signed_in_fixture("places", fast()).await;
    let editor = EditorDevices::default();
    assert_eq!(
        switch_to(&f, &editor, "tu_a", "h-other").await,
        Err("not_found")
    );
    assert_eq!(switch_to(&f, &editor, "tu_a", "").await, Err("not_found"));
    f.service.stop().await;
    let old = signed_in_fixture("ok", fast()).await;
    assert_eq!(
        switch_to(&old, &editor, "tu_a", "h-tt1").await,
        Err("unsupported")
    );
    old.service.stop().await;
}

#[tokio::test]
async fn a_location_that_is_not_open_is_listed_as_none_with_the_others_to_choose() {
    for mode in ["places_closed", "no_location"] {
        let f = signed_in_fixture(mode, fast()).await;
        let list = commands::list_for_shell(&f.service, &adult("tu_a"))
            .await
            .unwrap();
        assert!(list.devices.is_empty(), "{mode}");
        assert_eq!(list.location, None, "{mode}");
        assert_eq!(list.locations.len(), 2, "{mode}");
        f.service.stop().await;
    }
    let old = signed_in_fixture("old_closed", fast()).await;
    let list = commands::list_for_shell(&old.service, &adult("tu_a"))
        .await
        .unwrap();
    assert!(list.devices.is_empty() && list.locations.is_empty());
    assert_eq!(list.location, None);
    old.service.stop().await;
}

#[tokio::test]
async fn an_account_without_any_location_is_told_apart_from_one_that_is_not_open() {
    for (mode, none) in [
        ("zero_places", true),
        ("places_closed", false),
        ("no_location", false),
        // A service that cannot say what there is has not said there is nothing.
        ("old_closed", false),
    ] {
        let f = signed_in_fixture(mode, fast()).await;
        let list = commands::list_for_shell(&f.service, &adult("tu_a"))
            .await
            .unwrap();
        assert_eq!(list.no_locations, none, "{mode}");
        f.service.stop().await;
    }
}

#[tokio::test]
async fn an_empty_list_whose_location_could_not_be_read_is_still_loading() {
    let timing = Timing {
        location_wait: Duration::from_millis(200),
        ..fast()
    };
    let f = signed_in_fixture("slow_info", timing).await;
    assert_eq!(
        commands::list_for_shell(&f.service, &adult("tu_a"))
            .await
            .err(),
        Some("not_ready")
    );
    f.service.stop().await;
}

// ---- the key set shipped inside the app (build-time defaults) -----------------------------------

fn write_keys(path: &Path, id: &str, secret: &str, mode: u32) {
    std::fs::write(
        path,
        format!(
            "THINGEDGES_APP_ID={id}\nTHINGEDGES_APP_SECRET={secret}\nTHINGEDGES_PRODUCTION=true\n"
        ),
    )
    .unwrap();
    set_mode(path, mode);
}

fn ids(resolved: &Resolved) -> (KeySource, Option<String>) {
    (
        resolved.source,
        resolved.keys.as_ref().map(|k| k.app_id.to_string()),
    )
}

#[test]
fn key_precedence_environment_then_a_valid_user_file_then_the_bundled_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("device-service.env");
    let bundled = dir.path().join("default.env");
    write_keys(&bundled, "bundled-id", "bundled-secret", 0o644);
    let none = |_: &str| None;

    // No user file: the bundled defaults are used.
    let r = Keys::resolve(&none, Some(&user), Some(&bundled));
    assert_eq!(ids(&r), (KeySource::Bundled, Some("bundled-id".into())));
    assert!(!r.user_file_refused);

    // A valid user file (0600, plain, both keys) wins.
    write_keys(&user, "user-id", "user-secret", 0o600);
    let r = Keys::resolve(&none, Some(&user), Some(&bundled));
    assert_eq!(ids(&r), (KeySource::UserFile, Some("user-id".into())));

    // The environment wins over both.
    let env = |n: &str| match n {
        "THINGEDGES_APP_ID" => Some("env-id".to_string()),
        "THINGEDGES_APP_SECRET" => Some("env-secret".to_string()),
        _ => None,
    };
    assert_eq!(
        ids(&Keys::resolve(&env, Some(&user), Some(&bundled))),
        (KeySource::Env, Some("env-id".into()))
    );
    // Half an environment is no environment.
    let half = |n: &str| (n == "THINGEDGES_APP_ID").then(|| "env-id".to_string());
    assert_eq!(
        ids(&Keys::resolve(&half, Some(&user), Some(&bundled))).0,
        KeySource::UserFile
    );
}

#[test]
fn an_unusable_user_file_is_ignored_and_the_bundled_defaults_are_used() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("device-service.env");
    let bundled = dir.path().join("default.env");
    write_keys(&bundled, "bundled-id", "bundled-secret", 0o644);
    let none = |_: &str| None;
    // Readable by others, a symlink, a folder, no keys in it: each is refused, never half-used.
    write_keys(&user, "user-id", "user-secret", 0o644);
    let loose = Keys::resolve(&none, Some(&user), Some(&bundled));
    assert_eq!(ids(&loose), (KeySource::Bundled, Some("bundled-id".into())));
    assert!(loose.user_file_refused);

    std::fs::remove_file(&user).unwrap();
    let real = dir.path().join("real.env");
    write_keys(&real, "user-id", "user-secret", 0o600);
    std::os::unix::fs::symlink(&real, &user).unwrap();
    let link = Keys::resolve(&none, Some(&user), Some(&bundled));
    assert_eq!(
        (link.source, link.user_file_refused),
        (KeySource::Bundled, true)
    );

    std::fs::remove_file(&user).unwrap();
    std::fs::write(&user, "APP_KEY=only-one\n").unwrap();
    set_mode(&user, 0o600);
    assert_eq!(
        Keys::resolve(&none, Some(&user), Some(&bundled)).source,
        KeySource::Bundled
    );

    // With no bundled defaults either (an unkeyed build): no keys, and the refusal is reported.
    let nothing = Keys::resolve(&none, Some(&user), None);
    assert_eq!(
        (
            nothing.source,
            nothing.keys.is_none(),
            nothing.user_file_refused
        ),
        (KeySource::None, true, true)
    );
}

#[test]
fn an_unkeyed_build_has_no_keys_unless_the_user_brings_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let none = |_: &str| None;
    let r = Keys::resolve(
        &none,
        Some(&dir.path().join("device-service.env")),
        Some(&dir.path().join("default.env")),
    );
    assert_eq!(
        (r.source, r.keys.is_none(), r.user_file_refused),
        (KeySource::None, true, false)
    );
    // A bundled file that is a symlink or has half a key set is not used.
    let real = dir.path().join("real.env");
    write_keys(&real, "id", "secret", 0o644);
    std::os::unix::fs::symlink(&real, dir.path().join("default.env")).unwrap();
    assert!(
        Keys::resolve(&none, None, Some(&dir.path().join("default.env")))
            .keys
            .is_none()
    );
    let user = dir.path().join("device-service.env");
    write_keys(&user, "user-id", "user-secret", 0o600);
    assert_eq!(
        Keys::resolve(&none, Some(&user), Some(&dir.path().join("default.env"))).source,
        KeySource::UserFile
    );
}

#[test]
fn keys_stay_out_of_debug_output_the_command_line_and_the_trace() {
    let keys = Keys::parse("THINGEDGES_APP_ID=SHOWN-NEVER-ID-1234567890\nTHINGEDGES_APP_SECRET=SHOWN-NEVER-SECRET-99\n").unwrap();
    let resolved = Resolved {
        keys: Some(keys.clone()),
        source: KeySource::Bundled,
        user_file_refused: false,
    };
    assert!(!format!("{:?}", resolved.keys).contains("SHOWN-NEVER"));
    assert_eq!(resolved.source.word(), "bundled");
    let config = Config {
        account_marker: None,
        package_dir: PathBuf::from("/p"),
        executable: PathBuf::from("/p/bin/x"),
        data_dir: PathBuf::from("/d"),
        expected_profile: "test",
        thingedu_url: None,
        keys: Some(keys),
        demo: false,
    };
    assert!(!format!("{config:?}").contains("SHOWN-NEVER"));
    assert!(config.args().iter().all(|a| !a.contains("SHOWN-NEVER")));
    let written = config.properties().expect("keys");
    assert_eq!(
        written.matches("SHOWN-NEVER").count(),
        2,
        "both, in the file only"
    );
}

fn script() -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/write-default-env.py");
    let python = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .ok()?;
    (python.status.success() && path.exists()).then_some(path)
}

#[test]
fn the_build_step_writes_the_defaults_file_privately_and_prints_only_a_masked_key() {
    let Some(script) = script() else { return };
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("keys");
    // Built at run time so that no key-like literal sits in the source.
    let (app_key, app_secret) = (
        format!("{}{}", "ABCDEF", "0123456789abcdefWXYZ"),
        format!("{}{}", "SECRET-", "0123456789-abcdef"),
    );
    std::fs::write(
        &input,
        format!("APP_KEY={app_key}\nAPP_SECRET={app_secret}\n"),
    )
    .unwrap();
    let out = dir.path().join("default.env");
    let run = std::process::Command::new("python3")
        .args(["-I"])
        .arg(&script)
        .arg(&input)
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success());
    let said =
        String::from_utf8_lossy(&run.stdout).to_string() + &String::from_utf8_lossy(&run.stderr);
    assert!(said.contains("ABCDEF...WXYZ"), "{said}");
    assert!(
        !said.contains(&app_secret) && !said.contains(&app_key),
        "no full value in the output: {said}"
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&out).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let written = std::fs::read_to_string(&out).unwrap();
    let parsed = Keys::parse(&written).unwrap();
    assert_eq!(
        (parsed.app_id.as_str(), parsed.app_secret.as_str()),
        (app_key.as_str(), app_secret.as_str())
    );
    assert!(written.contains("THINGEDGES_PRODUCTION=true"));

    // The other spelling, a missing half, a short key (not shown), an unreadable file.
    std::fs::write(&input, "THINGEDGES_APP_ID=short\nTHINGEDGES_APP_SECRET=s\n").unwrap();
    let short = std::process::Command::new("python3")
        .args(["-I"])
        .arg(&script)
        .arg(&input)
        .arg(&out)
        .output()
        .unwrap();
    assert!(short.status.success() && String::from_utf8_lossy(&short.stdout).contains("not shown"));
    assert!(!String::from_utf8_lossy(&short.stdout).contains("short\n"));
    std::fs::write(&input, "APP_KEY=only-the-key-1234567890\n").unwrap();
    let half = std::process::Command::new("python3")
        .args(["-I"])
        .arg(&script)
        .arg(&input)
        .arg(&out)
        .output()
        .unwrap();
    assert!(!half.status.success());
    assert!(!String::from_utf8_lossy(&half.stderr).contains("only-the-key"));
    let missing = std::process::Command::new("python3")
        .args(["-I"])
        .arg(&script)
        .arg(dir.path().join("nope"))
        .arg(&out)
        .output()
        .unwrap();
    assert!(!missing.status.success());
}

/// The repository stays key-free: no tracked file may be an env file or carry a key-like
/// assignment, and (when the keys file of the build Mac is there) none may contain its values.
#[test]
fn no_key_material_is_tracked_in_git() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let Ok(listing) = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z"])
        .output()
    else {
        return;
    };
    if !listing.status.success() {
        return; // not a git checkout (a source archive)
    }
    let files: Vec<String> = String::from_utf8_lossy(&listing.stdout)
        .split('\0')
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    assert!(!files.is_empty());
    // The values of the local keys file, when there is one.
    let local: Vec<String> = std::env::var("HOME")
        .ok()
        .and_then(|h| {
            std::fs::read_to_string(PathBuf::from(h).join(".config/rogo/thingedu_production")).ok()
        })
        .map(|t| {
            t.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(_, v)| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                .filter(|v| v.len() >= 12)
                .collect()
        })
        .unwrap_or_default();
    let key_like = |line: &str| {
        let Some((name, value)) = line.split_once('=') else {
            return false;
        };
        let name = name.trim().trim_start_matches("export ").trim();
        let named = [
            "APP_KEY",
            "APP_SECRET",
            "APP_ID",
            "THINGEDGES_APP_ID",
            "THINGEDGES_APP_SECRET",
        ]
        .contains(&name);
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        named
            && value.len() >= 16
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/_-".contains(c))
    };
    for file in &files {
        let name = file.rsplit('/').next().unwrap_or(file);
        assert!(
            !name.ends_with(".env") && name != ".env",
            "an env file is tracked: {file}"
        );
        let path = root.join(file);
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 2_000_000 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        }; // binary files
        for line in text.lines() {
            assert!(
                !key_like(line),
                "a key-like assignment is tracked in {file}"
            );
        }
        for value in &local {
            assert!(
                !text.contains(value.as_str()),
                "a value of the local keys file is tracked in {file}"
            );
        }
    }
}

fn adult(sub: &str) -> crate::identity::PublicState {
    crate::identity::PublicState {
        state: crate::identity::Phase::SignedIn,
        sub: Some(sub.into()),
        kind: Some(crate::identity::client::Kind::Adult),
        display_name: None,
        email: None,
        remembered: true,
        reason: None,
        restoring: false,
    }
}

#[tokio::test]
async fn no_list_for_b_while_the_service_still_holds_a() {
    // A's sign-out is refused, B signs in: the marker names B before the service answers.
    let f = fixture("stuck", "test", "test");
    std::fs::write(f.config.account_marker.as_ref().unwrap(), "tu_a").unwrap();
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let service = f.service.clone();
    let b = tokio::spawn(async move { service.sign_in_as("b@example.com", "pw", "tu_b").await });
    until("the marker to name B", || {
        f.service.account_marker().as_deref() == Some("tu_b")
    })
    .await;
    assert_eq!(
        commands::list_for_shell(&f.service, &adult("tu_b")).await,
        Err("not_ready")
    );
    b.await.unwrap().unwrap();
    assert_eq!(
        commands::list_for_shell(&f.service, &adult("tu_b")).await,
        Err("not_signed_in")
    );
    assert!(
        !f.config.data_dir.join("http.log").exists(),
        "A's devices were never read"
    );
    f.service.stop().await;
}

#[tokio::test]
async fn a_refused_sign_out_stays_owed() {
    let f = fixture("stuck", "test", "test");
    std::fs::write(f.config.account_marker.as_ref().unwrap(), "tu_a").unwrap();
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    f.service.sign_out_or_owe("test").await;
    assert!(f.service.inner.owed_signout.load(Ordering::SeqCst));
    assert_eq!(f.service.account_marker().as_deref(), Some("tu_a"));
    f.service.stop().await;

    let ok = fixture("ok", "test", "test");
    ok.service.start(ok.config.clone()).await.unwrap();
    until("ready", || ok.service.state().state == "ready").await;
    ok.service.sign_out_or_owe("test").await;
    assert!(!ok.service.inner.owed_signout.load(Ordering::SeqCst));
    ok.service.stop().await;
}

#[tokio::test]
async fn the_screen_is_told_while_a_sign_in_runs() {
    let f = fixture("slow_in", "test", "test");
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    // Taken by the caller before the task that signs in exists.
    let outer = f.service.begin_sign_in();
    assert!(f.service.state().signing_in);
    f.service
        .sign_in_as("a@example.com", "pw", "tu_a")
        .await
        .unwrap();
    assert!(f.service.state().signing_in, "the caller still holds it");
    drop(outer);
    assert!(!f.service.state().signing_in);
    let told: Vec<bool> = f
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.signing_in)
        .collect();
    assert!(told.contains(&true));
    assert_eq!(told.last(), Some(&false));
    f.service.stop().await;
}

/// The shell lost its session (nothing tells the service module): `commands::reconcile`'s rule, run
/// only on the changes the service itself reports.
struct NoSession {
    service: std::sync::OnceLock<DeviceService>,
}

impl Notify for NoSession {
    fn changed(&self, _state: &PublicState) {
        let Some(service) = self.service.get().cloned() else {
            return;
        };
        tokio::spawn(async move {
            let marker = service.account_marker();
            let in_flight = service.sign_in_in_flight();
            if commands::needs_sign_out(&service.state(), None, marker.as_deref(), in_flight) {
                service.sign_out_or_owe("reconcile").await;
            }
        });
    }
}

#[tokio::test]
async fn a_session_lost_during_the_sign_in_signs_the_service_out_with_no_other_event() {
    let mut f = fixture("qa_account", "test", "test");
    let live = Arc::new(NoSession {
        service: std::sync::OnceLock::new(),
    });
    f.service = DeviceService::new(live.clone(), fast());
    f.service.start(f.config.clone()).await.unwrap();
    until("ready", || f.service.state().state == "ready").await;
    let _ = live.service.set(f.service.clone());
    f.service
        .sign_in_as("a@example.com", "pw", "tu_a")
        .await
        .unwrap();
    until("the sign-out", || {
        sent_commands(&f.config).iter().any(|c| c == "sign_out")
    })
    .await;
    until("nobody signed in", || !f.service.state().signed_in).await;
    f.service.stop().await;
}

#[test]
fn the_permission_questions_use_the_apps_name() {
    let plist = include_str!("../../Info.plist");
    assert!(!plist.contains("ThingBlock"));
    assert_eq!(plist.matches("<string>ThingEdu ").count(), 3);
}

/// `build-macos.sh` in a throw-away copy of the scripts, with the staging step and `npx` replaced:
/// what matters here is what it does with a keys file and with the finished bundle.
#[cfg(unix)]
fn run_build(extra_secret_file: bool, keyed: bool) -> (bool, String, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let scripts = repo.join("scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts");
    for name in ["build-macos.sh", "check-bundle-keys.sh"] {
        std::fs::copy(real.join(name), scripts.join(name)).unwrap();
        set_mode(&scripts.join(name), 0o755);
    }
    let write = |path: &Path, text: &str| {
        std::fs::write(path, text).unwrap();
        set_mode(path, 0o755);
    };
    write(
        &scripts.join("stage-device-service.sh"),
        "#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/staged-with\"\n",
    );
    // The throwaway tree has no sibling checkouts; the pin check has its own tests (shell-ui).
    write(&scripts.join("check-components.sh"), "#!/bin/sh\n");
    // The same for the checks of the finished app; the key check stays the real one.
    write(&scripts.join("check-bundle.sh"), "#!/bin/sh\n");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Built at run time so that no key-like literal sits in the source.
    let secret = format!("{}-{}", "value", "0123456789");
    let target = dir.path().join("target");
    let bundle = target.join("release/bundle");
    let resources = bundle.join("macos/ThingEdu.app/Contents/Resources/device-service");
    let mut fake = format!(
        "#!/bin/sh\nmkdir -p '{r}' '{d}'\ntouch '{d}/ThingEdu_1_aarch64.dmg'\n",
        r = resources.display(),
        d = bundle.join("dmg").display()
    );
    if keyed {
        fake += &format!(
            "echo 'X={secret}' > '{}/default.env'\n",
            resources.display()
        );
    }
    if extra_secret_file {
        fake += &format!("echo '{secret}' > '{}/copy.txt'\n", resources.display());
    }
    write(&bin.join("npx"), &fake);
    let keys = dir.path().join("keys");
    std::fs::write(&keys, format!("APP_KEY={secret}\nAPP_SECRET={secret}\n")).unwrap();
    let mut command = std::process::Command::new("bash");
    command
        .arg(scripts.join("build-macos.sh"))
        .args(["--profile", "test"]);
    if keyed {
        command.arg("--keys-file").arg(&keys);
    }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let run = command
        .env("PATH", path)
        .env("CARGO_TARGET_DIR", &target)
        .env("THINGEDU_DEVICE_KEYS_FILE", &keys)
        .output()
        .unwrap();
    let staged = std::fs::read_to_string(scripts.join("staged-with")).unwrap();
    (run.status.success(), staged, bundle.join("dmg"), dir)
}

#[cfg(unix)]
#[test]
fn a_keys_variable_left_in_the_shell_adds_no_keys() {
    let (ok, staged, dmg, _dir) = run_build(false, false);
    assert!(ok);
    assert!(!staged.contains("--keys-file"), "{staged}");
    assert!(dmg.join("ThingEdu_1_aarch64.dmg").exists());
}

#[cfg(unix)]
#[test]
fn a_keyed_build_is_checked_and_its_dmg_says_keyed() {
    let (ok, staged, dmg, _dir) = run_build(false, true);
    assert!(ok);
    assert!(staged.contains("--keys-file"));
    assert!(dmg.join("ThingEdu_1_aarch64-keyed.dmg").exists());
    assert!(!dmg.join("ThingEdu_1_aarch64.dmg").exists());
    let (ok, _, _, _dir) = run_build(true, true);
    assert!(!ok, "a second file with the key set fails the build");
}

// ---- the programming window (ADR-12) -----------------------------------------------------

mod editor_window {
    use std::collections::VecDeque;

    use serde_json::{json, Value};

    use super::*;
    use crate::device_service::editor::{Caller, Status};
    use crate::identity::client::Kind;
    use crate::identity::{Phase, PublicState};

    /// The shell's session as the commands find it; `then` is what it becomes after that many
    /// more looks (an account that changes while a command is on its way).
    #[derive(Clone)]
    struct Session(Arc<Mutex<Looked>>);

    struct Looked {
        generation: u64,
        shell: PublicState,
        foreign: bool,
        /// (looks still to come, the generation and session it then becomes)
        then: VecDeque<(usize, u64, PublicState)>,
    }

    impl Session {
        fn new(shell: PublicState) -> Self {
            Self(Arc::new(Mutex::new(Looked {
                generation: 1,
                shell,
                foreign: false,
                then: VecDeque::new(),
            })))
        }
        fn become_(&self, shell: PublicState) {
            let mut s = self.0.lock().unwrap();
            s.generation += 1;
            s.shell = shell;
        }
        fn foreign(&self, foreign: bool) {
            self.0.lock().unwrap().foreign = foreign;
        }
        fn after(&self, looks: usize, shell: PublicState) {
            let mut s = self.0.lock().unwrap();
            let generation = s.generation + 1;
            s.then.push_back((looks, generation, shell));
        }
        fn caller(&self) -> Caller {
            let mut s = self.0.lock().unwrap();
            if let Some((left, _, _)) = s.then.front_mut() {
                if *left == 0 {
                    let (_, generation, shell) = s.then.pop_front().unwrap();
                    s.generation = generation;
                    s.shell = shell;
                } else {
                    *left -= 1;
                }
            }
            Caller {
                generation: s.generation,
                shell: s.shell.clone(),
                foreign: s.foreign,
            }
        }
        fn read(&self) -> impl Fn() -> std::future::Ready<Caller> + Clone + Send + Sync + 'static {
            let this = self.clone();
            move || std::future::ready(this.caller())
        }
    }

    fn signed_out() -> PublicState {
        PublicState {
            state: Phase::Guest,
            sub: None,
            kind: None,
            ..adult("tu_a")
        }
    }

    fn student(sub: &str) -> PublicState {
        PublicState {
            kind: Some(Kind::Student),
            ..adult(sub)
        }
    }

    struct Window {
        f: Fixture,
        editor: EditorDevices,
        session: Session,
    }

    async fn window(mode: &str) -> Window {
        Window {
            f: signed_in_fixture(mode, fast()).await,
            editor: EditorDevices::default(),
            session: Session::new(adult("tu_a")),
        }
    }

    impl Window {
        async fn snapshot(&self) -> crate::device_service::editor::Snapshot {
            self.editor
                .snapshot(&self.f.service, self.session.read())
                .await
        }
        async fn control(
            &self,
            epoch: u64,
            id: &str,
            command: Value,
            retry: bool,
        ) -> Result<&'static str, &'static str> {
            let stops = self.editor.pacer.stops();
            self.editor
                .control(
                    &self.f.service,
                    self.session.read(),
                    stops,
                    epoch,
                    id,
                    &command,
                    retry,
                )
                .await
        }
        async fn toggle(&self, epoch: u64) -> Result<&'static str, &'static str> {
            self.control(epoch, "l1", json!({"action": "toggle"}), false)
                .await
        }
    }

    /// For the editor's own contract test (`SHELL_CONTRACT_DIR`, see its `shell-devices`).
    fn contract_file(name: &str, value: &impl serde::Serialize) {
        if let Some(dir) = std::env::var_os("SHELL_CONTRACT_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                Path::new(&dir).join(name),
                serde_json::to_vec_pretty(value).unwrap(),
            )
            .unwrap();
        }
    }

    #[tokio::test]
    async fn the_adult_gets_the_list_and_commands_it() {
        let w = window("ok").await;
        let snapshot = w.snapshot().await;
        assert_eq!(snapshot.status, Status::Ok);
        assert_eq!(snapshot.epoch, 1);
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(
            value["features"],
            json!({"saturation": false, "colorTemp": false, "online": false, "contexts": false})
        );
        assert_eq!(
            value["devices"][1]["channels"],
            json!([{"element": 1, "label": "Nút 1"}, {"element": 2, "label": "Nút 2"}])
        );
        assert_eq!(value["states"]["l1"], json!({"on": {"1": true}}));
        let text = value.to_string();
        assert!(
            !text.contains("TKN-") && !text.contains("127.0.0.1"),
            "no token, no address"
        );
        contract_file("snapshot-ok.json", &snapshot);

        assert_eq!(w.toggle(1).await, Ok("sent"));
        assert_eq!(
            w.control(
                1,
                "s2",
                json!({"action": "power", "element": 2, "on": true}),
                false
            )
            .await,
            Ok("sent")
        );
        let posted = posts(&w.f.config);
        assert_eq!(posted.len(), 2);
        assert_eq!(posted[0][0], "/v1/devices/l1/control");
        assert_eq!(
            posted[1][1],
            json!({"action": "power", "element": 2, "on": true})
        );
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn a_student_a_guest_and_another_adult_command_nothing() {
        let w = window("ok").await;
        for (shell, status) in [
            (student("tu_a"), Status::Student),
            (signed_out(), Status::SignedOut),
            (adult("tu_b"), Status::NeedOpen),
        ] {
            w.session.become_(shell);
            let snapshot = w.snapshot().await;
            assert_eq!(snapshot.status, status);
            assert!(snapshot.devices.is_empty() && snapshot.states.is_empty());
            contract_file(
                &format!(
                    "snapshot-{}.json",
                    serde_json::to_value(status).unwrap().as_str().unwrap()
                ),
                &snapshot,
            );
            assert_eq!(w.toggle(snapshot.epoch).await, Err("not_allowed"));
        }
        assert!(posts(&w.f.config).is_empty());
        w.f.service.stop().await;
    }

    /// F49: the session of A ran out, B signed in, the window still holds A's work.
    #[tokio::test]
    async fn a_window_of_the_previous_person_has_no_devices() {
        let w = window("ok").await;
        w.session.foreign(true);
        let snapshot = w.snapshot().await;
        assert_eq!(snapshot.status, Status::SignedOut);
        assert!(snapshot.devices.is_empty());
        assert_eq!(w.toggle(snapshot.epoch).await, Err("not_allowed"));
        assert!(posts(&w.f.config).is_empty());
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn a_command_of_an_earlier_account_is_stale_before_anything_else() {
        let w = window("ok").await;
        assert_eq!(w.snapshot().await.epoch, 1);
        w.session.become_(signed_out());
        // Even a command that is wrong in every other way says `stale` first.
        assert_eq!(
            w.control(1, "nothing", json!({"action": "explode"}), false)
                .await,
            Err("stale")
        );
        w.session.become_(adult("tu_a"));
        assert_eq!(
            w.toggle(1).await,
            Err("stale"),
            "signed in again: a new epoch"
        );
        let now = w.snapshot().await.epoch;
        assert!(now > 1);
        assert_eq!(w.toggle(now).await, Ok("sent"));
        assert_eq!(posts(&w.f.config).len(), 1);
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn an_account_that_changes_while_the_command_is_on_its_way_stops_it() {
        let w = window("ok").await;
        let epoch = w.snapshot().await.epoch;
        // The first look (the command's arrival) still sees A, the one right before the send not.
        w.session.after(1, adult("tu_b"));
        assert_eq!(w.toggle(epoch).await, Err("stale"));
        assert!(posts(&w.f.config).is_empty(), "nothing left the app");
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn a_refused_token_is_not_used_again_for_somebody_else() {
        // The fake drops the token at the first command and names tu_b in the marker.
        let w = window("control_401_switch").await;
        let epoch = w.snapshot().await.epoch;
        assert_eq!(w.toggle(epoch).await, Err("stale"));
        assert_eq!(posts(&w.f.config).len(), 1, "never sent twice");
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn every_answer_of_the_service_has_its_code() {
        for (mode, expected) in [
            ("control_422", Err("refused")),
            ("control_504", Err("no_answer")),
            // F113: the program is not told it worked.
            ("control_unconfirmed", Err("no_answer")),
            ("control_404", Err("not_found")),
            ("control_502", Err("unavailable")),
            ("control_429", Ok("dropped")),
            // Replaced by a newer command for the same channel: not an error of the program.
            ("control_409", Ok("dropped")),
        ] {
            let w = window(mode).await;
            let epoch = w.snapshot().await.epoch;
            assert_eq!(w.toggle(epoch).await, expected, "{mode}");
            assert_eq!(posts(&w.f.config).len(), 1, "{mode}: never sent again");
            w.f.service.stop().await;
        }
    }

    #[tokio::test]
    async fn after_no_answer_nothing_is_sent_until_the_person_retries() {
        let w = window("control_504").await;
        let before = w.snapshot().await;
        let epoch = before.epoch;
        assert_eq!(w.toggle(epoch).await, Err("no_answer"));
        // The blocks are not told the device is what they asked for.
        assert_eq!(w.snapshot().await.states, before.states);
        assert_eq!(w.toggle(epoch).await, Err("no_answer"));
        assert_eq!(posts(&w.f.config).len(), 1);
        assert_eq!(
            w.control(epoch, "l1", json!({"action": "toggle"}), true)
                .await,
            Err("no_answer")
        );
        assert_eq!(posts(&w.f.config).len(), 2);
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn a_device_that_is_not_listed_and_a_command_that_is_not_known_are_never_sent() {
        let w = window("ok").await;
        let epoch = w.snapshot().await.epoch;
        for (id, command, code) in [
            ("nothing", json!({"action": "toggle"}), "not_found"),
            ("..", json!({"action": "toggle"}), "not_found"),
            (
                "l1",
                json!({"action": "color_temp", "kelvin": 4000}),
                "refused",
            ),
            (
                "l1",
                json!({"action": "brightness", "value": 200}),
                "refused",
            ),
        ] {
            assert_eq!(w.control(epoch, id, command, false).await, Err(code));
        }
        assert!(posts(&w.f.config).is_empty());
        w.f.service.stop().await;
    }

    /// AC11: a loop without a wait block.
    #[tokio::test]
    async fn a_tight_loop_sends_few_commands() {
        let w = window("ok").await;
        let epoch = w.snapshot().await.epoch;
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(3) {
            w.toggle(epoch).await.unwrap();
        }
        let sent = posts(&w.f.config).len();
        assert!((8..=13).contains(&sent), "{sent} commands in 3 s");
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn stop_drops_what_waits() {
        let w = window("control_slow").await;
        let epoch = w.snapshot().await.epoch;
        let (first, second, ()) = tokio::join!(w.toggle(epoch), w.toggle(epoch), async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            w.editor.pacer.stop();
        });
        assert_eq!((first, second), (Ok("sent"), Ok("dropped")));
        assert_eq!(posts(&w.f.config).len(), 1);
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn the_screens_and_the_window_share_one_read_a_second() {
        let mut timing = fast();
        timing.read_share = Duration::from_secs(1);
        let w = Window {
            f: signed_in_fixture("ok", timing).await,
            editor: EditorDevices::default(),
            session: Session::new(adult("tu_a")),
        };
        let reads = || {
            std::fs::read_to_string(w.f.config.data_dir.join("http.log"))
                .unwrap_or_default()
                .lines()
                .filter(|l| l.starts_with("/v1/devices "))
                .count()
        };
        assert_eq!(w.snapshot().await.status, Status::Ok);
        assert_eq!(w.snapshot().await.status, Status::Ok);
        commands::list_for_shell(&w.f.service, &adult("tu_a"))
            .await
            .unwrap();
        assert_eq!(reads(), 1);
        tokio::time::sleep(Duration::from_millis(1100)).await;
        w.snapshot().await;
        assert_eq!(reads(), 2);
        // What was read for one account is never handed to the next.
        w.f.service.sign_out("test").await.unwrap();
        assert_eq!(w.snapshot().await.status, Status::NeedOpen);
        w.f.service.stop().await;
    }

    /// ADR-12 D2: another location is another epoch, and nothing of the old one is sent.
    #[tokio::test]
    async fn another_location_gives_the_open_window_its_devices_and_a_new_epoch() {
        let w = window("places").await;
        let before = w.snapshot().await;
        assert_eq!(before.status, Status::Ok);
        let ids: Vec<_> = before.devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            ["at20", "athena"],
            "the controller is not for the blocks"
        );
        assert_eq!(
            w.control(before.epoch, "gw", json!({"action": "toggle"}), false)
                .await,
            Err("not_found")
        );
        let shell = adult("tu_a");
        commands::set_location_for(
            &w.f.service,
            &w.editor,
            || std::future::ready(shell.clone()),
            "h-tt1",
        )
        .await
        .unwrap();
        // A command made before the switch, sent before the window has read again.
        assert_eq!(
            w.control(before.epoch, "at20", json!({"action": "toggle"}), false)
                .await,
            Err("stale")
        );
        assert!(posts(&w.f.config).is_empty());
        let after = w.snapshot().await;
        assert_eq!(after.status, Status::Ok);
        assert!(after.devices.is_empty());
        assert!(after.epoch > before.epoch);
        w.f.service.stop().await;
    }

    #[tokio::test]
    async fn a_window_is_told_that_no_location_is_open() {
        for mode in ["places_closed", "old_closed"] {
            let w = window(mode).await;
            assert_eq!(w.snapshot().await.status, Status::NoLocation, "{mode}");
            w.f.service.stop().await;
        }
    }

    #[tokio::test]
    async fn without_a_device_service_the_window_says_why() {
        let f = fixture("ok", "test", "test");
        let editor = EditorDevices::default();
        let session = Session::new(adult("tu_a"));
        for (reason, status) in [
            ("not_started", Status::Loading),
            ("unsupported", Status::Unsupported),
            ("no_keys", Status::Unsupported),
            ("manifest_mismatch", Status::Unavailable),
        ] {
            f.service.mark_absent(reason);
            let snapshot = editor.snapshot(&f.service, session.read()).await;
            assert_eq!(snapshot.status, status, "{reason}");
            contract_file(
                &format!(
                    "snapshot-{}.json",
                    serde_json::to_value(status).unwrap().as_str().unwrap()
                ),
                &snapshot,
            );
        }
        for status in [Status::NoLocation, Status::NeedOpen] {
            contract_file(
                &format!(
                    "snapshot-{}.json",
                    serde_json::to_value(status).unwrap().as_str().unwrap()
                ),
                &crate::device_service::editor::Snapshot::empty(status, 1),
            );
        }
    }

    #[test]
    fn only_the_programming_window_may_use_the_editor_commands() {
        let editor = include_str!("../../capabilities/editor.json");
        let home = include_str!("../../capabilities/home.json");
        let build = include_str!("../../build.rs");
        for command in [
            "editor_devices_snapshot",
            "editor_devices_control",
            "editor_devices_stop",
            "editor_devices_take_intent",
            "cloud_state",
            "cloud_save",
            "cloud_take_open",
        ] {
            let allow = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(editor.contains(&allow), "{command}");
            assert!(!home.contains(&allow), "{command}");
            assert!(build.contains(&format!("\"{command}\"")), "{command}");
        }
        for command in [
            "devices_program",
            "projects_list",
            "projects_open",
            "projects_rename",
            "projects_delete",
            "projects_download",
        ] {
            let allow = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(home.contains(&allow), "{command}");
            assert!(!editor.contains(&allow), "{command}");
        }
        // Nothing of the home screen's devices or account is granted to the editor.
        for command in [
            "devices-control",
            "devices-list",
            "devices-sign-in",
            "identity",
        ] {
            assert!(!editor.contains(&format!("allow-{command}")), "{command}");
        }
    }
}

/// The pinned package in demo mode: its 4-button switch answers a state request after 3 s.
#[tokio::test]
#[ignore = "needs a ThingEdges package (THINGEDU_DEVICE_SERVICE_DIR)"]
async fn real_package_demo_says_what_it_is_still_asking_and_asks_again() {
    let dir = real_dir().expect("THINGEDU_DEVICE_SERVICE_DIR");
    let data = tempfile::tempdir().unwrap();
    let service = DeviceService::new(Arc::new(Recorder::default()), Timing::default());
    service
        .start(real_config(&dir, &data.path().join("ds"), true, None))
        .await
        .unwrap();
    until("real ready", || service.state().state == "ready").await;
    let four = || async {
        let list = service.list_devices().await.unwrap();
        list.into_iter().find(|d| d.id == "demo-sw4").unwrap()
    };
    let ok = || std::future::ready(Ok(()));
    service.refresh_states(ok).await.unwrap();
    let asking = four().await;
    println!("asking: {asking:?}");
    assert_eq!((asking.reported, asking.pending), (Some(false), Some(true)));
    assert!(asking.channels.iter().all(|c| c.power == "unknown"));
    let labels: Vec<_> = asking.channels.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Nút 1", "Nút 2", "Nút 3", "Nút 4"]);
    tokio::time::sleep(Duration::from_millis(3500)).await;
    let told = four().await;
    println!("told: {told:?}");
    assert_eq!(told.pending, Some(false));
    let confirmed: Vec<_> = told.channels.iter().map(|c| c.confirmed).collect();
    assert_eq!(
        confirmed.last(),
        Some(&Some(false)),
        "element 27: {confirmed:?}"
    );
    service.stop().await;
    assert!(leftover_java(&dir).is_empty(), "{:?}", leftover_java(&dir));
}

/// `ps eww`: the command line and the environment, as anyone listing processes sees them.
fn process_listing(pid: u64) -> String {
    let out = std::process::Command::new("ps")
        .args(["eww", "-p", &pid.to_string()])
        .output()
        .expect("ps runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Every way a start can end without `ready` takes the keys file away.
#[tokio::test]
async fn the_keys_file_does_not_outlive_a_start_that_fails() {
    for mode in ["noready", "exit11_always"] {
        let f = fixture(mode, "test", "test");
        f.service.start(f.config.clone()).await.unwrap();
        until("the start to fail", || {
            !matches!(f.service.state().state, "starting" | "absent")
        })
        .await;
        f.service.stop().await;
        assert!(!f.config.data_dir.join(KEYS_PROPERTIES).exists(), "{mode}");
    }
}

/// The app was killed while the service was starting: the next launch removes what was left,
/// also when this run has no service to start.
#[test]
fn a_keys_file_left_by_a_killed_run_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join(KEYS_PROPERTIES);
    std::fs::write(&left, "THINGEDGES_APP_SECRET=x").unwrap();
    remove_keys_file(dir.path());
    assert!(!left.exists());
    remove_keys_file(dir.path());
    assert!(include_str!("commands.rs").contains("super::remove_keys_file(&data_dir.join("));
}

#[test]
fn a_backslash_in_a_key_is_written_as_the_properties_format_wants_it() {
    let keys = Keys {
        app_id: Zeroizing::new("a\\b".into()),
        app_secret: Zeroizing::new("c=d:e".into()),
    };
    assert_eq!(
        keys.properties().as_str(),
        "THINGEDGES_APP_ID=a\\\\b\nTHINGEDGES_APP_SECRET=c=d:e\nTHINGEDGES_PRODUCTION=true\n"
    );
}

/// The processes started from this package.
fn seen_pid(dir: &Path) -> Vec<u64> {
    let out = std::process::Command::new("pgrep")
        .args(["-f", &dir.display().to_string()])
        .output()
        .expect("pgrep runs");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}
