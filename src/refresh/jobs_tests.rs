//! Tests of the two transition functions: the slot of the job in flight,
//! and the checks of the area of the other places. Each test drives one
//! function by hand, with no thread and no request, and reads the next
//! state and the effects it gives.

use super::*;

/// The outcome that an alert request holds for its round in these tests:
/// a failure with a wait, so that it is never mistaken for a default.
const HELD: Outcome = Outcome::Failure {
    wait_seconds: Some(60),
};

const JOB_KINDS: [Kind; 4] = [
    Kind::Load,
    Kind::Forecast,
    Kind::Alerts(HELD),
    Kind::AlertsAlone,
];

/// A memory cache marked with `tag`, so that a test can tell which cache
/// a state or a job holds: the tag is the place the cache is bound to.
fn marked(tag: &str) -> MemoryCache {
    let mut cache = MemoryCache::new();
    cache.set_place(tag);
    cache
}

/// The mark of a cache: `c` for the refresh's, `job` for the one a job
/// gave back, `empty` for a new one, which is bound to no place.
fn tag(cache: &MemoryCache) -> &'static str {
    match cache.place() {
        Some("c") => "c",
        Some("job") => "job",
        _ => "empty",
    }
}

fn idle() -> Slot {
    Slot::Idle(marked("c"))
}

/// The state of a slot that runs job 5 of `kind`.
fn with_job(kind: Kind) -> Slot {
    let job = Running {
        number: 5,
        abandon: Abandon::default(),
    };
    match kind {
        Kind::Load => Slot::Loading(job),
        Kind::Forecast => Slot::Forecast(job),
        Kind::Alerts(outcome) => Slot::Alerts(job, outcome),
        Kind::AlertsAlone => Slot::AlertsAlone(job),
    }
}

fn show(slot: &Slot) -> String {
    match slot {
        Slot::Idle(cache) => format!("Idle({})", tag(cache)),
        Slot::Loading(job) => format!("Loading({})", job.number),
        Slot::Forecast(job) => format!("Forecast({})", job.number),
        Slot::Alerts(job, outcome) => format!("Alerts({}, {outcome:?})", job.number),
        Slot::AlertsAlone(job) => format!("AlertsAlone({})", job.number),
    }
}

fn shown(effects: &[SlotEffect]) -> Vec<String> {
    effects
        .iter()
        .map(|effect| match effect {
            SlotEffect::Start(start) => {
                format!(
                    "start {:?} {} with {}",
                    start.kind,
                    start.number,
                    tag(&start.cache)
                )
            }
            SlotEffect::Schedule(event) => format!("schedule {event:?}"),
            SlotEffect::AbandonChecks => "abandon checks".to_owned(),
            SlotEffect::StartOver => "start over".to_owned(),
        })
        .collect()
}

/// One step from `state`, with job 5 as the last job started: the next
/// state, its effects, and whether the flag of the job that was in the
/// slot is set after it.
fn step(state: Slot, event: SlotEvent) -> (String, Vec<String>, bool) {
    let flag = state.abandon().cloned();
    let mut numbers = 5;
    let (next, effects) = transition(state, event, &mut numbers);
    let set = flag.is_some_and(|f| f.is_set());
    (show(&next), shown(&effects), set)
}

fn done(number: u64, round: Option<RoundEnd>) -> SlotEvent {
    SlotEvent::Done {
        number,
        cache: marked("job"),
        round,
    }
}

fn poll_events() -> Vec<SlotEvent> {
    vec![
        SlotEvent::Poll(Due::Round),
        SlotEvent::Poll(Due::RoundAsksNothing { wait_seconds: 120 }),
        SlotEvent::Poll(Due::AlertsAlone),
        SlotEvent::Poll(Due::Nothing),
        SlotEvent::FirstSettings,
    ]
}

