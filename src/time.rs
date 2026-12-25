//! Instants in UTC and the three written forms of time that weather answers
//! use: ISO 8601 date-times with an offset, ISO 8601 durations, and the date
//! form of HTTP headers. The module also writes the times of day on either
//! clock and the names of the weekdays and months in the language in use.
//!
//! The forecast needs only whole seconds, a few comparisons and the local
//! date of a time in its own offset, so this small module does the calendar
//! work itself instead of bringing in a date library. Only the blink of the
//! alert mark reads the clock in milliseconds, through `now_millis`.

use std::fmt;

use crate::i18n::fl;

/// A time of day on the 12-hour clock, from the hour of the day (0 to 23)
/// and the minute: `6 PM` on the hour, `6:10 PM` otherwise, `12 AM` at
/// midnight and `12 PM` at noon. Every language writes `AM` and `PM` as
/// English does; its message only places the numbers, which are written
/// here.
pub fn twelve_hour(hour: i8, minute: i8) -> String {
    let on_clock = match hour % 12 {
        0 => 12,
        other => other,
    }
    .to_string();
    match (hour < 12, minute) {
        (true, 0) => fl!("date-time-am", hour = on_clock),
        (false, 0) => fl!("date-time-pm", hour = on_clock),
        (true, _) => fl!(
            "date-time-am-minutes",
            hour = on_clock,
            minute = format!("{minute:02}")
        ),
        (false, _) => fl!(
            "date-time-pm-minutes",
            hour = on_clock,
            minute = format!("{minute:02}")
        ),
    }
}

/// A time of day on the 24-hour clock, the hour and the minute in two
/// digits each: `23:00`, `07:42`.
pub fn twenty_four_hour(hour: i8, minute: i8) -> String {
    fl!(
        "date-time-24",
        hour = format!("{hour:02}"),
        minute = format!("{minute:02}")
    )
}

/// A moment in time, as whole seconds since 1970-01-01T00:00:00Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(i64);

impl Time {
    /// The moment that lies `seconds` after 1970-01-01T00:00:00Z. The
    /// applet reads its times from the clock and from text; the tests set
    /// them by number.
    #[cfg(test)]
    pub const fn from_unix(seconds: i64) -> Time {
        Time(seconds)
    }

    /// The seconds since 1970-01-01T00:00:00Z.
    pub const fn unix(self) -> i64 {
        self.0
    }

    /// The moment `seconds` later (or earlier, for a negative count).
    pub const fn plus(self, seconds: i64) -> Time {
        Time(self.0 + seconds)
    }

    /// The seconds from `earlier` to this moment, negative when `earlier`
    /// is in fact later.
    pub const fn seconds_since(self, earlier: Time) -> i64 {
        self.0 - earlier.0
    }

    /// The current wall-clock time.
    pub fn now() -> Time {
        Time(now_millis().div_euclid(1000))
    }
}

/// The current wall-clock time in milliseconds since the epoch. The blink
/// of the alert mark reads it: its frames change on the timer of the blink,
/// which runs from the moment the blink began, and a reading in whole
/// seconds would move a change of frame by up to a second from that timer.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Written in UTC as `YYYY-MM-DDTHH:MM:SSZ`, the form of the expected files.
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let days = self.0.div_euclid(86_400);
        let second_of_day = self.0.rem_euclid(86_400);
        let date = Date::from_days(days);
        write!(
            f,
            "{date}T{:02}:{:02}:{:02}Z",
            second_of_day / 3600,
            second_of_day / 60 % 60,
            second_of_day % 60
        )
    }
}

