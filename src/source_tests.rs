//! Tests of the source and the area of each place: how the list keeps
//! them on disk, which provider they give the current place, when the
//! area of a place is asked, and how a change of the provider starts the
//! refresh over.
//!
//! The source of a place is the provider chosen for it, or none for the
//! default; the area says whether the US service covers the place, by the
//! answer of its point request. The default gives the US service inside
//! that area, the other provider outside it, and no provider while the area is
//! not known.
//!
//! These tests sit inside the refresh so that they can see which job it
//! hands out and which one it abandons.

use super::tests::at;
use super::*;
use crate::config::{CurrentWrite, Folder, Key};
use crate::http::{Response, Transport, TransportError};
use crate::provider::SOURCES;
use crate::provider::recorded::{
    ALERT_FILE, ALERTS_ONE, DENVER, DENVER_ALERTS, Desk, LEADVILLE, LONDON_POINTS, NOT_FOUND_404,
    OTHER_DENVER, OTHER_LONDON, OTHER_TOO_MANY_WAIT, OUTSIDE_404, POINT_FILE, POINTS, TIMEOUT,
    TOO_MANY_WAIT, UNAVAILABLE, UNAVAILABLE_PAUSE, denver_now,
};
use crate::test_inputs::source_case;
use crate::test_places::{list_value, settings_listing, start_of};
use crate::test_values::Fields;
use crate::testing::{Scenario, assert_matches_expected, dated, names_in, recorded, scratch};
use serde_json::{Value, json};

/// The sequences of the expected source files.
const SEQUENCES: [&str; 6] = [
    "from-0.2-config",
    "area-answers",
    "choose-source",
    "new-places",
    "hand-edited",
    "broken-area",
];

/// The folder where a write under the config root `root` puts the keys of
/// the applet.
fn key_folder(root: &std::path::Path) -> std::path::PathBuf {
    root.join("cosmic").join(crate::applet::APP_ID).join("v1")
}

/// The state that the expected files give after a step: the list as
/// shown, the source of new places, the provider of the current place and
/// the places whose area the next round asks.
fn state_value(settings: &Settings) -> Value {
    json!({
        "places": list_value(&places::my_places(settings)),
        "new_place_source": settings.new_place_source,
        "provider": places::provider(settings),
        "area_asks": places::area_asks(settings),
    })
}

fn expected_state(after: &Value) -> Value {
    json!({
        "places": after["places"],
        "new_place_source": after["new_place_source"],
        "provider": after["provider"],
        "area_asks": after["area_asks"],
    })
}

/// The identity text of a source as the actions take it.
fn source_of(value: &Value) -> Option<&'static str> {
    value.as_str().map(|text| {
        crate::provider::SOURCES
            .into_iter()
            .find(|s| *s == text)
            .unwrap_or_else(|| panic!("no source {text}"))
    })
}

// Each sequence from the files of its start: the entries of the `places`
// file with their source and area (none for a broken file, with one log
// line), and then the list shown, the source of new places, the provider
// of the current place and the places whose area is still to be asked.
// A file of 0.2 has every place at the default; a source that names no
// provider, or the US service for a place outside its area, reads as the
// default.
#[test]
fn each_source_sequence_reads_its_files() {
    for name in SEQUENCES {
        let case = source_case(name);
        let (settings, problems) = start_of("refresh-read", name, &case["start"]);
        let broken = problems.iter().any(|p| p.starts_with("setting places:"));
        if case["read"].is_null() {
            assert!(settings.places.is_empty(), "{name}");
            assert!(broken, "{name}: {problems:?}");
        } else {
            assert!(!broken, "{name}: {problems:?}");
            assert_matches_expected(&list_value(&settings.places), &case["read"]);
        }
        assert_matches_expected(&state_value(&settings), &expected_state(&case["initial"]));
    }
}

// The choice for new places reads from `None`, from `Some(...)` and from
// the bare quoted text that a hand edit writes. A missing file is the
// default with no log line; a broken text, or one that names no provider,
// is the default with one.
#[test]
fn the_source_of_new_places_reads_each_way_it_can_be_written() {
    let first = SOURCES[0];
    let cases: [(Option<String>, Option<&str>, bool); 6] = [
        (Some("None".to_owned()), None, false),
        (Some(format!("Some(\"{first}\")")), Some(first), false),
        (Some(format!("\"{first}\"")), Some(first), false),
        (None, None, false),
        (Some("Some(5)".to_owned()), None, true),
        (Some("Some(\"metno\")".to_owned()), None, true),
    ];
    for (text, want, logged) in cases {
        let folder = scratch("sources-new-place-source");
        if let Some(text) = &text {
            std::fs::write(folder.join("new_place_source"), text).unwrap();
        }
        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings.new_place_source.as_deref(), want, "{text:?}");
        let said = problems
            .iter()
            .any(|p| p.starts_with("setting new_place_source:"));
        assert_eq!(said, logged, "{text:?}: {problems:?}");
    }
}

// A `places` file whose entry has a source that names no provider is read
// twice, as at start, and again as after a change that the watcher sees:
// the source is dropped each time, but the line that says so is logged
// once. A file that drops another source, here the US service outside its
// area, logs its own line once too.
#[test]
fn a_dropped_source_is_logged_once_per_value() {
    let folder = scratch("sources-dropped-once");
    let dropped_lines = |list: &[PlaceEntry]| {
        std::fs::write(folder.join("places"), ron::to_string(list).unwrap()).unwrap();
        let _ = crate::take_logged();
        for _ in 0..3 {
            let (settings, _) = Settings::read(&folder);
            assert_eq!(settings.places[0].source, None);
        }
        crate::take_logged()
            .into_iter()
            .filter(|line| line.starts_with("setting places:"))
            .count()
    };
    let ouray = |source: &str, area| entry("Ouray, CO", 38.02, -107.67, Some(source), area);
    assert_eq!(dropped_lines(&[ouray("metno", Area::Unknown)]), 1);
    assert_eq!(dropped_lines(&[ouray(SOURCES[0], Area::Outside)]), 1);
}

/// A place as 0.2 kept it, with no source and no area, to write a list as
/// 0.2 wrote it.
#[derive(serde::Serialize, serde::Deserialize)]
struct OldEntry {
    name: Option<String>,
    latitude: f64,
    longitude: f64,
}

// A list whose places are all at the default source with no known area is
// written byte for byte as 0.2 wrote the same list through the same
// config writer, so that 0.2 still reads it; the keys go to the folder of
// version 1. The lists are those of the 0.2 file of the sources and of
// the three places of My places.
#[test]
fn a_list_at_the_default_is_written_as_before() {
    use cosmic::cosmic_config::ConfigSet;
    let texts = [
        source_case("from-0.2-config")["start"]["places_file"].clone(),
        crate::testing::v02::expected("expected/settings/places/three-places.json")["start"]
            ["places_file"]
            .clone(),
    ];
    for text in texts {
        let text = text.as_str().unwrap().to_owned();
        let list: Vec<PlaceEntry> = ron::from_str(&text).unwrap();
        let old: Vec<OldEntry> = ron::from_str(&text).unwrap();
        let root = scratch("sources-default-bytes");
        PlacesWrite {
            places: Some(list),
            current: CurrentWrite::Kept,
        }
        .run(&Folder::Root(root.clone()));
        let written = std::fs::read(key_folder(&root).join("places")).unwrap();

        let old_root = scratch("sources-default-bytes-0.2");
        let config = cosmic::cosmic_config::Config::with_custom_path(
            crate::applet::APP_ID,
            1,
            old_root.clone(),
        )
        .unwrap();
        config.set("places", &old).unwrap();
        let before = std::fs::read(key_folder(&old_root).join("places")).unwrap();
        assert_eq!(
            String::from_utf8(written).unwrap(),
            String::from_utf8(before).unwrap()
        );
    }
}

/// A transport that panics on every request: the steps of the sequences
/// run no job, so a request would mean that one ran.
fn no_requests() -> Providers {
    Providers::over(Box::new(Scenario::new(&[])), Box::new(Scenario::new(&[])))
}

/// The index of the provider with identity `identity` among `providers`.
fn index_of(providers: &Providers, identity: Option<&str>) -> Option<usize> {
    let identity = identity?;
    providers
        .all()
        .iter()
        .position(|p| p.identity() == identity)
}

/// The place text of the entry at `index` of the list shown.
fn text_at(settings: &Settings, index: usize) -> String {
    places::my_places(settings)[index].place().unwrap().text
}

/// What an action of a step does, as the settings page gives it.
fn action_of(settings: &Settings, step: &Value) -> places::Action {
    let arg = &step["arg"];
    let index = || arg.as_u64().unwrap() as usize;
    match step.text("action") {
        "set_source" => {
            places::Action::SetSource(arg[0].as_u64().unwrap() as usize, source_of(&arg[1]))
        }
        "set_new_place_source" => places::Action::SetNewPlaceSource(source_of(arg)),
        "add_result" => places::Action::Add(PlaceEntry {
            name: Some(arg.text("label").to_owned()),
            latitude: arg.number("latitude"),
            longitude: arg.number("longitude"),
            ..PlaceEntry::default()
        }),
        "add_typed" => {
            let typed = arg.as_str().unwrap();
            let (latitude, longitude) = typed.split_once(", ").unwrap();
            places::Action::Add(PlaceEntry {
                name: None,
                latitude: latitude.parse().unwrap(),
                longitude: longitude.parse().unwrap(),
                ..PlaceEntry::default()
            })
        }
        "choose" => places::Action::Choose(index()),
        "remove" => places::Action::Remove(index()),
        other => panic!("{other} is no action on the list: {settings:?}"),
    }
}

// Each step of each sequence, from the files of its start, with a round
// of the current place running: the keys that the step writes, and the
// files read back after it (the list with each source and area that is
// not at its default); then the list, the source of new places, the
// provider of the current place and the places whose area is still to be
// asked. A step that changes the place or the provider of the current
// place abandons the running round and starts one of the new provider
// with the memory cache emptied and no model or error shown; any other
// step starts none. An answer of the area gives a change of provider only
// when the place had one before: the first answer for a place at the
// default only gives it one. An answer `outside` for a place at the US
// service sets it to the default in the same write.
#[test]
fn each_source_step_writes_its_keys_and_changes_the_provider() {
    for name in SEQUENCES {
        let case = source_case(name);
        let (start, _) = start_of("refresh-steps", name, &case["start"]);
        let root = scratch(&format!("sources-steps-{name}"));
        let folder = Folder::Root(root.clone());
        let files = key_folder(&root);
        let mut refresh = Refresh::with_providers(no_requests(), None);
        if let Some(load) = refresh.settings_changed(start.clone(), at(0)) {
            // The load reads no file, since there is no cache folder, and
            // the round it leads to is left running.
            let next = refresh.finished(load.run_at(denver_now()), at(0));
            assert!(
                next.is_some_and(|job| matches!(job.work, Work::Round)),
                "{name}"
            );
        }
        let mut settings = start;
        for (index, step) in case.list("steps").iter().enumerate() {
            let label = format!("{name} step {index} {} {}", step["action"], step["arg"]);
            if files.exists() {
                std::fs::remove_dir_all(&files).unwrap();
            }
            let place_before = settings.place().map(|p| p.text);
            let running = refresh.slot.abandon().cloned();
            let (keys, provider_changed, restarted) = if step["action"] == "area" {
                // An answer of the area reaches the refresh, which keeps it
                // with the place and hands the change of the list to the
                // applet to write.
                let text = text_at(&settings, step["arg"][0].as_u64().unwrap() as usize);
                let changed = match step["arg"][1].as_str().unwrap() {
                    "inside" => refresh.answer_area(&text, Area::Inside, at(0)),
                    "outside" => refresh.answer_area(&text, Area::Outside, at(0)),
                    _ => false,
                };
                let writes = refresh.take_writes();
                assert!(writes.len() <= 1, "{label}");
                let keys = writes.first().map(PlacesWrite::keys).unwrap_or_default();
                for write in &writes {
                    write.run(&folder);
                }
                settings = refresh.settings().unwrap().clone();
                (keys, changed, false)
            } else {
                let before = places::provider(&settings);
                let (keys, changed) = match places::act(&settings, action_of(&settings, step)) {
                    places::Outcome::Write(write) => {
                        write.run(&folder);
                        (write.keys(), write.applied_to(&settings))
                    }
                    places::Outcome::Key(write) => {
                        write.run(&folder);
                        (vec![write.key()], write.applied_to(&settings))
                    }
                    places::Outcome::Nothing | places::Outcome::Full => {
                        (Vec::new(), settings.clone())
                    }
                };
                settings = changed;
                let place_changed = settings.place().map(|p| p.text) != place_before;
                let provider_changed =
                    !place_changed && before.is_some() && places::provider(&settings) != before;
                let job = refresh.settings_changed(settings.clone(), at(1));
                if let Some(job) = &job {
                    // The new round is that of the provider the place has
                    // now, with nothing of the old one.
                    let want = index_of(&refresh.providers, step["after"]["provider"].as_str());
                    assert_eq!(job.provider, want, "{label}");
                    assert!(job.cache.get(POINTS).is_none(), "{label}");
                    assert!(refresh.model().is_none(), "{label}");
                    assert!(refresh.error().is_none(), "{label}");
                }
                (keys, provider_changed, job.is_some())
            };
            let names: Vec<&str> = keys.iter().map(|key| key.name()).collect();
            assert_eq!(json!(names), step["written"], "{label}");
            let place_changed = settings.place().map(|p| p.text) != place_before;
            assert_eq!(json!(place_changed), step["place_changed"], "{label}");
            assert_eq!(json!(provider_changed), step["provider_changed"], "{label}");
            if step["action"] != "area" {
                assert_eq!(restarted, place_changed || provider_changed, "{label}");
                if let Some(abandoned) = running {
                    assert_eq!(abandoned.is_set(), restarted, "{label}");
                }
            }
            let after = &step["after"];
            assert_matches_expected(&state_value(&settings), &expected_state(after));
            let shown = refresh.current_provider();
            assert_eq!(
                shown,
                index_of(&refresh.providers, after["provider"].as_str()),
                "{label}"
            );

            // The files written hold the state after the step.
            let read = Settings::read(&files).0;
            if keys.contains(&Key::Places) {
                assert_matches_expected(&list_value(&read.places), &after["places"]);
            }
            if keys.contains(&Key::NewPlaceSource) {
                assert_eq!(
                    json!(read.new_place_source),
                    after["new_place_source"],
                    "{label}"
                );
            }
            if keys.contains(&Key::Latitude) {
                assert_eq!(
                    read.place().map(|p| p.text),
                    settings.place().map(|p| p.text),
                    "{label}"
                );
            }
        }
    }
}

