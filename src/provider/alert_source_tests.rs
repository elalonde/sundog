//! Tests of where the alerts of a place come from: the provider whose
//! alerts a place gets, which may differ from the provider of its
//! forecast, and the start from the disk of such a place, whose alert file
//! belongs to the other provider.

use super::{Area, alert_provider_of};
use crate::cache::{Cached, DiskChange, MemoryCache};
use crate::disk_cache::{self, DiskCache};
use crate::test_inputs::alert_source_cases;
use crate::test_provider::silent_providers;
use crate::test_values::{Fields, area};
use crate::testing::{data, expected, scratch};

// Each expected case sets the forecast provider of the current place (or
// none), its area and the switch for the alerts of other sources, and
// expects the identity of the provider whose alerts the place gets, or
// none. The same holds through the providers of the applet, for a place
// whose source is that forecast provider.
#[test]
fn each_case_gives_its_alert_provider() {
    let names = alert_source_cases();
    assert_eq!(names.len(), 17, "{names:?}");
    for name in names {
        let case = expected(&format!("expected/alerts/sources/{name}"));
        let input = &case["input"];
        let forecast = input["forecast_provider"].as_str();
        let area = area(input.text("area"));
        let switch = input.flag("alerts_with_other_sources");
        let want = case["provider"].as_str();
        assert_eq!(alert_provider_of(forecast, area, switch), want, "{name}");

        let providers = silent_providers();
        let index = providers.alerts_of(forecast, area, switch);
        let got = index.map(|i| providers.all()[i].identity());
        match forecast {
            Some(_) => assert_eq!(got, want, "{name}"),
            // A place at the default whose area is not known has no
            // forecast provider, and so no alert provider either.
            None => assert_eq!(got, None, "{name}"),
        }
    }
}

// The switch for the alerts of other sources changes only a US place whose
// forecast comes from another provider: a place of the provider that has
// alerts keeps them whatever the switch and the area, and a place outside
// the area or with its area not known never gets them.
#[test]
fn the_switch_changes_only_a_us_place_of_another_provider() {
    for area in [Area::Inside, Area::Outside, Area::Unknown] {
        for switch in [true, false] {
            let first = super::SOURCES[0];
            assert_eq!(alert_provider_of(Some(first), area, switch), Some(first));
            let lent = (area == Area::Inside && switch).then_some(first);
            assert_eq!(
                alert_provider_of(Some(super::SOURCES[1]), area, switch),
                lent
            );
            assert_eq!(alert_provider_of(None, area, switch), None);
        }
    }
}

/// A file of the cache folder in the form that the applet writes, of the
/// provider of `disk`, holding the recorded alert answer of Denver with
/// no alert.
fn write_alert_file(disk: &DiskCache, kind: &str, place: &str, at: crate::time::Time) {
    let body = std::fs::read(data("alerts/live/denver-none.json")).unwrap();
    let meta = std::fs::read_to_string(data("alerts/live/denver-none.meta")).unwrap();
    let url = meta
        .lines()
        .find_map(|line| line.strip_prefix("url: "))
        .unwrap();
    let cached = Cached {
        url: url.to_owned(),
        kind: kind.to_owned(),
        body,
        fetched_at: at,
        fresh_until: at.plus(600),
    };
    assert!(disk.apply(place, &[DiskChange::Write(cached)]));
}

// A place whose forecast comes from one provider and whose alerts come
// from another has the saved alert answer of the other provider on disk.
// At start the forecast provider's read leaves that alert file, while a
// file of the other provider that the place no longer uses goes, and the
// alert file then gives the alert list. With no alert provider, the
// forecast provider's read removes the alert file as one of a provider
// not in use.
#[test]
fn the_start_reads_the_alert_file_of_another_alert_provider() {
    let folder = scratch("alert-file-of-another-provider");
    let at = crate::test_values::time_of("2026-11-24T20:40:00Z");
    let place = super::Place::new(39.74, -104.99);
    let providers = silent_providers();
    let all = providers.all();
    let (lending, forecast) = (all[0].as_ref(), all[1].as_ref());
    let lending_disk = DiskCache::new(folder.clone(), lending.identity());
    let forecast_disk = DiskCache::new(folder.clone(), forecast.identity());
    let alert_kind = lending.alerts().unwrap().alert_kind();
    write_alert_file(&lending_disk, alert_kind, &place.text, at);
    write_alert_file(&lending_disk, "points", &place.text, at);
    let alert_file = folder.join(lending_disk.file_name(alert_kind));
    let points_file = folder.join(lending_disk.file_name("points"));

    let kept = [lending_disk.file_name(alert_kind)];
    let mut cache = MemoryCache::new();
    let now = at.plus(60);
    disk_cache::load_keeping(
        forecast,
        Some(&forecast_disk),
        &place,
        now,
        &mut cache,
        &kept,
    );
    assert!(alert_file.exists());
    assert!(!points_file.exists());
    let list =
        disk_cache::lent_alerts_at_start(lending, Some(&lending_disk), &place, now, &mut cache);
    assert!(list.is_some());

    let mut cache = MemoryCache::new();
    disk_cache::load_keeping(forecast, Some(&forecast_disk), &place, now, &mut cache, &[]);
    assert!(!alert_file.exists());
}
