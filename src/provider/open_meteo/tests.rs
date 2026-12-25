//! Tests of the Open-Meteo provider against the recorded answers: the
//! request of a round, the status of each answer, the check of each body,
//! the lifetime of an answer and its file in the cache folder.

use super::request::{LIFETIME_SECONDS, url};
use super::*;
use crate::disk_cache::{self, DiskCache};
use crate::http::USER_AGENT;
use crate::test_values::Fields;
use crate::testing::v02::{answered_at, expected, read_tsv, recorded, scenario};
use crate::testing::{Scenario, assert_matches_expected, names_in, overlay, scratch, to_json};
use std::sync::atomic::AtomicBool;

/// The four recorded places, each with coordinates of more decimals than
/// the request may send.
const PLACES: [(&str, f64, f64); 4] = [
    ("denver", 39.7392, -104.9903),
    ("leadville", 39.2508, -106.2925),
    ("london", 51.5072, -0.1276),
    ("wellington", -41.2865, 174.7762),
];

fn denver() -> Place {
    Place::new(PLACES[0].1, PLACES[0].2)
}

const DENVER: &str = "om/denver/forecast";

/// The bodies derived from the Denver answer that each break one rule of
/// the check, and the page in HTML that a network's sign-in sends with 200.
const UNREADABLE: [&str; 14] = [
    "om/derived/no-hourly-time",
    "om/derived/list-short",
    "om/derived/time-seconds",
    "om/derived/time-offset",
    "om/derived/hour-repeated",
    "om/derived/missing-variable",
    "om/derived/error-true",
    "om/derived/offset-out-of-range",
    "om/derived/json-list",
    "om/derived/no-timezone",
    "om/derived/current-missing-variable",
    "om/derived/daily-date-gap",
    "om/derived/offset-text",
    "om/hand/not-forecast",
];

/// The bodies derived from the Denver answer that read, with values that
/// are null or of another type, or with an unusual day and night.
const ABSENT_VALUES: [&str; 5] = [
    "om/derived/null-values",
    "om/derived/wrong-types",
    "om/derived/no-is-day",
    "om/derived/all-night",
    "om/derived/summer-time-change",
];

/// A round of `place` at `now` whose request is answered by `file`.
fn round_with(
    file: &str,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
) -> (Result<Forecast, ProviderError>, Scenario) {
    let scenario = scenario(&[(&url(place), file)]);
    cache.set_place(&place.text);
    let result = round(Some(&scenario), cache, place, now);
    (result, scenario)
}

/// A memory cache that holds the Denver answer, kept by a round at its
/// `Date`, with the change to the disk of that round already taken.
fn cache_with_denver() -> MemoryCache {
    let mut cache = MemoryCache::new();
    let (result, _) = round_with(DENVER, &denver(), answered_at(DENVER), &mut cache);
    assert!(result.is_ok(), "{result:?}");
    cache.take_disk_changes();
    cache
}

/// Asserts that the cache still holds the Denver answer as it was kept.
fn assert_denver_kept(cache: &MemoryCache, case: &str) {
    let kept = cache.get(&url(&denver())).expect(case);
    assert_eq!(kept.body, recorded(DENVER).body, "{case}");
    assert_eq!(kept.fetched_at, answered_at(DENVER), "{case}");
}

// The provider names itself `open-meteo`, has the one kind `forecast`,
// and gives no alerts.
#[test]
fn the_provider_has_its_identity_and_one_kind() {
    let provider = OpenMeteo::new(Box::new(scenario(&[])));
    assert_eq!(provider.identity(), "open-meteo");
    assert_eq!(provider.kinds(), ["forecast"]);
    assert!(provider.alerts().is_none());
}

