use super::super::round::tests::ALERTS;
use super::*;
use crate::provider::{AlertProvider, Provider, fetch_alerts};
// The alert answers, their expected outcomes, lifetimes and texts have a
// form of their own in version 0.2, so every file is read through the
// overlay of the test data.
use crate::test_values::Fields;
use crate::testing::v02::{answer, read_tsv, recorded, response, scenario};
use crate::testing::{assert_matches_expected, overlay, overlay_files, to_json};
use crate::time::parse_http_date;
use serde_json::json;

const DALLAS: &str = "https://api.weather.gov/alerts/active?point=32.78,-96.80";

/// A moment long after every recorded alert answer, so that a time read
/// against the local clock instead of the answer's own `Date` shows up.
fn later() -> Time {
    parse_http_date("Wed, 25 Nov 2026 12:00:00 GMT").unwrap()
}

/// Fetches the alerts of a place in a cache bound to that place, as every
/// caller of `fetch` binds it: a cache bound to no place keeps nothing.
fn fetch_bound(
    transport: &dyn Transport,
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<AlertList, ProviderError> {
    cache.set_place(&place.text);
    fetch(transport, cache, place, now)
}

/// The place whose alert URL is `url`.
fn place_of(url: &str) -> Place {
    let point = url
        .strip_prefix("https://api.weather.gov/alerts/active?point=")
        .unwrap();
    let (latitude, longitude) = point.split_once(',').unwrap();
    Place::new(latitude.parse().unwrap(), longitude.parse().unwrap())
}

/// The expected outcome files, one per recorded alert answer.
fn outcome_files() -> Vec<Value> {
    overlay_files("expected/alerts/outcomes", "json")
        .iter()
        .map(|name| crate::testing::v02::expected(name))
        .collect()
}

/// The outcome of a fetch in the form of the expected outcome files. A
/// data error comes only from an answer with the status 200, since every
/// other status is an error of its own before the body is read.
fn outcome(file: &str, url: &str, result: &Result<AlertList, ProviderError>) -> Value {
    let (outcome, status, wait, alerts) = match result {
        Ok(list) => ("alerts", Some(200), None, Some(to_json(&list.alerts))),
        Err(error) => {
            let status = match error {
                ProviderError::Service { status, .. } => Some(*status),
                ProviderError::Data(_) => Some(200),
                _ => None,
            };
            (error.kind(), status, error.wait_seconds(), None)
        }
    };
    json!({
        "file": file,
        "url": url,
        "outcome": outcome,
        "status": status,
        "wait_s": wait,
        "alerts": alerts,
    })
}

// The alert request of each place of the coordinate table asks the URL of
// the active alerts with that place text as its one parameter, the comma as
// it is, with exactly the User-Agent and Accept headers and no request for
// the forecast's feature flags.
#[test]
fn the_alert_request_of_each_place_has_its_url_and_two_headers() {
    let rows = read_tsv("expected/coordinates.tsv");
    assert!(rows.len() >= 12);
    for row in rows {
        let place = Place::new(
            row["latitude"].parse().unwrap(),
            row["longitude"].parse().unwrap(),
        );
        let url = format!(
            "https://api.weather.gov/alerts/active?point={}",
            row["path"]
        );
        assert_eq!(alerts_url(&place), url);
        let scenario = scenario(&[(&url, "alerts/live/denver-none")]);
        let mut cache = MemoryCache::new();
        let list = fetch_bound(&scenario, &mut cache, &place, later()).unwrap();
        assert!(list.alerts.is_empty());
        let asked = scenario.asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].url, url);
        let headers: Vec<(&str, &str)> = asked[0]
            .headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            headers,
            [
                ("User-Agent", crate::http::USER_AGENT),
                ("Accept", "application/geo+json")
            ]
        );
    }
}

