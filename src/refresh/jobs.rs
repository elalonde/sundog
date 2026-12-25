//! The two state machines that decide which background work runs.
//!
//! The refresh runs at most one job at a time on a thread of its own: the
//! read of the cache files at start, the requests of a round, or an alert
//! request. That job holds the memory cache while it runs and gives it
//! back at its end. `Slot` is the state of that job and of the cache.
//!
//! While no job runs, the area of each other saved place whose area is
//! not known yet is asked, one place at a time, with a request of its own
//! that holds none of the refresh's memory cache. `Checks` is the state of
//! those area checks, with the only copy of the hold that a pause of the
//! area's service puts on them.
//!
//! Each machine is one state type and one transition function, so that
//! the end of a job, its loss and a change of place are read in one place
//! by the job's number and kind, and never guessed from other fields.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::cache::MemoryCache;
use crate::schedule::{Event, Outcome, error_wait};

/// The flag that tells a job or a check that its result no longer counts.
/// The job reads it under the lock of the disk cache before it writes,
/// so a job abandoned while it ran writes none of its answers; its
/// requests are left to end, since waiting for them would hold the new
/// place back.
#[derive(Clone, Debug, Default)]
pub struct Abandon(Arc<AtomicBool>);

impl Abandon {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the job was abandoned. The refresh tells an answer of an
    /// earlier alert provider by its number instead, so only the tests
    /// read the flag.
    #[cfg(test)]
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// The shared flag itself, for the writes of the job's thread.
    pub fn flag(&self) -> &AtomicBool {
        &self.0
    }
}

/// What a job in the slot does, which says how its end and its loss are
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The read of the usable cache files at start.
    Load,
    /// The requests of a round of the schedule: the area of the current
    /// place when the round asks it, then the forecast.
    Forecast,
    /// The alert request that ends a round, after the round's forecast was
    /// applied. The outcome is how that forecast ended, which the schedule
    /// hears only when this request ends too.
    Alerts(Outcome),
    /// The alert request of a round that asks the alerts alone while the
    /// forecast's service asked for a pause. It is no round for the
    /// schedule, which hears nothing of its end.
    AlertsAlone,
}

/// The job in the slot: its number, which its end or its loss carries
/// back, and its abandon flag.
#[derive(Clone, Debug)]
pub struct Running {
    pub number: u64,
    pub abandon: Abandon,
}

/// The slot of the job in flight. Exactly one of the slot and a running
/// job holds the memory cache: `Idle` holds it, and every other state
/// lent it to its job.
#[derive(Debug)]
pub enum Slot {
    Idle(MemoryCache),
    Loading(Running),
    Forecast(Running),
    Alerts(Running, Outcome),
    AlertsAlone(Running),
}

impl Default for Slot {
    fn default() -> Slot {
        Slot::Idle(MemoryCache::new())
    }
}

/// What a poll found due while the slot is idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// The schedule started a round that can ask something.
    Round,
    /// The schedule started a round, but the current place has no provider
    /// and its area may not be asked while the hold of the area checks
    /// runs; `wait_seconds` is what is left of that hold.
    RoundAsksNothing { wait_seconds: i64 },
    /// The schedule started no round, and a round of the alerts alone is
    /// due.
    AlertsAlone,
    /// Nothing is due.
    Nothing,
}

/// How a round's forecast job ended, as the refresh found it after it
/// applied the answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundEnd {
    /// An answer of the area gave the current place another provider: the
    /// refresh starts over as for a change of place.
    NewProvider,
    /// The forecast ended with this outcome and the alerts are asked next.
    AlertsAsked(Outcome),
    /// The forecast ended with this outcome and no alert request follows.
    Ended(Outcome),
}

