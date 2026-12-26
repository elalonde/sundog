//! What the popup shows, worked out from the forecast without the toolkit.
//!
//! The popup opens from the panel button and has three pages: the forecast
//! page, the settings page and the About page. The forecast page is drawn
//! from a plain value, `ForecastView`, which this module computes from
//! memory only: the forecast (when there is one), the clock, the user's
//! settings, the last error, the time zone and the coordinates of the
//! place, and the alerts with the cards the user opened. Keeping it apart
//! from the drawing lets the tests compare every text with the expected
//! files, and keeps the work of drawing small enough that it never makes
//! the panel wait.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{TimeZone, TimeZoneDatabase};
use serde::Serialize;

use crate::hour_text::{self, HourText};
use crate::i18n::fl;
use crate::icons;
use crate::provider::alerts::{Alert, AlertList, Level};
use crate::provider::{
    AlertSource, DailyEntry, Forecast, HourlyEntry, ProviderError, Source, source_words,
};
use crate::time::{Date, Time};
use crate::units::{Unit, snow_text, temperature_text, whole, wind_text};
use crate::view;

// The texts below are messages of the catalogs, in the language in use.
// Where tests elsewhere compare a drawn text with one of them, the English
// text is kept as a constant for those tests, which choose English first.

/// The title of the card of the days ahead. The heading line of a card
/// draws its title in capitals.
pub fn days_title() -> String {
    fl!("popup-days-title")
}

/// The English text of `days_title`.
#[cfg(test)]
pub const DAYS_TITLE: &str = "5 days";

/// The title of the hours card's heading line while no day of the row is
/// pressed, when the card shows the hours ahead from now.
fn hours_title() -> String {
    fl!("hour-card-title")
}

/// The English text of `hours_title`.
#[cfg(test)]
pub const HOURS_TITLE: &str = "Next 24 hours";

/// The label at the right end of the hours card's heading line while a day
/// is pressed or an hour is selected. A press on it lets the day go,
/// closes the hour's text and shows the next 24 hours again.
pub fn back_to_now() -> String {
    fl!("popup-back-to-now")
}

/// The English text of `back_to_now`.
#[cfg(test)]
pub const BACK_TO_NOW: &str = "Back to now";

/// The English time of the column for the hour that is under way.
#[cfg(test)]
pub const NOW: &str = "Now";

/// The English note in place of the hourly columns when no hour of the
/// forecast is still ahead, as with a forecast fetched long ago.
#[cfg(test)]
pub const NO_HOURLY: &str = "No hourly forecast";

/// The most hourly columns the forecast page shows: one day ahead.
const HOURLY_COLUMNS: usize = 24;

/// The most days the forecast page shows. A row of five fits the width of
/// the popup with each column still wide enough for its texts.
const DAILY_COLUMNS: usize = 5;

/// The English name of a night period of the text part when the forecast
/// gives the night no name of its own.
#[cfg(test)]
pub const NIGHT: &str = "Night";

/// The short weekday names in English, Monday first, which the tests
/// compare the English texts of the page with.
#[cfg(test)]
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The button text of an alert card while its full statement is hidden,
/// with the short name of the service that wrote the statement.
pub fn show_statement(source: &str) -> String {
    fl!("alert-show-statement", source = source.to_owned())
}

/// The button text of an alert card while its full statement is shown.
pub fn hide_statement() -> String {
    fl!("alert-hide-statement")
}

/// The English text of [`hide_statement`], which the tests that choose
/// English compare a card's button with.
#[cfg(test)]
pub const HIDE_STATEMENT: &str = "Hide full statement";

/// The label of the description in an alert's full statement, with the
/// short name of the service. The card draws every label of the statement
/// in capitals.
fn source_says(source: &str) -> String {
    fl!("alert-label-what-says", source = source.to_owned())
}

/// How many alert cards are shown before the line that stands for the
/// others, so that a long list of alerts does not push the forecast out of
/// the popup.
pub const CARDS_BEFORE_MORE: usize = 2;

/// The label of the menu entry that shows the settings page, and the title
/// of that page, in English. The menu and the page draw their messages in
/// the language in use; the tests find the English text by this name.
#[cfg(test)]
pub const SETTINGS: &str = "Settings";

/// The label of the button that goes back to the forecast page, in
/// English. The page draws its message in the language in use; the tests
/// find the English text by this name.
#[cfg(test)]
pub const BACK: &str = "Back";

/// The label of the menu entry that shows the About page, in English.
#[cfg(test)]
pub const ABOUT: &str = "About Sundog";

/// The title of the About page, in its top row beside `Back`, in English.
#[cfg(test)]
pub const ABOUT_TITLE: &str = "About";

/// The entries of the menu at the bottom of the forecast page, from top to
/// bottom: the glyph before each label and the page it shows. The label is
/// that of `menu_label`, in the language in use, so the table holds no
/// text that a new entry could copy in English.
pub const MENU: [(&str, Page); 2] = [("gear", Page::Settings), ("info", Page::About)];

/// The label of the menu entry that shows `page`. Each page has its own
/// arm, so that a page added to the menu cannot borrow another's label.
pub fn menu_label(page: Page) -> String {
    match page {
        Page::Settings => fl!("popup-menu-settings"),
        Page::About => fl!("popup-menu-about"),
        // The menu stands on the forecast page and has no entry for it.
        Page::Forecast => String::new(),
    }
}

/// The three pages of the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Forecast,
    Settings,
    About,
}

impl Page {
    /// The page's name in the log line that says the popup is shown.
    pub fn name(self) -> &'static str {
        match self {
            Page::Forecast => "forecast",
            Page::Settings => "settings",
            Page::About => "about",
        }
    }
}

/// The environment variable that opens the popup by itself at start, on
/// the forecast page (`popup`), the settings page (`settings`) or the About
/// page (`about`). It is a test aid: a headless compositor has no pointer
/// to press the button with.
pub const OPEN_VARIABLE: &str = "SUNDOG_OPEN";

/// The page that the start option asks for: none when the variable is
/// unset, and an error with the line to log for a value it does not know.
pub fn start_page(value: Option<&std::ffi::OsStr>) -> Result<Option<Page>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value.to_str() {
        Some("popup") => Ok(Some(Page::Forecast)),
        Some("settings") => Ok(Some(Page::Settings)),
        Some("about") => Ok(Some(Page::About)),
        _ => Err(format!(
            "{OPEN_VARIABLE} is not popup, settings or about and is ignored: {value:?}"
        )),
    }
}

/// Everything the forecast page is computed from.
#[derive(Clone, Copy, Debug)]
pub struct Inputs<'a> {
    /// The forecast to show, when there is one for the configured place.
    pub model: Option<&'a Forecast>,
    pub now: Time,
    pub unit: Unit,
    /// The configured refresh interval, before it is held to its bounds.
    pub refresh_minutes: u32,
    /// The name that the user chose for the place, when there is one.
    pub place_name: Option<&'a str>,
    /// The coordinates of the place as the applet writes them, such as
    /// `39.74,-104.99`, when a place is set.
    pub place: Option<&'a str>,
    /// The error of the last round, when it failed.
    pub error: Option<&'a ProviderError>,
    /// The zone that times and dates are shown in, from `place_zone`.
    pub zone: &'a TimeZone,
    /// The alert list of the place, active alerts or not, once an alert
    /// answer has been read for it.
    pub alerts: Option<&'a AlertList>,
    /// The error of the last alert request, when it failed. It is apart
    /// from `error`, since the forecast and the alerts fail on their own.
    pub alert_error: Option<&'a ProviderError>,
    /// The alert cards of the open popup, which say for each active alert
    /// whether its card is hidden, collapsed or expanded.
    pub cards: &'a AlertCards,
    /// The clock that the times of the page are written on.
    pub clock: Clock,
    /// The mark between the whole part and the decimals of a snow amount.
    pub decimal_mark: DecimalMark,
    /// The latitude and the longitude of the place, from which the icon of
    /// the current conditions draws the sun and the moon where they stand.
    pub coordinates: Option<(f64, f64)>,
    /// What the user has opened on the forecast page while the popup is
    /// open: the pressed day of the row of days and the selected hour of
    /// the hours card.
    pub expansions: Expansions,
    /// Where the alerts of the place come from: the provider that gives
    /// them, or the statement that the place gets none.
    pub alert_source: &'a AlertSource,
    /// The identity of the provider whose forecast `model` is, which gives
    /// the words of the source line and the credit that some providers ask
    /// for next to their data. None takes the plain words.
    pub forecast_provider: Option<&'static str>,
}

