//! What the panel button shows: one of sundog's weather icons, a short text
//! beside it, the alert mark while a weather alert is active, and a
//! tooltip, all worked out from the forecast, the alerts, the place and the
//! state of their refresh. The alert mark is a "!" badge on the weather
//! icon, or, while it blinks, by default a large "!" in place of that icon.
//!
//! This is kept apart from the drawing so that every text can be tested
//! without a window, and so that the view reads only the provider-neutral
//! model: the condition, the temperature and the times, and each alert's
//! title and level. Whether the sun is up comes from the place and the
//! clock, not from the model, so that the icon follows sunrise and sunset
//! between two rounds.

use crate::config::{AlertIcon, AlertMark};
use crate::i18n::fl;
use crate::icons::{self, Shows};
use crate::popup::{self, Clock};
use crate::provider::alerts::{Alert, Level};
use crate::provider::{self, AlertList, Condition, Current, Forecast, ProviderError};
use crate::refresh::{Data, PlaceAlerts, Unsupported};
use crate::schedule;
use crate::sky::{self, Phase};
use crate::time::Time;
use crate::units::{Unit, temperature_text};
use crate::viewed::Viewed;

/// The icon of the theme when a round has failed and there is no earlier
/// forecast to show instead. It is the only theme icon the panel uses for
/// the weather part, because it tells of a problem, not of the weather.
pub const ERROR_ICON: &str = "dialog-warning-symbolic";

/// The English tooltip before the first forecast arrives, which the tests
/// of other parts compare with.
#[cfg(test)]
pub const WAITING: &str = "Waiting for the forecast";

/// The English message of a round that failed because no answer came back
/// at all.
#[cfg(test)]
pub const NO_NETWORK: &str = "Unable to reach the weather service";

/// Data stays unmarked for at least this long past the moment it stopped
/// being fresh, so that one late round does not mark it.
const MIN_GRACE_SECONDS: i64 = 3600;

/// What the view needs from the refresh.
#[derive(Clone, Copy, Debug)]
pub struct State<'a> {
    /// Whether the settings were read and give a place, with the forecast
    /// to show and the error of the last round, as the refresh holds them.
    pub data: Data<&'a Forecast, &'a ProviderError>,
    pub unit: Unit,
    /// The configured refresh interval, before it is held to its bounds.
    pub refresh_minutes: u32,
    /// The latitude and longitude of the configured place, in degrees, as
    /// the settings hold them, for where the sun and the moon stand there.
    pub place: Option<(f64, f64)>,
    /// The alerts of the configured place as the refresh holds them: their
    /// list, ended alerts or not, once an alert answer has been read; the
    /// error of the last alert request; or, for a place that gets alerts
    /// from no provider, what it shows instead. Which alerts are active is
    /// worked out at each view, so that an alert leaves the panel when it
    /// ends even though no new answer came.
    pub alerts: PlaceAlerts<&'a AlertList, &'a ProviderError, &'a Unsupported>,
    /// The alerts whose full statement the user opened; none counts as
    /// none read.
    pub viewed: Option<&'a Viewed>,
    /// How the panel tells of an active alert.
    pub alert_mark: AlertMark,
    /// What a blinking mark alternates with the weather icon.
    pub alert_icon: AlertIcon,
    /// The clock that the tooltip writes a sunrise or a sunset time on.
    pub clock: Clock,
    /// The name of the system's time zone, for a forecast that names no
    /// zone the database knows.
    pub system_zone: Option<&'a str>,
}

/// The weather icon of the panel button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// One of sundog's own icon files, by its name, drawn in its colours.
    File(&'static str),
    /// The name of a symbolic icon of the theme, drawn in the panel's
    /// colour for content.
    Theme(&'static str),
}

impl Icon {
    /// The icon as the log writes it: the name with where it comes from.
    /// A file is said to be built in only when the binary holds its bytes,
    /// so that the log of a headless panel shows a name the view chose but
    /// that would draw nothing.
    pub fn describe(self) -> String {
        match self {
            Icon::File(name) => match icons::bytes(name) {
                Some(bytes) => format!("{name}, built in, {} bytes", bytes.len()),
                None => format!("{name}, not built in"),
            },
            Icon::Theme(name) => format!("{name}, from the theme"),
        }
    }
}

/// The content of the panel button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub icon: Icon,
    /// The text beside the icon: the temperature, and the age of the data
    /// when it is too old.
    pub text: String,
    /// The alert mark while at least one alert is active; none otherwise.
    /// It is drawn where the weather icon stands, as a badge on it or as
    /// the large "!" in turn with it, and adds nothing beside the icon.
    pub mark: Option<Mark>,
    /// The tooltip, one line each: the name of a town near the place when
    /// the forecast gives one; with a forecast, what the icon shows in
    /// words, the temperature and the next period of the forecast; then
    /// what state the data is in, then the alerts while any is active.
    pub tooltip: Vec<String>,
}

/// The mark of the active alerts. The button shows one icon in one of
/// three frames: the weather icon as it is; the same icon with a "!" badge
/// in its corner in the colour of the most serious alert; or a large "!"
/// alone in that colour. Which of them shows, and when, is `frames` with
/// `alert_icon`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The highest level among the active alerts, which is the level of
    /// the first of them in the order they are shown.
    pub level: Level,
    /// The colour of the mark, `#RRGGBB`: of the badge's disc, and of the
    /// large "!" too, which takes the same colour for each level. Only the
    /// log and the tests read it; the drawing takes the colour from `level`.
    pub badge: &'static str,
    pub frames: Frames,
    /// The ID of each active alert whose statement the user has not
    /// opened, in the order the alerts are shown. The applet needs only
    /// whether it is empty, which `frames` already tells; the tests read
    /// the IDs.
    pub unviewed: Vec<String>,
    /// What a blink alternates with the weather icon: the large "!" or the
    /// badged icon. It changes only the blink; a steady mark is the badged
    /// icon either way.
    pub alert_icon: AlertIcon,
}

/// Which frames of the icon the button shows while an alert is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frames {
    /// The frame of `alert_icon` and the plain one in turn, each for the
    /// period of the setting, so that a new alert catches the eye.
    Blink,
    /// The badged frame alone.
    Steady,
    /// The plain frame alone: the user turned the mark off.
    Plain,
}

impl Frames {
    /// The name of the frames, for the log.
    pub fn name(self) -> &'static str {
        match self {
            Frames::Blink => "blink",
            Frames::Steady => "steady",
            Frames::Plain => "plain",
        }
    }
}

/// The content of the panel button at `now`. The alerts add to what the
/// forecast part shows and change none of it, in every state of the panel:
/// the text stays as it is, and the mark is drawn where the weather icon
/// stands, as a badge on it or as the large "!" in turn with it, never as
/// a second icon beside it.
///
/// A place that gets alerts from no provider at all holds no list, so its
/// icon has no badge; its tooltip ends with the line that says it gets no
/// alerts, after the lines of the forecast part even when the last round
/// failed.
pub fn panel(state: &State, now: Time) -> Panel {
    let mut shown = forecast_panel(state, now);
    if let Some(unsupported) = state.alerts.unsupported() {
        shown.tooltip.push(unsupported.tooltip_line.clone());
        return shown;
    }
    let active = active_alerts(state, now);
    shown.mark = mark(state, &active);
    if let Some(first) = active.first() {
        shown.tooltip.push(alert_line(first, active.len() - 1));
    }
    shown
}

