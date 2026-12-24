//! What the home screen asks the programming window to do next (ADR-11 D6, ADR-12 D6): program a
//! device, or open a saved project.
//!
//! The shell holds ONE intent. A new one replaces it, whatever its kind. Each kind has its own
//! command to take it (`editor_devices_take_intent`, `cloud_take_open`), so the two parts of the
//! page cannot take each other's. Taking removes it. An intent belongs to the account it was set
//! for, and goes with a sign-out, another account or the closed window.

use std::sync::Mutex;

/// The page is told with a fixed string: no id or title is ever put into script text. The page
/// also looks for itself, when a project has loaded and when its window gets the focus.
pub const NOTIFY_SCRIPT: &str = "window.dispatchEvent(new Event('thingedu:intent'))";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIntent {
    pub id: String,
    pub element: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectIntent {
    /// The shell's card for this project (see `projects`).
    pub doc: String,
    pub title: String,
    /// The `.tb` file.
    pub content: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Device(DeviceIntent),
    Project(ProjectIntent),
}

#[derive(Default)]
pub struct IntentSlot(Mutex<Option<(String, Intent)>>);

impl IntentSlot {
    /// Keep `intent` for the account `sub`, in place of any other.
    pub fn set(&self, sub: &str, intent: Intent) {
        *self.0.lock().unwrap() = Some((sub.to_string(), intent));
    }

    pub fn take_device(&self, sub: Option<&str>) -> Option<DeviceIntent> {
        self.take(sub, |intent| match intent {
            Intent::Device(d) => Some(d.clone()),
            Intent::Project(_) => None,
        })
    }

    pub fn take_project(&self, sub: Option<&str>) -> Option<ProjectIntent> {
        self.take(sub, |intent| match intent {
            Intent::Project(p) => Some(p.clone()),
            Intent::Device(_) => None,
        })
    }

    /// Look and remove under one lock. An intent of another account is dropped, one of the other
    /// kind stays.
    fn take<T>(&self, sub: Option<&str>, pick: impl Fn(&Intent) -> Option<T>) -> Option<T> {
        let mut slot = self.0.lock().unwrap();
        let (owner, intent) = slot.as_ref()?;
        if Some(owner.as_str()) != sub {
            *slot = None;
            return None;
        }
        let taken = pick(intent)?;
        *slot = None;
        Some(taken)
    }

    /// Who is signed in now (`None`: nobody): an intent of anybody else is dropped.
    pub fn keep_only(&self, sub: Option<&str>) {
        let mut slot = self.0.lock().unwrap();
        if slot.as_ref().is_some_and(|(o, _)| Some(o.as_str()) != sub) {
            *slot = None;
        }
    }

    pub fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> Intent {
        Intent::Device(DeviceIntent {
            id: id.into(),
            element: Some(2),
        })
    }

    fn project(doc: &str) -> Intent {
        Intent::Project(ProjectIntent {
            doc: doc.into(),
            title: "Xe".into(),
            content: vec![80, 75],
        })
    }

    #[test]
    fn an_intent_is_taken_once() {
        let slot = IntentSlot::default();
        slot.set("tu_a", device("at20"));
        assert_eq!(
            slot.take_device(Some("tu_a")),
            Some(DeviceIntent {
                id: "at20".into(),
                element: Some(2)
            })
        );
        assert_eq!(slot.take_device(Some("tu_a")), None);
    }

    #[test]
    fn each_kind_is_taken_by_its_own_command_only() {
        let slot = IntentSlot::default();
        slot.set("tu_a", device("at20"));
        assert_eq!(slot.take_project(Some("tu_a")), None);
        assert!(
            slot.take_device(Some("tu_a")).is_some(),
            "left in place by the other command"
        );
        slot.set("tu_a", project("d1"));
        assert_eq!(slot.take_device(Some("tu_a")), None);
        assert_eq!(
            slot.take_project(Some("tu_a")).map(|p| p.doc),
            Some("d1".into())
        );
    }

    #[test]
    fn a_new_intent_replaces_the_old_one_whatever_its_kind() {
        let slot = IntentSlot::default();
        slot.set("tu_a", device("at20"));
        slot.set("tu_a", project("d1"));
        assert_eq!(slot.take_device(Some("tu_a")), None);
        assert!(slot.take_project(Some("tu_a")).is_some());
        assert_eq!(slot.take_device(Some("tu_a")), None);
    }

    #[test]
    fn nobody_but_the_account_it_was_set_for_gets_it() {
        let slot = IntentSlot::default();
        slot.set("tu_a", project("d1"));
        assert_eq!(slot.take_project(Some("tu_b")), None);
        assert_eq!(slot.take_project(Some("tu_a")), None, "gone for good");

        slot.set("tu_a", device("at20"));
        assert_eq!(slot.take_device(None), None);

        slot.set("tu_a", device("at20"));
        slot.keep_only(Some("tu_a"));
        slot.keep_only(None);
        assert_eq!(slot.take_device(Some("tu_a")), None);
    }
}
