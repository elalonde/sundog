//! The tests of what the popup shows: each text, card and page compared
//! with the expected files, and the way the alert cards open and close.

use super::*;
use crate::provider::{Condition, sample_model, sample_model_with_own_words, second_sample_model};
use crate::refresh::Data;
use crate::test_inputs::{alerts_of, page_inputs, panel_state};
use crate::test_values::{Fields, date_of, error_of, time_of};
use crate::testing::{close, read_tsv, to_json, v02};
use crate::texts::{ZONES, clock, compass, percent, place_zone, zone_name_of};
use serde_json::Value;
use std::collections::BTreeSet;

/// The model that an expected popup file names, from the same recorded
/// answers as the expected model files.
pub(super) fn model_of(name: &str) -> Forecast {
    match name {
        "denver/model.json" => sample_model(),
        "leadville/model.json" => second_sample_model(),
        "om/london/model.json" => sample_model_with_own_words("om/london/forecast"),
        "denver/model.json with current null" => Forecast {
            current: None,
            ..sample_model()
        },
        "denver/model.json with the texts and hours of denver-texts" => texts_model(),
        other => panic!("no model for {other}"),
    }
}

/// The identity of the provider whose answers made the model that an
/// expected popup file names: the files under `om/` are the other
/// provider's, the rest the first one's.
pub(super) fn provider_of_model(name: &str) -> &'static str {
    let index = usize::from(name.starts_with("om/"));
    crate::provider::SOURCES[index]
}

/// The Denver model with the gaps of the case `denver-texts`: Wednesday
/// with an unnamed night, Thursday with the night's text alone, Friday
/// with no text at all, and no hour from 7 AM UTC on Saturday the 28th,
/// so that Saturday, the last day of the row, has no hour to show.
fn texts_model() -> Forecast {
    let mut model = sample_model();
    let date = |day| Date {
        year: 2026,
        month: 11,
        day,
    };
    for entry in &mut model.daily.entries {
        if entry.date == date(25) {
            entry.night_name = None;
        } else if entry.date == date(26) {
            entry.day_text = None;
        } else if entry.date == date(27) {
            entry.day_text = None;
            entry.night_text = None;
            entry.night_name = None;
        }
    }
    let end = time_of("2026-11-28T07:00:00Z");
    model.hourly.entries.retain(|entry| entry.start < end);
    model
}

/// The cases of the expected forecast pages of version 0.2. The page of
/// London, from the other provider, is only in the revised form, which
/// is the one these tests read.
pub(super) const FORECAST_CASES: [&str; 15] = [
    "denver",
    "leadville",
    "denver-named",
    "denver-later",
    "denver-later-interval-120",
    "denver-no-current",
    "denver-week-later",
    "denver-24h-comma",
    "denver-morning",
    "denver-morning-failed",
    "denver-after-midnight",
    "denver-week-later-failed-24h",
    "denver-midnight",
    "denver-texts",
    "london",
];

/// The expected forecast file of a case and unit, such as
/// `denver-celsius`, in its revised form.
pub(super) fn forecast_file(name: &str) -> Value {
    v02::expected(&format!("expected/forecast/{name}.json"))
}

/// The forecast page of one expected forecast file of version 0.2, in
/// its revised form, from its inputs, with the expected file.
pub(super) fn forecast_of(case: &str) -> (ForecastView, Value) {
    let file = forecast_file(case);
    (page_of(&file, None), file["view"].clone())
}

/// The forecast page of the inputs of the expected forecast file
/// `file`, with the day `pressed` pressed.
pub(super) fn page_of(file: &Value, pressed: Option<Date>) -> ForecastView {
    page_with(
        file,
        Expansions {
            pressed,
            hour: None,
        },
    )
}

/// The forecast page of the inputs of the expected forecast file
/// `file`, with what `expansions` opens on it.
pub(super) fn page_with(file: &Value, expansions: Expansions) -> ForecastView {
    let input = &file["input"];
    let model = input["model"].as_str().map(model_of);
    let error = error_of(&input["last_error"]);
    let zone = place_zone(model.as_ref().and_then(|m| m.time_zone.as_deref()), None);
    let inputs = Inputs {
        model: model.as_ref(),
        unit: unit_named(input.text("unit")),
        refresh_minutes: input.whole("refresh_minutes") as u32,
        place_name: input["place_name"].as_str(),
        place: input["place"].as_str(),
        error: error.as_ref(),
        zone: &zone,
        clock: clock_of(input.text("clock")),
        decimal_mark: mark_of(input.text("decimal_mark")),
        coordinates: Some((input.number("latitude"), input.number("longitude"))),
        expansions,
        forecast_provider: input["model"].as_str().map(provider_of_model),
        ..page_inputs(input.time("now"))
    };
    forecast_view(&inputs)
}

/// Each press of each case of the expected forecast pages in both
/// units: the file name, the pressed date, the page computed with that
/// day pressed, and the expected page of the press.
pub(super) fn each_press(cases: &[&str], mut check: impl FnMut(&str, Date, ForecastView, Value)) {
    for case in cases {
        for unit in ["fahrenheit", "celsius"] {
            let name = format!("{case}-{unit}");
            let file = forecast_file(&name);
            for press in file.list("presses") {
                let date = date_of(press.text("pressed"));
                let label = format!("{name} {date}");
                check(
                    &label,
                    date,
                    page_of(&file, Some(date)),
                    press["view"].clone(),
                );
            }
        }
    }
}

/// Each case of the expected forecast pages in both units, by its file
/// name.
pub(super) fn each_forecast_case(cases: &[&str], mut check: impl FnMut(&str, ForecastView, Value)) {
    for case in cases {
        for unit in ["fahrenheit", "celsius"] {
            let name = format!("{case}-{unit}");
            let (view, expected) = forecast_of(&name);
            check(&name, view, expected);
        }
    }
}

// For every case of the expected pages of 0.2 in both units, the
// header has the place line, which takes a chosen name before the town
// of the forecast, and the one warning line of the case, or none: none
// for fresh data, the error alone after a failed round, `Out of date,
// updated ...` for old data, and `Out of date: <error>` when both hold.
#[test]
fn every_header_has_its_place_and_its_warning_or_none() {
    crate::i18n::testing::english();
    let mut warnings = BTreeSet::new();
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        assert_eq!(view.header.place, expected["header"]["place"], "{name}");
        assert_eq!(
            to_json(&view.header.warning),
            expected["header"]["warning"],
            "{name}"
        );
        warnings.insert(view.header.warning.is_some());
    });
    assert_eq!(warnings.len(), 2, "both a warning and none occur");
}

// For every case of the expected pages of 0.2 in both units, the card
// of the current conditions equals the expected one: the icon of the
// sky of now at the place (a full moon in the evening, the sunrise in
// the morning, a moon below the horizon a week later), the texts, the
// high and low of today or none in the evening, the six tiles in order
// with glyph, label, value and second line, which hold the values of
// the current conditions and not those of the hour under way, and the
// source line.
#[test]
fn every_conditions_card_matches_the_expected_forecast() {
    crate::i18n::testing::english();
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        assert_eq!(to_json(&view.current), expected["current"], "{name}");
    });
}

/// The fields of the forecast page that the expected forecast files
/// hold.
const EXPECTED_FIELDS: [&str; 11] = [
    "header",
    "current",
    "hours_title",
    "hours_back",
    "hours_open_at",
    "hourly",
    "hourly_note",
    "daily",
    "daily_text",
    "daily_note",
    "pressed",
];

/// The other fields of the forecast page: the alert block, which the
/// alert cases hold, the text of the one card without a forecast, and
/// the card of the selected hour.
const OTHER_FIELDS: [&str; 3] = ["alerts", "message", "hour_text"];

/// The fields of a column of the strip that the expected forecast
/// files do not hold: whether it is the selected hour, its name for a
/// screen reader and its tooltip. The expected texts of an hour hold
/// the name and the tooltip instead.
pub(super) const HOUR_FIELDS: [&str; 3] = ["selected", "name", "tooltip"];

/// `page`, written out as plain data, with the fields `HOUR_FIELDS`
/// taken out of each column of the strip, to compare with an expected
/// forecast file. Each column must hold all three and be the column of
/// no selected hour, so that a page with a selected hour never passes
/// as one with none.
pub(super) fn without_hour_fields(view: &ForecastView) -> Value {
    let mut page = to_json(view);
    for column in page["hourly"].as_array_mut().unwrap() {
        let fields = column.as_object_mut().unwrap();
        assert_eq!(fields.remove("selected"), Some(Value::Bool(false)));
        for field in &HOUR_FIELDS[1..] {
            assert!(fields.remove(*field).is_some_and(|v| v.is_string()));
        }
    }
    page
}

/// The names of the fields of a page as plain data, in name order.
fn field_names(page: &Value) -> Vec<String> {
    let mut names: Vec<String> = page.as_object().unwrap().keys().cloned().collect();
    names.sort();
    names
}

/// `names` in name order, to compare with `field_names`.
fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    names.sort();
    names
}

