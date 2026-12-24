//! An opt-in, redacted trace of the conversation with the device service, to settle "what did the
//! shell send and what came back" on a real account without ever recording a secret.
//!
//! Off by default. On when the environment variable `THINGEDU_DEVICE_TRACE` is set (non-empty) or
//! the file `device-service-trace.flag` exists in the app data dir. The trace goes to
//! `device-service-trace.log` in the same folder (mode 0600, cut when it grows past 1 MiB).
//!
//! What a line can hold is decided here, field by field: command names, request numbers, `ok`,
//! error codes, Rogo status numbers, `signed_in`, `same_account`, the ThingEdu state and its code,
//! back-off seconds, and the shell's own decisions as fixed words. It never holds a password, a token, a
//! hand-off code, an e-mail address (not even its local part), a display name, an account id or a
//! pairing name. A reply's `token` is reduced to the word `has_token`.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use super::protocol::Event;

pub const ENV: &str = "THINGEDU_DEVICE_TRACE";
pub const FLAG_FILE: &str = "device-service-trace.flag";
pub const LOG_FILE: &str = "device-service-trace.log";
const MAX_BYTES: u64 = 1024 * 1024;

static SINK: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

/// Is the trace asked for: the environment variable (non-empty) or the flag file.
pub fn wanted(app_data_dir: &Path, env: Option<&str>) -> bool {
    env.is_some_and(|v| !v.is_empty()) || app_data_dir.join(FLAG_FILE).exists()
}

/// The log file: owner-only, appended to, cut when it has grown past 1 MiB.
pub fn open_sink(app_data_dir: &Path) -> Option<std::fs::File> {
    let path = app_data_dir.join(LOG_FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&path).ok()
}

/// Start tracing if it was asked for. Safe to call once at start-up.
pub fn init(app_data_dir: &Path) {
    if !wanted(app_data_dir, std::env::var(ENV).ok().as_deref()) {
        return;
    }
    if let Some(file) = open_sink(app_data_dir) {
        let _ = SINK.set(Mutex::new(file));
        note("trace started", &[]);
    }
}

fn write(line: &str) {
    if let Some(sink) = SINK.get() {
        if let Ok(mut file) = sink.lock() {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            let _ = writeln!(file, "{ms} {line}");
        }
    }
}

/// A decision or a step of the shell, in fixed words. `fields` hold enumerations and numbers only.
pub fn note(what: &'static str, fields: &[(&'static str, &str)]) {
    if SINK.get().is_none() {
        return;
    }
    let mut line = format!("# {what}");
    for (key, value) in fields {
        line.push_str(&format!(" {key}={value}"));
    }
    write(&line);
}