/// The source of alerts of a test that does not look at where the alerts
/// come from: none, as with no place.
#[cfg(test)]
pub static NO_ALERT_SOURCE: AlertSource = AlertSource {
    provider: None,
    unsupported: None,
    tooltip_line: None,
};

/// What the user has opened on the forecast page while the popup is open: a
/// pressed day of the row of days opens that day's text and hours under the
/// row, and a selected hour of the hours card opens that hour's text under
/// the card. Each opening of the popup starts with no day pressed and no
/// hour selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Expansions {
    /// The date of the pressed day, whose hours the hours card then shows
    /// in place of the next 24 hours. It is drawn as given: the applet
    /// keeps only a date that the row shows, through `PressedDay::step`.
    pub pressed: Option<Date>,
    /// The start of the selected hour of the hours card, whose text the
    /// page shows under the card. The page shows it only while the strip
    /// has a column of that start, so a stale start shows nothing.
    pub hour: Option<Time>,
}

/// The pressed day of the open popup, as the user left it: no day, or the
/// day of one date of the row of days.
///
/// Only `step` changes it, and `step` is the one place that tests whether
/// a date is in the row. The page is computed from the state as it is,
/// and each scroll of the hours strip or of the body is an effect that
/// `step` gives for its event. Worked out instead after each message, by
/// comparing the day before and after it, the scrolls followed changes
/// that no press made, and a day that the row stopped showing could come
/// back pressed when a later forecast showed its date again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PressedDay {
    /// No day is pressed: the hours card shows the next 24 hours.
    #[default]
    NoDay,
    /// The day of this date is pressed: its column is marked, the hours
    /// card shows its hours, and its text opens under the row.
    Day(Date),
}

/// One column of the row of days, as the pressed day reads it: its date,
/// and whether the forecast has words for that day or its night, which
/// open under the row when the day is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowDay {
    pub date: Date,
    pub has_text: bool,
}

impl ForecastView {
    /// The row of days of this page, as the pressed day reads it; empty
    /// with no forecast.
    pub fn row(&self) -> Vec<RowDay> {
        self.daily
            .iter()
            .map(|day| RowDay {
                date: day.date,
                has_text: day.has_text,
            })
            .collect()
    }

    /// The starts of the columns of the hours strip of this page, which a
    /// selected hour must be one of; empty with no forecast.
    pub fn strip(&self) -> Vec<Time> {
        self.hourly.iter().map(|hour| hour.start).collect()
    }
}

/// What can change the selection of the forecast page: the pressed day,
/// the selected hour, or both. `Selection::step` takes every event, and
/// hands the ones that can change the day on to `PressedDay::step`; a
/// press on an hour or its close changes the hour alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionEvent {
    /// The user pressed the column of this date.
    ColumnPressed(Date),
    /// The user pressed `Back to now`.
    BackToNow,
    /// The forecast page was computed again while the popup is open: at
    /// the open, at each tick, at a new forecast or a change of the
    /// settings, and after every other message. It comes after the other
    /// events of the same message.
    RowComputed,
    /// The forecast page is shown again after another page of the popup.
    PageReturned,
    /// The user pressed the column of the hours strip that starts at this
    /// time, with the pointer, or with Enter or Space while it had the
    /// keyboard focus.
    HourPressed(Time),
    /// Escape closed the text of the selected hour.
    HourClosed,
}

/// Where the strip of the hours moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripScroll {
    /// To the column at which the pressed day's hours open.
    ToDay,
    /// To its left end, the first column.
    ToLeftEnd,
}

/// Where the body of the forecast page moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyScroll {
    /// Far enough to bring the text under the row into view, which opens
    /// at the bottom of the body and can open out of sight.
    TextIntoView,
    /// Far enough to bring the text of the selected hour into view, which
    /// opens under the hours card and can open below the bottom of the
    /// body.
    HourIntoView,
    /// Back to the offset it had when the forecast page was left.
    ToKeptOffset,
}

/// The scrolls that one event of the selection asks for, the strip's
/// first: a change of the pressed day can move both, and a selected hour
/// moves the body to bring its text into view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scrolls {
    pub strip: Option<StripScroll>,
    pub body: Option<BodyScroll>,
}

impl PressedDay {
    /// The pressed date, if any.
    pub fn date(self) -> Option<Date> {
        match self {
            PressedDay::NoDay => None,
            PressedDay::Day(date) => Some(date),
        }
    }

    /// The pressed day after `event`, and the scrolls it asks for. `row` is
    /// the row of days of the page last computed, empty with no forecast;
    /// for a press that is the page computed before the press, which may
    /// no longer be the one the user saw.
    ///
    /// A press on a date that the row does not show changes nothing, since
    /// its column is gone. A computation never presses a day, and drops one
    /// that the row no longer shows for good, so that a later forecast
    /// with that date again finds no day pressed. Only a change made by
    /// the user moves the strip or the body, and the body moves only to
    /// show text that a press opened, never at `Back to now`, at a second
    /// press on the pressed day or at a computation, so that it does not
    /// jump away from what the user reads.
    pub fn step(self, event: SelectionEvent, row: &[RowDay]) -> (PressedDay, Scrolls) {
        let find = |date: Date| row.iter().find(|day| day.date == date);
        let nothing = Scrolls::default();
        let to_left_end = Scrolls {
            strip: Some(StripScroll::ToLeftEnd),
            body: None,
        };
        match (self, event) {
            (state, SelectionEvent::ColumnPressed(date)) => match find(date) {
                None => (state, nothing),
                Some(_) if state == PressedDay::Day(date) => (PressedDay::NoDay, to_left_end),
                Some(day) => (
                    PressedDay::Day(date),
                    Scrolls {
                        strip: Some(StripScroll::ToDay),
                        body: day.has_text.then_some(BodyScroll::TextIntoView),
                    },
                ),
            },
            (PressedDay::Day(_), SelectionEvent::BackToNow) => (PressedDay::NoDay, to_left_end),
            (PressedDay::NoDay, SelectionEvent::BackToNow | SelectionEvent::RowComputed) => {
                (PressedDay::NoDay, nothing)
            }
            (PressedDay::Day(date), SelectionEvent::RowComputed) => match find(date) {
                Some(_) => (self, nothing),
                None => (PressedDay::NoDay, to_left_end),
            },
            // The page is built anew when it comes back, with its strip at
            // the left end and its body at the top; both go back to where
            // they stood, the strip of a pressed day as at its press.
            (PressedDay::Day(_), SelectionEvent::PageReturned) => (
                self,
                Scrolls {
                    strip: Some(StripScroll::ToDay),
                    body: Some(BodyScroll::ToKeptOffset),
                },
            ),
            (PressedDay::NoDay, SelectionEvent::PageReturned) => (
                self,
                Scrolls {
                    strip: None,
                    body: Some(BodyScroll::ToKeptOffset),
                },
            ),
            // The hour is the other part of `Selection`, which handles
            // these; the day never changes with them.
            (_, SelectionEvent::HourPressed(_) | SelectionEvent::HourClosed) => (self, nothing),
        }
    }
}