/// What the slot hears.
#[derive(Debug)]
pub enum SlotEvent {
    /// The first settings read give a usable place.
    FirstSettings,
    /// A message tries to start what is due; the refresh asks the schedule
    /// only while the slot is idle.
    Poll(Due),
    /// Job `number` ended and gave the cache back; `round` says how a
    /// forecast job ended, and is none for the other kinds.
    Done {
        number: u64,
        cache: MemoryCache,
        round: Option<RoundEnd>,
    },
    /// Job `number` ended with no result and no cache.
    Lost(u64),
    /// The current place or its provider changed; `place` is false when
    /// there is no place now.
    PlaceChanged { place: bool },
    /// The alert provider of the current place changed while the place and
    /// its forecast provider stayed: by the switch for the alerts of other
    /// providers, or by an answer of the place's area.
    AlertProviderChanged,
    /// Restore Defaults, after its change of the settings.
    Restore,
}

/// A job that the slot starts, with the cache it lends to it.
#[derive(Debug)]
pub struct Start {
    pub kind: Kind,
    pub number: u64,
    pub cache: MemoryCache,
    pub abandon: Abandon,
}

/// What the refresh does for a step of the slot.
#[derive(Debug)]
pub enum SlotEffect {
    /// Start this job.
    Start(Start),
    /// The schedule of the rounds hears this event.
    Schedule(Event),
    /// A round started: the area checks of the other places are abandoned.
    AbandonChecks,
    /// The place or its provider changed: the area checks are abandoned and
    /// their hold ends. The alert list and the alert error of the old place
    /// were already dropped, before this step, with the reset of the alerts.
    StartOver,
}

impl Slot {
    /// Whether no job runs, so that the refresh holds the memory cache.
    pub fn is_idle(&self) -> bool {
        matches!(self, Slot::Idle(_))
    }

    /// The memory cache, while no job holds it.
    #[cfg(test)]
    pub fn cache(&self) -> Option<&MemoryCache> {
        match self {
            Slot::Idle(cache) => Some(cache),
            _ => None,
        }
    }

    fn running(&self) -> Option<&Running> {
        match self {
            Slot::Idle(_) => None,
            Slot::Loading(job) | Slot::Forecast(job) | Slot::AlertsAlone(job) => Some(job),
            Slot::Alerts(job, _) => Some(job),
        }
    }

    /// The number of the job in the slot, while one runs.
    pub fn number(&self) -> Option<u64> {
        self.running().map(|job| job.number)
    }

    /// The abandon flag of the job in the slot, while one runs.
    pub fn abandon(&self) -> Option<&Abandon> {
        self.running().map(|job| &job.abandon)
    }

    /// Flags the job in the slot, if one runs, as abandoned, so that its
    /// requests stop and its answers are written nowhere.
    fn abandon_running(&self) {
        if let Some(abandon) = self.abandon() {
            abandon.set();
        }
    }

    /// The kind of job `number` when it is the job in the slot, and none
    /// for any other number: only the number decides whether an end
    /// counts.
    pub fn kind_of(&self, number: u64) -> Option<Kind> {
        let kind = match self {
            Slot::Idle(_) => return None,
            Slot::Loading(_) => Kind::Load,
            Slot::Forecast(_) => Kind::Forecast,
            Slot::Alerts(_, outcome) => Kind::Alerts(*outcome),
            Slot::AlertsAlone(_) => Kind::AlertsAlone,
        };
        (self.number() == Some(number)).then_some(kind)
    }

    /// Hands one event to the slot. `numbers` is the number of the last
    /// job or check started, which a new job takes the next of.
    pub fn step(&mut self, event: SlotEvent, numbers: &mut u64) -> Vec<SlotEffect> {
        let (next, effects) = transition(std::mem::take(self), event, numbers);
        *self = next;
        effects
    }
}

