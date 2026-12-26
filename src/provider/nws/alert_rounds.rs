//! Tests of the alerts in the refresh: when a round asks for them, what an
//! alert error holds back, which alert list the applet keeps, its file on
//! disk, and which alerts are active.

use super::Nws;
use super::alerts::read;
use super::place_change::{LEADVILLE, LEADVILLE_ALERTS, files_in, leadville_settings};
use super::round::tests::{ALERTS, DENVER, Desk, FORECAST, PARIS_POINTS, POINTS, denver_now};
use crate::cache::MemoryCache;
use crate::config::Settings;
use crate::disk_cache::{DiskCache, alerts_round};
use crate::http::{Response, Transport, TransportError};
use crate::provider::{Answer, Place, Provider, ProviderError};
use crate::refresh::tests::{at, denver_settings};
use crate::refresh::{Job, Refresh};
use crate::schedule::Clocks;
use crate::test_values::{Fields, time_of};
// The alert answers and their expected files have a form of their own in
// version 0.2, so they are read through the overlay of the test data.
use crate::testing::v02::{expected, scenario};
use crate::testing::{overlay, overlay_names, scratch};
use crate::time::Time;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const ALERT_PREFIX: &str = "https://api.weather.gov/alerts/active?point=";
const LEADVILLE_ALERT_URL: &str = LEADVILLE_ALERTS.0;
const OCEAN_SHORES: &str = "https://api.weather.gov/alerts/active?point=46.97,-124.16";
const PARIS_ALERTS: &str = "https://api.weather.gov/alerts/active?point=48.85,2.35";

/// A desk that serves `pairs`, read through the overlay of the test data.
fn serving(pairs: &[(&str, &str)]) -> Arc<Desk> {
    Desk::new(scenario(pairs))
}

/// A refresh over `desk`, with the cache files in `folder` when there is
/// one. Its clocks are read once at boot time 0, so that `resume` can
/// show a suspend.
fn refresh_for(desk: &Arc<Desk>, folder: Option<&std::path::Path>) -> Refresh {
    refresh_over(desk.transport(), folder)
}

/// A refresh as `refresh_for` makes it, over any transport.
fn refresh_over(transport: Box<dyn Transport>, folder: Option<&std::path::Path>) -> Refresh {
    let provider = Arc::new(Nws::new(transport));
    let disk = folder.map(|f| DiskCache::new(f.to_owned(), provider.identity()));
    let mut refresh = Refresh::new(provider, disk);
    assert!(refresh.tick(still(0)).is_none());
    refresh
}

/// A transport that stamps each alert answer of `inner` with the time
/// `at`, as the real transport stamps an answer with the clock when it
/// arrives. The recorded alert answers carry their recording time, hours
/// after the Denver forecast answers; stamped with it in a round of the
/// forecast's time, an alert answer would lie ahead of the clock, and the
/// next round would ask it again.
struct AlertsArriveAt {
    inner: Box<dyn Transport>,
    at: Time,
}

impl Transport for AlertsArriveAt {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        let mut response = self.inner.get(url, headers)?;
        if url.starts_with(ALERT_PREFIX) {
            response.received_at = self.at;
        }
        Ok(response)
    }
}

/// A reading of the clocks at boot time `boot` whose monotonic clock has
/// not moved since boot time 0: each such reading at least 20 s after the
/// one before shows a suspend.
fn still(boot: u64) -> Clocks {
    Clocks {
        boot: Duration::from_secs(boot),
        monotonic: Duration::ZERO,
    }
}

/// The tick at boot time `boot` after a suspend, which starts a round
/// unless one runs or the wait of an error holds it.
fn resume(refresh: &mut Refresh, boot: u64) -> Option<Job> {
    refresh.tick(still(boot))
}

/// Runs `job` and every job that follows from it at boot time `boot` and
/// at the wall-clock time `wall`. Gives the number of jobs.
fn run(refresh: &mut Refresh, job: Option<Job>, boot: u64, wall: Time) -> usize {
    let mut job = job;
    let mut jobs = 0;
    while let Some(next) = job {
        jobs += 1;
        job = refresh.finished(next.run_at(wall), at(boot));
    }
    jobs
}

