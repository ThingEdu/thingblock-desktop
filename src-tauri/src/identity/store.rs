//! Where a remembered session lives on this computer.
//!
//! The refresh token goes to the operating system's secret store (macOS Keychain, Windows
//! Credential Manager) under service `vn.thingedu.thingblock`, account = the person's `sub`.
//! Next to it, in the app's data directory, sits a small profile (`sub`, `kind`, `displayName`;
//! no roles, no token) so the home screen can show "{name} · Ngoại tuyến" without a network.
//! The session is always kept: both exist whenever the secret store accepts the sign-in.
//! The Keychain item is one JSON blob (`StoredSession`): the refresh token, the server's retry
//! window and, while a refresh may be in flight, the time of its first send.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::client::Kind;

pub const KEYCHAIN_SERVICE: &str = "vn.thingedu.thingblock";
const PROFILE_FILE: &str = "identity-profile.json";

#[derive(Debug)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The secret store. A failure (locked, denied, no store on this machine) is never fatal: the
/// caller falls back to "not remembered".
pub trait SecretStore: Send + Sync {
    fn save(&self, account: &str, secret: &str) -> Result<(), StoreError>;
    /// `Ok(None)` when there is no item for `account`.
    fn load(&self, account: &str) -> Result<Option<String>, StoreError>;
    fn delete(&self, account: &str) -> Result<(), StoreError>;
}

pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|e| StoreError(e.to_string()))
    }
}

impl SecretStore for KeyringStore {
    fn save(&self, account: &str, secret: &str) -> Result<(), StoreError> {
        Self::entry(account)?
            .set_password(secret)
            .map_err(|e| StoreError(e.to_string()))
    }

    fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
        match Self::entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(StoreError(e.to_string())),
        }
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(StoreError(e.to_string())),
        }
    }
}

/// What the secret store holds for one session. The refresh token never appears in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub refresh: String,
    /// `refreshRetryWindowSec` of the last token answer (0..=600; 20 when the server sent none).
    pub window_sec: u32,
    /// Epoch ms of the first send of a refresh that has not been answered yet. Written before the
    /// request leaves, so a restart in the middle can tell whether a re-send is still allowed.
    pub first_send_ms: Option<i64>,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoredSession(<redacted>)")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blob {
    v: u8,
    refresh: String,
    window: u32,
    first_send_ms: Option<i64>,
}

impl StoredSession {
    pub fn to_blob(&self) -> zeroize::Zeroizing<String> {
        zeroize::Zeroizing::new(
            serde_json::to_string(&Blob {
                v: 1,
                refresh: self.refresh.clone(),
                window: self.window_sec,
                first_send_ms: self.first_send_ms,
            })
            .expect("a blob of strings and numbers serializes"),
        )
    }

    /// A blob written by this version, or a bare refresh token written by an earlier one (which
    /// knew no window: 20).
    pub fn from_blob(raw: &str) -> Self {
        match serde_json::from_str::<Blob>(raw) {
            Ok(b) if b.v == 1 => Self {
                refresh: b.refresh,
                window_sec: if b.window <= 600 { b.window } else { 20 },
                first_send_ms: b.first_send_ms,
            },
            _ => Self {
                refresh: raw.to_string(),
                window_sec: 20,
                first_send_ms: None,
            },
        }
    }
}

/// What is kept for display while offline. Deliberately without `roles`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub sub: String,
    pub kind: Kind,
    pub display_name: Option<String>,
    /// An adult's sign-in e-mail (not a secret, kept owner-only with the rest): the device service
    /// needs it to sign in with the password the person types on the Devices screen. Older files
    /// have none.
    #[serde(default)]
    pub email: Option<String>,
}

pub struct ProfileFile {
    path: PathBuf,
}

