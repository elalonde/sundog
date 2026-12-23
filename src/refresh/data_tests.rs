//! Tests of the forecast data of the place: the transition function driven
//! by hand through each transition of `Data::step` and each one it must never
//! make, the panel and the popup drawn from each state, and the refresh
//! that hands the state its events.

use super::*;
use crate::config::{Settings, UnitSetting};
use crate::popup::{self, Clock, ForecastView, Inputs};
use crate::refresh::tests::{Counting, at, denver_settings, drive};
use crate::refresh::{Refresh, Work};
use crate::test_inputs::page_inputs;
use crate::time::Time;
use crate::units::Unit;
use crate::view::{self, Icon, Panel};
use DataEffect as Fx;

/// The recorded Denver forecast.
fn model() -> Forecast {
    crate::provider::sample_model()
}

/// A forecast that differs from `model`, as a later round gives.
fn later() -> Forecast {
    let model = model();
    Forecast {
        now: Time::from_unix(model.now.unix() + 900),
        ..model
    }
}

fn network() -> ProviderError {
    ProviderError::Network
}

fn unreadable() -> ProviderError {
    ProviderError::Data("cut".to_owned())
}

fn read(place: bool, same: bool) -> DataEvent {
    DataEvent::SettingsRead { place, same }
}

/// Every state with a place, an error or a model, each kind once.
fn with_place() -> Vec<Data> {
    vec![
        Data::Waiting,
        Data::Failed(network()),
        Data::Shown(model(), None),
        Data::Shown(model(), Some(network())),
    ]
}

/// Every event, with each kind of settings read.
fn every_event() -> Vec<DataEvent> {
    vec![
        read(true, true),
        read(true, false),
        read(false, true),
        read(false, false),
        DataEvent::Restore,
        DataEvent::ProviderChanged,
        DataEvent::LoadDone(Some(model())),
        DataEvent::LoadDone(None),
        DataEvent::Succeeded(model()),
        DataEvent::Failed(network()),
    ]
}

// Each transition of `Data::step`, from each state that it starts from,
// gives its next state and its one effect: the first reading with a place reads the cache
// files, a later place or provider starts over, no place and a restore
// drop the data, and the ends of a load or a round fill in the model and
// the error.
#[test]
fn each_transition_gives_its_next_state_and_effect() {
    // With nothing read yet, `same` means nothing.
    for same in [true, false] {
        let first = Data::NotStarted.step(read(true, same));
        assert_eq!(first, (Data::Waiting, Some(Fx::ReadFiles)));
        assert_eq!(
            Data::NotStarted.step(read(false, same)),
            (Data::NoPlace, None)
        );
        let placed = Data::NoPlace.step(read(true, same));
        assert_eq!(placed, (Data::Waiting, Some(Fx::PlaceChanged)));
        assert_eq!(Data::NoPlace.step(read(false, same)), (Data::NoPlace, None));
    }
    assert_eq!(
        Data::NotStarted.step(DataEvent::Restore),
        (Data::NoPlace, None)
    );
    assert_eq!(
        Data::NoPlace.step(DataEvent::Restore),
        (Data::NoPlace, None)
    );

    for state in with_place() {
        let label = format!("{state:?}");
        assert_eq!(
            state.clone().step(read(true, true)),
            (state.clone(), None),
            "{label}"
        );
        let moved = (Data::Waiting, Some(Fx::PlaceChanged));
        assert_eq!(state.clone().step(read(true, false)), moved, "{label}");
        let provider = state.clone().step(DataEvent::ProviderChanged);
        assert_eq!(provider, moved, "{label}");
        for same in [true, false] {
            let gone = state.clone().step(read(false, same));
            assert_eq!(gone, (Data::NoPlace, Some(Fx::NoPlace)), "{label}");
        }
        let restored = state.clone().step(DataEvent::Restore);
        assert_eq!(restored, (Data::NoPlace, Some(Fx::Restore)), "{label}");
        let good = state.clone().step(DataEvent::Succeeded(later()));
        assert_eq!(good, (Data::Shown(later(), None), None), "{label}");
    }

    let loaded = Data::Waiting.step(DataEvent::LoadDone(Some(model())));
    assert_eq!(loaded, (Data::Shown(model(), None), None));
    assert_eq!(
        Data::Waiting.step(DataEvent::LoadDone(None)),
        (Data::Waiting, None)
    );

    for state in [Data::Waiting, Data::Failed(network())] {
        let failed = state.step(DataEvent::Failed(unreadable()));
        assert_eq!(failed, (Data::Failed(unreadable()), None));
    }
    for error in [None, Some(network())] {
        let failed = Data::Shown(model(), error).step(DataEvent::Failed(unreadable()));
        assert_eq!(failed, (Data::Shown(model(), Some(unreadable())), None));
    }

    for state in [Data::NotStarted, Data::NoPlace] {
        for event in [
            DataEvent::LoadDone(Some(model())),
            DataEvent::LoadDone(None),
            DataEvent::Succeeded(model()),
            DataEvent::Failed(network()),
            DataEvent::ProviderChanged,
        ] {
            let label = format!("{state:?} {event:?}");
            assert_eq!(state.clone().step(event), (state.clone(), None), "{label}");
        }
    }
    for state in [
        Data::Failed(network()),
        Data::Shown(model(), Some(network())),
    ] {
        for event in [
            DataEvent::LoadDone(Some(later())),
            DataEvent::LoadDone(None),
        ] {
            let label = format!("{state:?} {event:?}");
            assert_eq!(state.clone().step(event), (state.clone(), None), "{label}");
        }
    }
}