/// The transition function of the slot: the next state and its effects.
pub fn transition(state: Slot, event: SlotEvent, numbers: &mut u64) -> (Slot, Vec<SlotEffect>) {
    use SlotEffect::{AbandonChecks, Schedule};
    match (state, event) {
        (Slot::Idle(cache), SlotEvent::FirstSettings) => start(Kind::Load, cache, numbers, None),
        (Slot::Idle(cache), SlotEvent::Poll(due)) => match due {
            Due::Round => start(Kind::Forecast, cache, numbers, Some(AbandonChecks)),
            // No request is made, so the round fails at once and waits as
            // long as the checks do.
            Due::RoundAsksNothing { wait_seconds } => (
                Slot::Idle(cache),
                vec![
                    Schedule(Event::Ended(Outcome::Failure {
                        wait_seconds: Some(wait_seconds),
                    })),
                    AbandonChecks,
                ],
            ),
            Due::AlertsAlone => start(Kind::AlertsAlone, cache, numbers, Some(AbandonChecks)),
            Due::Nothing => (Slot::Idle(cache), Vec::new()),
        },
        // While a job runs nothing else starts; its end or its loss polls
        // again. The first settings come once, before any job.
        (state, SlotEvent::Poll(_) | SlotEvent::FirstSettings) => (state, Vec::new()),
        (
            state,
            SlotEvent::Done {
                number,
                cache,
                round,
            },
        ) if state.number() == Some(number) => ended(state, cache, round, numbers),
        (state, SlotEvent::Lost(number)) if state.number() == Some(number) => lost(state),
        // The end or the loss of a job that is no longer in the slot: an
        // abandoned job, whose answers count for nothing.
        (state, SlotEvent::Done { .. } | SlotEvent::Lost(_)) => (state, Vec::new()),
        // The job of the old place is abandoned rather than waited for:
        // its requests may hang up to the timeouts of the client.
        (state, SlotEvent::PlaceChanged { place }) => {
            state.abandon_running();
            let heard = if place {
                Event::PlaceChanged
            } else {
                Event::NoPlace
            };
            (
                Slot::default(),
                vec![Schedule(heard), SlotEffect::StartOver],
            )
        }
        // An alert answer of a provider that the place no longer has says
        // nothing of the alerts it has now; other jobs ask the new one.
        (state @ (Slot::Alerts(..) | Slot::AlertsAlone(_)), SlotEvent::AlertProviderChanged) => {
            state.abandon_running();
            (state, Vec::new())
        }
        (state, SlotEvent::AlertProviderChanged) => (state, Vec::new()),
        (state, SlotEvent::Restore) => {
            state.abandon_running();
            (Slot::default(), Vec::new())
        }
    }
}

/// A new job of `kind` takes the next number and the cache.
fn start(
    kind: Kind,
    cache: MemoryCache,
    numbers: &mut u64,
    also: Option<SlotEffect>,
) -> (Slot, Vec<SlotEffect>) {
    *numbers += 1;
    let job = Running {
        number: *numbers,
        abandon: Abandon::default(),
    };
    let start = SlotEffect::Start(Start {
        kind,
        number: job.number,
        cache,
        abandon: job.abandon.clone(),
    });
    let state = match kind {
        Kind::Load => Slot::Loading(job),
        Kind::Forecast => Slot::Forecast(job),
        Kind::Alerts(outcome) => Slot::Alerts(job, outcome),
        Kind::AlertsAlone => Slot::AlertsAlone(job),
    };
    (state, [start].into_iter().chain(also).collect())
}

/// The end of the job in the slot, which gave the cache back.
fn ended(
    state: Slot,
    cache: MemoryCache,
    round: Option<RoundEnd>,
    numbers: &mut u64,
) -> (Slot, Vec<SlotEffect>) {
    use SlotEffect::Schedule;
    match state {
        Slot::Loading(_) => (Slot::Idle(cache), vec![Schedule(Event::Asked)]),
        Slot::Forecast(_) => match round {
            // The cache holds answers of the old provider, which may not
            // make the model of the new one.
            Some(RoundEnd::NewProvider) => (
                Slot::default(),
                vec![Schedule(Event::PlaceChanged), SlotEffect::StartOver],
            ),
            Some(RoundEnd::AlertsAsked(outcome)) => {
                start(Kind::Alerts(outcome), cache, numbers, None)
            }
            Some(RoundEnd::Ended(outcome)) => {
                (Slot::Idle(cache), vec![Schedule(Event::Ended(outcome))])
            }
            // A forecast job always says how its round ended; with nothing
            // said, the round counts as failed, so that the schedule never
            // waits for an end that will not come.
            None => (
                Slot::Idle(cache),
                vec![Schedule(Event::Ended(Outcome::Failure {
                    wait_seconds: None,
                }))],
            ),
        },
        Slot::Alerts(_, outcome) => (Slot::Idle(cache), vec![Schedule(Event::Ended(outcome))]),
        Slot::AlertsAlone(_) | Slot::Idle(_) => (Slot::Idle(cache), Vec::new()),
    }
}

