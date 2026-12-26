//! The texts of values and times: temperatures, wind, percents, snow
//! amounts, compass points, clock times and dates, in the language in use
//! and the user's units, and the time zone that the times are taken in.
//! The popup, the panel's tooltip, the hour texts and the settings all
//! write them, so they live apart from any one view.

use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{TimeZone, TimeZoneDatabase};

use crate::i18n::fl;
use crate::time::{Date, Time};
use crate::units::{Unit, snow_text, temperature_text, whole, wind_text};

/// The mark between the whole part and the decimals of an amount of snow.
/// Only snow amounts take it: coordinates keep the point everywhere, since
/// they are typed and read back in that form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecimalMark {
    /// `0.6 in`.
    #[default]
    Point,
    /// `0,6 in`.
    Comma,
}

impl DecimalMark {
    /// `text`, an amount written with a point, with this mark in place of
    /// the point. Only the first point is replaced, since an amount has one
    /// and a unit text after it may hold another.
    pub fn put_in(self, text: String) -> String {
        match self {
            DecimalMark::Point => text,
            DecimalMark::Comma => text.replacen('.', ",", 1),
        }
    }
}

/// The clock that a time of day is written on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// `11 PM`, `5:30 PM`.
    #[default]
    Twelve,
    /// `23:00`, `17:30`.
    TwentyFour,
}

/// A time of an alert in `zone`, always with its date, such as `Tue Nov 24,
/// 11 PM` or `Tue Nov 24, 23:00`: an alert can span several days or have
/// started days ago, so the clock alone would be ambiguous.
pub fn alert_time(time: Time, zone: &TimeZone, on: Clock) -> String {
    let Some(date) = date_in(time, zone) else {
        // A time this far from the present cannot come from an alert.
        return fl!("unit-absent");
    };
    fl!(
        "alert-time",
        weekday = short_weekday(date),
        month = short_month(date),
        day = date.day.to_string(),
        time = time_on(time, zone, on)
    )
}

/// A time of day in `zone` on the clock `on`, with its seconds dropped:
/// `6:54 AM` or `06:54`.
pub fn time_on(time: Time, zone: &TimeZone, on: Clock) -> String {
    match on {
        Clock::Twelve => clock(time, zone),
        Clock::TwentyFour => clock_24(time, zone),
    }
}

/// A time on the 24-hour clock in `zone`, the hour and the minute in two
/// digits each: `23:00`, `07:42`.
fn clock_24(time: Time, zone: &TimeZone) -> String {
    let Some(local) = local_time(time, zone) else {
        return fl!("unit-absent");
    };
    crate::time::twenty_four_hour(local.hour(), local.minute())
}

/// The date and time on the clocks of `zone` at `time`. A time too far
/// from the present for the time library has none.
pub fn local_time(time: Time, zone: &TimeZone) -> Option<DateTime> {
    let instant = Timestamp::from_second(time.unix()).ok()?;
    Some(zone.to_datetime(instant))
}

/// The short weekday name of `date` in the language in use, such as `Mon`,
/// chosen from the date and not from the English name.
pub fn short_weekday(date: Date) -> String {
    match date.weekday_from_monday() {
        0 => fl!("date-weekday-short-mon"),
        1 => fl!("date-weekday-short-tue"),
        2 => fl!("date-weekday-short-wed"),
        3 => fl!("date-weekday-short-thu"),
        4 => fl!("date-weekday-short-fri"),
        5 => fl!("date-weekday-short-sat"),
        _ => fl!("date-weekday-short-sun"),
    }
}

/// The short month name of `date` in the language in use, such as `Nov`.
pub fn short_month(date: Date) -> String {
    match date.month {
        1 => fl!("date-month-short-jan"),
        2 => fl!("date-month-short-feb"),
        3 => fl!("date-month-short-mar"),
        4 => fl!("date-month-short-apr"),
        5 => fl!("date-month-short-may"),
        6 => fl!("date-month-short-jun"),
        7 => fl!("date-month-short-jul"),
        8 => fl!("date-month-short-aug"),
        9 => fl!("date-month-short-sep"),
        10 => fl!("date-month-short-oct"),
        11 => fl!("date-month-short-nov"),
        _ => fl!("date-month-short-dec"),
    }
}

/// The calendar date of `time` in `zone`. A time too far from the present
/// for the zone database has none.
pub fn date_in(time: Time, zone: &TimeZone) -> Option<Date> {
    let date = local_time(time, zone)?.date();
    Some(Date {
        year: i64::from(date.year()),
        month: date.month().unsigned_abs().into(),
        day: date.day().unsigned_abs().into(),
    })
}

/// A temperature in °C in the user's unit without the unit's letter, for
/// the places where the unit is plain from the large temperature: `22°`,
/// `-3°`, or `--°` when the forecast has none.
pub fn degrees(celsius: Option<f64>, unit: Unit) -> String {
    match celsius {
        Some(celsius) => fl!("unit-degrees", n = whole(shown_degrees(celsius, unit))),
        None => fl!("unit-degrees-absent"),
    }
}

/// A temperature in °C as a number in the user's unit.
fn shown_degrees(celsius: f64, unit: Unit) -> f64 {
    match unit {
        Unit::Celsius => celsius,
        Unit::Fahrenheit => crate::units::c_to_f(celsius),
    }
}

/// The value of the wind's tile: the compass point and a space when the
/// direction is known, then the speed, as `NNE 24 mph`; `--` with no
/// speed, since a direction alone says little.
pub fn wind_value(speed_kmh: Option<f64>, direction: Option<f64>, unit: Unit) -> String {
    match (speed_kmh, direction) {
        (None, _) => fl!("unit-absent"),
        (Some(speed), Some(direction)) => fl!(
            "popup-wind-value",
            direction = compass(direction),
            speed = wind_text(speed, unit)
        ),
        (Some(speed), None) => wind_text(speed, unit),
    }
}

