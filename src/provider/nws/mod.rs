//! The provider for the US National Weather Service, `api.weather.gov`.
//!
//! NWS has no single forecast request: a round asks for the grid point of
//! the place, then for the forecasts, grid data and observations that the
//! point names. This folder holds those requests and how their answers are
//! read into the forecast model, and the request for the active alerts of
//! the place and how its answer is read into the alert model.

#[cfg(test)]
mod alert_rounds;
mod alerts;
#[cfg(test)]
mod cache_files;
mod condition;
#[cfg(test)]
mod edge_tests;
mod grid;
mod model;
#[cfg(test)]
mod place_change;
mod quantity;
#[cfg(test)]
mod refresh_rounds;
mod request;
mod round;

use request::Kind;

/// The recorded rounds of Denver and Leadville, for the tests of other
/// modules that run this provider without the network.
#[cfg(test)]
pub(crate) mod recorded {
    pub(crate) use super::place_change::{LEADVILLE, LEADVILLE_ALERTS};
    pub(crate) use super::round::tests::{DENVER, DENVER_ALERTS, POINTS, denver_now};
}

use super::{AlertList, AlertProvider, Forecast, Place, Provider, ProviderError};
use crate::cache::MemoryCache;
use crate::http::Transport;
use crate::time::Time;

/// The NWS provider, with the transport its requests go through.
pub struct Nws {
    transport: Box<dyn Transport>,
}

impl Nws {
    pub fn new(transport: Box<dyn Transport>) -> Nws {
        Nws { transport }
    }
}

impl Provider for Nws {
    fn identity(&self) -> &'static str {
        "nws"
    }

    fn kinds(&self) -> &'static [&'static str] {
        &Kind::NAMES
    }

    fn source(&self) -> crate::about::Source {
        crate::about::Source {
            title: || crate::i18n::fl!("about-source-forecast-alerts"),
            // The service's own name, which stays as it is in every
            // language.
            name: || "US National Weather Service (api.weather.gov)".to_owned(),
            copied_name: crate::provider::full_name(self.identity()),
            attribution: || crate::i18n::fl!("about-attribution-nws"),
            links: crate::about::no_links,
        }
    }

    fn fetch(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
    ) -> Result<Forecast, ProviderError> {
        round::round(self.transport.as_ref(), cache, place, now)
    }

    fn reads_as(&self, kind: &str, body: &[u8]) -> bool {
        Kind::from_name(kind).is_some_and(|kind| model::check(kind, body).is_ok())
    }

    fn cached_model(&self, place: &Place, now: Time, cache: &mut MemoryCache) -> Option<Forecast> {
        round::cached_round(cache, place, now).ok()
    }

    fn alerts(&self) -> Option<&dyn AlertProvider> {
        Some(self)
    }
}

impl AlertProvider for Nws {
    fn alert_kind(&self) -> &'static str {
        Kind::Alerts.name()
    }

    fn fetch_alerts(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
    ) -> Result<AlertList, ProviderError> {
        alerts::fetch(self.transport.as_ref(), cache, place, now)
    }

    fn cached_alerts(&self, place: &Place, cache: &MemoryCache) -> Option<AlertList> {
        alerts::cached(cache, place)
    }
}

/// The Denver model at the time of its expected file, for the tests of the
/// parts of the applet that read a model.
#[cfg(test)]
pub fn denver_model() -> super::Forecast {
    tests::denver()
}

/// The Leadville model at the time of its expected file.
#[cfg(test)]
pub fn leadville_model() -> super::Forecast {
    tests::leadville()
}