impl serde::Serialize for Time {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A calendar date of the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// The date that lies `days` days after 1970-01-01. This is the
    /// well-known civil-from-days conversion, which counts in eras of 400
    /// years so that every leap-year rule falls out of whole divisions.
    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        } as u32;
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        Date { year, month, day }
    }

    /// The number of days from 1970-01-01 to this date; the inverse of
    /// `from_days`.
    pub fn to_days(self) -> i64 {
        let year = self.year - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = i64::from(self.month);
        let shifted_month = if month > 2 { month - 3 } else { month + 9 };
        let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// The day after this date.
    pub fn next_day(self) -> Date {
        Date::from_days(self.to_days() + 1)
    }

    /// The day before this date.
    pub fn previous_day(self) -> Date {
        Date::from_days(self.to_days() - 1)
    }

    /// The day of the year, 1 for January 1.
    pub fn day_of_year(self) -> i64 {
        self.to_days() - Date::new_year(self.year).to_days() + 1
    }

    /// The number of days in this date's year: 366 in a leap year, else 365.
    pub fn days_in_year(self) -> i64 {
        Date::new_year(self.year + 1).to_days() - Date::new_year(self.year).to_days()
    }

    fn new_year(year: i64) -> Date {
        Date {
            year,
            month: 1,
            day: 1,
        }
    }

    /// The day of the week, from 0 for Monday to 6 for Sunday. The count
    /// starts from 1970-01-01, which was a Thursday.
    pub fn weekday_from_monday(self) -> usize {
        (self.to_days() + 3).rem_euclid(7) as usize
    }

    /// The English name of the day of the week, such as `Friday`, as a
    /// provider that names its periods itself writes it in the model. The
    /// model stays in English whatever the language, so that it compares
    /// with the expected files; the view shows `weekday_words`.
    pub fn weekday_name(self) -> &'static str {
        const NAMES: [&str; 7] = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        NAMES[self.weekday_from_monday()]
    }

    /// The name of the day of the week in full in the language in use, such
    /// as `Friday`, chosen from the date and not from the English name.
    pub fn weekday_words(self) -> String {
        match self.weekday_from_monday() {
            0 => fl!("date-weekday-monday"),
            1 => fl!("date-weekday-tuesday"),
            2 => fl!("date-weekday-wednesday"),
            3 => fl!("date-weekday-thursday"),
            4 => fl!("date-weekday-friday"),
            5 => fl!("date-weekday-saturday"),
            _ => fl!("date-weekday-sunday"),
        }
    }

    /// The name of the month in full in the language in use, such as
    /// `November`.
    pub fn month_words(self) -> String {
        match self.month {
            1 => fl!("date-month-january"),
            2 => fl!("date-month-february"),
            3 => fl!("date-month-march"),
            4 => fl!("date-month-april"),
            5 => fl!("date-month-may"),
            6 => fl!("date-month-june"),
            7 => fl!("date-month-july"),
            8 => fl!("date-month-august"),
            9 => fl!("date-month-september"),
            10 => fl!("date-month-october"),
            11 => fl!("date-month-november"),
            _ => fl!("date-month-december"),
        }
    }

    /// The moment this date begins at the given UTC offset: its local
    /// midnight.
    pub fn start_at_offset(self, offset_seconds: i64) -> Time {
        Time(self.to_days() * 86_400 - offset_seconds)
    }

    fn days_in_month(year: i64, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
            _ => 28,
        }
    }

    fn checked(year: i64, month: u32, day: u32) -> Option<Date> {
        let valid =
            (1..=12).contains(&month) && day >= 1 && day <= Date::days_in_month(year, month);
        valid.then_some(Date { year, month, day })
    }
}

/// Written as `YYYY-MM-DD`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl serde::Serialize for Date {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A moment together with the UTC offset it was written in, which gives
/// the local date of the place that wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OffsetTime {
    pub time: Time,
    pub offset_seconds: i64,
}

impl OffsetTime {
    /// The calendar date at this moment in its own offset.
    pub fn local_date(self) -> Date {
        Date::from_days((self.time.0 + self.offset_seconds).div_euclid(86_400))
    }
}

/// A small cursor over ASCII text, for the fixed layouts of time texts.
struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Cursor<'a> {
        Cursor {
            rest: text.as_bytes(),
        }
    }

    /// Exactly `count` ASCII digits, read as a number.
    fn digits(&mut self, count: usize) -> Option<u32> {
        if self.rest.len() < count || !self.rest[..count].iter().all(u8::is_ascii_digit) {
            return None;
        }
        let value = self.rest[..count]
            .iter()
            .fold(0u32, |n, d| n * 10 + u32::from(d - b'0'));
        self.rest = &self.rest[count..];
        Some(value)
    }

    /// One or more ASCII digits, read as a number.
    fn number(&mut self) -> Option<i64> {
        let count = self.rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 || count > 12 {
            return None;
        }
        let value = self.rest[..count]
            .iter()
            .fold(0i64, |n, d| n * 10 + i64::from(d - b'0'));
        self.rest = &self.rest[count..];
        Some(value)
    }

    /// Skips the ASCII digits at the start and says how many there were.
    fn skip_digits(&mut self) -> usize {
        let count = self.rest.iter().take_while(|b| b.is_ascii_digit()).count();
        self.rest = &self.rest[count..];
        count
    }

    fn byte(&mut self, expected: u8) -> Option<()> {
        match self.rest.split_first() {
            Some((&b, rest)) if b == expected => {
                self.rest = rest;
                Some(())
            }
            _ => None,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.rest.first().copied()
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.rest.len() < count {
            return None;
        }
        let (taken, rest) = self.rest.split_at(count);
        self.rest = rest;
        Some(taken)
    }

    fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }
}