/// A refresh over the recorded answers of `pairs`, with the cache files
/// in `folder` when one is given.
fn refresh_over(
    pairs: &[(&str, &str)],
    folder: Option<std::path::PathBuf>,
) -> (Refresh, Arc<Scenario>) {
    let scenario = Arc::new(Scenario::new(pairs));
    let providers = Providers::over(Box::new(scenario.clone()), Box::new(scenario.clone()));
    (Refresh::with_providers(providers, folder), scenario)
}

/// The identity text of the provider that places outside the US
/// service's area get, as the settings name it.
const OTHER: &str = crate::provider::SOURCES[1];

/// The request of a recorded answer of the other provider, with that
/// answer.
fn other_answer(file: &'static str) -> (String, &'static str) {
    (recorded(file).meta["url"].clone(), file)
}

fn entry(
    name: &str,
    latitude: f64,
    longitude: f64,
    source: Option<&str>,
    area: Area,
) -> PlaceEntry {
    PlaceEntry {
        name: Some(name.to_owned()),
        latitude,
        longitude,
        source: source.map(str::to_owned),
        area,
    }
}

fn denver(source: Option<&str>, area: Area) -> PlaceEntry {
    entry("Denver, CO", 39.74, -104.99, source, area)
}

fn leadville() -> PlaceEntry {
    entry(
        "Leadville, Colorado, United States",
        39.25,
        -106.29,
        None,
        Area::Unknown,
    )
}

fn london(source: Option<&str>, area: Area) -> PlaceEntry {
    entry(
        "London, England, United Kingdom",
        51.51,
        -0.13,
        source,
        area,
    )
}

/// The areas that the writes handed to the applet give, by place text.
fn areas_written(refresh: &mut Refresh) -> Vec<(String, Area)> {
    refresh
        .take_writes()
        .into_iter()
        .filter_map(|write| write.places)
        .map(|list| {
            list.iter()
                .map(|e| (e.place().unwrap().text, e.area))
                .collect::<Vec<_>>()
        })
        .next_back()
        .unwrap_or_default()
}

/// Runs `job` and every job that follows from it at `now`, the wall clock
/// at `wall`. Gives the kinds of work that ran, in order.
fn drive_at(
    refresh: &mut Refresh,
    mut job: Option<Job>,
    now: Clocks,
    wall: i64,
) -> Vec<&'static str> {
    let mut ran = Vec::new();
    while let Some(next) = job {
        ran.push(match next.work {
            Work::Load => "load",
            Work::Round => "round",
            Work::Alerts => "alerts",
            Work::Check => "check",
        });
        let done = next.run_at(Time::from_unix(wall));
        job = refresh.finished(done, now);
    }
    ran
}

// Denver at the default with its area not known: its round asks the point
// request first, whose answer says inside, and goes on with the US service
// from that answer, with no second point request and no change of
// provider. The area is written; the round ends with its alert request,
// whose list is kept, since the answer of the area gave the place the
// alerts of the US service as well.
#[test]
fn an_area_not_known_is_asked_first_and_inside_goes_on_with_the_us_service() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Unknown)]), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts"]);
    let urls = scenario.urls();
    assert_eq!(urls[0], POINTS);
    assert_eq!(urls.iter().filter(|u| *u == POINTS).count(), 1);
    assert_eq!(urls.len(), pairs.len());
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert!(refresh.alerts().is_some(), "the alert list was dropped");
    assert_eq!(
        areas_written(&mut refresh),
        [("39.74,-104.99".to_owned(), Area::Inside)]
    );
    let settings = refresh.settings().unwrap();
    assert_eq!(places::provider(settings), Some(SOURCES[0]));
    assert!(places::area_asks(settings).is_empty());
}

// Denver's area is answered inside and the applet takes the write of the
// list. A reading of the file taken before that write lands still says
// the area is not known: the refresh keeps the answer, so the place keeps
// the US service, its forecast and its alerts, nothing starts over, and
// nothing is written twice. Once a reading holds the area the answer is
// no longer kept, and a later reading that says the area is not known is
// taken as it is.
#[test]
fn a_reading_taken_before_the_area_is_written_keeps_the_answer() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, _) = refresh_over(&pairs, None);
    let unknown = settings_listing(vec![denver(None, Area::Unknown)]);
    let load = refresh.settings_changed(unknown.clone(), at(0));
    drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(
        areas_written(&mut refresh),
        [("39.74,-104.99".to_owned(), Area::Inside)]
    );

    let job = refresh.settings_changed(unknown.clone(), at(10));
    assert!(job.is_none(), "the old reading started a job");
    let settings = refresh.settings().unwrap();
    assert_eq!(places::provider(settings), Some(SOURCES[0]));
    assert!(places::area_asks(settings).is_empty());
    assert!(refresh.model().is_some(), "the forecast was dropped");
    assert!(refresh.alerts().is_some(), "the alert list was dropped");
    assert!(refresh.take_writes().is_empty());

    let written = settings_listing(vec![denver(None, Area::Inside)]);
    assert!(refresh.settings_changed(written, at(20)).is_none());
    let _ = refresh.settings_changed(unknown, at(30));
    let settings = refresh.settings().unwrap();
    assert_eq!(places::area_asks(settings), ["39.74,-104.99"]);
}

// London at the default with its area not known: the point request gets
// the 404 of a place outside the US service, which gives the area outside;
// the same round goes on with the other provider, whose forecast is shown, and the
// view never sees the error of a place not covered. The place now has a
// forecast provider without alerts, so it shows that it gets none.
#[test]
fn outside_goes_on_with_the_other_provider_and_shows_no_error() {
    let forecast = other_answer(OTHER_LONDON);
    let pairs = [
        (LONDON_POINTS, OUTSIDE_404),
        (forecast.0.as_str(), forecast.1),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings_listing(vec![london(None, Area::Unknown)]), at(0));
    let ran = drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(ran, ["load", "round"]);
    assert_eq!(scenario.urls(), [LONDON_POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert_eq!(refresh.failures(), 0);
    assert_eq!(
        areas_written(&mut refresh),
        [("51.51,-0.13".to_owned(), Area::Outside)]
    );
    assert_eq!(places::provider(refresh.settings().unwrap()), Some(OTHER));
    assert!(
        matches!(refresh.alerts, PlaceAlerts::NotSupported(_)),
        "{:?}",
        refresh.alerts
    );
    assert!(refresh.alert_source().unsupported.is_some());
}

// Denver at the other provider with its area not known and the switch
// that lends US alerts to other sources off: its statement says that the
// area is not known. The check answers inside, and the statement then
// names the switch, which would give the place alerts there.
#[test]
fn an_area_answer_changes_the_statement_of_a_place_without_alerts() {
    crate::i18n::testing::english();
    let forecast = other_answer(OTHER_DENVER);
    let pairs = [DENVER[0], (forecast.0.as_str(), forecast.1)];
    let (mut refresh, _) = refresh_over(&pairs, None);
    let settings = Settings {
        alerts_with_other_sources: false,
        ..settings_listing(vec![denver(Some(OTHER), Area::Unknown)])
    };
    let load = refresh.settings_changed(settings, at(0));
    drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(
        areas_written(&mut refresh),
        [("39.74,-104.99".to_owned(), Area::Inside)]
    );
    assert_eq!(
        refresh.alert_source().unsupported,
        Some(crate::provider::unsupported_statement(
            OTHER,
            Area::Inside,
            false
        ))
    );
}

// The point request of Denver at the default times out: the area stays not
// known, nothing is written, nothing else is asked, and the round fails
// as a round with no network does: no forecast, so no time, and the text
// of a service that cannot be reached. The next round asks the area again.
#[test]
fn a_timeout_of_the_first_point_request_fails_the_round_and_writes_nothing() {
    crate::i18n::testing::english();
    let (mut refresh, scenario) = refresh_over(&[(POINTS, TIMEOUT)], None);
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Unknown)]), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round"]);
    assert_eq!(scenario.urls(), [POINTS]);
    assert!(refresh.model().is_none());
    assert_eq!(
        view::error_message(refresh.error().unwrap()),
        view::NO_NETWORK
    );
    assert_eq!(refresh.failures(), 1);
    assert!(refresh.take_writes().is_empty());
    let settings = refresh.settings().unwrap();
    assert_eq!(places::provider(settings), None);
    assert_eq!(places::area_asks(settings), ["39.74,-104.99"]);
    assert!(refresh.due(at(0)).is_some());
}

// Denver at the other provider with its area not known: its check is a
// request of its own, and when it times out the round still asks the
// forecast and shows it, with no error, no failure counted and nothing
// written. The place stays to be asked.
#[test]
fn a_failed_check_of_a_place_at_the_other_provider_is_no_failed_round() {
    let forecast = other_answer(OTHER_DENVER);
    let pairs = [(POINTS, TIMEOUT), (forecast.0.as_str(), forecast.1)];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let settings = settings_listing(vec![denver(Some(OTHER), Area::Unknown)]);
    let load = refresh.settings_changed(settings, at(0));
    let ran = drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(ran, ["load", "round"]);
    assert_eq!(scenario.urls(), [POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert_eq!(refresh.failures(), 0);
    assert!(refresh.take_writes().is_empty());
    assert_eq!(
        places::area_asks(refresh.settings().unwrap()),
        ["39.74,-104.99"]
    );
    // The answer of a check of its own is kept nowhere.
    assert!(refresh.kept(POINTS).is_none());
}

// Denver at the default, inside the US service's area, after a round that
// kept its answers and shows its model. The choice of the other provider
// for Denver abandons nothing old into the new round: it starts at once
// with the other provider and an empty memory cache, and no model or
// error shows until it ends. Once it ends, the memory holds the answer of
// the other provider and none of the US service.
#[test]
fn a_change_of_source_after_a_round_empties_the_memory_and_starts_over() {
    let forecast = other_answer(OTHER_DENVER);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((forecast.0.as_str(), forecast.1));
    let (mut refresh, _) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Inside)]), at(0));
    drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert!(refresh.kept(POINTS).is_some());
    assert!(refresh.model().is_some());
    assert_eq!(refresh.current_provider(), Some(0));

    let chosen = settings_listing(vec![denver(Some(OTHER), Area::Inside)]);
    let job = refresh
        .settings_changed(chosen, at(1))
        .expect("a new round");
    assert!(matches!(job.work, Work::Round));
    assert_eq!(job.provider, Some(1));
    assert!(job.cache.get(POINTS).is_none());
    assert!(refresh.model().is_none());
    assert!(refresh.error().is_none());

    drive_at(&mut refresh, Some(job), at(1), dated(forecast.1));
    assert!(refresh.model().is_some());
    assert!(refresh.kept(&forecast.0).is_some());
    assert!(refresh.kept(POINTS).is_none());
}

