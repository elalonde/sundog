//! Tests of the alerts of a place whose forecast and alerts come from two
//! providers, or whose alerts come from none: the alert view of each
//! expected case, and rounds over recorded answers in which the forecast
//! of one provider and the alerts of the other are asked, fail and are
//! shown apart.

use super::no_alerts_tests::case_page;
use super::test_applet::new_applet;
use super::*;
use crate::config::PlaceEntry;
use crate::popup::Inputs;
use crate::provider::recorded::{DENVER, DENVER_ALERTS, LEADVILLE, TOO_MANY_WAIT};
use crate::provider::{Area, ProviderError, Providers, SOURCES};
use crate::refresh::Data;
use crate::refresh::tests::{at, drive};
use crate::test_inputs::{
    alert_source_cases, alert_source_of, alerts_of, page_inputs, panel_state,
};
use crate::test_places::{self, entry, settings_listing};
use crate::test_values::{Fields, error_of, time_of};
use crate::testing::{Scenario, dated, differences, recorded, scratch, to_json};

/// The provider that has alerts and a forecast for US places alone.
const US: &str = SOURCES[0];
/// The provider that has a forecast everywhere and no alerts.
pub(super) const OTHER: &str = SOURCES[1];

/// The recorded answer of one alert, a Freeze Warning, and of a 503 that
/// asks for a pause with `Retry-After`, and a request that never ends.
pub(super) const ONE_ALERT: &str = "alerts/live/dallas-one";
pub(super) const UNAVAILABLE: &str = "alerts/hand/unavailable-503";
const TIMEOUT: &str = "alerts/hand/timeout";

/// The wall clock of the applet in the rounds: the time of the answer
/// with one alert, while that alert is active.
fn alert_time() -> Time {
    Time::from_unix(dated(ONE_ALERT))
}

/// The request of the recorded forecast of Denver of the provider without
/// alerts, with that answer.
pub(super) fn other_forecast() -> (String, &'static str) {
    let file = "om/denver/forecast";
    (recorded(file).meta["url"].clone(), file)
}

// Each expected case of where the alerts come from sets the forecast
// provider of the place (or none), its area, the switch for the alerts of
// other providers, the alert answer and the last alert error. The alert
// source of the case names its provider, and the page has its alert block
// field by field, the mark of a place with no alerts among them; the panel
// marks the level of the first card, and its alert line is that of the
// case for every place that has an alert provider. With an alert error the
// block keeps its line and never shows the mark of a place with no alerts.
#[test]
fn each_case_has_the_alert_view_of_its_alert_provider() {
    crate::i18n::testing::english();
    let names = alert_source_cases();
    assert_eq!(names.len(), 17, "{names:?}");
    let (mut unsupported, mut errors) = (0, 0);
    for name in names {
        let (page, case) = case_page(&name);
        let input = &case["input"];
        let now = input.time("now");
        let alerts = alerts_of(input);
        assert_eq!(
            alert_source_of(input).provider,
            case["provider"].as_str(),
            "{name}"
        );
        let mut out = Vec::new();
        differences(&to_json(&page.alerts), &case["alerts"], "$", &mut out);
        assert!(out.is_empty(), "{name}: {out:?}");
        if error_of(&input["last_error"]).is_some() {
            assert!(page.alerts.error.is_some(), "{name}");
            assert!(page.alerts.unsupported.is_none(), "{name}");
            errors += 1;
        }

        let data = if input["place"].is_null() {
            Data::NoPlace
        } else {
            Data::Waiting
        };
        let state = |alerts| view::State {
            alerts,
            ..panel_state(data)
        };
        let shown = view::panel(&state(view::listed(alerts.as_ref())), now);
        let without = view::panel(&state(view::listed(None)), now);
        let level = shown.mark.as_ref().map(|m| m.level.name());
        assert_eq!(level, case["panel"]["mark_level"].as_str(), "{name}");
        // The panel's line of a place with no alerts is the panel's own
        // work; here the line is that of the alerts held.
        if page.alerts.unsupported.is_some() {
            unsupported += 1;
            continue;
        }
        let line = (shown.tooltip.len() > without.tooltip.len())
            .then(|| shown.tooltip.last().unwrap().as_str());
        assert_eq!(line, case["panel"]["tooltip_line"].as_str(), "{name}");
    }
    assert_eq!((unsupported, errors), (5, 3));
}

