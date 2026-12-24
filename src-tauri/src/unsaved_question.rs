//! "Save changes?" before the programming window goes: its close button, a quit of any kind, a
//! sign-out and another account's sign-in all end here.
//!
//! A native window close never runs the editor's `beforeunload` guard, so the shell asks the page
//! whether it has unsaved work (`ask_guard.js`), then draws the box in it
//! (`unsaved_question.js`). Saving is the editor's own `window.__thingblockHost.save()`. The page
//! answers with `editor_close_answer { question, answer }`; the number makes a late answer close
//! nothing. A page that does not answer in time never loses its work by that: the system's own two
//! button question takes over.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tokio::sync::{mpsc, watch};

/// How long the page has to answer: whether it has unsaved work, that the box is drawn, that it
/// is still alive. The person's choice has no limit.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

const ASK_GUARD_SCRIPT: &str = include_str!("ask_guard.js");
const BOX_SCRIPT: &str = include_str!("unsaved_question.js");

/// The words of the system's own box.
struct SystemWords {
    question: &'static str,
    stay: &'static str,
    discard: &'static str,
}

fn system_words(english: bool, why: Why) -> SystemWords {
    let question = match (english, why) {
        (false, Why::Close) => {
            "Dự án có thay đổi chưa lưu. Chọn \"Ở lại\", rồi lưu bằng menu Tệp. Hoặc đóng và bỏ các thay đổi."
        }
        (false, Why::OtherAccount) => {
            "Bài đang mở là của tài khoản đăng nhập trước. Chọn \"Ở lại\" để lưu vào máy bằng menu Tệp, hoặc đóng và bỏ các thay đổi."
        }
        (true, Why::Close) => {
            "The project has unsaved changes. Choose \"Stay\", then save with the File menu. Or close and drop the changes."
        }
        (true, Why::OtherAccount) => {
            "The open project belongs to the previous account. Choose \"Stay\" to save it on this computer with the File menu, or close and drop the changes."
        }
    };
    let (stay, discard) = if english {
        ("Stay", "Close without saving")
    } else {
        ("Ở lại", "Đóng, không lưu")
    };
    SystemWords {
        question,
        stay,
        discard,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Close,
    /// The window holds the work of the account signed in before this one.
    OtherAccount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Clean,
    Dirty,
    Shown,
    Alive,
    Saved,
    Discard,
    Stay,
}

impl Answer {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "clean" => Self::Clean,
            "dirty" => Self::Dirty,
            "shown" => Self::Shown,
            "alive" => Self::Alive,
            "saved" => Self::Saved,
            "discard" => Self::Discard,
            "stay" => Self::Stay,
            _ => return None,
        })
    }
}

enum Message {
    Answer(Answer),
    /// The window was asked to go once more.
    Again,
    Reloaded,
}

/// What a question needs of the programming window.
pub trait Page: Sync {
    /// Run a script in the page. `false` when it cannot.
    fn run(&self, script: &str) -> bool;
    /// Stop a robot that Thing Remote drives, and wait until that is sent.
    fn stop_robot(&self) -> impl Future<Output = ()> + Send;
    fn bring_front(&self);
    /// The system's own question, with no way to save. `true`: close and drop the changes.
    fn system_question(&self, why: Why) -> impl Future<Output = bool> + Send;
}

struct Open {
    number: u64,
    to: mpsc::UnboundedSender<Message>,
    outcome: watch::Receiver<Option<bool>>,
}

#[derive(Default)]
struct Slot {
    last: u64,
    open: Option<Open>,
}

/// The one question that can be open at a time.
#[derive(Default)]
pub struct Questions(Mutex<Slot>, AtomicBool);

/// Frees the slot on every way out, also when the asking task is dropped.
struct Ticket<'a>(&'a Questions);

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.0 .0.lock().unwrap().open = None;
    }
}