/// The mark that the panel shows at `now`: that of the active alerts,
/// none when the place holds no alert list.
pub fn mark_at(state: &State, now: Time) -> Option<Mark> {
    mark(state, &active_alerts(state, now))
}

/// The alerts of a place that gets alerts, as the view reads them: with
/// `list`, that list read; with none, no answer yet. Tests that care only
/// about the list build their state with this.
#[cfg(test)]
pub fn listed(list: Option<&AlertList>) -> PlaceAlerts<&AlertList, &ProviderError, &Unsupported> {
    list.map_or(PlaceAlerts::NotAsked, PlaceAlerts::Listed)
}

/// The alerts of the held list that are active at `now`, in the order in
/// which they are shown; none without a list.
fn active_alerts<'a>(state: &State<'a>, now: Time) -> Vec<&'a Alert> {
    state
        .alerts
        .list()
        .copied()
        .map_or_else(Vec::new, |list| list.active(now))
}

/// The mark of the alerts `active` at the moment, in the order they are
/// shown, or none when no alert is active. With a blink of any period the
/// mark blinks while one of them is not read, with the large "!" or with
/// the badge as the user chose, and the badge stays once all are read, so
/// that it still says that an alert is active.
fn mark(state: &State, active: &[&Alert]) -> Option<Mark> {
    let first = active.first()?;
    let unviewed: Vec<String> = active
        .iter()
        .filter(|alert| !state.viewed.is_some_and(|v| v.contains(&alert.id)))
        .map(|alert| alert.id.clone())
        .collect();
    let frames = match state.alert_mark {
        AlertMark::Off => Frames::Plain,
        AlertMark::Steady => Frames::Steady,
        AlertMark::Blink(_) if unviewed.is_empty() => Frames::Steady,
        AlertMark::Blink(_) => Frames::Blink,
    };
    Some(Mark {
        level: first.level,
        badge: icons::badge_fill(first.level),
        frames,
        unviewed,
        alert_icon: state.alert_icon,
    })
}

/// The icon file that the badge is drawn on: that of the weather icon, or,
/// when the weather icon is a theme icon because no forecast could be had,
/// the file for nothing to show, which has bytes of sundog's own to badge.
pub fn badged_file(icon: Icon) -> &'static str {
    match icon {
        Icon::File(name) => name,
        Icon::Theme(_) => icons::UNKNOWN,
    }
}

/// The tooltip line of the alerts: the title of the one shown first, and
/// how many more are active, `Coastal Flood Warning and 4 more`.
fn alert_line(first: &Alert, more: usize) -> String {
    let title = first.title.clone();
    match more {
        0 => title,
        1 => fl!("alert-tooltip-more-one", title = title),
        more => fl!("alert-tooltip-more", title = title, n = more.to_string()),
    }
}

/// What the panel shows of the forecast and its refresh, with no mark and
/// no alert line.
fn forecast_panel(state: &State, now: Time) -> Panel {
    let unknown = no_temperature(state.unit);
    let (model, error) = match state.data {
        // Until the settings are read the place may still be in the config
        // being read, so the panel waits rather than saying there is none.
        Data::NotStarted | Data::Waiting => {
            return Panel {
                icon: Icon::File(icons::UNKNOWN),
                text: unknown,
                mark: None,
                tooltip: vec![fl!("panel-waiting")],
            };
        }
        Data::NoPlace => {
            return Panel {
                icon: Icon::File(icons::UNKNOWN),
                text: unknown,
                mark: None,
                tooltip: vec![fl!("panel-no-place")],
            };
        }
        Data::Failed(error) => {
            return Panel {
                icon: Icon::Theme(ERROR_ICON),
                text: unknown,
                mark: None,
                tooltip: vec![error_message(error)],
            };
        }
        Data::Shown(model, error) => (model, error),
    };

    // A failed round leaves the last forecast in place: its temperature,
    // icon and age are still shown, and only the tooltip tells of the error.
    let age = model.age_seconds(now);
    let current = model.current.as_ref();
    let mut text = current
        .and_then(|c| c.temperature_c)
        .map_or(unknown, |celsius| temperature_text(celsius, state.unit));
    if too_old(model, now, state.refresh_minutes) {
        text = fl!("panel-text-stale", temp = text, age = short_age(age));
    }
    let (file, condition_line) = match current {
        Some(current) => {
            let shown = current_shown(current, state.place, now);
            let zone = popup::place_zone(model.time_zone.as_deref(), state.system_zone);
            (
                shown.file,
                condition_line(current, &shown, &zone, state.clock),
            )
        }
        None => (icons::UNKNOWN, fl!("popup-no-current")),
    };
    let mut tooltip = Vec::with_capacity(5);
    if let Some(nearby) = &model.nearby {
        tooltip.push(nearby.clone());
    }
    tooltip.push(condition_line);
    if let Some(celsius) = current.and_then(|c| c.temperature_c) {
        tooltip.push(temperature_line(
            celsius,
            current.and_then(|c| c.feels_like_c),
            state.unit,
        ));
    }
    if let Some(line) = next_period_line(model, now, state.unit) {
        tooltip.push(line);
    }
    tooltip.push(match error {
        Some(error) => error_message(error),
        None => updated_line(age),
    });
    Panel {
        icon: Icon::File(file),
        text,
        mark: None,
        tooltip,
    }
}

/// What the icon of the current conditions shows at `now`: its file, what
/// the file draws of the sky, and what the tooltip needs to name it.
struct CurrentShown {
    file: &'static str,
    shows: Shows,
    /// The phase of the moon at the moment, as the north sees it. Its name
    /// is the same in both hemispheres, so the words name this phase even
    /// where the file draws the moon turned round.
    phase: Phase,
    /// The sunrise or the sunset that the sun on the horizon stands for.
    event: Option<Time>,
}

/// The icon of the current conditions at `now`, by their condition and
/// where the sun and the moon stand at the place. It is worked out at each
/// view rather than kept, so that it changes at sunrise, at sunset and when
/// the moon rises or sets, with no new round. The tooltip's words come from
/// the same result, so they never tell of another sky than the picture.
fn current_shown(current: &Current, place: Option<(f64, f64)>, now: Time) -> CurrentShown {
    let Some((latitude, longitude)) = place else {
        // A forecast is only ever shown for a configured place, so this is
        // not reached; without coordinates the day or night of the data is
        // the best there is, and the words name the condition alone.
        return CurrentShown {
            file: icons::entry(current.condition, current.is_day),
            shows: Shows::One,
            phase: sky::moon_phase(now),
            event: None,
        };
    };
    let sun = sky::sun(now, latitude, longitude);
    let (file, shows) = icons::current(
        current.condition,
        icons::SkyNow {
            time_of_day: sun.time_of_day,
            sun_up: sun.up,
            phase: sky::phase_seen(now, latitude),
            moon_up: sky::moon(now, latitude, longitude).up(),
        },
    );
    CurrentShown {
        file,
        shows,
        phase: sky::moon_phase(now),
        event: sun.event,
    }
}

