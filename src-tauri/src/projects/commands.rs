//! The webview-facing side of `projects`: `cloud_*` for the programming window,
//! `projects_*` for the home window (`capabilities/*.json`, ADR-11 D6).

use std::path::{Path, PathBuf};

use base64::Engine;
use serde::Serialize;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use super::client::{Listing, ProjectsClient, Summary, Timing};
use super::{CloudState, Problem, Projects, SaveRequest, Saved};
use crate::editor_intent::{Intent, IntentSlot};
use crate::identity::commands::IdentityState;
use crate::project_file;
use crate::windows::{self, EDITOR, HOME};

pub fn install(app: &AppHandle) {
    let client = app
        .state::<IdentityState>()
        .identity
        .client()
        .map(|account| {
            ProjectsClient::new(
                account.base().clone(),
                env!("CARGO_PKG_VERSION"),
                Timing::default(),
            )
        });
    app.manage(Projects::new(client));
}

fn only(window: &WebviewWindow, label: &str) -> Result<(), Problem> {
    (window.label() == label)
        .then_some(())
        .ok_or_else(|| Problem::code("not_allowed"))
}

#[tauri::command]
pub async fn cloud_state(
    app: AppHandle,
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
) -> Result<CloudState, Problem> {
    only(&window, EDITOR)?;
    let foreign = windows::caller(&app).await.foreign;
    Ok(projects.cloud_state(&identity.identity, foreign).await)
}

fn header(request: &Request<'_>, name: &str) -> Option<String> {
    Some(request.headers().get(name)?.to_str().ok()?.to_string())
}

/// The title travels percent-encoded: headers are ASCII.
fn decoded(value: &str) -> Option<String> {
    project_file::decode_path_header(value)?
        .into_os_string()
        .into_string()
        .ok()
}

/// The raw `.tb` bytes as the body; see `cloud-bridge.ts` of the editor for the headers.
#[tauri::command]
pub async fn cloud_save(
    app: AppHandle,
    window: WebviewWindow,
    request: Request<'_>,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
) -> Result<Saved, Problem> {
    only(&window, EDITOR)?;
    let invalid = || Problem::code("VALIDATION_FAILED");
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(invalid());
    };
    let overwrite_rev = match header(&request, "x-project-overwrite-rev") {
        Some(rev) => Some(rev.parse().map_err(|_| invalid())?),
        None => None,
    };
    let save = SaveRequest {
        title: header(&request, "x-project-title")
            .and_then(|t| decoded(&t))
            .ok_or_else(invalid)?,
        doc: header(&request, "x-project-doc"),
        overwrite_rev,
    };
    let foreign = windows::caller(&app).await.foreign;
    projects
        .save(&identity.identity, foreign, save, bytes)
        .await
}

#[derive(Serialize)]
pub struct OpenProject {
    doc: String,
    title: String,
    /// Base64 of the `.tb`.
    content: String,
}

/// The project chosen on the home screen, once. The page asks about unsaved work itself.
#[tauri::command]
pub async fn cloud_take_open(
    app: AppHandle,
    window: WebviewWindow,
    intents: State<'_, IntentSlot>,
) -> Result<Option<OpenProject>, Problem> {
    only(&window, EDITOR)?;
    let caller = windows::caller(&app).await;
    if caller.foreign {
        return Ok(None);
    }
    Ok(intents
        .take_project(windows::signed_in_sub(&caller.shell))
        .map(|p| OpenProject {
            doc: p.doc,
            title: p.title,
            content: base64::engine::general_purpose::STANDARD.encode(p.content),
        }))
}

#[tauri::command]
pub async fn projects_list(
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
) -> Result<Listing, Problem> {
    only(&window, HOME)?;
    projects.list(&identity.identity).await
}

#[tauri::command]
pub async fn projects_rename(
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
    id: String,
    title: String,
) -> Result<Summary, Problem> {
    only(&window, HOME)?;
    projects.rename(&identity.identity, &id, &title).await
}

#[tauri::command]
pub async fn projects_delete(
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
    id: String,
) -> Result<(), Problem> {
    only(&window, HOME)?;
    projects.delete(&identity.identity, &id).await
}

/// A file name from a project's title: nothing that a file system refuses or reads as a path.
pub fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_matches('.').trim();
    format!("{}.tb", if name.is_empty() { "ThingBlock" } else { name })
}

/// Written beside the target first, so that a failed write never leaves half a file over an
/// older one.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part: PathBuf = path.to_path_buf();
    part.set_extension("tb.part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// "Tải về máy": `saved` or `cancelled`.
#[tauri::command]
pub async fn projects_download(
    app: AppHandle,
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
    id: String,
    title: String,
) -> Result<&'static str, Problem> {
    only(&window, HOME)?;
    let (content, _) = projects.content(&identity.identity, &id).await?;
    let mut dialog = app
        .dialog()
        .file()
        .add_filter("ThingBlock", &["tb"])
        .set_file_name(file_name(&title));
    if let Some(dir) = project_file::default_dir(&app) {
        dialog = dialog.set_directory(dir);
    }
    let Some(chosen) = dialog.blocking_save_file() else {
        return Ok("cancelled");
    };
    let path = chosen
        .into_path()
        .map_err(|_| Problem::code("write_failed"))?;
    let path = project_file::with_project_extension(path);
    write_whole(&path, &content.bytes).map_err(|e| {
        log::warn!("could not write a downloaded project: {e}");
        Problem::code("write_failed")
    })?;
    project_file::remember_dir(&app, &path);
    Ok("saved")
}

/// "Huỷ" while a project is being fetched.
#[tauri::command]
pub fn projects_cancel_open(
    window: WebviewWindow,
    projects: State<'_, Projects>,
) -> Result<(), Problem> {
    only(&window, HOME)?;
    projects.cancel_open();
    Ok(())
}

/// Open a saved project in the programming window.
#[tauri::command]
pub async fn projects_open(
    app: AppHandle,
    window: WebviewWindow,
    identity: State<'_, IdentityState>,
    projects: State<'_, Projects>,
    id: String,
    title: String,
) -> Result<(), Problem> {
    only(&window, HOME)?;
    let round = projects.cancel_round();
    let intent = projects.open(&identity.identity, &id, &title).await?;
    windows::open_editor_for(&app, Some(Intent::Project(intent)), || {
        projects.cancel_round() == round
    })
    .await
    .map_err(|code| Problem::code(&code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_never_names_a_path() {
        assert_eq!(file_name("Xe dò line"), "Xe dò line.tb");
        assert_eq!(file_name("../a/b"), "a b.tb");
        assert_eq!(file_name(" .. "), "ThingBlock.tb");
        assert_eq!(file_name("a:b\\c"), "a b c.tb");
    }

    #[test]
    fn a_download_replaces_the_old_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Xe.tb");
        std::fs::write(&path, b"old").unwrap();
        write_whole(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