// Before the settings are read, only a reading or a restore moves the
// state: the end of a load or of a round, and a new provider, leave it
// where it is, so no model or error comes before the place is known.
#[test]
fn nothing_but_the_settings_starts_the_data() {
    for event in every_event() {
        let starts = matches!(event, DataEvent::SettingsRead { .. } | DataEvent::Restore);
        let (next, _) = Data::NotStarted.step(event.clone());
        assert_eq!(next == Data::NotStarted, !starts, "{event:?}");
    }
}

// With no place known, whatever comes leaves no model and no error, so the
// panel can never say there is no place while the popup shows a forecast.
#[test]
fn no_model_or_error_is_held_without_a_place() {
    for state in [Data::NotStarted, Data::NoPlace] {
        for event in every_event() {
            let label = format!("{state:?} {event:?}");
            let (next, _) = state.clone().step(event);
            assert!(next.model().is_none(), "{label}");
            assert!(next.error().is_none(), "{label}");
        }
    }
}

// A change of place, a new provider from an area answer, no place and a
// restore each drop the model and the error of the old place, from a
// failed state and from a shown one.
#[test]
fn a_change_of_place_drops_the_model_and_the_error() {
    let states = [
        Data::Failed(network()),
        Data::Shown(model(), None),
        Data::Shown(model(), Some(network())),
    ];
    let changes = [
        read(true, false),
        DataEvent::ProviderChanged,
        read(false, true),
        read(false, false),
        DataEvent::Restore,
    ];
    for state in states {
        for change in changes.clone() {
            let label = format!("{state:?} {change:?}");
            let (next, _) = state.clone().step(change);
            assert!(next.model().is_none(), "{label}");
            assert!(next.error().is_none(), "{label}");
        }
    }
}

// A failed round keeps the model it found, and a good round clears the
// error that an earlier one left.
#[test]
fn a_failed_round_keeps_the_model_and_a_good_one_clears_the_error() {
    for error in [None, Some(network())] {
        let (next, _) = Data::Shown(model(), error).step(DataEvent::Failed(unreadable()));
        assert_eq!(next.model(), Some(&model()));
        assert_eq!(next.error(), Some(&unreadable()));
    }
    let (next, _) = Data::Shown(model(), Some(network())).step(DataEvent::Succeeded(later()));
    assert_eq!(next, Data::Shown(later(), None));
}

// The read of the cache files is no round: whatever it found, it never
// gives an error that was not there before, so a start with no usable
// file shows no error, and with nothing usable the state still waits.
#[test]
fn a_load_never_gives_an_error() {
    let mut states = vec![Data::NotStarted, Data::NoPlace];
    states.extend(with_place());
    for state in states {
        for found in [Some(model()), None] {
            let label = format!("{state:?} {}", found.is_some());
            let before = state.error().cloned();
            let (next, _) = state.clone().step(DataEvent::LoadDone(found));
            assert_eq!(next.error().cloned(), before, "{label}");
        }
    }
    let waited = Data::Waiting.step(DataEvent::LoadDone(None));
    assert_eq!(waited, (Data::Waiting, None));
}

/// The panel's view state over `data`, at an interval of 15 min.
fn panel_state<'a>(data: Data<&'a Forecast, &'a ProviderError>) -> view::State<'a> {
    view::State {
        data,
        unit: Unit::Fahrenheit,
        refresh_minutes: 15,
        alerts: view::listed(None),
        place: None,
        viewed: None,
        alert_mark: Default::default(),
        alert_icon: Default::default(),
        clock: Clock::Twelve,
        system_zone: None,
    }
}

/// The forecast page over `data`, given its model, error and place as the
/// applet gives them: the place text only while the state has a place.
fn page(data: Data<&Forecast, &ProviderError>, now: Time) -> ForecastView {
    popup::forecast_view(&Inputs {
        model: data.model().copied(),
        place: data.has_place().then_some("39.74,-104.99"),
        error: data.error().copied(),
        ..page_inputs(now)
    })
}

/// The panel of a state with no model: the unknown icon or the warning
/// icon, no temperature, and one tooltip line.
fn bare(icon: Icon, line: &str) -> Panel {
    Panel {
        icon,
        text: "--°F".to_owned(),
        mark: None,
        tooltip: vec![line.to_owned()],
    }
}

