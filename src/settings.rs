//! The settings page of the popup, worked out without the toolkit.
//!
//! The page holds what the user is doing on it: the text of its two
//! fields, the state of the last place search, the message under the
//! coordinates field, the row of `Defaults` and the open source list, each
//! changed by its own `step`. `SettingsView` is the plain value the page is drawn
//! from, so that the tests can compare its texts without drawing it. The
//! page's state lives only while the popup is open; a closed popup forgets
//! the typed texts, the results and the messages.

use serde::Serialize;

use crate::config::{
    AlertIcon, AlertMark, ClockSetting, DecimalMarkSetting, PlaceEntry, UnitSetting,
};
use crate::geocoder::{self, GeoResult, Outcome};
use crate::i18n::fl;
use crate::places::{self, Row};
use crate::popup::{Clock, DecimalMark};
use crate::provider::alerts::Level;
use crate::schedule::bounded_minutes;
use crate::system::System;
use crate::units::Unit;

/// The titles of the groups of the page, from top to bottom: the user's
/// places first, since choosing among them is what the page is used for
/// most, and the settings that are seldom changed last. The way back to
/// the defaults ends the page, where it is not pressed by chance.
pub const GROUPS: [&str; 6] = [
    PLACES_GROUP,
    ADD_GROUP,
    UNITS_GROUP,
    REFRESH_GROUP,
    ALERTS_GROUP,
    DEFAULTS,
];

/// The English titles of the groups, which are also their keys: the list
/// of groups, the drawn titles and the rows of each group all name a group
/// by these constants, so that a title changed in one place cannot leave a
/// group without its title or its rows.
pub const PLACES_GROUP: &str = "My places";
pub const ADD_GROUP: &str = "Add a place";
pub const UNITS_GROUP: &str = "Units and formats";
pub const REFRESH_GROUP: &str = "Refresh";
pub const ALERTS_GROUP: &str = "Alerts";
/// The title of the group that puts every setting back to its default.
pub const DEFAULTS: &str = "Defaults";

/// The title that the page draws for the group `key`, one of `GROUPS`, in
/// the language in use. The page and the tests know each group by its
/// English title, which stays the same in every language.
pub fn group_title(key: &str) -> String {
    match key {
        PLACES_GROUP => fl!("settings-group-places"),
        ADD_GROUP => fl!("settings-group-add"),
        UNITS_GROUP => fl!("settings-group-units"),
        REFRESH_GROUP => fl!("settings-group-refresh"),
        ALERTS_GROUP => fl!("settings-group-alerts"),
        _ => fl!("settings-group-defaults"),
    }
}

/// The texts of the row of `Defaults` at rest: its title, the line under
/// it and its button, whose ellipsis says that a question follows.
pub const RESTORE_TITLE: &str = "Restore Defaults";
pub const RESTORE_SUBTITLE: &str = "Reset all Sundog settings to factory values";
pub const RESTORE_ASK: &str = "Restore\u{2026}";

/// The question that the button asks before anything is changed, and its
/// two answers.
pub const RESTORE_QUESTION: &str =
    "Restore every setting and the saved places to their defaults? This cannot be undone.";
pub const CANCEL: &str = "Cancel";
pub const RESTORE: &str = "Restore";

/// The line shown once the defaults are back, and for how long. Four
/// seconds is long enough to read it after a glance away, and short
/// enough that the row is back before the user looks for it again.
pub const RESTORED: &str = "Settings restored to their defaults.";
pub const RESTORED_FOR: std::time::Duration = std::time::Duration::from_secs(4);

/// Which content the row of `Defaults` shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Restore {
    /// The title, the line under it and the button that asks.
    #[default]
    Row,
    /// The question, with `Cancel` and `Restore`. Nothing is written yet.
    Question,
    /// The line that says the defaults are back, with no button.
    Done,
}

/// The row of `Defaults` as it is drawn in its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RestoreRow {
    pub state: Restore,
    /// The title and the line under it, shown only at rest.
    pub title: Option<&'static str>,
    pub subtitle: Option<&'static str>,
    /// The one text of the question or of the line after it.
    pub text: Option<&'static str>,
    /// The labels of the buttons, from left to right.
    pub buttons: Vec<&'static str>,
}

/// The row of `Defaults` in `state`.
pub fn restore_row(state: Restore) -> RestoreRow {
    let (title, subtitle, text, buttons) = match state {
        Restore::Row => (
            Some(RESTORE_TITLE),
            Some(RESTORE_SUBTITLE),
            None,
            vec![RESTORE_ASK],
        ),
        Restore::Question => (None, None, Some(RESTORE_QUESTION), vec![CANCEL, RESTORE]),
        Restore::Done => (None, None, Some(RESTORED), Vec::new()),
    };
    RestoreRow {
        state,
        title,
        subtitle,
        text,
        buttons,
    }
}

/// The line under the items that can follow the system, in English. The
/// page draws the label constants of this kind from their messages, in
/// the language in use; the tests find the English text by its name.
#[cfg(test)]
pub const FOLLOWS_SYSTEM: &str = "Each follows COSMIC Settings until you choose a value.";

/// The placeholder of the search field, in English.
#[cfg(test)]
pub const SEARCH_PLACEHOLDER: &str = "Search for a town or city";

/// The label of the button that sends a search, in English.
#[cfg(test)]
pub const SEARCH: &str = "Search";

/// The label of the button that adds typed coordinates to the places, in
/// English.
#[cfg(test)]
pub const ADD: &str = "Add";

/// The message of a search text too short to send.
pub const TOO_SHORT: &str = "Type at least 2 letters";

/// The fewest characters a search may have. A single letter matches too
/// many places to be of use, and the service answers it with none.
const SHORTEST_SEARCH: usize = 2;

/// The text that a search sends for what was typed: without the spaces,
/// tabs and no-break spaces at either end. A text shorter than two
/// characters is not sent, and gives the message to show instead.
pub fn search_text(typed: &str) -> Result<String, &'static str> {
    let text = typed.trim_matches([' ', '\t', '\u{a0}']);
    if text.chars().count() < SHORTEST_SEARCH {
        return Err(TOO_SHORT);
    }
    Ok(text.to_owned())
}

/// The placeholder of the coordinates field, in English.
#[cfg(test)]
pub const COORDINATES_PLACEHOLDER: &str = "Latitude, longitude";

/// The message of typed coordinates in neither of the two forms.
pub const COORDINATES_FORM: &str = "Write the place as 39.74, -104.99 or as 39.74°N 104.99°W";

/// The message of coordinates with N, S, E and W whose letters are in the
/// wrong order or name the wrong axis.
pub const HEMISPHERE_ORDER: &str =
    "Write the latitude first, with N or S, then the longitude, with E or W";

/// The message of a latitude off the globe.
pub const LATITUDE_RANGE: &str = "The latitude is a number from -90 to 90";

/// The message of a longitude off the globe.
pub const LONGITUDE_RANGE: &str = "The longitude is a number from -180 to 180";

/// The degree sign, which may follow each number.
const DEGREE: char = '\u{b0}';