/// The time of the alert answers recorded by hand, long after the Denver
/// forecast answers, so that each round asks for the forecast again.
fn late_wall() -> Time {
    time_of("2026-11-24T20:40:00Z")
}

/// The time of the live Dallas and Ocean Shores alert answers.
fn alerts_wall() -> Time {
    time_of("2026-11-24T20:36:49Z")
}

fn denver_and(alerts: &str) -> Vec<(&'static str, &str)> {
    let mut pairs: Vec<(&str, &str)> = DENVER.to_vec();
    pairs.push((ALERTS, alerts));
    pairs
}

fn ocean_shores_settings() -> Settings {
    Settings {
        latitude: Some(46.97),
        longitude: Some(-124.16),
        ..Settings::default()
    }
}

fn denver_urls() -> Vec<String> {
    DENVER.iter().map(|(url, _)| (*url).to_owned()).collect()
}

/// The IDs of the alerts of an expected outcome file, in order.
fn outcome_ids(name: &str) -> Vec<String> {
    let outcome = expected(&format!("expected/alerts/outcomes/live/{name}.json"));
    ids_in(&outcome, "alerts")
}

/// The IDs of the entries of the list `key` of an expected file, in order.
#[track_caller]
fn ids_in(value: &Value, key: &str) -> Vec<String> {
    let entries = value.list(key).iter();
    entries.map(|entry| entry.text("id").to_owned()).collect()
}

fn list_ids(refresh: &Refresh) -> Vec<String> {
    let list = refresh.alerts().expect("an alert list");
    list.alerts.iter().map(|a| a.id.clone()).collect()
}

fn active_ids(refresh: &Refresh, now: Time) -> Vec<String> {
    refresh
        .active_alerts(now)
        .into_iter()
        .map(|a| a.id.clone())
        .collect()
}

// A cold round of Denver asks for the forecast in the order of a round
// with nothing kept, and then once for the alerts, last. A second round
// at once, after a resume, asks nothing: the alert answer, which arrived
// at the round's time, is still fresh and its list is used.
#[test]
fn a_cold_round_asks_the_forecast_then_the_alerts_and_a_fresh_answer_is_not_asked() {
    let desk = serving(&denver_and("alerts/live/denver-none"));
    let transport = AlertsArriveAt {
        inner: desk.transport(),
        at: denver_now(),
    };
    let mut refresh = refresh_over(Box::new(transport), None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    assert_eq!(run(&mut refresh, load, 0, denver_now()), 3);
    let mut expected = denver_urls();
    expected.push(ALERTS.to_owned());
    assert_eq!(desk.asked(), expected);
    assert!(refresh.model().is_some());
    assert_eq!(refresh.alerts().unwrap().alerts.len(), 0);
    assert_eq!(refresh.alert_error(), None);

    let round = resume(&mut refresh, 30);
    assert!(round.is_some());
    assert_eq!(run(&mut refresh, round, 30, denver_now().plus(30)), 2);
    assert_eq!(desk.asked(), expected);
    assert_eq!(refresh.alerts().unwrap().alerts.len(), 0);
}

// After a 503 with `Retry-After` to the forecast request, and after
// `not_covered` for Paris, the round asks for no alerts, although the
// scenario would answer them.
#[test]
fn a_forecast_error_that_asks_for_a_wait_skips_the_alerts() {
    let mut pairs = denver_and("alerts/live/denver-none");
    pairs.retain(|(url, _)| *url != FORECAST);
    pairs.push((FORECAST, "nws/hand/unavailable-503"));
    let desk = serving(&pairs);
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, denver_now());
    assert_eq!(refresh.error().unwrap().kind(), "service");
    assert_eq!(refresh.error().unwrap().wait_seconds(), Some(120));
    assert!(desk.asked().contains(&FORECAST.to_owned()));
    assert!(!desk.asked().contains(&ALERTS.to_owned()));
    assert!(refresh.alerts().is_none());

    let desk = serving(&[
        (PARIS_POINTS, "nws/errors/points-outside-us"),
        (PARIS_ALERTS, "alerts/live/denver-none"),
    ]);
    let mut refresh = refresh_for(&desk, None);
    let paris = Settings {
        latitude: Some(48.85),
        longitude: Some(2.35),
        ..Settings::default()
    };
    let load = refresh.settings_changed(paris, at(0));
    run(&mut refresh, load, 0, denver_now());
    assert_eq!(refresh.error().unwrap().kind(), "not_covered");
    assert_eq!(desk.asked(), [PARIS_POINTS]);
}