/// The icon file of the current conditions at `now`, the same as the
/// panel's, for the popup's card of the current conditions.
pub fn current_file(current: &Current, place: Option<(f64, f64)>, now: Time) -> &'static str {
    current_shown(current, place, now).file
}

/// The words shown for the condition of an entry, wherever the tooltip or
/// the popup names it: the provider's own words for the entry when it gave
/// some, such as "Light drizzle", which say more than the condition they
/// share an icon with, else the condition's own words. The words are in the
/// language in use when the provider made them itself; words that a service
/// sent are shown as they came.
pub fn condition_words(condition: Condition, own: Option<&str>) -> String {
    match own {
        Some(own) => provider::own_words(own).unwrap_or_else(|| own.to_owned()),
        None => condition.text(),
    }
}

/// The tooltip's words for what the icon shows: the words of the
/// condition, then the moon in its phase when the file draws it, or the
/// time of the sunrise or the sunset when the file puts the sun on the
/// horizon, on `clock` in `zone`.
fn condition_line(
    current: &Current,
    shown: &CurrentShown,
    zone: &jiff::tz::TimeZone,
    clock: Clock,
) -> String {
    let text = condition_words(current.condition, current.condition_text.as_deref());
    let time = shown.event.map(|at| popup::time_on(at, zone, clock));
    match (shown.shows, time) {
        (Shows::Moon, _) => fl!(
            "panel-condition-moon",
            condition = text,
            moon = phase_words(shown.phase)
        ),
        (Shows::Sunrise, Some(time)) => {
            fl!("panel-condition-sunrise", condition = text, time = time)
        }
        (Shows::Sunset, Some(time)) => fl!("panel-condition-sunset", condition = text, time = time),
        // Not reached: the sun is drawn on the horizon only within the half
        // hour of a sunrise or a sunset, which then has its time. Without
        // one, the words of the condition stand alone.
        (Shows::Sunrise | Shows::Sunset, None) => text,
        (Shows::Day | Shows::MoonDown | Shows::One, _) => text,
    }
}

/// The phase of the moon in words, with the word moon: `full moon`.
fn phase_words(phase: Phase) -> String {
    match phase {
        Phase::New => fl!("panel-moon-new"),
        Phase::WaxingCrescent => fl!("panel-moon-waxing-crescent"),
        Phase::FirstQuarter => fl!("panel-moon-first-quarter"),
        Phase::WaxingGibbous => fl!("panel-moon-waxing-gibbous"),
        Phase::Full => fl!("panel-moon-full"),
        Phase::WaningGibbous => fl!("panel-moon-waning-gibbous"),
        Phase::LastQuarter => fl!("panel-moon-last-quarter"),
        Phase::WaningCrescent => fl!("panel-moon-waning-crescent"),
    }
}

/// The temperature line, `28°F`, with `, feels like 21°F` when the feels
/// like temperature is known and reads differently.
fn temperature_line(celsius: f64, feels_like: Option<f64>, unit: Unit) -> String {
    let temperature = temperature_text(celsius, unit);
    match feels_like.map(|c| temperature_text(c, unit)) {
        Some(feels) if feels != temperature => {
            fl!("panel-feels-like", temp = temperature, feels = feels)
        }
        _ => temperature,
    }
}

/// The line of the first period of the forecast that starts after `now`,
/// `Tonight: Partly cloudy, low 9°F`, or none when every period has
/// started. It names the period's condition in the same short words as the
/// condition line above it, the provider's own words for the condition when
/// it gave some, never the service's longer short forecast: that text and
/// the chance of rain belong to the popup, and here they made the tooltip
/// too long to read at a glance.
fn next_period_line(model: &Forecast, now: Time, unit: Unit) -> Option<String> {
    let period = model.daily.periods.iter().find(|p| p.start > now)?;
    let condition = condition_words(period.condition, period.condition_text.as_deref());
    let temp = period.temperature_c.map(|c| temperature_text(c, unit));
    Some(match (period.shown_name(), temp, period.is_day) {
        (Some(name), Some(temp), true) => fl!(
            "panel-period-named-high",
            name = name,
            condition = condition,
            temp = temp
        ),
        (Some(name), Some(temp), false) => fl!(
            "panel-period-named-low",
            name = name,
            condition = condition,
            temp = temp
        ),
        (Some(name), None, _) => fl!("panel-period-named", name = name, condition = condition),
        (None, Some(temp), true) => fl!("panel-period-high", condition = condition, temp = temp),
        (None, Some(temp), false) => fl!("panel-period-low", condition = condition, temp = temp),
        (None, None, _) => condition,
    })
}

/// The temperature text when there is no temperature: `--°C` or `--°F`.
fn no_temperature(unit: Unit) -> String {
    match unit {
        Unit::Celsius => fl!("unit-temp-absent-c"),
        Unit::Fahrenheit => fl!("unit-temp-absent-f"),
    }
}

/// Whether the data is old enough to be marked on the panel: later than the
/// end of its freshness plus an hour, or plus two refresh intervals when
/// that is longer. The limit counts from the end of the freshness, not from
/// the fetch, because an answer that the service keeps fresh for a long
/// time is rightly not asked again, and must not be marked while every
/// round succeeds.
pub fn too_old(model: &Forecast, now: Time, refresh_minutes: u32) -> bool {
    let interval = schedule::interval(refresh_minutes).as_secs() as i64;
    let grace = MIN_GRACE_SECONDS.max(2 * interval);
    now > model.fresh_until().plus(grace)
}

/// The age on the panel, rounded down: `45m` under an hour, `5h` under two
/// days, else `3d`.
fn short_age(seconds: i64) -> String {
    let (count, unit) = age_steps(seconds);
    let n = count.to_string();
    match unit {
        AgeUnit::Minutes => fl!("panel-age-minutes", n = n),
        AgeUnit::Hours => fl!("panel-age-hours", n = n),
        AgeUnit::Days => fl!("panel-age-days", n = n),
    }
}

/// The last line of the tooltip after a round that succeeded: `Updated
/// just now` under a minute, then `Updated 12 min ago`, `Updated 5 h ago`
/// or `Updated 3 d ago` by the steps of the panel's age.
fn updated_line(seconds: i64) -> String {
    if seconds < 60 {
        return fl!("panel-updated-just-now");
    }
    let (count, unit) = age_steps(seconds);
    let n = count.to_string();
    match unit {
        AgeUnit::Minutes => fl!("panel-updated-minutes", n = n),
        AgeUnit::Hours => fl!("panel-updated-hours", n = n),
        AgeUnit::Days => fl!("panel-updated-days", n = n),
    }
}

/// The unit of an age as `age_steps` counts it.
pub(crate) enum AgeUnit {
    Minutes,
    Hours,
    Days,
}

/// An age as a whole count of minutes under an hour, of hours under 48
/// hours, else of days.
pub(crate) fn age_steps(seconds: i64) -> (i64, AgeUnit) {
    let seconds = seconds.max(0);
    if seconds < 3600 {
        (seconds / 60, AgeUnit::Minutes)
    } else if seconds < 48 * 3600 {
        (seconds / 3600, AgeUnit::Hours)
    } else {
        (seconds / 86400, AgeUnit::Days)
    }
}

