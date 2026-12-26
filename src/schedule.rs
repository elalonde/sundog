//! When the next round starts: the refresh interval, the backoff after
//! failed rounds, the wait that an error asks for, and a round at once after
//! the system wakes from a suspend.
//!
//! Every time here is read on the boot clock, `CLOCK_BOOTTIME`, which counts
//! the time of a suspend and does not move when the wall clock is set. A
//! wait thus ends at the right moment after a suspend, and a wall clock set
//! back by an hour never holds the refresh for an hour. The monotonic clock,
//! which stops during a suspend, is read only to see that one happened.
//! Nothing here sleeps or reads a clock by itself: the applet passes the
//! clocks in, so the rules can be tested at any moment.

use std::time::Duration;

/// The bounds of the refresh interval, in minutes. Fewer than 5 minutes
/// would ask the service more often than its forecasts change; more than
/// two hours would show a forecast that is old enough to mislead.
pub const MIN_REFRESH_MINUTES: u32 = 5;
pub const MAX_REFRESH_MINUTES: u32 = 120;

/// The wait after the first failed round. Each further failure doubles it.
const FIRST_BACKOFF_SECONDS: u64 = 10;

/// The longest wait of the backoff alone, so that the panel is current
/// again within a quarter of an hour of the network coming back.
const MAX_BACKOFF_SECONDS: u64 = 900;

/// The longest wait that an error may ask for. A service that asks for more
/// is taken to mean a day. The wait of an alert error has the same bound.
pub const MAX_ERROR_WAIT_SECONDS: u64 = 86400;

/// The wait that an error asks for, from the seconds that the service gave:
/// a negative count is no wait, and more than a day counts as a day. The
/// forecast, the area checks and the alerts all bound it this way, so that
/// none of them waits longer than the others for the same answer.
pub fn error_wait(seconds: i64) -> Duration {
    let seconds = u64::try_from(seconds).unwrap_or(0);
    Duration::from_secs(seconds.min(MAX_ERROR_WAIT_SECONDS))
}

/// How often the applet reads the clocks to see a resume.
pub const TICK: Duration = Duration::from_secs(30);

/// How much more the boot clock must move than the monotonic clock between
/// two readings for the gap to count as a suspend. The two clocks drift a
/// little apart without one, and a suspend of a few seconds needs no new
/// round.
const SUSPEND_GAP: Duration = Duration::from_secs(20);

/// One reading of the two clocks, as times since the system started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clocks {
    /// `CLOCK_BOOTTIME`: counts the time of a suspend.
    pub boot: Duration,
    /// `CLOCK_MONOTONIC`: stops during a suspend.
    pub monotonic: Duration,
}

impl Clocks {
    /// Reads both clocks of the system. The monotonic clock is read first,
    /// so that the boot clock, read an instant later, is never behind it.
    pub fn read() -> Clocks {
        let monotonic = read_clock(libc::CLOCK_MONOTONIC);
        let boot = read_clock(libc::CLOCK_BOOTTIME);
        Clocks { boot, monotonic }
    }
}

/// Whether the system was suspended between two readings of the clocks:
/// the boot clock moved at least `SUSPEND_GAP` more than the monotonic
/// clock.
pub fn suspended_between(last: Clocks, now: Clocks) -> bool {
    let boot = now.boot.saturating_sub(last.boot);
    let monotonic = now.monotonic.saturating_sub(last.monotonic);
    boot >= monotonic + SUSPEND_GAP
}

fn read_clock(clock: libc::clockid_t) -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid timespec that the call writes, and both
    // clocks exist on every Linux the applet runs on; the Flatpak sandbox
    // allows the call.
    let status = unsafe { libc::clock_gettime(clock, &mut time) };
    if status != 0 {
        return Duration::ZERO;
    }
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

/// A configured number of minutes held to the bounds: what the applet
/// uses, and what the settings page shows as the choice made.
pub fn bounded_minutes(refresh_minutes: u32) -> u32 {
    refresh_minutes.clamp(MIN_REFRESH_MINUTES, MAX_REFRESH_MINUTES)
}

/// The interval between two rounds for a configured number of minutes,
/// held to the bounds.
pub fn interval(refresh_minutes: u32) -> Duration {
    Duration::from_secs(u64::from(bounded_minutes(refresh_minutes)) * 60)
}

/// The wait after `failures` failed rounds in a row: 10 s, doubled for each
/// further failure, up to 15 minutes, and never longer than the interval.
pub fn backoff(failures: u32, interval: Duration) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    let seconds = (FIRST_BACKOFF_SECONDS << doublings).min(MAX_BACKOFF_SECONDS);
    Duration::from_secs(seconds).min(interval)
}

/// How a round ended, as the schedule needs to know it. A round that was
/// abandoned and a round that asks the alerts alone have no result, and
/// the schedule never hears of their end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    /// The round failed; `wait_seconds` is the wait that its error asked
    /// for, when it asked for one.
    Failure {
        wait_seconds: Option<i64>,
    },
}

/// Whether a round of the current place is due, and whether one runs.
/// Every time is a boot time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No round is due and none runs: before the first round, while the
    /// disk cache loads, and with no place.
    Idle,
    /// A round is due at this time, which is never before the end of the
    /// wait of an error.
    Due(Duration),
    /// A round runs since `since`. `queued` says that a reason to start one
    /// more came while it ran; that round starts when this one ends.
    /// `forecast` is how the round's forecast ended, once it has: the
    /// round itself ends only when its alert request ends too.
    Running {
        since: Duration,
        queued: bool,
        forecast: Option<Outcome>,
    },
}

/// What the schedule hears of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A round is wanted at once: the disk cache was loaded at start, the
    /// place was given alerts, or a job was lost while no round ran.
    Asked,
    /// The current place, or its forecast provider, changed.
    PlaceChanged,
    /// The settings have no usable place.
    NoPlace,
    /// `refresh_minutes` changed to this value.
    IntervalChanged(u32),
    /// The clocks were read at the tick every `TICK`.
    Tick,
    /// A message tries to start what is due.
    Poll,
    /// The forecast of the running round ended, before the round's alert
    /// request when it has one.
    ForecastEnded(Outcome),
    /// The running round ended as its forecast did: its alert request
    /// ended, or it had none.
    EndedAsForecast,
    /// The running round ended with this outcome. The refresh gives it for
    /// an end that no forecast gave: the job was lost, or the round could
    /// ask nothing.
    Ended(Outcome),
}

/// What the refresh does for a step of the schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start the round that came due.
    Start,
    /// Drop the round that runs: its result counts for nothing, and a round
    /// queued after it goes with it. The refresh needs to do nothing on it,
    /// because the slot of the jobs flags the job as abandoned before the
    /// schedule hears the change of place; the effect is there so that the
    /// tests of the schedule see that the round was dropped.
    Abandon,
}

/// The schedule of the rounds: its state, and the data that its events
/// read and set.
#[derive(Debug)]
pub struct Schedule {
    state: State,
    interval: Duration,
    /// Failed rounds in a row.
    failures: u32,
    /// The boot time at which the wait that an error asked for ends, while
    /// one was asked for. It is set as soon as the forecast fails, while
    /// the round's alert request may still run. This is the only copy of
    /// that wait: the rounds of the alerts alone read it here.
    wait_until: Option<Duration>,
    /// The clocks at the last tick, to compare the next one with.
    last_tick: Option<Clocks>,
}

