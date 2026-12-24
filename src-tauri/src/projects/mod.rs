//! Projects saved to the account (ADR-11 D6). The shell calls the service; the pages never hold
//! a token or its address. Every call is made with the session of the person signed in on the
//! home screen, and what one person opened or saved is never written or shown for another.
//!
//! A "card" (`doc`) is the shell's own name for one project of one account: the programming
//! window gets it from a save or an opened project and gives it back to save over that project.
//! Without a card it is always a new project, so a page that forgets its card makes one more
//! project at worst and never writes over another.

pub mod client;
pub mod commands;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use client::{Failure, Listing, ProjectsClient, Summary};

use crate::editor_intent::ProjectIntent;
use crate::identity::client::{Kind, Secret};
use crate::identity::{Identity, Phase, PublicState};
use crate::windows::signed_in_sub;

/// The service's limit for one project; a larger one is not sent.
const MAX_BYTES: usize = 5 * 1024 * 1024;
/// The access token must have at least this long to live when a call starts.
const MIN_TOKEN_LIFE: Duration = Duration::from_secs(90);

/// A command that did not go through: the service's error code, or `offline`, `other_account`,
/// `off` (the server has no saved projects).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_projects: Option<u64>,
    /// The card made for a new project, to send again so that a retry makes no second one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
}

impl Problem {
    pub fn code(code: &str) -> Self {
        Self {
            code: code.to_string(),
            ..Self::default()
        }
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        let mut problem = Problem::code(failure.code());
        if let Failure::Refused(refusal) = failure {
            problem.rev = refusal.rev;
            problem.updated_at = refusal.updated_at;
        }
        problem
    }
}

