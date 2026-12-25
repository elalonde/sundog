//! The hours card and the row of days of the forecast page, as plain data.
//! With no day pressed, the hours card holds the next 24 hours, the first
//! hour of each new day named by its weekday; the row of days starts
//! tomorrow. A press on a day of the row makes the card show that day's
//! hours from midnight under its date, opened at the morning, and marks
//! the day's column. Each is compared with the expected forecast pages,
//! which hold every case with no day pressed and with each day of its row
//! pressed in turn.

use super::tests::{
    FORECAST_CASES, each_forecast_case, each_press, inputs_of, model_of, page_of, page_with,
    whole_page_differences, without_hour_fields,
};
use super::*;
use crate::provider::sample_model;
use crate::test_inputs::page_inputs;
use crate::test_values::{Fields, date_of, time_of};
use crate::testing::{to_json, v02};
use serde_json::Value;

/// The fields of the page that make up the hours card.
const HOURS_FIELDS: [&str; 5] = [
    "hours_title",
    "hours_back",
    "hours_open_at",
    "hourly",
    "hourly_note",
];

/// The fields of the page that a press on a day changes or that say which
/// day is pressed: the hours card, the row of days, and the pressed date.
const PRESS_FIELDS: [&str; 8] = [
    "hours_title",
    "hours_back",
    "hours_open_at",
    "hourly",
    "hourly_note",
    "daily",
    "daily_note",
    "pressed",
];

/// Each way in which the fields `fields` of `view` differ from those of the
/// expected page, numbers within the bound and texts exactly.
fn differences_in(
    fields: &[&str],
    view: &ForecastView,
    expected: &Value,
    name: &str,
) -> Vec<String> {
    let page = without_hour_fields(view);
    let mut out = Vec::new();
    for field in fields {
        crate::testing::differences(
            &page[field],
            &expected[field],
            &format!("{name}: {field}"),
            &mut out,
        );
    }
    out
}

/// The expected forecast file of a case and unit, such as `denver-celsius`.
fn file_of(name: &str) -> Value {
    v02::expected(&format!("expected/forecast/{name}.json"))
}

/// The place's date of tomorrow at the `now` of an expected forecast file,
/// in the zone of its model.
fn tomorrow_of(file: &Value) -> Date {
    let model = model_of(file["input"].text("model"));
    let zone = place_zone(model.time_zone.as_deref(), None);
    date_in(file["input"].time("now"), &zone)
        .unwrap()
        .next_day()
}

// For every case of the expected forecast pages in both units, with no day
// pressed, the hours card equals the expected one: the title `Next 24
// hours` with no button back to it, the strip open at its left end, and
// each column with its time and whether it starts a day, London's from the
// other provider among them. The hour that starts at midnight shows the
// weekday on both clocks, never `12 AM` or `00:00`, and the hour under way
// stays `Now` with no mark also when it starts at midnight.
#[test]
fn the_hours_card_with_no_day_pressed_matches_the_expected_page() {
    crate::i18n::testing::english();
    let mut marks_on_24_hours = 0;
    let mut marks = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        let out = differences_in(&HOURS_FIELDS, &view, &expected, name);
        assert!(out.is_empty(), "{out:?}");
        assert_eq!(view.hours_title, HOURS_TITLE, "{name}");
        assert!(!view.hours_back, "{name}");
        assert_eq!(view.hours_open_at, 0, "{name}");
        assert_eq!(view.pressed, None, "{name}");
        for column in &view.hourly {
            assert!(
                !["12 AM", "00:00"].contains(&column.time.as_str()),
                "{name}"
            );
            if column.day_start {
                assert!(WEEKDAYS.contains(&column.time.as_str()), "{name}");
                marks += 1;
                if file_of(name)["input"]["clock"] == "24" {
                    marks_on_24_hours += 1;
                }
            }
        }
        if name.starts_with("denver-midnight") {
            assert_eq!(view.hourly[0].time, NOW, "{name}");
            assert!(view.hourly.iter().all(|column| !column.day_start), "{name}");
        }
    });
    assert!(
        marks > 0 && marks_on_24_hours > 0,
        "{marks} {marks_on_24_hours}"
    );
}

// With the Esperanto test catalog chosen, the column of the hour under way
// reads the catalog's word for now, and the card's title, which that
// catalog lacks, keeps its English text: both come from their messages.
#[test]
fn the_texts_of_the_hours_card_come_from_their_messages() {
    crate::i18n::testing::esperanto();
    let under_way = std::cell::Cell::new(0);
    each_forecast_case(&FORECAST_CASES, |name, view, _| {
        assert_eq!(view.hours_title, HOURS_TITLE, "{name}");
        assert!(view.hourly.iter().all(|c| c.time != NOW), "{name}");
        let nun = view.hourly.iter().filter(|c| c.time == "Nun").count();
        under_way.set(under_way.get() + nun);
    });
    assert!(under_way.get() > 0);
}