/// The loss of the job in the slot: its thread ended with no result and no
/// cache. The refresh goes on with an empty cache, and the schedule hears
/// what keeps the rounds going.
fn lost(state: Slot) -> (Slot, Vec<SlotEffect>) {
    let heard = match state {
        // Neither is a round of the schedule; a round is asked so that the
        // refresh never stops for good.
        Slot::Loading(_) | Slot::AlertsAlone(_) => Event::Asked,
        Slot::Forecast(_) => Event::Ended(Outcome::Failure { wait_seconds: None }),
        // The round ends as its forecast did.
        Slot::Alerts(_, outcome) => Event::Ended(outcome),
        Slot::Idle(cache) => return (Slot::Idle(cache), Vec::new()),
    };
    (Slot::default(), vec![SlotEffect::Schedule(heard)])
}

/// The check of the area of one other place: its number, which its end or
/// its loss carries back, its abandon flag, and the place text it asks.
#[derive(Clone, Debug)]
pub struct Check {
    pub number: u64,
    pub abandon: Abandon,
    pub place: String,
}

/// The state of the area checks. `left` holds the place texts still to
/// ask, in order, after the check that runs or after one that just ended.
#[derive(Clone, Debug)]
pub enum CheckState {
    Idle(Vec<String>),
    Checking(Check, Vec<String>),
}

/// What the area checks hear. `asks` is, in order, the place texts of the
/// other saved places whose area is not known and may be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckEvent {
    /// The job in the slot ended or was lost, and no job runs after it.
    FreedAfterJob { asks: Vec<String> },
    /// A check ended or was lost, and no job runs after it.
    FreedAfterCheck { asks: Vec<String> },
    /// Check `number` answered the area.
    Answered(u64),
    /// Check `number` failed; `wait_seconds` is the wait of a service
    /// error with `Retry-After`.
    Failed {
        number: u64,
        wait_seconds: Option<i64>,
    },
    /// Check `number` ended with no result.
    Lost(u64),
    /// A round of any kind started.
    RoundStarted,
    /// A request of a round of the current place to the area's service
    /// failed with a service error that asked for this wait.
    AreaServiceWait(i64),
    /// The current place or its provider changed, there is no place, or
    /// the defaults were restored.
    PlaceChanged,
}

/// What the refresh does for a step of the area checks.
#[derive(Clone, Debug)]
pub enum CheckEffect {
    /// Start this check.
    Start(Check),
    /// The check answered: keep its area with the entry of this place.
    Keep(String),
}

/// The area checks and their hold: the boot time until which no area of
/// any place is asked, because the area's service asked for that pause.
#[derive(Clone, Debug)]
pub struct Checks {
    state: CheckState,
    hold: Option<Duration>,
}

impl Default for Checks {
    fn default() -> Checks {
        Checks {
            state: CheckState::Idle(Vec::new()),
            hold: None,
        }
    }
}

impl Checks {
    /// Whether the hold still runs at the boot time `now`.
    pub fn holds(&self, now: Duration) -> bool {
        hold_runs(self.hold, now)
    }

    /// What is left of the hold at `now`, zero when none runs.
    pub fn hold_left(&self, now: Duration) -> Duration {
        self.hold
            .map_or(Duration::ZERO, |until| until.saturating_sub(now))
    }

    /// The number of the check that runs, while one does.
    pub fn running(&self) -> Option<u64> {
        match &self.state {
            CheckState::Checking(check, _) => Some(check.number),
            CheckState::Idle(_) => None,
        }
    }

    /// Hands one event to the checks at the boot time `now`. `numbers` is
    /// the number of the last job or check started, which a new check takes
    /// the next of.
    pub fn step(
        &mut self,
        now: Duration,
        event: CheckEvent,
        numbers: &mut u64,
    ) -> Option<CheckEffect> {
        let state = std::mem::replace(&mut self.state, CheckState::Idle(Vec::new()));
        let (state, hold, effect) = check_transition(state, self.hold, now, event, numbers);
        self.state = state;
        self.hold = hold;
        effect
    }
}