/// Every way in which the whole forecast page `view` differs from the
/// expected page `expected`, field by field: a field of the file that
/// the page lacks, a field of the page in neither list, and each value
/// that differs, texts exactly and numbers within the bound. The fields
/// that the file does not hold must have the values of a page with no
/// alert list and a forecast.
pub(super) fn whole_page_differences(view: &ForecastView, expected: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if field_names(expected) != sorted(&EXPECTED_FIELDS) {
        out.push(format!(
            "the file has the fields {:?}",
            field_names(expected)
        ));
    }
    let mut page = without_hour_fields(view);
    let fields = page.as_object_mut().unwrap();
    for (field, value) in [
        ("alerts", to_json(&AlertsView::default())),
        ("message", Value::Null),
        ("hour_text", Value::Null),
    ] {
        if fields.get(field) != Some(&value) {
            out.push(format!("{field}: {:?}", fields.get(field)));
        }
    }
    for other in OTHER_FIELDS {
        fields.remove(other);
    }
    let names = field_names(&page);
    for field in EXPECTED_FIELDS {
        if !names.iter().any(|name| name == field) {
            out.push(format!("{field}: not on the page"));
        }
    }
    for name in names {
        if !EXPECTED_FIELDS.contains(&name.as_str()) {
            out.push(format!("{name}: in neither list of fields"));
        }
    }
    crate::testing::differences(&page, expected, "$", &mut out);
    out
}

// For every case of the expected forecast pages of 0.2 in both units,
// with no day pressed, the whole forecast page, written out as plain
// data, equals the page of the file field by field: each field of the
// file is on the page, down to each tile and each column, with its
// value, texts exactly and numbers within the bound. Leaving any field
// out of the page fails here. The page has no field beyond those of the
// file but the alert block, empty with no alert list, the text of the
// card without a forecast, none here since each case has one, and the
// card of the selected hour, none here since no hour is selected.
#[test]
fn every_forecast_page_matches_its_expected_page_field_by_field() {
    crate::i18n::testing::english();
    let mut all = Vec::new();
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        let out = whole_page_differences(&view, &expected);
        all.extend(out.into_iter().map(|line| format!("{name}: {line}")));
    });
    assert!(all.is_empty(), "{}", all.join("\n"));
}

/// The differences between a part of the page and its expected value,
/// numbers by `close` and every other value exactly.
fn differences_of<T: Serialize>(got: &T, expected: &Value, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    crate::testing::differences(&to_json(got), expected, path, &mut out);
    out
}

/// The plain inputs of the forecast page at `now`, with `model` as the
/// forecast and the times in `zone`.
pub(super) fn inputs_of<'a>(model: &'a Forecast, now: Time, zone: &'a TimeZone) -> Inputs<'a> {
    Inputs {
        model: Some(model),
        zone,
        ..page_inputs(now)
    }
}

/// Whether an expected forecast file is one of the plain recorded
/// Denver and Leadville forecasts on Monday evening, in either unit.
fn is_recorded_evening(name: &str) -> bool {
    matches!(
        name,
        "denver-fahrenheit" | "denver-celsius" | "leadville-fahrenheit" | "leadville-celsius"
    )
}

// Columns come in time order whatever the order of the forecast's
// entries, and an hour that ends exactly now is over: the next hour is
// `Now`, and each later one shows its start on the clock, but the hour
// that starts at midnight where the place is shows the weekday of the
// day it starts.
#[test]
fn hourly_columns_are_in_time_order_and_drop_an_hour_that_just_ended() {
    crate::i18n::testing::english();
    let mut model = sample_model();
    let first = model.hourly.entries[0].clone();
    let now = first.end;
    model.hourly.entries.reverse();
    let zone = place_zone(model.time_zone.as_deref(), None);
    let inputs = inputs_of(&model, now, &zone);
    let columns = hour_views(&hourly_columns(&model, &inputs), &inputs);
    assert_eq!(columns.len(), 24);
    assert_eq!(columns[0].time, "Now");
    assert!(columns[1..].iter().all(|column| column.time != "Now"));
    let mut starts: Vec<Time> = model
        .hourly
        .entries
        .iter()
        .filter(|entry| entry.end > now)
        .map(|entry| entry.start)
        .collect();
    starts.sort();
    let times: Vec<String> = starts[1..24]
        .iter()
        .map(|t| match clock(*t, &zone).as_str() {
            "12 AM" => short_weekday(date_in(*t, &zone).unwrap()),
            other => other.to_owned(),
        })
        .collect();
    assert!(times.iter().any(|time| time == "Tue"), "{times:?}");
    let shown: Vec<String> = columns[1..].iter().map(|c| c.time.clone()).collect();
    assert_eq!(shown, times);
}

// For every case of the expected pages of 0.2 in both units, the strip
// equals the expected one: on both clocks, three hours later, in the
// morning, and a week later with no column and the note instead. Each
// column has the icon file of its condition, the temperature without
// its unit and the chance when there is one; a dry hour has no chance
// rather than `0%`. The recorded Denver and Leadville evenings have 24
// columns, the hour under way first as `Now`.
#[test]
fn every_strip_matches_the_expected_forecast() {
    crate::i18n::testing::english();
    let mut notes = BTreeSet::new();
    let mut dry = 0;
    let mut evenings = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        assert_eq!(
            without_hour_fields(&view)["hourly"],
            expected["hourly"],
            "{name}"
        );
        assert_eq!(
            to_json(&view.hourly_note),
            expected["hourly_note"],
            "{name}"
        );
        notes.insert(view.hourly_note.is_some());
        dry += view
            .hourly
            .iter()
            .filter(|column| column.precipitation.is_none())
            .count();
        if is_recorded_evening(name) {
            assert_eq!(view.hourly.len(), 24, "{name}");
            assert_eq!(view.hourly[0].time, NOW, "{name}");
            evenings += 1;
        }
    });
    assert_eq!(notes.len(), 2, "both a strip and the note occur");
    assert!(dry > 0, "a dry hour occurs");
    assert_eq!(evenings, 4);
}

// Days come in date order whatever the order of the forecast's entries.
// At 6 AM, when the first day ends, its date is yesterday and the
// second day's is today: the row leaves out both, the first because it
// has ended and the second because today's high and low are in the
// card of the current conditions, and starts with the third, tomorrow,
// by its weekday.
#[test]
fn days_are_in_date_order_and_drop_a_day_that_just_ended() {
    let mut model = sample_model();
    let first = model.daily.entries[0].clone();
    let second = model.daily.entries[1].clone();
    let now = first.end;
    model.daily.entries.reverse();
    let zone = place_zone(model.time_zone.as_deref(), None);
    let shown = forecast_view(&inputs_of(&model, now, &zone));
    assert_eq!(date_in(now, &zone), Some(second.date));
    let days: Vec<&str> = shown.daily.iter().map(|day| day.day.as_str()).collect();
    assert_eq!(days.len(), 5);
    let mut dates: Vec<Date> = model
        .daily
        .entries
        .iter()
        .filter(|entry| entry.date > second.date)
        .map(|entry| entry.date)
        .collect();
    dates.sort();
    assert_eq!(dates[0], second.date.next_day());
    let shown_dates: Vec<String> = dates[..5].iter().map(|date| short_weekday(*date)).collect();
    assert_eq!(days, shown_dates);
}

// The day of a column is counted from the place's date, not from the
// UTC date: at 6 PM in Denver on Monday 23 November 2026 (Tuesday in
// UTC), tomorrow is the 24th, Tue, or Tuesday in the text part, and the
// row has no `Today`; each later date has its own weekday, across the
// end of a month and a leap day.
#[test]
fn day_names_follow_the_date_of_the_place() {
    crate::i18n::testing::english();
    let zone = place_zone(Some("America/Denver"), None);
    let evening = time_of("2026-11-24T01:00:00Z");
    let today = date_in(evening, &zone);
    let date = |year, month, day| Date { year, month, day };
    assert_eq!(today, Some(date(2026, 11, 23)));
    assert_eq!(date_in(evening, &TimeZone::UTC), Some(date(2026, 11, 24)));
    assert_eq!(today.map(Date::next_day), Some(date(2026, 11, 24)));
    assert_eq!(short_weekday(date(2026, 11, 23)), "Mon");
    let weekdays = [
        (date(2026, 11, 24), "Tue", "Tuesday"),
        (date(2026, 11, 25), "Wed", "Wednesday"),
        (date(2026, 11, 26), "Thu", "Thursday"),
        (date(2026, 11, 27), "Fri", "Friday"),
        (date(2026, 11, 28), "Sat", "Saturday"),
        (date(2026, 11, 30), "Mon", "Monday"),
        (date(2026, 12, 1), "Tue", "Tuesday"),
        (date(2028, 2, 29), "Tue", "Tuesday"),
        (date(2028, 3, 5), "Sun", "Sunday"),
        (date(1970, 1, 1), "Thu", "Thursday"),
        (date(1969, 12, 31), "Wed", "Wednesday"),
    ];
    for (day, short, long) in weekdays {
        assert_eq!(short_weekday(day), short, "{day}");
        assert_eq!(day.weekday_name(), long, "{day}");
    }
}

