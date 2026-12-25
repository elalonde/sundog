//! Tests of what each forecast provider keeps in memory for the About
//! page: the events of a run reach the refresh in order, through the
//! function that ends each job, and the card of data sources and the
//! copied details then show the state that those events leave.
//!
//! Each provider keeps the time of its newest answer, the result of its
//! newest forecast round and the result of its newest alert request, so
//! that an answer of one kind never hides the failure of the other. A
//! request that fails no round, such as the latest observation of a
//! station or the area check of a place that is not shown, changes none
//! of them.
//!
//! The expected About pages are picked by what their input holds: several
//! are named after the services, which no file outside the provider layer
//! may name.

use super::tests::at;
use super::*;
use crate::about::tests::{Case, case, cases, expected, providers};
use crate::about::{
    AboutView, Failure, Inputs, RowOf, RunEvent, Served, SourceState, State, about_view,
};
use crate::http::{Response, Transport, TransportError};
use crate::provider::recorded::{DENVER, DENVER_ALERTS, OTHER_DENVER, denver_now};
use crate::test_places::{entry, settings_listing};
use crate::test_values::Fields;
use crate::testing::{Scenario, assert_matches_expected, to_json};
use serde_json::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The recorded alert answer of a service that is unavailable, HTTP 503.
const ALERTS_UNAVAILABLE: &str = "alerts/hand/unavailable-503";

/// The network of a test: it answers the recorded requests it was given,
/// and fails every other request, and every request while it is down, as
/// a request that no answer ever reached.
struct Network {
    answers: Scenario,
    known: Vec<String>,
    down: AtomicBool,
    /// Every request asked, answered or not, in order.
    asked: Mutex<Vec<String>>,
}

impl Network {
    fn new(pairs: &[(&str, &str)]) -> Arc<Network> {
        Arc::new(Network {
            answers: Scenario::new(pairs),
            known: pairs.iter().map(|(url, _)| url.to_string()).collect(),
            down: AtomicBool::new(false),
            asked: Mutex::new(Vec::new()),
        })
    }

    fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// The requests that were asked and got no answer.
    fn unanswered(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        let down = self.down.load(Ordering::SeqCst);
        asked
            .iter()
            .filter(|url| down || !self.known.contains(url))
            .cloned()
            .collect()
    }
}

/// One provider's way into the shared network.
struct Link(Arc<Network>);

impl Transport for Link {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        let network = &self.0;
        network.asked.lock().unwrap().push(url.to_owned());
        if network.down.load(Ordering::SeqCst) || !network.known.iter().any(|k| k == url) {
            return Err(TransportError::Network(format!("{url}: no answer")));
        }
        network.answers.get(url, headers)
    }
}

/// A refresh whose two providers both reach `network`, with no cache
/// files.
fn refresh_over(network: &Arc<Network>) -> Refresh {
    let providers = Providers::over(
        Box::new(Link(network.clone())),
        Box::new(Link(network.clone())),
    );
    Refresh::with_providers(providers, None)
}

/// The index of the provider that checks the area of a place, the US
/// service, among the providers in their fixed order.
fn area_checker() -> usize {
    providers().area_checker().unwrap()
}

