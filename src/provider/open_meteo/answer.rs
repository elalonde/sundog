//! The check that an Open-Meteo body reads as a forecast, and the reading
//! of its values.
//!
//! A body is used only when its frame holds: the offset and the time zone,
//! the current conditions with each value asked for, and the hourly and
//! daily lists with their times one step apart and every list as long as
//! its times. A single value inside that frame may still be missing or of
//! another type; it is then absent from the model, and the rest of the
//! body is used.

use super::model::HOUR_SECONDS;
use super::request::{CURRENT, DAILY, HOURLY};
use crate::time::{Date, OffsetTime, parse_iso};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The largest UTC offset that a body may give, 18 hours either way.
const MAX_OFFSET_SECONDS: i64 = 18 * HOUR_SECONDS;

/// A body that reads as a forecast.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// The one UTC offset of every local time of the body.
    pub offset_seconds: i64,
    /// The IANA time zone of the place, such as `America/Denver`.
    pub time_zone: String,
    pub current: Current,
    /// One row for each hour, from its start.
    pub hourly: Table<OffsetTime>,
    /// One row for each local date.
    pub daily: Table<Date>,
}

/// The current conditions: their time and their values by name.
#[derive(Clone, Debug, PartialEq)]
pub struct Current {
    pub time: OffsetTime,
    values: BTreeMap<&'static str, Value>,
}

impl Current {
    fn value(&self, name: &str) -> &Value {
        self.values.get(name).unwrap_or(&Value::Null)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        number(self.value(name))
    }

    pub fn integer(&self, name: &str) -> Option<i64> {
        integer(self.value(name))
    }

    pub fn is_day(&self) -> Option<bool> {
        is_day(self.value("is_day"))
    }
}

/// Rows of values, each row at one of `times`, each column a list of the
/// same length.
#[derive(Clone, Debug, PartialEq)]
pub struct Table<T> {
    pub times: Vec<T>,
    columns: BTreeMap<&'static str, Vec<Value>>,
}

impl<T> Table<T> {
    fn value(&self, name: &str, row: usize) -> &Value {
        self.columns
            .get(name)
            .and_then(|column| column.get(row))
            .unwrap_or(&Value::Null)
    }

    pub fn number(&self, name: &str, row: usize) -> Option<f64> {
        number(self.value(name, row))
    }

    pub fn integer(&self, name: &str, row: usize) -> Option<i64> {
        integer(self.value(name, row))
    }

    pub fn is_day(&self, row: usize) -> Option<bool> {
        is_day(self.value("is_day", row))
    }
}

/// A value as a number: a JSON number, and nothing else. A number written
/// as a text, such as `"6.7"`, is another type and absent.
fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

/// A value as an integer: a JSON number whose value is whole, however it
/// is written, so that `3.0` is 3 while `2.5` is absent.
fn integer(value: &Value) -> Option<i64> {
    if let Some(whole) = value.as_i64() {
        return Some(whole);
    }
    let number = value.as_f64()?;
    // Below 2^53 every whole floating-point number is exact, so the
    // conversion to an integer loses nothing.
    (number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0).then_some(number as i64)
}