// A redirect to a path on the same server is followed: the recorded 301,
// served at the alert URL of Denver, points to another path, and the answer
// with no alert served there gives its alert list, with the times of that
// answer.
#[test]
fn a_redirect_on_the_same_server_is_followed_to_the_alert_answer() {
    let target = "https://api.weather.gov/points/39.7456,-104.9923";
    let scenario = scenario(&[
        (ALERTS, "nws/errors/points-five-decimals"),
        (target, "alerts/live/denver-none"),
    ]);
    let mut cache = MemoryCache::new();
    let list = fetch_bound(&scenario, &mut cache, &place_of(ALERTS), later()).unwrap();
    assert_eq!(scenario.urls(), [ALERTS, target]);
    let none = answer("alerts/live/denver-none");
    assert_eq!(list.fetched_at, none.fetched_at);
    assert!(list.alerts.is_empty());
}

// Each recorded alert answer, served at the alert URL of its place, gives
// the outcome, status, wait and alerts of its expected file: the 400 for a
// place outside the service's area is a service error and not a place that
// is not covered, an HTTP-date Retry-After counts from the answer's own
// Date, an answer without a list of items is a data error, and an answer
// that does not read is not kept.
#[test]
fn each_alert_answer_gives_its_expected_outcome() {
    crate::i18n::testing::english();
    let outcomes = outcome_files();
    assert_eq!(outcomes.len(), 20);
    for want in outcomes {
        let file = want.text("file");
        let url = want.text("url");
        let place = place_of(url);
        assert_eq!(alerts_url(&place), url, "{file}");
        let name = file.strip_suffix(".json").unwrap();
        let scenario = scenario(&[(url, name)]);
        let mut cache = MemoryCache::new();
        let result = fetch_bound(&scenario, &mut cache, &place, later());
        assert_eq!(scenario.urls(), [url], "{file}");
        assert_eq!(cache.get(url).is_some(), result.is_ok(), "{file}");
        let got = outcome(file, url, &result);
        assert_matches_expected(&got, &want);
    }
}

// Each answer that reads gives its alerts field by field and in order,
// through the provider's interface as well, and its kept answer gives the
// same list again with no request.
#[test]
fn each_answer_that_reads_gives_its_alerts_field_by_field() {
    crate::i18n::testing::english();
    let mut read = 0;
    for want in outcome_files() {
        if want["outcome"] != "alerts" {
            continue;
        }
        read += 1;
        let file = want.text("file");
        let url = want.text("url");
        let name = file.strip_suffix(".json").unwrap();
        let nws = super::super::Nws::new(Box::new(scenario(&[(url, name)])));
        let provider: &dyn Provider = &nws;
        let alerts = provider.alerts().unwrap();
        let place = place_of(url);
        let mut cache = MemoryCache::new();
        let kept_on = std::sync::atomic::AtomicBool::new(false);
        let list = fetch_alerts(alerts, &place, later(), &mut cache, &kept_on).unwrap();
        assert_matches_expected(&to_json(&list.alerts), &want["alerts"]);
        let kept = answer(name);
        assert_eq!(
            (list.fetched_at, list.fresh_until),
            (kept.fetched_at, kept.fresh_until),
            "{file}"
        );
        assert_eq!(alerts.cached_alerts(&place, &cache), Some(list), "{file}");
        assert!(provider.reads_as(alerts.alert_kind(), &recorded(name).body));
    }
    assert_eq!(read, 12);
}

// The answer of Ocean Shores with its Wind Advisory listed a second time
// under the same ID, last and with another event and severity, gives the
// five alerts of the answer: the advisory once, as its first item gives it.
#[test]
fn of_two_alerts_with_one_id_only_the_first_is_kept() {
    let list = read(&answer("alerts/derived/duplicate-id")).unwrap();
    let body: Value =
        serde_json::from_slice(&recorded("alerts/derived/duplicate-id").body).unwrap();
    let items = body.list("features");
    let repeated = &items.last().unwrap()["properties"];
    assert_eq!(repeated["event"], "Wind Advisory Again");
    let id = repeated.text("id");
    assert_eq!(
        items.iter().filter(|i| i["properties"]["id"] == id).count(),
        2
    );

    assert_eq!(list.alerts.len(), 5);
    let same: Vec<&Alert> = list.alerts.iter().filter(|a| a.id == id).collect();
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].title, "Wind Advisory");
    assert_eq!(same[0].level, Level::Moderate);
}