// A cold round of each recorded place, configured with 4 decimals, asks
// exactly the URL of its recorded answer, with the place's 2-decimal texts
// and every parameter in order, and sends exactly the User-Agent and
// `Accept: application/json`. While the answer is fresh, 839 s after it
// arrived, a round asks nothing; at 840 s it asks again.
#[test]
fn a_cold_round_asks_the_one_url_of_each_place_with_two_headers() {
    for (name, latitude, longitude) in PLACES {
        let file = format!("om/{name}/forecast");
        let place = Place::new(latitude, longitude);
        let recorded_url = recorded(&file).meta["url"].clone();
        assert_eq!(url(&place), recorded_url, "{name}");
        let (latitude_text, longitude_text) = place.text.split_once(',').unwrap();
        assert!(
            recorded_url.contains(&format!(
                "?latitude={latitude_text}&longitude={longitude_text}&"
            )),
            "{name}"
        );

        let mut cache = MemoryCache::new();
        cache.set_place(&place.text);
        let scenario = scenario(&[(&recorded_url, &file)]);
        let now = answered_at(&file);
        assert!(
            round(Some(&scenario), &mut cache, &place, now).is_ok(),
            "{name}"
        );
        let asked = scenario.asked();
        assert_eq!(asked.len(), 1, "{name}");
        assert_eq!(asked[0].url, recorded_url, "{name}");
        let headers: Vec<(&str, &str)> = asked[0]
            .headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            headers,
            [("User-Agent", USER_AGENT), ("Accept", "application/json")],
            "{name}"
        );

        assert!(round(Some(&scenario), &mut cache, &place, now.plus(839)).is_ok());
        assert_eq!(scenario.asked().len(), 1, "{name}: asked while fresh");
        assert!(round(Some(&scenario), &mut cache, &place, now.plus(840)).is_ok());
        assert_eq!(scenario.asked().len(), 2, "{name}: not asked when stale");
    }
    assert!(url(&denver()).starts_with(
        "https://api.open-meteo.com/v1/forecast?latitude=39.74&longitude=-104.99&current="
    ));
}

// The request of a cold round of each recorded place asks exactly the
// seven daily values that a daily entry of the model reads, in this order,
// and none of the four that the service also offers and nothing shows: the
// rain total, the two sun times and the UV index. Each recorded answer,
// whose daily lists are only those seven, still reads.
#[test]
fn a_cold_round_asks_only_the_seven_daily_values_that_the_model_reads() {
    let seven = [
        "weather_code",
        "temperature_2m_max",
        "temperature_2m_min",
        "precipitation_probability_max",
        "snowfall_sum",
        "wind_speed_10m_max",
        "wind_gusts_10m_max",
    ];
    for (name, latitude, longitude) in PLACES {
        let file = format!("om/{name}/forecast");
        let place = Place::new(latitude, longitude);
        let mut cache = MemoryCache::new();
        cache.set_place(&place.text);
        let recorded_url = recorded(&file).meta["url"].clone();
        let scenario = scenario(&[(&recorded_url, &file)]);
        let result = round(Some(&scenario), &mut cache, &place, answered_at(&file));
        assert!(result.is_ok(), "{name}: {result:?}");
        let asked = &scenario.asked()[0].url;
        assert_eq!(asked, &recorded_url, "{name}");
        let daily = asked
            .split('&')
            .find_map(|parameter| parameter.strip_prefix("daily="))
            .unwrap();
        assert_eq!(daily.split(',').collect::<Vec<_>>(), seven, "{name}");
        for unread in ["precipitation_sum", "sunrise", "sunset", "uv_index_max"] {
            assert!(!asked.contains(unread), "{name}: {unread}");
        }
        let body: serde_json::Value = serde_json::from_slice(&recorded(&file).body).unwrap();
        let mut lists: Vec<&str> = body["daily"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|key| *key != "time")
            .collect();
        lists.sort_unstable();
        let mut want = seven.to_vec();
        want.sort_unstable();
        assert_eq!(lists, want, "{name}");
    }

    // The check asks for each of the seven: the Denver answer without its
    // daily snowfall is a data error and is not kept.
    let file = "om/derived/missing-variable";
    let body: serde_json::Value = serde_json::from_slice(&recorded(file).body).unwrap();
    assert!(body["daily"].get("snowfall_sum").is_none());
    let mut cache = MemoryCache::new();
    let (result, _) = round_with(file, &denver(), answered_at(DENVER), &mut cache);
    assert!(matches!(result, Err(ProviderError::Data(_))), "{result:?}");
    assert!(cache.get(&url(&denver())).is_none());
}