// For every case of the expected pages of 0.2 in both units, the row of
// the days equals the expected one, the two ends of each bar as numbers:
// the first column is tomorrow's weekday in the evening, in the morning
// and after midnight alike, and neither `Today` nor `Tomorrow` is ever
// written; a week later there is no column and the note instead. On
// the recorded Denver and Leadville evenings, the first of the five
// columns is Tuesday's, counted from the place's date although the UTC
// date is already Tuesday.
#[test]
fn every_row_of_days_matches_the_expected_forecast() {
    crate::i18n::testing::english();
    let mut firsts = BTreeSet::new();
    let mut notes = BTreeSet::new();
    let mut evenings = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        assert_eq!(
            differences_of(&view.daily, &expected["daily"], name),
            Vec::<String>::new()
        );
        assert_eq!(to_json(&view.daily_note), expected["daily_note"], "{name}");
        for word in ["Today", "Tomorrow"] {
            assert!(view.daily.iter().all(|day| day.day != word), "{name}");
        }
        firsts.extend(view.daily.first().map(|day| day.day.clone()));
        notes.insert(view.daily_note.is_some());
        if is_recorded_evening(name) {
            assert_eq!(view.daily.len(), 5, "{name}");
            assert_eq!(view.daily[0].day, "Tue", "{name}");
            evenings += 1;
        }
    });
    assert!(
        firsts.contains("Tue") && firsts.contains("Wed"),
        "{firsts:?}"
    );
    assert_eq!(notes.len(), 2, "both a row and the note occur");
    assert_eq!(evenings, 4);
}

// For every expected forecast page in both units, each day's icon has
// the tooltip of the expected page: the name of the day's condition,
// such as `Mostly clear` for `mostly_clear-day.svg`, or the provider's
// own words for the condition when it gave some, never the file's name
// or the forecast's longer text of the day. A page with no row has no
// tooltip at all.
#[test]
fn every_day_icon_has_the_expected_tooltip() {
    crate::i18n::testing::english();
    let mut tooltips = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        let want: Vec<&str> = expected
            .list("daily")
            .iter()
            .map(|day| day.text("tooltip"))
            .collect();
        let got: Vec<&str> = view.daily.iter().map(|day| day.tooltip.as_str()).collect();
        assert_eq!(got, want, "{name}");
        tooltips += got.len();
    });
    assert!(tooltips > 0, "some page has a row of days");
}

// Each condition gives its own words as the tooltip of a day's icon,
// `Unknown` among them, and no two conditions give the same words, so
// that the tooltip tells every icon from the others.
#[test]
fn each_condition_gives_its_own_day_tooltip() {
    crate::i18n::testing::english();
    let words = [
        (Condition::Clear, "Clear"),
        (Condition::MostlyClear, "Mostly clear"),
        (Condition::PartlyCloudy, "Partly cloudy"),
        (Condition::MostlyCloudy, "Mostly cloudy"),
        (Condition::Cloudy, "Cloudy"),
        (Condition::WindyClear, "Clear and windy"),
        (Condition::WindyMostlyClear, "Mostly clear and windy"),
        (Condition::WindyPartlyCloudy, "Partly cloudy and windy"),
        (Condition::WindyMostlyCloudy, "Mostly cloudy and windy"),
        (Condition::WindyCloudy, "Cloudy and windy"),
        (Condition::Fog, "Fog"),
        (Condition::Haze, "Haze"),
        (Condition::Smoke, "Smoke"),
        (Condition::Dust, "Dust"),
        (Condition::Showers, "Showers"),
        (Condition::ShowersMostlyClear, "Showers, mostly clear"),
        (Condition::Hot, "Hot"),
        (Condition::Cold, "Cold"),
        (Condition::Unknown, "Unknown"),
        (Condition::Rain, "Rain"),
        (Condition::FreezingRain, "Freezing rain"),
        (Condition::RainFreezingRain, "Rain and freezing rain"),
        (Condition::Snow, "Snow"),
        (Condition::RainSnow, "Rain and snow"),
        (Condition::Blizzard, "Blizzard"),
        (Condition::Sleet, "Sleet"),
        (Condition::RainSleet, "Rain and sleet"),
        (Condition::SnowSleet, "Snow and sleet"),
        (Condition::SnowFreezingRain, "Snow and freezing rain"),
        (Condition::Graupel, "Graupel"),
        (Condition::Thunderstorm, "Thunderstorm"),
        (
            Condition::ThunderstormPartlyCloudy,
            "Thunderstorm, partly cloudy",
        ),
        (
            Condition::ThunderstormMostlyClear,
            "Thunderstorm, mostly clear",
        ),
        (Condition::Tornado, "Tornado"),
        (Condition::Hurricane, "Hurricane"),
        (Condition::TropicalStorm, "Tropical storm"),
        (Condition::Severe, "Severe weather"),
        (Condition::Drizzle, "Drizzle"),
        (Condition::SnowShowers, "Snow showers"),
        (Condition::SnowGrains, "Snow grains"),
        (Condition::Hail, "Thunderstorm with hail"),
    ];
    assert_eq!(words.len(), Condition::ALL.len());
    for condition in Condition::ALL {
        let rows = words.iter().filter(|(named, _)| *named == condition);
        assert_eq!(rows.count(), 1, "{condition:?} is in the table once");
    }
    for (condition, text) in words {
        assert_eq!(
            view::condition_words(condition, None),
            text,
            "{condition:?}"
        );
    }
    let distinct: BTreeSet<String> = Condition::ALL
        .into_iter()
        .map(|condition| view::condition_words(condition, None))
        .collect();
    assert_eq!(distinct.len(), Condition::ALL.len(), "{distinct:?}");
}

// The London page in both units, from the recorded answer of a provider
// that gives its own words for each condition: the conditions card names
// the current conditions by those words, `Overcast`, and each day's
// icon tooltip names its day by them, so that a day of light drizzle
// reads `Light drizzle` and not the condition's `Drizzle`. The expected
// page after each press of a day holds the same words, since a press
// opens the hours of that day and changes neither the card nor the row
// of days. The days are matched by their names, so that each day's
// words are checked whichever day the row starts on, and every one of
// the five days of each page must match.
#[test]
fn the_conditions_card_and_the_days_show_the_providers_own_words() {
    crate::i18n::testing::english();
    for unit in ["celsius", "fahrenheit"] {
        let name = format!("london-{unit}");
        let (view, _) = forecast_of(&name);
        let file = forecast_file(&name);
        let presses = file.list("presses");
        assert_eq!(presses.len(), 5, "{name}");
        let tooltips: std::collections::BTreeMap<&str, &str> = view
            .daily
            .iter()
            .map(|day| (day.day.as_str(), day.tooltip.as_str()))
            .collect();
        let hero = view.current.as_ref().unwrap().condition.as_str();
        assert_eq!(hero, "Overcast", "{name}");
        assert_eq!(tooltips.get("Wed"), Some(&"Drizzle"), "{name}");
        assert_eq!(tooltips.get("Thu"), Some(&"Light drizzle"), "{name}");
        assert_eq!(tooltips.get("Fri"), Some(&"Light drizzle"), "{name}");
        assert_eq!(tooltips.get("Sat"), Some(&"Overcast"), "{name}");
        assert_eq!(tooltips.get("Sun"), Some(&"Light drizzle"), "{name}");
        assert_eq!(tooltips.len(), 5, "{name}");
        let pages = std::iter::once(&file["view"]).chain(presses.iter().map(|p| &p["view"]));
        for page in pages {
            assert_eq!(hero, page["current"]["condition"], "{name}");
            let mut matched = 0;
            for day in page.list("daily") {
                if let Some(got) = tooltips.get(day.text("day")) {
                    assert_eq!(*got, day["tooltip"], "{name} {}", day["day"]);
                    matched += 1;
                }
            }
            assert_eq!(matched, 5, "{name}: {matched} days matched");
        }
    }
}

// A day whose provider gave its own words for the condition shows those
// words in place of the condition's: "Light drizzle" for a day of
// drizzle, never "Drizzle". A day without them shows the condition's
// words, never an empty tooltip.
#[test]
fn a_day_with_the_providers_own_words_shows_them() {
    crate::i18n::testing::english();
    assert_eq!(
        view::condition_words(Condition::Drizzle, Some("Light drizzle")),
        "Light drizzle"
    );
    assert_eq!(
        view::condition_words(Condition::Cloudy, Some("Overcast")),
        "Overcast"
    );
    assert_eq!(view::condition_words(Condition::Drizzle, None), "Drizzle");
}

