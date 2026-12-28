//! The shell reads the device list through the service's local HTTP port
//! (`GET /v1/devices`, `GET /v1/states`, `GET /v1/info`) and switches power
//! (`POST /v1/devices/{id}/control`), with a token the service gives the shell over stdio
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

/// One switchable or measuring part of a device. `element` is the service's channel number, sent
/// back to switch just this channel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Channel {
    pub element: i64,
    pub label: String,
    /// `on`, `off` or `unknown`.
    pub power: &'static str,
    /// `Some(false)`: the service takes it as done without the device having said so.
    pub confirmed: Option<bool>,
}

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
    pub channels: Vec<Channel>,
    /// The service's words (`power`, `sensor`, ...): only `power` gets a switch.
    pub capabilities: Vec<String>,
    /// As the service says it; `None` when it does not know.
    pub online: Option<bool>,
    /// Has the device itself said its state since the location was opened; `None` from a service
    /// that cannot tell, and for sensors.
    pub reported: Option<bool>,
    /// The service is asking it right now.
    pub pending: Option<bool>,
    /// `Some(false)`: asked several times and heard nothing.
    pub reachable: Option<bool>,
    /// Power per channel as the service reports it, keyed by element number. For the
    /// programming window only: its devices may report a state without listing channels.
    #[serde(skip)]
    pub on: std::collections::BTreeMap<String, bool>,
    /// 0 to 100, when the service reports one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
}

/// What the Devices screen lists.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub devices: Vec<Device>,
    /// The name of the open location; `None` when none is open or the service does not say.
    pub location: Option<String>,
    pub location_id: Option<String>,
    /// Every location of the account; empty from a service that cannot say.
    pub locations: Vec<Location>,
    /// The service said the account has no location at all: `locations` being empty is not enough.
    pub no_locations: bool,
}

/// One location (home) of the account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub id: String,
    pub name: String,
    pub device_count: Option<u64>,
}

/// Which location is open, and which there are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    pub name: Option<String>,
    pub id: Option<String>,
    pub locations: Vec<Location>,
    /// `locations` answered with an empty list.
    pub none: bool,
}