// The round's result is that of the forecast alone: a forecast that
// fails with no wait, here a timeout of `points`, still asks for the
// alerts, and the round counts as failed although the alerts read; a
// good forecast with an alert error is a successful round, with the next
// round at the interval.
#[test]
fn the_result_of_the_round_is_that_of_the_forecast() {
    let mut pairs = denver_and("alerts/live/dallas-one");
    pairs[0] = (POINTS, "nws/hand/timeout");
    let desk = serving(&pairs);
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, alerts_wall());
    assert_eq!(desk.asked(), [POINTS, ALERTS]);
    assert_eq!(refresh.error(), Some(&ProviderError::Network));
    assert_eq!(refresh.failures(), 1);
    assert_eq!(list_ids(&refresh), outcome_ids("dallas-one"));

    let desk = serving(&denver_and("alerts/hand/server-error-500"));
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, late_wall());
    assert_eq!(refresh.error(), None);
    assert_eq!(refresh.failures(), 0);
    assert_eq!(refresh.alert_error().unwrap().kind(), "service");
    assert_eq!(refresh.due(at(0)), Some(Duration::from_secs(900)));
}

// With the alert request held, the end of the forecast already puts the
// new model in the view, while the round still runs. A resume in that
// time starts no round; the round queued by it starts only once the alert
// answer has come and the round has ended.
#[test]
fn the_model_shows_before_the_alerts_and_a_queued_round_waits_for_them() {
    let desk = serving(&denver_and("alerts/live/denver-none"));
    let mut refresh = refresh_for(&desk, None);
    let (arrival, release) = desk.hold_next(ALERT_PREFIX);
    let load = refresh.settings_changed(denver_settings(), at(0)).unwrap();
    let round = refresh.finished(load.run_at(denver_now()), at(0)).unwrap();
    let alerts = refresh
        .finished(round.run_at(denver_now()), at(0))
        .expect("the round goes on with the alert request");
    assert!(refresh.model().is_some());
    let shown = crate::view::panel(&refresh.view_state(), denver_now());
    assert_ne!(shown.text, "--°F");
    assert!(!refresh.idle());

    let held = std::thread::spawn(move || alerts.run_at(denver_now()));
    arrival
        .recv_timeout(Duration::from_secs(5))
        .expect("the alert request arrived");
    assert!(resume(&mut refresh, 100).is_none());
    assert!(refresh.alerts().is_none());

    release.send(()).unwrap();
    let done = held.join().unwrap();
    let queued = refresh.finished(done, at(101));
    assert!(refresh.alerts().is_some());
    assert!(queued.is_some(), "the queued round starts after the alerts");
}

// An alert error leaves the round successful. After a 503 to the alert
// request whose `Retry-After` is 300 s after its `Date`, the rounds that
// follow within 300 s of the boot clock, each started by a resume, ask
// for the forecast and not for the alerts, up to the one at 299 s; the
// first round after the 300 s asks for them again. A change of place ends
// that wait at once, also on the way back to Denver.
#[test]
fn an_alert_error_waits_on_its_own_and_a_resume_does_not_end_the_wait() {
    let desk = serving(&denver_and("alerts/hand/unavailable-503"));
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, late_wall());
    assert_eq!(refresh.failures(), 0);
    assert_eq!(refresh.error(), None);
    let error = refresh.alert_error().unwrap();
    assert_eq!((error.kind(), error.wait_seconds()), ("service", Some(300)));
    assert_eq!(desk.asked().last().unwrap(), ALERTS);

    for boot in [120, 240, 299] {
        let before = desk.asked().len();
        let round = resume(&mut refresh, boot);
        assert!(round.is_some(), "a resume at {boot} s starts a round");
        run(&mut refresh, round, boot, late_wall().plus(boot as i64));
        let asked = &desk.asked()[before..];
        assert!(
            asked.contains(&FORECAST.to_owned()),
            "the round at {boot} s"
        );
        assert!(!asked.contains(&ALERTS.to_owned()), "the round at {boot} s");
        assert_eq!(refresh.model().unwrap().now, late_wall().plus(boot as i64));
        assert_eq!(refresh.failures(), 0);
    }
    let round = resume(&mut refresh, 320);
    run(&mut refresh, round, 320, late_wall().plus(320));
    assert_eq!(desk.asked().last().unwrap(), ALERTS);

    let mut pairs = denver_and("alerts/hand/unavailable-503");
    pairs.extend(LEADVILLE);
    pairs.push(LEADVILLE_ALERTS);
    let desk = serving(&pairs);
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, late_wall());
    assert!(refresh.alert_error().is_some());
    let round = refresh.settings_changed(leadville_settings(), at(10));
    assert!(refresh.alert_error().is_none());
    run(&mut refresh, round, 10, denver_now());
    assert_eq!(desk.asked().last().unwrap(), LEADVILLE_ALERT_URL);
    let round = refresh.settings_changed(denver_settings(), at(20));
    run(&mut refresh, round, 20, late_wall().plus(20));
    assert_eq!(desk.asked().last().unwrap(), ALERTS);
}

