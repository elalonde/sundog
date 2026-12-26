//! The words of an hour against the expected texts of every hour of the
//! recorded forecasts of both providers, in both units, and of hand-made
//! hours for the edges that the recorded ones lack: a calm or gusty wind,
//! a chance that rounds to 0, the kinds of precipitation and their
//! amounts, missing values, midnight on the 24-hour clock and the decimal
//! comma. Each row gives the hour, the unit, the decimal mark, the clock
//! and the title, name, tooltip and text expected of them.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde_json::Value;

use super::*;
use crate::provider::Condition;
use crate::test_values::{Fields, time_of};
use crate::testing::{data, overlay, read_tsv};
use crate::texts::place_zone;

/// The zone of the hand-made hours and of the hourly parts that name none.
const DENVER: &str = "America/Denver";

/// The fields of an hour that the hand-made edges change; the edge
/// `nothing` takes all of them away.
const VALUES: [&str; 11] = [
    "temperature_c",
    "feels_like_c",
    "wind_speed_kmh",
    "wind_direction_deg",
    "wind_gust_kmh",
    "humidity_pct",
    "precip_chance_pct",
    "snow_mm",
    "dew_point_c",
    "precip_mm",
    "short_text",
];

/// One row of the expected texts with the hour it is about.
struct Case {
    label: String,
    entry: HourlyEntry,
    zone: TimeZone,
    unit: Unit,
    mark: DecimalMark,
    clock: Clock,
    row: BTreeMap<String, String>,
}

/// An hourly entry as an expected model file writes it.
fn entry_of(value: &Value) -> HourlyEntry {
    let number = |field: &str| value[field].as_f64();
    let words = |field: &str| value[field].as_str().map(str::to_owned);
    HourlyEntry {
        start: value.time("start"),
        end: value.time("end"),
        is_day: value.flag("is_day"),
        condition: Condition::from_name(value.text("condition")).unwrap(),
        condition_text: words("condition_text"),
        temperature_c: number("temperature_c"),
        feels_like_c: number("feels_like_c"),
        wind_speed_kmh: number("wind_speed_kmh"),
        wind_direction_deg: number("wind_direction_deg"),
        wind_gust_kmh: number("wind_gust_kmh"),
        humidity_pct: number("humidity_pct"),
        precip_chance_pct: number("precip_chance_pct"),
        snow_mm: number("snow_mm"),
        dew_point_c: number("dew_point_c"),
        precip_mm: number("precip_mm"),
        short_text: words("short_text"),
    }
}

/// The expected model file that the rows of `source` and `case` come
/// from: the recorded forecasts of both providers, and the hourly parts of
/// the edge answers of each. The rows of the first provider are those of
/// neither the other provider, `om`, nor the hand-made hours.
fn model_file(source: &str, case: &str) -> std::path::PathBuf {
    match (source, case) {
        ("om", "null-values") => data("expected/om/derived/null-values.json"),
        ("om", place) => data(&format!("expected/om/{place}/model.json")),
        (_, "denver" | "leadville") => overlay(&format!("expected/{case}/model.json")),
        (_, part) => {
            let part = part.strip_prefix("leadville-").unwrap();
            data(&format!("expected/leadville/{part}.json"))
        }
    }
}

/// The entries of the model file of `source` and `case`, by start, with
/// the zone of the model.
fn model_hours(source: &str, case: &str) -> (TimeZone, BTreeMap<Time, HourlyEntry>) {
    let path = model_file(source, case);
    let model: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let zone = place_zone(Some(model["time_zone"].as_str().unwrap_or(DENVER)), None);
    let hourly = if model.get("hourly").is_some() {
        &model["hourly"]
    } else {
        &model
    };
    let hours = hourly
        .list("entries")
        .iter()
        .map(entry_of)
        .map(|entry| (entry.start, entry))
        .collect();
    (zone, hours)
}

