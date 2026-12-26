//! What the tests give the pages to draw, with a plain value in each field,
//! so that a test writes only the fields that it is about.

use crate::config::{AlertIcon, AlertMark};
use crate::popup::{AlertCards, CardsEvent, Expansions, Inputs, NO_ALERT_SOURCE, listed_ids};
use crate::provider::alerts::{Alert, Level};
use crate::provider::{AlertList, AlertSource, Forecast, ProviderError, sample_alerts_v02};
use crate::refresh::{Data, PlaceAlerts};
use crate::sky::{Phase, TimeOfDay};
use crate::test_provider::silent_providers;
use crate::test_values::{Fields, area};
use crate::testing::{data, names_in};
use crate::texts::{Clock, DecimalMark};
use crate::time::Time;
use crate::units::Unit;
use crate::view;
use jiff::tz::TimeZone;
use serde_json::Value;

// The plain inputs borrow these for as long as a test keeps them.
static UTC: TimeZone = TimeZone::UTC;
static NEW_CARDS: AlertCards = AlertCards::START;

/// The alert list that the input of an expected page names by its recorded
/// answer, fetched at the time that the input gives, or none when it names
/// no answer.
#[track_caller]
pub fn alerts_of(input: &Value) -> Option<AlertList> {
    let answer = input["answer"].as_str()?;
    Some(sample_alerts_v02(answer, input.time("fetched_at")))
}

/// An alert of `id`, `title` and `level` with every other field empty: no
/// times, so that it is active at any moment, and no texts.
pub fn plain_alert(id: &str, title: &str, level: Level) -> Alert {
    Alert {
        id: id.to_owned(),
        title: title.to_owned(),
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

/// The time of day whose name in the tables of `tests/data/expected/` is
/// `name`; a name that is none of them stops the test.
#[track_caller]
pub fn time_of_day_named(name: &str) -> TimeOfDay {
    [
        TimeOfDay::Day,
        TimeOfDay::Sunrise,
        TimeOfDay::Sunset,
        TimeOfDay::Night,
    ]
    .into_iter()
    .find(|t| t.name() == name)
    .unwrap_or_else(|| panic!("{name}"))
}

/// The moon phase whose name in those tables is `name`; a name that is none
/// of them stops the test.
#[track_caller]
pub fn phase_named(name: &str) -> Phase {
    Phase::ALL
        .into_iter()
        .find(|p| p.name() == name)
        .unwrap_or_else(|| panic!("{name}"))
}

/// The file names of the expected cases of where the alerts of a place come
/// from, in order.
pub fn alert_source_cases() -> Vec<String> {
    names_in(data("expected/alerts/sources"))
}

/// Where the alerts of the place in the input of such a case come from, as
/// the providers of the applet give it.
#[track_caller]
pub fn alert_source_of(input: &Value) -> AlertSource {
    if input["place"].is_null() {
        return AlertSource::default();
    }
    silent_providers().alert_source(
        input["forecast_provider"].as_str(),
        area(input.text("area")),
        input.flag("alerts_with_other_sources"),
    )
}

/// The alert cards of a popup that just opened at `now` over the alerts of
/// `place`.
pub fn new_cards(alerts: Option<&AlertList>, place: Option<&str>, now: Time) -> AlertCards {
    let listed = CardsEvent::ListComputed(listed_ids(alerts, place, now));
    AlertCards::START.step(listed).0
}

/// The inputs of the forecast page at `now` for Denver, a place without a
/// name, whose forecast and alerts have not been asked for yet: in
/// Fahrenheit, on the 12-hour clock and in UTC, with every alert card and
/// every day closed.
pub fn page_inputs(now: Time) -> Inputs<'static> {
    Inputs {
        model: None,
        now,
        unit: Unit::Fahrenheit,
        refresh_minutes: 15,
        place_name: None,
        place: Some("39.74,-104.99"),
        error: None,
        zone: &UTC,
        alerts: None,
        alert_error: None,
        cards: &NEW_CARDS,
        clock: Clock::Twelve,
        decimal_mark: DecimalMark::Point,
        coordinates: None,
        expansions: Expansions::default(),
        alert_source: &NO_ALERT_SOURCE,
        forecast_provider: None,
    }
}

/// The expected file of the case `name` of the provider chosen for each
/// place: its start, the presses or reads of each step, and the state
/// after each, as the tests of the refresh and of the settings page both
/// read it.
pub fn source_case(name: &str) -> Value {
    crate::testing::v02::expected(&format!("expected/settings/sources/{name}.json"))
}

/// The state of the panel button over `data`: in Fahrenheit, at an
/// interval of 15 min and on the 12-hour clock, with no place, no alerts
/// asked for and none read, the default alert mark and icon, and no zone
/// of the system. A test sets the fields it is about with `..` over this,
/// so that a new field of the state is added here only.
pub fn panel_state<'a>(data: Data<&'a Forecast, &'a ProviderError>) -> view::State<'a> {
    view::State {
        data,
        unit: Unit::Fahrenheit,
        refresh_minutes: 15,
        place: None,
        alerts: PlaceAlerts::NotAsked,
        viewed: None,
        alert_mark: AlertMark::default(),
        alert_icon: AlertIcon::default(),
        clock: Clock::Twelve,
        system_zone: None,
    }
}