// Each transition of the slot that holds the job in flight, one entry of
// `cases` for each state and event: the next state, with the kind and the
// number of its job, the outcome it holds and the mark of the cache that
// the slot holds, and the effects, the event that the schedule hears
// among them. A new job takes number 6. The transitions that hold for
// every state with a job are driven in each of them.
#[test]
fn each_row_of_the_job_in_flight_gives_its_state_and_effects() {
    let held = format!("{HELD:?}");
    let ended = |outcome: &str| format!("schedule Ended({outcome})");
    let cases: Vec<(&str, Slot, SlotEvent, String, Vec<String>)> = vec![
        (
            "first settings, idle",
            idle(),
            SlotEvent::FirstSettings,
            "Loading(6)".into(),
            vec!["start Load 6 with c".into()],
        ),
        (
            "round due, idle",
            idle(),
            SlotEvent::Poll(Due::Round),
            "Forecast(6)".into(),
            vec!["start Forecast 6 with c".into(), "abandon checks".into()],
        ),
        (
            "round that can ask nothing, idle",
            idle(),
            SlotEvent::Poll(Due::RoundAsksNothing { wait_seconds: 120 }),
            "Idle(c)".into(),
            vec![
                ended("Failure { wait_seconds: Some(120) }"),
                "abandon checks".into(),
            ],
        ),
        (
            "alerts alone due, idle",
            idle(),
            SlotEvent::Poll(Due::AlertsAlone),
            "AlertsAlone(6)".into(),
            vec!["start AlertsAlone 6 with c".into(), "abandon checks".into()],
        ),
        (
            "nothing due, idle",
            idle(),
            SlotEvent::Poll(Due::Nothing),
            "Idle(c)".into(),
            vec![],
        ),
        (
            "load ends",
            with_job(Kind::Load),
            done(5, None),
            "Idle(job)".into(),
            vec!["schedule Asked".into()],
        ),
        (
            "round ends with a new provider",
            with_job(Kind::Forecast),
            done(5, Some(RoundEnd::NewProvider)),
            "Idle(empty)".into(),
            vec!["schedule PlaceChanged".into(), "start over".into()],
        ),
        (
            "round ends, its alerts asked",
            with_job(Kind::Forecast),
            done(5, Some(RoundEnd::AlertsAsked(HELD))),
            format!("Alerts(6, {held})"),
            vec![format!("start Alerts({held}) 6 with job")],
        ),
        (
            "round ends, no alerts asked",
            with_job(Kind::Forecast),
            done(5, Some(RoundEnd::Ended(Outcome::Success))),
            "Idle(job)".into(),
            vec![ended("Success")],
        ),
        (
            "alert request of a round ends",
            with_job(Kind::Alerts(HELD)),
            done(5, None),
            "Idle(job)".into(),
            vec![ended(&held)],
        ),
        (
            "alerts alone end",
            with_job(Kind::AlertsAlone),
            done(5, None),
            "Idle(job)".into(),
            vec![],
        ),
        (
            "load lost",
            with_job(Kind::Load),
            SlotEvent::Lost(5),
            "Idle(empty)".into(),
            vec!["schedule Asked".into()],
        ),
        (
            "alerts alone lost",
            with_job(Kind::AlertsAlone),
            SlotEvent::Lost(5),
            "Idle(empty)".into(),
            vec!["schedule Asked".into()],
        ),
        (
            "round lost",
            with_job(Kind::Forecast),
            SlotEvent::Lost(5),
            "Idle(empty)".into(),
            vec![ended("Failure { wait_seconds: None }")],
        ),
        (
            "alert request of a round lost",
            with_job(Kind::Alerts(HELD)),
            SlotEvent::Lost(5),
            "Idle(empty)".into(),
            vec![ended(&held)],
        ),
        (
            "change of place, idle",
            idle(),
            SlotEvent::PlaceChanged { place: true },
            "Idle(empty)".into(),
            vec!["schedule PlaceChanged".into(), "start over".into()],
        ),
        (
            "no place, idle",
            idle(),
            SlotEvent::PlaceChanged { place: false },
            "Idle(empty)".into(),
            vec!["schedule NoPlace".into(), "start over".into()],
        ),
        (
            "alert provider changed during the alert request of a round",
            with_job(Kind::Alerts(HELD)),
            SlotEvent::AlertProviderChanged,
            format!("Alerts(5, {held})"),
            vec![],
        ),
        (
            "alert provider changed during alerts alone",
            with_job(Kind::AlertsAlone),
            SlotEvent::AlertProviderChanged,
            "AlertsAlone(5)".into(),
            vec![],
        ),
        (
            "alert provider changed, idle",
            idle(),
            SlotEvent::AlertProviderChanged,
            "Idle(c)".into(),
            vec![],
        ),
        (
            "alert provider changed during a load",
            with_job(Kind::Load),
            SlotEvent::AlertProviderChanged,
            "Loading(5)".into(),
            vec![],
        ),
        (
            "alert provider changed during a round",
            with_job(Kind::Forecast),
            SlotEvent::AlertProviderChanged,
            "Forecast(5)".into(),
            vec![],
        ),
        (
            "restore, idle",
            idle(),
            SlotEvent::Restore,
            "Idle(empty)".into(),
            vec![],
        ),
        (
            "end of an earlier job, idle",
            idle(),
            done(4, None),
            "Idle(c)".into(),
            vec![],
        ),
        (
            "loss of an earlier job, idle",
            idle(),
            SlotEvent::Lost(4),
            "Idle(c)".into(),
            vec![],
        ),
    ];
    for (label, state, event, next, effects) in cases {
        let (state, effects_given, _) = step(state, event);
        assert_eq!(state, next, "{label}");
        assert_eq!(effects_given, effects, "{label}");
    }
    for kind in JOB_KINDS {
        let same = show(&with_job(kind));
        for event in [
            SlotEvent::Poll(Due::Round),
            done(4, None),
            SlotEvent::Lost(6),
        ] {
            let label = format!("{kind:?} {event:?}");
            assert_eq!(
                step(with_job(kind), event),
                (same.clone(), vec![], false),
                "{label}"
            );
        }
        let place = step(with_job(kind), SlotEvent::PlaceChanged { place: true });
        let start_over = vec!["schedule PlaceChanged".to_owned(), "start over".to_owned()];
        assert_eq!(
            place,
            ("Idle(empty)".into(), start_over, true),
            "change of place during {kind:?}"
        );
        let restore = step(with_job(kind), SlotEvent::Restore);
        assert_eq!(
            restore,
            ("Idle(empty)".into(), vec![], true),
            "restore during {kind:?}"
        );
        let alerts = matches!(kind, Kind::Alerts(_) | Kind::AlertsAlone);
        let switch = step(with_job(kind), SlotEvent::AlertProviderChanged);
        assert_eq!(switch.2, alerts, "alert provider changed during {kind:?}");
    }
}