// The Ocean Shores alerts are replaced whole by the Dallas answer, so that
// only the Dallas alert is left; an alert error after it keeps that list.
// A change of place drops both the list and the error at once, and the new
// place gets a list of its own from its own round.
#[test]
fn each_alert_list_replaces_the_last_and_a_new_place_drops_it() {
    let mut pairs = denver_and("alerts/live/ocean-shores-several");
    let desk = serving(&pairs);
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, alerts_wall());
    assert_eq!(list_ids(&refresh), outcome_ids("ocean-shores-several"));

    desk.serve(scenario(&denver_and("alerts/live/dallas-one")));
    let round = refresh.poll(at(900));
    run(&mut refresh, round, 900, alerts_wall().plus(900));
    assert_eq!(list_ids(&refresh), outcome_ids("dallas-one"));

    desk.serve(scenario(&denver_and("alerts/hand/server-error-500")));
    let round = refresh.poll(at(1800));
    run(&mut refresh, round, 1800, alerts_wall().plus(1800));
    assert_eq!(refresh.alert_error().unwrap().kind(), "service");
    assert_eq!(list_ids(&refresh), outcome_ids("dallas-one"));

    pairs.extend(LEADVILLE);
    pairs.push(LEADVILLE_ALERTS);
    desk.serve(scenario(&pairs));
    let round = refresh.settings_changed(leadville_settings(), at(1810));
    assert!(refresh.alerts().is_none());
    assert!(refresh.alert_error().is_none());
    // The recorded Leadville answers read as current only near their own
    // time, so its round runs then.
    run(&mut refresh, round, 1810, denver_now());
    assert_eq!(list_ids(&refresh), Vec::<String>::new());
}

/// Runs a Denver round whose alert request is held and answered with
/// `late`, changes the place to Leadville while it is held, and lets the
/// Leadville round, whose alert request `leadville` answers, end before
/// the held answer comes. Checks that the held answer leaves the alert
/// list, the alert error and the cache files of Leadville as they were,
/// and gives the refresh, the transport and the cache folder. The rounds
/// run at the time of the recorded forecast answers, near which they read
/// as current.
fn held_across_a_change_of_place(
    late: &str,
    leadville: &str,
    name: &str,
) -> (Refresh, Arc<Desk>, std::path::PathBuf) {
    let mut pairs = denver_and(late);
    pairs.extend(LEADVILLE);
    pairs.push((LEADVILLE_ALERT_URL, leadville));
    let desk = serving(&pairs);
    let folder = scratch(name).join("cache");
    let mut refresh = refresh_for(&desk, Some(&folder));
    let (arrival, release) = desk.hold_next(ALERT_PREFIX);
    let now = denver_now();
    let load = refresh.settings_changed(denver_settings(), at(0)).unwrap();
    let round = refresh.finished(load.run_at(now), at(0)).unwrap();
    let alerts = refresh.finished(round.run_at(now), at(0)).unwrap();
    let held = std::thread::spawn(move || alerts.run_at(now));
    arrival
        .recv_timeout(Duration::from_secs(5))
        .expect("the Denver alert request arrived");

    let round = refresh.settings_changed(leadville_settings(), at(1));
    run(&mut refresh, round, 2, now);
    assert_eq!(desk.asked().last().unwrap(), LEADVILLE_ALERT_URL);
    let files = files_in(&folder);
    let list = refresh.alerts().cloned();
    let error = refresh.alert_error().cloned();

    release.send(()).unwrap();
    let done = held.join().unwrap();
    assert!(refresh.finished(done, at(3)).is_none());
    assert_eq!(refresh.alerts().cloned(), list);
    assert_eq!(refresh.alert_error().cloned(), error);
    assert_eq!(files_in(&folder), files);
    (refresh, desk, folder)
}