impl ProfileFile {
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            path: dir.join(PROFILE_FILE),
        }
    }

    pub fn write(&self, profile: &Profile) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        // A leftover from an earlier run keeps its old mode otherwise.
        let _ = std::fs::remove_file(&tmp);
        // Owner only: it names who signed in on this computer.
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        std::io::Write::write_all(&mut options.open(&tmp)?, &serde_json::to_vec(profile)?)?;
        std::fs::rename(&tmp, &self.path)
    }

    pub fn read(&self) -> Option<Profile> {
        serde_json::from_slice(&std::fs::read(&self.path).ok()?).ok()
    }

    pub fn remove(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    #[cfg(test)]
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
}

#[cfg(test)]
pub mod fake {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::{SecretStore, StoreError};

    /// An in-memory secret store that can be told to fail, like a locked or denied Keychain.
    #[derive(Default)]
    pub struct FakeStore {
        items: Mutex<HashMap<String, String>>,
        pub fail: Mutex<bool>,
        /// Every call waits while this is set: a Keychain box nobody has answered.
        hold: (Mutex<bool>, std::sync::Condvar),
    }

    impl FakeStore {
        pub fn get(&self, account: &str) -> Option<String> {
            self.items.lock().unwrap().get(account).cloned()
        }
        pub fn len(&self) -> usize {
            self.items.lock().unwrap().len()
        }
        pub fn hold(&self, held: bool) {
            *self.hold.0.lock().unwrap() = held;
            self.hold.1.notify_all();
        }
        fn check(&self) -> Result<(), StoreError> {
            let mut held = self.hold.0.lock().unwrap();
            while *held {
                held = self.hold.1.wait(held).unwrap();
            }
            if *self.fail.lock().unwrap() {
                Err(StoreError("denied".into()))
            } else {
                Ok(())
            }
        }
    }

    impl SecretStore for FakeStore {
        fn save(&self, account: &str, secret: &str) -> Result<(), StoreError> {
            self.check()?;
            self.items
                .lock()
                .unwrap()
                .insert(account.into(), secret.into());
            Ok(())
        }
        fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
            self.check()?;
            Ok(self.items.lock().unwrap().get(account).cloned())
        }
        fn delete(&self, account: &str) -> Result<(), StoreError> {
            self.check()?;
            self.items.lock().unwrap().remove(account);
            Ok(())
        }
    }
}

#[cfg(test)]
mod keychain_tests {
    use super::{KeyringStore, SecretStore, KEYCHAIN_SERVICE};

    fn find(account: &str) -> bool {
        std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                account,
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    /// Writes, reads and deletes one item in the real macOS login Keychain and checks with the
    /// `security` tool that it exists only in between. Run by hand:
    /// `cargo test real_keychain -- --ignored --nocapture`.
    #[test]
    #[ignore = "uses the real login Keychain (macOS)"]
    fn real_keychain_item_exists_only_between_save_and_delete() {
        let store = KeyringStore;
        let account = "tu_00000000-0000-0000-0000-evidencetest";
        assert!(!find(account), "left over from an earlier run");
        store.save(account, "not-a-real-token").expect("save");
        println!("after save: item present = {}", find(account));
        assert!(find(account));
        assert_eq!(
            store.load(account).unwrap().as_deref(),
            Some("not-a-real-token")
        );
        store.delete(account).expect("delete");
        println!("after delete: item present = {}", find(account));
        assert!(!find(account));
        assert_eq!(store.load(account).unwrap(), None);
    }

    /// Saving twice for the same account leaves one item holding the second secret.
    #[test]
    #[ignore = "uses the real login Keychain (macOS)"]
    fn real_keychain_save_over_an_existing_item_replaces_it() {
        let store = KeyringStore;
        let account = "tu_00000000-0000-0000-0000-overwritetest";
        assert!(!find(account), "left over from an earlier run");
        store.save(account, "first").expect("first save");
        store.save(account, "second").expect("second save");
        let loaded = store.load(account).unwrap();
        store.delete(account).expect("delete");
        assert_eq!(loaded.as_deref(), Some("second"));
        assert!(!find(account), "a duplicate item was left behind");
    }
}