// No job starts beside another: a poll that finds any round due, and the
// first settings, leave each state with a job as it was and start nothing.
#[test]
fn a_state_with_a_job_starts_no_second_job() {
    for kind in JOB_KINDS {
        for event in poll_events() {
            let label = format!("{kind:?} {event:?}");
            let (state, effects, set) = step(with_job(kind), event);
            assert_eq!(state, show(&with_job(kind)), "{label}");
            assert!(effects.is_empty(), "{label}");
            assert!(!set, "{label}");
        }
    }
}

// The end and the loss of a job that is not the one in the slot change
// nothing, in every state: the job in the slot, the cache the slot holds,
// and no word to the schedule. Only the number of the job decides: a
// number one below and one above the slot's are both dropped, and the
// slot names the kind of its own number alone.
#[test]
fn the_end_of_another_job_changes_nothing() {
    let states = || {
        std::iter::once(idle())
            .chain(JOB_KINDS.map(with_job))
            .collect::<Vec<_>>()
    };
    for state in states() {
        let before = show(&state);
        assert_eq!(state.kind_of(4), None, "{before}");
        assert_eq!(state.kind_of(6), None, "{before}");
        for number in [4, 6] {
            let rounds = [
                None,
                Some(RoundEnd::NewProvider),
                Some(RoundEnd::AlertsAsked(HELD)),
                Some(RoundEnd::Ended(Outcome::Success)),
            ];
            for round in rounds {
                let label = format!("{before} done {number} {round:?}");
                let copy = states().into_iter().find(|s| show(s) == before).unwrap();
                assert_eq!(
                    step(copy, done(number, round)),
                    (before.clone(), vec![], false),
                    "{label}"
                );
            }
            let copy = states().into_iter().find(|s| show(s) == before).unwrap();
            assert_eq!(
                step(copy, SlotEvent::Lost(number)),
                (before.clone(), vec![], false)
            );
        }
    }
    for kind in JOB_KINDS {
        assert_eq!(with_job(kind).kind_of(5), Some(kind));
    }
}