// For every case of the expected forecast pages in both units, with no day
// pressed, the row of days equals the expected one with no column marked,
// and it starts tomorrow at the place: in the evening, in the morning and
// after midnight alike. The bars are those of the days shown, and the card
// of the current conditions keeps today's high and low.
#[test]
fn the_row_of_days_starts_tomorrow_with_no_day_marked() {
    crate::i18n::testing::english();
    let mut firsts = 0;
    let mut todays = 0;
    each_forecast_case(&FORECAST_CASES, |name, view, expected| {
        let out = differences_in(&["daily", "daily_note"], &view, &expected, name);
        assert!(out.is_empty(), "{out:?}");
        assert!(view.daily.iter().all(|day| !day.marked), "{name}");
        let file = file_of(name);
        if let Some(first) = view.daily.first() {
            assert_eq!(first.day, short_weekday(tomorrow_of(&file)), "{name}");
            firsts += 1;
        }
        let current = view.current.as_ref().unwrap();
        let (high, low) = (&expected["current"]["high"], &expected["current"]["low"]);
        assert_eq!(to_json(&current.high), *high, "{name}");
        assert_eq!(to_json(&current.low), *low, "{name}");
        if current.high.is_some() {
            todays += 1;
        }
    });
    assert_eq!(firsts, 26, "every case but a week later has a row");
    // In the morning, after midnight and in London, the forecast has a day
    // for today, whose high and low the card keeps.
    assert_eq!(todays, 10);
}

// The bars of the row take their scale from the days shown alone: on
// Tuesday morning in Denver, a high of 40 °C today, outside the range of
// every day of the row, moves no bar, since today is not in the row; the
// card of the current conditions shows it.
#[test]
fn todays_values_take_no_part_in_the_scale_of_the_bars() {
    crate::i18n::testing::english();
    let file = file_of("denver-morning-fahrenheit");
    let mut model = sample_model();
    let before = page_of(&file, None);
    let zone = place_zone(model.time_zone.as_deref(), None);
    let now = file["input"].time("now");
    let today = date_in(now, &zone).unwrap();
    let entry = model
        .daily
        .entries
        .iter_mut()
        .find(|entry| entry.date == today)
        .unwrap();
    entry.temp_high_c = Some(40.0);
    let inputs = Inputs {
        coordinates: Some((39.74, -104.99)),
        ..inputs_of(&model, now, &zone)
    };
    let after = forecast_view(&inputs);
    let bars = |page: &ForecastView| page.daily.iter().map(|day| day.bar).collect::<Vec<_>>();
    assert_eq!(bars(&after), bars(&before));
    let high = after.current.unwrap().high.unwrap();
    assert_eq!(high, "High 104°");
}

// For each day of the row of every case of the expected forecast pages in
// both units, the page with that day pressed equals the expected page of
// the press in its hours card, its row and its pressed date: the title is
// the day's date in full, with the button back to the next 24 hours; the
// strip holds the day's hours from midnight, by the place's date, the
// first named by the weekday, and opens at the first hour of 6 AM or
// later; only the pressed day is marked. The header and the card of the
// current conditions are those of the page with no day pressed.
#[test]
fn each_day_pressed_shows_its_hours_and_is_marked() {
    crate::i18n::testing::english();
    let mut presses = 0;
    each_press(&FORECAST_CASES, |name, date, view, expected| {
        let out = differences_in(&PRESS_FIELDS, &view, &expected, name);
        assert!(out.is_empty(), "{out:?}");
        assert_eq!(view.pressed, Some(date), "{name}");
        assert_eq!(view.hours_title, long_date(date), "{name}");
        assert!(view.hours_back, "{name}");
        let marked: Vec<&str> = view
            .daily
            .iter()
            .filter(|day| day.marked)
            .map(|day| day.day.as_str())
            .collect();
        assert_eq!(marked, [short_weekday(date)], "{name}");
        if let Some(first) = view.hourly.first() {
            assert!(
                first.day_start && first.time == short_weekday(date),
                "{name}"
            );
            assert!(
                view.hourly[1..].iter().all(|column| !column.day_start),
                "{name}"
            );
            assert!(
                view.hourly.iter().all(|column| column.time != NOW),
                "{name}"
            );
        }
        let unpressed = page_of(&file_of(name.split(' ').next().unwrap()), None);
        assert_eq!(view.header, unpressed.header, "{name}");
        assert_eq!(view.current, unpressed.current, "{name}");
        presses += 1;
    });
    // Five days in the row of each case and unit, but a week later.
    assert_eq!(presses, 26 * 5);
}