/// A hand-made hour of Denver in the morning, with light snow, a south
/// wind with gusts, a chance of 40% and a snow amount; each edge changes
/// some of its fields.
fn base_hour() -> HourlyEntry {
    HourlyEntry {
        start: time_of("2026-11-25T17:00:00Z"),
        end: time_of("2026-11-25T18:00:00Z"),
        is_day: true,
        condition: Condition::Snow,
        condition_text: None,
        temperature_c: Some(-2.0),
        feels_like_c: Some(-6.0),
        wind_speed_kmh: Some(16.0),
        wind_direction_deg: Some(200.0),
        wind_gust_kmh: Some(32.0),
        humidity_pct: Some(80.0),
        precip_chance_pct: Some(40.0),
        snow_mm: Some(6.0),
        dew_point_c: Some(-5.0),
        precip_mm: Some(0.6),
        short_text: Some("Chance Light Snow".to_owned()),
    }
}

/// The base hour with the words of rain, the rain amount `mm`, and the
/// condition of rain.
fn rain_hour(words: &str, mm: Option<f64>) -> HourlyEntry {
    HourlyEntry {
        short_text: Some(words.to_owned()),
        precip_mm: mm,
        condition: Condition::Rain,
        ..base_hour()
    }
}

/// The hand-made hour of the edge `case`.
fn hand_hour(case: &str) -> HourlyEntry {
    let base = base_hour();
    match case {
        "calm" => HourlyEntry {
            wind_speed_kmh: Some(0.5),
            wind_gust_kmh: None,
            ..base
        },
        "calm-gust" => HourlyEntry {
            wind_speed_kmh: Some(0.0),
            wind_gust_kmh: Some(13.0),
            ..base
        },
        "no-direction" => HourlyEntry {
            wind_direction_deg: None,
            ..base
        },
        "gust-not-stronger" => HourlyEntry {
            wind_gust_kmh: Some(16.4),
            ..base
        },
        "no-gust" => HourlyEntry {
            wind_gust_kmh: None,
            ..base
        },
        "chance-0-with-amount" => HourlyEntry {
            precip_chance_pct: Some(0.0),
            ..base
        },
        "chance-rounds-to-0" => HourlyEntry {
            precip_chance_pct: Some(0.4),
            ..base
        },
        "rain-and-snow" => HourlyEntry {
            short_text: Some("Chance Rain And Snow Showers".to_owned()),
            precip_mm: Some(1.27),
            condition: Condition::RainSnow,
            ..base
        },
        "snow-no-snow-amount" => HourlyEntry {
            snow_mm: None,
            ..base
        },
        "snow-amount-0" => HourlyEntry {
            snow_mm: Some(0.1),
            ..base
        },
        "rain-small" => rain_hour("Light Rain", Some(0.1)),
        "rain-tiny" => rain_hour("Light Rain", Some(0.04)),
        "rain-half" => rain_hour("Light Rain", Some(0.25)),
        "rain-no-amount" => rain_hour("Light Rain", None),
        "not-a-word" => HourlyEntry {
            short_text: Some("Rainbow Snowfall Possible".to_owned()),
            condition: Condition::Cloudy,
            ..base
        },
        "no-words" => HourlyEntry {
            short_text: Some("   ".to_owned()),
            condition: Condition::Cloudy,
            ..base
        },
        "feels-like-same" => HourlyEntry {
            feels_like_c: Some(-1.8),
            ..base
        },
        "no-feels-like" => HourlyEntry {
            feels_like_c: None,
            ..base
        },
        "no-temperature" => HourlyEntry {
            temperature_c: None,
            ..base
        },
        "no-humidity" => HourlyEntry {
            humidity_pct: None,
            ..base
        },
        "no-dew-point" => HourlyEntry {
            dew_point_c: None,
            ..base
        },
        "nothing" => HourlyEntry {
            temperature_c: None,
            feels_like_c: None,
            wind_speed_kmh: None,
            wind_direction_deg: None,
            wind_gust_kmh: None,
            humidity_pct: None,
            precip_chance_pct: None,
            snow_mm: None,
            dew_point_c: None,
            precip_mm: None,
            short_text: None,
            ..base
        },
        "midnight-24-hour" => HourlyEntry {
            start: time_of("2026-11-26T07:00:00Z"),
            end: time_of("2026-11-26T08:00:00Z"),
            ..base
        },
        "comma" => base,
        "comma-rain" => rain_hour("Rain Likely", Some(3.3)),
        other => panic!("no hand-made hour {other}"),
    }
}