// The request of each recorded place asks twelve values of each hour, the
// dew point and the amount of all precipitation last, and is the URL of
// the place's recorded answer. An answer without the hourly dew point is a
// data error and is not kept, as an answer without any other value the
// request asks.
#[test]
fn a_cold_round_asks_the_dew_point_and_amount_of_each_hour() {
    let hourly = "&hourly=temperature_2m,apparent_temperature,relative_humidity_2m,\
                  wind_speed_10m,wind_direction_10m,wind_gusts_10m,weather_code,is_day,\
                  precipitation_probability,snowfall,dew_point_2m,precipitation&";
    for (name, latitude, longitude) in PLACES {
        let place = Place::new(latitude, longitude);
        let asked = url(&place);
        assert!(asked.contains(hourly), "{name}: {asked}");
        assert_eq!(
            asked,
            recorded(&format!("om/{name}/forecast")).meta["url"],
            "{name}"
        );
    }

    let file = "om/derived/missing-hourly-variable";
    let body: serde_json::Value = serde_json::from_slice(&recorded(file).body).unwrap();
    assert!(body["hourly"].get("dew_point_2m").is_none());
    assert!(body["hourly"].get("precipitation").is_some());
    let mut cache = MemoryCache::new();
    let (result, _) = round_with(file, &denver(), answered_at(DENVER), &mut cache);
    assert!(matches!(result, Err(ProviderError::Data(_))), "{result:?}");
    assert!(cache.get(&url(&denver())).is_none());
}

// Each recorded answer, asked by a round of Denver an hour after the
// Denver answer was kept, gives its row of the error table: no error for a
// 200 that reads, `data` for one that does not, `service` with its status
// and its wait for any other status, the 302 among them, and `network` for
// no answer; never `not_covered`. Each round asks one URL only, so no
// redirect is followed, and an error leaves the Denver answer kept as it
// was.
#[test]
fn each_answer_gives_its_row_of_the_error_table() {
    let rows = read_tsv("expected/om/errors.tsv");
    assert_eq!(rows.len(), 33);
    let place = denver();
    for row in rows {
        let file = row["file"].strip_suffix(".json").unwrap();
        let mut cache = cache_with_denver();
        let now = answered_at(DENVER).plus(3600);
        let (result, scenario) = round_with(file, &place, now, &mut cache);
        assert_eq!(scenario.urls(), [url(&place)], "{file}");
        assert_eq!(row["redirect_to"], "", "{file}");
        match result {
            Ok(_) => {
                assert_eq!(row["error"], "none", "{file}");
                assert_eq!(cache.get(&url(&place)).unwrap().body, recorded(file).body);
            }
            Err(error) => {
                assert_eq!(error.kind(), row["error"], "{file}");
                assert_ne!(error.kind(), "not_covered", "{file}");
                let wait = error.wait_seconds().map(|w| w.to_string());
                assert_eq!(wait.unwrap_or_default(), row["retry_after_s"], "{file}");
                if let ProviderError::Service { status, .. } = error {
                    assert_eq!(status.to_string(), row["status"], "{file}");
                }
                assert_denver_kept(&cache, file);
            }
        }
    }
}

