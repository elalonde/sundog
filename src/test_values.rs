//! Readers of the values in the expected files of the tests. A file that
//! does not hold what a test reads from it fails that test with the key and
//! the value found there, on the line of the test that reads it.

use crate::provider::{Area, ProviderError};
use crate::time::{Date, Time};
use serde_json::Value;

/// The values of an object of an expected file, by their keys. Each reader
/// panics when the value is missing or of another kind. A value that a file
/// may leave out is read with `as_str` and the like instead.
pub trait Fields {
    fn text(&self, key: &str) -> &str;
    fn number(&self, key: &str) -> f64;
    fn whole(&self, key: &str) -> u64;
    fn flag(&self, key: &str) -> bool;
    fn list(&self, key: &str) -> &Vec<Value>;
    /// The entries of a list that holds only texts.
    fn texts(&self, key: &str) -> Vec<&str>;
    /// A moment written as `time_of` reads it.
    fn time(&self, key: &str) -> Time;
}

impl Fields for Value {
    #[track_caller]
    fn text(&self, key: &str) -> &str {
        let found = &self[key];
        match found.as_str() {
            Some(text) => text,
            None => panic!("{key:?} is {found}, not a text"),
        }
    }

    #[track_caller]
    fn number(&self, key: &str) -> f64 {
        let found = &self[key];
        match found.as_f64() {
            Some(number) => number,
            None => panic!("{key:?} is {found}, not a number"),
        }
    }

    #[track_caller]
    fn whole(&self, key: &str) -> u64 {
        let found = &self[key];
        match found.as_u64() {
            Some(number) => number,
            None => panic!("{key:?} is {found}, not a whole number of 0 or more"),
        }
    }

    #[track_caller]
    fn flag(&self, key: &str) -> bool {
        let found = &self[key];
        match found.as_bool() {
            Some(flag) => flag,
            None => panic!("{key:?} is {found}, not true or false"),
        }
    }

    #[track_caller]
    fn list(&self, key: &str) -> &Vec<Value> {
        let found = &self[key];
        match found.as_array() {
            Some(list) => list,
            None => panic!("{key:?} is {found}, not a list"),
        }
    }

    #[track_caller]
    fn texts(&self, key: &str) -> Vec<&str> {
        let found = self.list(key);
        match found.iter().map(Value::as_str).collect() {
            Some(texts) => texts,
            None => panic!("{key:?} is {}, not a list of texts", self[key]),
        }
    }

    #[track_caller]
    fn time(&self, key: &str) -> Time {
        let text = self.text(key);
        match parse_time(text) {
            Ok(time) => time,
            Err(error) => panic!("{key:?} is {text:?}, not a time: {error}"),
        }
    }
}

/// The moment written as `2026-12-01T01:56:24Z`.
#[track_caller]
pub fn time_of(text: &str) -> Time {
    match parse_time(text) {
        Ok(time) => time,
        Err(error) => panic!("{text:?} is not a time: {error}"),
    }
}

fn parse_time(text: &str) -> Result<Time, jiff::Error> {
    let instant = text.parse::<jiff::Timestamp>()?;
    Ok(Time::from_unix(instant.as_second()))
}

/// The date written as `2026-12-01`.
#[track_caller]
pub fn date_of(text: &str) -> Date {
    let parts: Vec<u32> = text.split('-').flat_map(str::parse).collect();
    let [year, month, day] = parts[..] else {
        panic!("{text:?} is not a date");
    };
    Date {
        year: i64::from(year),
        month,
        day,
    }
}

/// Where a place stands to the area of the provider with alerts; `Unknown`
/// is a place whose area is not known yet. Any other text fails the test,
/// so that a misspelt area in an expected file cannot pass as `Unknown`.
#[track_caller]
pub fn area(text: &str) -> Area {
    match text {
        "Inside" => Area::Inside,
        "Outside" => Area::Outside,
        "Unknown" => Area::Unknown,
        _ => panic!("{text:?} is not an area"),
    }
}

/// The error of the last round that an expected file gives, or none where
/// the file has `null`.
#[track_caller]
pub fn error_of(value: &Value) -> Option<ProviderError> {
    if value.is_null() {
        return None;
    }
    Some(match value.text("kind") {
        "network" => ProviderError::Network,
        "service" => ProviderError::Service {
            status: value.whole("status") as u16,
            wait_seconds: None,
        },
        "not_covered" => ProviderError::NotCovered { wait_seconds: 0 },
        "data" => ProviderError::Data("unreadable".to_owned()),
        other => panic!("unknown error kind {other:?}"),
    })
}