// With no forecast and the last round failed for want of a network, the
// one card of the page reads the message of this version, with no time,
// since there is no answer to date it from; with an alert request failed
// the same way and no alert list, the alert line has no time either.
#[test]
fn the_card_with_no_forecast_after_a_network_failure_has_no_time() {
    crate::i18n::testing::english();
    let zone = texts::place_zone(Some("America/Denver"), None);
    let page = popup::forecast_view(&Inputs {
        error: Some(&ProviderError::Network),
        alert_error: Some(&ProviderError::Network),
        zone: &zone,
        ..page_inputs(time_of("2026-11-24T20:40:00Z"))
    });
    assert_eq!(
        page.message.as_deref(),
        Some("Unable to reach the weather service")
    );
    assert_eq!(
        page.alerts.error.as_deref(),
        Some("Alerts could not be updated: Unable to reach the weather service")
    );
}

/// A transport over a scenario that the test keeps, to see which URLs
/// both providers asked, in order.
struct Shared(Arc<Scenario>);

impl crate::http::Transport for Shared {
    fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<crate::http::Response, crate::http::TransportError> {
        self.0.get(url, headers)
    }
}

/// A shared scenario whose answers all arrive at one time, as the real
/// transport stamps an answer with the clock when it arrives. A recorded
/// answer carries the time it was recorded, and the forecast of the
/// provider without alerts was recorded days after the alert answers; a
/// test whose later rounds rely on what an earlier round kept uses this
/// transport, since an answer stamped ahead of the clock is asked again.
struct ArrivingAt(Arc<Scenario>, Time);

impl crate::http::Transport for ArrivingAt {
    fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<crate::http::Response, crate::http::TransportError> {
        let mut response = self.0.get(url, headers)?;
        response.received_at = self.1;
        Ok(response)
    }
}

/// The applet over the recorded answers of `pairs`, with its cache files
/// in `folder` when one is given, at the time of the answer with one alert.
pub(super) fn applet_over(
    pairs: &[(&str, &str)],
    folder: Option<std::path::PathBuf>,
) -> (Sundog, Arc<Scenario>) {
    let scenario = Arc::new(Scenario::new(pairs));
    let providers = Providers::over(
        Box::new(Shared(scenario.clone())),
        Box::new(Shared(scenario.clone())),
    );
    (applet_with(providers, folder), scenario)
}

/// The applet of `applet_over` with no cache files, whose answers all
/// arrive at `arrival`.
fn applet_arriving_at(pairs: &[(&str, &str)], arrival: Time) -> (Sundog, Arc<Scenario>) {
    let scenario = Arc::new(Scenario::new(pairs));
    let providers = Providers::over(
        Box::new(ArrivingAt(scenario.clone(), arrival)),
        Box::new(ArrivingAt(scenario.clone(), arrival)),
    );
    (applet_with(providers, None), scenario)
}

fn applet_with(providers: Providers, folder: Option<std::path::PathBuf>) -> Sundog {
    let mut applet = new_applet(Refresh::with_providers(providers, folder));
    applet.wall = alert_time;
    applet
}

/// Settings with Denver current at `source` and `area`, any `others`
/// after it, and the switch for the alerts of other providers at `switch`.
pub(super) fn denver(
    source: Option<&str>,
    area: Area,
    switch: bool,
    others: Vec<PlaceEntry>,
) -> Settings {
    let mut places = vec![PlaceEntry {
        source: source.map(str::to_owned),
        area,
        ..test_places::denver()
    }];
    places.extend(others);
    Settings {
        alerts_with_other_sources: switch,
        ..settings_listing(places)
    }
}

/// The URLs asked since `from` requests.
fn asked_after(scenario: &Scenario, from: usize) -> Vec<String> {
    scenario.urls().split_off(from)
}