/// Whether a character is one of the blanks allowed around the numbers.
fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Reads the text of the coordinates field as a latitude and a longitude,
/// or gives the message to show under the field.
///
/// Two forms are read, latitude first in both. In the signed form each
/// number has an optional sign: `39.74, -104.99`, `48.26°, -113.91°`. In
/// the hemisphere form each number is unsigned and followed by a letter,
/// N or S for the latitude and E or W for the longitude, in either case:
/// `48.26°N 113.91°W`, `48.26° N, 113.91° W`; S and W make the value
/// negative. A number is one or more digits with an optional fraction,
/// and may be followed at once by the degree sign. The two halves are
/// separated by a comma or by spaces or tabs, with spaces or tabs allowed
/// around them. A form never mixes a letter and a sign, so that `-48.26N`
/// cannot mean two things.
///
/// Forms that a float parser would take besides these (`1e1`, `.5`,
/// `inf`) are refused, since a person does not type them for a place and
/// they more likely mean a slip. The minus sign U+2212, which pages and
/// word processors put in copied coordinates, counts as `-`. Letters in
/// the wrong order (`113.91W 48.26N`) are refused with their own message
/// rather than swapped, so that the latitude is never taken for the
/// longitude. The range is checked on the values as read, before they are
/// rounded for requests, so that `90.004` is refused rather than taken as
/// 90.
pub fn read_coordinates(typed: &str) -> Result<(f64, f64), &'static str> {
    let text = typed.replace('\u{2212}', "-");
    let text = text.trim_matches(blank);
    let (latitude, longitude) = match signed_pair(text) {
        Some(pair) => pair,
        None => {
            let ((first, first_letter), (second, second_letter)) =
                hemisphere_pair(text).ok_or(COORDINATES_FORM)?;
            let latitude = match first_letter {
                'N' => first,
                'S' => -first,
                _ => return Err(HEMISPHERE_ORDER),
            };
            let longitude = match second_letter {
                'E' => second,
                'W' => -second,
                _ => return Err(HEMISPHERE_ORDER),
            };
            (latitude, longitude)
        }
    };
    if !(-90.0..=90.0).contains(&latitude) {
        return Err(LATITUDE_RANGE);
    }
    if !(-180.0..=180.0).contains(&longitude) {
        return Err(LONGITUDE_RANGE);
    }
    Ok((latitude, longitude))
}

/// The two numbers of a text in the signed form, each as the nearest
/// double, when the whole text has that form.
fn signed_pair(text: &str) -> Option<(f64, f64)> {
    let (first, rest) = leading_number(text, true)?;
    let rest = rest.strip_prefix(DEGREE).unwrap_or(rest);
    let rest = separator(rest)?;
    let (second, rest) = leading_number(rest, true)?;
    let rest = rest.strip_prefix(DEGREE).unwrap_or(rest);
    rest.is_empty()
        .then_some((first.parse().ok()?, second.parse().ok()?))
}

/// The two unsigned numbers of a text in the hemisphere form, each with
/// its letter in capitals, when the whole text has that form, whatever
/// the letters are.
fn hemisphere_pair(text: &str) -> Option<((f64, char), (f64, char))> {
    let (first, rest) = lettered_number(text)?;
    let rest = separator(rest)?;
    let (second, rest) = lettered_number(rest)?;
    rest.is_empty().then_some((first, second))
}

/// Splits off an unsigned number with its optional degree sign, optional
/// blanks and its letter N, S, E or W.
fn lettered_number(text: &str) -> Option<((f64, char), &str)> {
    let (number, rest) = leading_number(text, false)?;
    let rest = rest.strip_prefix(DEGREE).unwrap_or(rest);
    let rest = rest.trim_start_matches(blank);
    let letter = rest.chars().next()?.to_ascii_uppercase();
    if !matches!(letter, 'N' | 'S' | 'E' | 'W') {
        return None;
    }
    Some(((number.parse().ok()?, letter), &rest[1..]))
}

/// Skips the separator at the start of the text: a comma with optional
/// blanks around it, or one or more blanks. Gives the rest, or nothing
/// when the text does not start with a separator.
fn separator(text: &str) -> Option<&str> {
    let spaced = text.trim_start_matches(blank);
    match spaced.strip_prefix(',') {
        Some(after) => Some(after.trim_start_matches(blank)),
        None if spaced.len() < text.len() => Some(spaced),
        None => None,
    }
}

/// Splits off the number at the start of the text: an optional `+` or
/// `-` when `signed`, one or more digits, and optionally `.` with one or
/// more digits. Gives the number's text and the rest, or nothing when the
/// text does not start with such a number.
fn leading_number(text: &str, signed: bool) -> Option<(&str, &str)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes
            .get(from..)
            .map_or(0, |b| b.iter().take_while(|c| c.is_ascii_digit()).count())
    };
    let mut end = usize::from(signed && matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(end);
    if whole == 0 {
        return None;
    }
    end += whole;
    if bytes.get(end) == Some(&b'.') {
        let fraction = digits(end + 1);
        if fraction == 0 {
            return None;
        }
        end += 1 + fraction;
    }
    Some(text.split_at(end))
}

/// The label of the unit's list, in English.
#[cfg(test)]
pub const UNITS_ITEM: &str = "Units";

/// The label of the clock's list, in English.
#[cfg(test)]
pub const CLOCK_ITEM: &str = "Clock";

/// The label of the decimal mark's list, in English.
#[cfg(test)]
pub const DECIMAL_MARK_ITEM: &str = "Decimal mark";

/// The label of the list of how the panel tells of an active alert, in
/// English.
#[cfg(test)]
pub const ALERT_MARK_ITEM: &str = "Alert mark on the panel";

/// The first words of the first entry of a list that can follow the
/// system. The entry goes on to say what the system gives now, so that the
/// user knows what the choice means without looking elsewhere. In English.
#[cfg(test)]
pub const SYSTEM_SETTINGS: &str = "System settings";

/// The values of the unit's list, in the order of its entries.
pub const UNIT_SETTINGS: [UnitSetting; 3] = [
    UnitSetting::System,
    UnitSetting::Fahrenheit,
    UnitSetting::Celsius,
];

/// The values of the clock's list, in the order of its entries.
pub const CLOCK_SETTINGS: [ClockSetting; 3] = [
    ClockSetting::System,
    ClockSetting::TwelveHour,
    ClockSetting::TwentyFourHour,
];

/// The values of the decimal mark's list, in the order of its entries.
pub const DECIMAL_MARK_SETTINGS: [DecimalMarkSetting; 3] = [
    DecimalMarkSetting::System,
    DecimalMarkSetting::Point,
    DecimalMarkSetting::Comma,
];

/// The values of the alert mark's list, in the order of its entries: the
/// blinks from the quickest to the slowest, then the badge that does not
/// blink, then none.
pub const ALERT_MARKS: [AlertMark; 7] = [
    AlertMark::Blink(1),
    AlertMark::Blink(2),
    AlertMark::Blink(3),
    AlertMark::Blink(4),
    AlertMark::Blink(5),
    AlertMark::Steady,
    AlertMark::Off,
];

/// The words of a set of units.
fn unit_words(unit: Unit) -> String {
    match unit {
        Unit::Fahrenheit => fl!("settings-units-fahrenheit"),
        Unit::Celsius => fl!("settings-units-celsius"),
    }
}

/// The short words of a clock, for what the system gives.
fn clock_words(clock: Clock) -> String {
    match clock {
        Clock::Twelve => fl!("settings-clock-12-short"),
        Clock::TwentyFour => fl!("settings-clock-24-short"),
    }
}

/// A snow amount written with a decimal mark, as an example of the mark.
fn mark_words(mark: DecimalMark) -> &'static str {
    match mark {
        DecimalMark::Point => "0.6",
        DecimalMark::Comma => "0,6",
    }
}

/// The first entry of a list that follows the system, with what the
/// system gives now.
fn system_entry(words: &str) -> String {
    fl!("settings-system", value = words)
}