// The alert answer of Denver, held while the place changes to Leadville,
// arrives after the Leadville round has ended, and is dropped. When it
// holds the Dallas alert, the empty alert list of Leadville and its
// alert file stay. When it is a 503 with a wait, the alert error of
// Leadville, a 500 with no wait, stays, and no wait starts: the next
// Leadville round asks for its alerts.
#[test]
fn a_late_alert_answer_of_an_earlier_place_is_dropped() {
    let (refresh, _, folder) = held_across_a_change_of_place(
        "alerts/live/dallas-one",
        "alerts/live/denver-none",
        "alerts-held-dallas",
    );
    assert_eq!(list_ids(&refresh), Vec::<String>::new());
    let file: Value =
        serde_json::from_slice(&std::fs::read(folder.join("nws-alerts.json")).unwrap()).unwrap();
    assert_eq!(file["place"], "39.25,-106.29");

    let (mut refresh, desk, _) = held_across_a_change_of_place(
        "alerts/hand/unavailable-503",
        "alerts/hand/server-error-500",
        "alerts-held-503",
    );
    let error = refresh.alert_error().unwrap();
    assert_eq!((error.kind(), error.wait_seconds()), ("service", None));
    let round = resume(&mut refresh, 60);
    run(&mut refresh, round, 60, denver_now().plus(60));
    assert_eq!(desk.asked().last().unwrap(), LEADVILLE_ALERT_URL);
}

// With no place, a day of ticks makes no request, and an alert file in the
// cache folder is neither read nor removed.
#[test]
fn no_place_asks_no_alerts_and_reads_no_alert_file() {
    let folder = scratch("alerts-no-place");
    let file = folder.join("nws-alerts.json");
    std::fs::copy(overlay("expected/alerts/cache/alerts-good.json"), &file).unwrap();
    let desk = serving(&denver_and("alerts/live/denver-none"));
    let mut refresh = refresh_for(&desk, Some(&folder));
    assert!(
        refresh
            .settings_changed(Settings::default(), at(0))
            .is_none()
    );
    for second in (30..86_400).step_by(30) {
        assert!(refresh.tick(at(second)).is_none());
    }
    assert!(desk.asked().is_empty());
    assert!(refresh.alerts().is_none());
    assert!(refresh.active_alerts(alerts_wall()).is_empty());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        std::fs::read(overlay("expected/alerts/cache/alerts-good.json")).unwrap()
    );
}

/// The IDs of the alerts active at the time of a view case, from its
/// answer file read as received at its `fetched_at`.
fn active_in_case(input: &Value) -> Vec<String> {
    let Some(answer) = input["answer"].as_str() else {
        return Vec::new();
    };
    let fetched_at = input.time("fetched_at");
    let answer = Answer {
        body: std::fs::read(overlay(answer)).unwrap(),
        fetched_at,
        fresh_until: fetched_at.plus(60),
    };
    let list = read(&answer).unwrap();
    list.active(input.time("now"))
        .into_iter()
        .map(|a| a.id.clone())
        .collect()
}

// For each of the 22 view cases, the alerts active at its now, in the order
// in which they are shown, are the cards of the case, hidden ones among
// them, by ID and in order.
#[test]
fn each_view_case_has_its_active_alerts_in_order() {
    crate::i18n::testing::english();
    let names = overlay_names("expected/alerts/view");
    assert_eq!(names.len(), 22);
    for name in names {
        let case = expected(&format!("expected/alerts/view/{name}"));
        let cards = ids_in(&case["alerts"], "cards");
        assert_eq!(active_in_case(&case["input"]), cards, "{name}");
    }
}

