//! The Open-Meteo geocoding service, which searches the GeoNames data.
//!
//! One search is one `GET` with the typed text and fixed parameters; the
//! answer is a JSON object whose `results` lists the places found, and that
//! has no `results` at all when nothing matches.

use serde_json::{Map, Value};

use super::{GeoResult, Geocoder, MAX_RESULTS, Outcome, SearchError};
use crate::about::Source;
use crate::http::{Transport, TransportError, USER_AGENT};

/// The start of every search URL; the text follows it.
const SEARCH: &str = "https://geocoding-api.open-meteo.com/v1/search?name=";

/// The last parameter: a JSON answer.
const FORMAT: &str = "&format=json";

/// The credit line that the service's terms and the GeoNames licence ask
/// for, in the language in use.
fn attribution() -> String {
    crate::i18n::fl!("settings-attribution-geocoder")
}

/// The name of the service on the About page and in its copied details.
const NAME: &str = "Open-Meteo geocoder";

/// The headers of a search, and no others: the same identity as the
/// weather requests, and the kind of answer wanted. Nothing else that could
/// tell who is searching is sent.
const HEADERS: [(&str, &str); 2] = [("User-Agent", USER_AGENT), ("Accept", "application/json")];

pub struct OpenMeteo {
    transport: Box<dyn Transport>,
}

impl OpenMeteo {
    pub fn new(transport: Box<dyn Transport>) -> OpenMeteo {
        OpenMeteo { transport }
    }
}

/// The name of the search in its log lines.
const REQUEST: &str = "place search";

impl Geocoder for OpenMeteo {
    // A failed search writes one log line, so that a report of a search
    // that never works shows why. The line holds neither the URL nor the
    // text searched, which the URL carries, and no text of the body, which
    // holds names of places: the error of a body that does not read is
    // only `unreadable`.
    fn search(&self, text: &str) -> Outcome {
        let url = url(text);
        let answer = match self.transport.get(&url, &HEADERS) {
            Ok(answer) => answer,
            Err(TransportError::Network(words)) => {
                crate::http::log_no_answer(REQUEST, &words, &[&url]);
                return Err(SearchError::Network);
            }
            Err(TransportError::NotSent) => return Err(SearchError::Network),
            // A body too large to read cannot be read as a list either.
            Err(TransportError::TooLarge) => return Err(log_unreadable()),
        };
        if answer.status != 200 {
            crate::log(&format!(
                "{REQUEST} failed: service: HTTP {}",
                answer.status
            ));
            return Err(SearchError::Service(answer.status));
        }
        read(&answer.body).map_err(|error| match error {
            SearchError::Data => log_unreadable(),
            other => other,
        })
    }

    fn attribution(&self) -> String {
        attribution()
    }

    // The page names the service without its host, which the name already
    // makes plain.
    fn source(&self) -> Source {
        Source {
            title: || crate::i18n::fl!("about-source-place-search"),
            name: || crate::i18n::fl!("about-source-name-geocoder"),
            copied_name: NAME,
            attribution,
            links: crate::about::no_links,
        }
    }
}

/// The URL of a search for `text`. Every byte of the text in UTF-8 is
/// percent-encoded except letters, digits and `-._~`, so that a space, a
/// comma or a letter outside ASCII reaches the service as typed, and no
/// character of the text can add a parameter of its own. The names come
/// back in the language that the applet shows, where the service has them.
fn url(text: &str) -> String {
    let mut url = String::from(SEARCH);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    // The service is asked for as many results as the list keeps, so that
    // it never sends results that would only be dropped.
    url.push_str(&format!("&count={MAX_RESULTS}"));
    url.push_str("&language=");
    url.push_str(&crate::i18n::language().search_language());
    url.push_str(FORMAT);
    url
}

/// Logs a search whose answer does not read, and gives its error.
fn log_unreadable() -> SearchError {
    crate::log(&format!("{REQUEST} failed: data: unreadable"));
    SearchError::Data
}

/// Reads the body of a 200 answer. An object with no `results` is how the
/// service says that nothing matched.
fn read(body: &[u8]) -> Outcome {
    let Ok(Value::Object(answer)) = serde_json::from_slice::<Value>(body) else {
        return Err(SearchError::Data);
    };
    let results = match answer.get("results") {
        None => return Ok(Vec::new()),
        Some(Value::Array(results)) => results,
        Some(_) => return Err(SearchError::Data),
    };
    Ok(results
        .iter()
        .filter_map(|r| result(r.as_object()?))
        .take(MAX_RESULTS)
        .collect())
}

