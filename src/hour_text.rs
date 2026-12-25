//! The words of one hour of the hours card: the title and the text of the
//! card that opens under the hours card when the user presses an hour's
//! column, the accessible name of the column, and the words of its
//! tooltip.
//!
//! Everything here is built from the hour's own entry of the forecast and
//! nothing else, so that the same entry always reads the same, whatever
//! else the forecast holds. The values are written in the user's unit and
//! rounded as the strip of hours rounds them, so that the text never
//! contradicts the column it opens from.
//!
//! Each sentence is a message of the catalog, so that the text reads in the
//! language in use. The forecast's own words are the exception: words that
//! a weather service wrote stay as it wrote them, in English, while words
//! that the provider made itself from a code come in the language in use.

use jiff::tz::TimeZone;
use serde::Serialize;

use crate::i18n::fl;
use crate::popup::{Clock, DecimalMark, chance, compass_point, date_in, temperature, time_on};
use crate::provider::HourlyEntry;
use crate::time::Time;
use crate::units::{Unit, kmh_to_mph, liquid_text, snow_text, temperature_text, whole, wind_text};
use crate::view;

/// The card of the selected hour, as plain data with no type of the
/// toolkit, so that a test can compare it with the expected texts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HourText {
    /// The start of the selected hour.
    pub start: Time,
    /// The index of the selected hour's column in the strip, which the
    /// card points at.
    pub under: usize,
    /// The weekday and the time of the hour, such as `Tuesday, 10 AM`.
    pub title: String,
    /// The sentences that describe the hour.
    pub text: String,
}

/// The title of an hour: the weekday in full of its start where the place
/// is, a comma, and its start on the user's clock, such as `Tuesday, 10
/// AM` or `Tuesday, 10:00`. An hour at midnight takes the weekday of its
/// own date, so that `Wednesday, 12 AM` is the first hour of Wednesday.
pub fn title(start: Time, zone: &TimeZone, clock: Clock) -> String {
    let weekday =
        date_in(start, zone).map_or_else(|| fl!("unit-absent"), |date| date.weekday_words());
    fl!(
        "hour-title",
        weekday = weekday,
        time = time_on(start, zone, clock)
    )
}

/// The spoken name of the column of an hour: the title, the temperature
/// with its unit, and the chance of precipitation when the column shows
/// one, such as `Tuesday, 10 AM, 36°F, 16% chance of precipitation`. A
/// chance that the column hides, because it is unknown or rounds to 0, is
/// left out here too. The column's button carries the name as its
/// accessible name, and the applet passes the button through the tooltip
/// around the column, so a screen reader says the name for the column.
pub fn name(entry: &HourlyEntry, zone: &TimeZone, clock: Clock, unit: Unit) -> String {
    let title = title(entry.start, zone, clock);
    let temp = temperature(entry.temperature_c, unit);
    match chance_number(entry.precip_chance_pct) {
        Some(chance) => fl!(
            "hour-name-chance",
            title = title,
            temp = temp,
            chance = chance
        ),
        None => fl!("hour-name", title = title, temp = temp),
    }
}

/// The words of the tooltip of an hour's column: the forecast's own short
/// words for the hour, such as `Slight Chance Light Snow`. Words that a
/// weather service wrote are only trimmed and stay as it wrote them; words
/// that the provider made itself from a code are shown in the language in
/// use. An hour without such words takes the words of its condition, so
/// that every column has a tooltip.
pub fn tooltip(entry: &HourlyEntry) -> String {
    match own_words(entry) {
        Some(words) => made_words(entry, words).unwrap_or_else(|| words.to_owned()),
        None => view::condition_words(entry.condition, entry.condition_text.as_deref()),
    }
}

/// The text of an hour: one short sentence each for the forecast's words,
/// the temperature, the wind, the chance of precipitation, and the
/// humidity with the dew point, in that order, each left out when the
/// entry lacks what it is made from. An hour with none of them reads that
/// it has no details, so that the card is never empty under its title.
pub fn text(entry: &HourlyEntry, unit: Unit, mark: DecimalMark) -> String {
    let words = own_words(entry).map(|words| {
        let words = made_words(entry, words).unwrap_or_else(|| sentence_case(words));
        fl!("hour-text-words", words = words)
    });
    let sentences: Vec<String> = [
        words,
        temperature_sentence(entry, unit),
        wind_sentence(entry, unit),
        chance_sentence(entry, unit, mark),
        humidity_sentence(entry, unit),
    ]
    .into_iter()
    .flatten()
    .collect();
    if sentences.is_empty() {
        fl!("hour-text-none")
    } else {
        sentences.join(" ")
    }
}