// Denver at the other provider with its area not known, with a cache
// folder: its check gets the 200 that says inside, which is written, and
// the round goes on with the other provider and then asks the alerts of
// the place inside. The answer of the check was a request of its own, so
// it is kept neither in memory nor on disk.
#[test]
fn the_answer_of_a_check_at_the_other_provider_is_kept_nowhere() {
    let folder = scratch("sources-check-kept-nowhere");
    let forecast = other_answer(OTHER_DENVER);
    let pairs = [DENVER[0], (forecast.0.as_str(), forecast.1), DENVER_ALERTS];
    assert_eq!(pairs[0].0, POINTS);
    let (mut refresh, scenario) = refresh_over(&pairs, Some(folder.clone()));
    let settings = settings_listing(vec![denver(Some(OTHER), Area::Unknown)]);
    let load = refresh.settings_changed(settings, at(0));
    drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(scenario.urls()[..2], [POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert_eq!(
        areas_written(&mut refresh),
        [("39.74,-104.99".to_owned(), Area::Inside)]
    );
    assert!(refresh.kept(POINTS).is_none());
    let names = names_in(&folder);
    assert!(!names.is_empty(), "the round wrote no file");
    assert!(!names.iter().any(|n| n == POINT_FILE), "{names:?}");
}

// London at the US service, though its area was last said to be inside:
// its round gets the 404 of a place outside, which sets the area outside
// and the source back to the default in one write. That is a change of
// provider: the round of the other provider starts at once and its forecast is
// shown with no error.
#[test]
fn outside_for_a_place_at_the_us_service_moves_it_to_the_other_provider() {
    let forecast = other_answer(OTHER_LONDON);
    let pairs = [
        (LONDON_POINTS, OUTSIDE_404),
        (forecast.0.as_str(), forecast.1),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(
        settings_listing(vec![london(Some(SOURCES[0]), Area::Inside)]),
        at(0),
    );
    let ran = drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(ran, ["load", "round", "round"]);
    assert_eq!(scenario.urls(), [LONDON_POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    let writes = refresh.take_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0].places.as_ref().unwrap(),
        &[london(None, Area::Outside)]
    );
}

// London at the US service by choice, its area not known: the round asks
// the point request first and gets the 404 of a place outside. That one
// answer sets the area outside and the source back to the default, and
// the round of the other provider follows; the point request is sent
// once, not again for the forecast of a provider the place no longer has.
#[test]
fn outside_for_a_place_at_the_us_service_with_no_known_area_asks_once() {
    let forecast = other_answer(OTHER_LONDON);
    let pairs = [
        (LONDON_POINTS, OUTSIDE_404),
        (forecast.0.as_str(), forecast.1),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(
        settings_listing(vec![london(Some(SOURCES[0]), Area::Unknown)]),
        at(0),
    );
    let ran = drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(ran, ["load", "round", "round"]);
    assert_eq!(scenario.urls(), [LONDON_POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert_eq!(refresh.failures(), 0);
    let writes = refresh.take_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0].places.as_ref().unwrap(),
        &[london(None, Area::Outside)]
    );
}

// Denver at the default, then Leadville and London with their areas not
// known: after Denver's round and its alert request, Leadville and then
// London are asked, each with a request of its own that no cache keeps,
// and each answer is written. Started again from the files written, no
// area inside is asked any more; London, held outside, asks once after
// that start.
#[test]
fn the_other_places_are_asked_after_the_round_in_order() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push(LEADVILLE[0]);
    pairs.push((LONDON_POINTS, OUTSIDE_404));
    let list = vec![
        denver(None, Area::Unknown),
        leadville(),
        london(None, Area::Unknown),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings_listing(list), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts", "check", "check"]);
    let urls = scenario.urls();
    let tail: Vec<&str> = urls[urls.len() - 3..].iter().map(String::as_str).collect();
    assert_eq!(tail, [DENVER_ALERTS.0, LEADVILLE[0].0, LONDON_POINTS]);
    assert!(refresh.kept(LEADVILLE[0].0).is_none());
    assert!(refresh.kept(LONDON_POINTS).is_none());
    let settings = refresh.settings().unwrap().clone();
    let areas: Vec<Area> = settings.places.iter().map(|e| e.area).collect();
    assert_eq!(areas, [Area::Inside, Area::Inside, Area::Outside]);
    let writes = refresh.take_writes();
    assert_eq!(writes.len(), 3);

    // A restart reads the areas from the file and asks only the one held
    // outside.
    let root = scratch("sources-restart");
    writes.last().unwrap().run(&Folder::Root(root.clone()));
    let read = Settings::read(&key_folder(&root)).0;
    let current = Settings {
        latitude: Some(39.74),
        longitude: Some(-104.99),
        place_name: Some("Denver, CO".to_owned()),
        ..read
    };
    assert!(places::area_asks(&current).is_empty());
    let (mut again, scenario) = refresh_over(&pairs, None);
    let load = again.settings_changed(current, at(0));
    let ran = drive_at(&mut again, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts", "check"]);
    let urls = scenario.urls();
    assert!(!urls.iter().any(|u| u == LEADVILLE[0].0));
    assert_eq!(urls.last().unwrap(), LONDON_POINTS);
    assert!(again.take_writes().is_empty());
}

/// The clocks after the system slept `slept` seconds in all, at boot time
/// `boot`.
fn slept(boot: u64, slept: u64) -> Clocks {
    Clocks {
        boot: Duration::from_secs(boot),
        monotonic: Duration::from_secs(boot - slept),
    }
}

// A resume while Denver's round runs queues one more round. When the first
// round ends with its alert request, the queued round starts at once,
// before any area of the other places is asked; those come after it.
#[test]
fn a_queued_round_comes_before_the_checks_of_the_other_places() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push(LEADVILLE[0]);
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let wall = denver_now().unix();
    let load = refresh.settings_changed(
        settings_listing(vec![denver(None, Area::Inside), leadville()]),
        at(0),
    );
    assert!(refresh.tick(at(0)).is_none());
    let round = refresh
        .finished(load.unwrap().run_at(Time::from_unix(wall)), at(0))
        .unwrap();
    assert!(matches!(round.work, Work::Round));
    let alerts = refresh
        .finished(round.run_at(Time::from_unix(wall)), at(0))
        .unwrap();
    assert!(matches!(alerts.work, Work::Alerts));
    // The system sleeps a minute while the alert request runs.
    assert!(refresh.tick(slept(90, 60)).is_none());
    let next = refresh.finished(alerts.run_at(Time::from_unix(wall)), slept(90, 60));
    assert!(
        next.as_ref()
            .is_some_and(|job| matches!(job.work, Work::Round))
    );
    assert!(!scenario.urls().iter().any(|u| u == LEADVILLE[0].0));
    let ran = drive_at(&mut refresh, next, slept(91, 60), wall + 91);
    assert_eq!(ran, ["round", "alerts", "check"]);
    assert_eq!(scenario.urls().last().unwrap(), LEADVILLE[0].0);
}

// A check of Leadville gets a 429 that asks for a wait of 60 s: until the
// wait ends no area of any place is asked, also at the end of a round of
// Denver, whose forecast rounds go on. After the wait the end of the next
// round asks Leadville again.
#[test]
fn a_check_that_asks_for_a_wait_holds_back_every_check() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((LEADVILLE[0].0, TOO_MANY));
    pairs.push((LONDON_POINTS, OUTSIDE_404));
    let list = vec![
        denver(None, Area::Inside),
        leadville(),
        london(None, Area::Unknown),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let wall = denver_now().unix();
    let asked =
        |scenario: &Scenario, url: &str| scenario.urls().iter().filter(|u| *u == url).count();
    let load = refresh.settings_changed(settings_listing(list), at(0));
    assert!(refresh.tick(at(0)).is_none());
    let ran = drive_at(&mut refresh, load, at(0), wall);
    assert_eq!(ran, ["load", "round", "alerts", "check"]);
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 1);
    assert_eq!(asked(&scenario, LONDON_POINTS), 0);

    // A resume within the wait starts a forecast round, and its end asks
    // no area.
    let job = refresh.tick(slept(40, 30));
    assert!(
        job.as_ref()
            .is_some_and(|job| matches!(job.work, Work::Round))
    );
    let ran = drive_at(&mut refresh, job, slept(40, 30), wall + 40);
    assert_eq!(ran, ["round", "alerts"]);
    assert!(refresh.model().is_some());
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 1);
    assert_eq!(asked(&scenario, LONDON_POINTS), 0);

    // After the wait, the end of the next round asks the areas again.
    let job = refresh.tick(slept(100, 60));
    let ran = drive_at(&mut refresh, job, slept(100, 60), wall + 100);
    assert_eq!(ran, ["round", "alerts", "check"]);
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 2);
    assert_eq!(asked(&scenario, LONDON_POINTS), 0);
    assert!(refresh.take_writes().is_empty());
}

// As above, a check of Leadville gets a 429 that asks for a wait of 60 s.
// Within the wait the interval of the rounds changes: the wait stays, so
// the end of the next forecast round, still within it, asks no area.
// After the wait, the end of a round asks Leadville again.
#[test]
fn a_change_of_the_interval_leaves_the_wait_of_the_checks() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((LEADVILLE[0].0, TOO_MANY));
    pairs.push((LONDON_POINTS, OUTSIDE_404));
    let list = vec![
        denver(None, Area::Inside),
        leadville(),
        london(None, Area::Unknown),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let wall = denver_now().unix();
    let asked =
        |scenario: &Scenario, url: &str| scenario.urls().iter().filter(|u| *u == url).count();
    let load = refresh.settings_changed(settings_listing(list.clone()), at(0));
    assert!(refresh.tick(at(0)).is_none());
    let ran = drive_at(&mut refresh, load, at(0), wall);
    assert_eq!(ran, ["load", "round", "alerts", "check"]);
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 1);

    let other_interval = Settings {
        refresh_minutes: Settings::default().refresh_minutes + 5,
        ..settings_listing(list)
    };
    let job = refresh.settings_changed(other_interval, at(10));
    let ran = drive_at(&mut refresh, job, at(10), wall + 10);
    assert!(!ran.contains(&"check"), "{ran:?}");
    // A resume within the wait starts a forecast round.
    let job = refresh.tick(slept(40, 30));
    let ran = drive_at(&mut refresh, job, slept(40, 30), wall + 40);
    assert_eq!(ran, ["round", "alerts"]);
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 1);
    assert_eq!(asked(&scenario, LONDON_POINTS), 0);

    let job = refresh.tick(slept(100, 60));
    let ran = drive_at(&mut refresh, job, slept(100, 60), wall + 100);
    assert_eq!(ran, ["round", "alerts", "check"]);
    assert_eq!(asked(&scenario, LEADVILLE[0].0), 2);
}

// Denver is current inside the area, and Leadville and London wait for
// their areas. While the first round of Denver holds the slot, the refresh
// hears that the slot may be free, as the end or the loss of a check
// tells it: no check starts, since a check never runs beside a job. Once
// the round and its alert request have ended, the check of Leadville
// starts.
#[test]
fn a_check_waits_while_a_job_holds_the_slot() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push(LEADVILLE[0]);
    pairs.push((LONDON_POINTS, OUTSIDE_404));
    let list = vec![
        denver(None, Area::Inside),
        leadville(),
        london(None, Area::Unknown),
    ];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let wall = denver_now().unix();
    let load = refresh
        .settings_changed(settings_listing(list), at(0))
        .unwrap();
    let round = refresh.finished(load.run_at(Time::from_unix(wall)), at(0));
    assert!(
        round
            .as_ref()
            .is_some_and(|job| matches!(job.work, Work::Round))
    );
    for after_check in [true, false] {
        let job = refresh.slot_freed(at(0), after_check);
        assert!(job.is_none(), "after a check: {after_check}: {job:?}");
        assert_eq!(
            refresh.checks.running(),
            None,
            "after a check: {after_check}"
        );
    }

    let ran = drive_at(&mut refresh, round, at(0), wall);
    assert_eq!(ran, ["round", "alerts", "check", "check"]);
    let urls = scenario.urls();
    assert_eq!(urls[urls.len() - 2..], [LEADVILLE[0].0, LONDON_POINTS]);
}

/// A transport whose recorded answers the test replaces between rounds,
/// so that a service can fail one round and answer the next.
#[derive(Clone)]
struct Turns(Arc<std::sync::Mutex<Arc<Scenario>>>);

impl Turns {
    /// Serves `pairs` from now on. Gives the scenario, to see which URLs
    /// were asked while it served.
    fn serve(&self, pairs: &[(&str, &str)]) -> Arc<Scenario> {
        let scenario = Arc::new(Scenario::new(pairs));
        *self.0.lock().unwrap() = scenario.clone();
        scenario
    }
}