// A change of place and Restore Defaults never wait for the job that runs:
// from each state with a job they give Idle at once, with a new empty
// cache, and set that job's flag, so that it writes nothing. When the
// abandoned job then ends and gives its cache back, the slot keeps its
// empty cache: only one cache is held, and it is not the old place's.
#[test]
fn a_change_of_place_and_a_restore_abandon_the_job_at_once() {
    for kind in JOB_KINDS {
        for event in [SlotEvent::PlaceChanged { place: true }, SlotEvent::Restore] {
            let label = format!("{kind:?} {event:?}");
            let state = with_job(kind);
            let flag = state.abandon().cloned().unwrap();
            let mut numbers = 5;
            let (next, _) = transition(state, event, &mut numbers);
            assert_eq!(show(&next), "Idle(empty)", "{label}");
            assert!(flag.is_set(), "{label}");
            let (late, effects) = transition(next, done(5, None), &mut numbers);
            assert_eq!(show(&late), "Idle(empty)", "{label}");
            assert!(effects.is_empty(), "{label}");
        }
    }
}

// Only the end of a Forecast job starts the alert request of a round: the
// end of any other kind that says the alerts are asked gives Idle with the
// job's cache and starts nothing.
#[test]
fn only_the_end_of_a_forecast_job_starts_the_alert_request() {
    for kind in JOB_KINDS {
        let (state, effects, _) = step(with_job(kind), done(5, Some(RoundEnd::AlertsAsked(HELD))));
        let alerts = state.starts_with("Alerts(");
        assert_eq!(alerts, kind == Kind::Forecast, "{kind:?}");
        let starts = effects.iter().any(|e| e.starts_with("start"));
        assert_eq!(starts, kind == Kind::Forecast, "{kind:?}");
    }
}

// The end and the loss of a round of the alerts alone give the schedule no
// outcome; the loss of a Forecast job gives it a failure with no wait, and
// the loss of an alert request the outcome its round's forecast had, so
// that the schedule never waits for an end that does not come.
#[test]
fn the_loss_of_each_kind_tells_the_schedule_what_its_kind_says() {
    for event in [done(5, None), SlotEvent::Lost(5)] {
        let (_, effects, _) = step(with_job(Kind::AlertsAlone), event);
        assert!(!effects.iter().any(|e| e.contains("Ended")), "{effects:?}");
    }
    let (_, forecast, _) = step(with_job(Kind::Forecast), SlotEvent::Lost(5));
    assert_eq!(forecast, ["schedule Ended(Failure { wait_seconds: None })"]);
    let (_, alerts, _) = step(with_job(Kind::Alerts(HELD)), SlotEvent::Lost(5));
    assert_eq!(alerts, [format!("schedule Ended({HELD:?})")]);
}

