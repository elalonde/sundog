//! Tests of the refresh with NWS rounds: the waits that its error answers
//! ask for, a suspend during such a wait, and the return of the network.

use super::Nws;
use super::round::tests::{ALERTS, DENVER, DENVER_ALERTS, PARIS_POINTS, POINTS, denver_now};
use crate::config::Settings;
use crate::http::{Response, Transport, TransportError};
use crate::refresh::Refresh;
use crate::refresh::tests::{at, denver_settings, drive};
use crate::schedule::Clocks;
use crate::testing::{Scenario, response};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A transport that answers from a scenario, or with the recorded timeout
/// while the network is down.
struct Network {
    down: AtomicBool,
    scenario: Scenario,
}

impl Network {
    fn asked(&self) -> usize {
        self.scenario.urls().len()
    }
}

/// The transport that the provider owns, sharing the test's `Network`.
struct Shared(Arc<Network>);

impl Transport for Shared {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        if self.0.down.load(Ordering::SeqCst) {
            self.0.scenario.get("timeout", headers).ok();
            return response("nws/hand/timeout")
                .ok_or_else(|| TransportError::Network("timeout".to_owned()));
        }
        self.0.scenario.get(url, headers)
    }
}

/// A refresh whose rounds go through `pairs`, the network up or down. The
/// time of a round on the wall clock is that of the Denver answers plus
/// its boot time.
fn refresh_over(pairs: &[(&str, &str)], down: bool) -> (Refresh, Arc<Network>) {
    let mut all = pairs.to_vec();
    all.push(("timeout", "nws/hand/timeout"));
    all.push(DENVER_ALERTS);
    let network = Arc::new(Network {
        down: AtomicBool::new(down),
        scenario: Scenario::new(&all),
    });
    let provider = Arc::new(Nws::new(Box::new(Shared(network.clone()))));
    (Refresh::new(provider, None), network)
}

fn wall() -> i64 {
    denver_now().unix()
}

/// Asks the refresh for a round at every second from `from` to `to`, runs
/// each one, and gives the seconds at which one started.
fn rounds_between(refresh: &mut Refresh, from: u64, to: u64) -> Vec<u64> {
    let mut started = Vec::new();
    for second in from..=to {
        if let Some(job) = refresh.poll(at(second)) {
            started.push(second);
            drive(refresh, Some(job), second, wall());
        }
    }
    started
}

/// Paris, which NWS does not cover.
fn paris() -> Settings {
    Settings {
        latitude: Some(48.85),
        longitude: Some(2.35),
        ..Settings::default()
    }
}

// A 503 with `Retry-After: 120` holds the next round for 120 s, though the
// backoff alone would be 10 s.
#[test]
fn a_retry_after_holds_the_next_round() {
    let mut pairs = DENVER.to_vec();
    pairs[0] = (POINTS, "nws/hand/unavailable-503");
    let (mut refresh, _) = refresh_over(&pairs, false);
    let load = refresh.settings_changed(denver_settings(), at(0));
    drive(&mut refresh, load, 0, wall());
    assert_eq!(refresh.error().unwrap().wait_seconds(), Some(120));
    assert_eq!(rounds_between(&mut refresh, 1, 130), [120]);
}

// After `not_covered` for Paris, no request is made for a whole day, also
// after a change of the refresh interval and of the unit; the round after
// it comes at 86400 s. A change of place ends the wait at once.
#[test]
fn after_not_covered_no_request_until_its_wait_ends_or_the_place_changes() {
    let (mut refresh, network) =
        refresh_over(&[(PARIS_POINTS, "nws/errors/points-outside-us")], false);
    let load = refresh.settings_changed(paris(), at(0));
    drive(&mut refresh, load, 0, wall());
    assert_eq!(network.asked(), 1);
    assert_eq!(refresh.error().unwrap().kind(), "not_covered");

    let shorter = Settings {
        refresh_minutes: 5,
        ..paris()
    };
    assert!(refresh.settings_changed(shorter.clone(), at(100)).is_none());
    assert_eq!(refresh.failures(), 0);
    assert!(rounds_between(&mut refresh, 101, 86399).is_empty());
    assert_eq!(network.asked(), 1);
    assert_eq!(rounds_between(&mut refresh, 86400, 86400), [86400]);
    assert_eq!(network.asked(), 2);

    let (mut refresh, network) = refresh_over(
        &[
            (PARIS_POINTS, "nws/errors/points-outside-us"),
            (
                "https://api.weather.gov/points/48.86,2.35",
                "nws/errors/points-outside-us",
            ),
        ],
        false,
    );
    let load = refresh.settings_changed(paris(), at(0));
    drive(&mut refresh, load, 0, wall());
    let moved = Settings {
        latitude: Some(48.86),
        ..paris()
    };
    let round = refresh.settings_changed(moved, at(500));
    assert!(round.is_some());
    drive(&mut refresh, round, 500, wall());
    assert_eq!(network.asked(), 2);
}