impl Transport for Turns {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        let scenario = self.0.lock().unwrap().clone();
        scenario.get(url, headers)
    }
}

/// A refresh with no cache folder over the answers of `turns`.
fn refresh_in_turns() -> (Refresh, Turns) {
    let turns = Turns(Arc::new(std::sync::Mutex::new(Arc::new(
        Scenario::new(&[]),
    ))));
    let providers = Providers::over(Box::new(turns.clone()), Box::new(turns.clone()));
    (Refresh::with_providers(providers, None), turns)
}

/// A recorded 429 of the other provider that asks for a wait of 60 s in
/// its `Retry-After`.
const TOO_MANY: &str = OTHER_TOO_MANY_WAIT;

/// A recorded 429 of the US service that asks for a wait of 600 s in its
/// `Retry-After`. The rounds of Denver are served this one, so that the
/// wait comes from an answer of the service that the area checks also ask.
const US_TOO_MANY: &str = TOO_MANY_WAIT;

/// The wait that `US_TOO_MANY` asks for, in seconds.
const US_WAIT: u64 = 600;

/// The point request of Boulder, at the default with its area not known.
fn boulder_points() -> String {
    LONDON_POINTS.replace("51.51,-0.13", "40.01,-105.27")
}

/// Denver, current at the default inside the area; London at the other
/// provider, outside it; then Leadville and Boulder at the default, whose
/// areas are not known.
fn waiting_list() -> Vec<PlaceEntry> {
    vec![
        denver(None, Area::Inside),
        london(Some(OTHER), Area::Outside),
        leadville(),
        entry(
            "Boulder, Colorado, United States",
            40.01499,
            -105.27055,
            None,
            Area::Unknown,
        ),
    ]
}

/// The settings of `list` with its entry at `index` current.
fn current_at(list: Vec<PlaceEntry>, index: usize) -> Settings {
    let current = list[index].clone();
    Settings {
        latitude: Some(current.latitude),
        longitude: Some(current.longitude),
        place_name: current.name,
        ..settings_listing(list)
    }
}

/// The answers of a round of Denver with `forecast` and `alerts` as the
/// answers of its forecast and alert requests, of the checks of Leadville
/// and Boulder, both inside the area, and of the check of London, held
/// outside, which asks once after the start and answers outside again.
fn denver_round<'a>(
    forecast: &'a str,
    alerts: &'a str,
    boulder: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut pairs = DENVER.to_vec();
    pairs[1].1 = forecast;
    pairs.push((DENVER_ALERTS.0, alerts));
    pairs.push(LEADVILLE[0]);
    pairs.push((boulder, LEADVILLE[0].1));
    pairs.push((LONDON_POINTS, OUTSIDE_404));
    pairs
}

/// Whether the scenario asked the area of Leadville or Boulder.
fn asked_an_area(scenario: &Scenario, boulder: &str) -> bool {
    scenario
        .urls()
        .iter()
        .any(|u| u == LEADVILLE[0].0 || u == boulder)
}

// A forecast round of Denver gets a 429 that asks for a wait. The checks
// of Leadville and Boulder are points requests to the same service, so
// none is made at the end of that round, nor before the wait ends. The
// first round after the wait asks them, Leadville first, after London,
// which is held outside and asks once after the start.
#[test]
fn a_wait_of_the_us_service_in_a_forecast_round_holds_back_the_checks() {
    let boulder = boulder_points();
    let (mut refresh, turns) = refresh_in_turns();
    let wall = denver_now().unix();
    let failed = turns.serve(&denver_round(US_TOO_MANY, DENVER_ALERTS.1, &boulder));
    let load = refresh.settings_changed(current_at(waiting_list(), 0), at(0));
    assert!(refresh.tick(at(0)).is_none());
    let ran = drive_at(&mut refresh, load, at(0), wall);
    assert_eq!(ran, ["load", "round"]);
    assert!(refresh.error().is_some());
    assert!(refresh.tick(at(US_WAIT - 1)).is_none());
    assert!(!asked_an_area(&failed, &boulder));

    let answered = turns.serve(&denver_round(DENVER[1].1, DENVER_ALERTS.1, &boulder));
    let after = US_WAIT + 1;
    let job = refresh.tick(at(after));
    let ran = drive_at(&mut refresh, job, at(after), wall + after as i64);
    assert_eq!(ran, ["round", "alerts", "check", "check", "check"]);
    let urls = answered.urls();
    let tail: Vec<&str> = urls[urls.len() - 4..].iter().map(String::as_str).collect();
    assert_eq!(
        tail,
        [
            DENVER_ALERTS.0,
            LONDON_POINTS,
            LEADVILLE[0].0,
            boulder.as_str()
        ]
    );
}

// A forecast round of Denver gets a 503 with no Retry-After: it backs off,
// but the service asked for no wait, so the end of the round, after its
// alert request, asks the areas of Leadville and Boulder as before, after
// London, held outside, which asks once after the start.
#[test]
fn a_failed_round_with_no_wait_still_asks_the_areas_at_its_end() {
    let boulder = boulder_points();
    let (mut refresh, turns) = refresh_in_turns();
    let scenario = turns.serve(&denver_round(UNAVAILABLE, DENVER_ALERTS.1, &boulder));
    let load = refresh.settings_changed(current_at(waiting_list(), 0), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts", "check", "check", "check"]);
    assert!(refresh.error().is_some());
    let urls = scenario.urls();
    assert_eq!(urls[urls.len() - 2..], [LEADVILLE[0].0, boulder.as_str()]);
}

// London is current at the other provider, whose forecast gets a 429 that
// asks for a wait. That service's pause says nothing of the service that
// answers the areas, so the end of the round asks Leadville and Boulder.
// London is held outside, so its first round after the start asks its
// area first, by a request of its own that answers outside again.
#[test]
fn a_wait_of_the_other_provider_asks_the_areas_at_the_end_of_the_round() {
    let boulder = boulder_points();
    let (london_url, _) = other_answer(OTHER_LONDON);
    let (mut refresh, turns) = refresh_in_turns();
    let scenario = turns.serve(&[
        (LONDON_POINTS, OUTSIDE_404),
        (london_url.as_str(), TOO_MANY),
        LEADVILLE[0],
        (boulder.as_str(), LEADVILLE[0].1),
    ]);
    let load = refresh.settings_changed(current_at(waiting_list(), 1), at(0));
    let ran = drive_at(&mut refresh, load, at(0), dated(OTHER_LONDON));
    assert_eq!(ran.last(), Some(&"check"));
    assert_eq!(ran.iter().filter(|work| **work == "check").count(), 2);
    assert!(refresh.error().is_some());
    let urls = scenario.urls();
    assert_eq!(urls[..2], [LONDON_POINTS, london_url.as_str()]);
    assert_eq!(urls[urls.len() - 2..], [LEADVILLE[0].0, boulder.as_str()]);
}

// Denver's forecast answers, and its alert request gets a 429 that asks
// for a wait. That wait holds back only the alert requests, so the end of
// the round asks the areas of Leadville and Boulder, after London, held
// outside, which asks once after the start.
#[test]
fn a_wait_of_the_alerts_asks_the_areas_at_the_end_of_the_round() {
    let boulder = boulder_points();
    let (mut refresh, turns) = refresh_in_turns();
    let scenario = turns.serve(&denver_round(DENVER[1].1, US_TOO_MANY, &boulder));
    let load = refresh.settings_changed(current_at(waiting_list(), 0), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts", "check", "check", "check"]);
    assert!(refresh.error().is_none());
    assert!(refresh.alert_error().is_some());
    let urls = scenario.urls();
    assert_eq!(urls[urls.len() - 2..], [LEADVILLE[0].0, boulder.as_str()]);
}

// During the wait that a 429 of Denver's forecast round asked for, the
// user makes London current. A change of place ends the wait, and with it
// the hold: the end of London's round asks Leadville and Boulder. London
// is held outside and has not asked since the start, so its round asks
// its area first, by a request of its own that answers outside again.
#[test]
fn a_change_of_place_ends_the_hold_of_the_checks() {
    let boulder = boulder_points();
    let (london_url, london_file) = other_answer(OTHER_LONDON);
    let (mut refresh, turns) = refresh_in_turns();
    let failed = turns.serve(&denver_round(US_TOO_MANY, DENVER_ALERTS.1, &boulder));
    let load = refresh.settings_changed(current_at(waiting_list(), 0), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round"]);
    assert!(!asked_an_area(&failed, &boulder));

    let london = turns.serve(&[
        (LONDON_POINTS, OUTSIDE_404),
        (london_url.as_str(), london_file),
        LEADVILLE[0],
        (boulder.as_str(), LEADVILLE[0].1),
    ]);
    let job = refresh.settings_changed(current_at(waiting_list(), 1), at(30));
    let ran = drive_at(&mut refresh, job, at(30), dated(london_file));
    assert_eq!(ran.last(), Some(&"check"));
    assert_eq!(ran.iter().filter(|work| **work == "check").count(), 2);
    assert!(refresh.model().is_some());
    let urls = london.urls();
    assert_eq!(urls[..2], [LONDON_POINTS, london_url.as_str()]);
    assert_eq!(urls[urls.len() - 2..], [LEADVILLE[0].0, boulder.as_str()]);
}

// Only a wait that the service asked for in its Retry-After holds back the
// area checks. Before Denver's first round, the hold is handed a place
// that the US service does not cover, whose error also carries a wait of
// a day: that wait is no pause of the service, so the end of the round
// asks Leadville and Boulder, after London, held outside, which asks once
// after the start. A 429 with a Retry-After of 60 s handed the
// same way holds both checks back. The error goes to the hold directly
// because a round meets a place that is not covered only when that place
// is in no entry of the list.
#[test]
fn only_a_wait_from_retry_after_holds_back_the_checks() {
    let boulder = boulder_points();
    let round_after = |error: ProviderError| {
        let (mut refresh, turns) = refresh_in_turns();
        let scenario = turns.serve(&denver_round(DENVER[1].1, DENVER_ALERTS.1, &boulder));
        let load = refresh.settings_changed(current_at(waiting_list(), 0), at(0));
        refresh.area_failed(&error, at(0));
        let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
        (ran, asked_an_area(&scenario, &boulder))
    };

    let (ran, asked) = round_after(ProviderError::NotCovered {
        wait_seconds: 86400,
    });
    assert_eq!(ran, ["load", "round", "alerts", "check", "check", "check"]);
    assert!(asked);

    let (ran, asked) = round_after(ProviderError::Service {
        status: 429,
        wait_seconds: Some(60),
    });
    assert_eq!(ran, ["load", "round", "alerts"]);
    assert!(!asked);
}

/// Runs one round of Denver inside the US service's area, with its cache
/// files in a new folder named `name`, so that the files of the US service
/// are there as a round leaves them. Gives the folder.
fn denver_files(name: &str) -> std::path::PathBuf {
    let folder = scratch(name);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, _) = refresh_over(&pairs, Some(folder.clone()));
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Inside)]), at(0));
    drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert!(folder.join(POINT_FILE).exists());
    folder
}

// At start, Denver at the default with its area not known, as after the
// update from 0.2: the point file that 0.2 kept says inside. The area is
// written, the files of the US service stay and give the model, and the
// first round asks no point request while that answer is fresh.
#[test]
fn a_usable_point_file_at_start_gives_inside_and_keeps_the_files() {
    let folder = denver_files("sources-start-usable");
    let before = names_in(&folder);
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, scenario) = refresh_over(&pairs, Some(folder.clone()));
    let wall = denver_now().unix() + 60;
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Unknown)]), at(0));
    let round = refresh.finished(load.unwrap().run_at(Time::from_unix(wall)), at(0));
    assert!(refresh.model().is_some());
    // The recorded alert answer is older than its lifetime by then, and
    // goes as any stale alert file does at start; every forecast file
    // stays.
    let stays = |names: Vec<String>| -> Vec<String> {
        names.into_iter().filter(|n| n != ALERT_FILE).collect()
    };
    assert_eq!(stays(names_in(&folder)), stays(before));
    assert_eq!(
        areas_written(&mut refresh),
        [("39.74,-104.99".to_owned(), Area::Inside)]
    );
    assert!(round.as_ref().is_some_and(|job| !job.ask_area));
    drive_at(&mut refresh, round, at(0), wall);
    assert!(!scenario.urls().iter().any(|u| u == POINTS));
}