// The loss of a round of the alerts alone, with what the slot tells the
// schedule handed to the schedule. Five rounds failed in a row, the last
// with a wait of 60 s, so the next round is due at the end of the backoff
// of 160 s, and the wait ends before it. The loss comes after the end of
// the last round but before the end of its wait. It asks a round, which
// the schedule makes due at the end of the wait; it is no result of a
// round, so the count of failed rounds and the end of the wait stay.
#[test]
fn the_loss_of_a_round_of_the_alerts_alone_makes_the_round_due_at_the_wait() {
    use crate::refresh::tests::at;
    use crate::schedule::{Effect, Schedule, State};
    use std::time::Duration;

    let mut schedule = Schedule::new(5);
    schedule.step(at(0), Event::Asked);
    let mut ended = 0;
    for round in 1..=5 {
        assert_eq!(
            schedule.step(at(ended), Event::Poll),
            Some(Effect::Start),
            "round {round}"
        );
        let wait_seconds = (round == 5).then_some(60);
        schedule.step(at(ended), Event::Ended(Outcome::Failure { wait_seconds }));
        if round < 5 {
            ended = schedule.due().unwrap().as_secs();
        }
    }
    let wait_end = Duration::from_secs(ended + 60);
    assert_eq!(
        schedule.state(),
        State::Due(Duration::from_secs(ended + 160))
    );
    assert_eq!(schedule.wait_until(), Some(wait_end));

    let mut numbers = 5;
    let (slot, effects) = transition(
        with_job(Kind::AlertsAlone),
        SlotEvent::Lost(5),
        &mut numbers,
    );
    assert_eq!(show(&slot), "Idle(empty)");
    for effect in effects {
        if let SlotEffect::Schedule(event) = effect {
            schedule.step(at(ended + 30), event);
        }
    }
    assert_eq!(schedule.state(), State::Due(wait_end));
    assert_eq!(schedule.failures(), 5);
    assert_eq!(schedule.wait_until(), Some(wait_end));
}

/// The boot time of the steps of the checks, and the hold that runs at it
/// and the one that ended before it.
const NOW: Duration = Duration::from_secs(1000);
const RUNS: Option<Duration> = Some(Duration::from_secs(2000));
const ENDED: Option<Duration> = Some(Duration::from_secs(500));

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| (*t).to_owned()).collect()
}

/// The state Checking(check 5 of `place`, `left`), and the flag of the
/// check.
fn checking(place: &str, left: &[&str]) -> (CheckState, Abandon) {
    let check = Check {
        number: 5,
        abandon: Abandon::default(),
        place: place.to_owned(),
    };
    let flag = check.abandon.clone();
    (CheckState::Checking(check, texts(left)), flag)
}

fn waiting(left: &[&str]) -> CheckState {
    CheckState::Idle(texts(left))
}

fn show_checks(state: &CheckState, hold: Option<Duration>) -> String {
    let hold = hold.map_or("none".to_owned(), |h| h.as_secs().to_string());
    match state {
        CheckState::Idle(left) => format!("Idle{left:?} H {hold}"),
        CheckState::Checking(check, left) => {
            format!(
                "Checking({} {}){left:?} H {hold}",
                check.number, check.place
            )
        }
    }
}

fn shown_check(effect: Option<CheckEffect>) -> String {
    match effect {
        None => "none".to_owned(),
        Some(CheckEffect::Start(check)) => format!("start {} {}", check.number, check.place),
        Some(CheckEffect::Keep(place)) => format!("keep {place}"),
    }
}

/// One step of the checks at `NOW`, with 5 as the last number given.
fn check_step(state: CheckState, hold: Option<Duration>, event: CheckEvent) -> (String, String) {
    let mut numbers = 5;
    let (state, hold, effect) = check_transition(state, hold, NOW, event, &mut numbers);
    (show_checks(&state, hold), shown_check(effect))
}

