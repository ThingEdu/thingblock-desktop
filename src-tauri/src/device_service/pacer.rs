//! The pace of the commands the programming window sends (ADR-12 D5). A block in a loop asks as
//! fast as the page runs: the limits live here, in Rust, because the page loads code from board
//! packs and cannot be trusted with them.
//!
//! Per device: a command starts at most every `interval` (by waiting its turn), one runs at a
//! time, one more may wait; anything beyond that is dropped after `queue_drop`. At most
//! `max_in_flight` run at once. A block waits at most `wait_max`; after a device did not answer,
//! commands to it are answered `no_answer` at once for `silence`, unless the person pressed
//! "Retry". `stop` drops everything that waits.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

#[derive(Debug, Clone)]
pub struct Pace {
    pub interval: Duration,
    pub queue_drop: Duration,
    pub wait_max: Duration,
    /// A queued command is only sent while at least this much of `wait_max` is left to wait for
    /// its answer: a command nobody waits for must not reach the device late.
    pub answer_min: Duration,
    pub silence: Duration,
    pub max_in_flight: usize,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            interval: Duration::from_millis(250),
            queue_drop: Duration::from_millis(250),
            wait_max: Duration::from_secs(5),
            answer_min: Duration::from_secs(1),
            silence: Duration::from_secs(10),
            max_in_flight: 2,
        }
    }
}

/// What became of one send, as the device service answered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Done,
    /// Not carried out and not an error: too fast, stopped before it left.
    Dropped,
    NoAnswer,
    /// Any other error code of ADR-12 D2.
    Failed(&'static str),
}

#[derive(Default)]
struct State {
    stops: u64,
    in_flight: HashSet<String>,
    waiting: HashSet<String>,
    last_start: HashMap<String, Instant>,
    silent_until: HashMap<String, Instant>,
}

impl State {
    fn silent(&self, id: &str, now: Instant) -> bool {
        self.silent_until.get(id).is_some_and(|until| now < *until)
    }
}

struct Inner {
    state: Mutex<State>,
    changed: Notify,
    pace: Pace,
}

#[derive(Clone)]
pub struct Pacer(Arc<Inner>);

/// Frees the device's place when its send is over, however it ended.
struct Running {
    pacer: Pacer,
    id: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.pacer
            .0
            .state
            .lock()
            .unwrap()
            .in_flight
            .remove(&self.id);
        self.pacer.0.changed.notify_waiters();
    }
}

enum Turn {
    Go(Running),
    Over(Sent),
    Wait(Instant),
}

impl Pacer {
    pub fn new(pace: Pace) -> Self {
        Self(Arc::new(Inner {
            state: Mutex::new(State::default()),
            changed: Notify::new(),
            pace,
        }))
    }

    /// Read when a command ARRIVES: a command that came before a stop never goes out after it,
    /// even when its task only starts later.
    pub fn stops(&self) -> u64 {
        self.0.state.lock().unwrap().stops
    }

    /// The stop button, a closed or reloaded window, another account: nothing that waits is sent.
    pub fn stop(&self) {
        {
            let mut state = self.0.state.lock().unwrap();
            state.stops += 1;
            state.waiting.clear();
        }
        self.0.changed.notify_waiters();
    }

    /// Forget which devices did not answer (another account or location).
    pub fn forget(&self) {
        self.0.state.lock().unwrap().silent_until.clear();
    }

    /// Send one command for `id` when its turn comes. `stops` is [`Self::stops`] as it was when
    /// the command arrived. `send` runs in its own task: it is carried through even when the
    /// block stops waiting for it.
    pub async fn run<F>(&self, id: &str, retry: bool, stops: u64, send: F) -> Sent
    where
        F: Future<Output = Sent> + Send + 'static,
    {
        let deadline = Instant::now() + self.0.pace.wait_max;
        let queued_until = deadline - self.0.pace.answer_min;
        let queued = {
            let mut state = self.0.state.lock().unwrap();
            if state.stops != stops {
                return Sent::Dropped;
            }
            if !retry && state.silent(id, Instant::now()) {
                return Sent::NoAnswer;
            }
            state.waiting.insert(id.to_string())
        };
        if !queued {
            // Too many at once: hold the block a moment so a loop does not spin, then drop.
            tokio::time::sleep(self.0.pace.queue_drop).await;
            return Sent::Dropped;
        }
        let running = loop {
            // Registered before looking, so a change between the look and the wait is not missed.
            let changed = self.0.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            match self.turn(id, retry, stops, queued_until) {
                Turn::Go(running) => break running,
                Turn::Over(sent) => return sent,
                Turn::Wait(until) => {
                    let _ = tokio::time::timeout_at(until, changed).await;
                }
            }
        };
        let pacer = self.clone();
        let device = id.to_string();
        let task = tokio::spawn(async move {
            let _running = running;
            let sent = send.await;
            pacer.note(&device, sent);
            sent
        });
        match tokio::time::timeout_at(deadline, task).await {
            Ok(Ok(sent)) => sent,
            Ok(Err(_)) => Sent::Failed("unavailable"),
            Err(_) => {
                self.note(id, Sent::NoAnswer);
                Sent::NoAnswer
            }
        }
    }

