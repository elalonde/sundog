//! Tests of a change of place while a round of the old place still waits
//! for an answer, or has not sent its first request yet.

use super::Nws;
use super::round::tests::{
    ALERTS, DENVER, Desk, FORECAST, GRIDDATA, HOURLY, POINTS, STATIONS, denver_now,
};
use crate::config::Settings;
use crate::disk_cache::DiskCache;
use crate::provider::{Area, Provider, Providers, SOURCES};
use crate::refresh::Refresh;
use crate::refresh::tests::{at, denver_settings};
use crate::test_places::{entry, settings_listing};
use crate::testing::{Scenario, scratch};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The Leadville round, each URL with its recorded answer.
pub(crate) const LEADVILLE: [(&str, &str); 6] = [
    (
        "https://api.weather.gov/points/39.25,-106.29",
        "nws/leadville/points",
    ),
    (
        "https://api.weather.gov/gridpoints/PUB/40,114/forecast",
        "nws/leadville/forecast",
    ),
    (
        "https://api.weather.gov/gridpoints/PUB/40,114/forecast/hourly",
        "nws/leadville/hourly",
    ),
    (
        "https://api.weather.gov/gridpoints/PUB/40,114",
        "nws/leadville/griddata",
    ),
    (
        "https://api.weather.gov/gridpoints/PUB/40,114/stations",
        "nws/leadville/stations",
    ),
    (
        "https://api.weather.gov/stations/KLXV/observations/latest",
        "nws/leadville/observation-klxv",
    ),
];

/// The alert request of Leadville, answered with the Denver answer that has
/// no alert.
pub(crate) const LEADVILLE_ALERTS: (&str, &str) = (
    "https://api.weather.gov/alerts/active?point=39.25,-106.29",
    "alerts/live/denver-none",
);

pub(super) fn leadville_settings() -> Settings {
    Settings {
        latitude: Some(39.25),
        longitude: Some(-106.29),
        ..Settings::default()
    }
}