// Each state draws the panel and the forecast page that it shows, as the
// cases below list them. Before the settings are read the panel waits while the popup
// shows the page with no place, as the product always has.
#[test]
fn each_state_draws_its_panel_and_its_page() {
    crate::i18n::testing::english();
    let model = model();
    let error = network();
    let message = view::error_message(&error);
    let now = model.now;
    let unknown = Icon::File("unknown.svg");
    let warning = Icon::Theme(view::ERROR_ICON);
    let no_model = [
        (
            Data::NotStarted,
            bare(unknown, "Waiting for the forecast"),
            "No place set",
        ),
        (Data::NoPlace, bare(unknown, "No place set"), "No place set"),
        (
            Data::Waiting,
            bare(unknown, "Waiting for the forecast"),
            "39.74,-104.99",
        ),
        (
            Data::Failed(&error),
            bare(warning, &message),
            "39.74,-104.99",
        ),
    ];
    let cards = [
        "Choose a place in the settings",
        "Choose a place in the settings",
        "Waiting for the forecast",
        message.as_str(),
    ];
    for ((data, panel, place), card) in no_model.into_iter().zip(cards) {
        let label = format!("{data:?}");
        assert_eq!(view::panel(&panel_state(data), now), panel, "{label}");
        let page = page(data, now);
        assert_eq!(page.header.place, place, "{label}");
        assert_eq!(page.header.warning, None, "{label}");
        assert_eq!(page.message.as_deref(), Some(card), "{label}");
        assert!(page.current.is_none(), "{label}");
    }

    let shown = view::panel(&panel_state(Data::Shown(&model, None)), now);
    assert_eq!(shown.text, "28°F");
    assert_eq!(shown.tooltip.last().unwrap(), "Updated just now");
    let page_shown = page(Data::Shown(&model, None), now);
    assert_eq!(page_shown.message, None);
    assert!(page_shown.current.is_some());
    assert_eq!(page_shown.header.warning, None);

    let failed = Data::Shown(&model, Some(&error));
    let shown = view::panel(&panel_state(failed), now);
    assert_eq!(shown.text, "28°F");
    assert_eq!(shown.tooltip.last(), Some(&message));
    let page_failed = page(failed, now);
    assert_eq!(page_failed.message, None);
    assert!(page_failed.current.is_some());
    let line = page_failed.header.warning.unwrap();
    assert!(line.starts_with(&message), "{line}");
}

// The age mark is no state: one shown state, read a minute before and a
// minute after the limit past `fresh_until`, gives the panel without and
// with the age, and the page without and with `Out of date`.
#[test]
fn the_same_state_is_marked_old_by_the_clock_alone() {
    crate::i18n::testing::english();
    let model = model();
    let limit = model.fresh_until().unix() + 3600;
    let data = Data::Shown(&model, None);
    let before = Time::from_unix(limit - 60);
    let after = Time::from_unix(limit + 60);

    let fresh = view::panel(&panel_state(data), before);
    assert!(!fresh.text.contains('\u{b7}'), "{}", fresh.text);
    let old = view::panel(&panel_state(data), after);
    assert!(old.text.contains('\u{b7}'), "{}", old.text);

    let fresh = page(data, before).header.warning;
    assert!(!fresh.is_some_and(|w| w.starts_with("Out of date")));
    let old = page(data, after).header.warning.unwrap();
    assert!(old.starts_with("Out of date"), "{old}");
}

/// A refresh over a provider whose every round succeeds, with no cache
/// files.
fn refresh() -> Refresh {
    Refresh::new(Counting::new(vec![Ok(())], model()), None)
}

// A restore before the settings are first read counts as that reading,
// with no place: a later reading with a place is then a change of place,
// which reads no cache file and asks a round at once.
#[test]
fn a_restore_before_the_first_reading_counts_as_that_reading() {
    let mut refresh = refresh();
    let job = refresh.restore(Settings::default(), at(0));
    assert!(job.is_none());
    assert_eq!(refresh.data, Data::NoPlace);
    assert!(refresh.settings().is_some());

    let job = refresh.settings_changed(denver_settings(), at(1)).unwrap();
    assert_eq!(job.work, Work::Round);
    assert_eq!(refresh.data, Data::Waiting);
}

// Through the refresh: with a forecast shown beside the error of a failed
// round, new settings that change the name of the place, the unit and the
// interval but not the place keep the state as it was.
#[test]
fn a_new_name_unit_or_interval_keeps_the_shown_state() {
    let mut refresh = refresh();
    let load = refresh.settings_changed(denver_settings(), at(0));
    drive(&mut refresh, load, 0, model().now.unix());
    assert!(matches!(refresh.data, Data::Shown(_, None)));
    let failed = std::mem::take(&mut refresh.data).step(DataEvent::Failed(network()));
    refresh.data = failed.0;
    let before = refresh.data.clone();

    let renamed = Settings {
        place_name: Some("Home".to_owned()),
        unit: UnitSetting::Celsius,
        refresh_minutes: 30,
        ..denver_settings()
    };
    refresh.settings_changed(renamed, at(10));
    assert_eq!(refresh.data, before);
}