/// The entry's short words with the white space at their ends removed, or
/// none when it has none or only white space.
fn own_words(entry: &HourlyEntry) -> Option<&str> {
    entry
        .short_text
        .as_deref()
        .map(str::trim)
        .filter(|words| !words.is_empty())
}

/// The short words of an hour in the language in use, when the provider
/// made them itself from a code and so also gave them as the words of the
/// condition; `None` for words that a weather service wrote, which are
/// shown in English as it sent them. Only the entry decides, never the
/// text: a service may send the very words of one of the provider's own
/// texts, and those must not be translated.
fn made_words(entry: &HourlyEntry, words: &str) -> Option<String> {
    (entry.condition_text.as_deref() == Some(words))
        .then(|| view::condition_words(entry.condition, Some(words)))
}

/// The chance of precipitation as the whole number that the column shows,
/// or none when the column shows no chance.
fn chance_number(pct: Option<f64>) -> Option<String> {
    chance(pct)?;
    pct.map(whole)
}

/// `words` in lower case with the first character in upper case, so that
/// the forecast's title case, `Slight Chance Light Snow`, reads as a
/// sentence: `Slight chance light snow`.
fn sentence_case(words: &str) -> String {
    let lower = words.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `Temperature 36°F.`, or `Temperature 36°F, feels like 30°F.` when the
/// entry's own feels-like is known and reads differently from the
/// temperature. A feels-like that rounds to the temperature would only
/// repeat it.
fn temperature_sentence(entry: &HourlyEntry, unit: Unit) -> Option<String> {
    let celsius = entry.temperature_c?;
    let shown = temperature_text(celsius, unit);
    match entry.feels_like_c.map(|c| temperature_text(c, unit)) {
        Some(feels) if feels != shown => {
            Some(fl!("hour-text-temp-feels", temp = shown, feels = feels))
        }
        _ => Some(fl!("hour-text-temp", temp = shown)),
    }
}

/// A wind speed in km/h as the whole number that the user's unit shows,
/// to compare a gust with the wind as the user reads them.
fn shown_speed(kmh: f64, unit: Unit) -> i64 {
    let value = match unit {
        Unit::Celsius => kmh,
        Unit::Fahrenheit => kmh_to_mph(kmh),
    };
    value.round() as i64
}

/// `South wind 3 mph.`, `Wind 3 mph.` with no direction, or `Calm wind.`
/// for a speed that shows as 0, since a direction of no wind means
/// nothing. The gust follows, `, gusts 12 mph`, only when it shows
/// stronger than the wind: a gust no stronger would say nothing new.
fn wind_sentence(entry: &HourlyEntry, unit: Unit) -> Option<String> {
    let speed = entry.wind_speed_kmh?;
    let speed_shown = shown_speed(speed, unit);
    let gust = entry
        .wind_gust_kmh
        .filter(|gust| shown_speed(*gust, unit) > speed_shown)
        .map(|gust| wind_text(gust, unit));
    let speed = wind_text(speed, unit);
    let direction = entry
        .wind_direction_deg
        .map(|degrees| direction_words(compass_point(degrees)));
    Some(match (speed_shown == 0, direction, gust) {
        (true, _, None) => fl!("hour-text-wind-calm"),
        (true, _, Some(gust)) => fl!("hour-text-wind-calm-gusts", gust = gust),
        (false, Some(direction), None) => {
            fl!("hour-text-wind-from", direction = direction, speed = speed)
        }
        (false, Some(direction), Some(gust)) => fl!(
            "hour-text-wind-from-gusts",
            direction = direction,
            speed = speed,
            gust = gust
        ),
        (false, None, None) => fl!("hour-text-wind", speed = speed),
        (false, None, Some(gust)) => fl!("hour-text-wind-gusts", speed = speed, gust = gust),
    })
}

/// The compass point of `compass_point` written out in words in the
/// language in use, 9 as `South-southwest`.
fn direction_words(point: usize) -> String {
    match point {
        0 => fl!("compass-n-words"),
        1 => fl!("compass-nne-words"),
        2 => fl!("compass-ne-words"),
        3 => fl!("compass-ene-words"),
        4 => fl!("compass-e-words"),
        5 => fl!("compass-ese-words"),
        6 => fl!("compass-se-words"),
        7 => fl!("compass-sse-words"),
        8 => fl!("compass-s-words"),
        9 => fl!("compass-ssw-words"),
        10 => fl!("compass-sw-words"),
        11 => fl!("compass-wsw-words"),
        12 => fl!("compass-w-words"),
        13 => fl!("compass-wnw-words"),
        14 => fl!("compass-nw-words"),
        _ => fl!("compass-nnw-words"),
    }
}

/// `Chance of snow 69%, 0.3 in.`. The sentence is left out when the
/// chance is unknown or rounds to 0, whatever the amount: an amount with
/// no chance would contradict the column. The amount follows when it is
/// known and does not round to zero: the snow amount when the words speak
/// of snow alone, else the liquid amount. The amount comes to the message
/// as text with the user's decimal mark already in it, so that the
/// catalog's own number format cannot change it.
fn chance_sentence(entry: &HourlyEntry, unit: Unit, mark: DecimalMark) -> Option<String> {
    let chance = chance_number(entry.precip_chance_pct)?;
    let word = precipitation_word(entry.short_text.as_deref());
    let amount = if word == Precipitation::Snow {
        entry.snow_mm.map(|mm| snow_text(mm, unit))
    } else {
        entry.precip_mm.map(|mm| liquid_text(mm, unit))
    };
    let amount = amount
        .filter(|text| !is_zero_amount(text))
        .map(|amount| match mark {
            DecimalMark::Point => amount,
            DecimalMark::Comma => amount.replacen('.', ",", 1),
        });
    Some(match (word, amount) {
        (Precipitation::Rain, None) => fl!("hour-text-chance-rain", chance = chance),
        (Precipitation::Rain, Some(amount)) => {
            fl!(
                "hour-text-chance-rain-amount",
                chance = chance,
                amount = amount
            )
        }
        (Precipitation::Snow, None) => fl!("hour-text-chance-snow", chance = chance),
        (Precipitation::Snow, Some(amount)) => {
            fl!(
                "hour-text-chance-snow-amount",
                chance = chance,
                amount = amount
            )
        }
        (Precipitation::RainAndSnow, None) => fl!("hour-text-chance-rain-snow", chance = chance),
        (Precipitation::RainAndSnow, Some(amount)) => fl!(
            "hour-text-chance-rain-snow-amount",
            chance = chance,
            amount = amount
        ),
        (Precipitation::Any, None) => fl!("hour-text-chance-precip", chance = chance),
        (Precipitation::Any, Some(amount)) => {
            fl!(
                "hour-text-chance-precip-amount",
                chance = chance,
                amount = amount
            )
        }
    })
}

/// Whether the number of an amount's text is zero, such as `0.0 cm` or
/// `0.00 in`.
fn is_zero_amount(text: &str) -> bool {
    let number = text.split(' ').next().unwrap_or("");
    number.chars().all(|c| c == '0' || c == '.')
}

/// What may fall in an hour, as the chance's sentence names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Precipitation {
    Rain,
    Snow,
    RainAndSnow,
    /// The words name neither rain nor snow, or there are none.
    Any,
}