impl Schedule {
    /// A schedule with no round due, as before the place is known.
    pub fn new(refresh_minutes: u32) -> Schedule {
        Schedule {
            state: State::Idle,
            interval: interval(refresh_minutes),
            failures: 0,
            wait_until: None,
            last_tick: None,
        }
    }

    #[cfg(test)]
    pub fn state(&self) -> State {
        self.state
    }

    #[cfg(test)]
    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// The end of the wait of an error, as kept, also once it has passed.
    #[cfg(test)]
    pub fn wait_until(&self) -> Option<Duration> {
        self.wait_until
    }

    /// The interval between two rounds that the settings give.
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// Whether the wait that the error of the last round asked for still
    /// runs at the boot time `now`. Every reader of that wait asks here.
    pub fn waits(&self, now: Duration) -> bool {
        self.wait_until.is_some_and(|until| until > now)
    }

    /// The boot time at which a round is next due, when one is.
    pub fn due(&self) -> Option<Duration> {
        match self.state {
            State::Due(at) => Some(at),
            State::Idle | State::Running { .. } => None,
        }
    }

    /// The boot time at which the running round started, while one runs.
    pub fn running_since(&self) -> Option<Duration> {
        match self.state {
            State::Running { since, .. } => Some(since),
            State::Idle | State::Due(_) => None,
        }
    }

    /// `now`, or the end of the wait of an error when that is later: the
    /// soonest that a round asked for at once may start.
    fn soon(&self, now: Duration) -> Duration {
        self.wait_until.map_or(now, |until| until.max(now))
    }

    /// The effect of leaving the state: a round that runs is abandoned.
    fn abandoned(&self) -> Option<Effect> {
        matches!(self.state, State::Running { .. }).then_some(Effect::Abandon)
    }

    /// Takes one event at the clocks `now` and gives what the refresh must
    /// do for it, if anything.
    ///
    /// No event gives a due time before the end of the wait of an error,
    /// except a change of place, which ends that wait: a resume or a new
    /// interval would otherwise ask a service that asked for a pause. And
    /// the end of a round changes nothing unless a round runs, so that a
    /// late end, or the end of a round of the alerts alone, never moves the
    /// next round or the backoff.
    pub fn step(&mut self, now: Clocks, event: Event) -> Option<Effect> {
        let at = now.boot;
        match event {
            Event::Asked => {
                self.state = match self.state {
                    State::Running {
                        since, forecast, ..
                    } => State::Running {
                        since,
                        queued: true,
                        forecast,
                    },
                    State::Idle | State::Due(_) => State::Due(self.soon(at)),
                };
                None
            }
            Event::PlaceChanged => {
                // The count and the wait belonged to the old place.
                let effect = self.abandoned();
                self.failures = 0;
                self.wait_until = None;
                self.state = State::Due(at);
                effect
            }
            Event::NoPlace => {
                let effect = self.abandoned();
                self.failures = 0;
                self.wait_until = None;
                self.state = State::Idle;
                effect
            }
            Event::IntervalChanged(minutes) => {
                // The new interval applies from the next wait: the round
                // already due keeps its time, and the wait keeps its end.
                self.interval = interval(minutes);
                self.failures = 0;
                None
            }
            Event::Tick => {
                let suspended = self
                    .last_tick
                    .is_some_and(|last| suspended_between(last, now));
                self.last_tick = Some(now);
                if suspended {
                    // The failures before a suspend say little about the
                    // network now, so the count starts again, and a round
                    // starts at once unless the wait of an error runs. With
                    // no round due, none is made due: there may be no place
                    // yet, and nothing would start it.
                    self.failures = 0;
                    self.state = match self.state {
                        State::Idle => State::Idle,
                        State::Due(_) => State::Due(self.soon(at)),
                        State::Running {
                            since, forecast, ..
                        } => State::Running {
                            since,
                            queued: true,
                            forecast,
                        },
                    };
                }
                None
            }
            Event::Poll => match self.state {
                State::Due(due) if at >= due => {
                    self.state = State::Running {
                        since: at,
                        queued: false,
                        forecast: None,
                    };
                    Some(Effect::Start)
                }
                _ => None,
            },
            Event::ForecastEnded(outcome) => {
                let State::Running { since, queued, .. } = self.state else {
                    return None;
                };
                // The wait runs from the end of the forecast, not of the
                // round. A switch that gives the place alerts while the
                // round's alert request runs must find the wait running,
                // or the alerts would not be asked alone for the whole
                // wait.
                if let Outcome::Failure {
                    wait_seconds: Some(seconds),
                } = outcome
                {
                    self.wait_until = Some(at + error_wait(seconds));
                }
                self.state = State::Running {
                    since,
                    queued,
                    forecast: Some(outcome),
                };
                None
            }
            Event::EndedAsForecast => {
                let State::Running { forecast, .. } = self.state else {
                    return None;
                };
                // A round whose forecast said nothing counts as failed, so
                // that the schedule never waits for an end that will not
                // come.
                let outcome = forecast.unwrap_or(Outcome::Failure { wait_seconds: None });
                self.step(now, Event::Ended(outcome))
            }
            Event::Ended(outcome) => {
                let State::Running {
                    since,
                    queued,
                    forecast,
                } = self.state
                else {
                    return None;
                };
                // The wait of a forecast that failed with one was set when
                // the forecast ended; the alert request after it must not
                // lengthen that wait.
                let waits_already = matches!(
                    forecast,
                    Some(Outcome::Failure {
                        wait_seconds: Some(_)
                    })
                );
                let due = match outcome {
                    Outcome::Success => {
                        self.failures = 0;
                        self.wait_until = None;
                        if queued { at } else { since + self.interval }
                    }
                    Outcome::Failure { wait_seconds } => {
                        self.failures += 1;
                        if !waits_already {
                            self.wait_until = wait_seconds.map(|seconds| at + error_wait(seconds));
                        }
                        if queued {
                            // The queued reason asks for a round at once;
                            // only the wait of the error holds it back, not
                            // the backoff.
                            self.soon(at)
                        } else {
                            let backoff = backoff(self.failures, self.interval);
                            (at + backoff).max(self.soon(at))
                        }
                    }
                };
                self.state = State::Due(due);
                None
            }
        }
    }
}

/// Whether a round that asks the alerts alone is planned. Such rounds come
/// once an interval while the forecast's service asked for a pause and the
/// alerts come from another service, which asked for nothing. They make no
/// forecast request and have no result for the schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    /// No round of the alerts alone is planned.
    NoPause,
    /// The forecast of the last round ended with an error that asked for a
    /// wait; while that wait runs and the alerts come from another
    /// provider, a round of the alerts alone is due at this boot time.
    Paused(Duration),
}