/// The day flag: 1 is day, 0 is night, and any other value, `true` among
/// them, is absent.
fn is_day(value: &Value) -> Option<bool> {
    match integer(value)? {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Reads a body as a forecast, or says why it does not read. The reason
/// goes into the data error of the request and from there into the log
/// line of the failed round, cut to one line of 200 characters, so it
/// names a field or a check and quotes no text of the body but a time
/// that does not read.
pub fn read(body: &[u8]) -> Result<Body, String> {
    let value: Value = serde_json::from_slice(body).map_err(|_| "not JSON".to_owned())?;
    let root = value.as_object().ok_or("not a JSON object")?;
    if root.get("error") == Some(&Value::Bool(true)) {
        return Err("an error answer".to_owned());
    }
    let offset_seconds = root
        .get("utc_offset_seconds")
        .and_then(integer)
        .filter(|offset| offset.abs() <= MAX_OFFSET_SECONDS)
        .ok_or("no utc_offset_seconds of 18 hours or less")?;
    let time_zone = root
        .get("timezone")
        .and_then(Value::as_str)
        .ok_or("no timezone")?
        .to_owned();

    let current = object(root, "current")?;
    let time = text(current, "current", "time")?;
    let current = Current {
        time: local_time(time, offset_seconds).ok_or_else(|| format!("current.time {time}"))?,
        values: CURRENT
            .iter()
            .map(|name| {
                let value = current
                    .get(*name)
                    .ok_or_else(|| format!("no current.{name}"))?;
                Ok((*name, value.clone()))
            })
            .collect::<Result<_, String>>()?,
    };

    let hourly = object(root, "hourly")?;
    let times = time_list(hourly, "hourly", |text| local_time(text, offset_seconds))?;
    for pair in times.windows(2) {
        if pair[1].time.seconds_since(pair[0].time) != HOUR_SECONDS {
            return Err("hourly.time is not one hour apart".to_owned());
        }
    }
    let hourly = Table {
        columns: columns(hourly, "hourly", &HOURLY, times.len())?,
        times,
    };

    let daily = object(root, "daily")?;
    let times = time_list(daily, "daily", local_date)?;
    for pair in times.windows(2) {
        if pair[1].to_days() - pair[0].to_days() != 1 {
            return Err("daily.time is not one day apart".to_owned());
        }
    }
    let daily = Table {
        columns: columns(daily, "daily", &DAILY, times.len())?,
        times,
    };

    Ok(Body {
        offset_seconds,
        time_zone,
        current,
        hourly,
        daily,
    })
}

fn object<'a>(
    parent: &'a Map<String, Value>,
    name: &str,
) -> Result<&'a Map<String, Value>, String> {
    parent
        .get(name)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("no object {name}"))
}

fn text<'a>(parent: &'a Map<String, Value>, path: &str, name: &str) -> Result<&'a str, String> {
    parent
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no text {path}.{name}"))
}

/// The non-empty list `time` of a group, each entry read by `read`.
fn time_list<T>(
    group: &Map<String, Value>,
    path: &str,
    read: impl Fn(&str) -> Option<T>,
) -> Result<Vec<T>, String> {
    let list = group
        .get("time")
        .and_then(Value::as_array)
        .filter(|list| !list.is_empty())
        .ok_or_else(|| format!("no list {path}.time"))?;
    list.iter()
        .map(|entry| {
            entry
                .as_str()
                .and_then(&read)
                .ok_or_else(|| format!("{path}.time {entry}"))
        })
        .collect()
}

/// The list of each named value of a group, each as long as its times.
fn columns(
    group: &Map<String, Value>,
    path: &str,
    names: &[&'static str],
    rows: usize,
) -> Result<BTreeMap<&'static str, Vec<Value>>, String> {
    names
        .iter()
        .map(|name| {
            let column = group
                .get(*name)
                .and_then(Value::as_array)
                .filter(|column| column.len() == rows)
                .ok_or_else(|| format!("no list {path}.{name} as long as its times"))?;
            Ok((*name, column.clone()))
        })
        .collect()
}

/// A local date `YYYY-MM-DD`, exactly that form, of a real day. The date
/// is read as the start of that day in UTC, which checks its digits and
/// its range, and the UTC date of that moment is the date itself.
fn local_date(text: &str) -> Option<Date> {
    if text.len() != 10 {
        return None;
    }
    Some(parse_iso(&format!("{text}T00:00:00Z"))?.local_date())
}

/// A local time `YYYY-MM-DDTHH:MM`, exactly that form, with no seconds and
/// no offset. Its instant is the local time minus the one offset of the
/// body, never a time read from the rules of the time zone: the service
/// keeps one offset for the whole body, also across a change of summer
/// time, so the instants stay one hour apart.
fn local_time(text: &str, offset_seconds: i64) -> Option<OffsetTime> {
    if text.len() != 16 {
        return None;
    }
    // Read as if it were UTC, the text gives the moment that is its local
    // time in UTC; the offset then moves it to the true instant.
    let as_utc = parse_iso(&format!("{text}:00Z"))?.time;
    Some(OffsetTime {
        time: as_utc.plus(-offset_seconds),
        offset_seconds,
    })
}