impl Questions {
    /// The language the home screen shows; the system's box follows it. The box drawn in the
    /// page reads it from the page's own storage.
    pub fn set_language(&self, lang: &str) {
        self.1.store(lang == "en", Ordering::SeqCst);
    }

    fn english(&self) -> bool {
        self.1.load(Ordering::SeqCst)
    }

    /// May the window go? A second request while one is open shows the window again and gets
    /// the same answer.
    pub async fn ask(&self, page: &impl Page, why: Why) -> bool {
        let (to, from) = mpsc::unbounded_channel();
        let (decided, outcome) = watch::channel(None);
        let started = {
            let mut slot = self.0.lock().unwrap();
            match &slot.open {
                Some(open) => Err((open.to.clone(), open.outcome.clone())),
                None => {
                    slot.last += 1;
                    let number = slot.last;
                    slot.open = Some(Open {
                        number,
                        to,
                        outcome,
                    });
                    Ok(number)
                }
            }
        };
        match started {
            Ok(number) => {
                let ticket = Ticket(self);
                let leaves = converse(page, why, number, from).await;
                drop(ticket);
                let _ = decided.send(Some(leaves));
                leaves
            }
            Err((to, mut outcome)) => {
                let _ = to.send(Message::Again);
                // A question that was given up without an answer keeps the window.
                outcome
                    .wait_for(Option::is_some)
                    .await
                    .is_ok_and(|leaves| *leaves == Some(true))
            }
        }
    }

    /// An answer of the page to question `number`.
    pub fn answer(&self, number: u64, answer: &str) {
        let Some(answer) = Answer::parse(answer) else {
            return;
        };
        if let Some(open) = &self.0.lock().unwrap().open {
            if open.number == number {
                let _ = open.to.send(Message::Answer(answer));
            }
        }
    }

    /// The page was loaded again: its box is gone.
    pub fn page_reloaded(&self) {
        if let Some(open) = &self.0.lock().unwrap().open {
            let _ = open.to.send(Message::Reloaded);
        }
    }
}

