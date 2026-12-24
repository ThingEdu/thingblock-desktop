//! The device service's stdio channel: one JSON object per line (contract: ThingEdges
//! `hop-dong-stdio-dich-vu-thiet-bi-thingedu`). Pure parsing and command building, no I/O.
//!
//! Nothing here (or anywhere that uses it) logs a raw line: `sign_in` carries a password and the
//! replies to `thingedu_access_token` / `thingedu_handoff_code` carry a token or a code. `Event`'s
//! `Debug` prints names and flags only.

use serde_json::{json, Value};

/// The first line the service prints once it is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub port: u16,
    pub pid: u32,
    /// `sdk` or `demo`.
    pub mode: String,
    /// `release` or `test`: fixed when the service was built.
    pub profile: String,
    pub signed_in: bool,
    /// `none`, `opening`, `active` or `error`.
    pub thingedu_state: String,
}

#[derive(Clone, PartialEq)]
pub enum Event {
    Ready(Ready),
    Reply {
        cmd: String,
        req: Option<u64>,
        ok: bool,
        /// The whole reply object. May hold a token or a code: never print it.
        body: Value,
    },
    /// `thingedu` or `sign_out_done`: the body is a status object.
    Status(Value),
    PairRequest(Value),
    Shutdown,
    /// A step of adding a device. Holds the addresses of nearby devices: never print it.
    Pair(Value),
    /// A start error (`KEYS_MISSING`, `SERVICE_UNREACHABLE`, `BAD_OPTION`, ...) or a runtime one.
    Error {
        code: Option<String>,
    },
    AlreadyRunning {
        /// The process that holds the data dir.
        pid: Option<u32>,
    },
    Other,
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Ready(r) => write!(f, "Ready({r:?})"),
            Event::Reply { cmd, req, ok, .. } => {
                write!(f, "Reply {{ cmd: {cmd}, req: {req:?}, ok: {ok} }}")
            }
            Event::Status(_) => f.write_str("Status(..)"),
            Event::PairRequest(_) => f.write_str("PairRequest(..)"),
            Event::Shutdown => f.write_str("Shutdown"),
            Event::Pair(_) => f.write_str("Pair(..)"),
            Event::Error { code } => write!(f, "Error {{ code: {code:?} }}"),
            Event::AlreadyRunning { pid } => write!(f, "AlreadyRunning({pid:?})"),
            Event::Other => f.write_str("Other"),
        }
    }
}

/// One stdout line. `None` for anything that is not a JSON object (the launcher prints plain
/// text on exit code 1): skip it.
pub fn parse_line(line: &str) -> Option<Event> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    let object = value.as_object()?;
    let text = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_string);
    Some(match object.get("event").and_then(Value::as_str)? {
        "ready" => Event::Ready(Ready {
            port: u16::try_from(object.get("port")?.as_u64()?).ok()?,
            pid: u32::try_from(object.get("pid")?.as_u64()?).ok()?,
            mode: text("mode")?,
            profile: text("profile")?,
            signed_in: object
                .get("signed_in")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            thingedu_state: text("thingedu_state").unwrap_or_else(|| "none".into()),
        }),
        "reply" => Event::Reply {
            cmd: text("cmd").unwrap_or_default(),
            req: object.get("req").and_then(Value::as_u64),
            ok: object.get("ok").and_then(Value::as_bool).unwrap_or(false),
            body: value.clone(),
        },
        "thingedu" | "sign_out_done" => Event::Status(value.clone()),
        "pair_request" => Event::PairRequest(value.clone()),
        "shutdown" => Event::Shutdown,
        "pair" => Event::Pair(value.clone()),
        "error" => Event::Error { code: text("code") },
        "already_running" => Event::AlreadyRunning {
            pid: object
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|p| u32::try_from(p).ok()),
        },
        _ => Event::Other,
    })
}

/// One stdin line for a command with `req`. `fields` are the command's own members.
pub fn command_line(cmd: &str, req: u64, fields: Value) -> String {
    let mut object = json!({"cmd": cmd, "req": req});
    if let (Some(target), Some(extra)) = (object.as_object_mut(), fields.as_object()) {
        target.extend(extra.clone());
    }
    let mut line = object.to_string();
    line.push('\n');
    line
}

/// The service's code in a failed reply, e.g. `rogo_sign_in_failed`.
pub fn error_of(body: &Value) -> Option<&str> {
    body.get("error").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_line_is_understood() {
        let line = r#"{"event":"ready","port":47380,"pid":123,"api":1,"mode":"demo","profile":"test","signed_in":true,"thingedu_session":false,"thingedu_state":"none"}"#;
        assert_eq!(
            parse_line(line),
            Some(Event::Ready(Ready {
                port: 47380,
                pid: 123,
                mode: "demo".into(),
                profile: "test".into(),
                signed_in: true,
                thingedu_state: "none".into(),
            }))
        );
    }

    #[test]
    fn lines_that_are_not_json_objects_are_skipped() {
        for line in [
            "FAIL: --control supports only: stdio",
            "[probe 12:00] exit code 1",
            "",
            "[1,2]",
            "42",
            "{}",
        ] {
            assert_eq!(parse_line(line), None, "{line}");
        }
    }

    #[test]
    fn replies_carry_cmd_req_and_ok() {
        let e = parse_line(r#"{"event":"reply","cmd":"sign_in","req":7,"ok":false,"error":"rogo_sign_in_failed","rogo_status":2102}"#).unwrap();
        match e {
            Event::Reply { cmd, req, ok, body } => {
                assert_eq!((cmd.as_str(), req, ok), ("sign_in", Some(7), false));
                assert_eq!(error_of(&body), Some("rogo_sign_in_failed"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn events_never_print_a_token_a_code_or_a_password() {
        let secret = "TOKEN-VALUE-do-not-print";
        let line = format!(
            r#"{{"event":"reply","cmd":"thingedu_access_token","req":3,"ok":true,"token":"{secret}","expires_at":1}}"#
        );
        let event = parse_line(&line).unwrap();
        assert!(!format!("{event:?}").contains(secret));
        let pair = parse_line(&format!(r#"{{"event":"pair_request","id":"{secret}"}}"#)).unwrap();
        assert!(!format!("{pair:?}").contains(secret));
    }

    #[test]
    fn the_other_events_are_named() {
        assert_eq!(
            parse_line(r#"{"event":"shutdown","children_stopped":0}"#),
            Some(Event::Shutdown)
        );
        assert_eq!(
            parse_line(r#"{"event":"error","code":"KEYS_MISSING","message":"x","exit":2}"#),
            Some(Event::Error {
                code: Some("KEYS_MISSING".into())
            })
        );
        assert_eq!(
            parse_line(r#"{"event":"already_running","pid":1,"port":2}"#),
            Some(Event::AlreadyRunning { pid: Some(1) })
        );
        assert!(matches!(
            parse_line(r#"{"event":"thingedu","thingedu":{"state":"active"}}"#),
            Some(Event::Status(_))
        ));
        assert_eq!(parse_line(r#"{"event":"new_thing"}"#), Some(Event::Other));
    }

    #[test]
    fn a_command_is_one_line_with_its_req() {
        let line = command_line("sign_in", 5, json!({"email": "a@b.co", "password": "p"}));
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
        let v: Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(
            v,
            json!({"cmd": "sign_in", "req": 5, "email": "a@b.co", "password": "p"})
        );
    }
}