/// A drop-down list as it is drawn: its entries in order and the one shown
/// as chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub entries: Vec<String>,
    pub shown: usize,
}

/// The entry of `value` among `values`. Every value of a setting has its
/// entry, so the first is only there to give a total function.
fn position<T: PartialEq>(values: &[T], value: &T) -> usize {
    values.iter().position(|v| v == value).unwrap_or(0)
}

/// The unit's list: the system's units first, then the two sets.
pub fn unit_choice(setting: UnitSetting, system: &System) -> Choice {
    Choice {
        entries: vec![
            system_entry(&unit_words(system.unit)),
            unit_words(Unit::Fahrenheit),
            unit_words(Unit::Celsius),
        ],
        shown: position(&UNIT_SETTINGS, &setting),
    }
}

/// The clock's list: the panel clock's first, then the two clocks, each
/// with a time of the evening written on it.
pub fn clock_choice(setting: ClockSetting, system: &System) -> Choice {
    Choice {
        entries: vec![
            system_entry(&clock_words(system.clock)),
            fl!("settings-clock-12"),
            fl!("settings-clock-24"),
        ],
        shown: position(&CLOCK_SETTINGS, &setting),
    }
}

/// The decimal mark's list: the locale's first, then the two marks.
pub fn decimal_mark_choice(setting: DecimalMarkSetting, system: &System) -> Choice {
    Choice {
        entries: vec![
            system_entry(mark_words(system.decimal_mark)),
            mark_words(DecimalMark::Point).to_owned(),
            mark_words(DecimalMark::Comma).to_owned(),
        ],
        shown: position(&DECIMAL_MARK_SETTINGS, &setting),
    }
}

/// The alert mark's list. The system has no such setting, so there is no
/// entry that follows it.
pub fn alert_mark_choice(mark: AlertMark) -> Choice {
    Choice {
        entries: ALERT_MARKS
            .iter()
            .map(|mark| match mark {
                AlertMark::Blink(seconds) => {
                    fl!("settings-alert-mark-blink", seconds = seconds.to_string())
                }
                AlertMark::Steady => fl!("settings-alert-mark-steady"),
                AlertMark::Off => fl!("settings-alert-mark-off"),
            })
            .collect(),
        shown: position(&ALERT_MARKS, &mark),
    }
}

/// The end of the muted part of a place's closed source list when the
/// place has a forecast but no provider of alerts, in English.
#[cfg(test)]
pub const NO_ALERTS_SUFFIX: &str = " \u{b7} alerts not supported";

/// One choice in the open source list of a place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceEntry {
    /// The full name of the choice, over its note, in English; the page
    /// draws it in the language in use with `provider::choice_name_shown`.
    pub name: &'static str,
    /// What the choice gives this place, by the place's area.
    pub note: String,
    /// False for a provider that has no forecast where the place is: it is
    /// listed greyed, so that the user sees why it cannot be chosen, and a
    /// press on it does nothing.
    pub enabled: bool,
    /// Whether this is the place's own source, which the list marks.
    pub chosen: bool,
    /// The source the choice sets: a provider's identity text, or none for
    /// the default.
    #[serde(skip)]
    pub source: Option<&'static str>,
}

/// The source list of one row of My places, closed and open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceList {
    /// The source as the place's entry holds it, and the area it was last
    /// found in.
    pub source: Option<String>,
    pub area: crate::provider::Area,
    /// The provider of the forecast that the source and the area give, or
    /// none for a place at the default whose area is not known yet.
    pub provider: Option<&'static str>,
    /// The text of the closed list, then the part of it in the muted style:
    /// whether the default chose the provider, and whether the place has no
    /// alerts.
    pub closed: String,
    pub closed_muted: String,
    /// The choices of the open list, in order.
    pub entries: Vec<SourceEntry>,
    /// Whether this list is the one open.
    pub open: bool,
}

/// The source list of `entry`, with its alerts as the switch `with_others`
/// of the alerts with other sources gives them.
pub fn source_list(entry: &PlaceEntry, with_others: bool, open: bool) -> SourceList {
    use crate::provider;
    let source = entry.source.as_deref().filter(|s| provider::is_source(s));
    let area = entry.area;
    let forecast = provider::provider_of(source, area);
    let unsupported = no_alerts(forecast, area, with_others);
    let (closed, closed_muted) = match (source, forecast) {
        (Some(chosen), _) if unsupported => muted_after(provider::short_name(chosen), |source| {
            fl!("settings-source-closed-unsupported", source = source)
        }),
        (Some(chosen), _) => (provider::short_name(chosen).to_owned(), String::new()),
        (None, Some(given)) if unsupported => muted_after(provider::short_name(given), |source| {
            fl!(
                "settings-source-closed-default-unsupported",
                source = source
            )
        }),
        (None, Some(given)) => muted_after(provider::short_name(given), |source| {
            fl!("settings-source-closed-default", source = source)
        }),
        (None, None) => (provider::default_source(), String::new()),
    };
    let entries = provider::SOURCE_CHOICES
        .into_iter()
        .map(|choice| SourceEntry {
            name: provider::choice_name(choice),
            note: provider::choice_note(choice, area),
            enabled: crate::places::may_choose(entry, choice),
            chosen: choice == source,
            source: choice,
        })
        .collect();
    SourceList {
        source: entry.source.clone(),
        area,
        provider: forecast,
        closed,
        closed_muted,
        entries,
        open,
    }
}

/// The closed text of a source list whose message puts the provider's
/// `name` first and its notes after it, split into the name and the notes,
/// which the list draws muted. A language whose message does not start
/// with the name gets its whole text in the plain style, so that no word
/// is lost.
fn muted_after(name: &str, message: impl Fn(String) -> String) -> (String, String) {
    let text = message(name.to_owned());
    match text.strip_prefix(name) {
        Some(notes) => (name.to_owned(), notes.to_owned()),
        None => (text, String::new()),
    }
}

/// Whether a place with this forecast provider has no provider of alerts:
/// it has a forecast, so it is not merely waiting for its area, and still
/// no alerts.
fn no_alerts(forecast: Option<&str>, area: crate::provider::Area, with_others: bool) -> bool {
    forecast.is_some() && crate::provider::alert_provider_of(forecast, area, with_others).is_none()
}

/// The list of the source that added places start at: the default and
/// each provider, none greyed, since it belongs to no place.
pub fn new_place_choice(source: Option<&str>) -> Choice {
    let choices = crate::provider::SOURCE_CHOICES;
    Choice {
        entries: choices
            .iter()
            .map(|choice| crate::provider::choice_name_shown(*choice))
            .collect(),
        shown: position(&choices, &source),
    }
}

/// The switch of the alerts with other sources as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlertsSwitch {
    pub on: bool,
    /// The line under the label, which says what the state does.
    pub line: String,
}

/// The switch for the value `on` of its key.
pub fn alerts_switch(on: bool) -> AlertsSwitch {
    AlertsSwitch {
        on,
        line: crate::provider::alerts_with_other_sources_line(on),
    }
}

/// The item of the alert mark as it is drawn, besides its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlertMarkItem {
    /// False when no listed place has alerts: the item is greyed and its
    /// list does not open, though it keeps showing the value.
    pub enabled: bool,
    /// The line under the label, which names the places the mark serves
    /// and those that have no alerts.
    pub line: String,
}