/// Every row of the expected texts of an hour, with its hour.
fn cases() -> Vec<Case> {
    let mut models = BTreeMap::new();
    read_tsv("expected/forecast/hour-text.tsv")
        .into_iter()
        .map(|row| {
            let (source, case) = (row["source"].clone(), row["case"].clone());
            let start = time_of(&row["start"]);
            let (zone, entry) = if source == "hand" {
                let entry = hand_hour(&case);
                assert_eq!(entry.start, start, "{case}");
                (place_zone(Some(DENVER), None), entry)
            } else {
                let (zone, hours) = models
                    .entry((source.clone(), case.clone()))
                    .or_insert_with(|| model_hours(&source, &case));
                (zone.clone(), hours[&start].clone())
            };
            Case {
                label: format!("{source} {case} {} {start}", row["unit"]),
                entry,
                zone,
                unit: match row["unit"].as_str() {
                    "celsius" => Unit::Celsius,
                    _ => Unit::Fahrenheit,
                },
                mark: match row["mark"].as_str() {
                    "comma" => DecimalMark::Comma,
                    _ => DecimalMark::Point,
                },
                clock: match row["clock"].as_str() {
                    "24" => Clock::TwentyFour,
                    _ => Clock::Twelve,
                },
                row,
            }
        })
        .collect()
}

/// Fails, listing each row where `got` differs from the column `column` of
/// the expected texts.
fn check_column(column: &str, got: impl Fn(&Case) -> String) {
    crate::i18n::testing::english();
    let cases = cases();
    assert_eq!(cases.len(), 2560);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let got = got(case);
            (got != case.row[column]).then(|| {
                format!(
                    "{}: got {got:?}, expected {:?}",
                    case.label, case.row[column]
                )
            })
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} rows differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}

// Every hand-made edge of the expected texts is built here, in both units,
// so that no edge can drop out of the checks below unseen.
#[test]
fn every_hand_made_hour_is_checked_in_both_units() {
    let hand: Vec<String> = cases()
        .iter()
        .filter(|case| case.row["source"] == "hand")
        .map(|case| case.row["case"].clone())
        .collect();
    assert_eq!(hand.len(), 50);
    let distinct: std::collections::BTreeSet<&String> = hand.iter().collect();
    assert_eq!(distinct.len(), 25);
    let nothing = serde_json::to_value(hand_hour("nothing")).unwrap();
    assert!(VALUES.iter().all(|field| nothing[field].is_null()));
}

// For every hour, the title is the weekday in full where the place is and
// the start on the row's clock, such as `Monday, 6 PM`; an hour at
// midnight on the 24-hour clock is `Thursday, 00:00`, titled by its own
// date and not by the short weekday that its column shows.
#[test]
fn the_title_of_every_hour_matches_the_expected_texts() {
    check_column("title", |case| {
        title(case.entry.start, &case.zone, case.clock)
    });
}

// For every hour, the accessible name is the title, the temperature with
// its unit (`--°F` when unknown), and the chance in words only when the
// column shows one, never for a chance that rounds to 0.
#[test]
fn the_name_of_every_hour_matches_the_expected_texts() {
    check_column("name", |case| {
        name(&case.entry, &case.zone, case.clock, case.unit)
    });
}

// For every hour, the tooltip is the provider's short words only trimmed,
// in their own case, and the words of the condition when the hour has
// none or only white space.
#[test]
fn the_tooltip_of_every_hour_matches_the_expected_texts() {
    check_column("tooltip", |case| tooltip(&case.entry));
}