// Each row of the rule `what` of the text table, whose input is the
// description text and the headline, gives its line: the first sentence of
// the first `* WHAT...` paragraph, else the headline, else none.
#[test]
fn each_description_of_the_table_gives_its_what_line() {
    let rows = text_rows("what");
    assert_eq!(rows.len(), 17);
    for (input, output) in rows {
        let description = paragraphs(&input[0]);
        let want: Option<String> = serde_json::from_str(&output).unwrap();
        assert_eq!(what_line(&description, input[1].as_str()), want, "{input}");
    }
}

// The answer made to try the line under the title holds the Dallas alert
// and eight copies, one for each way the line falls back; each of the nine
// gives the line of its expected file.
#[test]
fn each_copy_of_the_what_line_answer_gives_its_line() {
    let list = read(&answer("alerts/derived/what-line")).unwrap();
    let want = crate::testing::v02::expected("expected/alerts/outcomes/derived/what-line.json");
    let want = want.list("alerts");
    assert_eq!(list.alerts.len(), 9);
    assert_eq!(want.len(), 9);
    for (got, want) in list.alerts.iter().zip(want) {
        assert_eq!(got.id, want.text("id"));
        assert_eq!(got.what.as_deref(), want["what"].as_str(), "{}", got.id);
    }
}

// A recorded body that is no alert answer does not read as one, so that a
// damaged file is not used at start.
#[test]
fn only_a_body_with_a_list_of_items_reads_as_an_alert_answer() {
    let nws = super::super::Nws::new(Box::new(scenario(&[])));
    let kind = nws.alert_kind();
    assert_eq!(kind, "alerts");
    for name in [
        "features-missing",
        "features-not-list",
        "truncated",
        "no-cache-headers",
    ] {
        let body = recorded(&format!("alerts/derived/{name}")).body;
        assert_eq!(
            nws.reads_as(kind, &body),
            name == "no-cache-headers",
            "{name}"
        );
    }
    assert!(!nws.reads_as(kind, &recorded("nws/denver/points").body));
    assert_eq!(
        nws.cached_alerts(&place_of(ALERTS), &MemoryCache::new()),
        None
    );
}

/// The rows of the expected text table for one rule, with the input read
/// from its JSON form.
fn text_rows(rule: &str) -> Vec<(Value, String)> {
    let rows: Vec<(Value, String)> = read_tsv("expected/alerts/texts.tsv")
        .into_iter()
        .filter(|row| row["rule"] == rule)
        .map(|row| {
            (
                serde_json::from_str(&row["input"]).unwrap(),
                row["output"].clone(),
            )
        })
        .collect();
    assert!(!rows.is_empty(), "no rows for {rule}");
    rows
}

// Each time of the expected table reads as its instant in UTC, or does not
// read: an offset or Z is needed, and the date, the hour, the minute, the
// second and the offset must each be in range, with no leap second. An
// offset without its colon, such as -0600, does not read, although a
// forecast time may be written so: the table holds that case too.
#[test]
fn each_time_of_the_table_reads_as_expected() {
    let rows = text_rows("time");
    assert!(
        rows.iter()
            .any(|(input, _)| input.as_str().is_some_and(|t| t.ends_with(":00-0600")))
    );
    for (input, output) in rows {
        let got = alert_time(&input).map(|t| t.to_string());
        let want = (output != "null").then_some(output);
        assert_eq!(got, want, "{input}");
    }
    // A time with an empty fraction does not read either.
    assert_eq!(alert_time(&json!("2026-11-24T23:00:00.Z")), None);
    assert_eq!(alert_time(&json!(null)), None);
    assert_eq!(alert_time(&json!(1_795_483_945)), None);
}