/// The names of the cache files in `folder`, sorted.
fn files_in(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

// Denver at the provider without alerts, inside the US area, with the
// switch on: the round asks that provider's forecast, then the alerts of
// the US provider, writes the US provider's alert file and shows the card
// of the Freeze Warning, with the US provider named as the source of the
// alerts and no mark of a place without alerts.
#[test]
fn a_us_place_of_the_other_provider_asks_its_forecast_then_the_us_alerts() {
    let folder = scratch("alert-source-round");
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, Some(folder.clone()));
    let wall = dated(ONE_ALERT);
    let load = applet
        .refresh
        .settings_changed(denver(Some(OTHER), Area::Inside, true, vec![]), at(0));
    drive(&mut applet.refresh, load, 0, wall);
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);
    assert!(applet.refresh.model().is_some());
    assert!(
        files_in(&folder).contains(&format!("{US}-alerts.json")),
        "{:?}",
        files_in(&folder)
    );
    assert_eq!(applet.refresh.alert_source().provider, Some(US));
    let page = applet.forecast_view();
    assert_eq!(page.alerts.cards.len(), 1);
    assert_eq!(page.alerts.cards[0].title, "Freeze Warning");
    assert!(page.alerts.unsupported.is_none() && page.alerts.error.is_none());
}

// The forecast of the other provider answers 503 with `Retry-After` 300 s
// after its date, and that answer comes 8 s after the round started: the
// round still asks the US alerts and holds them. With the interval of
// 5 minutes, the next interval comes while the wait still runs: its round
// asks the alerts alone and no forecast, and the count of failed rounds
// and the forecast's error stay as they were.
#[test]
fn a_pause_of_the_forecast_does_not_hold_back_the_alerts_of_another_provider() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), UNAVAILABLE),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(UNAVAILABLE);
    let refresh = &mut applet.refresh;
    let settings = Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, true, vec![])
    };
    let load = refresh.settings_changed(settings, at(0));
    let now = Time::from_unix(wall);
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    drive(refresh, alerts, 8, wall - 8);
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);
    assert_eq!(refresh.failures(), 1);
    assert!(matches!(
        refresh.error(),
        Some(ProviderError::Service { .. })
    ));
    assert_eq!(refresh.alerts().unwrap().alerts.len(), 1);

    let interval = 5 * 60;
    let schedule = |refresh: &Refresh| {
        let schedule = refresh.schedule();
        (schedule.state(), schedule.failures(), schedule.wait_until())
    };
    let before = schedule(refresh);
    let job = refresh.tick(at(interval));
    assert!(job.is_some());
    drive(refresh, job, interval, wall);
    assert_eq!(asked_after(&scenario, 2), [DENVER_ALERTS.0]);
    assert_eq!(refresh.failures(), 1);
    assert_eq!(
        schedule(refresh),
        before,
        "the round of the alerts alone moved the schedule"
    );
    assert!(matches!(
        refresh.error(),
        Some(ProviderError::Service { .. })
    ));
    assert!(refresh.alert_error().is_none());
}

// The same pause of the forecast, but the tick comes 15 s after the round
// started, while that round's alert request still runs, and the request
// ends at 20 s. The tick must keep the pause: the due time of the refresh
// is the round's start plus the interval of 5 minutes, and a poll then
// asks the alerts alone. Once the wait is over, the poll that starts the
// next round of the schedule ends the pause.
#[test]
fn a_tick_during_the_alert_request_of_a_round_keeps_the_pause() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), UNAVAILABLE),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(UNAVAILABLE);
    let refresh = &mut applet.refresh;
    let settings = Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, true, vec![])
    };
    let load = refresh.settings_changed(settings, at(0));
    let now = Time::from_unix(wall);
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    assert!(alerts.is_some(), "the round asks the alerts");
    assert!(refresh.tick(at(15)).is_none());
    drive(refresh, alerts, 20, wall - 20);
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);

    let interval = 5 * 60;
    assert_eq!(refresh.due(at(20)), Some(Duration::from_secs(interval)));
    let job = refresh.poll(at(interval));
    assert!(job.is_some(), "no round of the alerts alone");
    drive(refresh, job, interval, wall - interval as i64);
    assert_eq!(asked_after(&scenario, 2), [DENVER_ALERTS.0]);

    let end = refresh
        .schedule()
        .wait_until()
        .expect("the forecast's wait");
    assert!(end > Duration::from_secs(interval));
    assert!(refresh.poll(at(end.as_secs())).is_some());
    assert_eq!(refresh.pause(), crate::schedule::Pause::NoPause);
}