/// The name of a place in the line of the alert mark: its title up to the
/// first comma, `Denver` for `Denver, CO`, so that the line stays short.
/// A place with no name keeps its whole title, the coordinates, whose
/// comma is no end of a name.
fn short_title(entry: &PlaceEntry, title: &str) -> String {
    match &entry.name {
        Some(_) => title.split(',').next().unwrap_or(title).to_owned(),
        None => title.to_owned(),
    }
}

/// `items` joined as a list in the language in use: in English by `, `,
/// with no comma before the last.
fn joined(items: &[String]) -> String {
    items.join(&fl!("settings-list-separator"))
}

/// `items` joined by the list's separator and by the word `and` before
/// the last, in the language in use.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => fl!(
            "settings-list-and",
            items = joined(rest),
            last = last.clone()
        ),
    }
}

/// Groups `named` by its key, in the order of the first item of each
/// group, keeping the order of the items in each.
fn grouped(named: Vec<(&'static str, String)>) -> Vec<(&'static str, Vec<String>)> {
    let mut groups: Vec<(&'static str, Vec<String>)> = Vec::new();
    for (key, name) in named {
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, names)) => names.push(name),
            None => groups.push((key, vec![name])),
        }
    }
    groups
}

/// The item of the alert mark for the places of `list`, whose rows are
/// `rows` in the same order, with the switch `with_others`. One sentence
/// for each provider of alerts names the places it serves; one sentence
/// names the places that have a forecast and no alerts, after the short
/// name of their forecast's provider. A place whose area is not known has
/// no source yet and is in neither. Every place is named, however long the
/// line gets: it wraps on the page.
pub fn alert_mark_item(list: &[PlaceEntry], rows: &[Row], with_others: bool) -> AlertMarkItem {
    use crate::provider;
    let mut served = Vec::new();
    let mut unserved = Vec::new();
    for (entry, row) in list.iter().zip(rows) {
        let source = entry.source.as_deref().filter(|s| provider::is_source(s));
        let Some(forecast) = provider::provider_of(source, entry.area) else {
            continue;
        };
        let name = short_title(entry, &row.title);
        match provider::alert_provider_of(Some(forecast), entry.area, with_others) {
            Some(alerts) => served.push((alerts, name)),
            None => unserved.push((forecast, name)),
        }
    }
    let enabled = !served.is_empty();
    let mut sentences: Vec<String> = grouped(served)
        .into_iter()
        .map(|(alerts, names)| {
            fl!(
                "settings-alert-mark-line-alerts",
                provider = provider::short_name(alerts).to_owned(),
                places = joined(&names)
            )
        })
        .collect();
    if !enabled {
        sentences.push(fl!("settings-alert-mark-none"));
    }
    if !unserved.is_empty() {
        let groups: Vec<String> = grouped(unserved)
            .into_iter()
            .map(|(forecast, names)| {
                fl!(
                    "settings-alert-mark-group",
                    places = and_list(&names),
                    provider = provider::short_name(forecast).to_owned()
                )
            })
            .collect();
        sentences.push(fl!(
            "settings-alert-mark-line-unsupported",
            groups = joined(&groups)
        ));
    }
    AlertMarkItem {
        enabled,
        line: sentences.join(" "),
    }
}

/// The values of the choices of the alert icon, in their order on the
/// page: the large "!", which is the default, then the small badge.
pub const ALERT_ICONS: [AlertIcon; 2] = [AlertIcon::Large, AlertIcon::Badge];

/// What the pictures of the alert icon's choices are drawn from, which is
/// what the panel shows at the moment, so that each choice shows the icon
/// that the panel would blink.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AlertPictures {
    /// The highest level of the active alerts of the current place, which
    /// gives the colour; none when no alert is active.
    pub level: Option<Level>,
    /// The icon file that the panel draws the badge on.
    pub file: &'static str,
}

impl AlertPictures {
    /// The pictures of a panel that has no forecast and no alert yet: the
    /// file the panel shows when it has nothing to show.
    pub const NOTHING_SHOWN: AlertPictures = AlertPictures {
        level: None,
        file: crate::icons::UNKNOWN,
    };

    /// The level whose colour the pictures take. With no active alert they
    /// are red, the colour of the alerts that call for action, since an
    /// uncoloured picture would not show what the choice looks like.
    pub fn colour(self) -> Level {
        self.level.unwrap_or(Level::Severe)
    }
}

/// The item of the alert icon as it is drawn: what a blink of the alert
/// mark alternates with the weather icon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlertIconItem {
    /// The texts of the choices, in the order of `ALERT_ICONS`.
    pub entries: Vec<String>,
    /// The choice of the configured value, whose radio is selected.
    pub shown: usize,
    /// False unless the alert mark blinks: with a steady mark or none, or
    /// with no listed place that has alerts, the choice changes nothing
    /// on the panel, so the item is greyed and a press does nothing.
    pub available: bool,
    /// Why the item is not available, under its choices; none while it is.
    pub line: Option<String>,
    pub pictures: AlertPictures,
}

impl AlertIconItem {
    /// The value that a press on the choice of `value` writes: none while
    /// the item is not available, and none for the value already chosen.
    pub fn press(&self, value: AlertIcon) -> Option<AlertIcon> {
        (self.available && position(&ALERT_ICONS, &value) != self.shown).then_some(value)
    }
}

/// The item of the alert icon for the configured `icon`, with the alert
/// mark `mark` and whether the item of the alert mark is `mark_enabled`.
/// When the mark does not blink and no listed place has alerts either,
/// the reason given is that no place has alerts, since that is the one
/// the user has to fix first. The pictures are
/// those of a panel that shows nothing yet; the applet puts in its own.
pub fn alert_icon_item(icon: AlertIcon, mark: AlertMark, mark_enabled: bool) -> AlertIconItem {
    let blinks = matches!(mark, AlertMark::Blink(_));
    let line = if !mark_enabled {
        Some(fl!("settings-alert-mark-none"))
    } else if !blinks {
        Some(fl!("settings-alert-icon-unavailable"))
    } else {
        None
    };
    AlertIconItem {
        entries: vec![
            fl!("settings-alert-icon-large"),
            fl!("settings-alert-icon-badge"),
        ],
        shown: position(&ALERT_ICONS, &icon),
        available: blinks && mark_enabled,
        line,
        pictures: AlertPictures::NOTHING_SHOWN,
    }
}

/// The label of the refresh interval's list, in English.
#[cfg(test)]
pub const REFRESH_EVERY: &str = "Refresh every";

/// The refresh intervals offered, in minutes. A configured value between
/// them, written by hand, is offered too, so that the list shows it.
pub const REFRESH_CHOICES: [u32; 6] = [5, 10, 15, 30, 60, 120];

/// The interval as the list writes it: whole hours as `1 h`, any other
/// value in minutes, `90 min`.
pub fn minutes_text(minutes: u32) -> String {
    if minutes.is_multiple_of(60) {
        fl!("settings-refresh-hours", n = (minutes / 60).to_string())
    } else {
        fl!("settings-refresh-minutes", n = minutes.to_string())
    }
}

/// The intervals the list offers for a configured value, in increasing
/// order, and the one shown as chosen: the configured value held to the
/// bounds that the refresh uses, added to the list when it is not one of
/// the usual choices.
pub fn refresh_choices(refresh_minutes: u32) -> (Vec<u32>, u32) {
    let shown = bounded_minutes(refresh_minutes);
    let mut choices = REFRESH_CHOICES.to_vec();
    if !choices.contains(&shown) {
        choices.push(shown);
        choices.sort_unstable();
    }
    (choices, shown)
}

/// Which of the two fields of the page a text was typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Search,
    Coordinates,
}