// An alert time with a fraction of thirteen digits reads as the same whole
// second as without it, since the fraction may have any number of digits
// and is dropped.
#[test]
fn an_alert_time_with_a_long_fraction_reads() {
    let got = alert_time(&json!("2026-11-24T23:00:00.1234567890123-06:00"));
    assert_eq!(
        got.map(|t| t.to_string()).as_deref(),
        Some("2026-11-25T05:00:00Z")
    );
}

// Each severity of the expected table gives its level: the four named
// levels in any letter case and with spaces around them, and `unknown` for
// anything else.
#[test]
fn each_severity_of_the_table_gives_its_level() {
    for (input, output) in text_rows("level") {
        assert_eq!(level(&input).name(), output, "{input}");
    }
    assert_eq!(level(&json!(null)), Level::Unknown);
    assert_eq!(level(&json!(3)), Level::Unknown);
}

// Each text of the expected table gives its paragraphs: lines joined with
// one space, trimmed of spaces and tabs, every kind of line end, and empty
// lines that only separate.
#[test]
fn each_text_of_the_table_gives_its_paragraphs() {
    for (input, output) in text_rows("paragraphs") {
        let want: Vec<String> = serde_json::from_str(&output).unwrap();
        assert_eq!(paragraphs(&input), want, "{input}");
    }
    assert!(paragraphs(&json!(null)).is_empty());
    assert!(paragraphs(&json!(["a list"])).is_empty());
}

// Each alert answer has the lifetime of the expected table from its
// headers. Max-age is read when the answer has no Expires; with neither the
// lifetime is a minute. A max-age of `600s` is not a number of seconds,
// so it counts as absent and gives the minute too, as it does for a
// forecast answer, rather than a lifetime of 600 s.
#[test]
fn each_alert_answer_has_its_expected_lifetime() {
    let rows = read_tsv("expected/alerts/freshness.tsv");
    assert_eq!(rows.len(), 19);
    let not_a_number = rows
        .iter()
        .find(|row| row["file"] == "alerts/derived/max-age-not-a-number.json")
        .expect("the table has the answer whose max-age is not a number");
    assert_eq!(not_a_number["lifetime_s"], "60");
    for row in rows {
        let name = row["file"].strip_suffix(".json").unwrap();
        let got = response(name).unwrap();
        assert_eq!(got.status.to_string(), row["status"], "{name}");
        assert_eq!(
            super::super::request::lifetime(Kind::Alerts, &got).to_string(),
            row["lifetime_s"],
            "{name}"
        );
    }
    let mut no_expires = response("alerts/live/dallas-one").unwrap();
    no_expires.headers.retain(|(name, _)| name != "expires");
    assert_eq!(
        super::super::request::lifetime(Kind::Alerts, &no_expires),
        5
    );
}

// An alert answer whose headers promise more than a day stays fresh for one
// day only, as a forecast answer does: a max-age of a week gives one day,
// and so does an Expires two days after its Date with no Cache-Control.
// An Expires one hour away stays one hour, since the cap only shortens.
// The answers are built here, because no recorded alert answer lives that
// long; without the cap an alert answer would be kept for a week.
#[test]
fn an_alert_answer_is_fresh_for_at_most_one_day() {
    let built = |headers: &[(&str, &str)]| crate::http::Response {
        status: 200,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: Vec::new(),
        received_at: later(),
    };
    let lifetime = |response| super::super::request::lifetime(Kind::Alerts, &response);
    let date = ("date", "Wed, 25 Nov 2026 12:00:00 GMT");
    assert_eq!(
        lifetime(built(&[date, ("cache-control", "public, max-age=604800")])),
        86400
    );
    assert_eq!(
        lifetime(built(&[date, ("expires", "Fri, 27 Nov 2026 12:00:00 GMT")])),
        86400
    );
    assert_eq!(
        lifetime(built(&[date, ("expires", "Wed, 25 Nov 2026 13:00:00 GMT")])),
        3600
    );
}