/// A whole percent as a tile shows it, `88%`, or `--` when unknown.
pub fn percent_value(value: Option<f64>) -> String {
    value.map_or_else(|| fl!("unit-absent"), percent)
}

/// The chance of precipitation in the hours and the days ahead: `90%`, or
/// no text for a chance that rounds to 0 or is unknown, so that a dry row
/// stays calm.
pub fn chance(value: Option<f64>) -> Option<String> {
    value.filter(|value| whole(*value) != "0").map(percent)
}

/// An amount of snow in mm as a tile shows it, in the user's unit with the
/// user's decimal mark: `0.6 in`, `1,5 cm`, or `--` when unknown. No snow
/// is `0.0 in`, so that the tile says that none is expected.
pub fn snow_value(mm: Option<f64>, unit: Unit, mark: DecimalMark) -> String {
    let Some(mm) = mm else {
        return fl!("unit-absent");
    };
    mark.put_in(snow_text(mm, unit))
}

/// A temperature in °C in the user's unit, or `--°F` (`--°C`) when the
/// forecast has none.
pub fn temperature(celsius: Option<f64>, unit: Unit) -> String {
    match (celsius, unit) {
        (Some(celsius), unit) => temperature_text(celsius, unit),
        (None, Unit::Celsius) => fl!("unit-temp-absent-c"),
        (None, Unit::Fahrenheit) => fl!("unit-temp-absent-f"),
    }
}

/// The number of the compass point nearest to a direction in degrees, 0
/// for north up to 15 for north-northwest, clockwise. Each point covers
/// 22.5°, centred on its own direction, so north runs from 348.75° up to
/// but not including 11.25°. Any angle works, negative or past a full turn.
pub fn compass_point(degrees: f64) -> usize {
    let turned = degrees.rem_euclid(360.0);
    ((turned + 11.25) / 22.5).floor() as usize % 16
}

/// The short name of the compass point nearest to a direction in degrees,
/// such as `NNE`, in the language in use.
pub fn compass(degrees: f64) -> String {
    match compass_point(degrees) {
        0 => fl!("compass-n"),
        1 => fl!("compass-nne"),
        2 => fl!("compass-ne"),
        3 => fl!("compass-ene"),
        4 => fl!("compass-e"),
        5 => fl!("compass-ese"),
        6 => fl!("compass-se"),
        7 => fl!("compass-sse"),
        8 => fl!("compass-s"),
        9 => fl!("compass-ssw"),
        10 => fl!("compass-sw"),
        11 => fl!("compass-wsw"),
        12 => fl!("compass-w"),
        13 => fl!("compass-wnw"),
        14 => fl!("compass-nw"),
        _ => fl!("compass-nnw"),
    }
}

/// A whole percent, rounded half away from zero: `64%`, and `0%` with no
/// sign for a small negative value.
pub fn percent(value: f64) -> String {
    fl!("unit-percent", n = whole(value))
}

/// A time on the 12-hour clock in `zone`: `6 PM` on the hour, `6:10 PM`
/// otherwise, `12 AM` at midnight and `12 PM` at noon.
pub fn clock(time: Time, zone: &TimeZone) -> String {
    // A time this far from the present cannot come from a forecast; the
    // mark of an unknown value says so instead of a wrong hour.
    let Some(local) = local_time(time, zone) else {
        return fl!("unit-absent");
    };
    crate::time::twelve_hour(local.hour(), local.minute())
}

/// The zone database, built into the binary: a lookup reads no file and
/// gives the same answer on every machine.
pub static ZONES: LazyLock<TimeZoneDatabase> = LazyLock::new(TimeZoneDatabase::bundled);

/// The zone to show the place's times in: the forecast's zone when the
/// database knows it, else the system's zone when the database knows it,
/// else UTC. Both names are passed in, so that the choice depends on
/// nothing else; the applet reads the system's zone once, at start.
pub fn place_zone(model_zone: Option<&str>, system_zone: Option<&str>) -> TimeZone {
    model_zone
        .and_then(known_zone)
        .or_else(|| system_zone.and_then(known_zone))
        .unwrap_or(TimeZone::UTC)
}

/// The zone of this name, when the database has it. The database answers a
/// placeholder zone for the name `Etc/Unknown`, which is no real place.
fn known_zone(name: &str) -> Option<TimeZone> {
    ZONES.get(name).ok().filter(|zone| !zone.is_unknown())
}

/// The name of the system's time zone, as the system is set now: from the
/// `TZ` variable or the zone that `/etc/localtime` names. It reads the
/// environment and the disk, so the applet calls it once, at start. When
/// the zone cannot be read, or has no name, it gives instead the line for
/// the log.
pub fn system_zone_name() -> Result<String, String> {
    zone_name_of(TimeZone::try_system())
}

/// The name of the zone that a read of the system's zone gave, or the log
/// line of a read that cannot be used. Times then go to UTC without a
/// word, so the line tells a zone that was not found from a wrong zone of
/// the forecast. A name that the database does not know gives no line:
/// the read worked, and the choice of the zone passes over it.
pub fn zone_name_of<E: std::fmt::Display>(read: Result<TimeZone, E>) -> Result<String, String> {
    let detail = match read {
        Ok(zone) => match zone.iana_name() {
            Some(name) => return Ok(name.to_owned()),
            None => "no name".to_owned(),
        },
        // The error may hold a line break or a path of any length; the
        // log line keeps one line of it.
        Err(error) => crate::http::log_detail(&error.to_string(), &[]),
    };
    Err(format!(
        "time zone: system zone not read ({detail}); times without a zone of the place are in UTC"
    ))
}