/// What may fall, from the forecast's words for the hour. The words are
/// the English ones of the model, whatever the language in use, so that
/// the same hour has the same sentences in every language.
fn precipitation_word(words: Option<&str>) -> Precipitation {
    let lower = words.unwrap_or("").to_lowercase();
    match (has_word(&lower, "rain"), has_word(&lower, "snow")) {
        (true, true) => Precipitation::RainAndSnow,
        (true, false) => Precipitation::Rain,
        (false, true) => Precipitation::Snow,
        (false, false) => Precipitation::Any,
    }
}

/// Whether `word` stands in `text` as a whole word, not as part of a
/// longer one: `rain` is in `light rain` but not in `rainbow`. A letter, a
/// digit or `_` next to it makes it part of another word.
fn has_word(text: &str, word: &str) -> bool {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !joins(before) && !joins(after)
    })
}

/// `Humidity 93%, dew point 34°F.`, or either part alone when the other
/// is unknown.
fn humidity_sentence(entry: &HourlyEntry, unit: Unit) -> Option<String> {
    let humidity = entry.humidity_pct.map(whole);
    let dew_point = entry.dew_point_c.map(|c| temperature_text(c, unit));
    match (humidity, dew_point) {
        (Some(humidity), Some(dew)) => Some(fl!(
            "hour-text-humidity-dew",
            humidity = humidity,
            dew = dew
        )),
        (Some(humidity), None) => Some(fl!("hour-text-humidity", humidity = humidity)),
        (None, Some(dew)) => Some(fl!("hour-text-dew", dew = dew)),
        (None, None) => None,
    }
}

#[cfg(test)]
#[path = "hour_text_tests.rs"]
mod tests;