// The same start with no usable point file: every cache file is removed,
// nothing is shown, and the first round asks the area first.
#[test]
fn no_usable_point_file_at_start_removes_every_cache_file() {
    let folder = denver_files("sources-start-unusable");
    std::fs::remove_file(folder.join(POINT_FILE)).unwrap();
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, scenario) = refresh_over(&pairs, Some(folder.clone()));
    let wall = denver_now().unix() + 60;
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Unknown)]), at(0));
    let round = refresh.finished(load.unwrap().run_at(Time::from_unix(wall)), at(0));
    assert!(refresh.model().is_none());
    assert!(names_in(&folder).is_empty(), "{:?}", names_in(&folder));
    assert!(refresh.take_writes().is_empty());
    assert!(round.as_ref().is_some_and(|job| job.ask_area));
    drive_at(&mut refresh, round, at(0), wall);
    assert_eq!(scenario.urls()[0], POINTS);
}

/// Checks the refresh right after the loss of a job at `now`, where `next`
/// is what the loss handed out: the memory cache keeps nothing of `url`,
/// since the lost job took the cache with it, and a round either starts
/// at once, with that empty cache, or is due later.
fn after_loss(refresh: &Refresh, next: Option<Job>, now: Clocks, url: &str, label: &str) {
    match next {
        Some(job) => {
            assert!(matches!(job.work, Work::Round), "{label}: {job:?}");
            assert!(job.cache.get(url).is_none(), "{label}");
        }
        None => {
            assert!(refresh.idle(), "{label}");
            assert!(refresh.kept(url).is_none(), "{label}");
            assert!(refresh.due(now).is_some(), "{label}: no round is due");
        }
    }
}

// Denver at the US service, inside its area. The load at start is lost;
// after a full round, whose answers the memory cache keeps, the forecast
// round of the next interval is lost; in another run the alert request of
// that round is lost. After each loss the memory cache is empty, and a
// round starts at once or is due, so that the rounds never stop.
#[test]
fn the_loss_of_a_job_of_each_kind_empties_the_memory_and_keeps_the_rounds() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let wall = denver_now().unix();
    let settings = settings_listing(vec![denver(None, Area::Inside)]);
    let points = DENVER[0].0;

    let (mut refresh, _) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings.clone(), at(0)).unwrap();
    assert!(matches!(load.work, Work::Load));
    let next = refresh.lost(load.id(), at(0));
    after_loss(&refresh, next, at(0), points, "load");

    for lose_alerts in [false, true] {
        let (mut refresh, _) = refresh_over(&pairs, None);
        let load = refresh.settings_changed(settings.clone(), at(0));
        drive_at(&mut refresh, load, at(0), wall);
        assert!(refresh.kept(points).is_some());
        let mut job = refresh.tick(at(900)).unwrap();
        assert!(matches!(job.work, Work::Round));
        if lose_alerts {
            let done = job.run_at(Time::from_unix(wall + 900));
            job = refresh.finished(done, at(901)).unwrap();
            assert!(matches!(job.work, Work::Alerts));
        }
        let label = if lose_alerts { "alerts" } else { "round" };
        let next = refresh.lost(job.id(), at(902));
        after_loss(&refresh, next, at(902), points, label);
    }
}

/// A recorded 503 whose `Retry-After` asks for a pause of 300 s after its
/// date.
const PAUSE: &str = UNAVAILABLE_PAUSE;

/// A recorded alert answer with one alert in it.
const ONE_ALERT: &str = ALERTS_ONE;

/// Denver at the provider without alerts, inside the US area, with the
/// switch for the alerts of other providers on and a 5 minute interval.
fn denver_with_us_alerts() -> Settings {
    Settings {
        alerts_with_other_sources: true,
        refresh_minutes: 5,
        ..settings_listing(vec![denver(Some(OTHER), Area::Inside)])
    }
}

// Denver at the provider without alerts, which gets the US alerts. Its
// forecast answers 503 with a pause of 300 s, so the round of the next
// interval asks the alerts alone; that round is lost. The loss counts as
// no failed round, the memory cache is empty after it, and the round of
// the schedule is still due at the end of the pause.
#[test]
fn the_loss_of_a_round_of_the_alerts_alone_keeps_the_rounds() {
    let (forecast, _) = other_answer(OTHER_DENVER);
    let pairs = [(forecast.as_str(), PAUSE), (DENVER_ALERTS.0, ONE_ALERT)];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let now = Time::from_unix(dated(PAUSE));
    let load = refresh.settings_changed(denver_with_us_alerts(), at(0));
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    assert!(
        refresh
            .finished(alerts.unwrap().run_at(now), at(8))
            .is_none()
    );
    assert_eq!(scenario.urls(), [forecast.as_str(), DENVER_ALERTS.0]);

    let job = refresh.tick(at(300)).unwrap();
    assert!(matches!(job.work, Work::Alerts));
    let next = refresh.lost(job.id(), at(301));
    assert!(next.is_none(), "{next:?}");
    assert_eq!(refresh.failures(), 1, "the loss counted as a failed round");
    after_loss(&refresh, next, at(301), DENVER_ALERTS.0, "alerts alone");
    let job = refresh.poll(at(308)).expect("the round of the schedule");
    assert!(matches!(job.work, Work::Round));
}

// Denver at the provider without alerts, which gets the US alerts. Its
// forecast answers 503 with a pause of 300 s, so one round has failed and
// the pause is kept when the next round starts at its end. While that
// round runs, every setting goes back to its default, which has no place:
// the round is abandoned, no round runs or is due, and the count of failed
// rounds and the pause are cleared.
#[test]
fn a_restore_while_a_round_runs_leaves_the_rounds_with_no_place() {
    let (forecast, _) = other_answer(OTHER_DENVER);
    let pairs = [(forecast.as_str(), PAUSE), (DENVER_ALERTS.0, ONE_ALERT)];
    let (mut refresh, _) = refresh_over(&pairs, None);
    let now = Time::from_unix(dated(PAUSE));
    let load = refresh.settings_changed(denver_with_us_alerts(), at(0));
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(8));
    assert!(
        refresh
            .finished(alerts.unwrap().run_at(now), at(8))
            .is_none()
    );
    let job = refresh.poll(at(308)).expect("the round of the schedule");
    assert!(matches!(job.work, Work::Round));
    let pause_end = std::time::Duration::from_secs(308);
    assert_eq!(refresh.schedule().running_since(), Some(pause_end));
    assert_eq!(refresh.failures(), 1);
    assert_eq!(refresh.schedule().wait_until(), Some(pause_end));

    refresh.restore(Settings::default(), at(309));
    assert_eq!(refresh.schedule().state(), crate::schedule::State::Idle);
    assert_eq!(refresh.failures(), 0);
    assert_eq!(refresh.schedule().wait_until(), None);
    assert!(refresh.idle());
    assert_eq!(refresh.running_job(), None);
}

// Denver at the provider without alerts gets the US alerts. While the
// alert request of its round runs, held by the transport, the switch is
// turned off: the request's answer, when it comes, is dropped, and no
// alert file is written. The switch must come while the request is on its
// way, since a job abandoned before its request sends none.
#[test]
fn the_switch_turned_off_drops_the_alert_answer_in_flight() {
    let folder = scratch("loss-switch-in-flight");
    let (forecast, file) = other_answer(OTHER_DENVER);
    let pairs = [(forecast.as_str(), file), (DENVER_ALERTS.0, ONE_ALERT)];
    let desk = Desk::new(Scenario::new(&pairs));
    let (arrival, release) = desk.hold_next(DENVER_ALERTS.0);
    let providers = Providers::over(desk.transport(), desk.transport());
    let mut refresh = Refresh::with_providers(providers, Some(folder.clone()));
    let now = Time::from_unix(dated(ONE_ALERT));
    let on = denver_with_us_alerts();
    let off = Settings {
        alerts_with_other_sources: false,
        ..on.clone()
    };
    let load = refresh.settings_changed(on, at(0));
    let round = refresh.finished(load.unwrap().run_at(now), at(0));
    let alerts = refresh.finished(round.unwrap().run_at(now), at(1)).unwrap();
    assert!(matches!(alerts.work, Work::Alerts));
    let running = std::thread::spawn(move || alerts.run_at(now));
    arrival
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the alert request was sent");
    assert!(refresh.settings_changed(off, at(2)).is_none());
    release.send(()).unwrap();
    let done = running.join().unwrap();
    assert_eq!(desk.asked(), [forecast.as_str(), DENVER_ALERTS.0]);
    let _ = refresh.finished(done, at(3));
    assert!(refresh.alerts().is_none());
    assert!(refresh.alert_error().is_none());
    let names = names_in(&folder);
    assert!(!names.iter().any(|n| n == ALERT_FILE), "{names:?}");
}

// Denver at the provider without alerts gets the US alerts. While the
// alert request of its round runs, either the place changes to Leadville
// or the switch is turned off; the request then fails with a 503 and a
// wait. That failure belongs to a place or an alert provider that is no
// longer current: it is dropped, starts no wait, and writes no line to
// the log, which would otherwise report a failure that the applet
// ignored.
#[test]
fn an_alert_error_of_an_earlier_place_or_provider_writes_no_log_line() {
    let (forecast, file) = other_answer(OTHER_DENVER);
    let pairs = [(forecast.as_str(), file), (DENVER_ALERTS.0, PAUSE)];
    let now = Time::from_unix(dated(ONE_ALERT));
    let switched_off = Settings {
        alerts_with_other_sources: false,
        ..denver_with_us_alerts()
    };
    let changes = [
        ("a change of place", settings_listing(vec![leadville()])),
        ("the switch turned off", switched_off),
    ];
    for (label, change) in changes {
        let (mut refresh, _) = refresh_over(&pairs, None);
        let load = refresh.settings_changed(denver_with_us_alerts(), at(0));
        let round = refresh.finished(load.unwrap().run_at(now), at(0));
        let alerts = refresh.finished(round.unwrap().run_at(now), at(1)).unwrap();
        assert!(matches!(alerts.work, Work::Alerts), "{label}");
        let _ = refresh.settings_changed(change, at(2));
        let done = alerts.run_at(now);
        assert!(matches!(done.given, Given::Alerts(Err(_))), "{label}");

        crate::take_logged();
        let _ = refresh.finished(done, at(3));
        let logged = crate::take_logged();
        assert!(logged.is_empty(), "{label}: {logged:?}");
        assert!(refresh.alert_error().is_none(), "{label}");
        assert_eq!(refresh.alerts.wait(), None, "{label}");
    }
}

// Leadville is current at the default and its area is not known, while a
// wait that the US service asked for holds back the area checks for 600 s.
// The round that comes due after the load can ask nothing: with no model
// and no error, with an error alone, and with a model and an error, it
// makes no request, leaves the model, the error and the view as they were,
// and counts as one failed round whose wait is what is left of the hold.
#[test]
fn a_round_that_can_ask_nothing_changes_nothing_and_waits_for_the_hold() {
    let error = ProviderError::Service {
        status: 503,
        wait_seconds: None,
    };
    let states = [
        (None, None),
        (None, Some(error.clone())),
        (Some(crate::provider::sample_model()), Some(error)),
    ];
    for (model, error) in states {
        let (mut refresh, scenario) = refresh_over(&[], None);
        let load = refresh.settings_changed(current_at(vec![leadville()], 0), at(0));
        let done = load.unwrap().run_at(denver_now());
        refresh.data = Data::of(model.clone(), error.clone());
        refresh.check_step(at(0), CheckEvent::AreaServiceWait(600));
        let view = format!("{:?}", refresh.view_state());
        let failures = refresh.failures();

        let job = refresh.finished(done, at(100));
        let label = format!("model {}, error {error:?}", model.is_some());
        assert!(job.is_none(), "{label}: {job:?}");
        assert!(scenario.urls().is_empty(), "{label}");
        assert_eq!(refresh.model(), model.as_ref(), "{label}");
        assert_eq!(refresh.error(), error.as_ref(), "{label}");
        assert_eq!(format!("{:?}", refresh.view_state()), view, "{label}");
        assert_eq!(refresh.failures(), failures + 1, "{label}");
        let wait = refresh.schedule().wait_until();
        assert_eq!(wait, Some(Duration::from_secs(600)), "{label}");
    }
}