pub fn flag(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

/// What was written to the service: the command name and its request number, nothing else.
pub fn format_sent(line: &str) -> String {
    let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
    let cmd = value.get("cmd").and_then(Value::as_str).unwrap_or("?");
    let req = value
        .get("req")
        .and_then(Value::as_u64)
        .map_or("-".to_string(), |r| r.to_string());
    format!("> {cmd} req={req}")
}

pub fn sent(line: &str) {
    if SINK.get().is_some() {
        write(&format_sent(line));
    }
}

fn field(out: &mut String, key: &str, value: Option<String>) {
    if let Some(value) = value {
        out.push_str(&format!(" {key}={value}"));
    }
}

fn code(value: Option<&str>) -> Option<String> {
    // Codes are short identifiers; anything else (a stray free text) is not written.
    value
        .filter(|v| {
            v.len() <= 40
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        })
        .map(str::to_string)
}

/// What came from the service, reduced to the fields named in the module comment.
pub fn format_event(event: &Event) -> String {
    match event {
        Event::Ready(r) => format!(
            "< ready profile={} mode={} signed_in={} thingedu_state={}",
            code(Some(&r.profile)).unwrap_or_default(),
            code(Some(&r.mode)).unwrap_or_default(),
            flag(r.signed_in),
            code(Some(&r.thingedu_state)).unwrap_or_default()
        ),
        Event::Reply { cmd, req, ok, body } => {
            let mut out = format!(
                "< reply cmd={} req={} ok={}",
                code(Some(cmd)).unwrap_or_default(),
                req.map_or("-".to_string(), |r| r.to_string()),
                flag(*ok)
            );
            field(
                &mut out,
                "error",
                code(body.get("error").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "reason",
                code(body.get("reason").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "rogo_status",
                body.get("rogo_status")
                    .and_then(Value::as_i64)
                    .map(|n| n.to_string()),
            );
            field(
                &mut out,
                "signed_in",
                body.get("signed_in")
                    .and_then(Value::as_bool)
                    .map(|b| flag(b).to_string()),
            );
            field(
                &mut out,
                "same_account",
                body.get("same_account")
                    .and_then(Value::as_bool)
                    .map(|b| flag(b).to_string()),
            );
            field(
                &mut out,
                "pending",
                body.get("pending")
                    .and_then(Value::as_bool)
                    .map(|b| flag(b).to_string()),
            );
            field(
                &mut out,
                "thingedu_state",
                code(body.pointer("/thingedu/state").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "thingedu_code",
                code(body.pointer("/thingedu/code").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "retry_after_s",
                body.get("retry_after_s")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string()),
            );
            field(
                &mut out,
                "needs_password",
                body.get("needs_password")
                    .and_then(Value::as_bool)
                    .map(|b| flag(b).to_string()),
            );
            field(
                &mut out,
                "revoked",
                body.get("revoked")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string()),
            );
            if body.get("token").is_some() {
                out.push_str(" has_token");
            }
            out
        }
        Event::Status(body) => {
            let mut out = "< thingedu".to_string();
            field(
                &mut out,
                "state",
                code(body.pointer("/thingedu/state").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "code",
                code(body.pointer("/thingedu/code").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "retry_after_s",
                body.pointer("/thingedu/retry_after_s")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string()),
            );
            field(
                &mut out,
                "signed_in",
                body.get("signed_in")
                    .and_then(Value::as_bool)
                    .map(|b| flag(b).to_string()),
            );
            out
        }
        Event::PairRequest(_) => "< pair_request (ignored)".to_string(),
        Event::Shutdown => "< shutdown".to_string(),
        Event::Pair(body) => {
            let mut out = "< pair".to_string();
            field(
                &mut out,
                "step",
                code(body.get("step").and_then(Value::as_str)),
            );
            field(
                &mut out,
                "error",
                code(body.pointer("/error/code").and_then(Value::as_str)),
            );
            out
        }
        Event::Error { code: c } => {
            format!("< error code={}", code(c.as_deref()).unwrap_or_default())
        }
        Event::AlreadyRunning { pid } => format!(
            "< already_running pid={}",
            pid.map_or("-".to_string(), |p| p.to_string())
        ),
        Event::Other => "< other".to_string(),
    }
}

/// The one line of the service's stderr that is kept: how a command was acknowledged
/// (`control ack status=N detail=N`; 2 = handed over, 3 = the device confirmed). Two numbers,
/// nothing else of the line.
pub fn format_ack(line: &str) -> Option<String> {
    // The words may be followed by what the service does instead ("..., degraded: ...").
    for words in ["control confirmed by read-back", "read-back not possible"] {
        if line.contains(words) {
            return Some(format!("< {words}"));
        }
    }
    if let Some((_, rest)) = line.split_once("state request: status=") {
        let status: i64 = rest.trim().parse().ok()?;
        return Some(format!("< state request status={status}"));
    }
    let rest = line.split_once("control ack status=")?.1;
    let mut words = rest.split_whitespace();
    let number = |word: &str| word.parse::<i64>().ok();
    let status = number(words.next()?)?;
    let detail = number(words.next()?.strip_prefix("detail=")?)?;
    Some(format!("< control ack status={status} detail={detail}"))
}

pub fn stderr_line(line: &str) {
    if SINK.get().is_some() {
        if let Some(ack) = format_ack(line) {
            write(&ack);
        }
    }
}

pub fn event(event: &Event) {
    if SINK.get().is_some() {
        write(&format_event(event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_service::protocol::parse_line;

    const SECRETS: [&str; 6] = [
        "co.lan@example.com",
        "co.lan",
        "p4ss-secret-xyz",
        "TKN-SECRET-VALUE",
        "Nguyen Van A",
        "tu_11111111-2222",
    ];

    fn assert_clean(text: &str) {
        for secret in SECRETS {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
    }

    #[test]
    fn how_a_command_was_confirmed_is_kept_in_fixed_words() {
        for (line, kept) in [
            (
                "[probe 1] control confirmed by read-back",
                "< control confirmed by read-back",
            ),
            (
                "[probe 1] read-back not possible",
                "< read-back not possible",
            ),
            // F112: the words are no longer at the end of the line.
            (
                "[probe 1] WARNING: read-back not possible, degraded: an online device counts as done, not confirmed",
                "< read-back not possible",
            ),
            (
                "[probe 1] state request: status=12",
                "< state request status=12",
            ),
        ] {
            assert_eq!(format_ack(line).as_deref(), Some(kept), "{line}");
        }
        assert_eq!(format_ack("state request failed: id=secret"), None);
        assert_eq!(format_ack("state request: status=x"), None);
    }

    #[test]
    fn of_the_services_stderr_only_the_two_numbers_of_an_ack_are_kept() {
        assert_eq!(
            format_ack("[probe 14:02:11] control ack status=3 detail=0").as_deref(),
            Some("< control ack status=3 detail=0")
        );
        assert_eq!(
            format_ack("control ack status=2 detail=-1 id=secret").as_deref(),
            Some("< control ack status=2 detail=-1")
        );
        for other in [
            "control ack status=abc detail=0",
            "control ack status=3",
            "DEVICE id=secret name=Den",
        ] {
            assert_eq!(format_ack(other), None, "{other}");
        }
    }

    #[test]
    fn a_command_is_reduced_to_its_name_and_number() {
        let line = r#"{"cmd":"sign_in","req":7,"email":"co.lan@example.com","password":"p4ss-secret-xyz"}"#;
        assert_eq!(format_sent(line), "> sign_in req=7");
        assert_eq!(format_sent("not json"), "> ? req=-");
        assert_clean(&format_sent(line));
    }

    #[test]
    fn replies_keep_codes_and_flags_and_drop_everything_else() {
        let lines = [
            r#"{"event":"reply","cmd":"sign_in","req":7,"ok":false,"error":"rogo_sign_in_failed","rogo_status":2102,"signed_in":false,"email":"co.lan@example.com"}"#,
            r#"{"event":"reply","cmd":"local_token","req":8,"ok":true,"token":"TKN-SECRET-VALUE","paired_id":"abcdef000001","app":"ThingEdu Desktop","revoked":1}"#,
            r#"{"event":"reply","cmd":"sign_in","req":9,"ok":true,"signed_in":true,"thingedu":{"state":"opening","display_name":"Nguyen Van A","sub":"tu_11111111-2222"}}"#,
            r#"{"event":"thingedu","thingedu":{"state":"error","code":"RATE_LIMITED","retry_after_s":17,"display_name":"Nguyen Van A"}}"#,
            r#"{"event":"reply","cmd":"x","req":1,"ok":false,"error":"free text with co.lan@example.com inside"}"#,
        ];
        let out: Vec<String> = lines
            .iter()
            .map(|l| format_event(&parse_line(l).unwrap()))
            .collect();
        for line in &out {
            assert_clean(line);
        }
        assert_eq!(out[0], "< reply cmd=sign_in req=7 ok=no error=rogo_sign_in_failed rogo_status=2102 signed_in=no");
        assert_eq!(
            out[1],
            "< reply cmd=local_token req=8 ok=yes revoked=1 has_token"
        );
        assert_eq!(
            out[2],
            "< reply cmd=sign_in req=9 ok=yes signed_in=yes thingedu_state=opening"
        );
        assert_eq!(
            out[3],
            "< thingedu state=error code=RATE_LIMITED retry_after_s=17"
        );
        assert_eq!(
            out[4], "< reply cmd=x req=1 ok=no",
            "free text is not a code, so it is not written"
        );
    }

    #[test]
    fn ready_and_other_events_hold_no_account_data() {
        let ready = parse_line(r#"{"event":"ready","port":47380,"pid":1,"mode":"sdk","profile":"test","signed_in":true,"thingedu_state":"active"}"#).unwrap();
        assert_eq!(
            format_event(&ready),
            "< ready profile=test mode=sdk signed_in=yes thingedu_state=active"
        );
        let pair = parse_line(r#"{"event":"pair_request","id":"x","client":{"app":"ThingEdu Desktop 0123"},"account":"Nguyen Van A"}"#).unwrap();
        let text = format_event(&pair);
        assert_clean(&text);
        assert!(!text.contains("Desktop"));
    }

    #[test]
    fn it_is_off_unless_asked_and_the_file_is_private_and_bounded() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        assert!(!wanted(dir.path(), None));
        assert!(!wanted(dir.path(), Some("")));
        assert!(wanted(dir.path(), Some("1")));
        std::fs::write(dir.path().join(FLAG_FILE), "").unwrap();
        assert!(wanted(dir.path(), None), "the flag file turns it on");
        let sink = open_sink(dir.path()).unwrap();
        drop(sink);
        let path = dir.path().join(LOG_FILE);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // Past 1 MiB it starts over.
        std::fs::write(&path, vec![b'x'; 1024 * 1024 + 1]).unwrap();
        drop(open_sink(dir.path()));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    }
}