// The three presses that the expected pages single out: Monday of the case
// after midnight, whose forecast ends at 5 AM, has six columns and opens
// at its left end; Saturday of the case with the gaps in its texts and
// hours has no hour, so the card has the note under Saturday's date with
// the button back; and a day with all its hours opens at 6 AM, the seventh
// column.
#[test]
fn a_pressed_day_with_few_hours_or_none_keeps_its_title_and_button() {
    crate::i18n::testing::english();
    let monday = page_of(
        &file_of("denver-after-midnight-celsius"),
        Some(date_of("2026-11-30")),
    );
    assert_eq!(monday.hourly.len(), 6);
    assert_eq!(monday.hours_open_at, 0);
    assert_eq!(monday.hours_title, "Monday, November 30");

    let saturday = page_of(
        &file_of("denver-texts-fahrenheit"),
        Some(date_of("2026-11-28")),
    );
    assert!(saturday.hourly.is_empty());
    assert_eq!(saturday.hourly_note.as_deref(), Some(NO_HOURLY));
    assert_eq!(saturday.hours_title, "Saturday, November 28");
    assert!(saturday.hours_back);
    assert_eq!(saturday.hours_open_at, 0);

    let friday = page_of(&file_of("denver-fahrenheit"), Some(date_of("2026-11-27")));
    assert_eq!(friday.hours_title, "Friday, November 27");
    assert_eq!(friday.hourly.len(), 24);
    assert_eq!(friday.hours_open_at, 6);
    assert_eq!(friday.hourly[6].time, "6 AM");
}

// A date that the row does not show is no pressed day: today, the day
// after the last day of the row, and a day long past each mark no column
// and open no text, and the page's own row drops the day, after which the
// page is the one with no day pressed, so a day that has gone by cannot
// stay pressed with no column to show it. With no forecast there is no
// row, and no day is pressed either.
#[test]
fn a_date_outside_the_row_is_no_pressed_day() {
    crate::i18n::testing::english();
    let dropped = |file: &Value, date: &str| {
        let page = page_of(file, Some(date_of(date)));
        assert!(page.daily.iter().all(|day| !day.marked), "{date}");
        assert_eq!(page.daily_text, None, "{date}");
        let (day, _) =
            PressedDay::Day(date_of(date)).step(SelectionEvent::RowComputed, &page.row());
        assert_eq!(day, PressedDay::NoDay, "{date}");
        page_of(file, day.date())
    };
    let file = file_of("denver-fahrenheit");
    let unpressed = page_of(&file, None);
    for date in ["2026-11-23", "2026-11-29", "2025-01-01"] {
        assert_eq!(dropped(&file, date), unpressed, "{date}");
    }
    let week_later = file_of("denver-week-later-fahrenheit");
    let page = dropped(&week_later, "2026-11-24");
    assert_eq!(page.pressed, None);
    assert_eq!(page.hours_title, HOURS_TITLE);

    let without = forecast_view(&Inputs {
        model: None,
        expansions: Expansions {
            pressed: Some(date_of("2026-11-24")),
            hour: None,
        },
        ..page_inputs(file["input"].time("now"))
    });
    assert_eq!(without.pressed, None);
    assert!(!without.hours_back);
}

// On the day the clocks go back in Denver, 1 November 2026, the day has 25
// hours: pressed, it shows 25 columns from midnight, the hour from 1 AM
// twice, and opens at 6 AM, the eighth column. The hours are counted by
// the place's date, so the evening hours, which are already the next day
// in UTC, are part of it.
#[test]
fn a_pressed_day_of_a_change_of_the_clock_has_its_own_number_of_hours() {
    crate::i18n::testing::english();
    let mut model = sample_model();
    let zone = place_zone(Some("America/Denver"), None);
    let hour = model.hourly.entries[0].clone();
    // Midnight of 1 November in Denver is 06:00 UTC, still on summer time.
    let start = time_of("2026-11-01T06:00:00Z");
    model.hourly.entries = (0..30)
        .map(|n| HourlyEntry {
            start: start.plus(n * 3600),
            end: start.plus((n + 1) * 3600),
            ..hour.clone()
        })
        .collect();
    let first = date_of("2026-11-01");
    let day = model.daily.entries[0].clone();
    model.daily.entries = (0..5)
        .map(|n| DailyEntry {
            date: Date::from_days(first.to_days() + n),
            start: start.plus(n * 86_400),
            end: start.plus((n + 1) * 86_400),
            ..day.clone()
        })
        .collect();
    let page = forecast_view(&Inputs {
        expansions: Expansions {
            pressed: Some(first),
            hour: None,
        },
        ..inputs_of(&model, time_of("2026-10-31T18:00:00Z"), &zone)
    });
    assert_eq!(page.pressed, Some(first));
    let times: Vec<&str> = page.hourly.iter().map(|c| c.time.as_str()).collect();
    assert_eq!(times.len(), 25, "{times:?}");
    assert_eq!(times[..4], ["Sun", "1 AM", "1 AM", "2 AM"]);
    assert_eq!(times[24], "11 PM");
    assert_eq!(page.hours_open_at, 7);
    assert_eq!(times[7], "6 AM");
}

