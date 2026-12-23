//! Tests of the panel for a place that gets alerts from no provider: its
//! forecast provider gives none, and no other provider lends it any. The
//! tooltip of the panel button then ends with the line that says so, and
//! the weather icon never takes the alert badge, so that the panel does
//! not read as that of a place with no active alert, nor as one with an
//! alert.

use crate::config::AlertMark;
use crate::popup::Clock;
use crate::provider::{
    AlertList, AlertSource, Area, Forecast, ProviderError, SOURCES, sample_alerts_v02, sample_model,
};
use crate::refresh::{Data, PlaceAlerts, Unsupported};
use crate::test_inputs::{alert_source_cases, alert_source_of, alerts_of};
use crate::test_provider::silent_providers;
use crate::test_values::{Fields, time_of};
use crate::testing::expected;
use crate::units::Unit;
use crate::view::{self, Frames, State};
use std::collections::BTreeMap;

/// The provider that has a forecast everywhere and no alerts.
const OTHER: &str = SOURCES[1];

/// The recorded answer of one active alert, a Freeze Warning, and the
/// time of that answer, while the alert is active.
const ONE_ALERT: &str = "alerts/live/dallas-one.json";
const ONE_ALERT_AT: &str = "2026-11-24T20:36:49Z";

/// The state of the alerts as the panel reads it.
type Alerts<'a> = PlaceAlerts<&'a AlertList, &'a ProviderError, &'a Unsupported>;

/// What the panel is given in these tests: the forecast and the error of
/// the last round, the state of the alerts, and a mark that blinks while
/// an alert is not read, so that any badge would show. The state with no
/// place has no forecast data either.
fn state<'a>(
    model: Option<&'a Forecast>,
    error: Option<&'a ProviderError>,
    alerts: Alerts<'a>,
) -> State<'a> {
    State {
        data: if matches!(alerts, PlaceAlerts::NoPlace) {
            Data::NoPlace
        } else {
            Data::of(model, error)
        },
        unit: Unit::Fahrenheit,
        refresh_minutes: 15,
        alerts,
        place: None,
        viewed: None,
        alert_mark: AlertMark::Blink(2),
        alert_icon: Default::default(),
        clock: Clock::Twelve,
        system_zone: None,
    }
}

/// What a place without alerts shows instead, by the alert source that
/// the providers give it; none for a place that gets alerts.
fn unsupported_of(source: &AlertSource) -> Option<Unsupported> {
    let statement = source.unsupported.clone()?;
    let tooltip_line = source.tooltip_line.clone()?;
    Some(Unsupported {
        statement,
        tooltip_line,
    })
}

/// What a place outside the US area whose forecast comes from the
/// provider without alerts shows instead, as the providers give it.
fn outside() -> Unsupported {
    let source = silent_providers().alert_source(Some(OTHER), Area::Outside, true);
    unsupported_of(&source).unwrap()
}

// Each expected case of where the alerts come from sets the forecast
// provider of the place (or none), its area, the switch for the alerts of
// other providers and the alert answer, with no forecast. A case whose
// place gets alerts from no provider has a panel with no badge and a
// tooltip that is the forecast part and then the line of the case, which
// the providers give for that place. Every other case has the badge level
// of the case and, last, its alert line or nothing. A case with the
// switch off and its case with the switch on, both of a place without
// alerts, have the same line.
#[test]
fn each_case_of_a_place_without_alerts_ends_its_tooltip_with_the_line() {
    crate::i18n::testing::english();
    let names = alert_source_cases();
    assert_eq!(names.len(), 17, "{names:?}");
    let mut lines = BTreeMap::new();
    for name in &names {
        let case = expected(&format!("expected/alerts/sources/{name}"));
        let input = &case["input"];
        let source = alert_source_of(input);
        let now = input.time("now");
        let alerts = alerts_of(input);
        let unsupported = unsupported_of(&source);
        let held = match (input["place"].as_str(), &unsupported) {
            (None, _) => PlaceAlerts::NoPlace,
            (Some(_), Some(unsupported)) => PlaceAlerts::NotSupported(unsupported),
            (Some(_), None) => view::listed(alerts.as_ref()),
        };
        let held = state(None, None, held);
        let shown = view::panel(&held, now);
        let forecast_part = view::panel(
            &State {
                alerts: PlaceAlerts::NotAsked,
                ..held
            },
            now,
        );
        let line = case["panel"]["tooltip_line"].as_str();

        let level = shown.mark.as_ref().map(|m| m.level.name());
        assert_eq!(level, case["panel"]["mark_level"].as_str(), "{name}");
        let without_alerts = !case["alerts"]["unsupported"].is_null();
        assert_eq!(source.tooltip_line.is_some(), without_alerts, "{name}");
        if without_alerts {
            assert_eq!(source.tooltip_line.as_deref(), line, "{name}");
            assert!(shown.mark.is_none(), "{name}");
            assert!(view::mark_at(&held, now).is_none(), "{name}");
            lines.insert(name.clone(), line.unwrap().to_owned());
        }
        let mut tooltip = forecast_part.tooltip;
        tooltip.extend(line.map(str::to_owned));
        assert_eq!(shown.tooltip, tooltip, "{name}");
    }
    assert_eq!(lines.len(), 5, "{lines:?}");
    let mut pairs = 0;
    for (name, line) in &lines {
        let on = name
            .strip_suffix("-off.json")
            .and_then(|base| lines.get(&format!("{base}.json")));
        if let Some(on) = on {
            assert_eq!(line, on, "{name}");
            pairs += 1;
        }
    }
    assert_eq!(pairs, 2, "{lines:?}");
}

