//! The forecast model made from one Open-Meteo answer: the current
//! conditions, the hours, the days and the periods of day and night.
//!
//! Every local time of the answer is read with the one UTC offset that the
//! answer gives, so each value keeps the place in time where the service
//! put it. Snow comes in cm of fresh snow and is held in mm, as the model
//! holds every snow depth.

use super::answer::{Body, Table};
use super::periods::periods;
use super::wmo;
use crate::provider::{Answer, Current, Daily, DailyEntry, Forecast, HourlyEntry, Series, Source};
use crate::time::{OffsetTime, Time};

/// The length of one row of the hourly list, in seconds.
pub const HOUR_SECONDS: i64 = 3600;

/// The model of `body` at `now`. The service names no town, no station and
/// no time at which it made the forecast, and gives no words for a day or
/// a period: those parts stay absent, and the time of the forecast is that
/// of the fetch.
pub fn model(body: &Body, answer: &Answer, now: Time) -> Forecast {
    let day_flags = day_flags(&body.hourly);
    let hourly: Vec<HourlyEntry> = (0..body.hourly.times.len())
        .filter(|&row| body.hourly.times[row].time.plus(HOUR_SECONDS) > now)
        .map(|row| hourly_entry(&body.hourly, row, day_flags[row]))
        .collect();
    let holding_now = hourly.iter().find(|e| e.start <= now && now < e.end);
    Forecast {
        now,
        time_zone: Some(body.time_zone.clone()),
        nearby: None,
        current: Some(current(body, answer, holding_now)),
        hourly: Series {
            issued_at: Some(answer.fetched_at),
            fetched_at: answer.fetched_at,
            fresh_until: answer.fresh_until,
            entries: hourly,
        },
        daily: Daily {
            issued_at: Some(answer.fetched_at),
            fetched_at: answer.fetched_at,
            fresh_until: answer.fresh_until,
            entries: daily_entries(body, now),
            periods: periods(&body.hourly, &day_flags, body.offset_seconds, now),
        },
    }
}

/// Whether each hourly row is of the day. A row with no usable flag takes
/// that of the nearest row before it that has one, else of the nearest
/// after it, else counts as day. Every row has a flag in the end, so that
/// every hour shows a day or a night icon and belongs to one period; the
/// rows that ended before now count too.
pub fn day_flags(hourly: &Table<OffsetTime>) -> Vec<bool> {
    let flags: Vec<Option<bool>> = (0..hourly.times.len())
        .map(|row| hourly.is_day(row))
        .collect();
    let mut last = flags.iter().flatten().next().copied().unwrap_or(true);
    flags
        .into_iter()
        .map(|flag| {
            if let Some(flag) = flag {
                last = flag;
            }
            last
        })
        .collect()
}

/// The amount of snow in mm from the service's cm.
fn snow_mm(cm: Option<f64>) -> Option<f64> {
    cm.map(|cm| cm * 10.0)
}

/// The hour that starts at the time of `row`.
///
/// The service works out the chance of rain, the snow and the gusts of a
/// row over the hour before its time; the row is still taken as the hour
/// after it, as the hours are shown, so that the hour that holds now gives
/// the chance of now.
fn hourly_entry(hourly: &Table<OffsetTime>, row: usize, is_day: bool) -> HourlyEntry {
    let start = hourly.times[row].time;
    let number = |name| hourly.number(name, row);
    let (condition, condition_text) = wmo::of_hour(&wmo::Hour::of_row(hourly, row));
    HourlyEntry {
        start,
        end: start.plus(HOUR_SECONDS),
        is_day,
        condition,
        condition_text: condition_text.clone(),
        temperature_c: number("temperature_2m"),
        feels_like_c: number("apparent_temperature"),
        wind_speed_kmh: number("wind_speed_10m"),
        wind_direction_deg: number("wind_direction_10m"),
        wind_gust_kmh: number("wind_gusts_10m"),
        humidity_pct: number("relative_humidity_2m"),
        precip_chance_pct: number("precipitation_probability"),
        snow_mm: snow_mm(number("snowfall")),
        dew_point_c: number("dew_point_2m"),
        // Already in mm of water, unlike the snowfall, which comes in cm of
        // snow.
        precip_mm: number("precipitation"),
        // The same words serve both as the words of the condition and as
        // the words of the hour.
        short_text: condition_text,
    }
}