// The forecast of the other provider answers 429 with a wait of 600 s, 8 s
// after the round started with the switch on, and the round's alert
// request is held. While it is held, the switch goes off at 10 s, which
// abandons that request, and on again at 12 s. The forecast's wait already
// runs then, from the end of the forecast: once the held request ends at
// 20 s, whose answer belongs to the abandoned request and is not shown,
// the poll at its end starts a round of the alerts alone, which shows the
// Freeze Warning and asks no forecast, long before the wait ends at
// 608 s; the round's end leaves that wait as it was.
#[test]
fn the_switch_turned_off_and_on_during_the_alert_request_asks_the_alerts() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), TOO_MANY_WAIT),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(ONE_ALERT);
    let now = Time::from_unix(wall);
    let refresh = &mut applet.refresh;
    let switched = |switch| Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, switch, vec![])
    };
    let load = refresh.settings_changed(switched(true), at(0));
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let held = refresh.finished(round.unwrap().run_at(now), at(8));
    assert!(held.is_some(), "the round asks the alerts");
    let wait_end = Some(Duration::from_secs(608));
    assert_eq!(refresh.schedule().wait_until(), wait_end);

    assert!(refresh.settings_changed(switched(false), at(10)).is_none());
    assert!(refresh.settings_changed(switched(true), at(12)).is_none());
    assert_eq!(
        refresh.pause(),
        crate::schedule::Pause::Paused(Duration::from_secs(12))
    );

    let job = refresh.finished(held.unwrap().run_at(now), at(20));
    assert!(job.is_some(), "no round of the alerts alone");
    assert!(refresh.alerts().is_none(), "the abandoned answer was kept");
    let asked = scenario.urls().len();
    assert_eq!(drive(refresh, job, 20, wall - 20), 1);
    assert!(!asked_after(&scenario, asked).contains(&forecast.0));
    assert_eq!(refresh.alerts().unwrap().alerts.len(), 1);
    assert_eq!(refresh.schedule().wait_until(), wait_end);
    assert_eq!(refresh.failures(), 1);
}

// The forecast of the other provider and the US alerts both answer 503
// with `Retry-After` 300 s after their date, and both answers come 8 s
// after the round started, so both waits end at 308 s. The round of the
// alerts alone that comes due at 300 s, with the interval of 5 minutes,
// makes no request while the wait of the alert error runs, and moves on
// to the next interval: after each poll from 8 s on, the due time of the
// refresh is later than now, until the round of the schedule starts at
// 308 s.
#[test]
fn the_wait_of_an_alert_error_leaves_no_due_time_in_the_past() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), UNAVAILABLE),
        (DENVER_ALERTS.0, UNAVAILABLE),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(UNAVAILABLE);
    let refresh = &mut applet.refresh;
    let settings = Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, true, vec![])
    };
    let load = refresh.settings_changed(settings, at(0));
    let now = Time::from_unix(wall);
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    assert!(
        refresh
            .finished(alerts.unwrap().run_at(now), at(8))
            .is_none()
    );
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);
    assert!(refresh.alert_error().is_some());

    for second in 8..308 {
        assert!(refresh.poll(at(second)).is_none(), "a job at {second} s");
        let due = refresh.due(at(second)).expect("a round is due");
        assert!(
            due > Duration::from_secs(second),
            "due at {due:?} after a poll at {second} s"
        );
    }
    let job = refresh.poll(at(308)).expect("the round of the schedule");
    let _ = job.run_at(now);
    assert_eq!(asked_after(&scenario, 2), [forecast.0.as_str()]);
}

// After a round that showed the Freeze Warning, the alert request of the
// next round times out: the card stays, the alert line says that the
// alerts could not be updated, the page never shows the mark of a place
// without alerts, and no request goes to the other provider in place of
// the alerts.
#[test]
fn a_timeout_of_the_alerts_keeps_the_card_and_shows_the_line() {
    crate::i18n::testing::english();
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, TIMEOUT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(ONE_ALERT);
    let refresh = &mut applet.refresh;
    let load = refresh.settings_changed(denver(Some(OTHER), Area::Inside, true, vec![]), at(0));
    let round = refresh.finished(load.unwrap().run_at(alert_time()), at(0));
    let list = crate::provider::sample_alerts_v02(&format!("{ONE_ALERT}.json"), alert_time());
    refresh.hold_alerts(Some(list), None);
    drive(refresh, round, 0, wall);
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);
    assert!(matches!(
        refresh.alert_error(),
        Some(ProviderError::Network)
    ));
    let page = applet.forecast_view();
    assert_eq!(page.alerts.cards.len(), 1);
    let line = page.alerts.error.unwrap();
    assert!(
        line.starts_with("Alerts could not be updated: Unable to reach the weather service since "),
        "{line}"
    );
    assert!(page.alerts.unsupported.is_none());
    assert_eq!(applet.refresh.alert_source().provider, Some(US));
}

