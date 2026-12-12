//! Sending a refresh token again, on purpose and on a schedule (ADR-08 D2 rule 4).
//!
//! A refresh token is used once. When the answer to a refresh is lost the service may already
//! have rotated it, so the SAME token is shown again, but only while the service still tolerates
//! that: `refreshRetryWindowSec` after the first send. The earliest re-send points are 2, 8, 30
//! and 75 seconds after the first send; a re-send is never started at or after the deadline
//! (first send + window - 5 s); a late re-send would make the service treat the token as stolen.
//! When no re-send can start any more the caller must drop the session: the spent token is never
//! shown again.

use std::future::Future;
use std::time::{Duration, Instant, SystemTime};

use super::client::ApiFailure;

/// Seconds after the first send before which no re-send starts.
pub const POINTS_SEC: [u64; 4] = [2, 8, 30, 75];
/// Margin kept before the end of the window.
pub const MARGIN_SEC: u64 = 5;

#[derive(Debug, Clone, Copy)]
pub struct Schedule {
    /// One "second" of the schedule: a real second, shortened only by tests.
    pub unit: Duration,
    pub window_sec: u32,
}

impl Schedule {
    pub fn deadline(&self) -> Duration {
        self.unit
            * u32::try_from(u64::from(self.window_sec).saturating_sub(MARGIN_SEC)).unwrap_or(0)
    }

    /// The first re-send point later than `previous_start` (counted from the first send), or
    /// none when it would not start before the deadline.
    pub fn next_point(&self, previous_start: Duration) -> Option<Duration> {
        POINTS_SEC
            .iter()
            .map(|p| self.unit * *p as u32)
            .find(|p| *p > previous_start)
            .filter(|p| *p < self.deadline())
    }
}

#[derive(Debug)]
pub enum Outcome<T> {
    Rotated(T),
    /// The service said this session is over (or the account is off): see `ApiFailure`.
    Gone(ApiFailure),
    /// Nothing was rotated and nothing may have been: keep the session, try again later.
    NotRotated(ApiFailure),
    /// A send may have been received, no re-send can start any more.
    Uncertain(ApiFailure),
    /// The session was replaced or ended (sign-out) before a send: nothing more is sent.
    Cancelled,
}

/// Elapsed time since the first send: the larger of the monotonic and the wall clock, so a wall
/// clock set back changes nothing and a machine that slept can only bring the deadline closer.
struct Elapsed {
    base: Duration,
    mono: Instant,
    wall: SystemTime,
}