// The same hold of 600 s, but the round that can ask nothing ends at
// 100.4 s, as a round at a real boot time nearly always does. Its wait
// lasts at least until the hold ends: the round at its due time asks the
// area, and that first round that asked nothing stays the only failed one.
#[test]
fn a_round_that_can_ask_nothing_at_a_fraction_of_a_second_waits_out_the_hold() {
    let (mut refresh, scenario) = refresh_over(&[], None);
    let load = refresh.settings_changed(current_at(vec![leadville()], 0), at(0));
    let done = load.unwrap().run_at(denver_now());
    refresh.check_step(at(0), CheckEvent::AreaServiceWait(600));
    let failures = refresh.failures();

    let fraction = Duration::from_millis(100_400);
    let end = Clocks {
        boot: fraction,
        monotonic: fraction,
    };
    assert!(refresh.finished(done, end).is_none());
    assert_eq!(refresh.failures(), failures + 1);
    let due = refresh.schedule().due().expect("the next round is due");
    assert!(due >= Duration::from_secs(600), "due at {due:?}");

    let then = Clocks {
        boot: due,
        monotonic: due,
    };
    let job = refresh.poll(then).expect("the round at its due time");
    assert!(matches!(job.work, Work::Round), "{job:?}");
    assert!(job.ask_area, "{job:?}");
    assert_eq!(refresh.failures(), failures + 1);
    assert!(scenario.urls().is_empty());
}

// Denver at the provider without alerts, with the switch for the US
// alerts off so that no alert request follows a round. Its round ends with
// no forecast and no area answer, as a round that asked nothing would:
// once while the first model is awaited, and once while a model is shown.
// The model and the error stay as they were, with no error made up for
// the view, and the round counts as one failed round.
#[test]
fn a_round_that_ended_with_no_forecast_and_no_area_error_changes_no_data() {
    let (forecast, file) = other_answer(OTHER_DENVER);
    let (mut refresh, _) = refresh_over(&[(forecast.as_str(), file)], None);
    let now = Time::from_unix(dated(OTHER_DENVER));
    let settings = Settings {
        alerts_with_other_sources: false,
        refresh_minutes: 5,
        ..settings_listing(vec![denver(Some(OTHER), Area::Inside)])
    };
    let load = refresh.settings_changed(settings, at(0)).unwrap();
    let first = refresh.finished(load.run_at(now), at(0)).unwrap();
    let ask = |refresh: &mut Refresh, job: Job, label: &str| {
        assert!(matches!(job.work, Work::Round), "{label}: {job:?}");
        let mut done = job.run_at(now);
        done.given = Given::Round {
            area: None,
            forecast: None,
            used: None,
        };
        let shown = refresh.model().map(Forecast::fetched_at);
        let failures = refresh.failures();
        let _ = refresh.finished(done, at(1));
        assert_eq!(refresh.model().map(Forecast::fetched_at), shown, "{label}");
        assert_eq!(refresh.error(), None, "{label}");
        assert_eq!(refresh.failures(), failures + 1, "{label}");
    };
    ask(&mut refresh, first, "no model yet");

    let round = refresh.poll(at(600)).expect("the next round");
    assert!(refresh.finished(round.run_at(now), at(600)).is_none());
    assert!(refresh.model().is_some());
    let round = refresh.poll(at(1200)).expect("the round after it");
    ask(&mut refresh, round, "a model shown");
}

// Denver at the provider without alerts gets the US alerts, and a round
// leaves the alert file of the US service with one alert in it. At the
// next start the switch is turned off after the read of the cache files
// ended and before the refresh heard of it: the list of that read belongs
// to the US service, which no longer gives the place its alerts, so it is
// not held and the place shows that it has no alerts. Turned off and on
// again in that time, the switch has started over, and the list read
// before is dropped as well: the place waits for its next alert answer.
// The same start with the switch left on shows the list of the file.
#[test]
fn a_change_of_the_switch_during_the_read_of_the_files_drops_its_list() {
    let folder = scratch("alerts-switch-during-load");
    let (forecast, file) = other_answer(OTHER_DENVER);
    let pairs = [(forecast.as_str(), file), (DENVER_ALERTS.0, ONE_ALERT)];
    let wall = dated(ONE_ALERT);
    let on = denver_with_us_alerts();
    let off = Settings {
        alerts_with_other_sources: false,
        ..on.clone()
    };
    let (mut first, _) = refresh_over(&pairs, Some(folder.clone()));
    let load = first.settings_changed(on.clone(), at(0));
    drive_at(&mut first, load, at(0), wall);
    assert!(folder.join(ALERT_FILE).exists());

    let changes: [&[&Settings]; 3] = [&[], &[&off], &[&off, &on]];
    for change in changes {
        let (mut refresh, _) = refresh_over(&pairs, Some(folder.clone()));
        let load = refresh.settings_changed(on.clone(), at(0)).unwrap();
        let done = load.run_at(Time::from_unix(wall + 60));
        for settings in change {
            let _ = refresh.settings_changed((*settings).clone(), at(1));
        }
        let _ = refresh.finished(done, at(2));
        let label = change.len();
        assert_eq!(refresh.alerts().is_some(), change.is_empty(), "{label}");
        let unsupported = matches!(refresh.alerts, PlaceAlerts::NotSupported(_));
        assert_eq!(unsupported, change.len() == 1, "{label}");
    }
}

// Denver inside the US area holds an alert list and an alert error. Each
// way the alerts start over drops both and raises the number that every
// alert job carries, so that an answer of a job started before it is
// dropped: a restore of the defaults, the reading of settings with no
// place, a change of place, and the switch for the alerts of another
// provider turned off.
#[test]
fn each_start_over_of_the_alerts_drops_them_and_raises_their_number() {
    let (mut refresh, _) = refresh_over(&[], None);
    let denver_us = settings_listing(vec![denver(None, Area::Inside)]);
    let lent_off = Settings {
        alerts_with_other_sources: false,
        ..denver_with_us_alerts()
    };
    let steps: [(&str, Option<Settings>); 5] = [
        ("restore", None),
        ("no place", Some(Settings::default())),
        ("change of place", Some(settings_listing(vec![leadville()]))),
        ("another provider", Some(denver_with_us_alerts())),
        ("switch off", Some(lent_off)),
    ];
    let _ = refresh.settings_changed(denver_us.clone(), at(0));
    for (label, settings) in steps {
        if label != "switch off" {
            let _ = refresh.settings_changed(denver_us.clone(), at(0));
        }
        let list = AlertList {
            fetched_at: Time::from_unix(0),
            fresh_until: Time::from_unix(600),
            source: "test",
            alerts: Vec::new(),
        };
        refresh.hold_alerts(Some(list), Some(ProviderError::Data("bad".to_owned())));
        assert!(refresh.alert_error().is_some(), "{label}");
        let before = refresh.alerts_number;
        match settings {
            None => {
                refresh.restore(Settings::default(), at(1));
            }
            Some(settings) => {
                let _ = refresh.settings_changed(settings, at(1));
            }
        }
        assert!(refresh.alerts_number > before, "{label}");
        assert!(refresh.alerts().is_none(), "{label}");
        assert!(refresh.alert_error().is_none(), "{label}");
    }
}

/// Runs one round of Denver at the default, inside the US service's area,
/// whose alert answer holds one alert, at the time of that answer, with
/// the cache files in a new folder named `name`. Gives the folder and the
/// ID of the alert.
fn denver_alert_files(name: &str) -> (std::path::PathBuf, String) {
    let folder = scratch(name);
    let mut pairs = DENVER.to_vec();
    pairs.push((DENVER_ALERTS.0, ONE_ALERT));
    let (mut refresh, _) = refresh_over(&pairs, Some(folder.clone()));
    let load = refresh.settings_changed(settings_listing(vec![denver(None, Area::Inside)]), at(0));
    drive_at(&mut refresh, load, at(0), dated(ONE_ALERT));
    let id = refresh.alerts().expect("the alert list").alerts[0]
        .id
        .clone();
    assert!(folder.join(POINT_FILE).exists());
    assert!(folder.join(ALERT_FILE).exists());
    (folder, id)
}

// At start, the alert file of the US service holds one alert of Denver,
// and the set of read alerts holds that alert and one more of Denver that
// the file no longer holds. Denver at the default, with its area inside,
// and with its area not known but a usable point file, shows the alert of
// the file as soon as the read of the cache files ends, before any
// request; the set then forgets the alert that is gone and keeps the other.
#[test]
fn the_alert_file_at_start_shows_its_alerts_and_updates_the_read_ones() {
    for (name, area) in [
        ("alerts-start-inside", Area::Inside),
        ("alerts-start-not-known", Area::Unknown),
    ] {
        let (folder, id) = denver_alert_files(name);
        let mut pairs = DENVER.to_vec();
        pairs.push((DENVER_ALERTS.0, ONE_ALERT));
        let (mut refresh, scenario) = refresh_over(&pairs, Some(folder));
        let mut viewed = Viewed::default();
        viewed.insert(&id, "39.74,-104.99");
        viewed.insert("gone", "39.74,-104.99");
        refresh.start_viewed(viewed);
        let now = Time::from_unix(dated(ONE_ALERT) + 60);
        let load = refresh.settings_changed(settings_listing(vec![denver(None, area)]), at(0));
        let _ = refresh.finished(load.unwrap().run_at(now), at(0));
        assert!(scenario.urls().is_empty(), "{name}");
        let active: Vec<String> = refresh
            .active_alerts(now)
            .into_iter()
            .map(|a| a.id.clone())
            .collect();
        assert_eq!(active, std::slice::from_ref(&id), "{name}");
        assert!(refresh.viewed().contains(&id), "{name}");
        assert!(!refresh.viewed().contains("gone"), "{name}");
        assert_eq!(refresh.viewed_state().change(), Some(1), "{name}");
    }
}

// The step of the source and the area of one place, on its own.

use crate::places::{EntryOf, Source, SourceArea, SourceEffects, SourceEvent, source_step};

/// The source of the US service, the one provider that has no forecast
/// outside its area.
fn us() -> Source {
    Source::Named(SOURCES[0])
}

/// The states of one entry: the default and each provider, with each
/// area, except the US service outside its area, which no step gives.
fn entry_states() -> Vec<SourceArea> {
    let sources = [Source::Default, us(), Source::Named(OTHER)];
    let areas = [Area::Unknown, Area::Inside, Area::Outside];
    sources
        .into_iter()
        .flat_map(|source| areas.map(|area| SourceArea { source, area }))
        .filter(|state| {
            *state
                != SourceArea {
                    source: us(),
                    area: Area::Outside,
                }
        })
        .collect()
}

/// Every event of the step: each source for a new place, each kind of
/// read with each area, each choice of source and each answer of the
/// area. `met-office` stands for a source that this version does not know.
fn entry_events() -> Vec<SourceEvent<'static>> {
    let texts = [None, Some(SOURCES[0]), Some(OTHER)];
    let areas = [Area::Unknown, Area::Inside, Area::Outside];
    let mut events: Vec<SourceEvent> = texts.into_iter().map(SourceEvent::Added).collect();
    for text in [None, Some(SOURCES[0]), Some(OTHER), Some("met-office")] {
        events.extend(areas.map(|area| SourceEvent::Read(text, area)));
    }
    events.extend(texts.map(SourceEvent::Chosen));
    events.extend([Area::Inside, Area::Outside].map(SourceEvent::AreaAnswered));
    events
}

/// The four ways an entry stands among the settings: current or not, with
/// the switch of the alerts with other sources on or off.
fn entry_ofs() -> [EntryOf; 4] {
    [(true, true), (true, false), (false, true), (false, false)].map(|(current, with_others)| {
        EntryOf {
            current,
            with_others,
        }
    })
}

/// The source that a text of the file or of a choice names, when it names
/// a provider of this version.
fn named(text: Option<&str>) -> Option<Source> {
    match text {
        None => Some(Source::Default),
        Some(text) => SOURCES
            .iter()
            .find(|s| **s == text)
            .map(|s| Source::Named(s)),
    }
}

/// What a read gives, whatever the entry was before: its case of
/// `by_table`, the state, and whether a line is logged.
fn read_by_table(text: Option<&str>, area: Area) -> (u8, SourceArea, bool) {
    match named(text) {
        Some(source) if !(source == us() && area == Area::Outside) => {
            (3, SourceArea { source, area }, false)
        }
        _ => (
            4,
            SourceArea {
                source: Source::Default,
                area,
            },
            true,
        ),
    }
}