// The title of a pressed day is its date in English: the weekday and the
// month in full and the day of the month with no leading zero.
#[test]
fn the_title_of_a_pressed_day_is_its_date_in_full() {
    crate::i18n::testing::english();
    for (date, title) in [
        ("2026-11-27", "Friday, November 27"),
        ("2026-12-02", "Wednesday, December 2"),
        ("2027-01-01", "Friday, January 1"),
        ("2028-02-29", "Tuesday, February 29"),
    ] {
        assert_eq!(long_date(date_of(date)), title);
    }
}

// With Denver's forecast in the evening, in both units, selecting each
// hour of the expected texts of an hour in turn: exactly the 24 hours of
// the strip give the card of the hour, one for each column, with that
// start, the index of its column, and the expected title and text; only
// that column is selected; every column has the expected name and
// tooltip; and apart from those fields the strip and the rest of the page
// are the expected page with no hour selected. An hour outside the strip
// gives no card and selects no column.
#[test]
fn selecting_each_hour_gives_its_card_and_selects_only_its_column() {
    crate::i18n::testing::english();
    let texts = crate::testing::read_tsv("expected/forecast/hour-text.tsv");
    for unit in ["fahrenheit", "celsius"] {
        let name = format!("denver-{unit}");
        let file = file_of(&name);
        // The recorded Denver forecast of the first provider: the rows of
        // the case `denver` that are not of the other provider, `om`.
        let rows: Vec<_> = texts
            .iter()
            .filter(|row| row["case"] == "denver" && row["source"] != "om" && row["unit"] == unit)
            .collect();
        let mut starts = vec![None; 24];
        let mut cards = 0;
        for row in &rows {
            let start = time_of(&row["start"]);
            let view = page_with(
                &file,
                Expansions {
                    pressed: None,
                    hour: Some(start),
                },
            );
            let selected: Vec<usize> = (0..view.hourly.len())
                .filter(|&i| view.hourly[i].selected)
                .collect();
            let Some(card) = &view.hour_text else {
                assert!(selected.is_empty(), "{name} {start}");
                continue;
            };
            cards += 1;
            assert_eq!(card.start, start, "{name}");
            assert_eq!(selected, [card.under], "{name} {start}");
            assert_eq!(card.title, row["title"], "{name} {start}");
            assert_eq!(card.text, row["text"], "{name} {start}");
            assert_eq!(view.hourly[card.under].name, row["name"], "{name}");
            assert_eq!(view.hourly[card.under].tooltip, row["tooltip"], "{name}");
            assert_eq!(starts[card.under].replace(start), None, "{name}");
            // `Back to now`, which closes the hour, shows with it.
            assert!(view.hours_back, "{name} {start}");
            let mut plain = view.clone();
            plain.hour_text = None;
            plain.hourly[card.under].selected = false;
            plain.hours_back = false;
            let out = whole_page_differences(&plain, &file["view"]);
            assert!(out.is_empty(), "{name} {start}: {out:?}");
        }
        assert_eq!(cards, 24, "{name}");
        // Each column's name and tooltip are those of its own hour, also on
        // the page with no hour selected.
        let view = page_of(&file, None);
        assert_eq!(view.hour_text, None);
        for (column, start) in view.hourly.iter().zip(&starts) {
            let start = start.unwrap().to_string();
            let row = rows.iter().find(|row| row["start"] == start).unwrap();
            assert!(!column.selected, "{name}");
            assert_eq!(column.name, row["name"], "{name} {start}");
            assert_eq!(column.tooltip, row["tooltip"], "{name} {start}");
        }
    }
}

// For each day of the row of every case of the expected forecast pages in
// both units, the whole page with that day pressed, written out as plain
// data, equals the expected page of the press field by field, with no
// field left out.
#[test]
fn every_pressed_page_matches_its_expected_page_field_by_field() {
    crate::i18n::testing::english();
    let mut all = Vec::new();
    each_press(&FORECAST_CASES, |name, _, view, expected| {
        let out = whole_page_differences(&view, &expected);
        all.extend(out.into_iter().map(|line| format!("{name}: {line}")));
    });
    assert!(all.is_empty(), "{}", all.join("\n"));
}