// The Ocean Shores alerts are kept from one round. At the tick just past
// the end of the Coastal Flood Warning, it is no longer among the active
// alerts, with no new request; the other alerts stay. An alert with no end
// and an expiry is active until that expiry and gone at it.
#[test]
fn the_tick_past_the_end_of_an_alert_drops_it_with_no_new_answer() {
    let desk = serving(&denver_and("alerts/live/ocean-shores-several"));
    let mut refresh = refresh_for(&desk, None);
    let load = refresh.settings_changed(denver_settings(), at(0));
    run(&mut refresh, load, 0, alerts_wall());
    let asked = desk.asked().len();
    let end = time_of("2026-11-24T23:00:00Z");

    let before = active_ids(&refresh, end.plus(-20));
    assert!(refresh.tick(still(10)).is_none());
    let after = active_ids(&refresh, end.plus(10));
    let dropped: Vec<&String> = before.iter().filter(|id| !after.contains(id)).collect();
    assert_eq!(dropped.len(), 1);
    assert_eq!(before.len(), after.len() + 1);
    let list = refresh.alerts().unwrap();
    let warning = list.alerts.iter().find(|a| &a.id == dropped[0]).unwrap();
    assert_eq!(warning.title, "Coastal Flood Warning");
    assert_eq!(warning.end, Some(end));
    assert_eq!(list.alerts.len(), 5);
    assert_eq!(desk.asked().len(), asked);

    let answer = crate::testing::v02::answer("alerts/derived/bad-times");
    let list = read(&answer).unwrap();
    let undated = list
        .alerts
        .iter()
        .find(|a| a.end.is_none() && a.expires.is_some())
        .unwrap();
    let expires = undated.expires.unwrap();
    assert_eq!(list.active(expires.plus(-1)).len(), 1);
    assert!(list.active(expires).is_empty());
}

// The alert answer of Ocean Shores is written to `nws-alerts.json` in a
// folder under `target/`, equal field by field to the expected cache file.
// After a restart, before any request, the alert list comes from that
// file, and the warning that ended before the restart is not active. A
// later answer with no alerts replaces the file; a missing list of items
// and a truncated body leave it as it was.
#[test]
fn the_alert_file_is_written_read_at_start_and_replaced_only_by_an_answer_that_reads() {
    let folder = scratch("alerts-file").join("cache");
    let place = Place::new(46.97, -124.16);
    let file = folder.join("nws-alerts.json");
    let write = |answer: &str| {
        let nws = Nws::new(Box::new(scenario(&[(OCEAN_SHORES, answer)])));
        let disk = DiskCache::new(folder.clone(), nws.identity());
        let mut cache = MemoryCache::new();
        alerts_round(
            &nws,
            Some(&disk),
            &place,
            alerts_wall(),
            &mut cache,
            &AtomicBool::new(false),
        )
    };
    write("alerts/live/ocean-shores-several").unwrap();
    let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(written, expected("expected/alerts/cache/alerts-good.json"));

    let desk = serving(&[]);
    let mut restarted = refresh_for(&desk, Some(&folder));
    let later = time_of("2026-11-24T23:00:00Z");
    let load = restarted
        .settings_changed(ocean_shores_settings(), at(0))
        .unwrap();
    let round = restarted.finished(load.run_at(later), at(0));
    assert!(round.is_some());
    assert!(desk.asked().is_empty());
    assert_eq!(list_ids(&restarted), outcome_ids("ocean-shores-several"));
    let active = restarted.active_alerts(later);
    assert_eq!(active.len(), 4);
    assert!(active.iter().all(|a| a.title != "Coastal Flood Warning"));

    write("alerts/live/denver-none").unwrap();
    let written: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let none = std::fs::read_to_string(overlay("alerts/live/denver-none.json")).unwrap();
    assert_eq!(written["body"], none.as_str());
    assert_eq!(written["place"], "46.97,-124.16");
    let kept = std::fs::read(&file).unwrap();
    for broken in [
        "alerts/derived/features-missing",
        "alerts/derived/truncated",
    ] {
        assert_eq!(write(broken).unwrap_err().kind(), "data");
        assert_eq!(std::fs::read(&file).unwrap(), kept, "{broken}");
    }
}