// The bars are worked out from the forecast's values in °C, so each
// case has the same bars in both units. A day without its high has no
// bar, while its low still counts for the scale of the others: with
// lows of 0.25, -10 and 5 and highs of 10, none and 20, the scale runs
// from -10 to 20, and the first bar starts 10.25 thirtieths along it.
// A low of 0.25 °C is 32.45 °F, so a bar placed by rounded °F values
// would start elsewhere; the recorded forecasts cannot show that, since
// their °C values all come from whole °F. With every value the same,
// each bar spans the whole track.
#[test]
fn the_bars_follow_the_values_in_celsius() {
    for case in FORECAST_CASES {
        let (fahrenheit, _) = forecast_of(&format!("{case}-fahrenheit"));
        let (celsius, _) = forecast_of(&format!("{case}-celsius"));
        let bars = |shown: &ForecastView| shown.daily.iter().map(|d| d.bar).collect::<Vec<_>>();
        assert_eq!(bars(&fahrenheit), bars(&celsius), "{case}");
    }
    let model = sample_model();
    let mut days: Vec<DailyEntry> = model.daily.entries[..3].to_vec();
    for (day, (high, low)) in
        days.iter_mut()
            .zip([(Some(10.0), 0.25), (None, -10.0), (Some(20.0), 5.0)])
    {
        day.temp_high_c = high;
        day.temp_low_c = Some(low);
    }
    let shown = bars(&days.iter().collect::<Vec<_>>());
    let ends: Vec<Option<(f64, f64)>> = shown
        .iter()
        .map(|bar| bar.map(|bar| (bar.left, bar.right)))
        .collect();
    assert_eq!(ends[1], None);
    let (left, right) = ends[0].unwrap();
    assert!(
        close(left, 10.25 / 30.0) && close(right, 1.0 / 3.0),
        "{ends:?}"
    );
    let (left, right) = ends[2].unwrap();
    assert!(close(left, 0.5) && close(right, 0.0), "{ends:?}");

    for day in &mut days {
        day.temp_high_c = Some(5.0);
        day.temp_low_c = Some(5.0);
    }
    let flat = bars(&days.iter().collect::<Vec<_>>());
    assert!(flat.iter().all(|bar| *bar
        == Some(Bar {
            left: 0.0,
            right: 0.0
        })));
}

/// The names of the periods of the text part of `view`, or none when
/// it has no text part.
fn period_names(view: &ForecastView) -> Option<Vec<&str>> {
    let text = view.daily_text.as_ref()?;
    Some(text.periods.iter().map(|p| p.name.as_str()).collect())
}

// For every case of the expected forecast pages in both units, the page
// with no day pressed has no text part, and with each day of the row
// pressed the text part equals the expected one: under the pressed
// column, with the periods that the forecast has for that day in its
// own words. The Denver forecast with its texts changed has, from
// Tuesday to Saturday, both periods under their own names, a night
// with no name of its own under `Night`, a night alone with no empty
// day period before it, a day with neither text and so no text part,
// and both periods again. After midnight the last day of the row has
// its day period alone. No day of London, from the provider with no
// text, has a text part.
#[test]
fn the_text_part_of_each_pressed_day_matches_the_expected_forecast() {
    crate::i18n::testing::english();
    let mut unpressed = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        assert_eq!(view.daily_text, None, "{name}");
        assert_eq!(expected["daily_text"], Value::Null, "{name}");
        unpressed += 1;
    });
    assert_eq!(unpressed, 30);

    let mut presses = 0;
    let mut london = 0;
    let mut named: Vec<(String, Option<Vec<String>>)> = Vec::new();
    each_press(&FORECAST_CASES, |name, date, view, expected| {
        assert_eq!(to_json(&view.daily_text), expected["daily_text"], "{name}");
        if let Some(text) = &view.daily_text {
            assert_eq!(view.daily[text.under].date, date, "{name}");
            assert!(!text.periods.is_empty(), "{name}");
        }
        if name.starts_with("london-") {
            assert_eq!(view.daily_text, None, "{name}");
            london += 1;
        }
        let names = period_names(&view).map(|n| n.iter().map(|s| (*s).to_owned()).collect());
        named.push((name.to_owned(), names));
        presses += 1;
    });
    assert_eq!((presses, london), (26 * 5, 10));

    let names_of = |label: &str| -> Option<Vec<String>> {
        named
            .iter()
            .find(|(name, _)| name == label)
            .unwrap_or_else(|| panic!("no press {label}"))
            .1
            .clone()
    };
    let list = |names: &[&str]| Some(names.iter().map(|n| (*n).to_owned()).collect());
    for unit in ["fahrenheit", "celsius"] {
        let texts = format!("denver-texts-{unit}");
        assert_eq!(
            names_of(&format!("{texts} 2026-11-24")),
            list(&["Tuesday", "Tuesday Night"])
        );
        assert_eq!(
            names_of(&format!("{texts} 2026-11-25")),
            list(&["Wednesday", NIGHT])
        );
        assert_eq!(
            names_of(&format!("{texts} 2026-11-26")),
            list(&["Thursday Night"])
        );
        assert_eq!(names_of(&format!("{texts} 2026-11-27")), None);
        assert_eq!(
            names_of(&format!("{texts} 2026-11-28")),
            list(&["Saturday", "Saturday Night"])
        );
        assert_eq!(
            names_of(&format!("denver-after-midnight-{unit} 2026-11-30")),
            list(&["Monday"])
        );
    }
}

// The text part of a pressed day holds the forecast's texts exactly as
// the forecast gives them, with the day's text under the weekday and
// the night's under its name. With no day pressed, or with a date
// pressed that the row does not show, there is no text part, and a day
// with neither text has none either rather than a note.
#[test]
fn the_text_part_holds_the_forecasts_own_words_of_the_pressed_day() {
    crate::i18n::testing::english();
    let model = sample_model();
    let zone = place_zone(model.time_zone.as_deref(), None);
    let mut inputs = inputs_of(&model, model.now, &zone);
    let shown = forecast_view(&inputs);
    let third = shown.daily[2].date;
    let entry = model
        .daily
        .entries
        .iter()
        .find(|entry| entry.date == third)
        .unwrap();
    inputs.expansions.pressed = Some(third);
    let text = forecast_view(&inputs).daily_text.expect("a text part");
    assert_eq!(text.under, 2);
    assert_eq!(
        text.periods,
        [
            TextPeriod {
                name: third.weekday_name().to_owned(),
                text: entry.day_text.clone().unwrap(),
            },
            TextPeriod {
                name: entry.night_name.clone().unwrap(),
                text: entry.night_text.clone().unwrap(),
            },
        ]
    );

    // A date that the row does not show has no column, so it opens no
    // text, and the row drops it.
    let outside = Date {
        year: 2030,
        month: 1,
        day: 1,
    };
    inputs.expansions.pressed = Some(outside);
    let page = forecast_view(&inputs);
    assert_eq!(page.daily_text, None);
    let (day, _) = PressedDay::Day(outside).step(SelectionEvent::RowComputed, &page.row());
    assert_eq!(day, PressedDay::NoDay);

    let mut bare = model.clone();
    for entry in &mut bare.daily.entries {
        entry.day_text = None;
        entry.night_text = None;
    }
    let mut inputs = inputs_of(&bare, bare.now, &zone);
    inputs.expansions.pressed = Some(third);
    let page = forecast_view(&inputs);
    assert_eq!(page.pressed, Some(third));
    assert_eq!(page.daily_text, None);
}

// For each pressed day of every expected page, no period of the text
// part is the night of no day, `Tonight` in the evening, or a `This
// ...` period of today, since no column of the row stands for them.
#[test]
fn no_text_part_of_a_pressed_day_shows_tonight() {
    each_press(&FORECAST_CASES, |name, _, view, _| {
        for period in view.daily_text.iter().flat_map(|t| &t.periods) {
            assert_ne!(period.name, "Tonight", "{name}");
            assert!(!period.name.starts_with("This "), "{name}");
        }
    });
}

/// The icon file of an hour or a day for a condition named `name`,
/// written out here rather than taken from the icon module, so that the
/// test does not check the module against itself: the conditions whose
/// sky shows have a day and a night file, sleet has the file of ice
/// pellets, and every other condition one file for both.
fn file_of(name: &str, is_day: bool) -> String {
    const SKY_SHOWS: [&str; 16] = [
        "clear",
        "mostly_clear",
        "partly_cloudy",
        "mostly_cloudy",
        "windy_clear",
        "windy_mostly_clear",
        "windy_partly_cloudy",
        "windy_mostly_cloudy",
        "showers",
        "showers_mostly_clear",
        "snow_showers",
        "thunderstorm_partly_cloudy",
        "thunderstorm_mostly_clear",
        "haze",
        "hot",
        "cold",
    ];
    match name {
        "sleet" => "ice_pellets.svg".to_owned(),
        name if SKY_SHOWS.contains(&name) && is_day => format!("{name}-day.svg"),
        name if SKY_SHOWS.contains(&name) => format!("{name}-night.svg"),
        name => format!("{name}.svg"),
    }
}