/// The tooltip line for the error of the last round, also the message that
/// the popup and the About page show for it. A data error has one fixed
/// text: its detail is for the log, not for the user.
pub fn error_message(error: &ProviderError) -> String {
    match error {
        ProviderError::Network => fl!("panel-error-network"),
        ProviderError::Service { status, .. } => {
            fl!("panel-error-service", status = status.to_string())
        }
        ProviderError::NotCovered { .. } => fl!("panel-error-not-covered"),
        ProviderError::Data(_) => fl!("panel-error-data"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::applet::{BlinkCycle, BlinkEvent, Frame};
    use crate::provider::Condition;
    use crate::provider::{Source, sample_model, sample_model_with_own_words, second_sample_model};
    use crate::test_inputs::alerts_of;
    use crate::test_values::{Fields, time_of};
    use crate::testing::{assert_matches_expected, to_json, v02};
    use serde_json::{Value, json};

    /// The recorded Denver forecast: a clear night at -2 °C, 28 °F, near
    /// `Denver, CO`.
    fn denver() -> Forecast {
        sample_model()
    }

    fn state<'a>(model: Option<&'a Forecast>, error: Option<&'a ProviderError>) -> State<'a> {
        State {
            data: Data::of(model, error),
            unit: Unit::Fahrenheit,
            refresh_minutes: 15,
            alerts: PlaceAlerts::NotAsked,
            place: Some(DENVER),
            viewed: None,
            alert_mark: AlertMark::Blink(2),
            alert_icon: AlertIcon::Large,
            clock: Clock::Twelve,
            system_zone: None,
        }
    }

    /// The place of the recorded Denver forecast.
    const DENVER: (f64, f64) = (39.74, -104.99);

    fn lines(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| (*l).to_owned()).collect()
    }

    /// The file that the expected table of the current conditions gives
    /// for a condition at night under a full moon that is up.
    fn full_moon_file(condition: &str) -> String {
        v02::read_tsv("expected/icons/current.tsv")
            .into_iter()
            .find(|row| {
                row["condition"] == condition
                    && row["version"] == "night"
                    && row["phase"] == "full"
                    && row["moon_up"] == "true"
            })
            .unwrap_or_else(|| panic!("{condition}"))["file"]
            .clone()
    }

    // The recorded Denver forecast, a clear evening at -2 °C under a full
    // moon that is up, shows the clear night file with the full moon beside
    // `28°F`. Each of the 37 conditions shows at that moment the night file
    // that the expected table gives it, whatever day or night the data
    // itself says, because where the sun and the moon stand comes from the
    // place and the clock. Without a temperature the text is `--°F`; a
    // forecast with no current conditions shows the file for nothing to
    // show, not the warning icon of the theme, and no theme icon at all.
    #[test]
    fn the_panel_shows_the_file_of_the_current_conditions_beside_the_temperature() {
        crate::i18n::testing::english();
        let recorded = denver();
        let now = recorded.now;
        let shown = panel(&state(Some(&recorded), None), now);
        let night = full_moon_file("clear");
        assert_eq!(night, "clear-night-full.svg");
        assert_eq!(shown.icon, Icon::File("clear-night-full.svg"));
        assert_eq!(shown.text, "28°F");
        let celsius = State {
            unit: Unit::Celsius,
            ..state(Some(&recorded), None)
        };
        assert_eq!(panel(&celsius, now).text, "-2°C");

        for condition in Condition::ALL {
            let expected = full_moon_file(condition.name());
            for is_day in [true, false] {
                let mut model = denver();
                let current = model.current.as_mut().unwrap();
                current.condition = condition;
                current.is_day = is_day;
                let shown = panel(&state(Some(&model), None), now);
                let case = format!("{}, day {is_day}", condition.name());
                assert_eq!(file_of(&shown), expected, "{case}");
                assert_eq!(shown.text, "28°F", "{case}");
            }
        }

        let mut no_temperature = denver();
        no_temperature.current.as_mut().unwrap().temperature_c = None;
        let shown = panel(&state(Some(&no_temperature), None), now);
        assert_eq!(shown.icon, Icon::File("clear-night-full.svg"));
        assert_eq!(shown.text, "--°F");

        let mut no_current = denver();
        no_current.current = None;
        let shown = panel(&state(Some(&no_current), None), now);
        assert_eq!(shown.icon, Icon::File("unknown.svg"));
        assert_eq!(shown.text, "--°F");
    }

    // The log line of an icon file gives the number of bytes the binary
    // holds for it, which is the size of the file in the source tree; a
    // name with no file says that it is not built in, and a theme icon says
    // where it comes from.
    #[test]
    fn the_log_says_where_each_icon_comes_from() {
        let size = std::fs::metadata(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/icons/weather/rain.svg"),
        )
        .unwrap()
        .len();
        assert_eq!(
            Icon::File("rain.svg").describe(),
            format!("rain.svg, built in, {size} bytes")
        );
        assert_eq!(
            Icon::File("no-such-icon.svg").describe(),
            "no-such-icon.svg, not built in"
        );
        assert_eq!(
            Icon::Theme(ERROR_ICON).describe(),
            "dialog-warning-symbolic, from the theme"
        );
    }

    /// The name of the icon file that the panel shows; a theme icon fails
    /// the test.
    fn file_of(shown: &Panel) -> &'static str {
        match shown.icon {
            Icon::File(name) => name,
            Icon::Theme(name) => panic!("the theme icon {name} in place of a file"),
        }
    }

    /// The Denver forecast with its current conditions fetched at `fetched`
    /// and fresh for an hour after it.
    fn fetched_at(fetched: Time) -> Forecast {
        let mut model = denver();
        let current = model.current.as_mut().unwrap();
        current.fetched_at = fetched;
        current.fresh_until = fetched.plus(3600);
        model
    }

    // With data fresh for an hour after its fetch, the mark appears once the
    // data is past its freshness by an hour at an interval of 15 min, and by
    // two intervals at 120 min. Current conditions taken from an hourly
    // forecast 61 min old, whose freshness ended a minute ago, are not
    // marked. The ages read in whole minutes, hours and days, rounded down,
    // on the panel and in the tooltip.
    #[test]
    fn old_data_is_marked_from_the_end_of_its_freshness_with_its_age() {
        crate::i18n::testing::english();
        let fetched = Time::from_unix(1_800_000_000);
        let model = fetched_at(fetched);
        let at = |minutes: i64, refresh_minutes: u32| {
            let state = State {
                refresh_minutes,
                ..state(Some(&model), None)
            };
            panel(&state, fetched.plus(minutes * 60)).text
        };
        assert_eq!(at(119, 15), "28°F");
        assert_eq!(at(121, 15), "28°F \u{b7} 2h");
        assert_eq!(at(299, 120), "28°F");
        assert_eq!(at(301, 120), "28°F \u{b7} 5h");
        assert_eq!(at(49 * 60, 15), "28°F \u{b7} 2d");

        let now = fetched.plus(61 * 60);
        let mut from_hourly = denver();
        from_hourly.hourly.fetched_at = fetched;
        from_hourly.hourly.fresh_until = fetched.plus(3600);
        let current = from_hourly.current.as_mut().unwrap();
        current.source = Source::Forecast;
        current.station = None;
        current.fetched_at = fetched;
        current.fresh_until = fetched.plus(3600);
        let shown = panel(&state(Some(&from_hourly), None), now);
        assert_eq!(shown.text, "28°F");
        assert_eq!(shown.tooltip[0], "Denver, CO");
        assert_eq!(state_line(&shown), "Updated 1 h ago");

        let ages = [
            (59 * 60, "59m", "59 min"),
            (61 * 60, "1h", "1 h"),
            (47 * 3600, "47h", "47 h"),
            (49 * 3600, "2d", "2 d"),
        ];
        for (seconds, short, long) in ages {
            assert_eq!(short_age(seconds), short);
            assert_eq!(crate::popup::age_words(seconds), format!("{long} ago"));
            let shown = panel(&state(Some(&model), None), fetched.plus(seconds));
            assert_eq!(state_line(&shown), format!("Updated {long} ago"));
        }
        assert_eq!(crate::popup::age_words(59), "just now");
        let shown = panel(&state(Some(&model), None), fetched.plus(30));
        assert_eq!(shown.tooltip[0], "Denver, CO");
        assert_eq!(state_line(&shown), "Updated just now");
        let mut unnamed = model.clone();
        unnamed.nearby = None;
        let shown = panel(&state(Some(&unnamed), None), fetched.plus(120));
        assert_ne!(shown.tooltip[0], "Denver, CO");
        assert_eq!(state_line(&shown), "Updated 2 min ago");
    }

    /// The state line of a tooltip with no alert line: its last line.
    fn state_line(shown: &Panel) -> &str {
        shown.tooltip.last().expect("a tooltip has a state line")
    }

    // Before the first answer the panel shows sundog's file for nothing to
    // show, no temperature and that it is waiting; with no place it shows
    // the same and says so. After a failed round with no forecast it shows
    // the warning icon of the theme and the message of the error's kind;
    // with a forecast from before, it keeps that forecast's temperature,
    // icon file and the tooltip's lines of the forecast, and only the state
    // line of the tooltip tells of the error.
    #[test]
    fn the_panel_with_no_place_speaks_the_language_in_use() {
        // With the test catalog chosen, the panel of a place that is not
        // set shows the catalog's words for it, not the English ones.
        crate::i18n::testing::esperanto();
        let no_place = State {
            data: Data::NoPlace,
            place: None,
            ..state(None, None)
        };
        let shown = panel(&no_place, denver().now);
        assert_eq!(shown.tooltip, ["Neniu loko elektita"]);
        assert_eq!(shown.text, "--°F");
    }

    #[test]
    fn coded_words_speak_the_language_in_use_and_words_from_a_service_stay() {
        // With the test catalog chosen, the words that a provider made from
        // its weather code 2 show on the panel as the catalog's words for
        // that code. An hour whose words a service sent keeps them, even
        // when they are the same as the English words of code 2.
        crate::i18n::testing::esperanto();
        let mut coded = sample_model_with_own_words("om/london/forecast");
        let hour = coded
            .hourly
            .entries
            .iter()
            .find(|h| h.condition_text.as_deref() == Some("Partly cloudy"))
            .unwrap()
            .clone();
        let current = coded.current.as_mut().unwrap();
        current.condition = hour.condition;
        current.condition_text = hour.condition_text.clone();
        let shown = panel(&state(Some(&coded), None), coded.now);
        assert!(
            shown.tooltip.iter().any(|l| l.starts_with("Parte nuba")),
            "{:?}",
            shown.tooltip
        );

        let mut sent = denver().hourly.entries[0].clone();
        sent.short_text = Some("Partly cloudy".to_owned());
        assert_eq!(crate::hour_text::tooltip(&sent), "Partly cloudy");
    }

    #[test]
    fn the_view_before_any_data_and_after_each_kind_of_error() {
        crate::i18n::testing::english();
        let now = denver().now;
        let waiting = panel(&state(None, None), now);
        assert_eq!(
            waiting,
            Panel {
                icon: Icon::File("unknown.svg"),
                text: "--°F".to_owned(),
                mark: None,
                tooltip: lines(&["Waiting for the forecast"]),
            }
        );
        let celsius = State {
            unit: Unit::Celsius,
            ..state(None, None)
        };
        assert_eq!(panel(&celsius, now).text, "--°C");
        let no_place = State {
            data: Data::NoPlace,
            place: None,
            ..state(None, None)
        };
        assert_eq!(
            panel(&no_place, now),
            Panel {
                icon: Icon::File("unknown.svg"),
                text: "--°F".to_owned(),
                mark: None,
                tooltip: lines(&["No place set"]),
            }
        );

        let errors = [
            (
                ProviderError::Network,
                "Unable to reach the weather service",
            ),
            (
                ProviderError::Service {
                    status: 503,
                    wait_seconds: Some(120),
                },
                "The weather service did not answer (HTTP 503)",
            ),
            (
                ProviderError::NotCovered {
                    wait_seconds: 86400,
                },
                "The weather service has no forecast for this place",
            ),
            (
                ProviderError::Data("unexpected end of the body".to_owned()),
                "The weather service sent an answer that could not be read",
            ),
        ];
        let model = fetched_at(now.plus(-600));
        for (error, message) in errors {
            let alone = panel(&state(None, Some(&error)), now);
            assert_eq!(
                alone,
                Panel {
                    icon: Icon::Theme("dialog-warning-symbolic"),
                    text: "--°F".to_owned(),
                    mark: None,
                    tooltip: lines(&[message]),
                },
                "{error:?}"
            );
            let kept = panel(&state(Some(&model), Some(&error)), now);
            let fine = panel(&state(Some(&model), None), now);
            assert_eq!(state_line(&kept), message, "{error:?}");
            assert_eq!(
                kept,
                Panel {
                    icon: Icon::File("clear-night-full.svg"),
                    text: "28°F".to_owned(),
                    mark: None,
                    tooltip: [
                        &fine.tooltip[..fine.tooltip.len() - 1],
                        &[message.to_owned()]
                    ]
                    .concat(),
                },
                "{error:?}"
            );
        }
    }

    /// The 22 view cases of the alerts in their 0.2 form, each with its file
    /// name, read through the overlay.
    fn alert_cases_v02() -> Vec<(String, Value)> {
        let names = crate::testing::overlay_names("expected/alerts/view");
        assert_eq!(names.len(), 22);
        names
            .into_iter()
            .map(|name| {
                let case = v02::expected(&format!("expected/alerts/view/{name}"));
                (name, case)
            })
            .collect()
    }

    /// The mark as the expected table writes it, or null for no mark.
    pub(crate) fn mark_value(mark: Option<&Mark>) -> Value {
        mark.map_or(Value::Null, |mark| {
            json!({
                "level": mark.level.name(),
                "badge": mark.badge,
                "frames": mark.frames.name(),
                "unviewed": mark.unviewed,
                "alert_icon": match mark.alert_icon {
                    AlertIcon::Large => "large",
                    AlertIcon::Badge => "badge",
                },
            })
        })
    }

    /// For each view case, the panel at the case's now with its alert list
    /// and the same panel without it, in each state that the forecast part
    /// can be in for the case's place: no place; or with no forecast yet,
    /// with none after a failed round, with the recorded Denver forecast
    /// (which is too old at the case's now, so its age shows), and with
    /// that forecast after a failed round.
    fn each_case_and_state(check: impl FnMut(&str, &Value, &Panel, &Panel)) {
        each_case_and_state_of(alert_cases_v02(), check);
    }

    /// The same for the given cases.
    fn each_case_and_state_of(
        cases: Vec<(String, Value)>,
        mut check: impl FnMut(&str, &Value, &Panel, &Panel),
    ) {
        let model = denver();
        let errors = [
            ProviderError::Network,
            ProviderError::Data("cut".to_owned()),
        ];
        for (name, case) in cases {
            let input = &case["input"];
            let now = input.time("now");
            assert!(too_old(&model, now, 15), "{name}");
            let list = alerts_of(input);
            let states = if input["place"].is_null() {
                vec![State {
                    data: Data::NoPlace,
                    ..state(None, None)
                }]
            } else {
                vec![
                    state(None, None),
                    state(None, Some(&errors[0])),
                    state(Some(&model), None),
                    state(Some(&model), Some(&errors[1])),
                ]
            };
            for plain in states {
                let with = State {
                    alerts: listed(list.as_ref()),
                    ..plain
                };
                let shown = panel(&with, now);
                let without = panel(&plain, now);
                check(&name, &case["panel"], &shown, &without);
            }
        }
    }

    // Each of the 22 view cases in their 0.2 form, in every state of the
    // panel, has a mark of the level of the case: that of its first alert
    // card, which is the first active alert in the order they are shown,
    // and no mark with no card. The mark changes neither the weather icon
    // nor the text of the same panel without alerts.
    #[test]
    fn each_view_case_marks_the_level_of_its_first_card_in_every_state() {
        let mut marked = 0;
        let mut expected_marked = 0;
        let cases = alert_cases_v02();
        for (_, case) in &cases {
            let first = &case["alerts"]["cards"][0];
            // The chip text of a card, such as `Severity: Moderate`, ends
            // with the level's word.
            let level = first["level"].as_str().map(|chip| {
                chip.strip_prefix("Severity: ")
                    .unwrap_or_else(|| panic!("chip text {chip}"))
                    .to_lowercase()
            });
            assert_eq!(
                case["panel"]["mark_level"].as_str(),
                level.as_deref(),
                "{case}"
            );
            expected_marked += usize::from(level.is_some());
        }
        each_case_and_state_of(cases, |name, expected, shown, without| {
            let level = shown.mark.as_ref().map(|mark| mark.level.name());
            assert_eq!(level, expected["mark_level"].as_str(), "{name}");
            assert_eq!(shown.icon, without.icon, "{name}");
            assert_eq!(shown.text, without.text, "{name}");
            assert_eq!(without.mark, None, "{name}");
            marked += usize::from(shown.mark.is_some());
        });
        // Twelve cases have an active alert, each in four states.
        assert_eq!(expected_marked, 12);
        assert_eq!(marked, expected_marked * 4);
    }

    /// An active alert with no times, of the ID and level that the
    /// expected mark table gives.
    fn active_alert(id: &str, level: Level) -> Alert {
        Alert {
            id: id.to_owned(),
            title: id.to_owned(),
            level,
            start: None,
            end: None,
            expires: None,
            sent: None,
            headline: None,
            what: None,
            description: Vec::new(),
            instruction: Vec::new(),
            area: None,
            sender: None,
        }
    }

    /// The value of the key of what a blink shows, as a case of the
    /// expected mark table gives its file: `-` for no file, which reads as
    /// the large "!", else the text of the file.
    fn alert_icon_of(text: &str) -> AlertIcon {
        if text == "-" {
            AlertIcon::default()
        } else {
            ron::from_str(text).unwrap()
        }
    }

    /// The panel of a case of the expected mark table: its alerts active,
    /// in the order of the row, its read alerts read, and its two settings.
    fn mark_case_panel(row: &std::collections::BTreeMap<String, String>, now: Time) -> Panel {
        let case = &row["case"];
        let model = denver();
        let active: Value = serde_json::from_str(&row["active"]).unwrap();
        let alerts: Vec<Alert> = active
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                let level = Level::from_name(pair[1].as_str().unwrap()).unwrap();
                active_alert(pair[0].as_str().unwrap(), level)
            })
            .collect();
        let list = AlertList {
            fetched_at: now,
            fresh_until: now.plus(60),
            source: "Almanac",
            alerts,
        };
        let shown_order: Vec<&str> = list.active(now).iter().map(|a| a.id.as_str()).collect();
        let given: Vec<&str> = list.alerts.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(shown_order, given, "{case}");
        let mut viewed = Viewed::default();
        let ids: Value = serde_json::from_str(&row["viewed"]).unwrap();
        for id in ids.as_array().unwrap() {
            viewed.insert(id.as_str().unwrap(), "39.74,-104.99");
        }
        let state = State {
            alerts: PlaceAlerts::Listed(&list),
            viewed: Some(&viewed),
            alert_mark: ron::from_str(&row["setting"]).unwrap(),
            alert_icon: alert_icon_of(&row["alert_icon"]),
            ..state(Some(&model), None)
        };
        panel(&state, now)
    }

    // Each case of the expected mark table, with its two settings, its
    // active alerts in the order they are shown and its read alerts, gives
    // its mark: the level and the badge colour of the first alert, the
    // frames of the setting (a blink only while an alert is not read), the
    // alerts not read in order, and what a blink shows, the large "!" when
    // no file chooses; and no mark with no active alert.
    #[test]
    fn each_case_of_the_mark_table_gives_its_mark() {
        let rows = v02::read_tsv("expected/panel/mark.tsv");
        assert_eq!(rows.len(), 32);
        let now = time_of("2026-11-24T20:36:49Z");
        for row in &rows {
            let expected: Value = serde_json::from_str(&row["mark"]).unwrap();
            let shown = mark_case_panel(row, now);
            assert_eq!(mark_value(shown.mark.as_ref()), expected, "{}", row["case"]);
        }
    }

    /// The frame that the button shows at `millis` for `mark`, from the
    /// cycle that the update starts at `start` when the mark blinks, as a
    /// blink of 2 s.
    fn frame_of(mark: Option<&Mark>, start: i64, millis: i64) -> Frame {
        let frames = mark.map(|mark| mark.frames);
        let event = if frames == Some(Frames::Blink) {
            BlinkEvent::Blinks {
                seconds: 2,
                at: start,
            }
        } else {
            BlinkEvent::DoesNotBlink
        };
        let icon = mark.map_or(AlertIcon::default(), |mark| mark.alert_icon);
        BlinkCycle::Off.step(event).frame(frames, icon, millis)
    }

    /// A frame as the expected mark table numbers it.
    fn frame_number(frame: Frame) -> &'static str {
        match frame {
            Frame::Plain => "1",
            Frame::Badged => "2",
            Frame::Large => "3",
        }
    }

    // Each case of the expected mark table shows the frames of its row
    // from the start of a blink of 2 s, at 0 s and at 2 s: the large "!"
    // and then the weather icon while an alert is new and nothing chooses
    // the badge, the badged icon and then the weather icon with the badge
    // chosen, the badged icon alone once every alert is read or with the
    // steady mark in either choice, and the weather icon alone with the
    // mark off or no alert. A row that names one frame shows it at both
    // readings.
    #[test]
    fn each_case_of_the_mark_table_shows_its_frames_in_turn() {
        let rows = v02::read_tsv("expected/panel/mark.tsv");
        assert_eq!(rows.len(), 32);
        let now = time_of("2026-11-24T20:36:49Z");
        let start = now.unix() * 1000;
        let mut large = 0;
        for row in &rows {
            let shown = mark_case_panel(row, now);
            let frames: Vec<&str> = row["shown"].split(' ').collect();
            let at = |second: i64| {
                frame_number(frame_of(shown.mark.as_ref(), start, start + second * 1000))
            };
            let expected = [frames[0], *frames.last().unwrap()];
            assert_eq!([at(0), at(2)], expected, "{}", row["case"]);
            assert_eq!(at(4), frames[0], "{}", row["case"]);
            large += usize::from(frames[0] == "3");
        }
        assert_eq!(large, 13);
    }

    // The frame that the view finds, in each of its four lines, for both
    // choices of what a blink shows: the weather icon alone for no mark or
    // the mark off, the badged icon for the steady mark, and for a blink
    // the choice's frame and then the weather icon, also before the cycle
    // has begun and at a reading before its start. The large "!" never
    // shows for a steady mark, the mark off or a blink of the badge, and
    // the badged icon never blinks with the large "!" chosen.
    #[test]
    fn the_frame_of_each_line_of_the_view_follows_the_choice_of_the_blink() {
        let since = 1_764_016_609_000;
        let cycle = BlinkCycle::Off.step(BlinkEvent::Blinks {
            seconds: 2,
            at: since,
        });
        for (icon, blinked) in [
            (AlertIcon::Large, Frame::Large),
            (AlertIcon::Badge, Frame::Badged),
        ] {
            for millis in [since, since + 2_000, since + 3_999, since - 3_000] {
                for state in [BlinkCycle::Off, cycle] {
                    assert_eq!(state.frame(None, icon, millis), Frame::Plain, "{icon:?}");
                    assert_eq!(
                        state.frame(Some(Frames::Plain), icon, millis),
                        Frame::Plain,
                        "{icon:?}"
                    );
                    assert_eq!(
                        state.frame(Some(Frames::Steady), icon, millis),
                        Frame::Badged,
                        "{icon:?}"
                    );
                }
                assert_eq!(
                    BlinkCycle::Off.frame(Some(Frames::Blink), icon, millis),
                    blinked,
                    "{icon:?}"
                );
            }
            assert_eq!(cycle.frame(Some(Frames::Blink), icon, since), blinked);
            assert_eq!(
                cycle.frame(Some(Frames::Blink), icon, since + 1_999),
                blinked
            );
            assert_eq!(
                cycle.frame(Some(Frames::Blink), icon, since + 2_000),
                Frame::Plain
            );
            assert_eq!(
                cycle.frame(Some(Frames::Blink), icon, since + 4_000),
                blinked
            );
            assert_eq!(
                cycle.frame(Some(Frames::Blink), icon, since - 3_000),
                blinked
            );
        }
    }

    // Each of the 22 view cases in their 0.2 form, in every state of the
    // panel, has the
    // tooltip of the same panel without alerts and then, when an alert is
    // active, one more line: the expected title of the first active alert,
    // with the count of the other active ones.
    #[test]
    fn each_view_case_has_its_alert_line_last_in_the_tooltip() {
        crate::i18n::testing::english();
        let mut lined = 0;
        each_case_and_state(|name, expected, shown, without| {
            let mut tooltip = without.tooltip.clone();
            if let Some(line) = expected["tooltip_line"].as_str() {
                tooltip.push(line.to_owned());
                lined += 1;
            } else {
                assert!(expected["tooltip_line"].is_null(), "{name}");
            }
            assert_eq!(shown.tooltip, tooltip, "{name}");
        });
        // Twelve cases have an active alert, each in four states.
        assert_eq!(lined, 12 * 4);
    }

    fn time_of_day_named(name: &str) -> sky::TimeOfDay {
        [
            sky::TimeOfDay::Day,
            sky::TimeOfDay::Sunrise,
            sky::TimeOfDay::Sunset,
            sky::TimeOfDay::Night,
        ]
        .into_iter()
        .find(|t| t.name() == name)
        .unwrap_or_else(|| panic!("{name}"))
    }

    fn phase_named(name: &str) -> Phase {
        Phase::ALL
            .into_iter()
            .find(|p| p.name() == name)
            .unwrap_or_else(|| panic!("{name}"))
    }

    // Each row of the expected table of the current conditions, for a
    // place north of the equator, where the phase seen is the phase of the
    // moment: the icon function gives the row's file and what it shows, and
    // the tooltip's condition line made from that result, with English
    // chosen, is the row's line, followed by the time of the sunrise or the
    // sunset where it names one. So the words name the moon only where the
    // file draws it, and the sun on the horizon only where the file puts it
    // there. Every condition has its own words.
    #[test]
    fn each_current_condition_gives_its_file_and_the_words_for_it() {
        crate::i18n::testing::english();
        let at = time_of("2026-11-24T06:54:00Z");
        let rows = v02::read_tsv("expected/icons/current.tsv");
        assert_eq!(rows.len(), 3936);
        let current = denver().current.unwrap();
        let zone = jiff::tz::TimeZone::UTC;
        for row in rows {
            let case = format!(
                "{} {} sun {} {} moon {}",
                row["condition"], row["version"], row["sun_up"], row["phase"], row["moon_up"]
            );
            let condition = Condition::from_name(&row["condition"]).unwrap();
            let phase = phase_named(&row["phase"]);
            let (file, shows) = icons::current(
                condition,
                icons::SkyNow {
                    time_of_day: time_of_day_named(&row["version"]),
                    sun_up: row["sun_up"] == "true",
                    phase,
                    moon_up: row["moon_up"] == "true",
                },
            );
            assert_eq!(file, row["file"], "{case}");
            assert_eq!(shows.name(), row["shows"], "{case}");
            // As in the applet, a moment in the half hour of a sunrise or a
            // sunset has that event's time, and the line names it after the
            // row's words.
            let event = matches!(&*row["version"], "sunrise" | "sunset").then_some(at);
            let shown = CurrentShown {
                file,
                shows,
                phase,
                event,
            };
            let current = Current {
                condition,
                ..current.clone()
            };
            let expected = match shows {
                Shows::Sunrise | Shows::Sunset => format!("{} 6:54 AM", row["line"]),
                _ => row["line"].clone(),
            };
            assert_eq!(
                condition_line(&current, &shown, &zone, Clock::Twelve),
                expected,
                "{case}"
            );
        }

        let texts: std::collections::BTreeSet<String> =
            Condition::ALL.iter().map(|c| c.text()).collect();
        assert_eq!(
            texts.len(),
            Condition::ALL.len(),
            "two conditions share words"
        );
        assert_eq!(Condition::SnowSleet.text(), "Snow and sleet");
        assert_eq!(Condition::Sleet.text(), "Sleet");
        assert_eq!(Condition::Drizzle.text(), "Drizzle");
        assert_eq!(Condition::SnowShowers.text(), "Snow showers");
        assert_eq!(Condition::SnowGrains.text(), "Snow grains");
        assert_eq!(Condition::Hail.text(), "Thunderstorm with hail");
    }

    /// The model that a tooltip case names, made from the same recorded
    /// answers as the expected model file, which it is checked against
    /// through the overlay.
    fn case_model(file: &str) -> Forecast {
        let model = match file {
            "expected/denver/model.json" => sample_model(),
            "expected/leadville/model.json" => second_sample_model(),
            "expected/om/london/model.json" => sample_model_with_own_words("om/london/forecast"),
            "expected/om/derived/wrong-types.json" => {
                sample_model_with_own_words("om/derived/wrong-types")
            }
            other => panic!("no recorded model for {other}"),
        };
        assert_matches_expected(&to_json(&model), &v02::expected(file));
        model
    }

    fn number_or_none(value: &Value) -> Option<f64> {
        value.as_f64()
    }

    fn text_or_none(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    /// The model of a case with the changes that the case makes to its
    /// current conditions and to its next period.
    fn with_overrides(mut model: Forecast, overrides: &Value, now: Time) -> Forecast {
        match overrides.get("current") {
            Some(Value::Null) => model.current = None,
            Some(Value::Object(fields)) => {
                let current = model.current.as_mut().unwrap();
                for (field, value) in fields {
                    match field.as_str() {
                        "condition" => {
                            current.condition =
                                Condition::from_name(value.as_str().unwrap()).unwrap()
                        }
                        "temperature_c" => current.temperature_c = number_or_none(value),
                        "feels_like_c" => current.feels_like_c = number_or_none(value),
                        other => panic!("no override of current {other}"),
                    }
                }
            }
            Some(other) => panic!("{other}"),
            None => {}
        }
        if let Some(Value::Object(fields)) = overrides.get("next_period") {
            let period = model
                .daily
                .periods
                .iter_mut()
                .find(|p| p.start > now)
                .unwrap();
            for (field, value) in fields {
                match field.as_str() {
                    "name" => period.name = text_or_none(value),
                    "short_text" => period.short_text = text_or_none(value),
                    "temperature_c" => period.temperature_c = number_or_none(value),
                    "precip_chance_pct" => period.precip_chance_pct = number_or_none(value),
                    other => panic!("no override of a period's {other}"),
                }
            }
        }
        model
    }

    /// The error of the last round that a case's state names.
    fn case_error(state: &Value) -> Option<ProviderError> {
        match state.text("kind") {
            "ok" | "waiting" | "no_place" => None,
            "error" => Some(match state.text("error") {
                "network" => ProviderError::Network,
                "service" => ProviderError::Service {
                    status: state.whole("status") as u16,
                    wait_seconds: None,
                },
                "not_covered" => ProviderError::NotCovered {
                    wait_seconds: 86400,
                },
                other => panic!("no error {other}"),
            }),
            other => panic!("no state {other}"),
        }
    }

    /// Active alerts whose tooltip line is `line`: the first, of the
    /// highest level, with the title that the line names, and one more of
    /// a lower level for each that the line counts.
    fn case_alerts(line: &str, now: Time) -> AlertList {
        let (title, more) = match line
            .strip_suffix(" more")
            .and_then(|l| l.rsplit_once(" and "))
        {
            Some((title, count)) => (title, count.parse().unwrap()),
            None => (line, 0),
        };
        let mut first = active_alert("first", Level::Extreme);
        first.title = title.to_owned();
        let mut alerts = vec![first];
        alerts.extend((0..more).map(|n| active_alert(&format!("more-{n}"), Level::Minor)));
        AlertList {
            fetched_at: now,
            fresh_until: now.plus(300),
            source: "test",
            alerts,
        }
    }

    /// Each tooltip case, its name, and the panel it gives.
    fn tooltip_cases() -> Vec<(String, Value, Panel)> {
        let cases = v02::expected("expected/panel/tooltip.json");
        let cases = cases.as_array().unwrap();
        assert_eq!(cases.len(), 46);
        cases
            .iter()
            .map(|case| {
                let input = &case["input"];
                let now = input.time("now");
                let model = input["model"]
                    .as_str()
                    .map(|file| with_overrides(case_model(file), &input["overrides"], now));
                let error = case_error(&input["state"]);
                let alerts = input["alert_line"]
                    .as_str()
                    .map(|line| case_alerts(line, now));
                let state = State {
                    data: if input["state"]["kind"] == "no_place" {
                        Data::NoPlace
                    } else {
                        Data::of(model.as_ref(), error.as_ref())
                    },
                    unit: match input.text("unit") {
                        "fahrenheit" => Unit::Fahrenheit,
                        "celsius" => Unit::Celsius,
                        other => panic!("{other}"),
                    },
                    refresh_minutes: 15,
                    place: Some((input.number("latitude"), input.number("longitude"))),
                    alerts: listed(alerts.as_ref()),
                    viewed: None,
                    alert_mark: AlertMark::Blink(2),
                    alert_icon: AlertIcon::Large,
                    clock: match input.text("clock") {
                        "12" => Clock::Twelve,
                        "24" => Clock::TwentyFour,
                        other => panic!("{other}"),
                    },
                    system_zone: input["system_zone"].as_str(),
                };
                let shown = panel(&state, now);
                (case.text("case").to_owned(), case.clone(), shown)
            })
            .collect()
    }

    // Each case of the expected tooltip table, with its model read from the
    // recorded answers and checked against its expected file, its changes,
    // its now, place, unit, clock, zone, state and alert line, gives the
    // tooltip lines of the case in order and the icon of the case. Among
    // them: the moon only while it is up, with the phase of the moment named
    // at Pago Pago where the file draws it turned round; sunrise and sunset
    // times on both clocks with their seconds dropped; the feels-like left
    // out when it reads as the temperature; the next period, not the one
    // under way, with its line kept at 64 characters and replaced at 65;
    // the state line before the alert line; and the provider's own words for
    // a condition, "Light drizzle" and "Overcast", in place of the words of
    // the condition, in the condition line and in the next period's line,
    // with the condition's own words where the provider gave none.
    #[test]
    fn each_tooltip_case_gives_its_lines_and_icon() {
        crate::i18n::testing::english();
        for (name, case, shown) in tooltip_cases() {
            let lines = case.texts("lines");
            assert_eq!(shown.tooltip, lines, "{name}");
            assert!(
                lines.iter().all(|line| !line.contains('\n')),
                "{name}: a line holds a line feed"
            );
            if let Some(icon) = case["icon"].as_str() {
                assert_eq!(file_of(&shown), icon, "{name}");
            }
        }
    }
}