// An alert answer is fresh for a minute after it arrives, whatever its
// shorter max-age says, and for a minute with no cache headers: a second
// fetch within that minute asks nothing, and one at the end of it asks
// again.
#[test]
fn an_alert_answer_is_fresh_for_a_minute() {
    for name in ["alerts/live/dallas-one", "alerts/derived/no-cache-headers"] {
        let url = if name.ends_with("dallas-one") {
            DALLAS
        } else {
            ALERTS
        };
        let place = place_of(url);
        let scenario = scenario(&[(url, name)]);
        let mut cache = MemoryCache::new();
        let arrived = response(name).unwrap().received_at;
        let list = fetch_bound(&scenario, &mut cache, &place, arrived).unwrap();
        assert_eq!(list.fetched_at, arrived, "{name}");
        assert_eq!(list.fresh_until, arrived.plus(60), "{name}");
        fetch_bound(&scenario, &mut cache, &place, arrived.plus(59)).unwrap();
        assert_eq!(scenario.urls().len(), 1, "{name}");
        fetch_bound(&scenario, &mut cache, &place, arrived.plus(60)).unwrap();
        assert_eq!(scenario.urls().len(), 2, "{name}");
    }
}

// An alert answer kept by an earlier round was stamped by a clock that ran
// ahead. With the clock set back 301 s, a fetch asks the URL again, and
// when that request fails the answer stays kept. Set back 300 s, a fetch
// uses it and asks nothing. Within the round that received it, the answer
// is used after the clock is set back 10 minutes.
#[test]
fn an_alert_answer_stamped_more_than_five_minutes_ahead_is_asked_again() {
    let name = "alerts/live/dallas-one";
    let place = place_of(DALLAS);
    let arrived = response(name).unwrap().received_at;
    let settled = || {
        let mut cache = MemoryCache::new();
        fetch_bound(&scenario(&[(DALLAS, name)]), &mut cache, &place, arrived).unwrap();
        cache.take_disk_changes();
        cache
    };

    let mut cache = settled();
    let failing = scenario(&[(DALLAS, "nws/hand/timeout")]);
    let result = fetch_bound(&failing, &mut cache, &place, arrived.plus(-301));
    assert_eq!(result.unwrap_err(), ProviderError::Network);
    assert_eq!(failing.urls(), [DALLAS]);
    assert_eq!(cache.get(DALLAS).unwrap().fetched_at, arrived);

    let mut cache = settled();
    let unasked = scenario(&[]);
    fetch_bound(&unasked, &mut cache, &place, arrived.plus(-300)).unwrap();
    assert!(unasked.urls().is_empty());

    let mut cache = MemoryCache::new();
    let once = scenario(&[(DALLAS, name)]);
    fetch_bound(&once, &mut cache, &place, arrived).unwrap();
    fetch_bound(&once, &mut cache, &place, arrived.plus(-600)).unwrap();
    assert_eq!(once.urls(), [DALLAS]);
}

// Every recorded alert answer has the form of a recorded answer, with the
// kind of the alert answers and the URL of an alert request.
#[test]
fn every_recorded_alert_answer_has_the_kind_of_the_alerts() {
    let metas = overlay_files("alerts", "meta");
    assert_eq!(metas.len(), 20);
    for name in ["what-line", "duplicate-id"] {
        assert!(
            metas.contains(&format!("alerts/derived/{name}.meta")),
            "{name}"
        );
    }
    for name in metas {
        let (_, _, kind, url) = super::super::model_tests::meta_form(&overlay(&name));
        assert_eq!(kind, "alerts", "{name}");
        assert!(
            url.starts_with("https://api.weather.gov/alerts/active?point="),
            "{name}"
        );
    }
}

// A test of the alerts that asks for a URL outside its scenario fails at
// once: the Dallas place against a scenario that serves only Denver.
#[test]
#[should_panic(expected = "which is not in its scenario")]
fn an_alert_request_outside_the_scenario_fails_the_test() {
    let scenario = scenario(&[(ALERTS, "alerts/live/denver-none")]);
    let mut cache = MemoryCache::new();
    let _ = fetch_bound(&scenario, &mut cache, &place_of(DALLAS), later());
}