// The two refusals with 400 are `service` errors with no wait, the 404 is
// a `service` error and not `not_covered`, the 503 waits 300 s from its
// HTTP date read against its own `Date`, and the 302 is a `service` error.
#[test]
fn the_errors_of_the_handwritten_answers_have_their_status_and_wait() {
    let cases = [
        ("om/errors/forecast-days-400", 400, None),
        ("om/hand/bad-request-400", 400, None),
        ("om/hand/not-found-404", 404, None),
        ("om/hand/too-many-429", 429, Some(60)),
        ("om/hand/server-error-500", 500, None),
        ("om/hand/unavailable-503", 503, Some(300)),
        ("om/hand/redirect-302", 302, None),
    ];
    for (file, status, wait_seconds) in cases {
        let mut cache = MemoryCache::new();
        let (result, _) = round_with(file, &denver(), answered_at(DENVER), &mut cache);
        assert_eq!(
            result.unwrap_err(),
            ProviderError::Service {
                status,
                wait_seconds
            },
            "{file}"
        );
    }
    let mut cache = MemoryCache::new();
    let (result, _) = round_with(
        "om/hand/timeout",
        &denver(),
        answered_at(DENVER),
        &mut cache,
    );
    assert_eq!(result.unwrap_err(), ProviderError::Network);
}

/// A transport that gives one answer, built by the test, to every request.
struct Built(crate::http::Response);

impl Transport for Built {
    fn get(
        &self,
        _url: &str,
        _headers: &[(&str, &str)],
    ) -> Result<crate::http::Response, crate::http::TransportError> {
        Ok(self.0.clone())
    }
}

// A 429 whose `Retry-After` asks for 2 days, for a number of seconds too
// large for any integer, or for an HTTP date 2 days after its own `Date`, is
// a `service` error with the wait of one day, the longest the applet keeps
// to after an error. No recorded answer of the service asks for that long,
// so the answers are built here.
#[test]
fn a_wait_above_one_day_is_one_day() {
    let date = ("date", "Sat, 06 Dec 2025 12:00:00 GMT");
    let cases = [
        vec![("retry-after", "172800")],
        vec![("retry-after", "18446744073709551616")],
        vec![date, ("retry-after", "Mon, 08 Dec 2025 12:00:00 GMT")],
    ];
    for headers in cases {
        let response = crate::http::Response {
            status: 429,
            headers: headers
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            body: br#"{"error":true,"reason":"Too many concurrent requests"}"#.to_vec(),
            received_at: answered_at(DENVER),
        };
        let place = denver();
        let mut cache = MemoryCache::new();
        cache.set_place(&place.text);
        let result = round(
            Some(&Built(response)),
            &mut cache,
            &place,
            answered_at(DENVER),
        );
        assert_eq!(
            result.unwrap_err(),
            ProviderError::Service {
                status: 429,
                wait_seconds: Some(86400)
            },
            "{headers:?}"
        );
    }
}

/// The lines that a round answered by `file` logs.
fn logged_by(file: &str) -> Vec<String> {
    crate::take_logged();
    let mut cache = MemoryCache::new();
    let _ = round_with(file, &denver(), answered_at(DENVER), &mut cache);
    crate::take_logged()
}

fn reason_of(file: &str) -> String {
    let body: serde_json::Value = serde_json::from_slice(&recorded(file).body).unwrap();
    body.text("reason").to_owned()
}