/// Whether a hold of the area checks that ends at the boot time `hold`
/// still runs at `now`. A hold ends at its time, not after it.
fn hold_runs(hold: Option<Duration>, now: Duration) -> bool {
    hold.is_some_and(|until| now < until)
}

/// The transition function of the area checks: the next state, the next
/// hold and at most one effect.
pub fn check_transition(
    state: CheckState,
    hold: Option<Duration>,
    now: Duration,
    event: CheckEvent,
    numbers: &mut u64,
) -> (CheckState, Option<Duration>, Option<CheckEffect>) {
    use CheckState::{Checking, Idle};
    let holds = hold_runs(hold, now);
    let until = |seconds: i64| Some(now + error_wait(seconds));
    match (state, event) {
        // One check at a time.
        (
            state @ Checking(..),
            CheckEvent::FreedAfterJob { .. } | CheckEvent::FreedAfterCheck { .. },
        ) => (state, hold, None),
        (Idle(_), CheckEvent::FreedAfterJob { asks }) if !holds => next_check(asks, hold, numbers),
        // A place left from the last check is asked only while it still
        // asks; one whose area became known, or that left the list, is
        // passed over.
        (Idle(left), CheckEvent::FreedAfterCheck { asks }) if !holds => {
            let left = left
                .into_iter()
                .filter(|text| asks.contains(text))
                .collect();
            next_check(left, hold, numbers)
        }
        // The hold runs: no check goes out, and the first round after its
        // end asks the places again at its own end.
        (Idle(_), CheckEvent::FreedAfterJob { .. } | CheckEvent::FreedAfterCheck { .. }) => {
            (Idle(Vec::new()), hold, None)
        }
        (Checking(check, left), CheckEvent::Answered(number)) if check.number == number => {
            (Idle(left), hold, Some(CheckEffect::Keep(check.place)))
        }
        // A failed check is asked again after the next round; a wait that
        // the service asked for holds every check back.
        (
            Checking(check, left),
            CheckEvent::Failed {
                number,
                wait_seconds,
            },
        ) if check.number == number => {
            let hold = wait_seconds.map_or(hold, until);
            (Idle(left), hold, None)
        }
        // A lost check goes on to the places left, as a failed one does.
        (Checking(check, left), CheckEvent::Lost(number)) if check.number == number => {
            (Idle(left), hold, None)
        }
        // The answer of a check that no longer runs is dropped.
        (state, CheckEvent::Answered(_) | CheckEvent::Failed { .. } | CheckEvent::Lost(_)) => {
            (state, hold, None)
        }
        // A round of any kind abandons the check that runs; the round's
        // end asks the places again.
        (Checking(check, _), CheckEvent::RoundStarted) => {
            check.abandon.set();
            (Idle(Vec::new()), hold, None)
        }
        (Idle(_), CheckEvent::RoundStarted) => (Idle(Vec::new()), hold, None),
        (state, CheckEvent::AreaServiceWait(seconds)) => (state, until(seconds), None),
        // Only a change of place ends the hold: the new place's service
        // has not asked for any pause.
        (Checking(check, _), CheckEvent::PlaceChanged) => {
            check.abandon.set();
            (Idle(Vec::new()), None, None)
        }
        (Idle(_), CheckEvent::PlaceChanged) => (Idle(Vec::new()), None, None),
    }
}

/// The check of the first place of `asks`, with the rest left after it.
fn next_check(
    mut asks: Vec<String>,
    hold: Option<Duration>,
    numbers: &mut u64,
) -> (CheckState, Option<Duration>, Option<CheckEffect>) {
    if asks.is_empty() {
        return (CheckState::Idle(Vec::new()), hold, None);
    }
    let place = asks.remove(0);
    *numbers += 1;
    let check = Check {
        number: *numbers,
        abandon: Abandon::default(),
        place,
    };
    (
        CheckState::Checking(check.clone(), asks),
        hold,
        Some(CheckEffect::Start(check)),
    )
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