    fn turn(&self, id: &str, retry: bool, stops: u64, queued_until: Instant) -> Turn {
        let pace = &self.0.pace;
        let now = Instant::now();
        let mut state = self.0.state.lock().unwrap();
        if state.stops != stops {
            return Turn::Over(Sent::Dropped);
        }
        if !retry && state.silent(id, now) {
            state.waiting.remove(id);
            return Turn::Over(Sent::NoAnswer);
        }
        if now >= queued_until {
            state.waiting.remove(id);
            return Turn::Over(Sent::Dropped);
        }
        let due = state
            .last_start
            .get(id)
            .map_or(now, |last| *last + pace.interval);
        if state.in_flight.contains(id) || state.in_flight.len() >= pace.max_in_flight {
            return Turn::Wait(queued_until);
        }
        if now < due {
            return Turn::Wait(due.min(queued_until));
        }
        state.waiting.remove(id);
        state.in_flight.insert(id.to_string());
        state.last_start.insert(id.to_string(), now);
        Turn::Go(Running {
            pacer: self.clone(),
            id: id.to_string(),
        })
    }

    fn note(&self, id: &str, sent: Sent) {
        let mut state = self.0.state.lock().unwrap();
        match sent {
            Sent::NoAnswer => {
                state
                    .silent_until
                    .insert(id.to_string(), Instant::now() + self.0.pace.silence);
            }
            Sent::Done => {
                state.silent_until.remove(id);
            }
            Sent::Dropped | Sent::Failed(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Every send, with when it started (ms from the first look at the clock).
    #[derive(Clone)]
    struct Service {
        started: Instant,
        log: Arc<Mutex<Vec<(String, u64)>>>,
        running: Arc<AtomicUsize>,
        most: Arc<AtomicUsize>,
    }

    impl Service {
        fn new() -> Self {
            Self {
                started: Instant::now(),
                log: Arc::default(),
                running: Arc::default(),
                most: Arc::default(),
            }
        }
        fn send(&self, id: &str, takes: u64, answer: Sent) -> impl Future<Output = Sent> + Send {
            let this = self.clone();
            let id = id.to_string();
            async move {
                let at = this.started.elapsed().as_millis() as u64;
                this.log.lock().unwrap().push((id, at));
                let now = this.running.fetch_add(1, Ordering::SeqCst) + 1;
                this.most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(takes)).await;
                this.running.fetch_sub(1, Ordering::SeqCst);
                answer
            }
        }
        fn times(&self, id: &str) -> Vec<u64> {
            self.log
                .lock()
                .unwrap()
                .iter()
                .filter(|(d, _)| d == id)
                .map(|(_, t)| *t)
                .collect()
        }
    }

    fn pacer() -> Pacer {
        Pacer::new(Pace::default())
    }

    fn ask(
        p: &Pacer,
        s: &Service,
        id: &'static str,
        takes: u64,
        answer: Sent,
    ) -> tokio::task::JoinHandle<Sent> {
        let (p, send, stops) = (p.clone(), s.send(id, takes, answer), p.stops());
        tokio::spawn(async move { p.run(id, false, stops, send).await })
    }

    #[tokio::test(start_paused = true)]
    async fn a_loop_without_a_wait_sends_at_most_four_a_second_to_one_device() {
        let (p, s) = (pacer(), Service::new());
        while s.started.elapsed() < Duration::from_secs(3) {
            let send = s.send("a", 10, Sent::Done);
            assert_eq!(p.run("a", false, p.stops(), send).await, Sent::Done);
        }
        let times = s.times("a");
        assert!(times.len() <= 13, "{} sends in 3 s", times.len());
        assert!(times.windows(2).all(|w| w[1] - w[0] >= 250), "{times:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn one_runs_one_waits_and_the_rest_are_dropped_after_a_moment() {
        let (p, s) = (pacer(), Service::new());
        let first = ask(&p, &s, "a", 1000, Sent::Done);
        tokio::task::yield_now().await;
        let second = ask(&p, &s, "a", 10, Sent::Done);
        tokio::task::yield_now().await;
        let began = Instant::now();
        let third = ask(&p, &s, "a", 10, Sent::Done);
        assert_eq!(third.await.unwrap(), Sent::Dropped);
        assert_eq!(began.elapsed(), Duration::from_millis(250));
        assert_eq!(first.await.unwrap(), Sent::Done);
        assert_eq!(second.await.unwrap(), Sent::Done);
        assert_eq!(s.times("a"), [0, 1000], "one at a time");
    }

    #[tokio::test(start_paused = true)]
    async fn no_more_than_two_run_at_once() {
        let (p, s) = (pacer(), Service::new());
        let all: Vec<_> = ["a", "b", "c", "d"]
            .into_iter()
            .map(|id| ask(&p, &s, id, 100, Sent::Done))
            .collect();
        for one in all {
            assert_eq!(one.await.unwrap(), Sent::Done);
        }
        assert_eq!(s.most.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_block_waits_five_seconds_then_the_device_is_left_alone_for_ten() {
        let (p, s) = (pacer(), Service::new());
        let began = Instant::now();
        assert_eq!(
            ask(&p, &s, "a", 25_000, Sent::NoAnswer).await.unwrap(),
            Sent::NoAnswer
        );
        assert_eq!(began.elapsed(), Duration::from_secs(5));
        let again = Instant::now();
        assert_eq!(
            ask(&p, &s, "a", 10, Sent::Done).await.unwrap(),
            Sent::NoAnswer
        );
        assert_eq!(again.elapsed(), Duration::ZERO, "answered at once");
        assert_eq!(s.times("a").len(), 1, "and nothing was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn retry_skips_the_silence_only() {
        let (p, s) = (pacer(), Service::new());
        assert_eq!(
            ask(&p, &s, "a", 10, Sent::NoAnswer).await.unwrap(),
            Sent::NoAnswer
        );
        // The pace still holds, so a page that always says "retry" sends no faster.
        let send = s.send("a", 10, Sent::NoAnswer);
        assert_eq!(p.run("a", true, p.stops(), send).await, Sent::NoAnswer);
        assert_eq!(s.times("a"), [0, 250]);
        // The ten seconds start again.
        tokio::time::sleep(Duration::from_secs(9)).await;
        assert_eq!(
            ask(&p, &s, "a", 10, Sent::Done).await.unwrap(),
            Sent::NoAnswer
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(ask(&p, &s, "a", 10, Sent::Done).await.unwrap(), Sent::Done);
    }

    #[tokio::test(start_paused = true)]
    async fn stop_drops_what_waits_and_what_arrived_before_it() {
        let (p, s) = (pacer(), Service::new());
        let running = ask(&p, &s, "a", 1000, Sent::Done);
        tokio::task::yield_now().await;
        let waiting = ask(&p, &s, "a", 10, Sent::Done);
        tokio::task::yield_now().await;
        // Arrived before the stop, its task runs only after it.
        let early = p.stops();
        p.stop();
        let late_start = s.send("b", 10, Sent::Done);
        assert_eq!(p.run("b", false, early, late_start).await, Sent::Dropped);
        assert_eq!(waiting.await.unwrap(), Sent::Dropped);
        assert_eq!(running.await.unwrap(), Sent::Done, "already on its way");
        assert!(s.times("b").is_empty());
        assert_eq!(s.times("a").len(), 1);
        // A command after the stop goes out as usual.
        assert_eq!(ask(&p, &s, "a", 10, Sent::Done).await.unwrap(), Sent::Done);
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_that_could_not_start_in_time_is_never_sent_late() {
        let (p, s) = (pacer(), Service::new());
        let a = ask(&p, &s, "a", 20_000, Sent::Done);
        let b = ask(&p, &s, "b", 20_000, Sent::Done);
        tokio::task::yield_now().await;
        assert_eq!(
            ask(&p, &s, "c", 10, Sent::Done).await.unwrap(),
            Sent::Dropped
        );
        tokio::time::sleep(Duration::from_secs(30)).await;
        assert!(s.times("c").is_empty());
        assert_eq!(a.await.unwrap(), Sent::NoAnswer);
        assert_eq!(b.await.unwrap(), Sent::NoAnswer);
    }
}