/// What the plan of the rounds of the alerts alone hears of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseEvent {
    /// The forecast of a round that started at `started` ended, with an
    /// error that asked for a wait or not.
    ForecastEnded { started: Duration, with_wait: bool },
    /// A message tries to start what is due.
    Poll(PollFacts),
    /// The user's switch gave the current place alerts from another
    /// provider.
    AlertsGiven,
    /// The alert provider of the current place changed in another way, or
    /// went.
    AlertProviderChanged,
    /// The current place, or its forecast provider, changed, or there is no
    /// place.
    PlaceChanged,
}

/// What a poll of the rounds of the alerts alone needs to know besides the
/// schedule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PollFacts {
    /// The alerts of the current place come from another provider than its
    /// forecast.
    pub from_another_provider: bool,
    /// A job holds the memory cache, so no round can start now.
    pub cache_held: bool,
    /// The wait that the last alert error asked for still runs, so no alert
    /// request may be made.
    pub alert_wait_runs: bool,
    /// A round of the schedule ran before the schedule heard this poll.
    /// It is read before that step, so that the poll which starts a round
    /// does not count that round as already running.
    pub round_runs: bool,
}

/// The one thing that a step of the pause can ask of the refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseEffect {
    /// Start the round that asks the alerts alone.
    StartAlertsAlone,
}

impl Pause {
    /// Takes one event at the boot time `now` and gives the next state and
    /// what the refresh must do, if anything.
    ///
    /// The pause keeps no end of the wait of its own: whether the
    /// forecast's wait runs is read from `schedule`, which keeps the only
    /// copy, as is the interval. Two copies would disagree, for instance
    /// after a lost job that ended the schedule's wait.
    pub fn step(
        self,
        schedule: &Schedule,
        now: Duration,
        event: PauseEvent,
    ) -> (Pause, Option<PauseEffect>) {
        let interval = schedule.interval();
        match event {
            PauseEvent::ForecastEnded {
                started,
                with_wait: true,
            } => (Pause::Paused(started + interval), None),
            PauseEvent::ForecastEnded {
                with_wait: false, ..
            } => (Pause::NoPause, None),
            PauseEvent::Poll(facts) => {
                let Pause::Paused(at) = self else {
                    return (self, None);
                };
                if !schedule.waits(now) {
                    if facts.round_runs {
                        // While a round of the schedule runs, the pause is
                        // kept, and gives no due time while the wait does
                        // not run: the poll at that round's end reads the
                        // wait that the round leaves, and only then ends
                        // the pause.
                        return (self, None);
                    }
                    // The round of the schedule that comes due at the end
                    // of the wait asks the forecast and the alerts.
                    return (Pause::NoPause, None);
                }
                if now < at || !facts.from_another_provider {
                    return (self, None);
                }
                if facts.alert_wait_runs {
                    // No alert request may be made now, so this round is
                    // skipped and the next comes an interval later. This
                    // is tested before the held cache: a due time left in
                    // the past would wake the applet in a loop.
                    return (Pause::Paused(now + interval), None);
                }
                if facts.cache_held {
                    // The end of the job that holds the cache polls again.
                    return (self, None);
                }
                (
                    Pause::Paused(now + interval),
                    Some(PauseEffect::StartAlertsAlone),
                )
            }
            PauseEvent::AlertsGiven if schedule.waits(now) => {
                // The round that the switch asks of the schedule waits for
                // the end of the forecast's wait, so the alerts are asked
                // alone at the next poll.
                (Pause::Paused(now), None)
            }
            PauseEvent::AlertsGiven
            | PauseEvent::AlertProviderChanged
            | PauseEvent::PlaceChanged => (Pause::NoPause, None),
        }
    }

    /// The boot time at which a round of the alerts alone is due, for the
    /// wake-up of the applet: only while the forecast's wait runs and the
    /// alerts come from another provider.
    pub fn due(
        self,
        schedule: &Schedule,
        now: Duration,
        from_another_provider: bool,
    ) -> Option<Duration> {
        match self {
            Pause::Paused(at) if from_another_provider && schedule.waits(now) => Some(at),
            Pause::Paused(_) | Pause::NoPause => None,
        }
    }
}

/// The state of the applet's wake-up for the next due time. Each sleep has
/// a number, and its end brings that number back: a sleep is never
/// cancelled, and the number tells the armed sleep from an older one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// No due time: no sleep counts, and one that still runs is an old one.
    Idle,
    /// Sleep `number` runs and ends at the boot time `due`.
    Armed { due: Duration, number: u64 },
    /// The armed sleep for this due time ended, and the due time after the
    /// poll that followed was not later than now: that poll could not
    /// start it. Only another message can, and it polls itself, so no
    /// sleep counts until a later due time comes.
    Spent(Duration),
}

/// What the wake-up hears of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeEvent {
    /// A message that changed the refresh ended, with the due time that the
    /// refresh gave after its poll, at the boot time `now`.
    Due {
        due: Option<Duration>,
        now: Duration,
    },
    /// Sleep `number` ended.
    Ended(u64),
}

/// A sleep for the applet to start: its number, which its end brings back,
/// and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    pub number: u64,
    pub length: Duration,
}

/// The wake-up of the applet for the next due time: its state and the
/// number of the last sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeUp {
    state: Wake,
    last_number: u64,
}

impl Default for WakeUp {
    fn default() -> WakeUp {
        WakeUp {
            state: Wake::Idle,
            last_number: 0,
        }
    }
}

impl WakeUp {
    #[cfg(test)]
    pub fn state(&self) -> Wake {
        self.state
    }

