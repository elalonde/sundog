//! The periods of day and night, made from the hourly rows.
//!
//! The service has calendar days and no named half-days. The line of the
//! next period in the panel's tooltip reads named periods, such as
//! `Tonight` or `Friday`, so they are made here: the rows are cut where
//! the day flag changes, a run of day rows being the hours from sunrise to
//! sunset and a run of night rows the hours from sunset to the next
//! sunrise. Each run is named with the names that NWS gives its periods.

use super::answer::Table;
use super::model::HOUR_SECONDS;
use super::wmo;
use crate::provider::{ForecastPeriod, PeriodName};
use crate::time::{Date, OffsetTime, Time};
use std::collections::BTreeMap;

/// One run of rows with the same day flag, `first..=last`.
struct Run {
    first: usize,
    last: usize,
    is_day: bool,
}

/// The periods of the hourly rows whose end is after now, each with the
/// day flag of its rows from `day_flags`. A run that the list cuts at its
/// first or last row is a period all the same, of the rows there are.
pub fn periods(
    hourly: &Table<OffsetTime>,
    day_flags: &[bool],
    offset_seconds: i64,
    now: Time,
) -> Vec<ForecastPeriod> {
    let today = OffsetTime {
        time: now,
        offset_seconds,
    }
    .local_date();
    let midnight = today.start_at_offset(offset_seconds);

    let mut periods = Vec::new();
    // The name and the date of the day period before the run, for the
    // night after it.
    let mut day_before: Option<(String, Date)> = None;
    let tonight = || ("Tonight".to_owned(), PeriodName::Tonight);
    for run in runs(day_flags) {
        let first = hourly.times[run.first];
        let date = first.local_date();
        // The model keeps the English name, and the way it was made lets
        // the view name the period in the language in use.
        let (name, made_name) = if run.is_day {
            let named = if date == today {
                ("Today".to_owned(), PeriodName::Today)
            } else {
                (date.weekday_name().to_owned(), PeriodName::Day(date))
            };
            day_before = Some((named.0.clone(), date));
            named
        } else if first.time <= midnight {
            // The night that holds the midnight at which today began, which
            // NWS calls the overnight once that midnight has passed. A night
            // that the list starts at today's midnight is that night too.
            ("Overnight".to_owned(), PeriodName::Overnight)
        } else {
            match &day_before {
                None => tonight(),
                Some((day, _)) if day == "Today" => tonight(),
                _ if date == today => tonight(),
                Some((day, day_date)) => (format!("{day} Night"), PeriodName::Night(*day_date)),
            }
        };
        // A run that has ended is dropped only after it is named, since the
        // name of a day is what the night after it is called by.
        let start = first.time;
        let end = hourly.times[run.last].time.plus(HOUR_SECONDS);
        if end <= now {
            continue;
        }
        let rows = run.first..=run.last;
        let temperatures = rows
            .clone()
            .filter_map(|row| hourly.number("temperature_2m", row));
        // A day shows its highest temperature, a night its lowest. The
        // service's daily minimum is not used for a night: it is often the
        // morning's, before the day, and not the night's.
        let temperature_c = if run.is_day {
            temperatures.reduce(f64::max)
        } else {
            temperatures.reduce(f64::min)
        };
        // Every row of the run counts, those that ended before now too, so
        // that a day of morning rain and evening snow keeps its icon
        // through the afternoon.
        let (condition, condition_text) = wmo::of_hours(
            most_common_code(hourly, rows.clone()),
            rows.clone().map(|row| wmo::Hour::of_row(hourly, row)),
        );
        periods.push(ForecastPeriod {
            name: Some(name),
            made_name: Some(made_name),
            start,
            end,
            is_day: run.is_day,
            condition,
            condition_text,
            short_text: None,
            temperature_c,
            precip_chance_pct: rows
                .filter_map(|row| hourly.number("precipitation_probability", row))
                .reduce(f64::max),
        });
    }
    periods
}

/// The runs of rows with the same day flag, in order.
fn runs(day_flags: &[bool]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (row, &is_day) in day_flags.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.is_day == is_day => run.last = row,
            _ => runs.push(Run {
                first: row,
                last: row,
                is_day,
            }),
        }
    }
    runs
}

/// The weather code that most rows of the run have, the highest of those
/// on a tie. The daily code is not used for a period: it is the most
/// severe weather of the whole calendar day. Rows with no code do not
/// count, and a run with none has no code.
fn most_common_code(hourly: &Table<OffsetTime>, rows: impl Iterator<Item = usize>) -> Option<i64> {
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for code in rows.filter_map(|row| hourly.integer("weather_code", row)) {
        *counts.entry(code).or_default() += 1;
    }
    // The map runs from the lowest code up, and `max_by_key` keeps the last
    // of equal counts, so the highest code wins a tie.
    counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(code, _)| code)
}