// The same timeout with no alert list held and the Esperanto test catalog
// chosen: the alert line names the error in Esperanto, while the line that
// the applet logs for the failure stays the English line that the
// maintainer and the checks read, and no logged line holds the Esperanto
// text of the error.
#[test]
fn the_log_line_of_a_network_failure_stays_english_in_another_language() {
    crate::i18n::testing::esperanto();
    let translated = crate::view::error_message(&ProviderError::Network);
    assert_eq!(translated, "Ne eblas atingi la veterservon");
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, TIMEOUT),
    ];
    let (mut applet, _scenario) = applet_over(&pairs, None);
    let wall = dated(ONE_ALERT);
    let refresh = &mut applet.refresh;
    let load = refresh.settings_changed(denver(Some(OTHER), Area::Inside, true, vec![]), at(0));
    let round = refresh.finished(load.unwrap().run_at(alert_time()), at(0));
    crate::take_logged();
    drive(refresh, round, 0, wall);
    let logged = crate::take_logged();
    assert!(
        logged.iter().any(|line| line == "alerts failed: network"),
        "{logged:?}"
    );
    assert!(
        !logged.iter().any(|line| line.contains(&translated)),
        "{logged:?}"
    );
    let line = applet.forecast_view().alerts.error.unwrap();
    assert!(line.contains(&translated), "{line}");
}

// With the card shown, the switch turned off drops the alert list at once,
// before any round, and the page shows the mark of a place without alerts;
// the rounds after it ask no alerts. The switch turned on starts a round at
// once, which asks the alerts alone, since the forecast is still fresh, and
// the card is back. The rounds come every five minutes, so that the
// forecast that arrived in the first round outlasts the two after it.
#[test]
fn the_switch_drops_the_alerts_at_once_and_asks_them_at_once() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_arriving_at(&pairs, alert_time());
    let wall = dated(ONE_ALERT);
    let on = Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, true, vec![])
    };
    let off = Settings {
        alerts_with_other_sources: false,
        ..on.clone()
    };
    let load = applet.refresh.settings_changed(on.clone(), at(0));
    drive(&mut applet.refresh, load, 0, wall);
    assert_eq!(applet.forecast_view().alerts.cards.len(), 1);

    let job = applet.refresh.settings_changed(off, at(10));
    assert!(job.is_none());
    assert!(applet.refresh.alerts().is_none());
    let page = applet.forecast_view();
    assert!(!page.alerts.shown && page.alerts.unsupported.is_some());
    assert_eq!(applet.refresh.alert_source().provider, None);
    for second in [300, 600] {
        let job = applet.refresh.tick(at(second));
        drive(&mut applet.refresh, job, second, wall);
    }
    assert_eq!(asked_after(&scenario, 2), Vec::<String>::new());

    let job = applet.refresh.settings_changed(on, at(610));
    assert!(job.is_some());
    drive(&mut applet.refresh, job, 610, wall);
    assert_eq!(asked_after(&scenario, 2), [DENVER_ALERTS.0]);
    assert_eq!(applet.forecast_view().alerts.cards.len(), 1);
}