// The one log line of a refusal with 400 holds the service's reason: the
// whole of a short one, and the first 200 characters of the long one and
// not the 201st. The line of every other status holds only that status
// and no text of its body: not the reason of the JSON error bodies of the
// 404, the 429 and the 500, not the start of the 503's page in HTML, and
// nothing for the 302.
#[test]
fn the_log_line_of_an_error_holds_only_the_reason_of_a_refusal() {
    let reason = reason_of("om/hand/bad-request-400");
    assert_eq!(reason.chars().count(), 235);
    let first: String = reason.chars().take(200).collect();
    let one_more: String = reason.chars().take(201).collect();
    let lines = logged_by("om/hand/bad-request-400");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(&format!("HTTP 400: {first}")),
        "{lines:?}"
    );
    assert!(!lines[0].contains(&one_more), "{lines:?}");

    let reason = reason_of("om/errors/forecast-days-400");
    let lines = logged_by("om/errors/forecast-days-400");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(&format!("HTTP 400: {reason}")),
        "{lines:?}"
    );

    for (file, status) in [
        ("om/hand/not-found-404", 404),
        ("om/hand/too-many-429", 429),
        ("om/hand/server-error-500", 500),
        ("om/hand/unavailable-503", 503),
        ("om/hand/redirect-302", 302),
    ] {
        let lines = logged_by(file);
        assert_eq!(lines, [format!("forecast answer: HTTP {status}")], "{file}");
        let line = lines[0].to_lowercase();
        let body = String::from_utf8(recorded(file).body).unwrap();
        for part in body.split(['<', '>', '"', '{', '}', ':']) {
            let part = part.trim();
            if part.len() > 4 {
                assert!(!lines[0].contains(part), "{file}: {part}");
            }
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
            let reason = json.text("reason").to_lowercase();
            for word in reason.split(|c: char| !c.is_alphabetic()) {
                if word.len() > 2 {
                    assert!(!line.contains(word), "{file}: {word}");
                }
            }
        }
    }
}

// Each body that breaks one rule of the check, and the 200 in HTML, is a
// `data` error of the round: it is not kept, it goes to no file, and the
// Denver answer kept before stays. The same check refuses it when it is
// read back from the disk.
#[test]
fn each_body_that_breaks_a_rule_is_a_data_error_and_keeps_the_answer_before() {
    let provider = OpenMeteo::new(Box::new(scenario(&[])));
    for file in UNREADABLE {
        let mut cache = cache_with_denver();
        let now = answered_at(DENVER).plus(900);
        let (result, _) = round_with(file, &denver(), now, &mut cache);
        assert!(
            matches!(result, Err(ProviderError::Data(_))),
            "{file}: {result:?}"
        );
        assert_denver_kept(&cache, file);
        assert_eq!(cache.take_disk_changes(), [], "{file}");
        assert!(!provider.reads_as(KIND, &recorded(file).body), "{file}");
    }
}

/// The row of `hourly.time` that is `local` in a recorded body.
fn hourly_row(file: &str, local: &str) -> usize {
    let body: serde_json::Value = serde_json::from_slice(&recorded(file).body).unwrap();
    body["hourly"]
        .list("time")
        .iter()
        .position(|time| time == local)
        .unwrap()
}

// Each body with values that are null or of another type reads, as the
// check of the disk reads it too. In `wrong-types` the offset written
// `-25200.0` is -25200 and the code `3.0` at 03:00 is 3, while the code
// 2.5, the flag 2, the flag `true`, the temperature written as the text
// `"6.7"` and the current code written as the text `"0"` are absent.
#[test]
fn each_body_with_absent_values_reads_each_value_by_its_type() {
    let provider = OpenMeteo::new(Box::new(scenario(&[])));
    for file in ABSENT_VALUES {
        let body = recorded(file).body;
        assert!(answer::read(&body).is_ok(), "{file}");
        assert!(provider.reads_as(KIND, &body), "{file}");
    }
    assert!(!provider.reads_as("hourly", &recorded(DENVER).body));

    let file = "om/derived/wrong-types";
    let body = answer::read(&recorded(file).body).unwrap();
    assert_eq!(body.offset_seconds, -25200);
    assert_eq!(body.time_zone, "America/Denver");
    let three = hourly_row(file, "2026-12-08T03:00");
    assert_eq!(body.hourly.integer("weather_code", three), Some(3));
    let eight_pm = hourly_row(file, "2026-12-07T20:00");
    assert_eq!(body.hourly.integer("weather_code", eight_pm), None);
    assert_eq!(body.hourly.is_day(eight_pm), None);
    assert_eq!(body.hourly.number("temperature_2m", eight_pm), None);
    let nine_pm = hourly_row(file, "2026-12-07T21:00");
    assert_eq!(body.hourly.is_day(nine_pm), None);
    assert_eq!(body.current.integer("weather_code"), None);
    assert_eq!(body.current.is_day(), Some(false));
    assert_eq!(body.current.number("temperature_2m"), Some(-1.7));

    // The instants come from the one offset: 2026-12-07T18:00 local in
    // Denver is 2026-12-08T01:00:00Z, and the rows are an hour apart.
    let six_pm = hourly_row(file, "2026-12-07T18:00");
    assert_eq!(
        body.hourly.times[six_pm].time.to_string(),
        "2026-12-08T01:00:00Z"
    );
    assert_eq!(body.hourly.times[six_pm].offset_seconds, -25200);

    let file = "om/derived/summer-time-change";
    let body = answer::read(&recorded(file).body).unwrap();
    let two = hourly_row(file, "2027-03-14T02:00");
    let three = hourly_row(file, "2027-03-14T03:00");
    assert_eq!(three, two + 1);
    assert_eq!(
        body.hourly.times[two].time.to_string(),
        "2027-03-14T09:00:00Z"
    );
    assert_eq!(
        body.hourly.times[three].time.to_string(),
        "2027-03-14T10:00:00Z"
    );
}