// A suspend during the 120 s wait of a 503 starts no round before the
// wait ends; the time of the suspend counts toward it, so a suspend of an
// hour that began 60 s into the wait gives a round at once on waking.
// During the day-long wait of `not_covered`, a resume starts nothing.
#[test]
fn a_resume_during_the_wait_of_an_error_waits_for_its_end() {
    let mut pairs = DENVER.to_vec();
    pairs[0] = (POINTS, "nws/hand/unavailable-503");
    let (mut refresh, _) = refresh_over(&pairs, false);
    let load = refresh.settings_changed(denver_settings(), at(0));
    drive(&mut refresh, load, 0, wall());

    refresh.tick(at(30));
    let short = Clocks {
        boot: Duration::from_secs(90),
        monotonic: Duration::from_secs(60),
    };
    assert!(refresh.tick(short).is_none());
    assert!(refresh.poll(at(119)).is_none());
    let round = refresh.poll(at(120));
    assert!(round.is_some());
    drive(&mut refresh, round, 120, wall());

    refresh.tick(Clocks {
        boot: Duration::from_secs(180),
        monotonic: Duration::from_secs(150),
    });
    let woke = Clocks {
        boot: Duration::from_secs(180 + 3600),
        monotonic: Duration::from_secs(180),
    };
    assert!(refresh.tick(woke).is_some());

    let (mut refresh, network) =
        refresh_over(&[(PARIS_POINTS, "nws/errors/points-outside-us")], false);
    let load = refresh.settings_changed(paris(), at(0));
    drive(&mut refresh, load, 0, wall());
    refresh.tick(at(1000));
    let woke = Clocks {
        boot: Duration::from_secs(5000),
        monotonic: Duration::from_secs(1030),
    };
    assert!(refresh.tick(woke).is_none());
    assert!(refresh.poll(at(86399)).is_none());
    assert_eq!(network.asked(), 1);
}

// A round through the refresh whose scenario lacks the URLs it asks for
// fails the test that runs it, instead of passing as a failed round.
#[test]
fn a_request_outside_the_scenario_fails_a_test_that_runs_a_job() {
    let (mut refresh, network) = refresh_over(&[], false);
    let load = refresh.settings_changed(denver_settings(), at(0));
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drive(&mut refresh, load, 0, wall())
    }));
    assert!(ran.is_err());
    assert_eq!(network.scenario.urls(), [POINTS]);
}

// With neither XDG_CACHE_HOME nor HOME, or with only values that are not
// absolute paths (an empty HOME, a relative HOME `home/u`, a relative
// XDG_CACHE_HOME `cache`), there is no cache folder, so the refresh has no
// disk cache at all. The round at start still gives the Denver model from
// the network, and the next round comes at the 15-minute interval and
// gives it again. No cache folder appears under the working folder, where
// a relative value would have put one.
#[test]
fn with_no_cache_folder_the_rounds_still_give_the_model() {
    use std::ffi::OsStr;
    use std::path::Path;
    let app = crate::applet::APP_ID;
    let relative = [
        Path::new(app).to_owned(),
        Path::new(".cache").join(app),
        Path::new("cache").join(app),
        Path::new("home/u").to_owned(),
    ];
    for (xdg, home) in [
        (None, None),
        (None, Some("")),
        (None, Some("home/u")),
        (Some("cache"), Some("home/u")),
    ] {
        let folder = crate::disk_cache::cache_folder(xdg.map(OsStr::new), home.map(OsStr::new));
        assert_eq!(folder, None, "{xdg:?} {home:?}");
        let mut pairs = DENVER.to_vec();
        pairs.push(DENVER_ALERTS);
        let network = Arc::new(Network {
            down: AtomicBool::new(false),
            scenario: Scenario::new(&pairs),
        });
        let provider = Arc::new(Nws::new(Box::new(Shared(network.clone()))));
        let disk = folder.map(|f| crate::disk_cache::DiskCache::new(f, "nws"));
        let mut refresh = Refresh::new(provider, disk);
        let load = refresh.settings_changed(denver_settings(), at(0));
        drive(&mut refresh, load, 0, wall());
        assert!(refresh.model().is_some());
        assert_eq!(network.asked(), pairs.len());
        assert_eq!(rounds_between(&mut refresh, 1, 900), [900]);
        assert_eq!(refresh.error(), None);
        assert_eq!(refresh.model().unwrap().now.unix(), wall() + 900);
        for path in &relative {
            assert!(!path.exists(), "{xdg:?} {home:?}: {}", path.display());
        }
    }
}