fn after_job(asks: &[&str]) -> CheckEvent {
    CheckEvent::FreedAfterJob { asks: texts(asks) }
}

fn after_check(asks: &[&str]) -> CheckEvent {
    CheckEvent::FreedAfterCheck { asks: texts(asks) }
}

// Each transition of the area checks, one entry of `cases` for each state,
// hold and event, with test clocks at 1000 s of boot time: the next state
// with the check's number and place and the places left, the hold H, and
// the effect. A new check takes number 6; a hold that runs ends at 2000 s
// and one that ended at 500 s.
#[test]
fn each_row_of_the_area_checks_gives_its_state_hold_and_effect() {
    let fail_wait = |number| CheckEvent::Failed {
        number,
        wait_seconds: Some(300),
    };
    let cases = vec![
        (
            "slot freed after a job",
            waiting(&[]),
            None,
            after_job(&["A", "B"]),
            "Checking(6 A)[\"B\"] H none",
            "start 6 A",
        ),
        (
            "slot freed after a job, the hold ended",
            waiting(&[]),
            ENDED,
            after_job(&["A"]),
            "Checking(6 A)[] H 500",
            "start 6 A",
        ),
        (
            "slot freed after a job, the hold runs",
            waiting(&[]),
            RUNS,
            after_job(&["A", "B"]),
            "Idle[] H 2000",
            "none",
        ),
        (
            "slot freed after a job, no place to ask",
            waiting(&["B"]),
            None,
            after_job(&[]),
            "Idle[] H none",
            "none",
        ),
        (
            "slot freed after a check",
            waiting(&["A", "B", "C"]),
            None,
            after_check(&["C", "B"]),
            "Checking(6 B)[\"C\"] H none",
            "start 6 B",
        ),
        (
            "slot freed after a check, the hold runs",
            waiting(&["A"]),
            RUNS,
            after_check(&["A"]),
            "Idle[] H 2000",
            "none",
        ),
        (
            "slot freed after a check, no place left to ask",
            waiting(&["A"]),
            None,
            after_check(&["B"]),
            "Idle[] H none",
            "none",
        ),
        (
            "check answered",
            checking("A", &["B"]).0,
            None,
            CheckEvent::Answered(5),
            "Idle[\"B\"] H none",
            "keep A",
        ),
        (
            "check failed with no wait",
            checking("A", &["B"]).0,
            ENDED,
            CheckEvent::Failed {
                number: 5,
                wait_seconds: None,
            },
            "Idle[\"B\"] H 500",
            "none",
        ),
        (
            "check failed with a wait",
            checking("A", &["B"]).0,
            None,
            fail_wait(5),
            "Idle[\"B\"] H 1300",
            "none",
        ),
        (
            "check lost",
            checking("A", &["B"]).0,
            None,
            CheckEvent::Lost(5),
            "Idle[\"B\"] H none",
            "none",
        ),
        (
            "answer of another check",
            checking("A", &["B"]).0,
            None,
            CheckEvent::Answered(4),
            "Checking(5 A)[\"B\"] H none",
            "none",
        ),
        (
            "failure of another check",
            checking("A", &["B"]).0,
            RUNS,
            fail_wait(4),
            "Checking(5 A)[\"B\"] H 2000",
            "none",
        ),
        (
            "loss of another check",
            checking("A", &["B"]).0,
            None,
            CheckEvent::Lost(6),
            "Checking(5 A)[\"B\"] H none",
            "none",
        ),
        (
            "answer while no check runs",
            waiting(&["B"]),
            None,
            CheckEvent::Answered(5),
            "Idle[\"B\"] H none",
            "none",
        ),
        (
            "failure while no check runs",
            waiting(&["B"]),
            None,
            fail_wait(5),
            "Idle[\"B\"] H none",
            "none",
        ),
        (
            "loss while no check runs",
            waiting(&["B"]),
            None,
            CheckEvent::Lost(5),
            "Idle[\"B\"] H none",
            "none",
        ),
        (
            "round starts during a check",
            checking("A", &["B"]).0,
            RUNS,
            CheckEvent::RoundStarted,
            "Idle[] H 2000",
            "none",
        ),
        (
            "round starts while no check runs",
            waiting(&["B"]),
            None,
            CheckEvent::RoundStarted,
            "Idle[] H none",
            "none",
        ),
        (
            "wait of the area service during a check",
            checking("A", &["B"]).0,
            None,
            CheckEvent::AreaServiceWait(300),
            "Checking(5 A)[\"B\"] H 1300",
            "none",
        ),
        (
            "wait of the area service while no check runs",
            waiting(&["B"]),
            RUNS,
            CheckEvent::AreaServiceWait(300),
            "Idle[\"B\"] H 1300",
            "none",
        ),
        (
            "wait of the area service, at most a day",
            waiting(&[]),
            None,
            CheckEvent::AreaServiceWait(10 * 86_400),
            "Idle[] H 87400",
            "none",
        ),
        (
            "change of place during a check",
            checking("A", &["B"]).0,
            RUNS,
            CheckEvent::PlaceChanged,
            "Idle[] H none",
            "none",
        ),
        (
            "change of place while no check runs",
            waiting(&["B"]),
            RUNS,
            CheckEvent::PlaceChanged,
            "Idle[] H none",
            "none",
        ),
        (
            "slot freed after a job during a check",
            checking("A", &["B"]).0,
            None,
            after_job(&["C"]),
            "Checking(5 A)[\"B\"] H none",
            "none",
        ),
        (
            "slot freed after a check during a check",
            checking("A", &["B"]).0,
            None,
            after_check(&["B"]),
            "Checking(5 A)[\"B\"] H none",
            "none",
        ),
    ];
    for (label, state, hold, event, next, effect) in cases {
        let given = check_step(state, hold, event);
        assert_eq!(given, (next.to_owned(), effect.to_owned()), "{label}");
    }
    // The transitions that abandon the check that runs set its flag.
    for event in [CheckEvent::RoundStarted, CheckEvent::PlaceChanged] {
        let (state, flag) = checking("A", &[]);
        check_step(state, None, event.clone());
        assert!(flag.is_set(), "{event:?}");
    }
}

