//! The staged device service package is checked against its manifest before it is ever started
//! (`scripts/stage-device-service.sh` writes `MANIFEST.sha256` after copying the pinned package).
//! A package that was changed, is missing a file, has an extra one, or belongs to the other
//! profile is not started: the Devices tile stays hidden.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub const MANIFEST: &str = "MANIFEST.sha256";

#[derive(Debug, PartialEq, Eq)]
pub enum ManifestError {
    Missing,
    Unreadable,
    /// The profile written at staging time is not the one this build expects.
    WrongProfile(String),
    /// A listed file is absent or different, or the folder holds a file the manifest does not know.
    Changed(String),
}

pub struct Manifest {
    pub profile: String,
    pub entries: BTreeMap<String, String>,
}

pub fn parse(text: &str) -> Option<Manifest> {
    let mut profile = None;
    let mut entries = BTreeMap::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("# profile:") {
            profile = Some(p.trim().to_string());
        } else if line.starts_with('#') || line.trim().is_empty() {
            continue;
        } else {
            let (hash, path) = line.split_once("  ")?;
            if hash.len() != 64 || path.is_empty() || path.starts_with('/') || path.contains("..") {
                return None;
            }
            entries.insert(path.to_string(), hash.to_string());
        }
    }
    Some(Manifest {
        profile: profile?,
        entries,
    })
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn files_in(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files_in(&path, base, out)?;
        } else {
            out.push(path.strip_prefix(base).expect("under base").to_path_buf());
        }
    }
    Ok(())
}

/// Check `dir` against its manifest and the profile this build expects.
pub fn verify(dir: &Path, expected_profile: &str) -> Result<(), ManifestError> {
    let text = std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ManifestError::Missing
        } else {
            ManifestError::Unreadable
        }
    })?;
    let manifest = parse(&text).ok_or(ManifestError::Unreadable)?;
    if manifest.profile != expected_profile {
        return Err(ManifestError::WrongProfile(manifest.profile));
    }
    let mut present = Vec::new();
    files_in(dir, dir, &mut present).map_err(|_| ManifestError::Unreadable)?;
    for path in present {
        let name = path.to_string_lossy().to_string();
        if name == MANIFEST {
            continue;
        }
        let Some(want) = manifest.entries.get(&name) else {
            return Err(ManifestError::Changed(format!("unexpected file {name}")));
        };
        match sha256_file(&dir.join(&path)) {
            Ok(got) if &got == want => {}
            _ => return Err(ManifestError::Changed(name)),
        }
    }
    for name in manifest.entries.keys() {
        if !dir.join(name).is_file() {
            return Err(ManifestError::Changed(format!("missing file {name}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged(profile: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        std::fs::write(dir.path().join("bin/service"), b"#!/bin/sh\n").unwrap();
        std::fs::write(dir.path().join("lib.jar"), b"jar").unwrap();
        let mut text = format!("# profile: {profile}\n# source-commit: abc\n");
        for (name, body) in [("bin/service", &b"#!/bin/sh\n"[..]), ("lib.jar", b"jar")] {
            let hash: String = Sha256::digest(body)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            text.push_str(&format!("{hash}  {name}\n"));
        }
        std::fs::write(dir.path().join(MANIFEST), text).unwrap();
        dir
    }

    #[test]
    fn an_untouched_package_of_the_expected_profile_passes() {
        assert_eq!(verify(staged("test").path(), "test"), Ok(()));
    }

    #[test]
    fn the_other_profile_is_refused_before_anything_is_hashed() {
        assert_eq!(
            verify(staged("test").path(), "release"),
            Err(ManifestError::WrongProfile("test".into()))
        );
        assert_eq!(
            verify(staged("release").path(), "test"),
            Err(ManifestError::WrongProfile("release".into()))
        );
    }

    #[test]
    fn a_changed_missing_or_extra_file_is_refused() {
        let dir = staged("test");
        std::fs::write(dir.path().join("lib.jar"), b"tampered").unwrap();
        assert_eq!(
            verify(dir.path(), "test"),
            Err(ManifestError::Changed("lib.jar".into()))
        );

        let dir = staged("test");
        std::fs::remove_file(dir.path().join("lib.jar")).unwrap();
        assert!(
            matches!(verify(dir.path(), "test"), Err(ManifestError::Changed(m)) if m.contains("missing"))
        );

        let dir = staged("test");
        std::fs::write(dir.path().join("profile-test-9.jar"), b"x").unwrap();
        assert!(
            matches!(verify(dir.path(), "test"), Err(ManifestError::Changed(m)) if m.contains("unexpected"))
        );
    }

    #[test]
    fn no_manifest_or_a_broken_one_is_refused() {
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(verify(empty.path(), "test"), Err(ManifestError::Missing));
        std::fs::write(empty.path().join(MANIFEST), "not a manifest\n").unwrap();
        assert_eq!(verify(empty.path(), "test"), Err(ManifestError::Unreadable));
        std::fs::write(
            empty.path().join(MANIFEST),
            "# profile: test\n0000  ../escape\n",
        )
        .unwrap();
        assert_eq!(verify(empty.path(), "test"), Err(ManifestError::Unreadable));
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    /// Checks a staged or bundled package by hand:
    /// `THINGEDU_BUNDLE_DIR=.../ThingEdu.app/Contents/Resources/device-service cargo test real_bundle -- --ignored`
    #[test]
    #[ignore = "needs a built bundle (THINGEDU_BUNDLE_DIR)"]
    fn real_bundle_passes_its_manifest() {
        let dir = std::env::var_os("THINGEDU_BUNDLE_DIR").expect("THINGEDU_BUNDLE_DIR");
        let profile = std::env::var("THINGEDU_EXPECT_PROFILE").unwrap_or_else(|_| "test".into());
        assert_eq!(verify(Path::new(&dir), &profile), Ok(()));
    }
}