// For every case of the revised expected pages in both units, with no
// day pressed and with each day of the row pressed, each column of the
// hours card and each day of the row has the icon of the expected page.
// With the hours and the days of a forecast given each of the 41
// conditions in turn, a column shows the plain file of its hour's
// condition by day or by night, never a file of the moon's phase, and a
// day always the day file.
#[test]
fn every_icon_of_the_hours_and_the_days_is_the_file_of_its_condition() {
    let icons = |list: &Value| -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|item| item.text("icon").to_owned())
            .collect()
    };
    let mut pages = 0;
    let mut check = |name: &str, view: ForecastView, expected: Value| {
        let hourly: Vec<&str> = view.hourly.iter().map(|c| c.icon).collect();
        let daily: Vec<&str> = view.daily.iter().map(|d| d.icon).collect();
        assert_eq!(hourly, icons(&expected["hourly"]), "{name}");
        assert_eq!(daily, icons(&expected["daily"]), "{name}");
        pages += 1;
    };
    each_forecast_case(&FORECAST_CASES, &mut check);
    each_press(&FORECAST_CASES, |name, _, view, expected| {
        check(name, view, expected)
    });
    // 30 pages with no day pressed, and five presses on each that has
    // a row: all but the two cases of a week later.
    assert_eq!(pages, 30 + 26 * 5);

    let zone = TimeZone::UTC;
    for condition in Condition::ALL {
        let mut model = sample_model();
        let now = model.now;
        for entry in &mut model.hourly.entries {
            entry.condition = condition;
        }
        for entry in &mut model.daily.entries {
            entry.condition = condition;
        }
        let name = condition.name();
        let shown = forecast_view(&inputs_of(&model, now, &zone));
        for (column, entry) in shown.hourly.iter().zip(&model.hourly.entries) {
            assert_eq!(column.icon, file_of(name, entry.is_day), "{name}");
        }
        for day in &shown.daily {
            assert_eq!(day.icon, file_of(name, true), "{name}");
        }
    }
}

/// The forecast page with no forecast, for a place (or none) and the
/// error of the last round (or none).
fn without_forecast(place: Option<&str>, error: Option<&ProviderError>) -> ForecastView {
    forecast_view(&Inputs {
        place,
        error,
        ..page_inputs(Time::from_unix(1_800_000_000))
    })
}

// With no forecast, the body is one card with one text: no place set
// asks for one (even after a failed round), a place waiting for its
// first answer says it waits, and a place whose round failed names the
// error's kind. The header has its place line and no warning line,
// there is no card of the conditions, so no tile and no source line,
// and the menu is there in every case.
#[test]
fn with_no_forecast_the_one_card_says_why_above_the_menu() {
    crate::i18n::testing::english();
    let place = Some("39.74,-104.99");
    let cases = [
        (None, None, "No place set", "Choose a place in the settings"),
        (
            None,
            Some(ProviderError::Network),
            "No place set",
            "Choose a place in the settings",
        ),
        (place, None, "39.74,-104.99", "Waiting for the forecast"),
        (
            place,
            Some(ProviderError::Network),
            "39.74,-104.99",
            "Unable to reach the weather service",
        ),
        (
            place,
            Some(ProviderError::Service {
                status: 503,
                wait_seconds: Some(30),
            }),
            "39.74,-104.99",
            "The weather service did not answer (HTTP 503)",
        ),
        (
            place,
            Some(ProviderError::NotCovered { wait_seconds: 0 }),
            "39.74,-104.99",
            "The weather service has no forecast for this place",
        ),
        (
            place,
            Some(ProviderError::Data("unexpected end of input".to_owned())),
            "39.74,-104.99",
            "The weather service sent an answer that could not be read",
        ),
    ];
    for (place, error, place_line, message) in cases {
        let view = without_forecast(place, error.as_ref());
        assert_eq!(view.message.as_deref(), Some(message), "{error:?}");
        assert_eq!(view.header.place, place_line);
        assert_eq!(view.header.warning, None, "{error:?}");
        assert_eq!(view.current, None);
        assert!(view.hourly.is_empty());
        assert_eq!(view.hourly_note, None);
        assert!(view.daily.is_empty());
        assert_eq!(view.pressed, None, "{error:?}");
    }
}

// After a failed round that never reached the service, the warning line
// of the expected pages in both units names the time of the last good
// answer in Denver: the time alone the same evening, the weekday the
// next morning, and the month and day eight days later on the 24-hour
// clock, so that a date taken in UTC or a day written with two digits
// fails here.
#[test]
fn a_network_failure_names_the_time_of_the_last_good_answer() {
    crate::i18n::testing::english();
    let cases = [
        "denver-later",
        "denver-morning-failed",
        "denver-week-later-failed-24h",
    ];
    let mut lines = BTreeSet::new();
    each_forecast_case(&cases, |name, view, expected| {
        let warning = view.header.warning.clone().unwrap_or_default();
        assert_eq!(
            to_json(&view.header.warning),
            expected["header"]["warning"],
            "{name}"
        );
        assert!(
            warning.contains("Unable to reach the weather service since "),
            "{name}"
        );
        lines.insert(warning);
    });
    assert_eq!(lines.len(), 3, "each case has its own form of the time");
}

// Only a network failure names a time, and only when there is a last
// good answer to name. The warning line after a service error keeps its
// bare message; the alert line after a network failure with no alert
// list held has no time, and with a list held names the time of that
// list, not that of the forecast.
#[test]
fn only_a_network_failure_with_an_earlier_answer_names_a_time() {
    crate::i18n::testing::english();
    let model = sample_model();
    let fetched = model.fetched_at();
    let zone = place_zone(Some("America/Denver"), None);
    let now = fetched.plus(10 * 60);
    let service = ProviderError::Service {
        status: 503,
        wait_seconds: None,
    };
    let mut inputs = inputs_of(&model, now, &zone);
    inputs.error = Some(&service);
    assert_eq!(
        forecast_view(&inputs).header.warning.as_deref(),
        Some("The weather service did not answer (HTTP 503)")
    );

    inputs.error = None;
    inputs.alert_error = Some(&ProviderError::Network);
    assert_eq!(
        forecast_view(&inputs).alerts.error.as_deref(),
        Some("Alerts could not be updated: Unable to reach the weather service")
    );

    let list = AlertList {
        fetched_at: fetched.plus(-3 * 86400),
        fresh_until: fetched.plus(-3 * 86400 + 60),
        source: "the alert source",
        alerts: Vec::new(),
    };
    inputs.alerts = Some(&list);
    let since = since_time(list.fetched_at, now, &zone, Clock::Twelve);
    assert!(
        WEEKDAYS
            .iter()
            .any(|day| since.starts_with(&format!("{day} "))),
        "a list 3 days old names its weekday: {since}"
    );
    assert_eq!(
        forecast_view(&inputs).alerts.error,
        Some(format!(
            "Alerts could not be updated: Unable to reach the weather service since {since}"
        ))
    );
}

// Data fresh for two hours after its fetch is not out of date 2.5 hours
// after the fetch at an interval of 15 min: the hour of grace counts
// from the end of the freshness, not from the fetch. Past that hour, it
// is.
#[test]
fn out_of_date_counts_from_the_end_of_the_freshness() {
    crate::i18n::testing::english();
    let mut model = sample_model();
    let fetched = Time::from_unix(1_800_000_000);
    let current = model.current.as_mut().unwrap();
    current.fetched_at = fetched;
    current.fresh_until = fetched.plus(2 * 3600);
    let at = |seconds: i64| {
        let inputs = Inputs {
            model: Some(&model),
            unit: Unit::Celsius,
            ..page_inputs(fetched.plus(seconds))
        };
        forecast_view(&inputs).header.warning
    };
    assert_eq!(at(150 * 60), None);
    assert_eq!(
        at(181 * 60).as_deref(),
        Some("Out of date, updated 3 h ago")
    );
}

// Each age row of the expected texts is the tooltip's state line for
// data of that age: under a minute it reads `Updated just now`, never
// "just now ago". The tooltip never says `Out of date`, even for data
// days old. With no alert the state line is the tooltip's last. Data
// too old 30 s after its fetch has the warning `Out of date, updated
// just now`.
#[test]
fn age_texts_of_the_tooltip_match_the_expected_texts() {
    crate::i18n::testing::english();
    let fetched = Time::from_unix(1_800_000_000);
    let mut model = sample_model();
    let current = model.current.as_mut().unwrap();
    current.fetched_at = fetched;
    current.fresh_until = fetched.plus(3600);
    let mut rows = 0;
    for row in v02::read_tsv("expected/popup/texts.tsv") {
        if row["rule"] != "age" {
            continue;
        }
        let age: i64 = row["input"].parse().unwrap();
        let state = view::State {
            place: Some((39.74, -104.99)),
            ..panel_state(Data::Shown(&model, None))
        };
        let tooltip = view::panel(&state, fetched.plus(age)).tooltip;
        assert_eq!(tooltip.last(), Some(&row["text"]), "{age}");
        rows += 1;
    }
    assert_eq!(rows, 9);
    let state = view::State {
        place: Some((39.74, -104.99)),
        ..panel_state(Data::Shown(&model, None))
    };
    let tooltip = view::panel(&state, fetched.plus(30)).tooltip;
    assert_eq!(tooltip.first().map(String::as_str), Some("Denver, CO"));
    assert_eq!(tooltip.last().map(String::as_str), Some("Updated just now"));
    let mut old = model.clone();
    let current = old.current.as_mut().unwrap();
    current.fresh_until = fetched.plus(-3 * 3600);
    old.hourly.fresh_until = current.fresh_until;
    old.daily.fresh_until = current.fresh_until;
    let page = forecast_view(&Inputs {
        model: Some(&old),
        ..page_inputs(fetched.plus(30))
    });
    assert_eq!(
        page.header.warning.as_deref(),
        Some("Out of date, updated just now")
    );
}