fn seconds_of(date: Date, hour: u32, minute: u32, second: u32) -> Option<i64> {
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(date.to_days() * 86_400 + i64::from(hour * 3600 + minute * 60 + second))
}

/// Reads an ISO 8601 date-time with an offset, such as
/// `2026-11-23T18:00:00-07:00` or `2026-11-24T01:10:00+00:00`. A fraction
/// of a second is allowed and dropped. A text without an offset is refused,
/// because the instant it names would depend on a time zone that the text
/// does not give.
pub fn parse_iso(text: &str) -> Option<OffsetTime> {
    let mut c = Cursor::new(text);
    let year = c.digits(4)?;
    c.byte(b'-')?;
    let month = c.digits(2)?;
    c.byte(b'-')?;
    let day = c.digits(2)?;
    c.byte(b'T')?;
    let hour = c.digits(2)?;
    c.byte(b':')?;
    let minute = c.digits(2)?;
    c.byte(b':')?;
    let second = c.digits(2)?;
    if c.peek() == Some(b'.') {
        c.byte(b'.')?;
        // The fraction may have any number of digits; none of them changes
        // the whole second that the model keeps, so they are only skipped.
        // Reading them as a number would overflow on a long fraction.
        if c.skip_digits() == 0 {
            return None;
        }
    }
    let offset_seconds = match c.peek()? {
        b'Z' => {
            c.byte(b'Z')?;
            0
        }
        sign @ (b'+' | b'-') => {
            c.byte(sign)?;
            let hours = c.digits(2)?;
            if c.peek() == Some(b':') {
                c.byte(b':')?;
            }
            let minutes = c.digits(2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let magnitude = i64::from(hours * 3600 + minutes * 60);
            if sign == b'-' { -magnitude } else { magnitude }
        }
        _ => return None,
    };
    if !c.is_empty() {
        return None;
    }
    let date = Date::checked(i64::from(year), month, day)?;
    let local = seconds_of(date, hour, minute, second)?;
    Some(OffsetTime {
        time: Time(local - offset_seconds),
        offset_seconds,
    })
}

/// Reads an ISO 8601 duration of the form `P[nD][T[nH][nM][nS]]`, in whole
/// numbers, as seconds. Years, months and weeks are refused, since their
/// length in seconds depends on the calendar; so is an empty duration.
pub fn parse_duration(text: &str) -> Option<i64> {
    let mut c = Cursor::new(text);
    c.byte(b'P')?;
    let mut seconds = 0i64;
    let mut parts = 0;
    if c.peek().is_some_and(|b| b.is_ascii_digit()) {
        let days = c.number()?;
        c.byte(b'D')?;
        seconds += days * 86_400;
        parts += 1;
    }
    if c.peek() == Some(b'T') {
        c.byte(b'T')?;
        let mut time_parts = 0;
        for (unit, scale) in [(b'H', 3600), (b'M', 60), (b'S', 1)] {
            if !c.peek().is_some_and(|b| b.is_ascii_digit()) {
                break;
            }
            // Peek ahead: the number belongs to this unit only when the unit
            // letter follows it; otherwise it is for a later unit.
            let saved = c.rest;
            let n = c.number()?;
            if c.byte(unit).is_some() {
                seconds += n * scale;
                time_parts += 1;
            } else {
                c.rest = saved;
            }
        }
        if time_parts == 0 {
            return None;
        }
        parts += time_parts;
    }
    (parts > 0 && c.is_empty()).then_some(seconds)
}

/// Reads the date form of HTTP headers, `Tue, 24 Nov 2026 01:31:47 GMT`.
/// The day name is checked for its form but not against the date, since a
/// wrong day name says nothing about which instant was meant.
pub fn parse_http_date(text: &str) -> Option<Time> {
    const MONTHS: [&[u8]; 12] = [
        b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
        b"Dec",
    ];
    const DAYS: [&[u8]; 7] = [b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat", b"Sun"];
    let mut c = Cursor::new(text);
    if !DAYS.contains(&c.take(3)?) {
        return None;
    }
    c.byte(b',')?;
    c.byte(b' ')?;
    let day = c.digits(2)?;
    c.byte(b' ')?;
    let month_name = c.take(3)?;
    let month = MONTHS.iter().position(|m| *m == month_name)? as u32 + 1;
    c.byte(b' ')?;
    let year = c.digits(4)?;
    c.byte(b' ')?;
    let hour = c.digits(2)?;
    c.byte(b':')?;
    let minute = c.digits(2)?;
    c.byte(b':')?;
    let second = c.digits(2)?;
    if c.take(4)? != b" GMT" || !c.is_empty() {
        return None;
    }
    let date = Date::checked(i64::from(year), month, day)?;
    Some(Time(seconds_of(date, hour, minute, second)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each month of a year gives its English name in full, January first,
    // and the day before the first of a month has the previous month's.
    #[test]
    fn a_date_names_its_month_in_full() {
        crate::i18n::testing::english();
        let names: Vec<String> = (1..=12)
            .map(|month| {
                Date {
                    year: 2026,
                    month,
                    day: 1,
                }
                .month_words()
            })
            .collect();
        assert_eq!(
            names,
            [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December"
            ]
        );
        let first = parse_iso("2026-12-01T00:00:00Z").unwrap().local_date();
        assert_eq!(first.previous_day().month_words(), "November");
    }

    // With English chosen, a date names its weekday in the words of the
    // language from the date itself, the same as its English name, for each
    // day of one week.
    #[test]
    fn a_date_names_its_weekday_in_words_of_the_language() {
        crate::i18n::testing::english();
        let mut date = parse_iso("2026-11-30T00:00:00Z").unwrap().local_date();
        for _ in 0..7 {
            assert_eq!(date.weekday_words(), date.weekday_name(), "{date}");
            date = date.next_day();
        }
    }

    // With the test catalog chosen, a time on the 12-hour clock keeps its
    // English `PM`, the 24-hour clock keeps its digits, a Monday is named in
    // the test catalog's words, and a translated message with a value in it
    // holds that value with no Unicode isolation marks around it.
    #[test]
    fn a_time_keeps_its_clock_and_no_text_holds_isolation_marks() {
        crate::i18n::testing::esperanto();
        assert_eq!(twelve_hour(18, 10), "6:10 PM");
        assert_eq!(twelve_hour(0, 0), "12 AM");
        assert_eq!(twenty_four_hour(7, 5), "07:05");
        let monday = parse_iso("2026-11-30T00:00:00Z").unwrap().local_date();
        assert_eq!(monday.weekday_words(), "lundo");
        let temperature = crate::i18n::fl!(
            "hour-text-temp",
            temp = crate::units::temperature_text(3.0, crate::units::Unit::Celsius)
        );
        assert_eq!(temperature, "Temperaturo 3°C.");
        for text in [twelve_hour(18, 10), temperature] {
            assert!(
                !text.contains(['\u{2068}', '\u{2069}']),
                "isolation marks in {text:?}"
            );
        }
    }

    // With English chosen, the two clocks write the hours and minutes of
    // the times of the day as the English clock does.
    #[test]
    fn the_clocks_write_their_english_times() {
        crate::i18n::testing::english();
        assert_eq!(twelve_hour(0, 0), "12 AM");
        assert_eq!(twelve_hour(6, 54), "6:54 AM");
        assert_eq!(twelve_hour(12, 0), "12 PM");
        assert_eq!(twelve_hour(23, 5), "11:05 PM");
        assert_eq!(twenty_four_hour(0, 0), "00:00");
        assert_eq!(twenty_four_hour(23, 59), "23:59");
    }

    // A date gives the English name of its weekday, and its local midnight
    // at an offset west of UTC falls later in UTC, east of UTC earlier.
    #[test]
    fn a_date_names_its_weekday_and_begins_at_its_local_midnight() {
        let date = parse_iso("2026-12-01T00:00:00Z").unwrap().local_date();
        assert_eq!(date.weekday_name(), "Tuesday");
        assert_eq!(date.next_day().weekday_name(), "Wednesday");
        assert_eq!(date.previous_day().weekday_name(), "Monday");
        assert_eq!(
            date.start_at_offset(-25_200).to_string(),
            "2026-12-01T07:00:00Z"
        );
        assert_eq!(
            date.start_at_offset(46_800).to_string(),
            "2026-11-30T11:00:00Z"
        );
        assert_eq!(date.start_at_offset(0).to_string(), "2026-12-01T00:00:00Z");
    }

    // Times with an offset name the same instant in every offset, and the
    // instant is written back in UTC.
    #[test]
    fn times_with_an_offset_read_as_instants() {
        let denver = parse_iso("2026-11-23T18:00:00-07:00").unwrap();
        let utc = parse_iso("2026-11-24T01:00:00+00:00").unwrap();
        let zulu = parse_iso("2026-11-24T01:00:00Z").unwrap();
        assert_eq!(denver.time, utc.time);
        assert_eq!(utc.time, zulu.time);
        assert_eq!(denver.time.to_string(), "2026-11-24T01:00:00Z");
        assert_eq!(denver.offset_seconds, -7 * 3600);
        assert_eq!(
            parse_iso("2026-11-24T06:30:00+0530").unwrap().time,
            utc.time
        );
        assert_eq!(
            parse_iso("2026-11-24T01:10:00.250+00:00")
                .unwrap()
                .time
                .to_string(),
            "2026-11-24T01:10:00Z"
        );
    }

    // A fraction of a second may have any number of digits: with thirteen
    // or with forty, the time reads as the same whole second, and the
    // fraction is dropped. A point with no digit after it is not a fraction.
    #[test]
    fn a_fraction_of_any_length_is_read_and_dropped() {
        let long = parse_iso("2026-11-23T18:00:00.1234567890123-07:00").unwrap();
        assert_eq!(long.time.to_string(), "2026-11-24T01:00:00Z");
        assert_eq!(long.offset_seconds, -7 * 3600);
        let longer = format!("2026-11-24T01:00:00.{}Z", "9".repeat(40));
        assert_eq!(parse_iso(&longer).unwrap().time, long.time);
        assert_eq!(parse_iso("2026-11-24T01:00:00.Z"), None);
    }

    // A time without an offset, or one that is not a real time, is refused
    // rather than read in some assumed zone. So is every other form than
    // the one that is read: an offset of hours only, an offset out of
    // range, a leap second, and a lower-case `t` or `z`. The offset may be
    // written with or without its colon.
    #[test]
    fn times_without_an_offset_or_out_of_range_are_refused() {
        for text in [
            "2026-11-23T18:00:00",
            "2026-11-23 18:00:00-07:00",
            "2026-02-29T00:00:00Z",
            "2026-11-23T24:00:00Z",
            "2026-11-23T18:00:00-07:00x",
            "2026-11-23T18:00:00+05",
            "2026-11-23T18:00:00+24:00",
            "2026-11-23T18:00:00+0060",
            "2026-12-31T23:59:60Z",
            "2026-11-23t18:00:00Z",
            "2026-11-23T18:00:00z",
            "",
        ] {
            assert_eq!(parse_iso(text), None, "{text}");
        }
        assert!(parse_iso("2028-02-29T00:00:00Z").is_some());
        assert_eq!(
            parse_iso("2026-11-23T18:00:00-0700"),
            parse_iso("2026-11-23T18:00:00-07:00")
        );
    }

    // The local date is the date in the offset the time was written in, so
    // 18:00 in Denver on the 23rd stays the 23rd although UTC is on the 24th.
    #[test]
    fn local_date_is_the_date_in_its_own_offset() {
        let evening = parse_iso("2026-11-23T18:00:00-07:00").unwrap();
        assert_eq!(evening.local_date().to_string(), "2026-11-23");
        let before_midnight = parse_iso("2026-12-31T23:59:59+00:00").unwrap();
        assert_eq!(before_midnight.local_date().to_string(), "2026-12-31");
        assert_eq!(Time::from_unix(0).to_string(), "1970-01-01T00:00:00Z");
        assert_eq!(Time::from_unix(-1).to_string(), "1969-12-31T23:59:59Z");
    }

    // Durations in days, hours, minutes and seconds read as seconds; years,
    // months, weeks and malformed forms read as nothing.
    #[test]
    fn durations_read_in_days_and_time_parts_only() {
        assert_eq!(parse_duration("PT1H"), Some(3600));
        assert_eq!(parse_duration("PT6H"), Some(21_600));
        assert_eq!(parse_duration("P1D"), Some(86_400));
        assert_eq!(parse_duration("P1DT2H30M5S"), Some(95_405));
        assert_eq!(parse_duration("PT45M"), Some(2700));
        assert_eq!(parse_duration("PT1H30S"), Some(3630));
        for text in [
            "P1Y", "P1M", "P1W", "P", "PT", "PT1X", "1H", "PT1H2", "P1DT",
        ] {
            assert_eq!(parse_duration(text), None, "{text}");
        }
    }

    // The header date form reads as its instant; other forms read as nothing.
    #[test]
    fn http_dates_read_in_their_one_form() {
        let date = parse_http_date("Tue, 24 Nov 2026 01:31:47 GMT").unwrap();
        assert_eq!(date.to_string(), "2026-11-24T01:31:47Z");
        for text in [
            "Tue, 24 Nov 2026 01:31:47 UTC",
            "Tuesday, 24-Nov-26 01:31:47 GMT",
            "Tue, 31 Nov 2026 01:31:47 GMT",
            "Tue, 24 Nov 2026 01:31:47 GMT ",
        ] {
            assert_eq!(parse_http_date(text), None, "{text}");
        }
    }
}