// The applet starts with no place, its cache folder holding an hourly file
// for Denver that is still fresh. Then Denver is set: the panel shows that
// it waits for the forecast, and the round asks every kind of answer of
// Denver, the hourly forecast too, since a change of place reads no cache
// file; only the start does.
#[test]
fn a_change_from_no_place_reads_no_cache_file() {
    crate::i18n::testing::english();
    let folder = crate::testing::scratch("nws-no-place-then-denver");
    std::fs::copy(
        crate::testing::data("expected/cache/hourly-good.json"),
        folder.join("nws-hourly.json"),
    )
    .unwrap();
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let network = Arc::new(Network {
        down: AtomicBool::new(false),
        scenario: Scenario::new(&pairs),
    });
    let provider = Arc::new(Nws::new(Box::new(Shared(network.clone()))));
    let disk = crate::disk_cache::DiskCache::new(folder.clone(), "nws");
    let mut refresh = Refresh::new(provider, Some(disk));

    assert!(
        refresh
            .settings_changed(Settings::default(), at(0))
            .is_none()
    );
    let now = crate::time::Time::from_unix(wall() + 10);
    let good: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.join("nws-hourly.json")).unwrap()).unwrap();
    let fresh_until = crate::time::parse_iso(good["fresh_until"].as_str().unwrap()).unwrap();
    assert!(now < fresh_until.time);

    let round = refresh.settings_changed(denver_settings(), at(10));
    assert!(round.is_some());
    assert_eq!(
        crate::view::panel(&refresh.view_state(), now),
        crate::view::Panel {
            icon: crate::view::Icon::File("unknown.svg"),
            text: "--°F".to_owned(),
            mark: None,
            tooltip: vec!["Waiting for the forecast".to_owned()],
        }
    );
    drive(&mut refresh, round, 10, wall());
    let mut asked: Vec<&str> = DENVER.iter().map(|(url, _)| *url).collect();
    asked.push(ALERTS);
    assert_eq!(network.scenario.urls(), asked);
    assert!(refresh.model().is_some());
}

// With the network down from the start, rounds fail with `network` at the
// waits of the backoff, nine times and more; the first round after the
// network comes back gives the Denver model, made at the time of that
// round, and clears the error.
#[test]
fn after_network_errors_the_first_good_round_makes_the_model_current() {
    let (mut refresh, network) = refresh_over(&DENVER, true);
    let load = refresh.settings_changed(denver_settings(), at(0));
    drive(&mut refresh, load, 0, wall());
    let failed = rounds_between(&mut refresh, 1, 3100);
    assert_eq!(failed, [10, 30, 70, 150, 310, 630, 1270, 2170, 3070]);
    assert_eq!(refresh.failures(), 10);
    assert_eq!(refresh.error().unwrap().kind(), "network");
    assert!(refresh.model().is_none());

    network.down.store(false, Ordering::SeqCst);
    assert_eq!(rounds_between(&mut refresh, 3101, 3970), [3970]);
    assert_eq!(refresh.error(), None);
    assert_eq!(
        refresh.model().unwrap().now.unix(),
        wall() + 3970,
        "the model is made at the time of the good round"
    );
}