    /// Takes one event and gives the sleep to start, if any.
    ///
    /// A due time that is not later than now after a spent sleep starts no
    /// sleep: the poll could not start it, and a sleep of zero length would
    /// wake the applet in a loop with no pause. The end of a sleep that is
    /// not the armed one changes nothing, and the same due time twice
    /// starts one sleep, so that each due time gets one wake-up.
    pub fn step(&mut self, event: WakeEvent) -> Option<Sleep> {
        match (self.state, event) {
            (_, WakeEvent::Due { due: None, .. }) => {
                self.state = Wake::Idle;
                None
            }
            (Wake::Armed { due, .. }, WakeEvent::Due { due: Some(new), .. }) if new == due => None,
            (
                Wake::Spent(_),
                WakeEvent::Due {
                    due: Some(due),
                    now,
                },
            ) if due <= now => {
                self.state = Wake::Spent(due);
                None
            }
            (
                _,
                WakeEvent::Due {
                    due: Some(due),
                    now,
                },
            ) => {
                self.last_number += 1;
                self.state = Wake::Armed {
                    due,
                    number: self.last_number,
                };
                Some(Sleep {
                    number: self.last_number,
                    length: due.saturating_sub(now),
                })
            }
            (Wake::Armed { due, number }, WakeEvent::Ended(ended)) if ended == number => {
                self.state = Wake::Spent(due);
                None
            }
            (_, WakeEvent::Ended(_)) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refresh::tests::at;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// The end of a round that failed, with the wait in seconds that the
    /// error asks for, if any.
    fn failure(wait: Option<i64>) -> Event {
        Event::Ended(Outcome::Failure { wait_seconds: wait })
    }

    /// The events of the schedule as the calls of the refresh, so that each
    /// test reads as the story that it tells.
    trait Calls {
        /// A poll: gives whether it started a round.
        fn begin(&mut self, now: Clocks) -> bool;
        /// The round that runs ends with success.
        fn succeeded(&mut self, now: Clocks);
        /// The round that runs fails. `wait` is the wait in seconds that its
        /// error asks for, if any.
        fn failed(&mut self, now: Clocks, wait: Option<i64>);
        fn start(&mut self, now: Clocks);
        fn place_changed(&mut self, now: Clocks);
        fn interval_changed(&mut self, minutes: u32);
        /// A tick: gives whether it saw a suspend.
        fn tick(&mut self, now: Clocks) -> bool;
        /// Two ticks that see a suspend, the second at `now`.
        fn resumed(&mut self, now: Clocks);
    }

    impl Calls for Schedule {
        fn begin(&mut self, now: Clocks) -> bool {
            self.step(now, Event::Poll) == Some(Effect::Start)
        }
        fn succeeded(&mut self, now: Clocks) {
            self.step(now, Event::Ended(Outcome::Success));
        }
        fn failed(&mut self, now: Clocks, wait: Option<i64>) {
            self.step(now, failure(wait));
        }
        fn start(&mut self, now: Clocks) {
            self.step(now, Event::Asked);
        }
        fn place_changed(&mut self, now: Clocks) {
            self.step(now, Event::PlaceChanged);
        }
        fn interval_changed(&mut self, minutes: u32) {
            self.step(at(0), Event::IntervalChanged(minutes));
        }
        fn tick(&mut self, now: Clocks) -> bool {
            let suspended = self
                .last_tick
                .is_some_and(|last| suspended_between(last, now));
            self.step(now, Event::Tick);
            suspended
        }
        fn resumed(&mut self, now: Clocks) {
            let before = Clocks {
                boot: now.boot - Duration::from_secs(60),
                monotonic: now.monotonic - Duration::from_secs(60),
            };
            self.tick(before);
            let after = Clocks {
                boot: now.boot,
                monotonic: now.monotonic - Duration::from_secs(30),
            };
            assert!(self.tick(after));
        }
    }

    /// The boot times, in seconds, at which `schedule` starts a round when
    /// asked every second from `from` to `to`, each round failing at once
    /// with an error that asks for no wait.
    fn starts_of_failures(schedule: &mut Schedule, from: u64, to: u64) -> Vec<u64> {
        let mut started = Vec::new();
        for second in from..=to {
            if schedule.begin(at(second)) {
                started.push(second);
                schedule.failed(at(second), None);
            }
        }
        started
    }

    // The interval is the configured number of minutes held to 5 to 120: 1
    // minute is taken as 5, 500 as 120.
    #[test]
    fn the_interval_is_held_to_5_and_120_minutes() {
        let minutes = |m: u32| interval(m).as_secs() / 60;
        assert_eq!(minutes(0), 5);
        assert_eq!(minutes(1), 5);
        assert_eq!(minutes(5), 5);
        assert_eq!(minutes(15), 15);
        assert_eq!(minutes(120), 120);
        assert_eq!(minutes(500), 120);
        assert_eq!(Schedule::new(1).interval, Duration::from_secs(300));
    }

    // The first round starts at once at start. While it runs, no second
    // round starts, and a resume in that time gives one round right after
    // it ends. A successful round makes the next one due one interval after
    // its own start, even when it took long; a change of place starts one
    // at once.
    #[test]
    fn rounds_start_at_start_after_each_interval_and_one_at_a_time() {
        let mut schedule = Schedule::new(15);
        assert!(!schedule.begin(at(0)));
        schedule.start(at(100));
        assert!(schedule.begin(at(100)));
        assert!(!schedule.begin(at(101)));
        schedule.resumed(at(102));
        schedule.start(at(103));
        assert!(!schedule.begin(at(104)));
        schedule.succeeded(at(105));
        assert!(schedule.begin(at(105)));
        assert!(!schedule.begin(at(106)));
        schedule.succeeded(at(110));

        assert_eq!(schedule.due(), Some(Duration::from_secs(105 + 900)));
        assert!(!schedule.begin(at(1004)));
        assert!(schedule.begin(at(1005)));
        schedule.succeeded(at(2000));
        assert!(schedule.begin(at(2000)));
        schedule.succeeded(at(2001));

        schedule.place_changed(at(2100));
        assert!(schedule.begin(at(2100)));
        schedule.succeeded(at(2101));

        let mut short = Schedule::new(1);
        short.start(at(0));
        assert!(short.begin(at(0)));
        short.succeeded(at(0));
        assert!(!short.begin(at(60)));
        assert!(!short.begin(at(299)));
        assert!(short.begin(at(300)));
    }

    // A change of the interval applies from the next wait: the round that is
    // already due keeps its time, and the one after it uses the new interval.
    #[test]
    fn a_new_interval_applies_from_the_next_wait() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        assert!(schedule.begin(at(0)));
        schedule.succeeded(at(1));
        schedule.interval_changed(60);
        assert!(!schedule.begin(at(899)));
        assert!(schedule.begin(at(900)));
        schedule.succeeded(at(901));
        assert_eq!(schedule.due(), Some(Duration::from_secs(900 + 3600)));
    }

    // The waits after 1 to 9 failed rounds in a row are 10, 20, 40, 80, 160,
    // 320 and 640 s, then 900 s; with an interval of 5 minutes, never more
    // than 300 s.
    #[test]
    fn the_backoff_doubles_up_to_15_minutes_and_the_interval() {
        let fifteen = interval(15);
        let waits: Vec<u64> = (1..=9).map(|f| backoff(f, fifteen).as_secs()).collect();
        assert_eq!(waits, [10, 20, 40, 80, 160, 320, 640, 900, 900]);
        let five = interval(5);
        let waits: Vec<u64> = (1..=9).map(|f| backoff(f, five).as_secs()).collect();
        assert_eq!(waits, [10, 20, 40, 80, 160, 300, 300, 300, 300]);
        assert_eq!(backoff(1000, interval(120)).as_secs(), 900);
    }

    // Rounds that keep failing start at the waits of the backoff, and the
    // first success puts the next round one interval later.
    #[test]
    fn failed_rounds_are_retried_at_the_waits_of_the_backoff() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        let started = starts_of_failures(&mut schedule, 0, 3000);
        assert_eq!(started, [0, 10, 30, 70, 150, 310, 630, 1270, 2170]);
        assert_eq!(schedule.failures(), 9);
        assert!(schedule.begin(at(3070)));
        schedule.succeeded(at(3071));
        assert_eq!(schedule.failures(), 0);
        assert_eq!(schedule.due(), Some(Duration::from_secs(3070 + 900)));
    }

