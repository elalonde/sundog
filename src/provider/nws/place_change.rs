//! Tests of a change of place while a round of the old place still waits
//! for an answer.

use super::Nws;
use super::round::tests::{DENVER, Desk, POINTS, denver_now};
use crate::config::Settings;
use crate::disk_cache::DiskCache;
use crate::provider::Provider;
use crate::refresh::Refresh;
use crate::refresh::tests::{at, denver_settings};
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