// A place without alerts whose last round failed for want of a network:
// with no forecast the tooltip gives the message of the failure, and with
// an earlier forecast it gives that forecast and the state of its data. In
// both the line of the place without alerts comes last, after every line
// of the forecast part, which it leaves as it was.
#[test]
fn the_line_comes_last_also_after_a_failed_round() {
    crate::i18n::testing::english();
    let model = sample_model();
    let error = ProviderError::Network;
    let unsupported = outside();
    let line = unsupported.tooltip_line.clone();
    let now = time_of(ONE_ALERT_AT);
    for model in [None, Some(&model)] {
        let failed = state(model, Some(&error), PlaceAlerts::NotAsked);
        let plain = view::panel(&failed, now);
        let without = State {
            alerts: PlaceAlerts::NotSupported(&unsupported),
            ..failed
        };
        let shown = view::panel(&without, now);
        if model.is_none() {
            assert!(
                plain.tooltip.contains(&view::NO_NETWORK.to_owned()),
                "{plain:?}"
            );
        }
        let mut tooltip = plain.tooltip.clone();
        tooltip.push(line.clone());
        assert_eq!(shown.tooltip, tooltip);
        assert_eq!((shown.icon, &shown.text), (plain.icon, &plain.text));
        assert!(shown.mark.is_none());
    }
}

// A place with an alert provider and one active alert in its list has the
// blinking badge and the alert's title last in its tooltip. The same
// place once it gets alerts from no provider holds no list: the icon has
// no badge and does not blink, and the tooltip ends with the line of the
// place without alerts, not with the title of the alert.
#[test]
fn a_place_without_alerts_has_no_badge_where_its_list_had_one() {
    let fetched = time_of(ONE_ALERT_AT);
    let alerts = sample_alerts_v02(ONE_ALERT, fetched);
    let model = sample_model();
    let unsupported = outside();
    let held = state(Some(&model), None, PlaceAlerts::Listed(&alerts));

    let with_provider = view::panel(&held, fetched);
    let mark = with_provider.mark.as_ref().unwrap();
    assert_eq!(mark.frames, Frames::Blink);
    let title = with_provider.tooltip.last().unwrap().clone();
    assert!(view::mark_at(&held, fetched).is_some());

    let without = State {
        alerts: PlaceAlerts::NotSupported(&unsupported),
        ..held
    };
    let shown = view::panel(&without, fetched);
    assert!(shown.mark.is_none());
    assert!(view::mark_at(&without, fetched).is_none());
    assert_eq!(shown.tooltip.last(), Some(&unsupported.tooltip_line));
    assert!(!shown.tooltip.contains(&title), "{:?}", shown.tooltip);
}

// The glyph that the popup names for the mark of a place without alerts
// is built in, byte for byte its file of the test data, and is drawn in
// the colour of the text around it.
#[test]
fn the_glyph_of_the_mark_is_built_in_as_its_file() {
    let name = crate::popup::UNSUPPORTED_GLYPH;
    let bytes = crate::icons::glyphs::bytes(name).expect(name);
    let path = crate::testing::overlay(&format!("icons/glyphs/{name}-symbolic.svg"));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let text = std::str::from_utf8(bytes).unwrap();
    assert!(text.contains("stroke=\"currentColor\""), "{text}");
}