    // An error that asks for 120 s holds the next round that long, though
    // the backoff alone would be 10 s. A wait of more than a day is taken
    // as a day, and is not cut to the interval.
    #[test]
    fn the_wait_of_an_error_holds_the_next_round() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        assert!(schedule.begin(at(0)));
        schedule.failed(at(0), Some(120));
        assert!(!schedule.begin(at(119)));
        assert!(schedule.begin(at(120)));
        schedule.failed(at(120), Some(5 * 86400));
        assert!(!schedule.begin(at(120 + 86399)));
        assert!(schedule.begin(at(120 + 86400)));
    }

    // During the wait of an error, a change of the interval and a resume
    // start no round before the wait ends, and they reset the count of
    // failures; a change of place ends the wait at once.
    #[test]
    fn only_a_change_of_place_ends_the_wait_of_an_error() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        assert!(schedule.begin(at(0)));
        schedule.failed(at(0), Some(86400));
        schedule.interval_changed(5);
        assert_eq!(schedule.failures(), 0);
        assert!(!schedule.begin(at(301)));
        schedule.resumed(at(400));
        assert!(!schedule.begin(at(400)));
        assert!(!schedule.begin(at(86399)));
        assert!(schedule.begin(at(86400)));
        schedule.failed(at(86400), Some(86400));

        schedule.place_changed(at(90000));
        assert!(schedule.begin(at(90000)));
    }

    /// Two readings 30 s apart on the monotonic clock, between which the
    /// boot clock moved `boot_gain` seconds.
    fn tick_pair(schedule: &mut Schedule, start: u64, boot_gain: u64) -> (Clocks, bool) {
        schedule.tick(at(start));
        let later = Clocks {
            boot: Duration::from_secs(start + boot_gain),
            monotonic: Duration::from_secs(start + 30),
        };
        (later, schedule.tick(later))
    }

    // When the boot clock moves at least 20 s more than the monotonic clock
    // between two ticks, the system was suspended: the count of failures is
    // reset and a round starts at once. A gap of 19 s is not a suspend.
    #[test]
    fn a_jump_of_the_boot_clock_starts_a_round_and_resets_the_count() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        starts_of_failures(&mut schedule, 0, 100);
        assert_eq!(schedule.failures(), 4);
        assert_eq!(schedule.due(), Some(Duration::from_secs(70 + 80)));

        let (_, suspended) = tick_pair(&mut schedule, 100, 49);
        assert!(!suspended);
        assert_eq!(schedule.failures(), 4);

        let (now, suspended) = tick_pair(&mut schedule, 200, 50);
        assert!(suspended);
        assert_eq!(schedule.failures(), 0);
        assert!(schedule.begin(now));
    }

    // A suspend during the wait of an error starts no round before that
    // wait ends, and the time of the suspend counts toward the wait: after
    // 100 s awake and a suspend of an hour, the 120 s wait is over.
    #[test]
    fn a_resume_during_the_wait_of_an_error_waits_for_its_end() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(1000));
        assert!(schedule.begin(at(1000)));
        schedule.failed(at(1000), Some(120));

        let (now, suspended) = tick_pair(&mut schedule, 1060, 50);
        assert!(suspended);
        assert_eq!(now.boot, Duration::from_secs(1110));
        assert!(!schedule.begin(now));
        assert!(schedule.begin(at(1120)));
        schedule.failed(at(1120), Some(120));

        schedule.tick(at(1150));
        let woke = Clocks {
            boot: Duration::from_secs(1150 + 3600),
            monotonic: Duration::from_secs(1180),
        };
        assert!(schedule.tick(woke));
        assert!(schedule.begin(woke));
    }

    // The boot clock is the one that counts from the start of the system,
    // as the uptime that the kernel reports does, and never runs behind the
    // monotonic clock, which stops during a suspend.
    #[test]
    fn the_boot_clock_is_the_uptime_of_the_system() {
        let uptime: f64 = std::fs::read_to_string("/proc/uptime")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let clocks = Clocks::read();
        assert!(
            (clocks.boot.as_secs_f64() - uptime).abs() < 2.0,
            "{clocks:?} {uptime}"
        );
        assert!(clocks.boot >= clocks.monotonic, "{clocks:?}");
    }

    // A change of place while a round runs abandons that round: the round
    // of the new place may start at once, and the late end of the old one,
    // a failure with a wait, changes neither the count nor the waits. When
    // the place is removed while a round runs, no round is due after it,
    // and its late end makes none due.
    #[test]
    fn a_round_for_an_old_place_is_discarded() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(0));
        assert!(schedule.begin(at(0)));
        assert_eq!(
            schedule.step(at(5), Event::PlaceChanged),
            Some(Effect::Abandon)
        );
        schedule.failed(at(6), Some(600));
        assert_eq!(schedule.failures(), 0);
        assert_eq!(schedule.wait_until(), None);
        assert!(schedule.begin(at(6)));

        assert_eq!(schedule.step(at(7), Event::NoPlace), Some(Effect::Abandon));
        schedule.succeeded(at(7));
        assert_eq!(schedule.state(), State::Idle);
        assert!(!schedule.begin(at(10_000)));
    }

    // A resume while a round runs queues one more round after it. When the
    // place then changes, the running round is abandoned and the queued
    // round goes with it: the new place's round starts at once, and after
    // it succeeds the next round waits for the whole interval.
    #[test]
    fn abandoning_a_round_also_drops_the_round_queued_after_it() {
        let mut schedule = Schedule::new(15);
        schedule.start(at(100));
        assert!(schedule.begin(at(100)));
        schedule.resumed(at(105));
        assert!(
            !schedule.begin(at(105)),
            "the queued round waits for the running one"
        );

        schedule.place_changed(at(106));
        assert!(schedule.begin(at(106)));
        schedule.succeeded(at(108));
        assert_eq!(schedule.due(), Some(Duration::from_secs(106 + 15 * 60)));
        assert!(!schedule.begin(at(109)));
    }

    /// A schedule of 15 minutes in `state`, after `failures` failed rounds,
    /// with the wait of an error ending at `wait` seconds when given.
    fn schedule_in(state: State, failures: u32, wait: Option<u64>) -> Schedule {
        Schedule {
            state,
            interval: interval(15),
            failures,
            wait_until: wait.map(secs),
            last_tick: None,
        }
    }

    /// What one event at `now` seconds does to a schedule in `state` with
    /// two failures and the wait `wait`: the next state, the count, the end
    /// of the wait in seconds and the effect.
    fn after(
        state: State,
        wait: Option<u64>,
        now: u64,
        event: Event,
    ) -> (State, u32, Option<u64>, Option<Effect>) {
        let mut schedule = schedule_in(state, 2, wait);
        let effect = schedule.step(at(now), event);
        let wait = schedule.wait_until.map(|w| w.as_secs());
        (schedule.state, schedule.failures, wait, effect)
    }

    fn running(since: u64, queued: bool) -> State {
        holding(since, queued, None)
    }

    /// A round that runs since `since`, whose forecast ended with
    /// `forecast` when one is given.
    fn holding(since: u64, queued: bool, forecast: Option<Outcome>) -> State {
        State::Running {
            since: secs(since),
            queued,
            forecast,
        }
    }

    fn due(at: u64) -> State {
        State::Due(secs(at))
    }

    /// A tick at 1000 s after one at 900 s, between which the boot clock
    /// moved 100 s and the monotonic clock `monotonic` seconds.
    fn tick_after(state: State, wait: Option<u64>, monotonic: u64) -> (State, u32, Option<Clocks>) {
        let mut schedule = schedule_in(state, 2, wait);
        schedule.last_tick = Some(at(900));
        let now = Clocks {
            boot: secs(1000),
            monotonic: secs(900 + monotonic),
        };
        assert_eq!(schedule.step(now, Event::Tick), None);
        (schedule.state, schedule.failures, schedule.last_tick)
    }

    // Each transition of the schedule, with the clocks at 1000 s, an
    // interval of 15 minutes and two failed rounds before: from each
    // state, a round asked, a change of place, no place, a new interval, a
    // tick with and without a suspend, a poll and the end of a round each
    // give the next state, failure count, end of the wait and effect that
    // the assertions below spell out for that state and event.
    #[test]
    fn each_event_of_the_schedule_gives_the_state_of_its_row() {
        let idle = State::Idle;
        // A round asked: at once, or at the end of the wait; while a round
        // runs, one more is queued.
        assert_eq!(
            after(idle, None, 1000, Event::Asked),
            (due(1000), 2, None, None)
        );
        assert_eq!(
            after(idle, Some(1200), 1000, Event::Asked),
            (due(1200), 2, Some(1200), None)
        );
        assert_eq!(
            after(due(5000), None, 1000, Event::Asked),
            (due(1000), 2, None, None)
        );
        assert_eq!(
            after(due(5000), Some(1200), 1000, Event::Asked),
            (due(1200), 2, Some(1200), None)
        );
        assert_eq!(
            after(running(900, false), None, 1000, Event::Asked),
            (running(900, true), 2, None, None)
        );

        // A change of place: at once, with the count and the wait ended;
        // a round that runs is abandoned with the round queued after it.
        for state in [idle, due(5000)] {
            assert_eq!(
                after(state, Some(1200), 1000, Event::PlaceChanged),
                (due(1000), 0, None, None)
            );
        }
        assert_eq!(
            after(running(900, true), Some(1200), 1000, Event::PlaceChanged),
            (due(1000), 0, None, Some(Effect::Abandon))
        );

        // No place, from any state.
        for state in [idle, due(5000)] {
            assert_eq!(
                after(state, Some(1200), 1000, Event::NoPlace),
                (idle, 0, None, None)
            );
        }
        assert_eq!(
            after(running(900, true), Some(1200), 1000, Event::NoPlace),
            (idle, 0, None, Some(Effect::Abandon))
        );

        // A new interval resets the count and applies from the next wait.
        for state in [idle, due(5000), running(900, true)] {
            let mut schedule = schedule_in(state, 2, Some(1200));
            assert_eq!(schedule.step(at(1000), Event::IntervalChanged(60)), None);
            assert_eq!(schedule.state, state);
            assert_eq!(
                (schedule.failures, schedule.wait_until),
                (0, Some(secs(1200)))
            );
            assert_eq!(schedule.interval, secs(3600));
        }

        // A tick with no suspend keeps all but its clocks.
        for state in [idle, due(5000), running(900, false)] {
            let kept = Clocks {
                boot: secs(1000),
                monotonic: secs(990),
            };
            assert_eq!(tick_after(state, None, 90), (state, 2, Some(kept)));
        }
        // A tick that sees a suspend: the count starts again; a due round
        // comes at once, or at the end of the wait; a running round gets
        // one queued; with no round due, none is made due.
        let kept = Some(Clocks {
            boot: secs(1000),
            monotonic: secs(930),
        });
        assert_eq!(tick_after(idle, None, 30), (idle, 0, kept));
        assert_eq!(tick_after(due(5000), None, 30), (due(1000), 0, kept));
        assert_eq!(tick_after(due(5000), Some(1200), 30), (due(1200), 0, kept));
        assert_eq!(
            tick_after(running(900, false), None, 30),
            (running(900, true), 0, kept)
        );

        // A poll starts a round that is due, and nothing else.
        assert_eq!(
            after(due(1000), None, 1000, Event::Poll),
            (running(1000, false), 2, None, Some(Effect::Start))
        );
        assert_eq!(
            after(due(1001), None, 1000, Event::Poll),
            (due(1001), 2, None, None)
        );
        assert_eq!(after(idle, None, 1000, Event::Poll), (idle, 2, None, None));
        assert_eq!(
            after(running(900, true), None, 1000, Event::Poll),
            (running(900, true), 2, None, None)
        );

        // The end of a round with none queued: a success makes the next
        // round due an interval after the start of this one; a failure
        // waits for the backoff of the new count, 40 s after a third
        // failure, or for the wait of its error when that is longer, at
        // most a day.
        let success = Event::Ended(Outcome::Success);
        assert_eq!(
            after(running(900, false), Some(950), 1000, success),
            (due(1800), 0, None, None)
        );
        assert_eq!(
            after(running(900, false), None, 1000, failure(None)),
            (due(1040), 3, None, None)
        );
        assert_eq!(
            after(running(900, false), None, 1000, failure(Some(20))),
            (due(1040), 3, Some(1020), None)
        );
        assert_eq!(
            after(running(900, false), None, 1000, failure(Some(120))),
            (due(1120), 3, Some(1120), None)
        );
        assert_eq!(
            after(running(900, false), None, 1000, failure(Some(5 * 86400))),
            (due(87400), 3, Some(87400), None)
        );
        // With a round queued: at once after a success; after a failure at
        // once or at the end of its wait, never after the backoff.
        assert_eq!(
            after(running(900, true), Some(950), 1000, success),
            (due(1000), 0, None, None)
        );
        assert_eq!(
            after(running(900, true), None, 1000, failure(None)),
            (due(1000), 3, None, None)
        );
        assert_eq!(
            after(running(900, true), None, 1000, failure(Some(120))),
            (due(1120), 3, Some(1120), None)
        );

        // The end of a round with none running changes nothing.
        for state in [idle, due(5000)] {
            for event in [success, failure(None), failure(Some(120))] {
                assert_eq!(
                    after(state, Some(1200), 1000, event),
                    (state, 2, Some(1200), None)
                );
            }
        }
    }

    // The forecast of a running round ends at 1000 s, before the round's
    // alert request, with an interval of 15 minutes and two failed rounds
    // before. A failure with a wait of 600 s starts the wait at once, while
    // the round runs on and keeps that outcome; a model, or a failure with
    // no wait, is kept and leaves the wait as it was. The round's end 30 s
    // later neither moves nor lengthens that wait: the next round is due at
    // its end, or at the end of the backoff when that is later, also with a
    // round queued. A round whose forecast did not end counts as failed
    // with no wait. While the wait of that forecast runs, the switch that
    // gives the place alerts plans a round of the alerts alone at once.
    #[test]
    fn a_failed_forecast_starts_its_wait_before_the_round_ends() {
        let long = Outcome::Failure {
            wait_seconds: Some(600),
        };
        let short = Outcome::Failure {
            wait_seconds: Some(20),
        };
        let none = Outcome::Failure { wait_seconds: None };
        for queued in [false, true] {
            assert_eq!(
                after(running(900, queued), None, 1000, Event::ForecastEnded(long)),
                (holding(900, queued, Some(long)), 2, Some(1600), None)
            );
            for outcome in [Outcome::Success, none] {
                let ended = Event::ForecastEnded(outcome);
                assert_eq!(
                    after(running(900, queued), Some(950), 1000, ended),
                    (holding(900, queued, Some(outcome)), 2, Some(950), None)
                );
            }
        }

        // The round's end, as its forecast ended or with the failure that
        // its forecast gave: the wait stays that of the forecast.
        let cases = [
            (long, false, Event::EndedAsForecast, 1600, Some(1600)),
            (long, true, Event::EndedAsForecast, 1600, Some(1600)),
            (long, false, Event::Ended(long), 1600, Some(1600)),
            (long, true, Event::Ended(long), 1600, Some(1600)),
            (short, false, Event::EndedAsForecast, 1070, Some(1020)),
            (short, true, Event::EndedAsForecast, 1030, Some(1020)),
        ];
        for (outcome, queued, end, next, wait) in cases {
            let mut schedule = schedule_in(running(900, queued), 2, None);
            schedule.step(at(1000), Event::ForecastEnded(outcome));
            assert_eq!(schedule.step(at(1030), end), None);
            assert_eq!(
                (schedule.state, schedule.failures, schedule.wait_until),
                (due(next), 3, wait.map(secs)),
                "{outcome:?} {queued} {end:?}"
            );
        }
        let mut schedule = schedule_in(running(900, false), 2, None);
        schedule.step(at(1000), Event::ForecastEnded(Outcome::Success));
        schedule.step(at(1030), Event::EndedAsForecast);
        assert_eq!(
            (schedule.state, schedule.failures, schedule.wait_until),
            (due(1800), 0, None)
        );
        assert_eq!(
            after(running(900, false), None, 1030, Event::EndedAsForecast),
            (due(1070), 3, None, None)
        );

        // Neither event changes anything when no round runs.
        for state in [State::Idle, due(5000)] {
            for event in [Event::ForecastEnded(long), Event::EndedAsForecast] {
                assert_eq!(
                    after(state, Some(1200), 1000, event),
                    (state, 2, Some(1200), None)
                );
            }
        }

        let mut schedule = schedule_in(running(900, false), 2, None);
        schedule.step(at(1000), Event::ForecastEnded(long));
        let (pause, _) = Pause::NoPause.step(&schedule, secs(1010), PauseEvent::AlertsGiven);
        assert_eq!(pause, Pause::Paused(secs(1010)));
    }

    // Each forbidden move of the schedule, tried from every state where it
    // could happen: a poll while a round runs starts none; a round asked, a
    // resume and a new interval during the wait of an error give no due
    // time before its end, and a new interval moves neither the due time
    // nor the wait; the end of a round or of its forecast in Idle or Due
    // changes nothing; every end of a running round leaves a round due;
    // the forecast of a running round that ends with a wait starts that
    // wait at once and leaves the round running; a tick that sees a
    // suspend in Idle leaves Idle; no place while a round runs, with one
    // queued, gives Idle with none queued.
    #[test]
    fn no_event_makes_a_forbidden_move_of_the_schedule() {
        let states = [
            State::Idle,
            due(1200),
            due(5000),
            running(900, false),
            running(900, true),
        ];
        let events = [
            Event::Asked,
            Event::NoPlace,
            Event::IntervalChanged(5),
            Event::IntervalChanged(120),
            Event::Poll,
            Event::Ended(Outcome::Success),
            failure(None),
            failure(Some(60)),
            Event::ForecastEnded(Outcome::Success),
            Event::ForecastEnded(Outcome::Failure {
                wait_seconds: Some(60),
            }),
            Event::EndedAsForecast,
        ];
        let ends = |event| matches!(event, Event::Ended(_) | Event::EndedAsForecast);
        let forecast = |event| matches!(event, Event::ForecastEnded(_));
        for state in states {
            for event in events {
                let (next, count, wait, effect) = after(state, Some(1200), 1000, event);
                let context = format!("{state:?} {event:?}");
                if let State::Due(at) = next {
                    assert!(wait.is_none_or(|w| at >= secs(w)), "{context}");
                    if !ends(event) {
                        assert!(at >= secs(1200), "{context}");
                    }
                }
                if matches!(state, State::Running { .. }) {
                    assert_ne!(effect, Some(Effect::Start), "{context}");
                    if ends(event) {
                        assert!(matches!(next, State::Due(_)), "{context}");
                    }
                    // A forecast that ends with a wait starts it at once,
                    // and the round runs on until its alert request ends.
                    if forecast(event) {
                        assert!(matches!(next, State::Running { .. }), "{context}");
                        let failed = event
                            == Event::ForecastEnded(Outcome::Failure {
                                wait_seconds: Some(60),
                            });
                        let expected = if failed { 1060 } else { 1200 };
                        assert_eq!(wait, Some(expected), "{context}");
                    }
                }
                if matches!(state, State::Idle | State::Due(_)) && (ends(event) || forecast(event))
                {
                    assert_eq!((next, count, wait), (state, 2, Some(1200)), "{context}");
                }
                if let Event::IntervalChanged(_) = event {
                    assert_eq!((next, wait), (state, Some(1200)), "{context}");
                }
                if event == Event::NoPlace {
                    assert_eq!(next, State::Idle, "{context}");
                }
            }
            // A resume during the wait.
            let (next, _, _) = tick_after(state, Some(1200), 30);
            if let State::Due(at) = next {
                assert!(at >= secs(1200), "{state:?} resumed");
            }
        }
        let (resumed, _, _) = tick_after(State::Idle, None, 30);
        assert_eq!(resumed, State::Idle);
    }

    /// A schedule of 15 minutes whose wait of an error ends at `wait`
    /// seconds, with its round due then; none with no wait.
    fn waiting(wait: Option<u64>) -> Schedule {
        schedule_in(wait.map_or(State::Idle, due), 1, wait)
    }

    fn facts(from_another_provider: bool, cache_held: bool, alert_wait_runs: bool) -> PauseEvent {
        PauseEvent::Poll(PollFacts {
            from_another_provider,
            cache_held,
            alert_wait_runs,
            round_runs: false,
        })
    }

    /// The same poll while a round of the schedule runs.
    fn in_round(poll: PauseEvent) -> PauseEvent {
        let PauseEvent::Poll(facts) = poll else {
            unreachable!()
        };
        PauseEvent::Poll(PollFacts {
            round_runs: true,
            ..facts
        })
    }

    /// What one event at `now` seconds does to the pause, with the
    /// forecast's wait ending at `wait` seconds.
    fn pause_after(
        pause: Pause,
        wait: Option<u64>,
        now: u64,
        event: PauseEvent,
    ) -> (Pause, Option<PauseEffect>) {
        pause.step(&waiting(wait), secs(now), event)
    }

    fn paused(at: u64) -> Pause {
        Pause::Paused(secs(at))
    }

    /// Every fact of a poll, both ways.
    fn all_facts() -> Vec<PauseEvent> {
        let mut all = Vec::new();
        for other in [false, true] {
            for held in [false, true] {
                for alert_wait in [false, true] {
                    all.push(facts(other, held, alert_wait));
                    all.push(in_round(facts(other, held, alert_wait)));
                }
            }
        }
        all
    }

    // Each transition of the rounds of the alerts alone, which run while
    // the forecast waits after an error, with an interval of 15 minutes
    // and the clocks at 1000 s: from each state, the end of a forecast
    // with and without a wait, a poll with each of its facts, the switch
    // that gives the place alerts with and without the forecast's wait,
    // another change of the alert provider and a change of place each give
    // the next state, effect and due time that the assertions below spell
    // out for that state and event.
    #[test]
    fn each_event_of_the_pause_gives_the_state_of_its_row() {
        let no = Pause::NoPause;
        let ended = |with_wait| PauseEvent::ForecastEnded {
            started: secs(500),
            with_wait,
        };
        for pause in [no, paused(700)] {
            assert_eq!(
                pause_after(pause, Some(1300), 1000, ended(true)),
                (paused(1400), None)
            );
            assert_eq!(pause_after(pause, None, 1000, ended(false)), (no, None));
        }

        // The forecast's wait is over and no round of the schedule runs:
        // the round that comes due asks the alerts, and the pause ends
        // whatever the other facts.
        for poll in all_facts() {
            let PauseEvent::Poll(fact) = poll else {
                unreachable!()
            };
            assert_eq!(pause_after(no, Some(2000), 1000, poll), (no, None));
            if fact.round_runs {
                continue;
            }
            assert_eq!(pause_after(paused(900), None, 1000, poll), (no, None));
            assert_eq!(pause_after(paused(900), Some(1000), 1000, poll), (no, None));
        }
        // A round of the schedule runs and has no wait yet, as while the
        // alert request of a round whose forecast ended with a wait still
        // runs: the pause stays as it was, also with its time passed, and
        // gives no due time.
        let round = schedule_in(running(800, false), 1, None);
        for poll in all_facts()
            .into_iter()
            .filter(|poll| *poll == in_round(*poll))
        {
            for at in [900, 1000, 1100] {
                let (next, effect) = paused(at).step(&round, secs(1000), poll);
                assert_eq!((next, effect), (paused(at), None), "{at} {poll:?}");
                assert_eq!(next.due(&round, secs(1000), true), None);
            }
        }
        // The wait runs and the round is not yet due.
        for poll in all_facts() {
            assert_eq!(
                pause_after(paused(1100), Some(2000), 1000, poll),
                (paused(1100), None)
            );
        }
        let start = Some(PauseEffect::StartAlertsAlone);
        assert_eq!(
            pause_after(paused(1000), Some(2000), 1000, facts(true, false, false)),
            (paused(1900), start)
        );
        for held in [false, true] {
            assert_eq!(
                pause_after(paused(1000), Some(2000), 1000, facts(true, held, true)),
                (paused(1900), None)
            );
        }
        for held in [false, true] {
            for alert_wait in [false, true] {
                let poll = facts(false, held, alert_wait);
                assert_eq!(
                    pause_after(paused(1000), Some(2000), 1000, poll),
                    (paused(1000), None)
                );
            }
        }
        assert_eq!(
            pause_after(paused(1000), Some(2000), 1000, facts(true, true, false)),
            (paused(1000), None)
        );

        for pause in [no, paused(5000)] {
            let given = PauseEvent::AlertsGiven;
            assert_eq!(
                pause_after(pause, Some(2000), 1000, given),
                (paused(1000), None)
            );
            assert_eq!(pause_after(pause, None, 1000, given), (no, None));
            assert_eq!(pause_after(pause, Some(1000), 1000, given), (no, None));
            for event in [PauseEvent::AlertProviderChanged, PauseEvent::PlaceChanged] {
                assert_eq!(pause_after(pause, Some(2000), 1000, event), (no, None));
            }
        }

        // The due time for the wake-up: only while the wait runs and the
        // alerts come from another provider.
        let schedule = waiting(Some(2000));
        assert_eq!(
            paused(1500).due(&schedule, secs(1000), true),
            Some(secs(1500))
        );
        assert_eq!(paused(1500).due(&schedule, secs(1000), false), None);
        assert_eq!(paused(1500).due(&schedule, secs(2000), true), None);
        assert_eq!(no.due(&schedule, secs(1000), true), None);
    }

    // Each forbidden move of the pause. After a poll in which the
    // forecast's wait is over, or in which the wait of an alert error runs,
    // also with a job that holds the cache, no due time is left at or
    // before now; while a round of the schedule runs with no wait yet,
    // the pause stays with its time passed but gives no due time, and the
    // same poll with no round running ends it. Only the end of a forecast
    // with a wait and the switch
    // during the wait leave NoPause. The end of the wait is read from the
    // schedule alone: a round that the schedule ends with no wait ends the
    // pause at the next poll. With the alerts from the forecast's own
    // provider, no round of the alerts alone starts.
    #[test]
    fn no_event_makes_a_forbidden_move_of_the_pause() {
        for wait in [None, Some(900), Some(1000), Some(2000)] {
            let schedule = waiting(wait);
            for poll in all_facts() {
                let PauseEvent::Poll(fact) = poll else {
                    unreachable!()
                };
                for at in [500, 1000] {
                    let (next, effect) = paused(at).step(&schedule, secs(1000), poll);
                    let due = next.due(&schedule, secs(1000), fact.from_another_provider);
                    let context = format!("{wait:?} {at} {fact:?}");
                    if !schedule.waits(secs(1000)) || fact.alert_wait_runs {
                        assert!(due.is_none_or(|due| due > secs(1000)), "{context}");
                    }
                    if !fact.from_another_provider {
                        assert_eq!(effect, None, "{context}");
                    }
                }
            }
        }
        let round = schedule_in(running(800, false), 1, None);
        let idle = waiting(None);
        for at in [500, 1000] {
            let poll = facts(true, true, false);
            let (next, _) = paused(at).step(&round, secs(1000), in_round(poll));
            assert_eq!(next, paused(at));
            assert_eq!(next.due(&round, secs(1000), true), None);
            let (next, _) = paused(at).step(&idle, secs(1000), poll);
            assert_eq!(next, Pause::NoPause);
        }

        let mut events = all_facts();
        events.extend([
            PauseEvent::ForecastEnded {
                started: secs(500),
                with_wait: false,
            },
            PauseEvent::AlertsGiven,
            PauseEvent::AlertProviderChanged,
            PauseEvent::PlaceChanged,
        ]);
        for event in events {
            for wait in [None, Some(2000)] {
                let (next, effect) = pause_after(Pause::NoPause, wait, 1000, event);
                let allowed = event == PauseEvent::AlertsGiven && wait.is_some();
                if !allowed {
                    assert_eq!((next, effect), (Pause::NoPause, None), "{event:?} {wait:?}");
                }
            }
        }

        // The forecast of a round fails with a wait, and the schedule then
        // ends that round with no wait, as it does for a lost job: the
        // pause ends at the next poll with the schedule's wait, though an
        // interval has not passed.
        let mut schedule = schedule_in(running(1000, false), 0, None);
        let ended = PauseEvent::ForecastEnded {
            started: secs(1000),
            with_wait: true,
        };
        let (pause, _) = Pause::NoPause.step(&schedule, secs(1001), ended);
        assert_eq!(pause, paused(1900));
        let lost = failure(None);
        schedule.step(at(1002), lost);
        assert!(!schedule.waits(secs(1003)));
        let poll = facts(true, false, false);
        assert_eq!(
            pause.step(&schedule, secs(1003), poll),
            (Pause::NoPause, None)
        );
        assert_eq!(pause.due(&schedule, secs(1003), true), None);
    }
}