/// What the user has selected on the forecast page of the open popup: the
/// pressed day and the selected hour, whose text opens under the hours
/// card. The hour is the start of a column of the strip that the day part
/// shows: the next 24 hours, or the pressed day's hours.
///
/// The two change together in `step`, since a press on a day, `Back to
/// now` and a day dropped by a computation each also close the text of
/// the hour. Kept apart, one place could clear the hour while another
/// still showed it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub day: PressedDay,
    pub hour: Option<Time>,
}

impl Selection {
    /// The selection after `event`, and the scrolls it asks for. `row` is
    /// as for `PressedDay::step`; `strip` is the starts of the columns of
    /// the hours strip of the same page.
    ///
    /// A press on a column selects its hour, or closes it when it already
    /// was the selected one; a press on a column that the strip no longer
    /// has changes nothing. A press on a day of the row, `Back to now` and
    /// the drop of the day by a computation close the hour. A computation
    /// keeps the hour only while the new strip still has its column, so
    /// that the text of an hour that ended does not stay open with no
    /// column under it, and it never selects an hour. Only opening or
    /// moving the text moves the body, so that a close leaves the body
    /// where the user reads it.
    pub fn step(
        self,
        event: SelectionEvent,
        row: &[RowDay],
        strip: &[Time],
    ) -> (Selection, Scrolls) {
        let nothing = Scrolls::default();
        let in_strip = |start: Time| strip.contains(&start);
        match event {
            SelectionEvent::HourPressed(start) if !in_strip(start) => (self, nothing),
            SelectionEvent::HourPressed(start) if self.hour == Some(start) => {
                (Selection { hour: None, ..self }, nothing)
            }
            SelectionEvent::HourPressed(start) => (
                Selection {
                    hour: Some(start),
                    ..self
                },
                Scrolls {
                    strip: None,
                    body: Some(BodyScroll::HourIntoView),
                },
            ),
            SelectionEvent::HourClosed => (Selection { hour: None, ..self }, nothing),
            SelectionEvent::ColumnPressed(_)
            | SelectionEvent::BackToNow
            | SelectionEvent::RowComputed
            | SelectionEvent::PageReturned => {
                let (day, scrolls) = self.day.step(event, row);
                let keeps_hour = match event {
                    // A press on a date that the row no longer shows is
                    // dropped whole, the hour included.
                    SelectionEvent::ColumnPressed(date) => {
                        !row.iter().any(|shown| shown.date == date)
                    }
                    SelectionEvent::RowComputed => {
                        day == self.day && self.hour.is_some_and(in_strip)
                    }
                    SelectionEvent::PageReturned => true,
                    _ => false,
                };
                let hour = self.hour.filter(|_| keeps_hour);
                // With no day pressed, `Back to now` is shown only for the
                // hour; it closes the hour and puts the strip back at its
                // left end, as it does for a day.
                let scrolls = if event == SelectionEvent::BackToNow
                    && self.day == PressedDay::NoDay
                    && self.hour.is_some()
                {
                    Scrolls {
                        strip: Some(StripScroll::ToLeftEnd),
                        body: None,
                    }
                } else {
                    scrolls
                };
                (Selection { day, hour }, scrolls)
            }
        }
    }
}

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

/// The forecast page, as plain data with no type of the toolkit, so that a
/// test can compare all of it with an expected page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastView {
    pub header: Header,
    /// The alert section, which comes before the rest of the body whether
    /// there is a forecast or not.
    pub alerts: AlertsView,
    /// The card of the current conditions, with a forecast.
    pub current: Option<CurrentView>,
    /// The title of the hours card: `Next 24 hours`, or the date of the
    /// pressed day, such as `Friday, November 27`.
    pub hours_title: String,
    /// Whether the hours card has the button that goes back to the next 24
    /// hours, which it has while a day is pressed or an hour is selected.
    pub hours_back: bool,
    /// The index of the column of `hourly` that the strip shows at its left
    /// end when it opens: 0 for the next 24 hours, and for a pressed day
    /// its first column of 6 AM or later, so that the night hours lie one
    /// scroll to the left.
    pub hours_open_at: usize,
    /// The columns of the hours card: the next 24 hours, the hour under
    /// way first, or with a day pressed that day's hours from midnight.
    pub hourly: Vec<HourView>,
    /// With a forecast that has no hour to show, the note that says so.
    pub hourly_note: Option<String>,
    /// The card of the selected hour under the hours card, or none when no
    /// hour is selected or the strip no longer shows the selected one.
    pub hour_text: Option<HourText>,
    /// The columns of the row of the days ahead, tomorrow first.
    pub daily: Vec<DayView>,
    /// The text part under the row: the forecast's words for the pressed
    /// day. It is none with no day pressed, and none for a pressed day that
    /// the forecast gives no text, so that the card then shows nothing
    /// under the row rather than an empty part or a note.
    pub daily_text: Option<DailyText>,
    /// With a forecast that has no day left ahead, the note that says so.
    pub daily_note: Option<String>,
    /// The date of the pressed day, or none, as the page was asked for; it
    /// is none with no forecast, which has no row of days.
    pub pressed: Option<Date>,
    /// Without a forecast, the text of the one card of the body: why there
    /// is none.
    pub message: Option<String>,
    /// The clock that the times of the strip are written on. An hour
    /// column is as wide as the widest time that clock can show, so that
    /// the columns keep one width whichever hours the strip holds. The
    /// expected pages of the tests do not hold it.
    #[serde(skip)]
    pub clock: Clock,
}

/// Every text that the top line of a column of the strip can show on
/// `clock`: the start of each hour of a day, `Now`, and each short weekday
/// that marks the first hour of a day.
pub fn strip_times(clock: Clock) -> Vec<String> {
    let midnight = Date::from_days(0).start_at_offset(0);
    let hours = (0..24).map(|hour| time_on(midnight.plus(hour * 3600), &TimeZone::UTC, clock));
    hours
        .chain(std::iter::once(fl!("hour-now")))
        .chain((0..7).map(|day| short_weekday(Date::from_days(day))))
        .collect()
}

/// One column of the strip of the hours ahead, its parts from top to
/// bottom.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HourView {
    /// The start of the hour, which a press on the column selects. The
    /// expected pages of the tests do not hold it.
    #[serde(skip)]
    pub start: Time,
    /// `Now` for the hour under way, else its start on the clock, or for an
    /// hour that starts at midnight the short weekday of the day it starts.
    pub time: String,
    /// Whether the column starts a new day: its hour starts at midnight
    /// where the place is and it is not the hour under way. Its time is
    /// then the weekday, so that the user sees where the next day starts
    /// with no label above the columns.
    pub day_start: bool,
    /// The icon file of the hour's condition, by day or by night.
    pub icon: &'static str,
    /// The temperature without the unit's letter, such as `37°`.
    pub temperature: String,
    /// The chance of precipitation, or none when it is 0 or unknown.
    pub precipitation: Option<String>,
    /// Whether this is the column of the selected hour.
    pub selected: bool,
    /// The spoken name of the column, such as `Tuesday, 10 AM, 36°F, 16%
    /// chance of precipitation`, since its short time and bare degrees say
    /// little when heard alone. The column's button carries it as its
    /// accessible name, and the applet passes the button, with its name,
    /// through the tooltip around the column, so a screen reader says it
    /// for the column.
    pub name: String,
    /// The words of the column's tooltip: the forecast's short words for
    /// the hour.
    pub tooltip: String,
}