/// Whether a place could be added to My places, worked out by the applet
/// before it hands the press to the page. `Added` also stands for a place
/// listed already, which is made current instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adding {
    Added,
    /// The list holds as many places as it may.
    Full,
}

/// Everything that can change the settings page while the popup is open.
/// The page hands each event to each of its four parts, the search, the
/// message under the coordinates field, the row of `Defaults` and the open
/// source list, and each part changes only as its own `step` says.
///
/// The applet makes a user act only while the page is shown, and works out
/// before it what the page cannot know: whether a place can be added and
/// whether a source can serve a place.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// The page came into view from another page of the popup.
    Shown,
    /// The page was left for another page of the popup.
    Left,
    Typed(Field, String),
    /// Enter in the search field or `Search`. `last` is the number of the
    /// last search sent, which the applet keeps for the whole run, so
    /// that an answer never meets a later search with its number.
    SearchSent {
        last: u64,
    },
    /// The search with this number, of this text, ended with this outcome.
    SearchAnswered(u64, String, Outcome),
    /// A press on the result at this index, which exists.
    ResultUsed(usize, Adding),
    /// Enter in the coordinates field or `Add`: the text was refused with
    /// this message, or its place could be added or not.
    CoordinatesAdded(Result<Adding, &'static str>),
    /// A press on the row of My places at this index, or on its delete
    /// button.
    PlaceChosen(usize),
    PlaceRemoved(usize),
    /// A press on the source of the row at this index, with the place
    /// that the row holds now, or none when the list has no such row.
    ListPressed(usize, Option<PlaceEntry>),
    /// A press outside the open source list.
    ListDismissed,
    /// The key Escape, which reaches the page only while a list is open.
    Escape,
    /// A press on an entry of the open source list of a row. `serves` says
    /// whether the source can serve the place of that row; an entry that
    /// cannot is drawn greyed.
    SourceChosen {
        row: usize,
        source: Option<&'static str>,
        serves: bool,
    },
    /// An entry of one of the lists of values, or the switch of the alerts.
    ValueChosen,
    /// `Restore…`, `Cancel` and `Restore` of the row of `Defaults`. The
    /// applet makes the last one only while the question is shown.
    RestoreAsked,
    RestoreCancelled,
    RestoreConfirmed,
    /// The line after a restore has been shown long enough.
    LineShown,
    /// The list of My places after the applet applied a change of the
    /// settings, from the page or from anywhere else.
    PlacesChanged(Vec<PlaceEntry>),
}

/// What the applet does after a step of the page. Each event asks for at
/// most one of them.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEffect {
    /// The search with this number runs in the background for this text.
    Send(u64, String),
    /// The place of the used result or of the typed coordinates is added,
    /// or made current when it is listed already.
    Add,
    /// The place chosen or removed, or the value chosen, is applied.
    Choice,
    /// The row at this index takes this source, unless it has it already.
    SetSource(usize, Option<&'static str>),
    /// Every setting goes back to its default.
    Restore,
}

/// The state of the last search. It holds through a change of page and a
/// change of the settings, and starts at `None` with each opening.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Search {
    /// No search since the popup opened, or the list was used.
    #[default]
    None,
    /// The search with this number runs. Only its answer is shown: the
    /// answer of an earlier search that arrives later is dropped.
    Running(u64),
    /// The search ended with this message and nothing to list.
    Message(String),
    /// The search found these places.
    Results(Vec<GeoResult>),
}

/// What a step of the search asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEffect {
    None,
    /// The search with this number, one above the last one sent, runs for
    /// this text.
    Send(u64, String),
    /// A result was used: the search field is emptied, and its place is
    /// added or made current.
    Used,
}

impl Search {
    /// The search after `event`, with `field` the text of the search field.
    /// A text too short to search sends nothing and leaves the number as
    /// it is, so that the answer of a search still under way is not taken
    /// for an older one. A result pressed while the list is full keeps the
    /// results, to be pressed again once a place is removed.
    pub fn step(self, event: &PageEvent, field: &str) -> (Search, SearchEffect) {
        match (self, event) {
            (_, PageEvent::SearchSent { last }) => match search_text(field) {
                Ok(text) => {
                    let id = last + 1;
                    (Search::Running(id), SearchEffect::Send(id, text))
                }
                Err(message) => (Search::Message(message.to_owned()), SearchEffect::None),
            },
            (Search::Running(n), PageEvent::SearchAnswered(id, text, outcome)) if n == *id => {
                let next = match geocoder::message(text, outcome) {
                    Some(message) => Search::Message(message),
                    None => Search::Results(outcome.clone().unwrap_or_default()),
                };
                (next, SearchEffect::None)
            }
            (Search::Results(_), PageEvent::ResultUsed(_, Adding::Added)) => {
                (Search::None, SearchEffect::Used)
            }
            (state, _) => (state, SearchEffect::None),
        }
    }
}

/// The message under the coordinates field. It stays until the next
/// action on the page: a press or a choice that the page acts on. Typing,
/// a source list opened or closed, Escape, `Restore…` and `Cancel` leave
/// it, and so does a change made by another program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldMessage {
    #[default]
    None,
    /// The typed text did not read as coordinates, for this reason.
    Refused(&'static str),
    /// A place could not be added since the list is full.
    Full,
}

/// What a step of the message asks for, besides the effects that the
/// other parts of the page give for the same event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageEffect {
    None,
    /// The typed coordinates are added: the field is emptied and their
    /// place added or made current.
    Added,
    /// The place chosen or removed, or the value chosen, is applied.
    Choice,
    /// The coordinates field is emptied, as the page comes into view.
    Emptied,
}

impl FieldMessage {
    /// The message after `event`. A text that is refused, or that could
    /// not be added, stays in the field, so that the user can correct it.
    pub fn step(self, event: &PageEvent) -> (FieldMessage, MessageEffect) {
        use PageEvent as E;
        match event {
            E::CoordinatesAdded(Err(message)) => {
                (FieldMessage::Refused(message), MessageEffect::None)
            }
            E::CoordinatesAdded(Ok(Adding::Added)) => (FieldMessage::None, MessageEffect::Added),
            E::CoordinatesAdded(Ok(Adding::Full)) | E::ResultUsed(_, Adding::Full) => {
                (FieldMessage::Full, MessageEffect::None)
            }
            E::ResultUsed(_, Adding::Added) | E::SearchSent { .. } | E::RestoreConfirmed => {
                (FieldMessage::None, MessageEffect::None)
            }
            E::SourceChosen { serves: true, .. } => (FieldMessage::None, MessageEffect::None),
            E::PlaceChosen(_) | E::PlaceRemoved(_) | E::ValueChosen => {
                (FieldMessage::None, MessageEffect::Choice)
            }
            E::Shown => (FieldMessage::None, MessageEffect::Emptied),
            E::Left
            | E::Typed(..)
            | E::ListPressed(..)
            | E::ListDismissed
            | E::Escape
            | E::SourceChosen { serves: false, .. }
            | E::RestoreAsked
            | E::RestoreCancelled
            | E::LineShown
            | E::SearchAnswered(..)
            | E::PlacesChanged(_) => (self, MessageEffect::None),
        }
    }
}

/// What a step of the row of `Defaults` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreEffect {
    None,
    /// Every setting goes back to its default, and the line that says so
    /// is shown for `RESTORED_FOR`.
    Defaults,
}