// The panel of the applet as the switch moves Denver, at the provider
// without alerts, in and out of getting the US alerts. With the switch on,
// the Freeze Warning gives the blinking badge and the last line of the
// tooltip. With the switch off, the tooltip ends with the line that the
// forecast provider has no alerts, and the icon has no badge and does not
// blink, even with the alerts of before held again. With the switch on
// again the badge and the alert's title are back.
#[test]
fn the_panel_of_a_place_without_alerts_ends_with_the_line_and_never_blinks() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, _) = applet_over(&pairs, None);
    let wall = dated(ONE_ALERT);
    let now = alert_time();
    let on = denver(Some(OTHER), Area::Inside, true, vec![]);
    let off = Settings {
        alerts_with_other_sources: false,
        ..on.clone()
    };
    let load = applet.refresh.settings_changed(on.clone(), at(0));
    drive(&mut applet.refresh, load, 0, wall);
    let shown = applet.panel_view(now);
    assert_eq!(shown.tooltip.last().unwrap(), "Freeze Warning");
    assert_eq!(applet.mark_frames(now), Some(Frames::Blink));
    let forecast_part = shown.tooltip[..shown.tooltip.len() - 1].to_vec();

    applet.refresh.settings_changed(off, at(10));
    let line = crate::provider::unsupported_line(OTHER);
    let shown = applet.panel_view(now);
    assert!(shown.mark.is_none());
    assert_eq!(applet.mark_frames(now), None);
    assert_eq!(shown.tooltip[..shown.tooltip.len() - 1], forecast_part[..]);
    assert_eq!(shown.tooltip.last(), Some(&line));

    let alerts = crate::provider::sample_alerts_v02(&format!("{ONE_ALERT}.json"), now);
    applet.refresh.hold_alerts(Some(alerts), None);
    let shown = applet.panel_view(now);
    assert!(shown.mark.is_none());
    assert_eq!(applet.mark_frames(now), None);
    assert_eq!(shown.tooltip.last(), Some(&line));

    let job = applet.refresh.settings_changed(on, at(20));
    drive(&mut applet.refresh, job, 20, wall);
    let shown = applet.panel_view(now);
    assert!(shown.mark.is_some());
    assert_eq!(shown.tooltip.last().unwrap(), "Freeze Warning");
}

/// What the panel and the popup of `applet` show of the alerts at `now`:
/// whether the icon has a mark, the line of the alerts that ends the
/// tooltip (the title of an alert, or the line of a place without
/// alerts), and of the popup's alert block whether it shows, its number of
/// cards, whether it has an error line and whether it has the statement of
/// a place without alerts.
fn alert_views(applet: &Sundog, now: Time) -> (bool, Option<String>, bool, usize, bool, bool) {
    let panel = applet.panel_view(now);
    let without = crate::provider::unsupported_line(OTHER);
    let line = panel
        .tooltip
        .last()
        .filter(|l| *l == "Freeze Warning" || **l == without)
        .cloned();
    let page = applet.forecast_view().alerts;
    let mark = panel.mark.is_some();
    assert_eq!(applet.mark_frames(now).is_some(), mark);
    (
        mark,
        line,
        page.shown,
        page.cards.len(),
        page.error.is_some(),
        page.unsupported.is_some(),
    )
}

// The panel and the popup read the one state of the alerts. Denver with no
// forecast goes through each state: no place; the default with the area
// not known; the provider without alerts; the US service before any alert
// answer; a list with one active alert; that list after a failed request;
// and a failed request with no list. Only a list gives the badge and the
// alert's title, and the card in the popup; a failed request adds the
// error line, alone with no list; only the place without alerts ends its
// tooltip with its line and has the popup's statement; the other states
// show nothing of the alerts.
#[test]
fn each_state_of_the_alerts_has_its_panel_and_its_popup() {
    let (mut applet, _) = applet_over(&[], None);
    let now = alert_time();
    let line = Some(crate::provider::unsupported_line(OTHER));
    let title = Some("Freeze Warning".to_owned());
    let list = || crate::provider::sample_alerts_v02(&format!("{ONE_ALERT}.json"), now);
    let nothing = (false, None, false, 0, false, false);
    assert_eq!(alert_views(&applet, now), nothing, "no place");

    let _ = applet
        .refresh
        .settings_changed(denver(None, Area::Unknown, false, vec![]), at(0));
    assert_eq!(alert_views(&applet, now), nothing, "no alert provider");

    let _ = applet
        .refresh
        .settings_changed(denver(Some(OTHER), Area::Inside, false, vec![]), at(1));
    let unsupported = (false, line.clone(), false, 0, false, true);
    assert_eq!(alert_views(&applet, now), unsupported, "not supported");

    let _ = applet
        .refresh
        .settings_changed(denver(None, Area::Inside, false, vec![]), at(2));
    assert_eq!(alert_views(&applet, now), nothing, "not asked");

    applet.refresh.hold_alerts(Some(list()), None);
    let listed = (true, title.clone(), true, 1, false, false);
    assert_eq!(alert_views(&applet, now), listed, "listed");

    applet
        .refresh
        .hold_alerts(None, Some(ProviderError::Network));
    let failed = (true, title, true, 1, true, false);
    assert_eq!(alert_views(&applet, now), failed, "failed with a list");

    let _ = applet
        .refresh
        .settings_changed(denver(None, Area::Outside, false, vec![]), at(3));
    let _ = applet
        .refresh
        .settings_changed(denver(None, Area::Inside, false, vec![]), at(4));
    applet
        .refresh
        .hold_alerts(None, Some(ProviderError::Network));
    let alone = (false, None, true, 0, true, false);
    assert_eq!(alert_views(&applet, now), alone, "failed with no list");
}

