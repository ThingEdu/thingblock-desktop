//! The shell reads the device list through the service's local HTTP port, read-only
//! (`GET /v1/devices`, `GET /v1/states`), with a token the service gives the shell over stdio
//! (`local_token`, contract 5.1): no pairing window, no HTTP pairing. The token lives in Rust
//! memory only, appears in exactly one reply line, is never logged and never reaches the webview;
//! the screen says just "ThingEdu Desktop".

use serde::Serialize;
use serde_json::Value;

/// The name the shell's token carries in the service's pairing list.
pub const APP_NAME: &str = "ThingEdu Desktop";
/// Entries of this app start like this; the shell revokes them at sign-out. The shell never
/// approves a pairing request of this name (it never pairs over HTTP).
pub const APP_PREFIX: &str = "ThingEdu Desktop";

/// What the home screen may show of one device. No ids that matter outside, no token.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub room: Option<String>,
    /// `on`, `off` or `unknown`: for devices with channels, `on` when any channel is on.
    pub power: &'static str,
}

/// `GET /v1/devices` joined with `GET /v1/states`.
pub fn join(devices: &Value, states: &Value) -> Vec<Device> {
    let Some(list) = devices.get("devices").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|d| {
            let id = d.get("id")?.as_str()?.to_string();
            let power = match states
                .pointer(&format!("/states/{id}/on"))
                .and_then(Value::as_object)
            {
                Some(on) if !on.is_empty() => {
                    if on.values().any(|v| v.as_bool() == Some(true)) {
                        "on"
                    } else {
                        "off"
                    }
                }
                _ => "unknown",
            };
            Some(Device {
                name: d
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string(),
                kind: d
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                room: d.get("room").and_then(Value::as_str).map(str::to_string),
                power,
                id,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_list_joins_devices_with_their_state() {
        let devices = json!({"devices": [
            {"id": "l1", "name": "Den", "kind": "light", "room": "Lab", "channels": [{"element": 1, "label": "x"}], "capabilities": ["power"]},
            {"id": "s2", "name": "Cong tac", "kind": "switch", "room": null, "channels": [{"element": 1}, {"element": 2}]},
            {"id": "t3", "name": "Cam bien", "kind": "sensor", "channels": []},
            {"id": "z9", "kind": "plug"}
        ]});
        let states = json!({"states": {"l1": {"on": {"1": false}}, "s2": {"on": {"1": false, "2": true}}, "t3": {"temperature": 27.5}}});
        let list = join(&devices, &states);
        let power: Vec<_> = list.iter().map(|d| (d.id.as_str(), d.power)).collect();
        assert_eq!(
            power,
            [
                ("l1", "off"),
                ("s2", "on"),
                ("t3", "unknown"),
                ("z9", "unknown")
            ]
        );
        assert_eq!(list[0].room.as_deref(), Some("Lab"));
        assert_eq!(list[3].name, "z9", "a nameless device shows its id");
        assert!(join(&json!({}), &json!({})).is_empty());
    }
}