/// One column of the row of the days ahead, its parts from top to bottom.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DayView {
    /// The short weekday name of the date.
    pub day: String,
    /// Whether this is the pressed day, whose column is marked.
    pub marked: bool,
    /// The date the column stands for, which a press on the column sends.
    /// The expected files, the pages under `tests/data/expected/` that the
    /// tests compare with, leave it out, since the weekday already names
    /// the day.
    #[serde(skip)]
    pub date: Date,
    /// Whether the forecast has words for the day or its night, which a
    /// press on the column opens under the row. The expected files leave
    /// it out, since they hold the text part itself.
    #[serde(skip)]
    pub has_text: bool,
    /// The day's icon file, always the daytime one.
    pub icon: &'static str,
    /// The words shown when the pointer rests on the icon: the name of the
    /// day's condition, or the provider's own words for it, the same words
    /// the panel's tooltip uses.
    pub tooltip: String,
    /// The high and the low without the unit's letter.
    pub high: String,
    pub low: String,
    /// The chance of precipitation, or none when it is 0 or unknown.
    pub precipitation: Option<String>,
    /// Where the day's range lies among the ranges of the days shown, or
    /// none for a day without its high or its low.
    pub bar: Option<Bar>,
}

/// The bar of a day's range on the track under its high and low. The track
/// spans the lowest to the highest temperature of the days shown; `left`
/// and `right` are the parts of it, from 0 to 1, that the bar leaves free
/// at each end.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub left: f64,
    pub right: f64,
}

/// The text part of the card of the days: the forecast's own words for the
/// pressed day, drawn under the row with a point under that day's column.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DailyText {
    /// The index in `daily` of the pressed column, under which the point
    /// is drawn.
    pub under: usize,
    /// The day period and then the night period, each only when the
    /// forecast has its text; never empty.
    pub periods: Vec<TextPeriod>,
}

/// One period of the text part: its name on a line of its own, then the
/// forecast's text of it, unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TextPeriod {
    pub name: String,
    pub text: String,
}

/// The top of the forecast page: which place, and whether its data needs a
/// warning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Header {
    pub place: String,
    /// With a forecast whose last round failed or whose data is too old,
    /// the one line that says so. Fresh data, and a page with no forecast,
    /// have none: the age is in the tile `Updated`, and the card of a page
    /// with no forecast says why.
    pub warning: Option<String>,
}

/// The card of the current conditions: the large icon with the temperature
/// and the condition, today's high and low, the tiles of the values and
/// the line that says where the values come from. A forecast with no
/// current conditions has the icon of an unknown condition, an unknown
/// temperature, a note in place of the condition and the tile `Updated`
/// alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CurrentView {
    /// The icon file of the conditions at now, with the sun and the moon
    /// where they stand at the place.
    pub icon: &'static str,
    pub temperature: String,
    pub condition: String,
    /// `High 52°` and `Low 26°`, from the forecast of today at the place.
    /// In the evening the first day of the forecast is tomorrow, and both
    /// are left out, so that tomorrow's values never read as today's.
    pub high: Option<String>,
    pub low: Option<String>,
    pub tiles: Vec<Tile>,
    /// Where the values come from: a station's measurement or the forecast
    /// of the hour, with its time, and the provider's credit after it when
    /// the provider asks for one.
    pub source: Option<String>,
    /// The part of the source line that is a link, as its text, which ends
    /// the line, and the address it opens. Only a line with a credit has
    /// one, and it stays whatever the warning line says, since the credit
    /// belongs next to the data for as long as the data is shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_link: Option<(String, &'static str)>,
}

/// One tile of the card of the current conditions: a small glyph and a
/// label over the value, and a second line under it where there is one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tile {
    /// The name of the glyph, as `icons::glyphs::bytes` takes it.
    pub glyph: &'static str,
    pub label: String,
    pub value: String,
    /// The gust under the wind's speed.
    pub sub: Option<String>,
}

/// The alert block, first in the body of the forecast page. It has no
/// heading, since each card says what it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AlertsView {
    /// Whether the block is shown: with a place, while at least one alert
    /// is active or the last alert request failed. With no active alert
    /// there is nothing in its place, not even a note that says so.
    pub shown: bool,
    /// A card for each active alert, the most serious first, the hidden
    /// ones among them.
    pub cards: Vec<AlertCard>,
    /// The line under the first cards that stands for the hidden ones,
    /// such as `and 3 more alerts`, while some are hidden.
    pub more: Option<String>,
    /// After a failed alert request, the line that says why, under the
    /// cards of the alert list kept from before, or alone.
    pub error: Option<String>,
    /// For a place that gets no alerts from any provider, the mark beside
    /// the place name that says so. It never shows with an alert error:
    /// alerts that could not be read are not alerts that do not exist.
    pub unsupported: Option<Unsupported>,
}

/// The mark of a place that gets no alerts: its glyph, and the statement
/// that its tooltip shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unsupported {
    pub glyph: &'static str,
    pub tooltip: String,
}

/// The glyph of the mark of a place that gets no alerts, a bell struck
/// through.
pub const UNSUPPORTED_GLYPH: &str = "bell-off";

/// One active alert, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlertCard {
    /// The service's ID of the alert, which keeps a card open or closed
    /// across new alert lists.
    pub id: String,
    pub title: String,
    /// The text of the chip on the right of the title, such as `Severity:
    /// Moderate`.
    pub level: String,
    pub tint: Tint,
    /// The line under the title that says what the alert is.
    pub what: Option<String>,
    /// `Until <time>`, with `From <time> · ` before it while the alert has
    /// not started yet.
    pub when: String,
    /// Whether the full statement is shown below the time line.
    pub expanded: bool,
    /// Whether the card waits behind the line of the others.
    pub hidden: bool,
    /// The text of the button: what a press on it will do.
    pub button: String,
    pub statement: Statement,
}

/// The colours of an alert card, by its level: the two most serious levels
/// share one and the middle level has its own, so that the colour alone
/// tells how urgent a card is; the two lowest look like the other cards of
/// the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tint {
    Destructive,
    Warning,
    Plain,
}

/// The full statement of an alert, each part empty or `None` when the alert
/// does not give it, and left out of the card then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statement {
    /// The label of the description, which names the service.
    #[serde(skip)]
    pub description_label: String,
    pub headline: Option<String>,
    /// What the service says, one text per paragraph.
    pub description: Vec<String>,
    /// What to do, one text per paragraph.
    pub instruction: Vec<String>,
    /// The table of times: `From` with the start when there is one, `Until`
    /// always, `Issued` when the alert was sent at a known time.
    pub times: Vec<(String, String)>,
    pub area: Option<String>,
    /// `Issued by <sender>`, when the alert names its sender.
    pub issued_by: Option<String>,
}