// A chosen name comes before the town of the forecast, which comes
// before the coordinates; with no place at all the line says so, and
// with no forecast there is no warning line and no card of the
// conditions.
#[test]
fn the_place_line_prefers_the_chosen_name() {
    crate::i18n::testing::english();
    let model = sample_model();
    let inputs = Inputs {
        model: Some(&model),
        place_name: Some("Home"),
        ..page_inputs(model.now)
    };
    assert_eq!(forecast_view(&inputs).header.place, "Home");
    let unnamed = Inputs {
        place_name: None,
        ..inputs
    };
    assert_eq!(forecast_view(&unnamed).header.place, "Denver, CO");
    let no_model = Inputs {
        model: None,
        ..unnamed
    };
    let view = forecast_view(&no_model);
    assert_eq!(view.header.place, "39.74,-104.99");
    assert_eq!(view.header.warning, None);
    assert_eq!(view.current, None);
    let nowhere = Inputs {
        place: None,
        ..no_model
    };
    assert_eq!(forecast_view(&nowhere).header.place, "No place set");
}

// The start option opens the forecast page with `popup`, the settings
// page with `settings` and the About page with `about`; unset it opens
// nothing, and any other value is refused with a line that names the
// variable and the value. Each page logs itself under its own name,
// which the sway check waits for.
#[test]
fn the_start_option_names_a_page_or_is_ignored() {
    use std::ffi::OsStr;
    assert_eq!(start_page(None), Ok(None));
    for (value, page, name) in [
        ("popup", Page::Forecast, "forecast"),
        ("settings", Page::Settings, "settings"),
        ("about", Page::About, "about"),
    ] {
        assert_eq!(start_page(Some(OsStr::new(value))), Ok(Some(page)));
        assert_eq!(page.name(), name);
    }
    for other in ["", "Popup", "forecast", "settings ", "About", "info"] {
        let line = start_page(Some(OsStr::new(other))).unwrap_err();
        assert!(line.starts_with("SUNDOG_OPEN is not popup"), "{line}");
        assert!(line.ends_with(&format!("{other:?}")), "{line}");
    }
}

// Each compass and percent row of the expected texts gives its text.
#[test]
fn compass_points_and_percents_match_the_expected_texts() {
    crate::i18n::testing::english();
    let mut rows = 0;
    for row in read_tsv("expected/popup/texts.tsv") {
        let input = &row["input"];
        let got = match row["rule"].as_str() {
            "compass" => compass(input.parse().unwrap()),
            "percent" => percent(input.parse().unwrap()),
            _ => continue,
        };
        assert_eq!(got, row["text"], "{} {input}", row["rule"]);
        rows += 1;
    }
    assert_eq!(rows, 26);
}

// The wind's value with a direction, without one, and with no speed;
// the wind's tile with a gust under a speed, in mph and km/h, as its
// second line `gusts <speed>`, and with no such line without a gust or
// without a speed; and the text of each unknown value in both units: a
// temperature with and without its unit, a percent, an amount of snow,
// and no chance at all. No snow is `0.0`, so that the tile says that none
// is expected.
#[test]
fn wind_values_and_unknown_values() {
    crate::i18n::testing::english();
    let f = Unit::Fahrenheit;
    let c = Unit::Celsius;
    let mph = crate::units::mph_to_kmh;
    assert_eq!(wind_value(Some(mph(5.0)), Some(20.0), f), "NNE 5 mph");
    assert_eq!(wind_value(Some(11.0), Some(45.0), c), "NE 11 km/h");
    assert_eq!(wind_value(Some(11.0), None, c), "11 km/h");
    assert_eq!(wind_value(None, Some(45.0), f), "--");
    let gusty = wind_tile(Some(mph(20.0)), Some(20.0), Some(mph(45.0)), f);
    assert_eq!(gusty.value, "NNE 20 mph");
    assert_eq!(gusty.sub.as_deref(), Some("gusts 45 mph"));
    let gusty = wind_tile(Some(11.0), None, Some(40.0), c);
    assert_eq!(gusty.value, "11 km/h");
    assert_eq!(gusty.sub.as_deref(), Some("gusts 40 km/h"));
    let calm = wind_tile(Some(11.0), Some(45.0), None, c);
    assert_eq!((calm.value.as_str(), calm.sub), ("NE 11 km/h", None));
    let no_speed = wind_tile(None, Some(45.0), Some(40.0), f);
    assert_eq!((no_speed.value.as_str(), no_speed.sub), ("--", None));
    assert_eq!(temperature(None, f), "--°F");
    assert_eq!(temperature(None, c), "--°C");
    assert_eq!(degrees(None, f), "--°");
    assert_eq!(degrees(None, c), "--°");
    assert_eq!(percent_value(None), "--");
    assert_eq!(chance(None), None);
    assert_eq!(chance(Some(0.2)), None);
    assert_eq!(chance(Some(90.0)).as_deref(), Some("90%"));
    assert_eq!(snow_value(None, c, DecimalMark::Point), "--");
    assert_eq!(snow_value(Some(0.0), f, DecimalMark::Point), "0.0 in");
    assert_eq!(snow_value(Some(0.0), c, DecimalMark::Point), "0.0 cm");
}

// Each clock row gives its text in Denver's zone, and each zone row
// picks its zone from the two names that the test gives, among them a
// name that the database does not know. The choice reads no variable
// and no file: the same rows pass whatever zone the machine is in.
#[test]
fn clock_texts_and_the_choice_of_zone_match_the_expected_texts() {
    crate::i18n::testing::english();
    let mut clocks = 0;
    let mut zones = 0;
    for row in read_tsv("expected/popup/texts.tsv") {
        let input = &row["input"];
        match row["rule"].as_str() {
            "clock America/Denver" => {
                let zone = place_zone(Some("America/Denver"), None);
                assert_eq!(clock(time_of(input), &zone), row["text"], "{input}");
                clocks += 1;
            }
            "zone" => {
                let (model, system) = input.split_once('|').unwrap();
                let zone = place_zone(present(model), present(system));
                assert_eq!(zone.iana_name(), Some(row["text"].as_str()), "{input}");
                zones += 1;
            }
            _ => {}
        }
    }
    assert_eq!((clocks, zones), (6, 7));
}

/// A number of the expected texts, where `null` stands for none.
fn number(text: &str) -> Option<f64> {
    (text != "null").then(|| text.parse().unwrap())
}

// Each row of the expected texts of 0.2 is the text of its value: a
// time in Denver on the 24-hour clock with two digits of the hour also
// in the morning, a temperature without its unit in both units, a
// chance that is no text when it rounds to 0, snow in both units with
// the point and with the comma, the age of the tile `Updated`, and the
// time of the last good answer after a network failure: the time alone
// on the same Denver date or a later one, the weekday up to 6 days
// back, and the month with a one-digit day from 7 days back, with the
// dates turning at midnight in Denver, not in UTC. Each clock row of
// the texts of 0.1 still holds on the 12-hour clock.
#[test]
fn value_texts_and_both_clocks_match_the_expected_texts() {
    crate::i18n::testing::english();
    let denver = place_zone(Some("America/Denver"), None);
    let mut rules = BTreeSet::new();
    let mut rows = 0;
    for row in v02::read_tsv("expected/forecast/texts.tsv") {
        let (rule, input) = (row["rule"].as_str(), row["input"].as_str());
        let got = match rule.split(' ').collect::<Vec<_>>()[..] {
            ["clock24", "America/Denver"] => {
                Some(time_on(time_of(input), &denver, Clock::TwentyFour))
            }
            ["degrees", unit] => Some(degrees(number(input), unit_named(unit))),
            ["chance"] => chance(number(input)),
            ["snow", unit, mark] => {
                Some(snow_value(number(input), unit_named(unit), mark_of(mark)))
            }
            ["updated"] => Some(age_words(input.parse().unwrap())),
            ["since", "America/Denver"] => {
                let [answer, now, clock] = input.split(' ').collect::<Vec<_>>()[..] else {
                    panic!("since needs the answer, now and the clock: {input}");
                };
                let on = clock_of(clock);
                Some(since_time(time_of(answer), time_of(now), &denver, on))
            }
            _ => panic!("unknown rule {rule}"),
        };
        let want = (row["text"] != "null").then(|| row["text"].clone());
        assert_eq!(got, want, "{rule} {input}");
        rules.insert(rule.to_owned());
        rows += 1;
    }
    assert_eq!((rules.len(), rows), (10, 64));
    let mut clocks = 0;
    for row in v02::read_tsv("expected/popup/texts.tsv") {
        if row["rule"] == "clock America/Denver" {
            let at = time_of(&row["input"]);
            assert_eq!(time_on(at, &denver, Clock::Twelve), row["text"]);
            clocks += 1;
        }
    }
    assert_eq!(clocks, 6);
}

/// The unit that an expected file names. Each of these readers stops
/// the test at a name it does not know, so that a typing mistake in an
/// expected file is not read as the default.
fn unit_named(name: &str) -> Unit {
    match name {
        "celsius" => Unit::Celsius,
        "fahrenheit" => Unit::Fahrenheit,
        other => panic!("unknown unit {other}"),
    }
}

/// The decimal mark that an expected file names.
fn mark_of(name: &str) -> DecimalMark {
    match name {
        "point" => DecimalMark::Point,
        "comma" => DecimalMark::Comma,
        other => panic!("unknown decimal mark {other}"),
    }
}