// Denver at the other provider with its area not known and the switch on:
// the round checks the area first, whose answer says inside, and asks the
// alerts of the US provider in the same round, after the forecast; no
// second round is queued.
#[test]
fn an_area_answer_inside_asks_the_alerts_in_its_own_round() {
    let forecast = other_forecast();
    let points = DENVER[0];
    let pairs = [
        points,
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, ONE_ALERT),
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let wall = dated(ONE_ALERT);
    let refresh = &mut applet.refresh;
    let load = refresh.settings_changed(denver(Some(OTHER), Area::Unknown, true, vec![]), at(0));
    let jobs = drive(refresh, load, 0, wall);
    assert_eq!(
        scenario.urls(),
        [points.0, forecast.0.as_str(), DENVER_ALERTS.0]
    );
    assert_eq!(jobs, 3);
    assert!(refresh.poll(at(1)).is_none());
    assert_eq!(refresh.alert_source().provider, Some(US));
}

// Denver at the other provider, inside, with the switch off, and Leadville
// at the default with its area not known. The switch turned on while the
// round's forecast is asked queues a round; the round asks the alerts after
// its forecast, and at the end of that alert request the queued round
// starts at once, before the check of Leadville's area, which comes last.
#[test]
fn the_checks_of_other_places_come_after_the_alerts_and_a_queued_round() {
    let forecast = other_forecast();
    let leadville = LEADVILLE[0];
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, ONE_ALERT),
        leadville,
    ];
    let (mut applet, scenario) = applet_arriving_at(&pairs, alert_time());
    let wall = dated(ONE_ALERT);
    let refresh = &mut applet.refresh;
    let off = denver(
        Some(OTHER),
        Area::Inside,
        false,
        vec![test_places::leadville()],
    );
    let on = Settings {
        alerts_with_other_sources: true,
        ..off.clone()
    };
    let load = refresh.settings_changed(off, at(0));
    let round = refresh.finished(load.unwrap().run_at(alert_time()), at(0));
    let done = round.unwrap().run_at(alert_time());
    assert!(refresh.settings_changed(on, at(0)).is_none());
    let alerts = refresh.finished(done, at(0)).unwrap();
    assert!(format!("{alerts:?}").contains("Alerts"), "{alerts:?}");
    let next = refresh
        .finished(alerts.run_at(alert_time()), at(0))
        .unwrap();
    assert!(format!("{next:?}").contains("Round"), "{next:?}");
    drive(refresh, Some(next), 0, wall);
    assert_eq!(
        scenario.urls(),
        [forecast.0.as_str(), DENVER_ALERTS.0, leadville.0]
    );
}

// Denver is current at the provider without alerts and gets the US alerts;
// Leadville and Boulder are at the default and their areas are not known.
// Denver's forecast answers 503 with a pause, which holds back no area
// check, so the end of the round starts the check of Leadville. That check
// is still running when the round of the alerts alone comes due one
// interval later: the round abandons it, and its answer, when it comes,
// writes no area. After that round the check of Leadville starts again;
// when it is lost, the check of Boulder follows.
#[test]
fn a_round_of_the_alerts_alone_abandons_a_check_and_a_lost_check_goes_on() {
    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), UNAVAILABLE),
        (DENVER_ALERTS.0, ONE_ALERT),
        LEADVILLE[0],
    ];
    let (mut applet, scenario) = applet_over(&pairs, None);
    let now = Time::from_unix(dated(UNAVAILABLE));
    let refresh = &mut applet.refresh;
    let others = vec![test_places::leadville(), entry("Boulder", 40.01, -105.27)];
    let settings = Settings {
        refresh_minutes: 5,
        ..denver(Some(OTHER), Area::Inside, true, others)
    };
    let load = refresh.settings_changed(settings, at(0));
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    let check = refresh.finished(alerts.unwrap().run_at(now), at(8));
    let check = check.expect("the check of Leadville");
    assert!(format!("{check:?}").contains("Check"), "{check:?}");
    assert_eq!(scenario.urls(), [forecast.0.as_str(), DENVER_ALERTS.0]);
    let _ = refresh.take_writes();

    let alone = refresh
        .tick(at(300))
        .expect("the round of the alerts alone");
    assert!(format!("{alone:?}").contains("Alerts"), "{alone:?}");
    let answer = check.run_at(now);
    assert_eq!(asked_after(&scenario, 2), [LEADVILLE[0].0]);
    assert!(refresh.finished(answer, at(301)).is_none());
    assert!(refresh.take_writes().is_empty());

    let again = refresh.finished(alone.run_at(now), at(302));
    let again = again.expect("the check of Leadville again");
    assert!(format!("{again:?}").contains("Check"), "{again:?}");
    assert!(format!("{again:?}").contains("39.25"), "{again:?}");
    let next = refresh.lost(again.id(), at(303));
    let next = next.expect("the check of Boulder");
    assert!(format!("{next:?}").contains("Check"), "{next:?}");
    assert!(format!("{next:?}").contains("40.01"), "{next:?}");
    assert!(refresh.take_writes().is_empty());
}