/// A server without the feature: switched off, or too old to know the path.
fn is_off(code: &str) -> bool {
    matches!(code, "FEATURE_DISABLED" | "NOT_FOUND")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudState {
    pub can_save: bool,
    pub reason: Option<&'static str>,
    pub account_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub doc: String,
    pub rev: u64,
    pub updated_at: String,
}

/// What the page sends with a save.
#[derive(Debug, Clone, Default)]
pub struct SaveRequest {
    pub title: String,
    pub doc: Option<String>,
    pub overwrite_rev: Option<u64>,
}

#[derive(Debug, Clone)]
struct Card {
    owner: String,
    id: String,
    /// The version the service holds, as far as this app knows; 0 before the first save.
    rev: u64,
}

pub struct Projects {
    client: Option<ProjectsClient>,
    cards: Mutex<HashMap<String, Card>>,
    /// Goes up with every "Huỷ" of the home screen: an open started before it hands over nothing.
    cancels: AtomicU64,
}

/// 36 characters, lower case: the only spelling the service knows.
pub fn is_project_id(id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok_and(|u| u.hyphenated().to_string() == id)
}

/// 1 to 100 characters after trimming, no control characters.
pub fn clean_title(title: &str) -> Option<String> {
    let title = title.trim();
    ((1..=100).contains(&title.chars().count()) && !title.chars().any(char::is_control))
        .then(|| title.to_string())
}

fn label(state: &PublicState) -> Option<String> {
    match state.kind {
        Some(Kind::Adult) => state.email.clone().or_else(|| state.display_name.clone()),
        _ => state.display_name.clone(),
    }
}

impl Projects {
    pub fn new(client: Option<ProjectsClient>) -> Self {
        Self {
            client,
            cards: Mutex::new(HashMap::new()),
            cancels: AtomicU64::new(0),
        }
    }

    fn client(&self) -> Result<&ProjectsClient, Problem> {
        self.client.as_ref().ok_or_else(|| Problem::code("off"))
    }

    /// The token of the person signed in and whose it is.
    async fn session(identity: &Identity) -> Result<(Secret, String, u64), Problem> {
        let gone = |state: &PublicState| match state.state {
            Phase::Guest => Some(Problem::code("AUTH_REQUIRED")),
            Phase::Expired => Some(Problem::code("SESSION_EXPIRED")),
            Phase::SignedIn | Phase::Offline => None,
        };
        if let Some(problem) = gone(&identity.state().await) {
            return Err(problem);
        }
        match identity.token_for(MIN_TOKEN_LIFE).await {
            Some(session) => Ok(session),
            // No usable token: the refresh found the session gone, or there is no network.
            None => Err(gone(&identity.state().await).unwrap_or_else(|| Problem::code("offline"))),
        }
    }

    /// One call with the session's token. `TOKEN_EXPIRED` is refreshed once and sent again (it
    /// was not carried out). `owner` is whose work the call carries: with another account signed
    /// in nothing is sent, and an answer that comes back after the account changed is not used.
    async fn authed<T, F, Fut>(
        identity: &Identity,
        owner: Option<&str>,
        call: F,
    ) -> Result<(T, String), Problem>
    where
        F: Fn(Secret) -> Fut,
        Fut: Future<Output = Result<T, Failure>>,
    {
        let (token, sub, mut generation) = Self::session(identity).await?;
        if owner.is_some_and(|o| o != sub) {
            return Err(Problem::code("other_account"));
        }
        let mut result = call(token).await;
        if matches!(&result, Err(f) if f.code() == "TOKEN_EXPIRED") {
            identity.refresh(true).await;
            let (token, now, again) = Self::session(identity).await?;
            if now != sub {
                return Err(Problem::code("other_account"));
            }
            generation = again;
            result = call(token).await;
        }
        let (current, state) = identity.who().await;
        if signed_in_sub(&state).is_some_and(|now| now != sub) {
            return Err(Problem::code("other_account"));
        }
        match result {
            Ok(value) => {
                if signed_in_sub(&state).is_none() {
                    return Err(Problem::code("SESSION_EXPIRED"));
                }
                Ok((value, sub))
            }
            Err(failure) => {
                // The service does not know this session any more: neither does the app. Only
                // the session that was asked about, never one that has replaced it.
                if current == generation
                    && matches!(failure.code(), "SESSION_EXPIRED" | "AUTH_REQUIRED")
                {
                    identity.expire().await;
                }
                Err(failure.into())
            }
        }
    }

    /// May the programming window save to the account now?
    pub async fn cloud_state(&self, identity: &Identity, foreign: bool) -> CloudState {
        let no = |reason, account_label| CloudState {
            can_save: false,
            reason: Some(reason),
            account_label,
        };
        let state = identity.state().await;
        if foreign {
            return no("other_account", None);
        }
        if signed_in_sub(&state).is_none() {
            return no("signed_out", None);
        }
        let account = label(&state);
        let Ok(client) = self.client() else {
            return no("unavailable", account);
        };
        if state.state == Phase::Offline {
            return no("offline", account);
        }
        let not_allowed = if state.kind == Some(Kind::Student) {
            "student"
        } else {
            "not_allowed"
        };
        let listed = Self::authed(
            identity,
            None,
            |token| async move { client.list(&token).await },
        );
        match listed.await {
            Ok((listing, _)) if listing.can_save => CloudState {
                can_save: true,
                reason: None,
                account_label: account,
            },
            Ok(_) => no(not_allowed, account),
            Err(problem) => match problem.code.as_str() {
                "offline" => no("offline", account),
                "PROJECTS_NOT_ALLOWED" => no(not_allowed, account),
                "SESSION_EXPIRED" | "AUTH_REQUIRED" => no("signed_out", None),
                "other_account" => no("other_account", None),
                _ => no("unavailable", account),
            },
        }
    }

    /// Save the programming window's project. See the module's words on cards.
    pub async fn save(
        &self,
        identity: &Identity,
        foreign: bool,
        request: SaveRequest,
        bytes: &[u8],
    ) -> Result<Saved, Problem> {
        if foreign {
            return Err(Problem::code("other_account"));
        }
        let client = self.client()?;
        let title =
            clean_title(&request.title).ok_or_else(|| Problem::code("VALIDATION_FAILED"))?;
        if bytes.len() > MAX_BYTES {
            return Err(Problem::code("PROJECT_TOO_LARGE"));
        }
        let state = identity.state().await;
        let known = request
            .doc
            .as_ref()
            .and_then(|doc| Some((doc.clone(), self.cards.lock().unwrap().get(doc)?.clone())));
        let (doc, card) = match known {
            Some(known) => known,
            None => {
                let owner = signed_in_sub(&state)
                    .ok_or_else(|| {
                        Problem::code(if state.state == Phase::Expired {
                            "SESSION_EXPIRED"
                        } else {
                            "AUTH_REQUIRED"
                        })
                    })?
                    .to_string();
                let card = Card {
                    owner,
                    id: uuid::Uuid::new_v4().to_string(),
                    rev: 0,
                };
                (self.keep(card.clone()), card)
            }
        };
        let base = request.overwrite_rev.unwrap_or(card.rev);
        let new = card.rev == 0;
        let sent = Self::authed(identity, Some(&card.owner), |token| {
            let (id, title) = (card.id.clone(), title.clone());
            async move { client.put(&token, &id, base, &title, bytes).await }
        })
        .await;
        match sent {
            Ok((stored, _)) => {
                if let Some(card) = self.cards.lock().unwrap().get_mut(&doc) {
                    card.rev = stored.rev;
                }
                Ok(Saved {
                    doc,
                    rev: stored.rev,
                    updated_at: stored.updated_at,
                })
            }
            Err(mut problem) => {
                match problem.code.as_str() {
                    // Deleted elsewhere: the next save is a new project.
                    "PROJECT_NOT_FOUND" => {
                        self.cards.lock().unwrap().remove(&doc);
                    }
                    "other_account" => {}
                    "PROJECT_LIMIT_REACHED" => problem.max_projects = Some(100),
                    _ => problem.doc = new.then_some(doc),
                }
                if is_off(&problem.code) {
                    problem.code = "FEATURE_DISABLED".into();
                }
                Err(problem)
            }
        }
    }

    fn keep(&self, card: Card) -> String {
        let doc = uuid::Uuid::new_v4().to_string();
        self.cards.lock().unwrap().insert(doc.clone(), card);
        doc
    }

    /// The list of the home screen. `off` when the server has no saved projects.
    pub async fn list(&self, identity: &Identity) -> Result<Listing, Problem> {
        let client = self.client()?;
        Self::authed(
            identity,
            None,
            |token| async move { client.list(&token).await },
        )
        .await
        .map(|(listing, _)| listing)
        .map_err(|mut problem| {
            if is_off(&problem.code) {
                problem.code = "off".into();
            }
            problem
        })
    }

    pub async fn rename(
        &self,
        identity: &Identity,
        id: &str,
        title: &str,
    ) -> Result<Summary, Problem> {
        let client = self.client()?;
        if !is_project_id(id) {
            return Err(Problem::code("PROJECT_NOT_FOUND"));
        }
        let title = clean_title(title).ok_or_else(|| Problem::code("VALIDATION_FAILED"))?;
        Self::authed(identity, None, |token| {
            let title = title.clone();
            async move { client.rename(&token, id, &title).await }
        })
        .await
        .map(|(summary, _)| summary)
    }

    pub async fn delete(&self, identity: &Identity, id: &str) -> Result<(), Problem> {
        let client = self.client()?;
        if !is_project_id(id) {
            return Err(Problem::code("PROJECT_NOT_FOUND"));
        }
        Self::authed(identity, None, |token| async move {
            client.delete(&token, id).await
        })
        .await
        .map(|_| ())
    }

    /// The `.tb` bytes of one project, with whose they are and their version.
    pub async fn content(
        &self,
        identity: &Identity,
        id: &str,
    ) -> Result<(client::Content, String), Problem> {
        let client = self.client()?;
        if !is_project_id(id) {
            return Err(Problem::code("PROJECT_NOT_FOUND"));
        }
        Self::authed(identity, None, |token| async move {
            client.content(&token, id).await
        })
        .await
    }

    /// A project chosen on the home screen, ready for the programming window to take.
    pub fn cancel_open(&self) {
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }

    /// Changes with every "Huỷ": an open started before the change is no longer wanted, also
    /// when its bytes are already here.
    pub fn cancel_round(&self) -> u64 {
        self.cancels.load(Ordering::SeqCst)
    }

    pub async fn open(
        &self,
        identity: &Identity,
        id: &str,
        title: &str,
    ) -> Result<ProjectIntent, Problem> {
        let before = self.cancels.load(Ordering::SeqCst);
        let fetched = self.content(identity, id).await;
        if self.cancels.load(Ordering::SeqCst) != before {
            return Err(Problem::code("cancelled"));
        }
        let (content, owner) = fetched?;
        let doc = self.keep(Card {
            owner,
            id: id.to_string(),
            rev: content.rev,
        });
        Ok(ProjectIntent {
            doc,
            title: title.to_string(),
            content: content.bytes,
        })
    }
}