/// The clock that an expected file names, `12` or `24`.
fn clock_of(name: &str) -> Clock {
    match name {
        "12" => Clock::Twelve,
        "24" => Clock::TwentyFour,
        other => panic!("unknown clock {other}"),
    }
}

// With the comma as the decimal mark, a page with no forecast and no
// chosen name shows the place's coordinates with the point, as they
// are typed and read back, and the snow of the recorded forecast with
// the comma.
#[test]
fn coordinates_keep_the_point_with_the_comma_mark() {
    crate::i18n::testing::english();
    let model = Forecast {
        nearby: None,
        ..sample_model()
    };
    let zone = place_zone(model.time_zone.as_deref(), None);
    let inputs = Inputs {
        decimal_mark: DecimalMark::Comma,
        coordinates: Some((39.74, -104.99)),
        ..inputs_of(&model, model.now, &zone)
    };
    let page = forecast_view(&inputs);
    assert_eq!(page.header.place, "39.74,-104.99");
    let snow = &page.current.unwrap().tiles[4];
    assert_eq!(
        (snow.label.as_str(), snow.value.as_str()),
        ("Snow", "0,0 in")
    );
    let page = forecast_view(&Inputs {
        model: None,
        ..inputs
    });
    assert_eq!(page.header.place, "39.74,-104.99");
}

// For every case of the revised expected pages in both units, the
// large icon is the file of the sky of now that the panel shows, and
// the condition is the tooltip's words alone, with no moon phase or
// sunrise after them. For each of the 41 conditions, by day and at a
// night with the moon up, the card's words are those of the tooltip's
// condition line, which may add the phase after a comma.
#[test]
fn the_large_icon_and_the_condition_are_those_of_the_panel() {
    crate::i18n::testing::english();
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        let current = view.current.unwrap();
        assert_eq!(current.icon, expected["current"]["icon"], "{name}");
        assert_eq!(
            current.condition, expected["current"]["condition"],
            "{name}"
        );
    });
    let zone = place_zone(Some("America/Denver"), None);
    // Noon and the evening of the recorded forecast, in Denver, with a
    // full moon above the horizon in the evening.
    let base = sample_model();
    for now in [time_of("2026-11-24T19:00:00Z"), base.now] {
        for condition in Condition::ALL {
            let mut model = base.clone();
            model.current.as_mut().unwrap().condition = condition;
            let page = forecast_view(&Inputs {
                coordinates: Some((39.74, -104.99)),
                ..inputs_of(&model, now, &zone)
            });
            let words = page.current.unwrap().condition;
            assert_eq!(words, condition.text(), "{condition:?}");
            let state = view::State {
                place: Some((39.74, -104.99)),
                ..panel_state(Data::Shown(&model, None))
            };
            let tooltip = view::panel(&state, now).tooltip;
            assert!(
                tooltip
                    .iter()
                    .any(|line| *line == words || line.starts_with(&format!("{words}, "))),
                "{condition:?}: {tooltip:?}"
            );
        }
    }
}

/// A zone name of the expected texts, where `-` stands for none.
fn present(name: &str) -> Option<&str> {
    (name != "-").then_some(name)
}

/// The 22 view cases of the alerts in their 0.2 form, by file name, in
/// name order.
fn alert_cases() -> Vec<(String, Value)> {
    let names = crate::testing::overlay_names("expected/alerts/view");
    assert_eq!(names.len(), 22);
    names
        .into_iter()
        .map(|name| {
            let case = v02::expected(&format!("expected/alerts/view/{name}"));
            (name, case)
        })
        .collect()
}

/// The forecast page of an alert case, with the forecast `model` or
/// none, after the user's `presses` on the cards of a new opening, each
/// followed by the list that the applet computes after every message.
fn alert_page(input: &Value, model: Option<&Forecast>, presses: &[CardsEvent]) -> ForecastView {
    let ids = listed_ids(
        alerts_of(input).as_ref(),
        input["place"].as_str(),
        input.time("now"),
    );
    let listed = CardsEvent::ListComputed(ids);
    let mut cards = AlertCards::START.step(listed.clone()).0;
    for press in presses {
        cards = cards.step(press.clone()).0.step(listed.clone()).0;
    }
    alert_page_with(input, model, &cards)
}

/// The forecast page of an alert case with these alert cards, which
/// the view draws as they are.
fn alert_page_with(input: &Value, model: Option<&Forecast>, cards: &AlertCards) -> ForecastView {
    let alerts = alerts_of(input);
    let alert_error = error_of(&input["last_error"]);
    let zone = place_zone(input["time_zone"].as_str(), None);
    forecast_view(&Inputs {
        model,
        place: input["place"].as_str(),
        zone: &zone,
        alerts: alerts.as_ref(),
        alert_error: alert_error.as_ref(),
        cards,
        clock: clock_of(input.text("clock")),
        ..page_inputs(input.time("now"))
    })
}

// For each alert case, with no forecast and with the Denver forecast,
// the alert block equals the case field by field: whether it is shown,
// its cards with every text in order (the line under the title, the
// time line on the clock of the case, the button and the statement),
// the line of the hidden cards and the error line. Every card is
// collapsed, as when the popup opens. The block holds no note and no
// heading, and with an error and no active alert the error line is
// alone. The rest of the page is the page of the same inputs without
// alerts, so the block changes nothing else, and the conditions card
// is there only with the forecast.
#[test]
fn each_alert_case_has_its_alert_block() {
    crate::i18n::testing::english();
    let denver = sample_model();
    let mut alone = 0;
    for (name, case) in alert_cases() {
        let input = &case["input"];
        for model in [None, Some(&denver)] {
            let page = alert_page(input, model, &[]);
            let got = to_json(&page.alerts);
            let mut out = Vec::new();
            crate::testing::differences(&got, &case["alerts"], "$", &mut out);
            assert!(
                out.is_empty(),
                "{name}, forecast {}: {out:?}",
                model.is_some()
            );
            let fields: Vec<&String> = got.as_object().unwrap().keys().collect();
            assert_eq!(
                fields,
                ["shown", "cards", "more", "error", "unsupported"],
                "{name}"
            );
            assert!(page.alerts.unsupported.is_none(), "{name}");
            assert_eq!(page.current.is_none(), model.is_none(), "{name}");
            if page.alerts.cards.is_empty() && page.alerts.error.is_some() {
                assert!(page.alerts.shown && page.alerts.more.is_none(), "{name}");
                alone += 1;
            }

            let without = forecast_view(&Inputs {
                model,
                place: input["place"].as_str(),
                zone: &place_zone(input["time_zone"].as_str(), None),
                clock: clock_of(input.text("clock")),
                ..page_inputs(input.time("now"))
            });
            assert_eq!(without.alerts, AlertsView::default(), "{name}");
            assert_eq!(
                ForecastView {
                    alerts: AlertsView::default(),
                    ..page
                },
                without,
                "{name}"
            );
        }
    }
    // Four cases have an error and no active alert, each with and
    // without a forecast.
    assert_eq!(alone, 8);
}

// Each card of each alert case has the tint of the case, and the tint
// follows the level alone: red for an extreme or severe alert, the
// warning colour for a moderate one, and none below that. The cases
// hold all three tints.
#[test]
fn each_card_of_each_case_has_the_tint_of_its_level() {
    crate::i18n::testing::english();
    let mut seen = BTreeSet::new();
    for (name, case) in alert_cases() {
        let page = alert_page(&case["input"], None, &[]);
        let expected = case["alerts"].list("cards");
        assert_eq!(page.alerts.cards.len(), expected.len(), "{name}");
        for (card, want) in page.alerts.cards.iter().zip(expected) {
            assert_eq!(to_json(&card.tint), want["tint"], "{name} {}", card.id);
            let by_level = match card.level.as_str() {
                "Severity: Extreme" | "Severity: Severe" => Tint::Destructive,
                "Severity: Moderate" => Tint::Warning,
                _ => Tint::Plain,
            };
            assert_eq!(card.tint, by_level, "{name} {}", card.id);
            seen.insert(format!("{:?}", card.tint));
        }
    }
    assert_eq!(seen.len(), 3);
}

// Each alert case has the line of the others and the hidden cards of
// the case: the first two cards shown and every later one hidden behind
// `and <n> more alerts`, or `and 1 more alert` for one, and no line
// with two cards or fewer.
#[test]
fn each_case_has_its_line_of_the_others_and_its_hidden_cards() {
    crate::i18n::testing::english();
    let mut with_line = 0;
    for (name, case) in alert_cases() {
        let page = alert_page(&case["input"], None, &[]);
        assert_eq!(to_json(&page.alerts.more), case["alerts"]["more"], "{name}");
        let hidden: Vec<bool> = page.alerts.cards.iter().map(|card| card.hidden).collect();
        let want: Vec<bool> = case["alerts"]
            .list("cards")
            .iter()
            .map(|card| card.flag("hidden"))
            .collect();
        assert_eq!(hidden, want, "{name}");
        let shown = hidden.iter().filter(|hidden| !**hidden).count();
        assert_eq!(shown, hidden.len().min(CARDS_BEFORE_MORE), "{name}");
        if let Some(more) = &page.alerts.more {
            assert_eq!(*more, more_line(hidden.len() - shown), "{name}");
            with_line += 1;
        }
    }
    assert!(with_line > 0);
}