/// The one expected About page whose input `wanted` accepts, given the
/// whole input and the state of the provider that checks the area.
fn case_where(wanted: impl Fn(&Value, &Value) -> bool) -> String {
    let identity = providers().all()[area_checker()].identity();
    let found: Vec<String> = cases()
        .into_iter()
        .filter(|name| {
            let input = &expected(name)["input"];
            wanted(input, &input["providers"][identity])
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().unwrap()
}

/// The age of the newest answer of the provider that checks the area in
/// the input of `name`, in seconds, when it has answered.
fn age_in(name: &str) -> Option<i64> {
    let identity = providers().all()[area_checker()].identity();
    expected(name)["input"]["providers"][identity]["age_s"].as_i64()
}

/// The settings of the input of a page: its list, with its first place
/// shown, its source for new places and its switch of the alerts.
fn settings_of(input: &Case) -> Settings {
    Settings {
        new_place_source: input.new_place_source.clone(),
        alerts_with_other_sources: input.alerts_with_other_sources,
        ..settings_listing(input.places.clone())
    }
}

/// The About page of the input of `name`, with the states that a refresh
/// kept in place of the input's own, at `now`.
fn view_with(name: &str, states: &[SourceState], now: Time) -> AboutView {
    about_view(&Inputs {
        states,
        now,
        ..case(name).inputs(&providers())
    })
}

/// The card of data sources and the copied details of `name`, from the
/// states that a refresh kept, beside those of its expected page.
fn assert_page(name: &str, states: &[SourceState], now: Time) {
    let view = view_with(name, states, now);
    let page = &expected(name)["view"];
    assert_matches_expected(&to_json(&view.sources), &page["sources"]);
    assert_eq!(view.copy, page.text("copy"), "{name}");
}

/// Hands the next job to the refresh as it ended at boot second
/// `second`, with the wall clock at `wall`, and gives the job that
/// follows it.
fn finish(refresh: &mut Refresh, job: Job, second: u64, wall: i64) -> Option<Job> {
    let done = job.run_at(Time::from_unix(wall));
    refresh.finished(done, at(second))
}

/// Runs `job` and every job that follows it at boot second `second`.
fn drive(refresh: &mut Refresh, mut job: Option<Job>, second: u64, wall: i64) -> Vec<Work> {
    let mut ran = Vec::new();
    while let Some(next) = job {
        ran.push(next.work);
        job = finish(refresh, next, second, wall);
    }
    ran
}

// A place inside the US service's area whose forecast round fails with
// no answer, then whose alert request is answered a second later: the
// provider keeps the error of the round, and the alert answer only
// becomes its newest answer. The card gives the error line, not "In use
// for" with an age of just now, and so do the copied details.
#[test]
fn an_alert_answer_after_a_failed_round_keeps_the_round_error() {
    crate::i18n::testing::english();
    let name = case_where(|_, us| {
        us["alert_error"].is_null() && us.get("alert_error").is_some() && !us["error"].is_null()
    });
    let input = case(&name);
    let network = Network::new(&[DENVER_ALERTS]);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();

    let load = refresh
        .settings_changed(settings_of(&input), at(0))
        .unwrap();
    let round = finish(&mut refresh, load, 0, wall).unwrap();
    assert_eq!(round.work, Work::Round);
    network.set_down(true);
    let alerts = finish(&mut refresh, round, 0, wall).unwrap();
    assert_eq!(alerts.work, Work::Alerts);
    assert!(!network.unanswered().is_empty());
    assert!(matches!(
        refresh.source_states()[area_checker()],
        SourceState::ForecastFailed(ProviderError::Network, _)
    ));

    network.set_down(false);
    drive(&mut refresh, Some(alerts), 1, wall + 1);
    let list = refresh.alerts().expect("the alert answer is held");
    assert_eq!(
        refresh.source_states()[area_checker()],
        SourceState::ForecastFailed(ProviderError::Network, Some(list.fetched_at))
    );
    let now = list.fetched_at.plus(age_in(&name).unwrap());
    assert_page(&name, refresh.source_states(), now);
}

// A place inside the US service's area whose forecast round is answered,
// then whose alert request gets the service's 503: the provider keeps
// the success of the round and the error of the alert request, and the
// card and the copied details give the line of that error.
#[test]
fn a_failed_alert_request_after_an_answered_round_gives_its_error() {
    crate::i18n::testing::english();
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let mut pairs = DENVER.to_vec();
    pairs.push((DENVER_ALERTS.0, ALERTS_UNAVAILABLE));
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();

    let load = refresh.settings_changed(settings_of(&input), at(0));
    let ran = drive(&mut refresh, load, 0, wall);
    assert_eq!(ran, [Work::Load, Work::Round, Work::Alerts]);
    assert!(network.unanswered().is_empty());
    let model = refresh.model().expect("the round gave a model");
    let state = &refresh.source_states()[area_checker()];
    assert!(matches!(
        state,
        SourceState::AlertsFailed(ProviderError::Service { status: 503, .. }, _)
    ));
    assert_eq!(state.answered_at(), Some(model.fetched_at()));
    let now = model.fetched_at().plus(age_in(&name).unwrap());
    assert_page(&name, refresh.source_states(), now);
}

// The only place, at the default source with its area not known, whose
// area check gets no answer: the check is the point request of the US
// service's own round, so that provider keeps a failed round. The card
// has the one row of that provider with the error line, not the row of
// the source for new places waiting for its first answer.
#[test]
fn a_failed_area_check_of_the_shown_place_is_a_failed_round() {
    crate::i18n::testing::english();
    let name = case_where(|input, us| {
        !us["error"].is_null()
            && input
                .list("places")
                .iter()
                .all(|place| place[4] == "Unknown")
    });
    let input = case(&name);
    assert_eq!(input.places[0].source, None);
    assert_ne!(input.new_place_source, None);
    let network = Network::new(&[]);
    let mut refresh = refresh_over(&network);

    let load = refresh.settings_changed(settings_of(&input), at(0));
    let ran = drive(&mut refresh, load, 0, denver_now().unix());
    assert_eq!(ran, [Work::Load, Work::Round]);
    assert_eq!(network.unanswered().len(), 1);
    let states = refresh.source_states();
    assert_eq!(
        states[area_checker()],
        SourceState::ForecastFailed(ProviderError::Network, None)
    );
    for (index, state) in states.iter().enumerate() {
        if index != area_checker() {
            assert_eq!(*state, SourceState::default(), "provider {index}");
        }
    }
    assert_page(&name, states, crate::about::tests::NOW);
}

// A round of a place inside the US service's area whose stations give no
// latest observation at all, and whose other requests are answered: a
// failed observation fails no round, so the provider keeps a round that
// succeeded and no error of either kind, and the card says the provider
// is in use, with no error line.
#[test]
fn a_failed_observation_sets_no_error() {
    crate::i18n::testing::english();
    let observations: Vec<&str> = DENVER
        .iter()
        .filter(|(_, file)| file.contains("observation"))
        .map(|(url, _)| *url)
        .collect();
    assert!(!observations.is_empty());
    let mut pairs: Vec<(&str, &str)> = DENVER
        .iter()
        .filter(|(url, _)| !observations.contains(url))
        .copied()
        .collect();
    pairs.push(DENVER_ALERTS);
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let name = case_where(|_, us| us["alert_error"].is_object());
    let settings = settings_of(&case(&name));

    let load = refresh.settings_changed(settings, at(0));
    let ran = drive(&mut refresh, load, 0, denver_now().unix());
    assert_eq!(ran, [Work::Load, Work::Round, Work::Alerts]);
    assert_eq!(network.unanswered(), observations);
    assert!(refresh.model().is_some());
    let state = &refresh.source_states()[area_checker()];
    let answered = state.answered_at().expect("the round was answered");
    assert_eq!(*state, SourceState::Fine(Some(answered)));
    let view = view_with(&name, refresh.source_states(), answered);
    assert!(view.sources[0].ok);
    assert!(
        view.sources[0].state.starts_with("In use for "),
        "{}",
        view.sources[0].state
    );
}

// The shown place inside the US service's area is answered in full; then
// the area of a second place, not shown and at the default source, is
// asked and gets no answer. That check fails no round of the shown
// place, so every provider keeps the state it had before it.
#[test]
fn a_failed_area_check_of_a_place_not_shown_leaves_the_state() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let name = case_where(|_, us| us["alert_error"].is_object());
    let mut settings = settings_of(&case(&name));
    settings.places.push(PlaceEntry {
        area: Area::Unknown,
        ..entry("Boulder, CO", 40.01, -105.27)
    });
    let wall = denver_now().unix();

    let mut job = refresh.settings_changed(settings, at(0));
    let mut checks = 0;
    while let Some(next) = job {
        if next.work != Work::Check {
            job = finish(&mut refresh, next, 0, wall);
            continue;
        }
        checks += 1;
        let before = refresh.source_states().to_vec();
        assert!(matches!(before[area_checker()], SourceState::Fine(Some(_))));
        let done = next.run_at(Time::from_unix(wall));
        assert!(matches!(
            done.given,
            Given::Check(Err(ProviderError::Network))
        ));
        job = refresh.finished(done, at(0));
        assert_eq!(refresh.source_states(), before.as_slice());
    }
    assert_eq!(checks, 1);
    assert_eq!(network.unanswered().len(), 1);
}

/// The times of three answers, oldest first.
const OLD: i64 = 1_000_000;
const MID: i64 = 1_000_600;
const NEW: i64 = 1_001_200;

fn some(unix: i64) -> Option<Time> {
    Some(Time::from_unix(unix))
}

/// The time a provider starts from, the time of an answer, and the time
/// it keeps after that answer: the later of the two, or the one there is.
/// The answer of none is one read again from the copies of an earlier run.
fn answer_times() -> Vec<(Option<Time>, Option<Time>, Option<Time>)> {
    vec![
        (None, None, None),
        (None, some(OLD), some(OLD)),
        (None, some(NEW), some(NEW)),
        (some(MID), None, some(MID)),
        (some(MID), some(OLD), some(MID)),
        (some(MID), some(NEW), some(NEW)),
    ]
}

// Each event from each state that can take it, with no time and with a
// time, and answers of no time, an older time and a newer time: the
// next state keeps the result of the other kind, sets or clears the
// result of the event's own kind, and keeps the later time. A failure
// keeps the time it found.
#[test]
fn each_event_moves_the_run_state_of_a_provider_to_its_next_state() {
    use SourceState::{AlertsFailed, BothFailed, Fine, ForecastFailed};
    let error = ProviderError::Network;
    let alert = ProviderError::Data("alerts".to_owned());
    let older = ProviderError::Data("an older failure".to_owned());
    let step = |state: SourceState, event: RunEvent| state.step(event);

    for (t, answer, kept) in answer_times() {
        let round = || RunEvent::RoundAnswered(answer);
        let alerts = || RunEvent::AlertsAnswered(answer);
        for from in [Fine(t), ForecastFailed(older.clone(), t)] {
            assert_eq!(step(from.clone(), round()), Fine(kept), "{from:?}");
        }
        for from in [
            AlertsFailed(alert.clone(), t),
            BothFailed(older.clone(), alert.clone(), t),
        ] {
            assert_eq!(
                step(from.clone(), round()),
                AlertsFailed(alert.clone(), kept),
                "{from:?}"
            );
        }
        for from in [Fine(t), AlertsFailed(older.clone(), t)] {
            assert_eq!(step(from.clone(), alerts()), Fine(kept), "{from:?}");
        }
        for from in [
            ForecastFailed(error.clone(), t),
            BothFailed(error.clone(), older.clone(), t),
        ] {
            assert_eq!(
                step(from.clone(), alerts()),
                ForecastFailed(error.clone(), kept),
                "{from:?}"
            );
        }
    }
    for t in [None, some(MID)] {
        let failed = || RunEvent::RoundFailed(error.clone());
        let alerts_failed = || RunEvent::AlertsFailed(alert.clone());
        for from in [Fine(t), ForecastFailed(older.clone(), t)] {
            assert_eq!(
                step(from.clone(), failed()),
                ForecastFailed(error.clone(), t),
                "{from:?}"
            );
        }
        for from in [
            AlertsFailed(alert.clone(), t),
            BothFailed(older.clone(), alert.clone(), t),
        ] {
            assert_eq!(
                step(from.clone(), failed()),
                BothFailed(error.clone(), alert.clone(), t),
                "{from:?}"
            );
        }
        for from in [Fine(t), AlertsFailed(older.clone(), t)] {
            assert_eq!(
                step(from.clone(), alerts_failed()),
                AlertsFailed(alert.clone(), t),
                "{from:?}"
            );
        }
        for from in [
            ForecastFailed(error.clone(), t),
            BothFailed(error.clone(), older.clone(), t),
        ] {
            assert_eq!(
                step(from.clone(), alerts_failed()),
                BothFailed(error.clone(), alert.clone(), t),
                "{from:?}"
            );
        }
        // The end of the provider's forecast use drops the result of its
        // forecast alone, and keeps the time and the result of the alerts.
        let ended = || RunEvent::ForecastUseEnded;
        assert_eq!(step(ForecastFailed(error.clone(), t), ended()), Fine(t));
        assert_eq!(
            step(BothFailed(error.clone(), alert.clone(), t), ended()),
            AlertsFailed(alert.clone(), t)
        );
        for from in [Fine(t), AlertsFailed(alert.clone(), t)] {
            assert_eq!(step(from.clone(), ended()), from);
        }
    }
}

// The cases that must not happen, one by one, on the step function
// alone: an answer of one kind clears no failure of the other, a failure
// keeps the time, and an answer older than the time, or read again from
// an earlier run, leaves the time as it was.
#[test]
fn an_event_of_one_kind_leaves_the_other_and_never_moves_the_time_back() {
    use SourceState::{AlertsFailed, BothFailed, ForecastFailed};
    let error = ProviderError::Network;
    let alert = ProviderError::Data("alerts".to_owned());

    let failed_round = ForecastFailed(error.clone(), some(OLD));
    let after_alerts = failed_round
        .clone()
        .step(RunEvent::AlertsAnswered(some(NEW)));
    assert_eq!(after_alerts, ForecastFailed(error.clone(), some(NEW)));
    let failed_alerts = AlertsFailed(alert.clone(), some(OLD));
    let after_round = failed_alerts
        .clone()
        .step(RunEvent::RoundAnswered(some(NEW)));
    assert_eq!(after_round, AlertsFailed(alert.clone(), some(NEW)));
    let both = BothFailed(error.clone(), alert.clone(), some(MID));
    assert_eq!(
        both.clone().step(RunEvent::RoundFailed(error.clone())),
        both
    );
    assert_eq!(
        both.clone().step(RunEvent::AlertsFailed(alert.clone())),
        both
    );

    for state in [failed_round, failed_alerts, both] {
        let failure = state.clone().step(RunEvent::RoundFailed(error.clone()));
        assert_eq!(failure.answered_at(), state.answered_at(), "{state:?}");
        let failure = state.clone().step(RunEvent::AlertsFailed(alert.clone()));
        assert_eq!(failure.answered_at(), state.answered_at(), "{state:?}");
        for answer in [None, some(OLD - 1)] {
            let event = RunEvent::RoundAnswered(answer);
            assert_eq!(state.clone().step(event).answered_at(), state.answered_at());
            let event = RunEvent::AlertsAnswered(answer);
            assert_eq!(state.clone().step(event).answered_at(), state.answered_at());
        }
    }
}

// Each state, with no time and with a time, read by the row of a
// provider in use, by the one forecast row while every place waits for
// its area, and by the one forecast row with no place set. A failed
// round wins over a failed alert request in both rows; the waiting row
// shows no alert error; with no place set the row says so whatever the
// provider did.
#[test]
fn each_run_state_gives_the_line_of_each_row() {
    use SourceState::{AlertsFailed, BothFailed, Fine, ForecastFailed};
    let error = ProviderError::Network;
    let alert = ProviderError::Data("alerts".to_owned());
    let error_line = State::Error(Failure::Provider(error.clone()));
    let alert_line = State::Error(Failure::Provider(alert.clone()));
    assert_ne!(error_line, alert_line);
    let waiting = State::Waiting;
    let no_place = State::NotInUse;
    let now = Time::from_unix(MID + 90);
    let denver = Served::All(vec!["Denver".to_owned()]);
    let in_use = |age: Option<i64>| State::InUse {
        places: denver.clone(),
        age,
    };

    for t in [None, some(MID)] {
        // An answer at MID, read 90 seconds later, is 90 seconds old.
        let fine_line = in_use(t.map(|_| 90));
        let rows = [
            (Fine(t), fine_line, waiting.clone()),
            (
                ForecastFailed(error.clone(), t),
                error_line.clone(),
                error_line.clone(),
            ),
            (
                AlertsFailed(alert.clone(), t),
                alert_line.clone(),
                waiting.clone(),
            ),
            (
                BothFailed(error.clone(), alert.clone(), t),
                error_line.clone(),
                error_line.clone(),
            ),
        ];
        for (state, used, waits) in rows {
            assert_eq!(state.line(RowOf::InUse(&denver), now), used, "{state:?}");
            assert_eq!(state.line(RowOf::Waiting, now), waits, "{state:?}");
            assert_eq!(state.line(RowOf::NoPlace, now), no_place, "{state:?}");
        }
    }
}

/// The settings of a single place outside the US service's area, which
/// the other provider serves.
fn outside_settings(input: &Case) -> Settings {
    let paris = PlaceEntry {
        area: Area::Outside,
        ..entry("Paris, France", 48.86, 2.35)
    };
    Settings {
        new_place_source: input.new_place_source.clone(),
        alerts_with_other_sources: input.alerts_with_other_sources,
        ..settings_listing(vec![paris])
    }
}

// The shown place inside the US service's area is answered in full; then
// a round of it is running when the place changes to one outside, which
// removes the last place of the US service. The answer of the abandoned
// round, a failure, comes after the change, and the place changes back.
// None of these is an event: the US service keeps its state throughout,
// and its row shows it again once the place is back.
#[test]
fn a_change_of_place_and_an_abandoned_round_leave_the_run_state() {
    crate::i18n::testing::english();
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();
    let load = refresh.settings_changed(settings_of(&input), at(0));
    let ran = drive(&mut refresh, load, 0, wall);
    assert_eq!(ran, [Work::Load, Work::Round, Work::Alerts]);
    let before = refresh.source_states()[area_checker()].clone();
    let answered = before.answered_at().expect("the round was answered");
    assert_eq!(before, SourceState::Fine(Some(answered)));

    let due = refresh.due(at(0)).expect("a next round is due").as_secs();
    let round = refresh.tick(at(due)).expect("the next round starts");
    network.set_down(true);
    let done = round.run_at(Time::from_unix(wall));
    let moved = refresh.settings_changed(outside_settings(&input), at(due));
    assert_eq!(refresh.source_states()[area_checker()], before);
    let _ = refresh.finished(done, at(due));
    assert_eq!(refresh.source_states()[area_checker()], before);
    drive(&mut refresh, moved, due, wall);
    assert_eq!(refresh.source_states()[area_checker()], before);

    let _ = refresh.settings_changed(settings_of(&input), at(due + 1));
    assert_eq!(refresh.source_states()[area_checker()], before);
    let view = view_with(&name, refresh.source_states(), answered.plus(60));
    assert!(view.sources[0].ok, "{}", view.sources[0].state);
    assert!(view.sources[0].state.starts_with("In use for "));
}

// The round of the place inside the US service's area is answered, and
// its alert request is running when the place changes to one outside,
// whose alerts the US service does not give. That request's failure
// comes after the change: it is an answer of an alert provider that the
// place no longer has, and the US service keeps its state.
#[test]
fn an_alert_answer_of_an_earlier_alert_provider_leaves_the_run_state() {
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let network = Network::new(&DENVER);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();
    let load = refresh
        .settings_changed(settings_of(&input), at(0))
        .unwrap();
    let round = finish(&mut refresh, load, 0, wall).unwrap();
    let alerts = finish(&mut refresh, round, 0, wall).unwrap();
    assert_eq!(alerts.work, Work::Alerts);
    let before = refresh.source_states()[area_checker()].clone();
    assert!(matches!(before, SourceState::Fine(Some(_))), "{before:?}");

    let done = alerts.run_at(Time::from_unix(wall));
    assert!(matches!(done.given, Given::Alerts(Err(_))));
    let _ = refresh.settings_changed(outside_settings(&input), at(1));
    let _ = refresh.finished(done, at(1));
    assert_eq!(refresh.source_states()[area_checker()], before);
}

// A round of the place inside the US service's area fails with no
// network, and a later round of it is answered: the row then says the
// provider is in use, with the age of that answer. Restore Defaults
// after a failed round removes every place, so the US service is the
// forecast provider of none: it drops the error of its round and keeps
// its time and the error of its alerts, and the one forecast row, that
// of the US service, says no place is set.
#[test]
fn a_failed_round_then_an_answer_or_restore_defaults_gives_its_line() {
    crate::i18n::testing::english();
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();
    network.set_down(true);
    let load = refresh.settings_changed(settings_of(&input), at(0));
    drive(&mut refresh, load, 0, wall);
    let failed = refresh.source_states()[area_checker()].clone();
    let network_error = ProviderError::Network;
    assert_eq!(
        failed,
        SourceState::BothFailed(network_error.clone(), network_error, None)
    );

    // A second refresh fails the same way, then restores the defaults.
    let mut restored = refresh_over(&network);
    let load = restored.settings_changed(settings_of(&input), at(0));
    drive(&mut restored, load, 0, wall);
    assert_eq!(restored.source_states()[area_checker()], failed);
    restored.restore(Settings::default(), at(1));
    assert_eq!(
        restored.source_states()[area_checker()],
        SourceState::AlertsFailed(ProviderError::Network, None)
    );
    // The page lists the places that the restore left in the settings, as
    // the applet's About page does, so a restore that kept a place would
    // show that place's row here.
    let left = places::my_places(restored.settings().expect("the restore keeps settings"));
    let providers = providers();
    let no_places = about_view(&Inputs {
        places: &left,
        new_place_source: None,
        states: restored.source_states(),
        now: Time::from_unix(wall),
        ..input.inputs(&providers)
    });
    let us = providers.all()[area_checker()].source();
    assert_eq!(no_places.sources[0].name, (us.name)());
    assert_eq!(no_places.sources[0].state, "Not in use: no place set");

    network.set_down(false);
    let due = refresh.due(at(0)).expect("a retry is due").as_secs();
    let retry = refresh.tick(at(due));
    drive(&mut refresh, retry, due, wall + due as i64);
    // The alert list of the retry is its newest answer.
    let list = refresh.alerts().expect("the retry gave an alert list");
    let state = refresh.source_states()[area_checker()].clone();
    assert_eq!(state, SourceState::Fine(Some(list.fetched_at)));
    let view = view_with(&name, refresh.source_states(), list.fetched_at.plus(90));
    let line = &view.sources[0].state;
    assert!(line.starts_with("In use for "), "{line}");
    let age = format!("last answer {}", crate::popup::age_words(90));
    assert!(line.ends_with(&age), "{line}");
}

/// The About page of the places that the refresh holds, with the states it
/// kept, at `now`, and the state line of the US service's row in it.
fn us_line_of(refresh: &Refresh, input: &Case, now: Time) -> (String, bool) {
    let places = refresh
        .settings()
        .map(places::my_places)
        .unwrap_or_default();
    let providers = providers();
    let view = about_view(&Inputs {
        places: &places,
        new_place_source: None,
        alerts_with_other_sources: refresh.settings().unwrap().alerts_with_other_sources,
        states: refresh.source_states(),
        now,
        ..input.inputs(&providers)
    });
    let us = providers.all()[area_checker()].source();
    let row = view
        .sources
        .iter()
        .find(|row| row.name == (us.name)())
        .unwrap();
    (row.state.clone(), row.ok)
}

// The shown place inside the US service's area is answered in full, and
// the US service then holds a failed round and a failed alert request
// after an answer. The place is removed from the list, which leaves only
// a place outside, so the US service is the forecast provider of no
// place: it drops the error of its round and keeps the time of its
// answer and the error of its alerts.
#[test]
fn the_removal_of_the_last_place_drops_the_round_error_and_keeps_the_rest() {
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();
    let load = refresh.settings_changed(settings_of(&input), at(0));
    drive(&mut refresh, load, 0, wall);
    let alert = ProviderError::Data("alerts".to_owned());
    let failed = SourceState::BothFailed(ProviderError::Network, alert.clone(), some(MID));
    refresh.set_source_state(area_checker(), failed);

    let _ = refresh.settings_changed(outside_settings(&input), at(1));
    assert_eq!(
        refresh.source_states()[area_checker()],
        SourceState::AlertsFailed(alert, some(MID))
    );
}

// Denver, at the default inside the US service's area with the switch
// for the alerts of other sources on: its round fails with no network.
// The network comes back and the user sets Denver to the other provider,
// whose round is answered, and the US service answers Denver's alerts.
// The US service's row says it gives Denver its alerts, with the age of
// that answer and no error line. Set back to the US service, the row
// says it is in use for Denver, with that age, until its next round ends.
#[test]
fn a_provider_that_keeps_only_the_alerts_of_a_place_drops_its_round_error() {
    crate::i18n::testing::english();
    let name = case_where(|_, us| us["alert_error"].is_object());
    let input = case(&name);
    let other = crate::testing::recorded(OTHER_DENVER).meta["url"].clone();
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((other.as_str(), OTHER_DENVER));
    let network = Network::new(&pairs);
    let mut refresh = refresh_over(&network);
    let wall = denver_now().unix();
    let at_us = Settings {
        alerts_with_other_sources: true,
        places: vec![input.places[0].clone()],
        ..settings_of(&input)
    };
    let mut at_other = at_us.clone();
    at_other.places[0].source = Some(crate::provider::SOURCES[1].to_owned());

    network.set_down(true);
    let load = refresh.settings_changed(at_us.clone(), at(0));
    drive(&mut refresh, load, 0, wall);
    assert!(matches!(
        refresh.source_states()[area_checker()],
        SourceState::BothFailed(_, _, None)
    ));

    network.set_down(false);
    let round = refresh.settings_changed(at_other, at(1));
    drive(&mut refresh, round, 1, wall);
    let state = refresh.source_states()[area_checker()].clone();
    let answered = state.answered_at().expect("the alerts were answered");
    assert_eq!(state, SourceState::Fine(Some(answered)));
    let later = answered.plus(360);
    let age = crate::popup::age_words(360);
    let (line, ok) = us_line_of(&refresh, &input, later);
    assert_eq!(line, format!("Alerts for Denver \u{b7} last answer {age}"));
    assert!(ok, "{line}");

    let next = refresh.settings_changed(at_us, at(2));
    assert!(next.is_some(), "a round of the US service starts");
    let (line, ok) = us_line_of(&refresh, &input, later);
    assert_eq!(line, format!("In use for Denver \u{b7} last answer {age}"));
    assert!(ok, "{line}");
}
