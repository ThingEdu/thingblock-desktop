//! How the `thingblock-link` helper is started.
//!
//! The helper binary sits in the app bundle (`Contents/MacOS/`, where Tauri puts sidecars), so
//! LaunchServices files the helper's process under the bundle too and gives it the app's own
//! bundle id. Then `tell application id "com.thingblock.desktop" to quit` — and anything else
//! that addresses the app by id — can land on the helper instead of the app: the helper quits,
//! the app gets nothing and keeps running without a flasher.
//!
//! LaunchServices decides by the path the process was started from, so on macOS the helper is
//! started through a symlink kept outside the bundle. The process is the same binary, but it
//! has no bundle and no id of its own.

use std::path::{Path, PathBuf};

/// What to do when the helper dies while the app is still running.
#[derive(Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Start it again.
    Restart,
    /// It keeps dying; tell the user instead of looping.
    TellUser,
}

/// A helper that ran at least this long was healthy; its death starts a new count.
pub const HEALTHY_RUN: std::time::Duration = std::time::Duration::from_secs(60);

/// One automatic restart per streak of failures: a helper that dies right after being started
/// again is not going to be fixed by starting it a third time.
pub fn recovery(restarts_in_a_row: u32) -> Recovery {
    if restarts_in_a_row == 0 {
        Recovery::Restart
    } else {
        Recovery::TellUser
    }
}

/// A path to start the helper binary `real` from that LaunchServices does not tie to the app
/// bundle: a symlink named like the binary inside `dir`, (re)pointed at `real`.
#[cfg(unix)]
pub fn outside_bundle(real: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let link = dir.join(real.file_name().expect("the helper path has a file name"));
    match std::fs::read_link(&link) {
        Ok(current) if current == real => return Ok(link),
        Ok(_) => std::fs::remove_file(&link)?,
        // Something that is not a symlink sits under the helper's name in the app's own folder.
        // Starting from inside the bundle instead would lose the protection, so it is replaced.
        Err(_) if link.symlink_metadata().is_ok_and(|m| m.is_file()) => {
            std::fs::remove_file(&link)?
        }
        Err(_) => {}
    }
    std::os::unix::fs::symlink(real, &link)?;
    Ok(link)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_symlink_points_at_the_real_binary_and_is_reused() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("bundle").join("thingblock-link");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, b"x").unwrap();
        let dir = tmp.path().join("data");

        let link = outside_bundle(&real, &dir).unwrap();
        assert_eq!(link, dir.join("thingblock-link"));
        assert_eq!(std::fs::read_link(&link).unwrap(), real);
        assert_eq!(outside_bundle(&real, &dir).unwrap(), link);
    }

    #[test]
    fn a_stale_symlink_is_repointed() {
        // The app was moved or updated: the old target is gone.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        std::fs::create_dir_all(&dir).unwrap();
        let old = tmp.path().join("old").join("thingblock-link");
        std::os::unix::fs::symlink(&old, dir.join("thingblock-link")).unwrap();
        let new = tmp.path().join("new").join("thingblock-link");

        let link = outside_bundle(&new, &dir).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), new);
    }

    #[test]
    fn a_plain_file_in_the_way_is_replaced_by_the_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("thingblock-link"), b"left over").unwrap();
        let real = tmp.path().join("bundle").join("thingblock-link");

        let link = outside_bundle(&real, &dir).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), real);
    }

    #[test]
    fn the_helper_is_restarted_once_then_the_user_is_told() {
        assert_eq!(recovery(0), Recovery::Restart);
        assert_eq!(recovery(1), Recovery::TellUser);
        assert_eq!(recovery(2), Recovery::TellUser);
    }
}