/// The current conditions: the service's values for the quarter hour that
/// held the request. They are always a forecast, as the service has no
/// stations. It gives no chance of rain and no snow for them, so those
/// come from the hour that holds now, and are absent without one. That
/// hour also says whether rain and snow fall together.
fn current(body: &Body, answer: &Answer, holding_now: Option<&HourlyEntry>) -> Current {
    let values = &body.current;
    let (condition, condition_text) = wmo::of_now(
        values.integer("weather_code"),
        holding_now.map(|hour| hour.condition),
    );
    Current {
        source: Source::Forecast,
        station: None,
        time: values.time.time,
        fetched_at: answer.fetched_at,
        fresh_until: answer.fresh_until,
        is_day: values
            .is_day()
            .or(holding_now.map(|hour| hour.is_day))
            .unwrap_or(true),
        condition,
        condition_text,
        temperature_c: values.number("temperature_2m"),
        feels_like_c: values.number("apparent_temperature"),
        wind_speed_kmh: values.number("wind_speed_10m"),
        wind_direction_deg: values.number("wind_direction_10m"),
        wind_gust_kmh: values.number("wind_gusts_10m"),
        humidity_pct: values.number("relative_humidity_2m"),
        precip_chance_pct: holding_now.and_then(|hour| hour.precip_chance_pct),
        snow_mm: holding_now.and_then(|hour| hour.snow_mm),
    }
}

/// One entry for each local date of the daily list, from its midnight to
/// the next, kept until that next midnight has passed. The condition is
/// the service's code for the day, its most severe weather, except that a
/// day whose hours hold both rain and snow shows both. Those amounts, the
/// feels-like range and the humidity come from the hours of that date,
/// those before now among them, so that a day of morning rain and evening
/// snow keeps its icon through the afternoon. The service gives no
/// direction of the wind for a day.
fn daily_entries(body: &Body, now: Time) -> Vec<DailyEntry> {
    let daily = &body.daily;
    let hourly = &body.hourly;
    (0..daily.times.len())
        .filter_map(|row| {
            let date = daily.times[row];
            let start = date.start_at_offset(body.offset_seconds);
            let end = start.plus(24 * HOUR_SECONDS);
            if end <= now {
                return None;
            }
            let hours: Vec<usize> = (0..hourly.times.len())
                .filter(|&hour| hourly.times[hour].local_date() == date)
                .collect();
            let of_hours = |name| -> Vec<f64> {
                hours
                    .iter()
                    .filter_map(|&hour| hourly.number(name, hour))
                    .collect()
            };
            let feels_like = of_hours("apparent_temperature");
            let humidity = of_hours("relative_humidity_2m");
            let number = |name| daily.number(name, row);
            let (condition, condition_text) = wmo::of_hours(
                daily.integer("weather_code", row),
                hours.iter().map(|&hour| wmo::Hour::of_row(hourly, hour)),
            );
            Some(DailyEntry {
                date,
                start,
                end,
                condition,
                condition_text,
                temp_high_c: number("temperature_2m_max"),
                temp_low_c: number("temperature_2m_min"),
                feels_like_high_c: feels_like.iter().copied().reduce(f64::max),
                feels_like_low_c: feels_like.iter().copied().reduce(f64::min),
                wind_speed_kmh: number("wind_speed_10m_max"),
                wind_direction_deg: None,
                wind_gust_kmh: number("wind_gusts_10m_max"),
                humidity_pct: (!humidity.is_empty())
                    .then(|| humidity.iter().sum::<f64>() / humidity.len() as f64),
                precip_chance_pct: number("precipitation_probability_max"),
                snow_mm: snow_mm(number("snowfall_sum")),
                day_text: None,
                night_text: None,
                night_name: None,
            })
        })
        .collect()
}
