//! Where a remembered session lives on this computer.
//!
//! The refresh token goes to the operating system's secret store (macOS Keychain, Windows
//! Credential Manager) under service `vn.thingedu.thingblock`, account = the person's `sub`.
//! Next to it, in the app's data directory, sits a small profile (`sub`, `kind`, `displayName`;
//! no roles, no token) so the home screen can show "{name} · Ngoại tuyến" without a network.
//! Both exist only while "Ghi nhớ tôi" is on.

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

/// What is kept for display while offline. Deliberately without `roles`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub sub: String,
    pub kind: Kind,
    pub display_name: Option<String>,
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
        std::fs::write(&tmp, serde_json::to_vec(profile)?)?;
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
    }

    impl FakeStore {
        pub fn get(&self, account: &str) -> Option<String> {
            self.items.lock().unwrap().get(account).cloned()
        }
        pub fn len(&self) -> usize {
            self.items.lock().unwrap().len()
        }
        fn check(&self) -> Result<(), StoreError> {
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