// For every hour, the text has its sentences in order, each left out when
// its values are missing: the words in sentence case; the temperature
// with the entry's own feels-like when it reads differently; the wind in
// words with the gust only when stronger, `Calm wind` at 0; the chance
// with the snow or rain amount, left out at 0% whatever the amount, with
// rain in hundredths of an inch or tenths of a millimetre and `rain` only
// as a whole word; the humidity and the dew point; and the decimal comma
// in amounts. An hour with none of them reads `No details for this hour.`
#[test]
fn the_text_of_every_hour_matches_the_expected_texts() {
    check_column("text", |case| text(&case.entry, case.unit, case.mark));
}

/// An hour of 37°F with no feels-like, a west wind of 10 mph and no
/// chance of precipitation, with the short words `words`, which the
/// provider also gave as the condition's words when `made` is true.
fn plain_hour(words: &str, made: bool) -> HourlyEntry {
    HourlyEntry {
        condition: Condition::PartlyCloudy,
        condition_text: made.then(|| words.to_owned()),
        short_text: Some(words.to_owned()),
        temperature_c: Some(2.8),
        feels_like_c: None,
        wind_speed_kmh: Some(16.0),
        wind_direction_deg: Some(270.0),
        wind_gust_kmh: None,
        precip_chance_pct: None,
        ..base_hour()
    }
}

// With the test catalog chosen, an hour whose words a weather service
// sent keeps them in English as the first sentence, even when they are
// the English words of one of the provider's own codes, and the
// sentences after them come from the catalog.
#[test]
fn a_services_words_stay_english_before_the_translated_sentences() {
    crate::i18n::testing::esperanto();
    let sent = plain_hour("Partly cloudy", false);
    let got = text(&sent, Unit::Fahrenheit, DecimalMark::Point);
    assert!(
        got.starts_with("Partly cloudy. Temperaturo 37°F. "),
        "{got:?}"
    );
    assert_eq!(tooltip(&sent), "Partly cloudy");
}

// With the test catalog chosen, an hour whose words the provider made from
// its weather code 2 shows the catalog's words for that code, in the text
// and in the tooltip.
#[test]
fn words_made_from_a_code_follow_the_language_in_use() {
    crate::i18n::testing::esperanto();
    let made = plain_hour("Partly cloudy", true);
    let got = text(&made, Unit::Fahrenheit, DecimalMark::Point);
    assert!(got.starts_with("Parte nuba. Temperaturo 37°F. "), "{got:?}");
    assert_eq!(tooltip(&made), "Parte nuba");
}

// With the test catalog chosen, the title of an hour on a Monday names the
// day by the catalog's word for Monday, and a west wind is named by the
// catalog's word for west.
#[test]
fn the_weekday_and_the_wind_direction_follow_the_language_in_use() {
    crate::i18n::testing::esperanto();
    let zone = place_zone(Some(DENVER), None);
    let monday_noon = time_of("2026-11-23T19:00:00Z");
    let got = title(monday_noon, &zone, Clock::Twelve);
    assert!(got.starts_with("lundo"), "{got:?}");
    let hour = HourlyEntry {
        start: monday_noon,
        ..plain_hour("Partly cloudy", false)
    };
    assert!(name(&hour, &zone, Clock::Twelve, Unit::Fahrenheit).starts_with("lundo"));
    let got = text(&hour, Unit::Fahrenheit, DecimalMark::Point);
    assert!(got.contains("Okcidento"), "{got:?}");
}

// With the test catalog chosen and the decimal comma, the snow amount of
// the chance's sentence keeps its comma, and no mark that isolates a
// value is put around it.
#[test]
fn the_snow_amount_keeps_the_decimal_comma_in_another_language() {
    crate::i18n::testing::esperanto();
    let got = text(&base_hour(), Unit::Celsius, DecimalMark::Comma);
    assert!(got.contains("Chance of snow 40%, 0,6 cm."), "{got:?}");
    assert!(!got.contains(['\u{2068}', '\u{2069}']), "{got:?}");
}