// Each body with absent values gives the model of its expected file at the
// time of its `Date`: each such value absent and the rest of the body used.
#[test]
fn each_body_with_absent_values_gives_its_expected_model() {
    for file in ABSENT_VALUES {
        let now = answered_at(file);
        let mut cache = MemoryCache::new();
        let (result, _) = round_with(file, &denver(), now, &mut cache);
        let name = file.rsplit('/').next().unwrap();
        let expected = expected(&format!("expected/om/derived/{name}.json"));
        assert_matches_expected(&to_json(&result.unwrap()), &expected);
    }
}

// Every answer of the freshness table, kept by a round at its `Date`, is
// fresh for 840 s and stale from then on: one second before is fresh, the
// moment itself is not. The answer that says `Cache-Control: max-age=60`
// lives 840 s too.
#[test]
fn every_answer_that_reads_lives_840_seconds_whatever_its_headers() {
    assert_eq!(LIFETIME_SECONDS, 840);
    let max_age = recorded("om/derived/cache-max-age-60");
    assert_eq!(max_age.meta["cache-control"], "max-age=60");
    let rows = read_tsv("expected/om/freshness.tsv");
    assert_eq!(rows.len(), 10);
    assert!(
        rows.iter()
            .any(|r| r["file"] == "om/derived/cache-max-age-60.json")
    );
    for row in rows {
        let file = row["file"].strip_suffix(".json").unwrap();
        assert_eq!(row["kind"], KIND);
        let lifetime: i64 = row["lifetime_s"].parse().unwrap();
        let mut cache = MemoryCache::new();
        let now = answered_at(file);
        let (result, _) = round_with(file, &denver(), now, &mut cache);
        assert!(result.is_ok(), "{file}");
        let kept = cache.get(&url(&denver())).unwrap();
        // Only an answer of status 200 is kept, so each row of the table
        // names that status.
        assert_eq!(row["status"], "200", "{file}");
        assert_eq!(kept.kind, KIND, "{file}");
        assert_eq!(kept.fetched_at, now, "{file}");
        assert_eq!(kept.fresh_until, now.plus(lifetime), "{file}");
        assert!(kept.is_fresh(now.plus(lifetime - 1)), "{file}");
        assert!(!kept.is_fresh(now.plus(lifetime)), "{file}");
    }
}