impl Elapsed {
    fn start(base: Duration) -> Self {
        Self {
            base,
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn get(&self) -> Duration {
        let wall = SystemTime::now()
            .duration_since(self.wall)
            .unwrap_or_default();
        self.base + self.mono.elapsed().max(wall)
    }
}

/// Run `send` (one refresh call with the same token) and, when a send may have been received,
/// send it again on the schedule. `resume` is how long ago the first send was when the app
/// restarted in the middle of a schedule: then the first call is a re-send.
pub async fn run<T, F, Fut>(
    schedule: Schedule,
    resume: Option<Duration>,
    cancelled: impl Fn() -> bool,
    mut send: F,
) -> Outcome<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ApiFailure>>,
{
    let clock = Elapsed::start(resume.unwrap_or_default());
    let mut sent = resume.is_some();
    let mut previous_start = Duration::ZERO;
    let mut last: Option<ApiFailure> = None;
    let mut not_before = Duration::ZERO;
    loop {
        if sent {
            let Some(point) = schedule.next_point(previous_start) else {
                return Outcome::Uncertain(last.unwrap_or(ApiFailure::Lost));
            };
            let target =
                point
                    .max(not_before)
                    .max(if resume.is_some() && previous_start.is_zero() {
                        clock.get()
                    } else {
                        Duration::ZERO
                    });
            if target >= schedule.deadline() {
                return Outcome::Uncertain(last.unwrap_or(ApiFailure::Lost));
            }
            let now = clock.get();
            if target > now {
                tokio::time::sleep(target - now).await;
            }
            // The machine may have slept through the wait.
            if clock.get() >= schedule.deadline() {
                return Outcome::Uncertain(last.unwrap_or(ApiFailure::Lost));
            }
        }
        if cancelled() {
            return Outcome::Cancelled;
        }
        previous_start = clock.get();
        match send().await {
            Ok(value) => return Outcome::Rotated(value),
            Err(f) if f.is_session_gone() || f.is_account_disabled() => return Outcome::Gone(f),
            Err(f) => {
                let rate_limited = matches!(&f, ApiFailure::Refused(e) if e.status == 429);
                if rate_limited {
                    let wait = match &f {
                        ApiFailure::Refused(e) => e.retry_after_sec.unwrap_or(0),
                        _ => 0,
                    };
                    not_before =
                        clock.get() + schedule.unit * u32::try_from(wait).unwrap_or(u32::MAX);
                }
                if f.maybe_received() {
                    sent = true;
                } else if !sent {
                    // Never left this computer, was refused before anything happened, or the
                    // service answered "unavailable" before rotating: the token is unspent.
                    return Outcome::NotRotated(f);
                }
                last = Some(f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn schedule(window_sec: u32) -> Schedule {
        Schedule {
            unit: Duration::from_millis(10),
            window_sec,
        }
    }

    #[test]
    fn deadline_is_first_send_plus_window_minus_five_seconds() {
        let s = Schedule {
            unit: Duration::from_secs(1),
            window_sec: 120,
        };
        assert_eq!(s.deadline(), Duration::from_secs(115));
        assert_eq!(Schedule { window_sec: 3, ..s }.deadline(), Duration::ZERO);
    }

    #[test]
    fn which_points_fit_in_a_window() {
        let secs = |w: u32| {
            let s = Schedule {
                unit: Duration::from_secs(1),
                window_sec: w,
            };
            let mut seen = vec![];
            let mut at = Duration::ZERO;
            while let Some(p) = s.next_point(at) {
                seen.push(p.as_secs());
                at = p;
            }
            seen
        };
        assert_eq!(secs(20), vec![2, 8]); // deadline 15
        assert_eq!(secs(120), vec![2, 8, 30, 75]); // deadline 115
        assert_eq!(secs(0), Vec::<u64>::new());
        assert_eq!(
            secs(7),
            Vec::<u64>::new(),
            "window 0..7: nothing is re-sent"
        );
        assert_eq!(secs(8), vec![2]);
        assert_eq!(secs(600), vec![2, 8, 30, 75]);
    }

    #[allow(clippy::type_complexity)]
    fn scripted(
        answers: Vec<Result<&'static str, ApiFailure>>,
    ) -> (
        impl FnMut() -> std::future::Ready<Result<&'static str, ApiFailure>>,
        Arc<Mutex<Vec<Duration>>>,
    ) {
        let started = Instant::now();
        let times = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(answers.into_iter()));
        let t = times.clone();
        (
            Box::new(move || {
                t.lock().unwrap().push(started.elapsed());
                std::future::ready(
                    queue
                        .lock()
                        .unwrap()
                        .next()
                        .unwrap_or(Err(ApiFailure::Timeout)),
                )
            }),
            times,
        )
    }

    #[tokio::test]
    async fn a_lost_first_answer_is_sent_again_at_the_second_point() {
        let (send, times) = scripted(vec![Err(ApiFailure::Timeout), Ok("pair")]);
        let out = run(schedule(120), None, || false, send).await;
        assert!(matches!(out, Outcome::Rotated("pair")));
        let times = times.lock().unwrap();
        assert_eq!(times.len(), 2);
        assert!(
            times[1] >= Duration::from_millis(20),
            "not before 2 s: {times:?}"
        );
        assert!(
            times[1] < Duration::from_millis(75),
            "not later than needed: {times:?}"
        );
    }

    #[tokio::test]
    async fn a_window_of_120_uses_all_four_points_then_gives_up() {
        let (send, times) = scripted(vec![]); // every answer is a timeout
        let out = run(schedule(120), None, || false, send).await;
        assert!(matches!(out, Outcome::Uncertain(_)));
        let times = times.lock().unwrap();
        assert_eq!(times.len(), 5, "first send + 4 re-sends: {times:?}");
        for (t, p) in times.iter().skip(1).zip([20u64, 80, 300, 750]) {
            assert!(*t >= Duration::from_millis(p), "{t:?} before point {p}");
        }
    }

    #[tokio::test]
    async fn a_window_of_20_stops_after_the_eight_second_point() {
        let (send, times) = scripted(vec![]);
        let out = run(schedule(20), None, || false, send).await;
        assert!(matches!(out, Outcome::Uncertain(_)));
        assert_eq!(times.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn a_small_window_never_sends_again() {
        for w in [0, 5, 7] {
            let (send, times) = scripted(vec![]);
            let out = run(schedule(w), None, || false, send).await;
            assert!(matches!(out, Outcome::Uncertain(_)), "window {w}");
            assert_eq!(times.lock().unwrap().len(), 1, "window {w}");
        }
    }

    #[tokio::test]
    async fn a_connection_that_never_left_is_not_a_send() {
        let (send, times) = scripted(vec![Err(ApiFailure::Network)]);
        let out = run(schedule(120), None, || false, send).await;
        assert!(matches!(out, Outcome::NotRotated(ApiFailure::Network)));
        assert_eq!(times.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refused_connection_inside_the_schedule_neither_consumes_nor_extends_it() {
        let (send, times) = scripted(vec![
            Err(ApiFailure::Lost),
            Err(ApiFailure::Network),
            Ok("pair"),
        ]);
        let out = run(schedule(120), None, || false, send).await;
        assert!(matches!(out, Outcome::Rotated("pair")));
        let times = times.lock().unwrap();
        assert_eq!(times.len(), 3);
        assert!(
            times[2] >= Duration::from_millis(80),
            "third send waits for the 8 s point: {times:?}"
        );
    }

    fn server(status: u16, code: &str, retry: Option<u64>) -> ApiFailure {
        ApiFailure::Refused(Box::new(super::super::client::ApiError {
            status,
            code: code.into(),
            retry_after_sec: retry,
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn only_the_envelope_503_unavailable_counts_as_not_rotated() {
        // The envelope 503: answered before the rotating transaction, no re-send.
        let (send, times) = scripted(vec![Err(server(503, "UNAVAILABLE", None))]);
        assert!(matches!(
            run(schedule(120), None, || false, send).await,
            Outcome::NotRotated(_)
        ));
        assert_eq!(times.lock().unwrap().len(), 1);
        // Every other 5xx enters the schedule.
        for failure in [
            server(500, "INTERNAL", None),
            server(503, "PROVIDER_UNAVAILABLE", None),
            ApiFailure::Server { status: 503 },
            ApiFailure::Server { status: 502 },
            ApiFailure::Server { status: 524 },
            ApiFailure::Server { status: 200 },
            ApiFailure::Lost,
        ] {
            let (send, times) = scripted(vec![Err(failure), Ok("pair")]);
            assert!(matches!(
                run(schedule(120), None, || false, send).await,
                Outcome::Rotated("pair")
            ));
            assert_eq!(times.lock().unwrap().len(), 2);
        }
    }

    #[tokio::test]
    async fn a_cancelled_schedule_sends_nothing_more() {
        let calls = std::cell::Cell::new(0);
        let (send, times) = scripted(vec![]);
        let out = run(
            schedule(120),
            None,
            || calls.replace(calls.get() + 1) >= 1,
            send,
        )
        .await;
        assert!(matches!(out, Outcome::Cancelled));
        assert_eq!(
            times.lock().unwrap().len(),
            1,
            "the first send happened, the re-sends did not"
        );
    }

    #[tokio::test]
    async fn a_session_the_service_ended_is_gone_at_once() {
        let (send, times) = scripted(vec![Err(server(401, "SESSION_EXPIRED", None))]);
        assert!(matches!(
            run(schedule(120), None, || false, send).await,
            Outcome::Gone(_)
        ));
        assert_eq!(times.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_429_on_the_first_send_is_honoured_without_a_re_send() {
        let (send, times) = scripted(vec![Err(server(429, "RATE_LIMITED", Some(60)))]);
        assert!(matches!(
            run(schedule(120), None, || false, send).await,
            Outcome::NotRotated(_)
        ));
        assert_eq!(times.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_429_inside_the_schedule_delays_the_next_send_by_retry_after() {
        let (send, times) = scripted(vec![
            Err(ApiFailure::Timeout),
            Err(server(429, "RATE_LIMITED", Some(10))), // 10 units = 100 ms
            Ok("pair"),
        ]);
        let out = run(schedule(120), None, || false, send).await;
        assert!(matches!(out, Outcome::Rotated("pair")));
        let times = times.lock().unwrap();
        assert!(
            times[2] >= times[1] + Duration::from_millis(100),
            "waited for Retry-After: {times:?}"
        );
    }

    #[tokio::test]
    async fn a_429_whose_wait_passes_the_deadline_ends_the_schedule() {
        let (send, times) = scripted(vec![
            Err(ApiFailure::Timeout),
            Err(server(429, "RATE_LIMITED", Some(500))),
        ]);
        assert!(matches!(
            run(schedule(120), None, || false, send).await,
            Outcome::Uncertain(_)
        ));
        assert_eq!(times.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn resuming_after_a_restart_sends_at_the_first_point_still_ahead() {
        // 40 units after the first send: points 2, 8, 30 are past; the first send is at once.
        let (send, times) = scripted(vec![Ok("pair")]);
        let out = run(
            schedule(120),
            Some(Duration::from_millis(400)),
            || false,
            send,
        )
        .await;
        assert!(matches!(out, Outcome::Rotated("pair")));
        assert!(times.lock().unwrap()[0] < Duration::from_millis(30));
        // Resumed 1 unit after the first send: waits for the 2 s point.
        let (send, times) = scripted(vec![Ok("pair")]);
        let out = run(
            schedule(120),
            Some(Duration::from_millis(10)),
            || false,
            send,
        )
        .await;
        assert!(matches!(out, Outcome::Rotated("pair")));
        assert!(times.lock().unwrap()[0] >= Duration::from_millis(9));
    }

    #[tokio::test]
    async fn resuming_past_the_deadline_sends_nothing() {
        let (send, times) = scripted(vec![Ok("pair")]);
        let out = run(
            schedule(20),
            Some(Duration::from_millis(160)),
            || false,
            send,
        )
        .await;
        assert!(matches!(out, Outcome::Uncertain(_)));
        assert!(times.lock().unwrap().is_empty());
    }
}