/// The forecast page for these inputs.
pub fn forecast_view(inputs: &Inputs) -> ForecastView {
    let header = header(inputs);
    let alerts = alerts_view(inputs);
    match inputs.model {
        Some(model) => {
            // The place's date of now, not the UTC date: in the evening west
            // of Greenwich the UTC date is already tomorrow's.
            let today = date_in(inputs.now, inputs.zone);
            let days = days_ahead(model, inputs.now, today);
            // The pressed day is taken as it is: the applet drops a date
            // that the row does not show when it gets the row.
            let pressed = inputs.expansions.pressed;
            let hours = hours_card(model, inputs, pressed);
            let bars = bars(&days);
            let daily = days
                .iter()
                .zip(bars)
                .map(|(entry, bar)| day_view(entry, pressed, inputs.unit, bar))
                .collect();
            let daily_text = daily_text(&days, pressed);
            ForecastView {
                header,
                alerts,
                current: Some(current_view(model, inputs)),
                hours_title: hours.title,
                // `Back to now` also closes a selected hour, so it shows
                // while the strip shows that hour, with no day pressed too.
                hours_back: pressed.is_some() || hours.hour_text.is_some(),
                hours_open_at: hours.open_at,
                hourly_note: hours.columns.is_empty().then(|| fl!("hour-none")),
                hourly: hours.columns,
                hour_text: hours.hour_text,
                daily_note: days.is_empty().then(|| fl!("popup-days-none")),
                daily,
                daily_text,
                pressed,
                message: None,
                clock: inputs.clock,
            }
        }
        // With no forecast there is no row of days, so no day is pressed.
        None => ForecastView {
            header,
            alerts,
            current: None,
            hours_title: hours_title(),
            hours_back: false,
            hours_open_at: 0,
            hourly: Vec::new(),
            hourly_note: None,
            hour_text: None,
            daily: Vec::new(),
            daily_text: None,
            daily_note: None,
            pressed: None,
            message: Some(no_forecast_message(inputs)),
            clock: inputs.clock,
        },
    }
}

/// Why there is no forecast to show: no place is set, the first round has
/// not ended yet, or the last round failed.
fn no_forecast_message(inputs: &Inputs) -> String {
    if inputs.place.is_none() {
        fl!("popup-no-model-no-place")
    } else if let Some(error) = inputs.error {
        view::error_message(error)
    } else {
        fl!("panel-waiting")
    }
}

/// Whether the line that stands for the alert cards after the second was
/// pressed in this opening of the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardBlock {
    /// Not pressed: with three active alerts or more, the cards after the
    /// second are hidden behind the line.
    Stands,
    /// Pressed: every card is shown and there is no line, whatever the
    /// count, until the popup closes.
    AllShown,
}

/// How the card of one active alert is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardState {
    /// Behind the line of the others; not drawn at all.
    Hidden,
    /// Drawn without its full statement.
    Collapsed,
    /// Drawn with its full statement in place.
    Expanded,
}

/// The alert cards of one opening of the popup: whether the line of the
/// others was pressed, and the state of the card of each active alert, by
/// its ID and in the order in which the cards are shown.
///
/// This is the one place that decides whether a card is hidden or
/// expanded; the view only reads it. When the view, the handler of a press
/// and the computation of the page each decided it, a card that a new list
/// had moved behind the line could come back expanded after a press on
/// the line, with a statement the user never opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertCards {
    pub block: CardBlock,
    /// One card for each active alert of the last list computed. An alert
    /// that is not in that list has no card, so its state is forgotten.
    pub cards: Vec<(String, CardState)>,
}

/// What can change the alert cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardsEvent {
    /// A press on the collapsed card of this alert, or on the top line of
    /// its expanded card.
    CardPressed(String),
    /// A press on `Hide full statement` of the card of this alert.
    HidePressed(String),
    /// A press on the line that stands for the hidden cards.
    LinePressed,
    /// The forecast page is about to be computed: the IDs of the alerts
    /// active at its time, in the order of their cards, none with no place
    /// or no alert list.
    ListComputed(Vec<String>),
}

impl AlertCards {
    /// The cards at each new opening: the line not pressed and no card,
    /// until the first list is computed.
    pub const START: AlertCards = AlertCards {
        block: CardBlock::Stands,
        cards: Vec::new(),
    };

    /// The state of the card of this alert, none when it has no card.
    pub fn state(&self, id: &str) -> Option<CardState> {
        self.cards
            .iter()
            .find(|(card, _)| card == id)
            .map(|&(_, state)| state)
    }

    /// The cards after `event`, and the ID of the alert whose full
    /// statement the user has just opened, if any. Only a press that
    /// expands a collapsed card opens one: the line, a collapse or the
    /// clock never count as reading an alert.
    pub fn step(&self, event: CardsEvent) -> (AlertCards, Option<String>) {
        let mut next = self.clone();
        match event {
            CardsEvent::CardPressed(id) => {
                // A hidden card or an alert that ended is not on screen, so
                // a press that arrives late changes nothing.
                match next.card_mut(&id) {
                    Some(state @ CardState::Collapsed) => {
                        *state = CardState::Expanded;
                        return (next, Some(id));
                    }
                    Some(state @ CardState::Expanded) => *state = CardState::Collapsed,
                    Some(CardState::Hidden) | None => {}
                }
            }
            CardsEvent::HidePressed(id) => {
                if let Some(state @ CardState::Expanded) = next.card_mut(&id) {
                    *state = CardState::Collapsed;
                }
            }
            CardsEvent::LinePressed => {
                // The cards it shows come up collapsed, so that the line
                // never opens a statement.
                next.block = CardBlock::AllShown;
                for (_, state) in &mut next.cards {
                    if *state == CardState::Hidden {
                        *state = CardState::Collapsed;
                    }
                }
            }
            CardsEvent::ListComputed(ids) => {
                // A card keeps its state by its ID while it stays shown, so
                // the statement the user reads stays open through the tick
                // of the clock. A card that goes behind the line forgets
                // that it was expanded, and a new or uncovered one starts
                // collapsed.
                next.cards = ids
                    .into_iter()
                    .enumerate()
                    .map(|(index, id)| {
                        let state = if next.block == CardBlock::Stands && index >= CARDS_BEFORE_MORE
                        {
                            CardState::Hidden
                        } else {
                            match self.state(&id) {
                                Some(CardState::Expanded) => CardState::Expanded,
                                _ => CardState::Collapsed,
                            }
                        };
                        (id, state)
                    })
                    .collect();
            }
        }
        (next, None)
    }

    fn card_mut(&mut self, id: &str) -> Option<&mut CardState> {
        self.cards
            .iter_mut()
            .find(|(card, _)| card == id)
            .map(|(_, state)| state)
    }
}