/// The alert list of a recorded alert answer, a path under the test data
/// read through the overlay of version 0.2, as if it had arrived at
/// `fetched_at`.
#[cfg(test)]
pub fn recorded_alerts_v02(file: &str, fetched_at: Time) -> AlertList {
    let file = crate::testing::overlay(file);
    let answer = super::Answer {
        body: std::fs::read(&file).unwrap(),
        fetched_at,
        fresh_until: fetched_at.plus(60),
    };
    alerts::read(&answer).unwrap_or_else(|e| panic!("{}: {e:?}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::model::{
        Points, Round, STATIONS_KEPT, make_model, observation_condition, stations,
        usable_observation,
    };
    use super::round::tests::has_no_grid_values;
    use super::*;
    use crate::provider::{Answer, Forecast, ProviderError, Source};
    use crate::test_values::Fields;
    use crate::testing::v02::{answer, answered_at, expected, recorded};
    use crate::testing::{assert_matches_expected, to_json};
    use crate::time::Time;

    /// The answers of a round, by file name under `tests/data/`.
    struct Files<'a> {
        points: &'a str,
        forecast: &'a str,
        hourly: &'a str,
        griddata: Option<&'a str>,
        stations: &'a str,
        /// The observation file of each station, by station ID.
        observation: ObservationFile,
    }

    /// Gives the observation file of a station by its ID, or none when the
    /// station is not to be asked.
    type ObservationFile = fn(&str) -> Option<String>;

    fn denver_files() -> Files<'static> {
        Files {
            points: "nws/denver/points",
            forecast: "nws/denver/forecast",
            hourly: "nws/denver/hourly",
            griddata: Some("nws/denver/griddata"),
            stations: "nws/denver/stations",
            observation: |id| Some(format!("nws/denver/observation-{}", id.to_lowercase())),
        }
    }

    /// The Denver answers with `forecast` as the 12-hour forecast.
    fn denver_with_forecast(forecast: &'static str) -> Files<'static> {
        Files {
            forecast,
            ..denver_files()
        }
    }

    fn leadville_files() -> Files<'static> {
        Files {
            points: "nws/leadville/points",
            forecast: "nws/leadville/forecast",
            hourly: "nws/leadville/hourly",
            griddata: Some("nws/leadville/griddata"),
            stations: "nws/leadville/stations",
            observation: |id| (id == "KLXV").then(|| "nws/leadville/observation-klxv".to_owned()),
        }
    }

    /// Makes the model at `now` from recorded answers, asking the stations
    /// of the station list in order until one gives a usable observation,
    /// as a round does.
    fn model_at(now: Time, files: &Files<'_>) -> Result<Forecast, ProviderError> {
        model_with(now, files, &answer(files.forecast), &answer(files.hourly))
    }

    /// The model as `model_at` makes it, with `forecast` and `hourly` in
    /// place of the answers that `files` names for them.
    fn model_with(
        now: Time,
        files: &Files<'_>,
        forecast: &Answer,
        hourly: &Answer,
    ) -> Result<Forecast, ProviderError> {
        let points = answer(files.points);
        let griddata = files.griddata.map(answer);
        let mut observations: Vec<(String, Answer)> = Vec::new();
        for station in stations(&recorded(files.stations).body) {
            let Some(file) = (files.observation)(&station) else {
                break;
            };
            let observation = answer(&file);
            let usable = usable_observation(&observation.body, now);
            observations.push((station, observation));
            if usable {
                break;
            }
        }
        let round = Round {
            points: &points,
            forecast,
            hourly,
            griddata: griddata.as_ref(),
            observations: observations.iter().map(|(s, a)| (s.clone(), a)).collect(),
        };
        make_model(now, &round)
    }

    // Now in the expected models is the time of the last observation read.
    pub(super) fn denver() -> Forecast {
        model_at(answered_at("nws/denver/observation-kapa"), &denver_files()).unwrap()
    }

    pub(super) fn leadville() -> Forecast {
        model_at(
            answered_at("nws/leadville/observation-klxv"),
            &leadville_files(),
        )
        .unwrap()
    }

    // The Denver round gives the expected Denver model field by field, the
    // times of each answer and the current conditions included.
    #[test]
    fn denver_round_gives_the_expected_model() {
        let model = denver();
        assert_eq!(model.hourly.entries.len(), 156);
        assert_eq!(model.daily.entries.len(), 7);
        assert_matches_expected(&to_json(&model), &expected("expected/denver/model.json"));
    }

    // The Leadville round, with snow in its forecast, gives the expected
    // Leadville model field by field.
    #[test]
    fn leadville_round_gives_the_expected_model() {
        let model = leadville();
        assert!(
            model
                .daily
                .entries
                .iter()
                .any(|d| d.snow_mm.unwrap_or(0.0) > 0.0)
        );
        assert_matches_expected(&to_json(&model), &expected("expected/leadville/model.json"));
    }

    // The Leadville round, whose grid holds amounts of precipitation over
    // 6-hour intervals, gives each hour the dew point and the words of its
    // own period and a sixth of the amount of the interval that holds it,
    // read from the layer of all precipitation and not from the snowfall.
    // The Denver round, with no precipitation in its grid, gives every hour
    // an amount of 0. In both, the current conditions and the daily
    // entries have none of the three fields of the hour.
    #[test]
    fn each_hour_has_the_dew_point_words_and_share_of_the_amount() {
        let body = |name: &str| -> serde_json::Value {
            serde_json::from_slice(&recorded(name).body).unwrap()
        };
        let model = leadville();
        let hourly = body("nws/leadville/hourly");
        let periods = hourly["properties"].list("periods");
        for entry in &model.hourly.entries {
            let period = periods
                .iter()
                .find(|p| p.time("startTime") == entry.start)
                .unwrap();
            assert_eq!(entry.dew_point_c, period["dewpoint"]["value"].as_f64());
            assert_eq!(
                entry.short_text.as_deref(),
                period["shortForecast"].as_str()
            );
        }
        let grid = body("nws/leadville/griddata");
        let amounts = grid["properties"]["quantitativePrecipitation"].list("values");
        let mut shared = 0;
        for value in amounts {
            let (Some(valid), Some(amount)) =
                (value["validTime"].as_str(), value["value"].as_f64())
            else {
                continue;
            };
            let Some(start) = valid.strip_suffix("/PT6H") else {
                continue;
            };
            let start = crate::time::parse_iso(start).unwrap().time;
            for entry in &model.hourly.entries {
                if entry.start >= start && entry.start < start.plus(6 * 3600) {
                    let got = entry.precip_mm.unwrap();
                    assert!((got - amount / 6.0).abs() < 1e-9, "{}: {got}", entry.start);
                    shared += 1;
                }
            }
        }
        assert!(shared >= 12, "{shared}");
        let denver = denver();
        assert!(
            denver
                .hourly
                .entries
                .iter()
                .all(|e| e.precip_mm == Some(0.0))
        );
        for model in [&model, &denver] {
            let json = to_json(model);
            let mut others = vec![&json["current"]];
            others.extend(json["daily"].list("entries"));
            for other in others {
                for key in ["dew_point_c", "precip_mm", "short_text"] {
                    assert!(other.get(key).is_none(), "{key}: {other}");
                }
            }
        }
    }

    // The hourly entries of Denver are those of the expected model, and the
    // hour that ended before now is not among them.
    #[test]
    fn denver_hourly_entries_are_those_that_end_after_now() {
        let model = denver();
        let expected_model = expected("expected/denver/model.json");
        assert_matches_expected(&to_json(&model.hourly), &expected_model["hourly"]);
        assert!(model.hourly.entries.iter().all(|e| e.end > model.now));
        // An hour later the first hour has ended and is left out.
        let later = model.now.plus(3600);
        let model_later = model_at(later, &denver_files()).unwrap();
        assert_eq!(model_later.hourly.entries.len(), 155);
        assert_eq!(model_later.hourly.entries[0], model.hourly.entries[1]);
    }

    // The hourly feels-like temperature and snow of Leadville come from the
    // grid as in the expected model; the snow over a span that starts after
    // the grid's snow layer ends is absent, not 0.
    #[test]
    fn leadville_hourly_feels_like_and_snow_come_from_the_grid() {
        let model = leadville();
        let expected_model = expected("expected/leadville/model.json");
        let entries = expected_model["hourly"].list("entries");
        assert_eq!(model.hourly.entries.len(), entries.len());
        let mut snowy = 0;
        for (got, want) in model.hourly.entries.iter().zip(entries) {
            let got = to_json(got);
            for field in ["start", "feels_like_c", "snow_mm"] {
                assert_matches_expected(&got[field], &want[field]);
            }
            snowy += usize::from(got["snow_mm"].as_f64().unwrap_or(0.0) > 0.0);
        }
        assert!(snowy > 0);

        let grid_body: serde_json::Value =
            serde_json::from_slice(&recorded("nws/leadville/griddata").body).unwrap();
        let grid = grid::Grid::read(&grid_body);
        let layer_end = grid_body["properties"]["snowfallAmount"]
            .list("values")
            .iter()
            .filter_map(|v| {
                let (start, duration) = v["validTime"].as_str()?.split_once('/')?;
                let start = crate::time::parse_iso(start)?.time;
                Some(start.plus(crate::time::parse_duration(duration)?))
            })
            .max()
            .unwrap();
        assert_eq!(
            grid.snowfall_amount
                .amount_over(layer_end, layer_end.plus(3600)),
            None
        );
        assert_eq!(
            grid.snowfall_amount
                .amount_over(layer_end.plus(7200), layer_end.plus(10_800)),
            None
        );
        assert!(
            grid.snowfall_amount
                .amount_over(layer_end.plus(-3600), layer_end)
                .is_some()
        );
    }

    // The daily entries of Leadville are those of the expected model, and a
    // forecast that begins with an overnight period gives the expected daily
    // part, with the overnight period the night of no day.
    #[test]
    fn daily_entries_pair_each_day_with_the_night_after_it() {
        let model = leadville();
        let expected_model = expected("expected/leadville/model.json");
        assert_matches_expected(&to_json(&model.daily), &expected_model["daily"]);

        let overnight = denver_with_forecast("nws/derived/forecast-overnight");
        let model = model_at(answered_at("nws/derived/forecast-overnight"), &overnight).unwrap();
        assert_matches_expected(
            &to_json(&model.daily),
            &expected("expected/denver/daily-overnight.json"),
        );
    }

    // The Denver answers, with an hourly answer in which the period from
    // 08:00 of the first day has no humidity of its own, at that answer's
    // Date, half an hour after the day's first hourly period has ended,
    // give the expected daily entries. The day's humidity is the mean of
    // the other periods that start within the day period: the grid's value
    // for the missing hour is not used, and the hour that has ended, which
    // is no longer an hourly entry, still counts.
    #[test]
    fn daily_humidity_is_the_mean_of_the_hours_that_have_their_own() {
        let gap = "nws/derived/hourly-humidity-gap";
        let files = Files {
            hourly: gap,
            ..denver_files()
        };
        let now = answered_at(gap);
        let model = model_at(now, &files).unwrap();
        assert_matches_expected(
            &to_json(&model.daily),
            &expected("expected/denver/daily-humidity.json"),
        );

        // The hour from 06:00 local has ended at now, so it is not among
        // the hourly entries, though it counts for the day.
        let six = crate::time::parse_iso("2026-11-24T06:00:00-07:00")
            .unwrap()
            .time;
        assert!(six.plus(3600) <= now);
        assert!(model.hourly.entries.iter().all(|e| e.start > six));
        assert_eq!(model.daily.entries[0].start, six);
    }

    // The 12-hour forecast in the older plain form gives the expected daily
    // entries, the same model as the quantity form would.
    #[test]
    fn the_older_plain_forecast_gives_the_expected_daily_entries() {
        let legacy = denver_with_forecast("nws/denver/forecast-legacy");
        let model = model_at(answered_at("nws/denver/observation-kapa"), &legacy).unwrap();
        assert_matches_expected(
            &to_json(&model.daily),
            &expected("expected/denver/daily-legacy.json"),
        );
    }

    // Each daily entry of the Denver and Leadville rounds, of the older
    // plain forecast and of the forecast that begins with an overnight
    // period holds the text of its day, the text of its night and the
    // night's name as the expected files give them, and each holds texts.
    // The Denver forecast with a blank day text, a night text of spaces and
    // a night with no name gives the expected daily entries, in which none
    // of the three is an empty text: each is absent.
    #[test]
    fn daily_entries_hold_the_texts_of_their_day_and_night() {
        let overnight = denver_with_forecast("nws/derived/forecast-overnight");
        let legacy = denver_with_forecast("nws/denver/forecast-legacy");
        let cases = [
            (
                denver(),
                expected("expected/denver/model.json")["daily"].clone(),
            ),
            (
                leadville(),
                expected("expected/leadville/model.json")["daily"].clone(),
            ),
            (
                model_at(answered_at("nws/denver/observation-kapa"), &legacy).unwrap(),
                expected("expected/denver/daily-legacy.json"),
            ),
            (
                model_at(answered_at("nws/derived/forecast-overnight"), &overnight).unwrap(),
                expected("expected/denver/daily-overnight.json"),
            ),
        ];
        for (model, want) in cases {
            let entries = want.list("entries");
            assert_eq!(model.daily.entries.len(), entries.len());
            for (got, want) in model.daily.entries.iter().zip(entries) {
                assert!(got.day_text.is_some(), "{}", got.date);
                let got = to_json(got);
                for field in ["day_text", "night_text", "night_name"] {
                    assert_eq!(got[field], want[field], "{} {field}", want["date"]);
                }
            }
            assert!(model.daily.entries.iter().any(|e| e.night_name.is_some()));
        }

        let no_text = denver_with_forecast("nws/derived/forecast-no-text");
        let model = model_at(answered_at("nws/derived/forecast-no-text"), &no_text).unwrap();
        assert_matches_expected(
            &to_json(&model.daily),
            &expected("expected/denver/daily-no-text.json"),
        );
        let first = &model.daily.entries[0];
        assert_eq!((&first.day_text, &first.night_text), (&None, &None));
        assert!(first.night_name.is_some());
        let second = &model.daily.entries[1];
        assert!(second.night_text.is_some());
        assert_eq!(second.night_name, None);
        for entry in &model.daily.entries {
            for text in [&entry.day_text, &entry.night_text, &entry.night_name] {
                assert!(text.as_deref().is_none_or(|t| !t.trim().is_empty()));
            }
        }
    }

    // The half-day periods of the Denver and Leadville rounds, of the older
    // plain forecast, of the forecast that begins with an overnight period,
    // of the hourly answer with a gap in its humidity and of the forecast
    // with blank texts are those of the expected files, field by field and
    // in order. In the Denver evening the first period is tonight, a night
    // that belongs to no daily entry, and the short words are the service's
    // short forecast, not its long text.
    #[test]
    fn the_periods_ahead_are_those_of_the_expected_files() {
        let humidity_gap = Files {
            hourly: "nws/derived/hourly-humidity-gap",
            ..denver_files()
        };
        let kapa = answered_at("nws/denver/observation-kapa");
        let cases = [
            (
                denver(),
                expected("expected/denver/model.json")["daily"].clone(),
            ),
            (
                leadville(),
                expected("expected/leadville/model.json")["daily"].clone(),
            ),
            (
                model_at(kapa, &denver_with_forecast("nws/denver/forecast-legacy")).unwrap(),
                expected("expected/denver/daily-legacy.json"),
            ),
            (
                model_at(
                    answered_at("nws/derived/forecast-overnight"),
                    &denver_with_forecast("nws/derived/forecast-overnight"),
                )
                .unwrap(),
                expected("expected/denver/daily-overnight.json"),
            ),
            (
                model_at(
                    answered_at("nws/derived/hourly-humidity-gap"),
                    &humidity_gap,
                )
                .unwrap(),
                expected("expected/denver/daily-humidity.json"),
            ),
            (
                model_at(
                    answered_at("nws/derived/forecast-no-text"),
                    &denver_with_forecast("nws/derived/forecast-no-text"),
                )
                .unwrap(),
                expected("expected/denver/daily-no-text.json"),
            ),
        ];
        for (model, want) in &cases {
            assert!(!model.daily.periods.is_empty());
            assert_matches_expected(&to_json(&model.daily.periods), &want["periods"]);
        }

        let evening = &cases[0].0.daily;
        let tonight = &evening.periods[0];
        assert_eq!(tonight.name.as_deref(), Some("Tonight"));
        assert!(!tonight.is_day);
        assert!(evening.entries.iter().all(|e| e.start != tonight.start));
        assert_eq!(evening.periods[1].short_text.as_deref(), Some("Sunny"));
    }

    // A period that ends exactly at now is over and left out; at one
    // second before its end it is still the first period ahead.
    #[test]
    fn a_period_that_ends_at_now_is_not_ahead() {
        let model = denver();
        let first = model.daily.periods[0].clone();
        let at_end = model_at(first.end, &denver_files()).unwrap();
        assert_ne!(at_end.daily.periods[0].start, first.start);
        assert_eq!(at_end.daily.periods[0].start, first.end);
        assert_eq!(at_end.daily.periods.len(), model.daily.periods.len() - 1);
        let before_end = model_at(first.end.plus(-1), &denver_files()).unwrap();
        assert_eq!(before_end.daily.periods[0], first);
    }

    // The Denver current conditions come from KAPA, the first station with
    // a temperature and a recent time, with the times of its answer. With
    // no usable observation they are the current hour's, with the times of
    // the hourly answer.
    #[test]
    fn current_conditions_come_from_a_usable_observation_else_the_current_hour() {
        let model = denver();
        let current = model.current.clone().unwrap();
        assert_eq!(current.source, Source::Observation);
        assert_eq!(current.station.as_deref(), Some("KAPA"));
        let kapa = answer("nws/denver/observation-kapa");
        assert_eq!(current.fetched_at, kapa.fetched_at);
        assert_eq!(current.fresh_until, kapa.fresh_until);
        let expected_model = expected("expected/denver/model.json");
        assert_matches_expected(&to_json(&current), &expected_model["current"]);

        // The station with no temperature and the one that is too old are
        // not used, on their own either.
        for station in ["KBJC", "KBKF"] {
            let files = Files {
                observation: if station == "KBJC" {
                    |id| (id == "KBJC").then(|| "nws/denver/observation-kbjc".to_owned())
                } else {
                    |id| {
                        (id != "KAPA")
                            .then(|| format!("nws/denver/observation-{}", id.to_lowercase()))
                    }
                },
                ..denver_files()
            };
            let model = model_at(model.now, &files).unwrap();
            assert_eq!(model.current.unwrap().source, Source::Forecast, "{station}");
        }

        // Without a usable observation: the current hour, with the times of
        // the hourly answer.
        let none = Files {
            observation: |_| None,
            ..denver_files()
        };
        let model = model_at(model.now, &none).unwrap();
        let current = model.current.unwrap();
        let hour = &model.hourly.entries[0];
        assert!(hour.start <= model.now && model.now < hour.end);
        let hourly = answer("nws/denver/hourly");
        assert_eq!(current.source, Source::Forecast);
        assert_eq!(current.station, None);
        assert_eq!(current.time, hour.start);
        assert_eq!(current.fetched_at, hourly.fetched_at);
        assert_eq!(current.fresh_until, hourly.fresh_until);
        assert_eq!(current.temperature_c, hour.temperature_c);
        assert_eq!(current.feels_like_c, hour.feels_like_c);
        assert_eq!(current.condition, hour.condition);
        assert_eq!(current.snow_mm, hour.snow_mm);

        // An observation two hours and one second old is too old; one of
        // exactly two hours is not.
        let kapa_time = crate::time::parse_iso("2026-11-24T01:10:00+00:00")
            .unwrap()
            .time;
        assert!(usable_observation(&kapa.body, kapa_time.plus(7200)));
        assert!(!usable_observation(&kapa.body, kapa_time.plus(7201)));
    }

    // Each recorded observation of the observation table gives by itself
    // the condition of its row, or none where the hour decides: graupel by
    // its present weather even with a clear sky in its icon, a
    // thunderstorm when a thunderstorm comes with the graupel, and graupel
    // by the text alone with no icon and no present weather. Ice pellets in
    // the present weather change nothing: the observation with them, a snow
    // icon and the text "Light Snow" is snow.
    #[test]
    fn each_observation_gives_its_own_condition_with_graupel_first() {
        let rows = crate::testing::v02::read_tsv("expected/weather/observations.tsv");
        assert!(rows.len() >= 9);
        assert!(rows.iter().any(|r| r["condition"] == "graupel"));
        assert!(rows.iter().any(|r| {
            r["file"] == "derived/observation-ice-pellets" && r["condition"] == "snow"
        }));
        for row in rows {
            let file = format!("nws/{}", row["file"]);
            let got = observation_condition(&recorded(&file).body);
            let got = got.map_or("none".to_owned(), |c| {
                to_json(&c).as_str().unwrap().to_owned()
            });
            assert_eq!(got, row["condition"], "{file}");
        }
    }

    // The KAPA observation with the icon and the text of each row of the
    // table of pairs, and an empty present weather, gives the condition of
    // the row by itself, so a text that names rain and snow counts for the
    // current conditions as it does for a forecast. A row that says unknown
    // gives none, and the hour decides. With graupel in the present weather,
    // the observation is graupel although its text names rain and snow.
    #[test]
    fn an_observation_takes_its_condition_from_its_icon_and_text_together() {
        let observed = |link: &str, text: &str, present: serde_json::Value| {
            let cell = |value: &str| match value {
                "" => serde_json::Value::Null,
                value => value.into(),
            };
            let mut body: serde_json::Value =
                serde_json::from_slice(&recorded("nws/denver/observation-kapa").body).unwrap();
            let properties = &mut body["properties"];
            properties["icon"] = cell(link);
            properties["textDescription"] = cell(text);
            properties["presentWeather"] = present;
            observation_condition(&serde_json::to_vec(&body).unwrap())
        };

        let rows = crate::testing::v02::read_tsv("expected/condition-pairs.tsv");
        assert_eq!(rows.len(), 108);
        assert!(rows.iter().any(|r| r["condition"] == "unknown"));
        for row in &rows {
            let (link, text) = (&row["link"], &row["text"]);
            let got = observed(link, text, serde_json::json!([]));
            let got = got.map_or("unknown", |condition| condition.name());
            assert_eq!(got, row["condition"], "{link:?} {text:?}");
        }

        let mixed = rows
            .iter()
            .find(|r| r["link"].contains("/snow,40?") && r["text"] == "Chance Rain And Snow")
            .unwrap();
        let pellets = serde_json::json!([{ "weather": "snow_pellets", "rawString": "-GS" }]);
        assert_eq!(
            observed(&mixed["link"], &mixed["text"], pellets),
            Some(crate::provider::Condition::Graupel)
        );
    }

    /// A recorded answer as the product keeps it, with the lifetime that its
    /// own headers give. The answers with rain and snow are not in the
    /// expected table of lifetimes, from which `answer` takes it.
    fn kept_answer(name: &str) -> Answer {
        let meta = recorded(name).meta;
        let kind = Kind::from_name(&meta["kind"]).unwrap();
        let response = crate::testing::v02::response(name).unwrap();
        let lifetime = request::lifetime(kind, &response);
        MemoryCache::new().add(&meta["url"], kind.name(), &response, lifetime)
    }

    // The Denver round with an hourly and a 12-hour answer in which some
    // periods have rain and snow in their text and the code of snow or of
    // rain in their link, at the time of those answers, gives the expected
    // hours, days and half-day periods. Rain with snow shows in each of the
    // three, the period that starts dry keeps its sky, and the one with snow
    // showers alone stays snow.
    #[test]
    fn a_round_with_rain_and_snow_in_its_texts_gives_the_expected_forecast() {
        let forecast = kept_answer("nws-mix/forecast-rain-and-snow");
        let hourly = kept_answer("nws-mix/hourly-rain-and-snow");
        let now = hourly.fetched_at;
        let model = model_with(now, &denver_files(), &forecast, &hourly).unwrap();
        let (hourly, daily) = (to_json(&model.hourly), to_json(&model.daily));
        let mixed = |list: &[serde_json::Value]| {
            list.iter()
                .filter(|entry| entry["condition"] == "rain_snow")
                .count()
        };
        assert_eq!(
            [
                mixed(hourly.list("entries")),
                mixed(daily.list("entries")),
                mixed(daily.list("periods")),
            ],
            [2, 2, 3],
            "rain with snow in the hours, the days and the half-day periods"
        );
        assert_matches_expected(
            &hourly,
            &expected("expected/denver/hourly-rain-and-snow.json"),
        );
        assert_matches_expected(
            &daily,
            &expected("expected/denver/daily-rain-and-snow.json"),
        );
    }

    /// The observation file of each Denver station, with `kapa` served for
    /// KAPA in place of its own.
    fn denver_with_kapa(id: &str, kapa: &str) -> Option<String> {
        Some(match id {
            "KAPA" => kapa.to_owned(),
            _ => format!("nws/denver/observation-{}", id.to_lowercase()),
        })
    }

    // The Denver round, at the time of the expected Denver model, with each
    // of the three graupel observations served for KAPA, gives the expected
    // current conditions: graupel, a thunderstorm, and graupel by the text.
    #[test]
    fn the_denver_round_with_graupel_at_kapa_gives_the_expected_current_conditions() {
        let now = answered_at("nws/denver/observation-kapa");
        let cases: [(&str, ObservationFile); 3] = [
            ("current-graupel", |id| {
                denver_with_kapa(id, "nws/derived/observation-graupel")
            }),
            ("current-graupel-thunder", |id| {
                denver_with_kapa(id, "nws/derived/observation-graupel-thunder")
            }),
            ("current-snow-pellets-text", |id| {
                denver_with_kapa(id, "nws/derived/observation-snow-pellets-text")
            }),
        ];
        for (name, observation) in cases {
            let files = Files {
                observation,
                ..denver_files()
            };
            let model = model_at(now, &files).unwrap();
            let current = model.current.unwrap();
            assert_eq!(current.station.as_deref(), Some("KAPA"), "{name}");
            let want = crate::testing::v02::expected(&format!("expected/denver/{name}.json"));
            assert_matches_expected(&to_json(&current), &want);
        }
    }

    // Each recorded hourly answer with one start time in a form that sundog
    // does not read is a data error, not a time read some other way: a
    // time without its offset, an offset of hours only, the second 60, a
    // lower-case `t` or `z`, and the hour 24.
    #[test]
    fn each_hourly_answer_with_a_time_of_another_form_is_a_data_error() {
        for hourly in [
            "nws/derived/hourly-no-offset",
            "nws/derived/hourly-offset-hours",
            "nws/derived/hourly-second-60",
            "nws/derived/hourly-lower-t",
            "nws/derived/hourly-lower-z",
            "nws/derived/hourly-hour-24",
        ] {
            let files = Files {
                hourly,
                ..denver_files()
            };
            let result = model_at(answered_at("nws/denver/observation-kapa"), &files);
            let error = result.unwrap_err();
            assert_eq!(error.kind(), "data", "{hourly}: {error:?}");
        }
    }

    // Without the grid answer the model is still made, and every value that
    // only the grid gives is absent.
    #[test]
    fn without_the_grid_the_grid_values_are_absent() {
        let files = Files {
            griddata: None,
            ..denver_files()
        };
        let model = model_at(answered_at("nws/denver/observation-kapa"), &files).unwrap();
        assert!(has_no_grid_values(&model));
    }

    // The point answer gives the four URLs, the time zone and the nearby
    // town; the station list gives its first three stations in order.
    #[test]
    fn points_and_stations_give_what_the_round_needs() {
        let points = Points::read(&recorded("nws/denver/points").body).unwrap();
        assert_eq!(
            points.forecast,
            "https://api.weather.gov/gridpoints/BOU/63,62/forecast"
        );
        assert_eq!(points.time_zone.as_deref(), Some("America/Denver"));
        assert_eq!(points.nearby.as_deref(), Some("Denver, CO"));
        let ids = stations(&recorded("nws/denver/stations").body);
        assert_eq!(ids, ["KBJC", "KBKF", "KAPA"]);
        assert_eq!(ids.len(), STATIONS_KEPT);
    }

    /// Checks that the `.meta` file at `file` has the form of a recorded
    /// answer, and gives its status, source, kind and URL. Its lines are,
    /// in this order, the status (a number, or timeout for an answer that
    /// never came, whose body is empty), the source (live, handwritten, or
    /// derived with how), the kind, the URL asked, and then those of the
    /// kept headers that the answer had, in the order of that list, each
    /// named in lower case.
    pub(super) fn meta_form(file: &std::path::Path) -> (String, String, String, String) {
        let name = file.display().to_string();
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<(&str, &str)> = text
            .lines()
            .map(|line| {
                line.split_once(": ")
                    .unwrap_or_else(|| panic!("{name}: {line}"))
            })
            .collect();
        let names: Vec<&str> = lines.iter().map(|(n, _)| *n).collect();
        assert_eq!(names[..4], ["status", "source", "kind", "url"], "{name}");
        let headers: Vec<&str> = crate::http::KEPT_HEADERS
            .into_iter()
            .filter(|h| names[4..].contains(h))
            .collect();
        assert_eq!(names[4..], headers, "{name}");

        let (status, source, kind, url) = (lines[0].1, lines[1].1, lines[2].1, lines[3].1);
        let body = std::fs::read(file.with_extension("json")).unwrap();
        if status == "timeout" {
            assert!(body.is_empty(), "{name}");
        } else {
            assert!(status.len() == 3 && status.parse::<u16>().is_ok(), "{name}");
        }
        assert!(
            source == "live"
                || source == "handwritten"
                || source
                    .strip_prefix("derived: ")
                    .is_some_and(|how| !how.is_empty()),
            "{name}"
        );
        assert!(url.starts_with("https://api.weather.gov/"), "{name}");
        (status.into(), source.into(), kind.into(), url.into())
    }

    // Every recorded answer of the forecast has the form of a recorded
    // answer, with the kind of a forecast request or of the icons; the
    // alert answers are in a folder of their own. The answers are listed
    // through the overlay, so that an answer that only a later form of the
    // test data adds, such as the observation of ice pellets, is checked
    // too.
    #[test]
    fn every_recorded_answer_has_the_form_of_a_recorded_answer() {
        let files = crate::testing::overlay_files("nws", "meta");
        assert_eq!(files.len(), 60);
        assert!(files.contains(&"nws/derived/observation-ice-pellets.meta".to_owned()));
        for name in files {
            let (_, _, kind, _) = meta_form(&crate::testing::overlay(&name));
            let forecast_kind = Kind::from_name(&kind).is_some_and(|k| k != Kind::Alerts);
            assert!(kind == "icons" || forecast_kind, "{name}");
        }
    }
}