/// The next message `wanted` accepts, within [`ANSWER_TIMEOUT`]. Others are passed over.
async fn within<T>(
    from: &mut mpsc::UnboundedReceiver<Message>,
    wanted: impl Fn(Message) -> Option<T>,
) -> Option<T> {
    tokio::time::timeout(ANSWER_TIMEOUT, async {
        while let Some(message) = from.recv().await {
            if let Some(found) = wanted(message) {
                return Some(found);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

/// What ends a question once its box was asked for: `Some(true)` lets the window go.
fn decision(message: &Message) -> Option<bool> {
    match message {
        Message::Answer(Answer::Saved | Answer::Discard) => Some(true),
        Message::Answer(Answer::Stay) | Message::Reloaded => Some(false),
        _ => None,
    }
}

async fn converse(
    page: &impl Page,
    why: Why,
    number: u64,
    mut from: mpsc::UnboundedReceiver<Message>,
) -> bool {
    if !page.run(&format!("{ASK_GUARD_SCRIPT}({number});")) {
        return page.system_question(why).await;
    }
    let dirty = within(&mut from, |message| match message {
        Message::Answer(Answer::Clean) => Some(false),
        Message::Answer(Answer::Dirty) => Some(true),
        _ => None,
    })
    .await;
    match dirty {
        Some(false) => return true,
        Some(true) => {}
        None => return page.system_question(why).await,
    }

    page.stop_robot().await;
    page.bring_front();
    let other = why == Why::OtherAccount;
    let draw = format!("{BOX_SCRIPT}({{\"question\":{number},\"otherAccount\":{other}}});");
    // Taking the box away first: the page must not show two questions.
    let give_up = || {
        page.run(&format!(
            "window.__thingeduUnsaved && window.__thingeduUnsaved.remove({number});"
        ));
        page.system_question(why)
    };
    if !page.run(&draw) {
        return give_up().await;
    }
    let first = within(&mut from, |message| match message {
        Message::Answer(Answer::Shown) => Some(None),
        other => decision(&other).map(Some),
    })
    .await;
    match first {
        Some(Some(leaves)) => return leaves,
        Some(None) => {}
        None => return give_up().await,
    }

    while let Some(message) = from.recv().await {
        if let Some(leaves) = decision(&message) {
            return leaves;
        }
        if matches!(message, Message::Again) {
            page.bring_front();
            page.run(&format!(
                "window.__thingeduUnsaved && window.__thingeduUnsaved.ping({number});"
            ));
            let alive = within(&mut from, |message| match message {
                Message::Answer(Answer::Alive) => Some(None),
                other => decision(&other).map(Some),
            })
            .await;
            match alive {
                Some(Some(leaves)) => return leaves,
                Some(None) => {}
                None => return give_up().await,
            }
        }
    }
    false
}

/// The programming window as a [`Page`].
pub struct EditorPage {
    pub app: AppHandle,
    pub window: WebviewWindow,
}

impl Page for EditorPage {
    fn run(&self, script: &str) -> bool {
        self.window.eval(script).is_ok()
    }

    async fn stop_robot(&self) {
        if !self
            .app
            .state::<crate::LinkSidecarState>()
            .closing
            .load(Ordering::SeqCst)
        {
            crate::remote_stop::stop_and_wait(&self.app).await;
        }
    }

    fn bring_front(&self) {
        let _ = self.window.unminimize();
        let _ = self.window.show();
        let _ = self.window.set_focus();
    }

    async fn system_question(&self, why: Why) -> bool {
        self.bring_front();
        let app = self.app.clone();
        let parent = self.window.clone();
        let words = system_words(app.state::<Questions>().english(), why);
        // A sheet of the editor window: it blocks the close button and cannot outlive a killed
        // app. "Ở lại" is the first (default) button, so Enter and Esc keep the project. A
        // dialog that could not be shown counts as "Ở lại".
        let stay_pressed = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .message(words.question)
                .title("ThingEdu")
                .parent(&parent)
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    words.stay.into(),
                    words.discard.into(),
                ))
                .blocking_show()
        })
        .await
        .unwrap_or(true);
        !stay_pressed
    }
}

/// An answer of the editor page to the question being asked.
#[tauri::command]
pub fn editor_close_answer(
    window: WebviewWindow,
    questions: tauri::State<'_, Questions>,
    question: u64,
    answer: String,
) -> Result<(), String> {
    if window.label() != crate::windows::EDITOR {
        return Err("not the editor window".into());
    }
    questions.answer(question, &answer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn the_systems_box_speaks_the_language_of_the_app() {
        let questions = Questions::default();
        assert!(
            !questions.english(),
            "Vietnamese until the home screen says"
        );
        questions.set_language("en");
        let words = system_words(questions.english(), Why::Close);
        assert_eq!(
            (words.stay, words.discard),
            ("Stay", "Close without saving")
        );
        assert!(words.question.contains("unsaved"));
        let other = system_words(true, Why::OtherAccount);
        assert!(other.question.contains("previous account"));
        questions.set_language("vi");
        assert_eq!(system_words(questions.english(), Why::Close).stay, "Ở lại");
    }

    #[derive(Default)]
    struct Fake {
        log: Mutex<Vec<String>>,
        cannot_run: bool,
        /// What the person picks in the system's own box.
        system_leaves: bool,
    }

    impl Fake {
        fn note(&self, what: impl Into<String>) {
            self.log.lock().unwrap().push(what.into());
        }

        fn count(&self, what: &str) -> usize {
            let log = self.log.lock().unwrap();
            log.iter().filter(|line| line.starts_with(what)).count()
        }

        fn lines(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl Page for Fake {
        fn run(&self, script: &str) -> bool {
            let what = if script.contains("beforeunload") {
                "guard"
            } else if script.contains("data-thingedu") {
                if script.contains("\"otherAccount\":true") {
                    "box other"
                } else {
                    "box"
                }
            } else if script.contains(".ping(") {
                "ping"
            } else if script.contains(".remove(") {
                "remove"
            } else {
                "?"
            };
            self.note(what);
            !self.cannot_run
        }

        async fn stop_robot(&self) {
            self.note("stop robot");
        }

        fn bring_front(&self) {
            self.note("front");
        }

        async fn system_question(&self, why: Why) -> bool {
            self.note(format!("system {why:?}"));
            self.system_leaves
        }
    }

    struct Asking {
        questions: Arc<Questions>,
        page: Arc<Fake>,
        outcome: tokio::task::JoinHandle<bool>,
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    async fn after(seconds: u64) {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }

    fn request(
        questions: &Arc<Questions>,
        page: &Arc<Fake>,
        why: Why,
    ) -> tokio::task::JoinHandle<bool> {
        let (questions, page) = (questions.clone(), page.clone());
        tokio::spawn(async move { questions.ask(page.as_ref(), why).await })
    }

    async fn asking_with(page: Fake, why: Why) -> Asking {
        let questions = Arc::new(Questions::default());
        let page = Arc::new(page);
        let outcome = request(&questions, &page, why);
        settle().await;
        Asking {
            questions,
            page,
            outcome,
        }
    }

    async fn asking() -> Asking {
        asking_with(Fake::default(), Why::Close).await
    }

    impl Asking {
        /// The first question of a `Questions` is number 1.
        async fn says(&self, answer: &str) {
            self.questions.answer(1, answer);
            settle().await;
        }

        async fn box_up() -> Asking {
            let asking = asking().await;
            asking.says("dirty").await;
            asking.says("shown").await;
            asking
        }

        fn open(&self) -> bool {
            !self.outcome.is_finished()
        }

        async fn leaves(self) -> bool {
            tokio::time::timeout(Duration::from_secs(1), self.outcome)
                .await
                .expect("decided")
                .unwrap()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_unsaved_closes_without_a_box() {
        let q = asking().await;
        q.says("clean").await;
        assert_eq!(q.page.lines(), ["guard"]);
        assert!(q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_robot_is_stopped_before_the_box_is_on_screen() {
        let q = Asking::box_up().await;
        assert_eq!(q.page.lines(), ["guard", "stop robot", "front", "box"]);
        assert!(q.open());
    }

    #[tokio::test(start_paused = true)]
    async fn saved_and_discard_let_the_window_go_and_stay_does_not() {
        for (answer, leaves) in [("saved", true), ("discard", true), ("stay", false)] {
            let q = Asking::box_up().await;
            q.says(answer).await;
            assert_eq!(q.page.count("system"), 0, "{answer}");
            assert_eq!(q.leaves().await, leaves, "{answer}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_choice_is_waited_for_without_a_limit() {
        let q = Asking::box_up().await;
        after(3600).await;
        assert!(q.open());
        assert_eq!(q.page.count("system"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_says_nothing_is_never_closed_by_itself() {
        let q = asking().await;
        after(4).await;
        assert!(q.open());
        assert_eq!(q.page.count("system"), 0);
        after(2).await;
        assert_eq!(q.page.count("system Close"), 1);
        assert!(!q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn the_system_question_decides_for_a_silent_page() {
        let page = Fake {
            system_leaves: true,
            ..Fake::default()
        };
        let q = asking_with(page, Why::Close).await;
        after(6).await;
        assert!(q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_box_that_is_not_drawn_in_time_gives_way_to_the_system_question() {
        let q = asking().await;
        q.says("dirty").await;
        after(6).await;
        assert_eq!(
            q.page.lines(),
            [
                "guard",
                "stop robot",
                "front",
                "box",
                "remove",
                "system Close"
            ]
        );
        assert!(!q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_cannot_run_scripts_gets_the_system_question() {
        let page = Fake {
            cannot_run: true,
            ..Fake::default()
        };
        let q = asking_with(page, Why::Close).await;
        assert_eq!(q.page.count("system Close"), 1);
        assert!(!q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_to_another_question_or_an_unknown_one_closes_nothing() {
        let q = Asking::box_up().await;
        q.questions.answer(0, "discard");
        q.questions.answer(2, "saved");
        q.says("yes").await;
        settle().await;
        assert!(q.open());

        // A late answer of the question before does not decide the next one.
        q.says("stay").await;
        let next = request(&q.questions, &q.page, Why::Close);
        settle().await;
        q.says("discard").await;
        assert!(!next.is_finished());
        q.questions.answer(2, "clean");
        assert!(next.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn saved_means_nothing_before_the_box_was_asked_for() {
        let q = asking().await;
        q.says("saved").await;
        q.says("discard").await;
        assert!(q.open());
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_request_brings_the_window_back_and_draws_no_second_box() {
        let q = Asking::box_up().await;
        let second = request(&q.questions, &q.page, Why::Close);
        settle().await;
        assert_eq!(q.page.count("box"), 1);
        assert_eq!(q.page.count("front"), 2);
        assert_eq!(q.page.count("ping"), 1);
        q.says("alive").await;
        after(3600).await;
        assert!(q.open() && !second.is_finished());
        assert_eq!(q.page.count("system"), 0);
        q.says("discard").await;
        assert!(q.leaves().await);
        assert!(second.await.unwrap(), "the same answer for both");
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_died_with_its_box_up_gives_way_to_the_system_question() {
        let q = Asking::box_up().await;
        let second = request(&q.questions, &q.page, Why::Close);
        after(6).await;
        assert_eq!(q.page.count("system Close"), 1);
        assert!(!q.leaves().await);
        assert!(!second.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_loaded_again_keeps_the_window() {
        let q = Asking::box_up().await;
        q.questions.page_reloaded();
        assert!(!q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn an_abandoned_question_does_not_block_the_next_one() {
        let q = Asking::box_up().await;
        let waiting = request(&q.questions, &q.page, Why::Close);
        settle().await;
        q.outcome.abort();
        settle().await;
        assert!(!waiting.await.unwrap(), "no answer keeps the window");
        let next = request(&q.questions, &q.page, Why::Close);
        settle().await;
        q.questions.answer(2, "clean");
        assert!(next.await.unwrap());
    }

    /// F49: somebody else signed in while the window of the person before is open.
    #[tokio::test(start_paused = true)]
    async fn the_others_window_gets_the_box_with_its_note() {
        let q = asking_with(Fake::default(), Why::OtherAccount).await;
        q.says("dirty").await;
        q.says("shown").await;
        assert_eq!(
            q.page.lines(),
            ["guard", "stop robot", "front", "box other"]
        );
        q.says("stay").await;
        assert!(!q.leaves().await);
    }

    #[tokio::test(start_paused = true)]
    async fn the_others_silent_window_gets_the_system_question_with_its_words() {
        let q = asking_with(Fake::default(), Why::OtherAccount).await;
        after(6).await;
        assert_eq!(q.page.count("system OtherAccount"), 1);
    }

    // No window exists in a unit test: these guard the system's own question.
    #[test]
    fn the_system_question_is_attached_to_the_editor_window_and_keeps_on_enter() {
        let source = include_str!("unsaved_question.rs");
        let body = source
            .split("async fn system_question(&self")
            .nth(1)
            .unwrap();
        let body = &body[..body.find(".blocking_show()").unwrap()];
        assert!(body.contains(".parent(&parent)"));
        assert!(body.contains("words.stay.into(),\n                    words.discard.into()"));
        let words = system_words(false, Why::Close);
        assert_eq!((words.stay, words.discard), ("Ở lại", "Đóng, không lưu"));
        assert!(words.question.contains("menu Tệp"));
    }
}