/// The IDs of the alerts whose cards the forecast page shows at `now`, in
/// order: none with no place, as the page then shows no alert block.
///
/// Of two alerts with one ID only the first is listed. The page finds the
/// alert of each card by its ID, so two cards of one ID would both draw the
/// first alert. The reader of a service's answer already drops such a
/// copy; this keeps the page right for a list that did not pass through
/// that reader.
pub fn listed_ids(alerts: Option<&AlertList>, place: Option<&str>, now: Time) -> Vec<String> {
    match (alerts, place) {
        (Some(list), Some(_)) => {
            let mut seen = BTreeSet::new();
            list.active(now)
                .into_iter()
                .map(|alert| alert.id.clone())
                .filter(|id| seen.insert(id.clone()))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The alert block: a card for each alert that the cards' state holds,
/// drawn as that state says, the line that stands for the hidden cards,
/// and then the line of a failed alert request. With an error and no card,
/// the block is that line alone; with neither, there is no block.
fn alerts_view(inputs: &Inputs) -> AlertsView {
    if inputs.place.is_none() {
        return AlertsView::default();
    }
    let active = inputs
        .alerts
        .map_or_else(Vec::new, |list| list.active(inputs.now));
    // The cards follow the state, which the applet computed from the same
    // list at the same time; an alert of the state that is no longer
    // active has nothing left to draw.
    let cards: Vec<(&Alert, CardState)> = inputs
        .cards
        .cards
        .iter()
        .filter_map(|(id, state)| {
            let alert = active.iter().find(|alert| alert.id == *id)?;
            Some((*alert, *state))
        })
        .collect();
    let error = inputs
        .alert_error
        .map(|error| alert_error_line(error, inputs));
    if cards.is_empty() && error.is_none() {
        let unsupported = inputs.alert_source.unsupported.as_ref();
        return AlertsView {
            unsupported: unsupported.map(|statement| Unsupported {
                glyph: UNSUPPORTED_GLYPH,
                tooltip: statement.clone(),
            }),
            ..AlertsView::default()
        };
    }
    let source = inputs.alerts.map_or("", |list| list.source);
    let others = cards
        .iter()
        .filter(|(_, state)| *state == CardState::Hidden)
        .count();
    let cards = cards
        .into_iter()
        .map(|(alert, state)| alert_card(alert, source, state, inputs))
        .collect();
    AlertsView {
        shown: true,
        cards,
        more: (others > 0).then(|| more_line(others)),
        error,
        unsupported: None,
    }
}

/// The line that stands for the hidden cards.
pub fn more_line(others: usize) -> String {
    match others {
        1 => fl!("alert-more-one"),
        n => fl!("alert-more", n = n.to_string()),
    }
}

/// The line of a failed alert request, which names the error as the
/// forecast's warning line does. After a network failure it says since
/// when, from the alert list that is still held; with no list held there
/// is no time to give.
fn alert_error_line(error: &ProviderError, inputs: &Inputs) -> String {
    let last_good = inputs.alerts.map(|list| list.fetched_at);
    fl!(
        "alert-error",
        message = message_since(error, last_good, inputs)
    )
}

/// The card of an active alert, from the service named `source`, drawn as
/// its state in the alert cards says.
fn alert_card(alert: &Alert, source: &str, state: CardState, inputs: &Inputs) -> AlertCard {
    let time = |at: Time| alert_time(at, inputs.zone, inputs.clock);
    // An alert whose event has no end runs until further notice. The
    // message's expiry is not shown in its place: it says when the service
    // stops sending the message, not when the weather ends.
    let until = alert.end.map(time);
    // The start is shown only before the alert starts: once it is under
    // way, only its end still matters to the reader.
    let start = alert.start.filter(|start| *start > inputs.now).map(time);
    let when = match (start, &until) {
        (Some(start), Some(end)) => fl!("alert-from-until", start = start, end = end.clone()),
        (Some(start), None) => fl!("alert-from-until-further", start = start),
        (None, Some(end)) => fl!("alert-until", end = end.clone()),
        (None, None) => fl!("alert-until-further"),
    };
    let expanded = state == CardState::Expanded;
    let hidden = state == CardState::Hidden;
    let mut times = Vec::with_capacity(3);
    times.extend(
        alert
            .start
            .map(|start| (fl!("alert-when-from"), time(start))),
    );
    times.push((
        fl!("alert-when-until"),
        until.unwrap_or_else(|| fl!("alert-when-further")),
    ));
    times.extend(
        alert
            .sent
            .map(|sent| (fl!("alert-when-issued"), time(sent))),
    );
    AlertCard {
        id: alert.id.clone(),
        title: alert.title.clone(),
        level: level_text(alert.level),
        tint: tint(alert.level),
        what: alert.what.clone(),
        when,
        expanded,
        hidden,
        button: if expanded {
            hide_statement()
        } else {
            show_statement(source)
        },
        statement: Statement {
            description_label: source_says(source),
            headline: alert.headline.clone(),
            description: alert.description.clone(),
            instruction: alert.instruction.clone(),
            times,
            area: alert.area.clone(),
            issued_by: alert
                .sender
                .as_ref()
                .map(|sender| fl!("alert-issued-by", sender = sender.clone())),
        },
    }
}

/// The tint of a card of this level.
pub fn tint(level: Level) -> Tint {
    match level {
        Level::Extreme | Level::Severe => Tint::Destructive,
        Level::Moderate => Tint::Warning,
        Level::Minor | Level::Unknown => Tint::Plain,
    }
}

/// The text of the chip of an alert card for a level. It names what the
/// level measures, since a bare `Moderate` or `Minor` beside a title can be
/// read as the size of the event rather than how serious the alert is.
pub fn level_text(level: Level) -> String {
    match level {
        Level::Extreme => fl!("alert-severity-extreme"),
        Level::Severe => fl!("alert-severity-severe"),
        Level::Moderate => fl!("alert-severity-moderate"),
        Level::Minor => fl!("alert-severity-minor"),
        Level::Unknown => fl!("alert-severity-unknown"),
    }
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
fn local_time(time: Time, zone: &TimeZone) -> Option<DateTime> {
    let instant = Timestamp::from_second(time.unix()).ok()?;
    Some(zone.to_datetime(instant))
}

/// The contents of the hours card apart from its note, with the card of
/// the selected hour under it.
struct HoursCard {
    title: String,
    open_at: usize,
    columns: Vec<HourView>,
    hour_text: Option<HourText>,
}

/// The hours card: with no day pressed the next 24 hours under their own
/// title, opened at the hour under way; with a day pressed that day's
/// hours under its date, opened at its morning.
fn hours_card(model: &Forecast, inputs: &Inputs, pressed: Option<Date>) -> HoursCard {
    let Some(date) = pressed else {
        let hours = hourly_columns(model, inputs);
        return HoursCard {
            title: hours_title(),
            open_at: 0,
            columns: hour_views(&hours, inputs),
            hour_text: selected_hour(&hours, inputs),
        };
    };
    // The date of an hour is its date where the place is: by the UTC date,
    // the evening hours of a day west of Greenwich would fall on the next.
    let mut hours: Vec<&HourlyEntry> = model
        .hourly
        .entries
        .iter()
        .filter(|entry| date_in(entry.start, inputs.zone) == Some(date))
        .collect();
    hours.sort_by_key(|entry| entry.start);
    // With no hour from the morning on, as when the forecast ends before
    // it, the strip opens at its left end.
    let open_at = hours
        .iter()
        .position(|entry| hour_in(entry.start, inputs.zone).is_some_and(|hour| hour >= MORNING))
        .unwrap_or(0);
    HoursCard {
        title: long_date(date),
        open_at,
        columns: hour_views(&hours, inputs),
        hour_text: selected_hour(&hours, inputs),
    }
}

/// The columns of the strip for the hours `hours`, in their order.
fn hour_views(hours: &[&HourlyEntry], inputs: &Inputs) -> Vec<HourView> {
    hours.iter().map(|entry| hour_view(entry, inputs)).collect()
}

/// The card of the selected hour, when the strip of `hours` has a column
/// of its start. A selected hour that the strip no longer shows, because
/// it ended or a new forecast lacks it, gives no card rather than the text
/// of an hour the user cannot see.
fn selected_hour(hours: &[&HourlyEntry], inputs: &Inputs) -> Option<HourText> {
    let start = inputs.expansions.hour?;
    let under = hours.iter().position(|entry| entry.start == start)?;
    let entry = hours[under];
    Some(HourText {
        start,
        under,
        title: hour_text::title(start, inputs.zone, inputs.clock),
        text: hour_text::text(entry, inputs.unit, inputs.decimal_mark),
    })
}

/// The hour of the day at which the strip of a pressed day opens, so that
/// the hours that the user is likely to want are in view at the press.
const MORNING: i8 = 6;

/// The title of the hours card for a pressed day: the weekday and the
/// month in full and the day of the month, such as `Friday, November 27`.
pub fn long_date(date: Date) -> String {
    fl!(
        "hour-day-title",
        weekday = date.weekday_words(),
        month = date.month_words(),
        day = date.day.to_string()
    )
}

/// The hours of the strip of the hours ahead: the first hours, in time
/// order, that have not ended at now. Hours that ended are left out, so
/// that a forecast kept from long ago shows fewer columns rather than stale
/// ones.
fn hourly_columns<'a>(model: &'a Forecast, inputs: &Inputs) -> Vec<&'a HourlyEntry> {
    let mut ahead: Vec<&HourlyEntry> = model
        .hourly
        .entries
        .iter()
        .filter(|entry| entry.end > inputs.now)
        .collect();
    ahead.sort_by_key(|entry| entry.start);
    ahead.truncate(HOURLY_COLUMNS);
    ahead
}

/// One column of the strip. The values are the hour's own, not those of the
/// current conditions, and its icon is the plain file of its condition by
/// day or by night: an hour ahead does not show where the moon stands. The
/// hour under way keeps `Now` also when it starts at midnight: the strip
/// starts there, so there is no earlier day to set it apart from.
fn hour_view(entry: &HourlyEntry, inputs: &Inputs) -> HourView {
    let under_way = entry.start <= inputs.now;
    let day_start = !under_way && starts_day(entry.start, inputs.zone);
    let time = if under_way {
        fl!("hour-now")
    } else if day_start {
        // The weekday also on the 24-hour clock, in place of `00:00`.
        date_in(entry.start, inputs.zone).map_or_else(String::new, short_weekday)
    } else {
        time_on(entry.start, inputs.zone, inputs.clock)
    };
    HourView {
        start: entry.start,
        time,
        day_start,
        icon: icons::entry(entry.condition, entry.is_day),
        temperature: degrees(entry.temperature_c, inputs.unit),
        precipitation: chance(entry.precip_chance_pct),
        selected: inputs.expansions.hour == Some(entry.start),
        name: hour_text::name(entry, inputs.zone, inputs.clock, inputs.unit),
        tooltip: hour_text::tooltip(entry),
    }
}

/// Whether `time` is midnight in `zone`, the start of a day there.
fn starts_day(time: Time, zone: &TimeZone) -> bool {
    local_time(time, zone)
        .is_some_and(|local| local.hour() == 0 && local.minute() == 0 && local.second() == 0)
}

/// The hour of the day of `time` in `zone`, from 0 to 23. A time too far
/// from the present for the zone database has none.
fn hour_in(time: Time, zone: &TimeZone) -> Option<i8> {
    local_time(time, zone).map(|local| local.hour())
}

/// The days that the row of days shows: the first days, in date
/// order, that have not ended at `now` and are after `today`, the place's
/// date of now. Today is left out because the card of the current
/// conditions already gives its high and low, so the row starts tomorrow.
/// As with the hours, a day that ended is left out rather than shown as if
/// it were still ahead. The date is needed besides the end: a day of the
/// forecast ends at 6 AM of the next day, so after midnight yesterday and
/// today have both not ended yet.
fn days_ahead(model: &Forecast, now: Time, today: Option<Date>) -> Vec<&DailyEntry> {
    let mut ahead: Vec<&DailyEntry> = model
        .daily
        .entries
        .iter()
        .filter(|entry| entry.end > now && today.is_none_or(|today| entry.date > today))
        .collect();
    ahead.sort_by_key(|entry| entry.date);
    ahead.truncate(DAILY_COLUMNS);
    ahead
}

/// One column of the row of the days, marked when its date is `pressed`.
fn day_view(entry: &DailyEntry, pressed: Option<Date>, unit: Unit, bar: Option<Bar>) -> DayView {
    DayView {
        // The short weekday names each day of the row. Tomorrow has its
        // weekday too: `Tomorrow` would not fit a fifth of the row.
        day: short_weekday(entry.date),
        marked: pressed == Some(entry.date),
        date: entry.date,
        has_text: entry.day_text.is_some() || entry.night_text.is_some(),
        // A day's icon is always the daytime one: the column stands for the
        // whole day, not for the hour that is under way.
        icon: icons::entry(entry.condition, true),
        // The tooltip of the icon is the name of the day's condition, or
        // the provider's own words for it. The words never come from the
        // icon's file name or the forecast's longer text of the day, so
        // that without the provider's words one icon always has the same
        // words, and the words tell every icon from the others.
        tooltip: view::condition_words(entry.condition, entry.condition_text.as_deref()),
        high: degrees(entry.temp_high_c, unit),
        low: degrees(entry.temp_low_c, unit),
        precipitation: chance(entry.precip_chance_pct),
        bar,
    }
}

/// The bar of each of `days`, in the same order. The scale runs from the
/// lowest to the highest of every high and low the days have, in °C as the
/// forecast holds them: a scale of rounded values would move a bar by up
/// to half a degree, and differently in each unit.
fn bars(days: &[&DailyEntry]) -> Vec<Option<Bar>> {
    let values = days
        .iter()
        .flat_map(|entry| [entry.temp_high_c, entry.temp_low_c])
        .flatten();
    let lowest = values.clone().fold(f64::INFINITY, f64::min);
    let highest = values.fold(f64::NEG_INFINITY, f64::max);
    let span = highest - lowest;
    days.iter()
        .map(|entry| {
            let (high, low) = (entry.temp_high_c?, entry.temp_low_c?);
            // With every value the same, the one bar fills the track.
            Some(if span > 0.0 {
                Bar {
                    left: (low - lowest) / span,
                    right: (highest - high) / span,
                }
            } else {
                Bar {
                    left: 0.0,
                    right: 0.0,
                }
            })
        })
        .collect()
}

/// The text part of the pressed day among `days`, the columns of the row,
/// or none with no day pressed or when the forecast has neither a day text
/// nor a night text for it. The day period is named by its full weekday,
/// and the night period by the forecast's own name for that night, or
/// `Night` when it gives none: a weekday alone there would read as the
/// day. A forecast with no text at all, as from a provider that sends
/// only numbers, gets no words made up for it.
fn daily_text(days: &[&DailyEntry], pressed: Option<Date>) -> Option<DailyText> {
    let under = days.iter().position(|entry| Some(entry.date) == pressed)?;
    let entry = days[under];
    let mut periods = Vec::with_capacity(2);
    if let Some(text) = &entry.day_text {
        periods.push(TextPeriod {
            name: entry.date.weekday_words(),
            text: text.clone(),
        });
    }
    if let Some(text) = &entry.night_text {
        periods.push(TextPeriod {
            name: entry
                .night_name
                .clone()
                .unwrap_or_else(|| fl!("popup-period-night")),
            text: text.clone(),
        });
    }
    (!periods.is_empty()).then_some(DailyText { under, periods })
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
fn short_month(date: Date) -> String {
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

/// The header. The place line prefers the name the user chose, then the
/// town the forecast names, then the bare coordinates. The warning line
/// joins a failed round and data too old into one line, so that the header
/// never grows by more than one line.
fn header(inputs: &Inputs) -> Header {
    let place = place_line(inputs.place_name, inputs.model, inputs.place);
    let warning = inputs.model.and_then(|model| {
        let too_old = view::too_old(model, inputs.now, inputs.refresh_minutes);
        let message = |error| message_since(error, Some(model.fetched_at()), inputs);
        match (inputs.error, too_old) {
            (Some(error), true) => Some(fl!("popup-warning-error-stale", message = message(error))),
            (Some(error), false) => Some(message(error)),
            (None, true) => Some(stale_words(model.age_seconds(inputs.now))),
            (None, false) => None,
        }
    });
    Header { place, warning }
}

/// The message of a failed round in a line that can say since when the
/// service could not be reached. After a network failure the time of the
/// last good answer, `last_good`, follows the message; the other failures
/// keep their bare message, as does a network failure with nothing
/// received before it.
fn message_since(error: &ProviderError, last_good: Option<Time>, inputs: &Inputs) -> String {
    match (error, last_good) {
        (ProviderError::Network, Some(at)) => fl!(
            "panel-error-network-since",
            when = since_time(at, inputs.now, inputs.zone, inputs.clock)
        ),
        _ => view::error_message(error),
    }
}

/// The time of the last good answer, `answer`, as the reader at `now`
/// needs it: the time alone on the same date, the short weekday before it
/// 1 to 6 days before, and the month and the day 7 days or more before,
/// where a weekday would name two different days. Both dates are taken in
/// `zone`, so that an evening answer stays "today" until midnight at the
/// place rather than until midnight UTC. A later date than now, which only
/// a clock moved back gives, also shows the time alone.
pub fn since_time(answer: Time, now: Time, zone: &TimeZone, on: Clock) -> String {
    let time = time_on(answer, zone, on);
    let (Some(day), Some(today)) = (date_in(answer, zone), date_in(now, zone)) else {
        return time;
    };
    match today.to_days() - day.to_days() {
        ..=0 => time,
        1..=6 => fl!(
            "popup-since-weekday",
            weekday = short_weekday(day),
            time = time
        ),
        _ => fl!(
            "popup-since-date",
            month = short_month(day),
            day = day.day.to_string(),
            time = time
        ),
    }
}

/// The line that names the place, on the forecast page and the settings
/// page: the name the user chose, else the town the forecast names, else
/// the coordinates, else `No place set`.
pub fn place_line(
    place_name: Option<&str>,
    model: Option<&Forecast>,
    place: Option<&str>,
) -> String {
    place_name
        .map(str::to_owned)
        .or_else(|| model.and_then(|m| m.nearby.clone()))
        .or_else(|| place.map(str::to_owned))
        .unwrap_or_else(|| fl!("panel-no-place"))
}

/// The age of the data with the word that follows it: `just now` under a
/// minute, else `12 min ago`, `5 h ago` or `3 d ago`, so that no text
/// reads "just now ago".
pub fn age_words(seconds: i64) -> String {
    if seconds < 60 {
        return fl!("popup-age-just-now");
    }
    let (count, unit) = view::age_steps(seconds);
    let n = count.to_string();
    match unit {
        view::AgeUnit::Minutes => fl!("popup-age-minutes", n = n),
        view::AgeUnit::Hours => fl!("popup-age-hours", n = n),
        view::AgeUnit::Days => fl!("popup-age-days", n = n),
    }
}

/// The warning line of data too old after rounds that succeeded: `Out of
/// date, updated 3 h ago`, by the same steps as `age_words`. Each step is a
/// whole sentence of its own, so that a language can word it as it needs.
fn stale_words(seconds: i64) -> String {
    if seconds < 60 {
        return fl!("popup-warning-stale-just-now");
    }
    let (count, unit) = view::age_steps(seconds);
    let n = count.to_string();
    match unit {
        view::AgeUnit::Minutes => fl!("popup-warning-stale-minutes", n = n),
        view::AgeUnit::Hours => fl!("popup-warning-stale-hours", n = n),
        view::AgeUnit::Days => fl!("popup-warning-stale-days", n = n),
    }
}

/// The card of the current conditions of `model` at the inputs' now.
fn current_view(model: &Forecast, inputs: &Inputs) -> CurrentView {
    let unit = inputs.unit;
    let (high, low) = todays_range(model, inputs);
    let updated = Tile {
        glyph: "clock",
        label: fl!("popup-tile-updated"),
        value: age_words(model.age_seconds(inputs.now)),
        sub: None,
    };
    let Some(current) = model.current.as_ref() else {
        return CurrentView {
            icon: icons::UNKNOWN,
            temperature: temperature(None, unit),
            condition: fl!("popup-no-current"),
            high,
            low,
            tiles: vec![updated],
            source: None,
            source_link: None,
        };
    };
    let time = time_on(current.time, inputs.zone, inputs.clock);
    let words = source_words(inputs.forecast_provider);
    // The credit is written once in the language in use, so that the text
    // of the link is the same as the end of the line it is found in.
    let credit = words
        .credit
        .map(|credit| ((credit.words)(), credit.address));
    // Each kind of line is one message, the credit inside it, so that a
    // language never has to join pieces of one sentence. Only a provider
    // that asks for a credit gives its current conditions from its forecast
    // model, and it has no stations, so a measurement has no credit.
    let source = match (current.source, &current.station, &credit) {
        (Source::Observation, Some(station), _) => fl!(
            "popup-source-measured",
            station = station.clone(),
            time = time
        ),
        // A measurement always names its station; without one, the time is
        // still worth showing.
        (Source::Observation, None, _) => fl!("popup-source-measured-no-station", time = time),
        (Source::Forecast, _, Some((credit, _))) => {
            fl!("popup-source-model", time = time, credit = credit.clone())
        }
        (Source::Forecast, _, None) => fl!("popup-source-forecast", time = time),
    };
    let tile = |glyph, label, value| Tile {
        glyph,
        label,
        value,
        sub: None,
    };
    let wind = wind_tile(
        current.wind_speed_kmh,
        current.wind_direction_deg,
        current.wind_gust_kmh,
        unit,
    );
    CurrentView {
        // The same file as the panel's at the same moment, so that the
        // popup and the panel never show two skies.
        icon: view::current_file(current, inputs.coordinates, inputs.now),
        temperature: temperature(current.temperature_c, unit),
        // The tooltip's words for the condition, without the moon's phase
        // or the sunrise that the tooltip adds: the icon beside it shows
        // those.
        condition: view::condition_words(current.condition, current.condition_text.as_deref()),
        high,
        low,
        tiles: vec![
            tile(
                "thermometer",
                fl!("popup-tile-feels-like"),
                temperature(current.feels_like_c, unit),
            ),
            wind,
            tile(
                "drop",
                fl!("popup-tile-humidity"),
                percent_value(current.humidity_pct),
            ),
            tile(
                "umbrella",
                fl!("popup-tile-precipitation"),
                percent_value(current.precip_chance_pct),
            ),
            tile(
                "snowflake",
                fl!("popup-tile-snow"),
                snow_value(current.snow_mm, unit, inputs.decimal_mark),
            ),
            updated,
        ],
        source: Some(source),
        source_link: credit,
    }
}

/// `High <t>` and `Low <t>` of the day of the forecast whose date is today
/// at the place, or neither when the forecast has no such day.
fn todays_range(model: &Forecast, inputs: &Inputs) -> (Option<String>, Option<String>) {
    let today = date_in(inputs.now, inputs.zone);
    let Some(day) = model
        .daily
        .entries
        .iter()
        .find(|day| Some(day.date) == today)
    else {
        return (None, None);
    };
    (
        Some(fl!(
            "popup-high",
            temp = degrees(day.temp_high_c, inputs.unit)
        )),
        Some(fl!(
            "popup-low",
            temp = degrees(day.temp_low_c, inputs.unit)
        )),
    )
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

/// The wind's tile: its value, and the gust as the second line `gusts 45
/// mph` when there is one. A gust with no speed has no line, since the
/// tile then says `--` and a gust under it would read as the speed.
fn wind_tile(
    speed_kmh: Option<f64>,
    direction: Option<f64>,
    gust_kmh: Option<f64>,
    unit: Unit,
) -> Tile {
    Tile {
        glyph: "wind",
        label: fl!("popup-tile-wind"),
        value: wind_value(speed_kmh, direction, unit),
        sub: speed_kmh
            .and(gust_kmh)
            .map(|gust| fl!("popup-wind-gusts", speed = wind_text(gust, unit))),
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
static ZONES: LazyLock<TimeZoneDatabase> = LazyLock::new(TimeZoneDatabase::bundled);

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
fn zone_name_of<E: std::fmt::Display>(read: Result<TimeZone, E>) -> Result<String, String> {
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

#[cfg(test)]
#[path = "popup_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hours_view_tests.rs"]
mod hours_view_tests;