/// One element of `results`, when it has a name and coordinates on the
/// globe; an element without them cannot be chosen, so it is left out
/// rather than failing the whole search.
fn result(fields: &Map<String, Value>) -> Option<GeoResult> {
    let name = present(fields, "name")?;
    let latitude = fields.get("latitude")?.as_f64()?;
    let longitude = fields.get("longitude")?.as_f64()?;
    if !crate::provider::on_globe(latitude, longitude) {
        return None;
    }
    Some(GeoResult::new(
        fields.get("id").and_then(Value::as_i64),
        name,
        (latitude, longitude),
        present(fields, "admin1"),
        present(fields, "country"),
        present(fields, "country_code"),
        present(fields, "timezone"),
    ))
}

/// A text field that is a string with more than white space in it, kept
/// as it came. A blank text is treated as absent, so that a label never
/// ends in an empty part.
fn present(fields: &Map<String, Value>, key: &str) -> Option<String> {
    fields
        .get(key)?
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geocoder::message;
    use crate::test_values::Fields;
    use crate::testing::{Scenario, assert_matches_expected, read_tsv, to_json};
    use serde_json::json;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;

    fn geocoder_over(pairs: &[(&str, &str)]) -> (OpenMeteo, Arc<Scenario>) {
        let scenario = Arc::new(Scenario::new(pairs));
        (OpenMeteo::new(Box::new(scenario.clone())), scenario)
    }

    /// The geocoder over a scenario whose answers are read as the tests of
    /// version 0.2 read them, with the newer form of a file where there is
    /// one.
    fn geocoder_over_v02(pairs: &[(&str, &str)]) -> OpenMeteo {
        let scenario = Arc::new(crate::testing::v02::scenario(pairs));
        OpenMeteo::new(Box::new(scenario))
    }

    /// The folder under `tests/data/geo/` that holds the recorded answer of
    /// an expected outcome, in the newer forms too.
    fn answer_file(name: &str) -> String {
        ["live", "hand", "derived"]
            .iter()
            .map(|folder| format!("geo/{folder}/{name}"))
            .find(|file| crate::testing::overlay(&format!("{file}.meta")).exists())
            .unwrap_or_else(|| panic!("no recorded answer for {name}"))
    }

    /// The outcome of a search for `text` as the expected outcomes write
    /// it: its kind, its status, the message of the settings page and the
    /// results.
    fn outcome_value(text: &str, outcome: &Outcome) -> Value {
        let (kind, status) = match outcome {
            Ok(_) => ("results", json!(200)),
            Err(SearchError::Network) => ("network", json!(null)),
            Err(SearchError::Service(status)) => ("service", json!(status)),
            Err(SearchError::Data) => ("data", json!(200)),
        };
        json!({
            "text": text,
            "outcome": kind,
            "status": status,
            "message": message(text, outcome),
            "results": to_json(&outcome.clone().unwrap_or_default()),
        })
    }

    // Each typed text of the searches table is trimmed and checked as the
    // settings page does it: a text of 2 letters or more is sent once, at
    // exactly the URL of the table, and a shorter one sends nothing and
    // gives the table's message.
    #[test]
    fn each_typed_text_is_sent_at_its_url_or_refused() {
        crate::i18n::testing::english();
        let rows = read_tsv("expected/geo/searches.tsv");
        assert!(rows.len() >= 15);
        for row in rows {
            let typed: String = serde_json::from_str(&row["typed"]).unwrap();
            match crate::settings::search_text(&typed) {
                Ok(text) => {
                    assert_eq!(row["sent"], "yes", "{typed:?}");
                    let (geocoder, scenario) =
                        geocoder_over(&[(row["url"].as_str(), "geo/live/no-match")]);
                    let _ = geocoder.search(&text);
                    assert_eq!(scenario.urls(), [row["url"].clone()], "{typed:?}");
                }
                Err(refused) => {
                    assert_eq!(row["sent"], "no", "{typed:?}");
                    assert_eq!(refused, row["message"], "{typed:?}");
                }
            }
        }
    }

    // A search carries the applet's User-Agent and asks for plain JSON,
    // with no other header. A redirect is an answer, not followed: the 301
    // with a Location gives a service error after one request.
    #[test]
    fn a_search_sends_two_headers_and_follows_no_redirect() {
        crate::i18n::testing::english();
        let denver = url("Denver");
        let (geocoder, scenario) = geocoder_over(&[(denver.as_str(), "geo/live/denver")]);
        assert_eq!(geocoder.search("Denver").map(|r| r.len()), Ok(10));
        let headers = &scenario.asked()[0].headers;
        let expected_agent = format!(
            "sundog/{} (https://github.com/elalonde/sundog)",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(
            headers,
            &[
                ("User-Agent".to_owned(), expected_agent),
                ("Accept".to_owned(), "application/json".to_owned()),
            ]
        );

        let (geocoder, scenario) = geocoder_over(&[(denver.as_str(), "geo/derived/redirect-301")]);
        assert_eq!(geocoder.search("Denver"), Err(SearchError::Service(301)));
        assert_eq!(scenario.urls(), [denver]);
    }

    // Every recorded search answer, served at the URL of the text it
    // answers, gives the expected outcome: its kind, its status, the
    // message of the settings page and each result field by field, the
    // coordinates within the bound of the number comparison. The answers
    // and outcomes are listed and read with their newer forms, among them
    // the answer whose results lie at the ends of both ranges.
    #[test]
    fn each_recorded_answer_gives_its_expected_outcome() {
        crate::i18n::testing::english();
        let names: Vec<String> = crate::testing::overlay_names("expected/geo/outcomes")
            .into_iter()
            .filter_map(|f| f.strip_suffix(".json").map(str::to_owned))
            .collect();
        assert_eq!(names.len(), 18, "{names:?}");
        assert!(names.iter().any(|n| n == "bounds"), "{names:?}");
        for name in names {
            let want = crate::testing::v02::expected(&format!("expected/geo/outcomes/{name}.json"));
            let text = want.text("text");
            let file = answer_file(&name);
            let geocoder = geocoder_over_v02(&[(url(text).as_str(), file.as_str())]);
            let outcome = geocoder.search(text);
            // The differences that the assertion lists do not say which
            // answer they are of; the test's output, which a failing test
            // shows, does.
            println!("{name}");
            assert_matches_expected(&outcome_value(text, &outcome), &want);
        }
    }

    // The answer with results at latitude 90 and -90 and at longitude 180
    // and -180, besides one at latitude 90.0001 and one at longitude
    // -180.0001, gives its expected outcome: the four at the ends of the
    // ranges are kept, after the first result of the answer, and the two
    // past them are left out.
    #[test]
    fn the_ends_of_both_ranges_are_kept_and_past_them_left_out() {
        crate::i18n::testing::english();
        let want = crate::testing::v02::expected("expected/geo/outcomes/bounds.json");
        let text = want.text("text");
        let geocoder = geocoder_over_v02(&[(url(text).as_str(), "geo/derived/bounds")]);
        let outcome = geocoder.search(text);
        assert_matches_expected(&outcome_value(text, &outcome), &want);
        let kept: Vec<(f64, f64)> = outcome
            .unwrap()
            .iter()
            .map(|r| (r.latitude, r.longitude))
            .collect();
        assert_eq!(
            kept[1..],
            [(90.0, 0.0), (-90.0, 0.0), (0.0, 180.0), (0.0, -180.0)]
        );
    }

    // The answer with thirteen elements, the fifth of them at latitude 91,
    // gives its expected outcome: exactly ten results, the first ten usable
    // ones in the order of the answer, so the last one listed is the
    // eleventh element. Cutting the answer at ten elements before leaving
    // out the unusable one would list only nine and end one place early.
    #[test]
    fn ten_results_are_kept_after_an_unusable_one_is_left_out() {
        crate::i18n::testing::english();
        let want = crate::testing::v02::expected("expected/geo/outcomes/more-than-ten.json");
        let text = want.text("text");
        let geocoder = geocoder_over_v02(&[(url(text).as_str(), "geo/derived/more-than-ten")]);
        let outcome = geocoder.search(text);
        assert_matches_expected(&outcome_value(text, &outcome), &want);
        let names: Vec<String> = outcome.unwrap().into_iter().map(|r| r.label).collect();
        assert_eq!(names.len(), 10, "{names:?}");
        assert_eq!(names[9], "Kept 10, Colorado, United States");
        assert!(
            !names.iter().any(|n| n.starts_with("Too Far North")),
            "{names:?}"
        );
    }

    // A search for a URL that the scenario does not hold fails the test at
    // once rather than reaching the network. A recorded file is served at
    // the URL of its pair, whatever URL it was recorded at: the Kremmling
    // answer served at the Denver URL gives the Kremmling results.
    #[test]
    fn the_test_transport_serves_only_its_scenario() {
        crate::i18n::testing::english();
        let (geocoder, scenario) = geocoder_over(&[(url("Denver").as_str(), "geo/live/denver")]);
        let outside = catch_unwind(AssertUnwindSafe(|| geocoder.search("Paris")));
        assert!(outside.is_err(), "a URL outside the scenario was answered");
        assert_eq!(scenario.urls(), [url("Paris")]);

        let (geocoder, _) = geocoder_over(&[(url("Denver").as_str(), "geo/live/kremmling-co")]);
        let results = geocoder.search("Denver").unwrap();
        assert_eq!(results[0].label, "Kremmling, Colorado, United States");
    }

    /// A transport that never gets an answer, and says so in words that
    /// name the URL it was asked for, as the real transport can.
    struct NoAnswer;

    impl Transport for NoAnswer {
        fn get(
            &self,
            url: &str,
            _: &[(&str, &str)],
        ) -> Result<crate::http::Response, TransportError> {
            Err(TransportError::Network(format!("GET {url}: timed out")))
        }
    }

    // A search whose transport fails, with words that name its URL in the
    // percent form that the search sends, logs one line with a marker in
    // place of the URL, and so neither the URL nor the text searched.
    #[test]
    fn a_search_without_network_logs_neither_its_url_nor_the_text_searched() {
        crate::i18n::testing::english();
        crate::take_logged();
        let outcome = OpenMeteo::new(Box::new(NoAnswer)).search("Leadville, CO");
        assert_eq!(outcome, Err(SearchError::Network));
        assert_eq!(
            crate::take_logged(),
            ["place search failed: network: GET <url>: timed out"]
        );
    }

    // A search answered 200 with a body cut short, which holds the name of
    // a place, logs that the answer does not read and no text of the body;
    // a search answered 503 logs the status.
    #[test]
    fn a_failed_search_logs_its_cause_and_no_name_of_a_place() {
        crate::i18n::testing::english();
        let (geocoder, _) = geocoder_over(&[(url("Denver").as_str(), "geo/derived/truncated")]);
        crate::take_logged();
        assert_eq!(geocoder.search("Denver"), Err(SearchError::Data));
        assert_eq!(
            crate::take_logged(),
            ["place search failed: data: unreadable"]
        );

        let (geocoder, _) = geocoder_over(&[(url("Denver").as_str(), "geo/hand/unavailable-503")]);
        assert_eq!(geocoder.search("Denver"), Err(SearchError::Service(503)));
        assert_eq!(
            crate::take_logged(),
            ["place search failed: service: HTTP 503"]
        );
    }

    // The attribution that the settings page shows comes from here.
    #[test]
    fn the_attribution_names_the_service_and_the_data() {
        crate::i18n::testing::english();
        let (geocoder, _) = geocoder_over(&[]);
        assert_eq!(
            geocoder.attribution(),
            "Place search by Open-Meteo.com, location data from GeoNames (CC BY 4.0)"
        );
    }

    // Every recorded answer of the place search, in its newer form where
    // it has one, has the form of a recorded answer, in order, with the
    // kind of a search and the URL of the search it answers; the
    // handwritten and derived ones say so.
    // With the Esperanto test catalog in use, the search for Denver asks
    // the names in Esperanto, at the English URL with only the language
    // changed. The recorded answer served at that URL gives the expected
    // outcome of Denver, as with English: the language changes what is
    // asked, not how the answer is read. The test transport answers no
    // other URL, so the outcome also shows which URL was asked.
    #[test]
    fn a_search_in_another_language_asks_for_its_names_and_reads_as_before() {
        crate::i18n::testing::english();
        let english = url("Denver");
        assert!(english.ends_with("&language=en&format=json"), "{english}");
        let want = crate::testing::v02::expected("expected/geo/outcomes/denver.json");

        crate::i18n::testing::esperanto();
        let esperanto = url("Denver");
        assert_eq!(esperanto, english.replace("&language=en&", "&language=eo&"));
        let geocoder = geocoder_over_v02(&[(esperanto.as_str(), "geo/live/denver")]);
        let outcome = geocoder.search("Denver");

        // The expected outcome holds the settings page's English message.
        crate::i18n::testing::english();
        assert_matches_expected(&outcome_value("Denver", &outcome), &want);
    }

    #[test]
    fn every_recorded_search_answer_has_the_recorded_form() {
        let mut checked = 0;
        for folder in ["live", "hand", "derived"] {
            for file in crate::testing::overlay_names(&format!("geo/{folder}")) {
                let Some(name) = file.strip_suffix(".meta") else {
                    continue;
                };
                let meta = std::fs::read_to_string(crate::testing::overlay(&format!(
                    "geo/{folder}/{file}"
                )))
                .unwrap();
                let keys: Vec<&str> = meta
                    .lines()
                    .map(|l| l.split_once(": ").unwrap().0)
                    .collect();
                assert_eq!(keys[..4], ["status", "source", "kind", "url"], "{file}");
                let order = crate::http::KEPT_HEADERS;
                let headers: Vec<usize> = keys[4..]
                    .iter()
                    .map(|k| order.iter().position(|h| h == k).expect(k))
                    .collect();
                assert!(headers.is_sorted(), "{file}");
                let recorded = crate::testing::v02::recorded(&format!("geo/{folder}/{name}"));
                assert_eq!(recorded.meta["kind"], "search", "{file}");
                assert!(recorded.meta["url"].starts_with(SEARCH), "{file}");
                let source = &recorded.meta["source"];
                match folder {
                    "live" => assert_eq!(source, "live"),
                    "hand" => assert_eq!(source, "handwritten"),
                    _ => assert!(source.starts_with("derived: "), "{file}"),
                }
                checked += 1;
            }
        }
        assert_eq!(checked, 18);
    }
}