impl Restore {
    /// The row after `event`. Each button counts only in the state that
    /// draws it: a late `Restore…` would ask again while the line is shown,
    /// a late `Cancel` would cut the line short, and a `Restore` with no
    /// question shown would reset everything unasked. Leaving the page
    /// drops a question unanswered, and with the line its timer.
    pub fn step(self, event: &PageEvent) -> (Restore, RestoreEffect) {
        match (self, event) {
            (Restore::Row, PageEvent::RestoreAsked) => (Restore::Question, RestoreEffect::None),
            (Restore::Question, PageEvent::RestoreCancelled) => (Restore::Row, RestoreEffect::None),
            (Restore::Question, PageEvent::RestoreConfirmed) => {
                (Restore::Done, RestoreEffect::Defaults)
            }
            (Restore::Done, PageEvent::LineShown)
            | (_, PageEvent::Left)
            | (_, PageEvent::Shown) => (Restore::Row, RestoreEffect::None),
            (state, _) => (state, RestoreEffect::None),
        }
    }
}

/// Which source list of the rows of My places is open: one at a time.
/// The view, Escape and a choice in the list all read this one state.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum OpenList {
    #[default]
    Closed,
    /// The list of the row at this index is open, for the place that the
    /// row held when it opened. The list belongs to that place, so it
    /// closes when the row comes to hold another place, or the same place
    /// with another source or area.
    Open(usize, PlaceEntry),
}

/// What a step of the open source list asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEffect {
    None,
    /// The row at this index takes this source, unless it has it already.
    SetSource(usize, Option<&'static str>),
}

impl OpenList {
    /// The open list after `event`. A press on the list that is open
    /// closes it, and a press on another row's opens that one instead. A
    /// greyed entry does nothing and leaves its list open. A change of
    /// page, or a restore, which empties My places, closes the list.
    pub fn step(self, event: &PageEvent) -> (OpenList, ListEffect) {
        use PageEvent as E;
        match (self, event) {
            (OpenList::Open(open, _), E::ListPressed(row, _)) if open == *row => {
                (OpenList::Closed, ListEffect::None)
            }
            (_, E::ListPressed(row, Some(entry))) => {
                (OpenList::Open(*row, entry.clone()), ListEffect::None)
            }
            // A choice counts only in the list of its own row. One that
            // comes when that list is no longer open was pressed before a
            // change of My places closed it, and its row may now hold
            // another place, which the user never chose a source for.
            (
                OpenList::Open(open, _),
                E::SourceChosen {
                    row,
                    source,
                    serves: true,
                },
            ) if open == *row => (OpenList::Closed, ListEffect::SetSource(*row, *source)),
            (OpenList::Open(row, entry), E::PlacesChanged(list)) => {
                if list.get(row) == Some(&entry) {
                    (OpenList::Open(row, entry), ListEffect::None)
                } else {
                    (OpenList::Closed, ListEffect::None)
                }
            }
            (_, E::ListDismissed | E::Escape | E::Shown | E::Left | E::RestoreConfirmed) => {
                (OpenList::Closed, ListEffect::None)
            }
            (state, _) => (state, ListEffect::None),
        }
    }
}

/// The settings page's own state while the popup is open: the texts of
/// its two fields and its four parts. The page is changed only by `step`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsPage {
    /// The text of the search field, as typed.
    search_field: String,
    /// The text of the coordinates field, as typed. It is never filled
    /// from the settings, so that nothing but the user changes it.
    coordinates_field: String,
    search: Search,
    message: FieldMessage,
    restore: Restore,
    list: OpenList,
}

impl SettingsPage {
    /// Hands `event` to the four parts of the page and to its fields, and
    /// gives what the applet does then. No part reads another's state, so
    /// the order in which they take the event changes nothing.
    pub fn step(&mut self, event: PageEvent) -> Vec<PageEffect> {
        // A choice of a source that its row's list is not open for any
        // more is dropped whole, so that it neither sets a source nor
        // clears the message under the coordinates field.
        if let PageEvent::SourceChosen { row, .. } = event
            && self.open_row() != Some(row)
        {
            return Vec::new();
        }
        let (search, searched) = std::mem::take(&mut self.search).step(&event, &self.search_field);
        let (message, told) = self.message.step(&event);
        let (restore, restored) = self.restore.step(&event);
        let (list, listed) = std::mem::take(&mut self.list).step(&event);
        self.search = search;
        self.message = message;
        self.restore = restore;
        self.list = list;
        if let PageEvent::Typed(field, text) = event {
            match field {
                Field::Search => self.search_field = text,
                Field::Coordinates => self.coordinates_field = text,
            }
        }
        let mut effects = Vec::new();
        match searched {
            SearchEffect::None => {}
            SearchEffect::Send(id, text) => effects.push(PageEffect::Send(id, text)),
            SearchEffect::Used => {
                self.search_field.clear();
                effects.push(PageEffect::Add);
            }
        }
        match told {
            MessageEffect::None => {}
            MessageEffect::Added => {
                self.coordinates_field.clear();
                effects.push(PageEffect::Add);
            }
            MessageEffect::Choice => effects.push(PageEffect::Choice),
            MessageEffect::Emptied => self.coordinates_field.clear(),
        }
        if restored == RestoreEffect::Defaults {
            effects.push(PageEffect::Restore);
        }
        if let ListEffect::SetSource(row, source) = listed {
            effects.push(PageEffect::SetSource(row, source));
        }
        effects
    }

    /// The text of the coordinates field, which the applet reads before it
    /// tries to add its place.
    pub fn coordinates_field(&self) -> &str {
        &self.coordinates_field
    }

    /// What the row of `Defaults` shows.
    pub fn restore(&self) -> Restore {
        self.restore
    }

    /// The row of My places whose source list is open, if any.
    pub fn open_row(&self) -> Option<usize> {
        match self.list {
            OpenList::Open(row, _) => Some(row),
            OpenList::Closed => None,
        }
    }

    /// The place of the result at `index` of the list, when there is one,
    /// with the result's label as its name and its coordinates as
    /// received.
    pub fn result(&self, index: usize) -> Option<PlaceEntry> {
        let Search::Results(results) = &self.search else {
            return None;
        };
        results.get(index).map(|r| PlaceEntry {
            name: Some(r.label.clone()),
            latitude: r.latitude,
            longitude: r.longitude,
            ..PlaceEntry::default()
        })
    }
}

/// The place of a text typed in the coordinates field, with no name, or
/// the message that tells why the text does not read.
pub fn typed_place(typed: &str) -> Result<PlaceEntry, &'static str> {
    let (latitude, longitude) = read_coordinates(typed)?;
    Ok(PlaceEntry {
        name: None,
        latitude,
        longitude,
        ..PlaceEntry::default()
    })
}

/// The settings page as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SettingsView {
    /// The group titles, in order.
    pub groups: Vec<&'static str>,
    /// The rows of My places, in the order of the list, with the current
    /// place marked.
    pub places: Vec<Row>,
    /// The line shown in place of the rows when there are none.
    pub places_note: Option<&'static str>,
    pub search_field: String,
    /// The message of the last search, when there is one.
    pub search_message: Option<String>,
    /// The results of the last search: the label and the place text of
    /// each, in order. The place text is the place as requests send it,
    /// such as `39.74,-104.99`.
    pub results: Vec<(String, String)>,
    /// The credit line of the place search.
    pub attribution: String,
    pub coordinates_field: String,
    /// The message under the coordinates field: why the typed coordinates
    /// were refused, or why a place could not be added.
    pub coordinates_message: Option<&'static str>,
    /// The lists of the unit, the clock and the decimal mark, each with
    /// the configured value shown as chosen.
    pub unit: Choice,
    pub clock: Choice,
    pub decimal_mark: Choice,
    /// The refresh intervals offered, in minutes, in order.
    pub refresh_choices: Vec<u32>,
    /// The interval shown as chosen, in minutes.
    pub refresh_shown: u32,
    /// The list of how the panel tells of an active alert.
    pub alert_mark: Choice,
    /// Whether that list can be opened, and the line under its label.
    pub alert_mark_item: AlertMarkItem,
    /// The item of what the blink of the alert mark shows, last in
    /// `Alerts`.
    pub alert_icon: AlertIconItem,
    /// The switch that lets US places keep the US alerts with another
    /// forecast, first in `Alerts`.
    pub alerts_switch: AlertsSwitch,
    /// The source list of each row of My places, in the order of `places`.
    pub sources: Vec<SourceList>,
    /// The list of the source that added places start at, which ends
    /// `Add a place`.
    pub new_place_source: Choice,
    /// The row of `Defaults`.
    pub restore: RestoreRow,
}