/// Every event of the checks other than the two that free the slot.
fn other_check_events() -> Vec<CheckEvent> {
    vec![
        CheckEvent::Answered(5),
        CheckEvent::Answered(4),
        CheckEvent::Failed {
            number: 5,
            wait_seconds: Some(300),
        },
        CheckEvent::Failed {
            number: 4,
            wait_seconds: None,
        },
        CheckEvent::Lost(5),
        CheckEvent::Lost(4),
        CheckEvent::RoundStarted,
        CheckEvent::AreaServiceWait(300),
        CheckEvent::PlaceChanged,
    ]
}

// A check starts only when the slot of the job in flight was freed: no
// other event, in either state, with the hold running, ended or never set,
// starts one. So no check goes out while a job is in the slot, and the end
// of the hold by itself, as at a tick past it, starts none.
#[test]
fn a_check_starts_only_when_the_slot_is_freed() {
    for hold in [None, ENDED, RUNS] {
        for event in other_check_events() {
            for state in [waiting(&["A"]), checking("A", &["B"]).0] {
                let label = format!("{} {event:?}", show_checks(&state, hold));
                let (_, effect) = check_step(state, hold, event.clone());
                assert!(!effect.starts_with("start"), "{label}");
            }
        }
    }
}

// Every round that starts, a round of the schedule, one that can ask
// nothing and a round of the alerts alone, abandons the area checks; the
// check that ran then leaves Checking and its flag is set, so that its
// answer is dropped and no check runs beside the round's requests.
#[test]
fn every_round_that_starts_abandons_the_check_that_runs() {
    let dues = [
        Due::Round,
        Due::RoundAsksNothing { wait_seconds: 120 },
        Due::AlertsAlone,
    ];
    for due in dues {
        let mut numbers = 5;
        let (_, effects) = transition(idle(), SlotEvent::Poll(due), &mut numbers);
        assert!(
            shown(&effects).contains(&"abandon checks".to_owned()),
            "{due:?}"
        );
        let (state, flag) = checking("A", &["B"]);
        let (state, _) = check_step(state, None, CheckEvent::RoundStarted);
        assert_eq!(state, "Idle[] H none", "{due:?}");
        assert!(flag.is_set(), "{due:?}");
    }
}