/// The IDs of the cards of an expected view case, in order.
fn card_ids(case: &Value) -> Vec<String> {
    case["alerts"]
        .list("cards")
        .iter()
        .map(|card| card.text("id").to_owned())
        .collect()
}

// The view draws each card as the cards' state says and decides
// nothing itself. Given the five cards of the Ocean Shores case as
// collapsed, expanded, hidden, expanded and hidden, it draws the second
// and the fourth with the button that hides the statement and their
// statement, the third and the fifth hidden with the line counting
// two, and no card for an ID that has no alert.
#[test]
fn the_view_draws_each_card_as_its_state_says() {
    crate::i18n::testing::english();
    use CardState::{Collapsed, Expanded, Hidden};
    let case = v02::expected("expected/alerts/view/several.json");
    let ids = card_ids(&case);
    assert_eq!(ids.len(), 5);
    let mut cards = AlertCards {
        block: CardBlock::Stands,
        cards: ids
            .iter()
            .cloned()
            .zip([Collapsed, Expanded, Hidden, Expanded, Hidden])
            .collect(),
    };
    cards
        .cards
        .push(("urn:oid:no-such-alert".to_owned(), Expanded));
    let page = alert_page_with(&case["input"], None, &cards);
    let state: Vec<(&str, bool, bool, &str)> = page
        .alerts
        .cards
        .iter()
        .map(|card| {
            let id = card.id.as_str();
            (id, card.expanded, card.hidden, card.button.as_str())
        })
        .collect();
    let show = case["alerts"]["cards"][0].text("button");
    assert_eq!(
        state,
        [
            (ids[0].as_str(), false, false, show),
            (ids[1].as_str(), true, false, HIDE_STATEMENT),
            (ids[2].as_str(), false, true, show),
            (ids[3].as_str(), true, false, HIDE_STATEMENT),
            (ids[4].as_str(), false, true, show),
        ]
    );
    assert_eq!(page.alerts.more.as_deref(), Some("and 2 more alerts"));
}

// A press on a card behind the line of the others leaves it hidden and
// collapsed. With the line pressed, every card of the Ocean Shores case
// is shown in the same order and the line goes. With two active alerts
// or fewer the line is never shown, and with three it counts one alert.
#[test]
fn the_line_of_the_others_hides_every_card_after_the_second() {
    crate::i18n::testing::english();
    let case = v02::expected("expected/alerts/view/several.json");
    let ids = card_ids(&case);
    let press = CardsEvent::CardPressed(ids[3].clone());
    let page = alert_page(&case["input"], None, &[press]);
    assert!(page.alerts.cards[3].hidden);
    assert!(!page.alerts.cards[3].expanded);
    let page = alert_page(&case["input"], None, &[CardsEvent::LinePressed]);
    let got: Vec<&str> = page.alerts.cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(got, ids);
    assert!(page.alerts.cards.iter().all(|card| !card.hidden));
    assert_eq!(page.alerts.more, None);

    for (name, case) in alert_cases() {
        let cards = card_ids(&case).len();
        let page = alert_page(&case["input"], None, &[]);
        assert_eq!(page.alerts.more.is_some(), cards > 2, "{name}");
    }
    assert_eq!(more_line(1), "and 1 more alert");
    assert_eq!(more_line(3), "and 3 more alerts");
}

// Each row of the rule for the 12-hour clock in the expected texts gives
// its text in its zone, and each row of the rule for the 24-hour clock
// its text on that clock, with
// the weekday, the month and the day, also across midnight and the
// turn of a year: never the time in UTC.
#[test]
fn alert_times_match_the_expected_texts() {
    crate::i18n::testing::english();
    let mut rows = [0, 0];
    for row in v02::read_tsv("expected/alerts/texts.tsv") {
        let (zone, clock, count) = if let Some(zone) = row["rule"].strip_prefix("when24 ") {
            (zone, Clock::TwentyFour, &mut rows[1])
        } else if let Some(zone) = row["rule"].strip_prefix("when ") {
            (zone, Clock::Twelve, &mut rows[0])
        } else {
            continue;
        };
        let zone = place_zone(Some(zone), None);
        assert_eq!(
            alert_time(time_of(&row["input"]), &zone, clock),
            row["output"],
            "{row:?}"
        );
        *count += 1;
    }
    assert_eq!(rows, [6, 6]);
}

// A list that holds a second alert under the ID of the first, as a
// list that did not pass through the reader of a service's answer
// could, lists that ID once: the page has one card, the card of the
// first alert, and the copy adds none.
#[test]
fn a_second_alert_with_the_id_of_the_first_adds_no_card() {
    crate::i18n::testing::english();
    let case = v02::expected("expected/alerts/view/one.json");
    let input = &case["input"];
    let mut alerts = alerts_of(input).unwrap();
    let now = input.time("now");
    let place = input["place"].as_str();
    let alone = listed_ids(Some(&alerts), place, now);
    assert_eq!(alone.len(), 1);
    // The copy's title sorts after the first's, so the first alert is
    // also the first in the order of the cards.
    let mut copy = alerts.alerts[0].clone();
    copy.title = format!("{} (copy)", copy.title);
    alerts.alerts.push(copy);
    assert_eq!(alerts.active(now).len(), 2);
    let ids = listed_ids(Some(&alerts), place, now);
    assert_eq!(ids, alone);
    let cards = AlertCards::START.step(CardsEvent::ListComputed(ids)).0;
    let zone = place_zone(input["time_zone"].as_str(), None);
    let page = forecast_view(&Inputs {
        place,
        zone: &zone,
        alerts: Some(&alerts),
        cards: &cards,
        ..page_inputs(now)
    });
    let titles: Vec<&str> = page.alerts.cards.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, [alerts.alerts[0].title.as_str()]);
}

// With no forecast the times of the cards are in the system's zone
// when the database knows it, and in UTC when it does not: the Dallas
// case with the system in Chicago has the time line of its expected
// file, and with no system zone the same instants in UTC.
#[test]
fn with_no_forecast_the_alert_times_are_in_the_system_zone() {
    crate::i18n::testing::english();
    let case = v02::expected("expected/alerts/view/one.json");
    let input = &case["input"];
    let alerts = alerts_of(input).unwrap();
    let now = input.time("now");
    let ids = listed_ids(Some(&alerts), input["place"].as_str(), now);
    let cards = AlertCards::START.step(CardsEvent::ListComputed(ids)).0;
    let when = |system: Option<&str>| {
        let zone = place_zone(None, system);
        let page = forecast_view(&Inputs {
            place: input["place"].as_str(),
            zone: &zone,
            alerts: Some(&alerts),
            cards: &cards,
            ..page_inputs(now)
        });
        page.alerts.cards[0].when.clone()
    };
    assert_eq!(input["time_zone"], "America/Chicago");
    assert_eq!(
        when(Some("America/Chicago")),
        case["alerts"]["cards"][0].text("when")
    );
    assert_eq!(
        when(None),
        "From Wed Nov 25, 5 AM \u{b7} Until Wed Nov 25, 3 PM"
    );
    assert_eq!(when(Some("Etc/Unknown")), when(None));
}

/// A zone file with no transitions and the one type `UTC`, the
/// smallest that the TZif format allows: the magic, the version byte
/// of version 1, 15 reserved bytes, the six counts (one type, four
/// bytes of names), the type and its name.
const ONE_TYPE_TZIF: &[u8] = b"TZif\0\
    \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\
    \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\0\0\0\x04\
    \0\0\0\0\0\0UTC\0";

// A read of the system's zone that fails with an error of two lines,
// and one that gives a zone with no name, each give the one log line
// with the detail on one line, and a time with no zone of the place
// is then in UTC. A zone read with a name gives that name and no line,
// both when the database knows the name and when it does not.
#[test]
fn a_system_zone_that_cannot_be_read_gives_one_log_line() {
    let line = |detail: &str| {
        format!(
            "time zone: system zone not read ({detail}); \
             times without a zone of the place are in UTC"
        )
    };
    let failed = zone_name_of(Err("no zone file\nat /etc/localtime"));
    assert_eq!(failed, Err(line("no zone file at /etc/localtime")));
    let unnamed = zone_name_of::<&str>(Ok(TimeZone::fixed(jiff::tz::offset(-7))));
    assert_eq!(unnamed, Err(line("no name")));
    for read in [failed, unnamed] {
        let zone = place_zone(None, read.ok().as_deref());
        assert_eq!(zone.iana_name(), Some("UTC"));
    }

    let known = zone_name_of(ZONES.get("America/Denver"));
    assert_eq!(known, Ok("America/Denver".to_owned()));
    let unknown = zone_name_of(TimeZone::tzif("Mars/Olympus", ONE_TYPE_TZIF));
    assert_eq!(unknown, Ok("Mars/Olympus".to_owned()));
    assert_eq!(
        place_zone(None, Some("Mars/Olympus")).iana_name(),
        Some("UTC")
    );
}