/// The one place that knows the service's words for locations: `GET /v1/info`
/// (`location` a name, `current_location` `{id,name}`, `locations`) and the reply to the stdio
/// command `locations` (`locations`, `current` an id). A service without them gives a name at
/// most.
pub fn place_of(body: &Value) -> Place {
    let text = |v: &Value| {
        v.as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    let locations: Vec<Location> = body
        .get("locations")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|l| {
                    let id = text(l.get("id")?)?;
                    Some(Location {
                        name: l.get("name").and_then(text).unwrap_or_else(|| id.clone()),
                        device_count: l.get("deviceCount").and_then(Value::as_u64),
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let current = body.get("current_location");
    let id = current
        .and_then(|c| c.get("id"))
        .and_then(text)
        .or_else(|| body.get("current").and_then(text));
    let name = current
        .and_then(|c| c.get("name"))
        .and_then(text)
        .or_else(|| body.get("location").and_then(text))
        .or_else(|| {
            let open = locations.iter().find(|l| Some(&l.id) == id.as_ref())?;
            Some(open.name.clone())
        });
    let none = body
        .get("locations")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    Place {
        name,
        id,
        locations,
        none,
    }
}

/// The channels of one `/v1/devices` entry in element order, each with its own state from `on`
/// (`{"<element>": bool}`). A switch's channel nobody named is "Nút n": the service's `index`,
/// else its place in element order (element numbers are internal ones).
fn channels(device: &Value, on: Option<&Value>, confirmed: Option<&Value>) -> Vec<Channel> {
    let Some(list) = device.get("channels").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut list: Vec<(i64, &Value)> = list
        .iter()
        .filter_map(|c| Some((c.get("element")?.as_i64()?, c)))
        .collect();
    list.sort_by_key(|(element, _)| *element);
    let many = list.len() > 1;
    (1..)
        .zip(list)
        .map(|(place, (element, c))| {
            let power = match on
                .and_then(|on| on.get(element.to_string()))
                .and_then(Value::as_bool)
            {
                Some(true) => "on",
                Some(false) => "off",
                None => "unknown",
            };
            let label = c.get("label").and_then(Value::as_str).unwrap_or("");
            let unnamed = label.is_empty() || label == format!("Kênh {element}");
            let label = if many && unnamed {
                let index = c.get("index").and_then(Value::as_i64).unwrap_or(place);
                format!("Nút {index}")
            } else {
                label.to_string()
            };
            Channel {
                element,
                label,
                power,
                confirmed: confirmed
                    .and_then(|c| c.get(element.to_string()))
                    .and_then(Value::as_bool),
            }
        })
        .collect()
}

/// `GET /v1/devices` joined with `GET /v1/states`.
pub fn join(devices: &Value, states: &Value) -> Vec<Device> {
    let Some(list) = devices.get("devices").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|d| {
            let id = d.get("id")?.as_str()?.to_string();
            let flag = |name: &str| {
                states
                    .pointer(&format!("/states/{id}/{name}"))
                    .and_then(Value::as_bool)
            };
            let (reported, pending) = (flag("reported"), flag("pending"));
            let power = match states
                .pointer(&format!("/states/{id}/on"))
                .and_then(Value::as_object)
            {
                Some(on) if !on.is_empty() => {
                    if on.values().any(|v| v.as_bool() == Some(true)) {
                        "on"
                    } else if reported == Some(false) {
                        // Heard from only in part: the rest may well be on.
                        "unknown"
                    } else {
                        "off"
                    }
                }
                _ => "unknown",
            };
            Some(Device {
                online: d.get("online").and_then(Value::as_bool),
                reported,
                pending,
                reachable: states
                    .pointer(&format!("/states/{id}/reachable"))
                    .and_then(Value::as_bool)
                    .or_else(|| d.get("reachable").and_then(Value::as_bool)),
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
                channels: channels(
                    d,
                    states.pointer(&format!("/states/{id}/on")),
                    states.pointer(&format!("/states/{id}/confirmed")),
                ),
                on: states
                    .pointer(&format!("/states/{id}/on"))
                    .and_then(Value::as_object)
                    .map(|on| {
                        on.iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_bool()?)))
                            .collect()
                    })
                    .unwrap_or_default(),
                brightness: states
                    .pointer(&format!("/states/{id}/brightness"))
                    .and_then(Value::as_f64),
                capabilities: d
                    .get("capabilities")
                    .and_then(Value::as_array)
                    .map(|c| {
                        c.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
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

    #[test]
    fn online_is_only_what_the_service_says() {
        let devices = json!({"devices": [
            {"id": "a", "online": true}, {"id": "b", "online": false},
            {"id": "c", "online": null}, {"id": "d"}
        ]});
        let online: Vec<_> = join(&devices, &json!({}))
            .iter()
            .map(|d| d.online)
            .collect();
        assert_eq!(online, [Some(true), Some(false), None, None]);
    }

    /// The service names an unnamed channel after its internal element number ("Kênh 24"); the
    /// person knows the buttons as 1 to 4.
    #[test]
    fn unnamed_channels_of_a_switch_are_numbered_in_element_order() {
        let named = |channels: Value| {
            let list = join(
                &json!({"devices": [{"id": "s", "channels": channels}]}),
                &json!({}),
            );
            list[0]
                .channels
                .iter()
                .map(|c| (c.element, c.label.clone()))
                .collect::<Vec<_>>()
        };
        let pairs = |list: &[(i64, &str)]| {
            list.iter()
                .map(|(e, l)| (*e, l.to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            named(json!([
                {"element": 26, "label": "Kênh 26"}, {"element": 24, "label": "Kênh 24"},
                {"element": 25, "label": "Quạt"}, {"element": 27, "label": null}
            ])),
            pairs(&[(24, "Nút 1"), (25, "Quạt"), (26, "Nút 3"), (27, "Nút 4")])
        );
        // A newer service counts them itself.
        assert_eq!(
            named(json!([{"element": 24, "index": 2, "label": null}, {"element": 25, "index": 1}])),
            pairs(&[(24, "Nút 2"), (25, "Nút 1")])
        );
        // One channel is the device itself: nothing to number.
        assert_eq!(
            named(json!([{"element": 3, "label": "Đèn AT20"}])),
            pairs(&[(3, "Đèn AT20")])
        );
    }

    /// Since the location was opened a device may not have said anything yet: a channel without a
    /// value is unknown, never off, and a device heard from only in part is not "off".
    #[test]
    fn what_was_not_reported_is_unknown() {
        let devices = json!({"devices": [
            {"id": "a", "reported": false, "channels": [{"element": 1}, {"element": 2}]},
            {"id": "b", "reported": false, "channels": [{"element": 1}, {"element": 2}]},
            {"id": "c", "reported": true, "channels": [{"element": 1}]},
            {"id": "d", "channels": [{"element": 1}]}
        ]});
        let states = json!({"states": {
            "a": {"reported": false, "pending": true},
            "b": {"on": {"1": false}, "reported": false, "pending": false},
            "c": {"on": {"1": false}, "reported": true, "pending": false},
            "d": {"on": {"1": false}}
        }});
        let list = join(&devices, &states);
        let seen: Vec<_> = list
            .iter()
            .map(|d| (d.power, d.reported, d.pending))
            .collect();
        assert_eq!(
            seen,
            [
                ("unknown", Some(false), Some(true)),
                ("unknown", Some(false), Some(false)),
                ("off", Some(true), Some(false)),
                ("off", None, None),
            ]
        );
        assert_eq!(list[1].channels[1].power, "unknown");
    }

    #[test]
    fn each_channel_says_whether_the_device_confirmed_its_value() {
        let devices = json!({"devices": [{"id": "s", "channels": [
            {"element": 1}, {"element": 2}, {"element": 3}
        ]}]});
        let states = json!({"states": {"s": {
            "on": {"1": true, "2": false, "3": true},
            "confirmed": {"1": false, "2": true}
        }}});
        let list = join(&devices, &states);
        let confirmed: Vec<_> = list[0].channels.iter().map(|c| c.confirmed).collect();
        assert_eq!(confirmed, [Some(false), Some(true), None]);
    }

    #[test]
    fn reachable_is_read_from_the_states_or_the_devices() {
        let devices = json!({"devices": [
            {"id": "a", "reachable": false}, {"id": "b", "reachable": true},
            {"id": "c", "reachable": true}, {"id": "d"}
        ]});
        let states = json!({"states": {"c": {"reachable": false}}});
        let reachable: Vec<_> = join(&devices, &states)
            .iter()
            .map(|d| d.reachable)
            .collect();
        assert_eq!(reachable, [Some(false), Some(true), Some(false), None]);
    }

    #[test]
    fn locations_are_read_from_either_service() {
        let new = place_of(&json!({
            "location": "Test", "current_location": {"id": "h1", "name": "Test"},
            "locations": [{"id": "h1", "name": "Test", "deviceCount": 3}, {"id": "h2"}, {"name": "no id"}]
        }));
        assert_eq!(
            (new.name.as_deref(), new.id.as_deref()),
            (Some("Test"), Some("h1"))
        );
        let listed: Vec<_> = new
            .locations
            .iter()
            .map(|l| (l.id.as_str(), l.name.as_str(), l.device_count))
            .collect();
        assert_eq!(listed, [("h1", "Test", Some(3)), ("h2", "h2", None)]);
        let asked =
            place_of(&json!({"current": "h1", "locations": [{"id": "h1", "name": "Test"}]}));
        assert_eq!(asked.name.as_deref(), Some("Test"));
        let old = place_of(&json!({"location": "Lab"}));
        assert_eq!(old.name.as_deref(), Some("Lab"));
        assert!(old.id.is_none() && old.locations.is_empty());
        assert_eq!(
            place_of(&json!({"current_location": null, "current": null})),
            Place::default()
        );
    }

    #[test]
    fn each_channel_keeps_its_own_state_and_the_capabilities_are_passed_on() {
        let devices = json!({"devices": [
            {"id": "s", "kind": "switch", "capabilities": ["power"], "channels": [
                {"element": 1, "label": "Board"}, {"element": 2, "label": "Fan"}, {"element": 3},
                {"label": "no element"}
            ]},
            {"id": "t", "kind": "sensor"}
        ]});
        let states = json!({"states": {"s": {"on": {"1": true, "2": false}}}});
        let list = join(&devices, &states);
        let channels: Vec<_> = list[0]
            .channels
            .iter()
            .map(|c| (c.element, c.label.as_str(), c.power))
            .collect();
        assert_eq!(
            channels,
            [
                (1, "Board", "on"),
                (2, "Fan", "off"),
                (3, "Nút 3", "unknown")
            ]
        );
        assert_eq!(list[0].capabilities, ["power"]);
        assert!(list[1].channels.is_empty() && list[1].capabilities.is_empty());
    }
}