/// What `event` gives from `state`, written out apart from the step
/// itself, one case after the other, so that the test can hold the step
/// against it: the number of the case, the next state and the effects.
/// The number serves only to show that the test met every case. Case 0
/// is an event for an entry that does not exist, which changes nothing.
fn by_table(
    state: Option<SourceArea>,
    event: SourceEvent,
    of: EntryOf,
) -> (u8, Option<SourceArea>, SourceEffects) {
    let provider = |s: SourceArea| crate::provider::provider_of(s.source.text(), s.area);
    let alerts =
        |s: SourceArea| crate::provider::alert_provider_of(provider(s), s.area, of.with_others);
    // The alert source of rows 9 and 11: the provider of the alerts, or for
    // a place with a forecast provider and none of alerts, the statement.
    let alert_source = |s: SourceArea| match (provider(s), alerts(s)) {
        (Some(forecast), None) => (
            None,
            Some(crate::provider::unsupported_statement(
                forecast,
                s.area,
                of.with_others,
            )),
        ),
        (_, alerts) => (alerts, None),
    };
    let mut effects = SourceEffects::default();
    let (row, next) = match (state, event) {
        (None, SourceEvent::Added(text)) => {
            effects.write = true;
            let source = named(text).unwrap();
            let row = if source == Source::Default { 1 } else { 2 };
            (
                row,
                SourceArea {
                    source,
                    area: Area::Unknown,
                },
            )
        }
        (_, SourceEvent::Read(text, area)) => {
            let (row, next, logged) = read_by_table(text, area);
            effects.log = logged.then(String::new);
            (if state.is_some() { 13 } else { row }, next)
        }
        (None, _) => return (0, None, effects),
        (Some(s), SourceEvent::Added(_)) => (14, s),
        (Some(s), SourceEvent::Chosen(text)) => {
            let chosen = named(text).unwrap();
            if chosen == s.source {
                (5, s)
            } else if chosen == us() && s.area == Area::Outside {
                (7, s)
            } else {
                effects.write = true;
                let next = SourceArea {
                    source: chosen,
                    ..s
                };
                effects.provider_changed = of.current && provider(next) != provider(s);
                (6, next)
            }
        }
        (Some(s), SourceEvent::AreaAnswered(area)) => {
            if area == s.area {
                (8, s)
            } else {
                effects.write = true;
                let (row, next) = match s.source {
                    Source::Default if s.area == Area::Unknown => (9, SourceArea { area, ..s }),
                    Source::Default => (10, SourceArea { area, ..s }),
                    named if named == us() && area == Area::Outside => (
                        12,
                        SourceArea {
                            source: Source::Default,
                            area,
                        },
                    ),
                    _ => (11, SourceArea { area, ..s }),
                };
                effects.provider_changed = of.current && matches!(row, 10 | 12);
                effects.alert_provider_changed =
                    of.current && matches!(row, 9 | 11) && alert_source(next) != alert_source(s);
                (row, next)
            }
        }
    };
    (row, Some(next), effects)
}

/// The step's effects with the log line taken only as there or not, as
/// `by_table` gives it.
fn shape(mut effects: SourceEffects) -> SourceEffects {
    effects.log = effects.log.map(|_| String::new());
    effects
}

// The step of the source and the area, from no entry and from each state,
// for every event and every way the entry stands, gives the next state
// and the effects of the case of `by_table` that it meets: the write, a
// change of provider or of alert provider for the current place only, and
// the log line of a read that drops its source. Every case is met. A read
// of each kind gives from every state the state it gives from no entry,
// so the file's entry always takes the place of what the entry was.
#[test]
fn each_row_of_the_source_and_area_gives_its_state_and_effects() {
    let mut met = std::collections::BTreeSet::new();
    let states: Vec<Option<SourceArea>> = std::iter::once(None)
        .chain(entry_states().into_iter().map(Some))
        .collect();
    for state in &states {
        for event in entry_events() {
            for of in entry_ofs() {
                let (row, want, effects) = by_table(*state, event, of);
                let (got, got_effects) = source_step(*state, event, of);
                let label = format!("row {row}: {state:?} {event:?} {of:?}");
                assert_eq!(got, want, "{label}");
                assert_eq!(shape(got_effects), effects, "{label}");
                met.insert(row);
            }
        }
    }
    assert_eq!(met, (0..=14).collect(), "rows met");
    for text in [None, Some(SOURCES[0]), Some(OTHER), Some("met-office")] {
        for area in [Area::Unknown, Area::Inside, Area::Outside] {
            let read = SourceEvent::Read(text, area);
            let from_none = source_step(None, read, EntryOf::default());
            for state in entry_states() {
                assert_eq!(
                    source_step(Some(state), read, EntryOf::default()),
                    from_none,
                    "{state:?} {read:?}"
                );
            }
        }
    }
}

// One case for each rule that no step may break: no step gives the US
// service outside its area; a choice or an answer never makes a known
// area unknown again, also with an answer that says nothing; choosing the
// entry's own source and an answer equal to its area write nothing; the
// first area of a current place at the default is no change of provider;
// a choice or an answer that changes the current place's provider says so,
// and for another place says nothing; a read writes nothing.
#[test]
fn no_step_of_the_source_and_area_breaks_a_rule() {
    let us_outside = SourceArea {
        source: us(),
        area: Area::Outside,
    };
    let current = EntryOf {
        current: true,
        with_others: true,
    };
    let other = EntryOf {
        current: false,
        with_others: true,
    };
    for state in std::iter::once(None).chain(entry_states().into_iter().map(Some)) {
        for event in entry_events() {
            for of in entry_ofs() {
                let (next, effects) = source_step(state, event, of);
                assert_ne!(next, Some(us_outside), "{state:?} {event:?}");
                if matches!(event, SourceEvent::Read(..)) {
                    assert!(!effects.write, "a read wrote: {state:?} {event:?}");
                }
            }
        }
    }
    for state in entry_states() {
        let answers = [Area::Unknown, Area::Inside, Area::Outside].map(SourceEvent::AreaAnswered);
        let choices = [None, Some(SOURCES[0]), Some(OTHER)].map(SourceEvent::Chosen);
        for event in answers.into_iter().chain(choices) {
            let (next, _) = source_step(Some(state), event, current);
            if state.area != Area::Unknown {
                assert_ne!(next.unwrap().area, Area::Unknown, "{state:?} {event:?}");
            }
        }
        let own = SourceEvent::Chosen(state.source.text());
        assert_eq!(
            source_step(Some(state), own, current),
            (Some(state), SourceEffects::default())
        );
        let same = SourceEvent::AreaAnswered(state.area);
        assert_eq!(
            source_step(Some(state), same, current),
            (Some(state), SourceEffects::default())
        );
    }
    let waiting = SourceArea {
        source: Source::Default,
        area: Area::Unknown,
    };
    for area in [Area::Inside, Area::Outside] {
        let (_, effects) = source_step(Some(waiting), SourceEvent::AreaAnswered(area), current);
        assert!(effects.write && !effects.provider_changed, "{area:?}");
    }
    let inside = SourceArea {
        source: Source::Default,
        area: Area::Inside,
    };
    let us_inside = SourceArea {
        source: us(),
        area: Area::Inside,
    };
    let changes = [
        (inside, SourceEvent::Chosen(Some(OTHER))),
        (inside, SourceEvent::AreaAnswered(Area::Outside)),
        (us_inside, SourceEvent::AreaAnswered(Area::Outside)),
    ];
    for (state, event) in changes {
        let (_, effects) = source_step(Some(state), event, current);
        assert!(
            effects.write && effects.provider_changed,
            "{state:?} {event:?}"
        );
        let (_, effects) = source_step(Some(state), event, other);
        assert!(
            effects.write && !effects.provider_changed,
            "{state:?} {event:?}"
        );
        assert!(!effects.alert_provider_changed, "{state:?} {event:?}");
    }
}

// The current place at the default with its area not known hears that it
// is outside the US area: it gets its first forecast provider, which has
// no alerts, so it has no alert provider before or after, yet the popup
// must now show the statement of a place without alerts, and the step
// gives a change of the alert source. A place at the other provider whose
// area turns out inside, with the switch that lends US alerts off, keeps
// no alert provider too, but its statement now names that switch, which
// is also a change. The same place found outside keeps its statement, and
// the step gives no change.
#[test]
fn an_area_answer_that_changes_only_the_statement_changes_the_alert_source() {
    let current = |with_others| EntryOf {
        current: true,
        with_others,
    };
    let waiting = SourceArea {
        source: Source::Default,
        area: Area::Unknown,
    };
    let other = SourceArea {
        source: named(Some(OTHER)).unwrap(),
        area: Area::Unknown,
    };
    let cases = [
        (waiting, Area::Outside, true, true),
        (other, Area::Inside, false, true),
        (other, Area::Outside, false, false),
    ];
    for (state, area, with_others, changed) in cases {
        let (_, effects) = source_step(
            Some(state),
            SourceEvent::AreaAnswered(area),
            current(with_others),
        );
        assert!(
            effects.write && !effects.provider_changed,
            "{state:?} {area:?}"
        );
        assert_eq!(
            effects.alert_provider_changed, changed,
            "{state:?} {area:?}"
        );
    }
}

/// A transport that never gets an answer, as with no network.
struct NoNetwork;

impl Transport for NoNetwork {
    fn get(&self, url: &str, _: &[(&str, &str)]) -> Result<Response, TransportError> {
        Err(TransportError::Network(format!("{url}: no answer")))
    }
}

// Denver, current at the default with its area not known: its round asks
// the point request first, and that request gets no answer, times out,
// gets a 503 or gets a 200 whose body does not read. None of these says
// where the place is, so the round fails, nothing is written, and the
// entry stays at the default with its area still to be asked.
#[test]
fn an_area_check_with_no_answer_that_says_leaves_the_entry_as_it_was() {
    // The answers written by hand sit beside the timeout.
    let hand = TIMEOUT.rsplit_once('/').unwrap().0;
    let answers = [
        None,
        Some(TIMEOUT.to_owned()),
        Some(format!("{hand}/unavailable-503")),
        Some(format!("{hand}/forecast-truncated")),
    ];
    for answer in answers {
        let mut refresh = match &answer {
            Some(file) => refresh_over(&[(POINTS, file.as_str())], None).0,
            None => Refresh::with_providers(
                Providers::over(Box::new(NoNetwork), Box::new(NoNetwork)),
                None,
            ),
        };
        let start = settings_listing(vec![denver(None, Area::Unknown)]);
        let load = refresh.settings_changed(start.clone(), at(0));
        let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
        assert_eq!(ran, ["load", "round"], "{answer:?}");
        assert!(refresh.error().is_some(), "{answer:?}");
        assert!(refresh.take_writes().is_empty(), "{answer:?}");
        assert_eq!(
            refresh.settings().unwrap().places,
            start.places,
            "{answer:?}"
        );
    }
}

// Denver, current at the US service with its area known inside, has a
// round whose point request answers 404, as for a place outside. That one
// answer gives Denver the default and the area outside in one write, and
// the round of the other provider follows, with no second point request.
#[test]
fn a_404_of_the_round_of_a_place_at_the_us_service_moves_it_in_one_write() {
    let forecast = other_answer(OTHER_DENVER);
    let pairs = [(POINTS, OUTSIDE_404), (forecast.0.as_str(), forecast.1)];
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let start = settings_listing(vec![denver(Some(SOURCES[0]), Area::Inside)]);
    let load = refresh.settings_changed(start, at(0));
    let ran = drive_at(&mut refresh, load, at(0), dated(forecast.1));
    assert_eq!(ran, ["load", "round", "round"]);
    assert_eq!(scenario.urls(), [POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    let writes = refresh.take_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0].places.as_ref().unwrap(),
        &[denver(None, Area::Outside)]
    );
    assert_eq!(
        refresh.current_provider(),
        index_of(&refresh.providers, Some(OTHER))
    );
}

// A new place handed a source for new places that names no provider of
// this version: the read of that key never gives one, so a debug build
// stops at the caller instead of taking the default with no log line.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a new place at the source")]
fn a_new_place_at_a_source_that_names_no_provider_stops_a_debug_build() {
    let _ = source_step(
        None,
        SourceEvent::Added(Some("met-office")),
        EntryOf::default(),
    );
}

// An entry of the list whose source names no provider of this version:
// every entry of the settings was read or made by the step, so a debug
// build stops where the state of such an entry is asked.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "an entry at the source")]
fn the_state_of_an_entry_at_a_source_that_names_no_provider_stops_a_debug_build() {
    let _ = places::state_of(&denver(Some("met-office"), Area::Inside));
}

/// The place text of London, which lies outside the area of the US
/// service.
const LONDON: &str = "51.51,-0.13";

/// A day of the boot clock, in seconds: how long a place held outside
/// waits before it asks its area again.
const DAY: u64 = 86_400;

/// The answers of a round of Denver, with its alerts, and `london` as the
/// answer of the point request of London.
fn denver_and_london(london: &str) -> Vec<(&str, &str)> {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((LONDON_POINTS, london));
    pairs
}

/// Denver, current at the default inside the area, and London at the
/// default in the area `london`.
fn denver_then_london(london: Area) -> Settings {
    settings_listing(vec![denver(None, Area::Inside), self::london(None, london)])
}