/// The text in the language in use of a fixed message that the page's
/// state holds in English: the note of an empty list, a search that runs
/// or is too short, and why typed coordinates or a new place were refused.
/// The state keeps the English text, which its steps and their tests
/// compare; the page turns it into the user's language only when it
/// draws it. Any other text, such as a search message that was written in
/// the language in use already, is returned as it is.
pub fn in_language(text: &str) -> String {
    match text {
        places::EMPTY => fl!("settings-places-empty"),
        places::FULL => fl!("settings-places-full"),
        geocoder::SEARCHING => fl!("settings-searching"),
        TOO_SHORT => fl!("settings-search-short"),
        COORDINATES_FORM => fl!("settings-coords-error-form"),
        HEMISPHERE_ORDER => fl!("settings-coords-error-order"),
        LATITUDE_RANGE => fl!("settings-coords-error-latitude"),
        LONGITUDE_RANGE => fl!("settings-coords-error-longitude"),
        other => other.to_owned(),
    }
}

/// Everything besides the page's own state that the page shows. The
/// credit line may be given as any text that turns into a `String`.
pub struct Inputs<'a, Credit: Into<String> = String> {
    /// The credit line of the place search, in the language in use.
    pub attribution: Credit,
    /// The settings as configured, or their defaults before the first
    /// reading.
    pub settings: &'a crate::config::Settings,
    /// What the settings that follow the system take now.
    pub system: &'a System,
}