// A round of Denver that receives the Denver answer writes it as the one
// file `open-meteo-forecast.json` of the cache folder, field by field the
// expected cache file. The round runs 900 s after the answer's `Date`, so
// the answer is no longer fresh when it arrives and is written all the
// same.
#[test]
fn every_answer_that_reads_goes_to_disk_as_the_one_file_of_the_provider() {
    let folder = scratch("open-meteo-write");
    let provider = OpenMeteo::new(Box::new(scenario(&[(&url(&denver()), DENVER)])));
    let disk = DiskCache::new(folder.clone(), provider.identity());
    let mut cache = MemoryCache::new();
    let now = answered_at(DENVER).plus(900);
    let result = disk_cache::round(
        &provider,
        Some(&disk),
        &denver(),
        now,
        &mut cache,
        &AtomicBool::new(false),
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(names_in(&folder), ["open-meteo-forecast.json"]);
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.join("open-meteo-forecast.json")).unwrap())
            .unwrap();
    assert_eq!(written, expected("expected/om/cache/forecast-good.json"));
}

/// Starts the provider for Denver at `now` with `file` of the expected
/// cache files in the cache folder as `open-meteo-forecast.json`. Gives
/// the model of the start, the memory cache, the folder and the lines
/// logged. The provider's transport fails the test on any request.
fn start_with(
    file: &str,
    now: Time,
) -> (
    Option<Forecast>,
    MemoryCache,
    std::path::PathBuf,
    Vec<String>,
) {
    let folder = scratch(&format!("open-meteo-start-{file}"));
    std::fs::copy(
        overlay(&format!("expected/om/cache/{file}.json")),
        folder.join("open-meteo-forecast.json"),
    )
    .unwrap();
    let provider = OpenMeteo::new(Box::new(scenario(&[])));
    let disk = DiskCache::new(folder.clone(), provider.identity());
    let mut cache = MemoryCache::new();
    crate::take_logged();
    let model = disk_cache::load_at_start(&provider, Some(&disk), &denver(), now, &mut cache);
    (model, cache, folder, crate::take_logged())
}

// At start, 4 minutes after the Denver answer, the good cache file is read
// into the memory cache with its own times and no request, and stays; each
// of the other four (cut short, of version 0, fetched 8 days before, and
// with a body that is an error answer) is refused, removed with one log
// line, and gives no model.
#[test]
fn at_start_only_the_good_cache_file_is_used() {
    let now = answered_at(DENVER).plus(240);
    let (model, cache, folder, logged) = start_with("forecast-good", now);
    assert!(model.is_some());
    assert_eq!(logged, Vec::<String>::new());
    let kept = cache.get(&url(&denver())).unwrap();
    assert_eq!(kept.kind, KIND);
    assert_eq!(kept.body, recorded(DENVER).body);
    assert_eq!(kept.fetched_at, answered_at(DENVER));
    assert_eq!(kept.fresh_until, answered_at(DENVER).plus(840));
    assert_eq!(names_in(&folder), ["open-meteo-forecast.json"]);

    for file in [
        "forecast-broken",
        "forecast-version-0",
        "forecast-old",
        "forecast-body-error",
    ] {
        let (model, cache, folder, logged) = start_with(file, now);
        assert!(model.is_none(), "{file}");
        assert!(cache.get(&url(&denver())).is_none(), "{file}");
        assert_eq!(names_in(&folder), Vec::<String>::new(), "{file}");
        assert_eq!(logged.len(), 1, "{file}: {logged:?}");
        assert!(logged[0].contains("open-meteo-forecast.json"), "{file}");
    }
}

// At start at the time of the Denver answer, the good cache file alone
// gives the expected Denver model.
#[test]
fn the_good_cache_file_alone_gives_the_denver_model() {
    let (model, _, _, _) = start_with("forecast-good", answered_at(DENVER));
    let expected = expected("expected/om/denver/model.json");
    assert_matches_expected(&to_json(&model.unwrap()), &expected);
}