/// Every file of the cache folder with its bytes.
pub(super) fn files_in(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(folder)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().into_string().unwrap(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

// The Denver round waits on its first answer when the place changes to
// Leadville. The Leadville round starts at once, without waiting for it,
// and empties the memory cache; it ends with the Leadville model and its
// files. When the held Denver answer comes and that round ends, its result
// is dropped: the memory cache, the disk files and the model stay those of
// Leadville, and it counts as no round, neither a success nor a failure.
#[test]
fn a_new_place_drops_the_round_that_was_running() {
    let mut pairs = DENVER.to_vec();
    pairs.extend(LEADVILLE);
    pairs.push(LEADVILLE_ALERTS);
    // The first request for the Denver point waits until the test lets it
    // go, as on a slow server.
    let desk = Desk::new(Scenario::new(&pairs));
    let (arrival, release) = desk.hold_next(POINTS);
    let provider = Arc::new(Nws::new(desk.transport()));
    let folder = scratch("place-change").join("cache");
    let disk = DiskCache::new(folder.clone(), provider.identity());
    let mut refresh = Refresh::new(provider, Some(disk));
    let now = denver_now();

    let load = refresh.settings_changed(denver_settings(), at(0)).unwrap();
    let denver_round = refresh.finished(load.run_at(now), at(0)).unwrap();
    let held = std::thread::spawn(move || denver_round.run_at(now));
    arrival
        .recv_timeout(Duration::from_secs(5))
        .expect("the Denver round asked for its points");

    let leadville_round = refresh
        .settings_changed(leadville_settings(), at(1))
        .expect("the new place waited for the round that was running");
    let alerts = refresh
        .finished(leadville_round.run_at(now), at(2))
        .expect("the Leadville round goes on with its alert request");
    let next = refresh.finished(alerts.run_at(now), at(2));
    assert!(next.is_none());
    let model = refresh
        .model()
        .expect("the Leadville round made a model")
        .clone();
    assert_eq!(model.nearby.as_deref(), Some("Leadville, CO"));
    assert!(refresh.kept(LEADVILLE[0].0).is_some());
    let files = files_in(&folder);
    assert!(!files.is_empty());
    let due = refresh.due(at(3));

    release.send(()).unwrap();
    let late = held.join().unwrap();
    let next = refresh.finished(late, at(3));
    assert!(next.is_none());
    assert_eq!(refresh.model(), Some(&model));
    assert_eq!(refresh.error(), None);
    assert!(refresh.kept(POINTS).is_none());
    assert!(refresh.kept(LEADVILLE[0].0).is_some());
    assert_eq!(files_in(&folder), files);
    assert_eq!(refresh.failures(), 0);
    assert_eq!(refresh.due(at(3)), due);
    assert!(refresh.idle());
}

/// Runs a Denver round that waits on its request to `held` while the place
/// changes to Leadville, lets that request end once the Leadville round has
/// ended, and gives every Denver URL that the transport received, in order.
/// Checks on the way that the late Denver answers change nothing that the
/// Leadville round left.
/// `test` names the test's own scratch folder, since tests run at once.
fn denver_requests_when_dropped_during(test: &str, held: &str) -> Vec<String> {
    let mut pairs = DENVER.to_vec();
    pairs.extend(LEADVILLE);
    pairs.push(LEADVILLE_ALERTS);
    let desk = Desk::new(Scenario::new(&pairs));
    let (arrival, release) = desk.hold_next(held);
    let provider = Arc::new(Nws::new(desk.transport()));
    let folder = scratch(test).join("cache");
    let disk = DiskCache::new(folder.clone(), provider.identity());
    let mut refresh = Refresh::new(provider, Some(disk));
    let now = denver_now();

    let load = refresh.settings_changed(denver_settings(), at(0)).unwrap();
    let denver_round = refresh.finished(load.run_at(now), at(0)).unwrap();
    let running = std::thread::spawn(move || denver_round.run_at(now));
    arrival
        .recv_timeout(Duration::from_secs(5))
        .expect("the Denver round sent the request to hold");

    let leadville_round = refresh
        .settings_changed(leadville_settings(), at(1))
        .expect("the new place waited for the round that was running");
    let alerts = refresh
        .finished(leadville_round.run_at(now), at(2))
        .expect("the Leadville round goes on with its alert request");
    assert!(refresh.finished(alerts.run_at(now), at(2)).is_none());
    let model = refresh.model().expect("the Leadville model").clone();
    assert_eq!(model.nearby.as_deref(), Some("Leadville, CO"));
    let files = files_in(&folder);

    release.send(()).unwrap();
    let late = running.join().unwrap();
    assert!(refresh.finished(late, at(3)).is_none());
    assert_eq!(refresh.model(), Some(&model));
    assert!(refresh.kept(held).is_none());
    assert_eq!(files_in(&folder), files);

    let denver: Vec<&str> = DENVER.iter().map(|(url, _)| *url).chain([ALERTS]).collect();
    desk.asked()
        .into_iter()
        .filter(|url| denver.contains(&url.as_str()))
        .collect()
}

// A Denver round that is dropped by a change of place while it waits on
// its forecast answer sends nothing more once that answer arrives: no
// hourly forecast, no grid, no station list and no observation. The
// answer itself reaches neither the memory cache nor the cache folder.
#[test]
fn a_round_dropped_during_its_forecast_sends_no_later_request() {
    let asked = denver_requests_when_dropped_during("dropped-during-forecast", FORECAST);
    assert_eq!(asked, [POINTS, FORECAST]);
}

// The same holds for the requests that the model can do without: a round
// dropped while it waits on its station list asks for no observation of
// any station afterwards.
#[test]
fn a_round_dropped_during_an_optional_request_sends_no_later_request() {
    let asked = denver_requests_when_dropped_during("dropped-during-stations", STATIONS);
    assert_eq!(asked, [POINTS, FORECAST, HOURLY, GRIDDATA, STATIONS]);
}

// London gets its forecast from the other provider, which needs a single
// request. The place changes to Denver after the London round is handed
// out but before it runs: the round then sends nothing at all, and the
// Denver round is handed out in its place.
#[test]
fn a_round_of_the_other_provider_dropped_before_it_runs_sends_nothing() {
    let desk = Desk::new(Scenario::new(&[]));
    let providers = Providers::over(desk.transport(), desk.transport());
    let mut refresh = Refresh::with_providers(providers, None);
    let mut london = entry("London", 51.51, -0.13);
    london.source = Some(SOURCES[1].to_owned());
    london.area = Area::Outside;
    let now = denver_now();

    let load = refresh
        .settings_changed(settings_listing(vec![london]), at(0))
        .unwrap();
    let london_round = refresh.finished(load.run_at(now), at(0)).unwrap();
    let denver_round = refresh.settings_changed(denver_settings(), at(1));
    assert!(
        denver_round.is_some(),
        "the Denver round was not handed out"
    );
    let late = london_round.run_at(now);
    assert_eq!(desk.asked(), Vec::<String>::new());
    assert!(refresh.finished(late, at(1)).is_none());
}