/// The settings page from its state and the applet's.
pub fn settings_view(page: &SettingsPage, inputs: Inputs<impl Into<String>>) -> SettingsView {
    let list = places::my_places(inputs.settings);
    let rows = places::rows(&list, inputs.settings);
    let with_others = inputs.settings.alerts_with_other_sources;
    let sources = list
        .iter()
        .enumerate()
        .map(|(index, entry)| source_list(entry, with_others, page.open_row() == Some(index)))
        .collect();
    let alert_mark_item = alert_mark_item(&list, &rows, with_others);
    let (search_message, results) = match &page.search {
        Search::None => (None, Vec::new()),
        Search::Running(_) => (Some(geocoder::SEARCHING.to_owned()), Vec::new()),
        Search::Message(message) => (Some(message.clone()), Vec::new()),
        Search::Results(results) => (
            None,
            results
                .iter()
                .map(|r| (r.label.clone(), r.place.clone()))
                .collect(),
        ),
    };
    let settings = inputs.settings;
    let (refresh_choices, refresh_shown) = refresh_choices(settings.refresh_minutes);
    SettingsView {
        groups: GROUPS.to_vec(),
        places_note: rows.is_empty().then_some(places::EMPTY),
        places: rows,
        search_field: page.search_field.clone(),
        search_message,
        results,
        attribution: inputs.attribution.into(),
        coordinates_field: page.coordinates_field.clone(),
        coordinates_message: match page.message {
            FieldMessage::None => None,
            FieldMessage::Refused(message) => Some(message),
            FieldMessage::Full => Some(places::FULL),
        },
        unit: unit_choice(settings.unit, inputs.system),
        clock: clock_choice(settings.clock, inputs.system),
        decimal_mark: decimal_mark_choice(settings.decimal_mark, inputs.system),
        refresh_choices,
        refresh_shown,
        alert_mark: alert_mark_choice(settings.alert_mark),
        alert_icon: alert_icon_item(
            settings.alert_icon,
            settings.alert_mark,
            alert_mark_item.enabled,
        ),
        alert_mark_item,
        alerts_switch: alerts_switch(with_others),
        sources,
        new_place_source: new_place_choice(settings.new_place_source.as_deref()),
        restore: restore_row(page.restore),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Place;
    use crate::testing::read_tsv;
    use std::collections::BTreeMap;

    // The fixed texts of the settings page and of the buttons that move
    // between the two pages are the exact words the page is meant to show.
    // The page and most tests take them from these constants, so a typo in
    // one would pass every other test; here each is compared with its text
    // written out.
    #[test]
    fn the_fixed_texts_of_the_settings_page_are_spelled_out() {
        let texts = [
            (crate::popup::SETTINGS, "Settings"),
            (crate::popup::BACK, "Back"),
            (SEARCH_PLACEHOLDER, "Search for a town or city"),
            (SEARCH, "Search"),
            (crate::geocoder::SEARCHING, "Searching\u{2026}"),
            (TOO_SHORT, "Type at least 2 letters"),
            (COORDINATES_PLACEHOLDER, "Latitude, longitude"),
            (ADD, "Add"),
            (
                COORDINATES_FORM,
                "Write the place as 39.74, -104.99 or as 39.74\u{b0}N 104.99\u{b0}W",
            ),
            (
                HEMISPHERE_ORDER,
                "Write the latitude first, with N or S, then the longitude, with E or W",
            ),
            (
                FOLLOWS_SYSTEM,
                "Each follows COSMIC Settings until you choose a value.",
            ),
            (
                places::FULL,
                "My places holds 10 places: remove one to add another",
            ),
            (
                places::EMPTY,
                "No places yet: search for one or type its coordinates",
            ),
            (places::TYPED, "Typed coordinates"),
            (places::CURRENT, " \u{b7} current place"),
            (LATITUDE_RANGE, "The latitude is a number from -90 to 90"),
            (
                LONGITUDE_RANGE,
                "The longitude is a number from -180 to 180",
            ),
            (REFRESH_EVERY, "Refresh every"),
            (UNITS_ITEM, "Units"),
            (CLOCK_ITEM, "Clock"),
            (DECIMAL_MARK_ITEM, "Decimal mark"),
            (ALERT_MARK_ITEM, "Alert mark on the panel"),
            (SYSTEM_SETTINGS, "System settings"),
            (PLACES_GROUP, "My places"),
            (ADD_GROUP, "Add a place"),
            (UNITS_GROUP, "Units and formats"),
            (REFRESH_GROUP, "Refresh"),
            (ALERTS_GROUP, "Alerts"),
            (DEFAULTS, "Defaults"),
            (RESTORE_TITLE, "Restore Defaults"),
            (
                RESTORE_SUBTITLE,
                "Reset all Sundog settings to factory values",
            ),
            (RESTORE_ASK, "Restore\u{2026}"),
            (
                RESTORE_QUESTION,
                "Restore every setting and the saved places to their defaults? \
                 This cannot be undone.",
            ),
            (CANCEL, "Cancel"),
            (RESTORE, "Restore"),
            (RESTORED, "Settings restored to their defaults."),
        ];
        for (constant, written) in texts {
            assert_eq!(constant, written);
        }
    }

    /// The system value of a row of the table of choices, for the setting
    /// of that row; the other two values are those of a system that says
    /// nothing.
    fn system_of(setting: &str, value: &str) -> System {
        let mut system = System::default();
        match (setting, value) {
            ("unit", "fahrenheit") => system.unit = Unit::Fahrenheit,
            ("unit", "celsius") => system.unit = Unit::Celsius,
            ("clock", "12") => system.clock = Clock::Twelve,
            ("clock", "24") => system.clock = Clock::TwentyFour,
            ("decimal_mark", "point") => system.decimal_mark = DecimalMark::Point,
            ("decimal_mark", "comma") => system.decimal_mark = DecimalMark::Comma,
            other => panic!("unknown system value {other:?}"),
        }
        system
    }

    // Each row of the table of choices, for the unit, the clock and the
    // decimal mark: with the key's configured value and the system's value
    // of the row, the list has the row's three entries in order, the first
    // saying what the system gives, the row's entry is shown as chosen,
    // and the value that applies is the row's: the system's for `System`,
    // else the one configured. The rows of the alert mark are left to the
    // settings page's test, since their config texts include a missing
    // file and broken ones that only the reading of a key file resolves.
    #[test]
    fn each_row_of_the_choices_gives_its_entries_and_its_value() {
        crate::i18n::testing::english();
        let rows: Vec<_> = crate::testing::v02::read_tsv("expected/settings/choices.tsv")
            .into_iter()
            .filter(|row| row["setting"] != "alert_mark")
            .collect();
        assert_eq!(rows.len(), 18);
        for row in rows {
            let (key, config) = (row["setting"].as_str(), row["config"].as_str());
            let system = system_of(key, &row["system"]);
            let (choice, applied) = match key {
                "unit" => {
                    let setting: UnitSetting = ron::from_str(config).unwrap();
                    let applied = match setting.applied(&system) {
                        Unit::Fahrenheit => "fahrenheit",
                        Unit::Celsius => "celsius",
                    };
                    (unit_choice(setting, &system), applied)
                }
                "clock" => {
                    let setting: ClockSetting = ron::from_str(config).unwrap();
                    let applied = match setting.applied(&system) {
                        Clock::Twelve => "12",
                        Clock::TwentyFour => "24",
                    };
                    (clock_choice(setting, &system), applied)
                }
                "decimal_mark" => {
                    let setting: DecimalMarkSetting = ron::from_str(config).unwrap();
                    let applied = match setting.applied(&system) {
                        DecimalMark::Point => "point",
                        DecimalMark::Comma => "comma",
                    };
                    (decimal_mark_choice(setting, &system), applied)
                }
                other => panic!("unknown setting {other}"),
            };
            let name = format!("{key} {config} {}", row["system"]);
            assert_eq!(choice.entries.join(" | "), row["entries"], "{name}");
            assert_eq!(choice.shown.to_string(), row["shown"], "{name}");
            assert_eq!(applied, row["applied"], "{name}");
        }
    }

    // The alert mark's list has the seven entries in order, the five blinks
    // from 1 s to 5 s, the steady badge and none, with no entry for the
    // system, and shows the entry of the configured value.
    #[test]
    fn the_alert_mark_list_shows_the_configured_value() {
        crate::i18n::testing::english();
        for (index, mark) in ALERT_MARKS.into_iter().enumerate() {
            let choice = alert_mark_choice(mark);
            assert_eq!(
                choice.entries,
                [
                    "Blink every 1 s",
                    "Blink every 2 s",
                    "Blink every 3 s",
                    "Blink every 4 s",
                    "Blink every 5 s",
                    "Steady (no blink)",
                    "Off",
                ]
            );
            assert_eq!(choice.shown, index);
        }
    }

    /// The rows of the table of typed coordinates of version 0.2.
    fn typed_rows() -> Vec<BTreeMap<String, String>> {
        crate::testing::v02::read_tsv("expected/settings/coordinates.tsv")
    }

    /// Reads the typed text of a row of the table and checks it against
    /// the row: a text that passes gives the row's latitude and longitude,
    /// each as the nearest double, and the place text that requests use;
    /// a text that fails gives the row's message.
    fn check_typed_row(row: &BTreeMap<String, String>) {
        let typed: String = serde_json::from_str(&row["typed"]).unwrap();
        match read_coordinates(&typed) {
            Ok((latitude, longitude)) => {
                assert_eq!(row["result"], "ok", "{typed:?}");
                let expected = |column: &str| row[column].parse::<f64>().unwrap();
                assert_eq!(latitude, expected("latitude"), "{typed:?}");
                assert_eq!(longitude, expected("longitude"), "{typed:?}");
                let place = Place::new(latitude, longitude);
                assert_eq!(place.text, row["place"], "{typed:?}");
            }
            Err(message) => {
                assert_eq!(row["result"], "refused", "{typed:?}");
                assert_eq!(message, row["message"], "{typed:?}");
            }
        }
    }

    // Each typed text of the table of typed coordinates is read as the
    // coordinates field reads it: the signed form, with or without degree
    // signs, and the form with N, S, E and W in either case, with and
    // without blanks and a comma between the halves. Letters in the wrong
    // order or of the wrong axis give their own message instead of being
    // swapped, a sign with a letter is refused, and S and W give negative
    // values.
    #[test]
    fn each_typed_text_reads_as_its_coordinates_or_its_message() {
        let rows = typed_rows();
        assert_eq!(rows.len(), 32);
        for row in &rows {
            check_typed_row(row);
        }
        let swapped = rows
            .iter()
            .find(|r| r["typed"] == r#""113.91W 48.26N""#)
            .unwrap();
        assert_eq!(swapped["message"], HEMISPHERE_ORDER);
    }

    // The rows of the same table whose text is a plain pair of decimals,
    // the form that the field has always read, give the values and the
    // place text, or the message: an exponent is refused, and the
    // latitude's range is checked before the longitude's.
    #[test]
    fn each_plain_pair_of_decimals_reads_as_before() {
        let plain = |typed: &str| {
            !typed
                .chars()
                .any(|c| c == DEGREE || c.is_ascii_alphabetic())
                || typed.contains("e1")
        };
        let rows: Vec<_> = typed_rows()
            .into_iter()
            .filter(|r| plain(&serde_json::from_str::<String>(&r["typed"]).unwrap()))
            .collect();
        assert!(rows.len() >= 6, "{rows:?}");
        assert!(rows.iter().any(|r| r["typed"] == r#""1e1, 2""#));
        for row in &rows {
            check_typed_row(row);
        }
        assert_eq!(read_coordinates("91, 181"), Err(LATITUDE_RANGE));
        assert_eq!(read_coordinates("90, -180"), Ok((90.0, -180.0)));
    }

    // Each configured interval of the table of intervals, including values
    // below and above the bounds and values between the usual choices,
    // gives the table's list of choices in order and the choice shown.
    #[test]
    fn each_configured_interval_gives_its_choices() {
        crate::i18n::testing::english();
        let rows = read_tsv("expected/settings/intervals.tsv");
        assert!(rows.len() >= 10);
        for row in rows {
            let config: u32 = row["config"].parse().unwrap();
            let (choices, shown) = refresh_choices(config);
            let texts: Vec<String> = choices.iter().map(|m| minutes_text(*m)).collect();
            assert_eq!(texts.join(", "), row["options"], "{config}");
            assert_eq!(shown.to_string(), row["minutes"], "{config}");
            assert_eq!(minutes_text(shown), row["selected"], "{config}");
        }
    }
}