// The Denver model has current conditions from the forecast with no
// station, hours, days and periods, and none of what the service never
// gives: no town near the place, no words for a day, a night or a period,
// no name of a night, and no daily wind direction.
#[test]
fn a_model_of_the_provider_has_no_station_texts_nearby_or_daily_direction() {
    let mut cache = MemoryCache::new();
    let (result, _) = round_with(DENVER, &denver(), answered_at(DENVER), &mut cache);
    let model = result.unwrap();
    assert_eq!(model.nearby, None);
    let current = model.current.expect("current conditions");
    assert_eq!(current.source, crate::provider::Source::Forecast);
    assert_eq!(current.station, None);
    assert!(!model.hourly.entries.is_empty());
    assert!(!model.daily.entries.is_empty());
    assert!(!model.daily.periods.is_empty());
    for entry in &model.daily.entries {
        assert_eq!(entry.day_text, None, "{}", entry.date);
        assert_eq!(entry.night_text, None, "{}", entry.date);
        assert_eq!(entry.night_name, None, "{}", entry.date);
        assert_eq!(entry.wind_direction_deg, None, "{}", entry.date);
    }
    for period in &model.daily.periods {
        assert_eq!(period.short_text, None, "{:?}", period.name);
    }
}

/// The names in the cache folder at the start of a restore case.
fn start_names(case: &str) -> Vec<String> {
    let case = expected(&format!("expected/settings/restore/{case}.json"));
    let names = case["start"].texts("cache_folder").into_iter();
    names.map(str::to_owned).collect()
}

// The cache folder of the restore case with every file holds each name of
// its start, but the hourly file of the first provider is a symbolic link
// to a file outside the folder, its forecast file is a folder and its
// observation file is a named pipe. Removing the files of every kind of
// both providers, as a restore of the defaults does, removes the link and
// not its target, leaves the folder and the pipe with one log line each,
// and removes the plain files of the kinds, this provider's among them;
// the other files stay. In the case with damaged files the names of the
// kinds that have no entry give no log line.
#[test]
fn a_removal_takes_a_link_not_its_target_and_leaves_a_folder() {
    let root = scratch("open-meteo-remove-kinds");
    let folder = root.join("cache");
    std::fs::create_dir_all(&folder).unwrap();
    let target = root.join("outside.json");
    std::fs::write(&target, "{}").unwrap();
    let names = start_names("everything-set");
    assert!(names.contains(&"open-meteo-forecast.json".to_owned()));
    for name in &names {
        match name.as_str() {
            "nws-hourly.json" => std::os::unix::fs::symlink(&target, folder.join(name)).unwrap(),
            "nws-forecast.json" => std::fs::create_dir(folder.join(name)).unwrap(),
            "nws-observation.json" => crate::testing::make_fifo(&folder.join(name)),
            _ => std::fs::write(folder.join(name), "{}").unwrap(),
        }
    }
    let first = crate::provider::recorded::provider(Box::new(scenario(&[])));
    let second = OpenMeteo::new(Box::new(scenario(&[])));
    let providers: [&dyn Provider; 2] = [first.as_ref(), &second];

    crate::take_logged();
    for provider in providers {
        DiskCache::new(folder.clone(), provider.identity()).remove_kinds(provider.kinds());
    }
    let logged = crate::take_logged();
    assert_eq!(logged.len(), 2, "{logged:?}");
    assert!(logged[0].contains("nws-forecast.json"), "{logged:?}");
    assert!(logged[1].contains("nws-observation.json"), "{logged:?}");
    assert!(target.exists());
    assert!(std::fs::symlink_metadata(folder.join("nws-hourly.json")).is_err());
    assert!(folder.join("nws-forecast.json").is_dir());
    assert_eq!(
        names_in(&folder),
        [
            "notes.txt",
            "nws-forecast.json",
            "nws-observation.json",
            "viewed-alerts.json"
        ]
    );

    let folder = root.join("broken");
    std::fs::create_dir_all(&folder).unwrap();
    let names = start_names("broken-files");
    for name in &names {
        std::fs::write(folder.join(name), "{}").unwrap();
    }
    for provider in providers {
        DiskCache::new(folder.clone(), provider.identity()).remove_kinds(provider.kinds());
    }
    assert_eq!(crate::take_logged(), Vec::<String>::new());
    assert!(!folder.join("nws-hourly.json").exists());
}