// One check at a time, and none while the hold runs: the slot freed while a
// check runs starts none, and with the hold running neither freeing starts
// one.
#[test]
fn one_check_at_a_time_and_none_while_the_hold_runs() {
    for event in [after_job(&["C"]), after_check(&["B"])] {
        let (_, effect) = check_step(checking("A", &["B"]).0, None, event.clone());
        assert_eq!(effect, "none", "{event:?}");
        let (_, effect) = check_step(waiting(&["B"]), RUNS, event.clone());
        assert_eq!(effect, "none", "{event:?}");
    }
}

// An answer, a failure with a wait, and a loss of a check of another number
// change neither the state, the area of any place nor the hold.
#[test]
fn the_end_of_another_check_changes_nothing() {
    for hold in [None, RUNS] {
        for event in [
            CheckEvent::Answered(4),
            CheckEvent::Failed {
                number: 4,
                wait_seconds: Some(300),
            },
            CheckEvent::Lost(4),
        ] {
            let before = show_checks(&checking("A", &["B"]).0, hold);
            let after = check_step(checking("A", &["B"]).0, hold, event.clone());
            assert_eq!(after, (before, "none".to_owned()), "{event:?}");
        }
    }
}

// After a lost check the places left are still asked: the next freeing of
// the slot after it asks the next place.
#[test]
fn after_a_lost_check_the_next_place_is_asked() {
    let mut checks = Checks {
        state: checking("Leadville", &["Boulder"]).0,
        hold: None,
    };
    let mut numbers = 5;
    assert!(
        checks
            .step(NOW, CheckEvent::Lost(5), &mut numbers)
            .is_none()
    );
    let next = checks.step(NOW, after_check(&["Leadville", "Boulder"]), &mut numbers);
    assert_eq!(shown_check(next), "start 6 Boulder");
}

// Only the wait that the area's service asked for sets the hold, and only a
// change of place ends it: every other event, with check 5 running and
// with no check running, leaves it as it was, also one after the hold has
// ended in time. With no check running, a failure of check 5 is dropped
// and sets no hold.
#[test]
fn only_the_area_service_sets_the_hold_and_only_a_change_of_place_ends_it() {
    for hold in [ENDED, RUNS] {
        for running in [true, false] {
            let events = other_check_events()
                .into_iter()
                .chain([after_job(&["A"]), after_check(&["A"])]);
            for event in events {
                let mut numbers = 5;
                let state = if running {
                    checking("A", &[]).0
                } else {
                    waiting(&["A"])
                };
                let (_, next, _) = check_transition(state, hold, NOW, event.clone(), &mut numbers);
                let expected = match &event {
                    CheckEvent::PlaceChanged => None,
                    CheckEvent::AreaServiceWait(_) => Some(NOW + Duration::from_secs(300)),
                    CheckEvent::Failed {
                        number: 5,
                        wait_seconds: Some(_),
                    } if running => Some(NOW + Duration::from_secs(300)),
                    _ => hold,
                };
                let label = format!("{event:?} from {hold:?}, running {running}");
                assert_eq!(next, expected, "{label}");
            }
        }
    }
}