// Denver at the default with its area not known, at the default inside
// the area, and at the US service inside it: the point request of its
// round gets a 404 that names a missing resource, not a place outside. The
// round fails as after any service error, with the wait of a failed round
// and not of a day; nothing is written, the source, the area and the
// provider stay, and the place whose area was not known asks it again at
// the next round. Leadville, another place at the default whose area is
// not known, gets the same 404 to its check and stays to be asked.
#[test]
fn a_404_that_names_no_place_outside_changes_no_area() {
    let service = ProviderError::Service {
        status: 404,
        wait_seconds: None,
    };
    let starts = [
        denver(None, Area::Unknown),
        denver(None, Area::Inside),
        denver(Some(SOURCES[0]), Area::Inside),
    ];
    for start in starts {
        let pairs = [(POINTS, NOT_FOUND_404), DENVER_ALERTS];
        let (mut refresh, scenario) = refresh_over(&pairs, None);
        let settings = settings_listing(vec![start.clone()]);
        let load = refresh.settings_changed(settings.clone(), at(0));
        let provider = refresh.current_provider();
        let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
        assert_eq!(ran[..2], ["load", "round"], "{start:?}");
        assert_eq!(scenario.urls()[0], POINTS, "{start:?}");
        assert_eq!(refresh.error(), Some(&service), "{start:?}");
        assert_eq!(refresh.failures(), 1, "{start:?}");
        let due = refresh.due(at(0)).unwrap();
        assert!(due < Duration::from_secs(DAY), "{start:?} {due:?}");
        assert!(refresh.take_writes().is_empty(), "{start:?}");
        assert_eq!(refresh.settings().unwrap().places, settings.places);
        assert_eq!(refresh.current_provider(), provider, "{start:?}");
        let unknown = start.area == Area::Unknown;
        assert_eq!(refresh.may_ask_area(at(0)), unknown, "{start:?}");
    }

    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.push((LEADVILLE[0].0, NOT_FOUND_404));
    let (mut refresh, _) = refresh_over(&pairs, None);
    let settings = settings_listing(vec![denver(None, Area::Inside), leadville()]);
    let load = refresh.settings_changed(settings.clone(), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts", "check"]);
    assert!(refresh.take_writes().is_empty());
    assert_eq!(refresh.settings().unwrap().places, settings.places);
    let leadville = leadville().place().unwrap().text;
    assert_eq!(refresh.area_asks(at(0)), [leadville]);
}

// London, at the default and held outside, is read from the file at the
// start: it asks its area once after the start, with the boot clock at 0
// or at 60 s. Each answer outside keeps the area with no write and counts
// a day again: London is not asked 86399 s after it and is asked at
// 86400 s, while the poll that lists it changes nothing. A reading of the
// file that keeps the area starts no day. A failed check leaves London to
// be asked after the next round, and an answer inside then gives it the
// area inside and the US service, in one write.
#[test]
fn a_place_held_outside_asks_its_area_again_a_day_after_each_answer() {
    let (mut refresh, turns) = refresh_in_turns();
    let wall = denver_now().unix();
    turns.serve(&denver_and_london(OUTSIDE_404));
    let held = denver_then_london(Area::Outside);
    let load = refresh.settings_changed(held.clone(), at(0));
    assert_eq!(refresh.area_asks(at(0)), [LONDON]);
    assert_eq!(refresh.area_asks(at(60)), [LONDON]);
    let ran = drive_at(&mut refresh, load, at(60), wall);
    assert_eq!(ran, ["load", "round", "alerts", "check"]);
    assert!(refresh.take_writes().is_empty());

    let first = 60;
    assert!(refresh.area_asks(at(first + DAY - 1)).is_empty());
    assert_eq!(refresh.area_asks(at(first + DAY)), [LONDON]);
    assert_eq!(refresh.settings().unwrap().places, held.places);
    assert!(refresh.take_writes().is_empty());

    let second = first + DAY;
    let round = refresh.poll(at(second));
    let ran = drive_at(&mut refresh, round, at(second), wall);
    assert_eq!(ran, ["round", "alerts", "check"]);
    assert!(refresh.take_writes().is_empty());
    assert!(refresh.area_asks(at(second + DAY - 1)).is_empty());

    let reading = refresh.settings_changed(held.clone(), at(second + 100));
    assert!(drive_at(&mut refresh, reading, at(second + 100), wall).is_empty());
    assert_eq!(refresh.area_asks(at(second + DAY)), [LONDON]);

    let third = second + DAY;
    turns.serve(&denver_and_london(TIMEOUT));
    let round = refresh.poll(at(third));
    let ran = drive_at(&mut refresh, round, at(third), wall);
    assert_eq!(ran, ["round", "alerts", "check"]);
    assert!(refresh.take_writes().is_empty());
    assert_eq!(refresh.area_asks(at(third)), [LONDON]);

    turns.serve(&denver_and_london(LEADVILLE[0].1));
    let check = refresh.slot_freed(at(third + 1), false);
    let ran = drive_at(&mut refresh, check, at(third + 1), wall);
    assert_eq!(ran, ["check"]);
    let writes = refresh.take_writes();
    assert_eq!(writes.len(), 1);
    let inside = denver_then_london(Area::Inside);
    assert_eq!(writes[0].places.as_ref(), Some(&inside.places));
    let london = &refresh.settings().unwrap().places[1];
    let state = places::state_of(london);
    assert_eq!(
        refresh.providers.of(state.source.text(), state.area),
        index_of(&refresh.providers, Some(SOURCES[0]))
    );
    assert!(refresh.area_asks(at(third + 2 * DAY)).is_empty());
}

// London at the default inside the area is listed after Denver. A reading
// of the file that holds London outside, as another applet wrote it after
// an answer, starts the day of that answer: London is not asked 86399 s
// after the reading, and is asked at 86400 s.
#[test]
fn a_reading_that_puts_a_place_outside_starts_its_day() {
    let (mut refresh, _) = refresh_over(&denver_and_london(OUTSIDE_404), None);
    let wall = denver_now().unix();
    let load = refresh.settings_changed(denver_then_london(Area::Inside), at(0));
    let ran = drive_at(&mut refresh, load, at(0), wall);
    assert_eq!(ran, ["load", "round", "alerts"]);
    let reading = refresh.settings_changed(denver_then_london(Area::Outside), at(500));
    assert!(drive_at(&mut refresh, reading, at(500), wall).is_empty());
    assert!(refresh.area_asks(at(500 + DAY - 1)).is_empty());
    assert_eq!(refresh.area_asks(at(500 + DAY)), [LONDON]);
}

// London, current at the default and held outside, has the other provider.
// Its first round after the start asks its area by a request of its own
// before the forecast; a check that gets no answer fails nothing, and the
// forecast of the other provider is shown. The next round asks the area
// again, and its answer outside keeps the place with no write: the rounds
// within a day of that answer ask only the forecast, and the first round a
// day after it asks the area again.
#[test]
fn the_current_place_held_outside_asks_its_area_by_its_own_request() {
    let forecast = other_answer(OTHER_LONDON);
    let wall = dated(forecast.1);
    let (mut refresh, turns) = refresh_in_turns();
    let pairs = |points| vec![(LONDON_POINTS, points), (forecast.0.as_str(), forecast.1)];
    let served = turns.serve(&pairs(TIMEOUT));
    let held = settings_listing(vec![london(None, Area::Outside)]);
    let load = refresh.settings_changed(held.clone(), at(0));
    let ran = drive_at(&mut refresh, load, at(0), wall);
    assert_eq!(ran, ["load", "round"]);
    assert_eq!(served.urls(), [LONDON_POINTS, forecast.0.as_str()]);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    assert_eq!(refresh.failures(), 0);

    // The rounds come at least the 15 minutes of the default interval
    // apart.
    let mut asked_at = Vec::new();
    for second in [900, 1800, 900 + DAY] {
        let served = turns.serve(&pairs(OUTSIDE_404));
        let round = refresh.poll(at(second));
        let ran = drive_at(&mut refresh, round, at(second), wall);
        assert_eq!(ran, ["round"], "{second}");
        if served.urls().iter().any(|url| url == LONDON_POINTS) {
            asked_at.push(second);
        }
        if second == 900 {
            assert!(!refresh.may_ask_area(at(900 + DAY - 1)));
            assert!(refresh.may_ask_area(at(900 + DAY)));
        }
    }
    assert_eq!(asked_at, [900, 900 + DAY]);
    assert!(refresh.take_writes().is_empty());
    assert_eq!(refresh.settings().unwrap().places, held.places);
    assert_eq!(
        refresh.current_provider(),
        index_of(&refresh.providers, Some(OTHER))
    );
}

/// Twelve usable places of a list edited by hand, all inside the US
/// service's area, the one at `index` being Denver.
fn twelve_with_denver_at(index: usize) -> Vec<PlaceEntry> {
    (0..12)
        .map(|n| {
            if n == index {
                denver(None, Area::Inside)
            } else {
                entry(
                    &format!("Place {n}"),
                    30.0 + n as f64,
                    -90.0,
                    None,
                    Area::Inside,
                )
            }
        })
        .collect()
}

// A `places` file of twelve usable entries, edited by hand, whose eleventh
// is the current place, and one of twelve that lacks the current place:
// each gives a list of ten, the current place first with the name it was
// chosen with, at the default with its area not known, then the first
// nine entries of the file. The current place's area is the one to ask,
// and making another row current writes the list as it is shown. A file
// of ten entries with the current place last gives those ten as they are.
#[test]
fn a_current_place_past_the_tenth_entry_is_put_first() {
    let chosen = |list: Vec<PlaceEntry>, index: usize| Settings {
        place_name: Some("Chosen".to_owned()),
        ..current_at(list, index)
    };
    let missing = Settings {
        places: (0..12)
            .map(|n| {
                entry(
                    &format!("Place {n}"),
                    30.0 + n as f64,
                    -90.0,
                    None,
                    Area::Inside,
                )
            })
            .collect(),
        ..chosen(twelve_with_denver_at(0), 0)
    };
    for (label, settings) in [
        ("the eleventh", chosen(twelve_with_denver_at(10), 10)),
        ("none of them", missing),
    ] {
        let first = PlaceEntry {
            name: Some("Chosen".to_owned()),
            ..denver(None, Area::Unknown)
        };
        let mut expected = vec![first];
        expected.extend(settings.places.iter().take(9).cloned());
        let shown = places::my_places(&settings);
        assert_eq!(shown, expected, "{label}");
        assert_eq!(places::area_asks(&settings), ["39.74,-104.99"], "{label}");
        match places::act(&settings, places::Action::Choose(1)) {
            places::Outcome::Write(write) => assert_eq!(write.places, Some(shown), "{label}"),
            outcome => panic!("{label}: {outcome:?}"),
        }
    }

    let ten = current_at(twelve_with_denver_at(9)[..10].to_vec(), 9);
    assert_eq!(places::my_places(&ten), ten.places);
    match places::act(&ten, places::Action::Choose(0)) {
        places::Outcome::Write(write) => assert_eq!(write.places, None),
        outcome => panic!("{outcome:?}"),
    }
}

// Denver is the current place and the eleventh entry of a hand-edited list
// of twelve. The refresh gives it the default, asks its area by the point
// request first, and goes on with the US service from the answer, so the
// forecast comes and the alerts are asked.
#[test]
fn a_current_place_past_the_tenth_entry_gets_its_forecast() {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(current_at(twelve_with_denver_at(10), 10), at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts"]);
    assert_eq!(scenario.urls()[0], POINTS);
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
    let settings = refresh.settings().unwrap();
    assert_eq!(places::provider(settings), Some(SOURCES[0]));
}

// A hand-edited `places` file whose current entry, Denver, names a source
// that no provider of this build has, with its area known inside, is read
// as the applet reads it. The source is dropped to the default, so the
// place keeps a provider: its round asks the US service and the forecast
// comes, and it never waits with no request as a place with no entry does.
#[test]
fn a_current_entry_whose_source_names_no_provider_gets_its_forecast() {
    let folder = scratch("source-of-no-provider");
    let list = [denver(Some("no-such-provider"), Area::Inside)];
    std::fs::write(folder.join("places"), ron::to_string(&list[..]).unwrap()).unwrap();
    let (read, _) = Settings::read(&folder);
    let _ = crate::take_logged();
    assert_eq!(read.places[0].source, None);
    let settings = Settings {
        places: read.places,
        ..current_at(list.to_vec(), 0)
    };
    assert_eq!(places::provider(&settings), Some(SOURCES[0]));

    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let (mut refresh, scenario) = refresh_over(&pairs, None);
    let load = refresh.settings_changed(settings, at(0));
    let ran = drive_at(&mut refresh, load, at(0), denver_now().unix());
    assert_eq!(ran, ["load", "round", "alerts"]);
    assert!(!scenario.urls().is_empty());
    assert!(refresh.model().is_some());
    assert!(refresh.error().is_none());
}