// The start from the disk. A round of Denver at the US provider leaves its
// files, among them its point answer and its alert file. Denver then at
// the other provider with the switch on: the start removes the point
// answer, keeps the alert file and reads the alerts from it; after a round
// a second start uses both the other provider's forecast file and that
// alert file, with no request. With the switch off, the start does not
// read the alert file and removes it. Every step runs a minute after the
// date of the other provider's forecast, since a start drops a file
// dated later than now. The alert answer is one recorded the day before
// that forecast, because a start also drops an alert file older than a
// week.
#[test]
fn the_start_keeps_the_alert_file_only_while_the_place_gets_those_alerts() {
    const RECENT_ALERT: &str = "alerts/hand/dallas-one-recent";
    let folder = scratch("alert-source-start");
    let mut pairs: Vec<(&str, &str)> = DENVER.to_vec();
    pairs.push((DENVER_ALERTS.0, RECENT_ALERT));
    let (mut applet, _) = applet_over(&pairs, Some(folder.clone()));
    let wall = dated(other_forecast().1) + 60;
    let now = Time::from_unix(wall);
    let us = denver(Some(US), Area::Inside, true, vec![]);
    let load = applet.refresh.settings_changed(us, at(0));
    drive(&mut applet.refresh, load, 0, wall);
    let points = format!("{US}-points.json");
    let alert_file = format!("{US}-alerts.json");
    let forecast_file = format!("{OTHER}-forecast.json");
    assert!(
        files_in(&folder).contains(&points),
        "{:?}",
        files_in(&folder)
    );

    let forecast = other_forecast();
    let pairs = [
        (forecast.0.as_str(), forecast.1),
        (DENVER_ALERTS.0, RECENT_ALERT),
    ];
    let other = denver(Some(OTHER), Area::Inside, true, vec![]);
    let (mut applet, _) = applet_over(&pairs, Some(folder.clone()));
    let load = applet.refresh.settings_changed(other.clone(), at(0));
    let round = applet.refresh.finished(load.unwrap().run_at(now), at(0));
    let files = files_in(&folder);
    assert!(
        !files.contains(&points) && files.contains(&alert_file),
        "{files:?}"
    );
    assert!(applet.refresh.alerts().is_some());
    drive(&mut applet.refresh, round, 0, wall);

    let (mut applet, scenario) = applet_over(&pairs, Some(folder.clone()));
    let load = applet.refresh.settings_changed(other.clone(), at(0));
    let _ = applet.refresh.finished(load.unwrap().run_at(now), at(0));
    assert!(applet.refresh.model().is_some(), "{:?}", files_in(&folder));
    assert!(applet.refresh.alerts().is_some());
    assert!(scenario.urls().is_empty());
    let files = files_in(&folder);
    assert!(
        files.contains(&forecast_file) && files.contains(&alert_file),
        "{files:?}"
    );

    let (mut applet, _) = applet_over(&pairs, Some(folder.clone()));
    let off = Settings {
        alerts_with_other_sources: false,
        ..other
    };
    let load = applet.refresh.settings_changed(off, at(0));
    let _ = applet.refresh.finished(load.unwrap().run_at(now), at(0));
    assert!(applet.refresh.model().is_some() && applet.refresh.alerts().is_none());
    let files = files_in(&folder);
    assert!(
        files.contains(&forecast_file) && !files.contains(&alert_file),
        "{files:?}"
    );
}
