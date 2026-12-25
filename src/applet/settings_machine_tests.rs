//! Tests of the four parts of the settings page's state: the place search,
//! the message under the coordinates field, the row of `Defaults` and the
//! open source list. Each part is driven first through its own `step`, one
//! state and one event at a time, then through the applet, where the
//! events come from the messages of the page.

use super::*;

use super::restore_tests::{first_message_of_new_subscription, subscription_hashes};
use super::settings_tests::watched;
use super::source_tests::applet_with;
use super::tests::close_surface;
use crate::config::PlaceEntry;
use crate::geocoder::{GeoResult, SearchError};
use crate::provider::Area;
use crate::test_places::settings_listing;
use page::{
    Adding, Field, FieldMessage, ListEffect, MessageEffect, OpenList, PageEffect, PageEvent as E,
    Restore, RestoreEffect, Search, SearchEffect,
};

/// A place found by a search, named `label`.
fn found(label: &str) -> GeoResult {
    GeoResult {
        id: None,
        name: label.to_owned(),
        latitude: 39.25,
        longitude: -106.29,
        admin1: None,
        country: None,
        country_code: None,
        timezone: None,
        label: label.to_owned(),
        place: String::new(),
    }
}

/// A row of My places named `name`, at the default source, in `area`.
fn entry(name: &str, latitude: f64, area: Area) -> PlaceEntry {
    PlaceEntry {
        name: Some(name.to_owned()),
        latitude,
        longitude: -105.0,
        source: None,
        area,
    }
}

/// Lists of My places of no row, one row and three rows.
fn lists() -> [Vec<PlaceEntry>; 3] {
    let three = vec![
        entry("Denver", 39.74, Area::Inside),
        entry("Leadville", 39.25, Area::Unknown),
        entry("Paris", 48.85, Area::Outside),
    ];
    [Vec::new(), three[..1].to_vec(), three]
}

/// One event of each kind the page knows, with each variant that a part
/// tells apart: each outcome of an add, both kinds of entry of a source
/// list, a press on a row that exists and on one that does not, and the
/// list of places empty and not.
fn every_event() -> Vec<E> {
    let denver = entry("Denver", 39.74, Area::Inside);
    vec![
        E::Shown,
        E::Left,
        E::Typed(Field::Search, "Denver".to_owned()),
        E::Typed(Field::Coordinates, "39.5, -106".to_owned()),
        E::SearchSent { last: 7 },
        E::SearchAnswered(3, "Denver".to_owned(), Ok(vec![found("Denver")])),
        E::ResultUsed(0, Adding::Added),
        E::ResultUsed(0, Adding::Full),
        E::CoordinatesAdded(Err(page::COORDINATES_FORM)),
        E::CoordinatesAdded(Ok(Adding::Added)),
        E::CoordinatesAdded(Ok(Adding::Full)),
        E::PlaceChosen(0),
        E::PlaceRemoved(0),
        E::ListPressed(0, Some(denver.clone())),
        E::ListPressed(5, None),
        E::ListDismissed,
        E::Escape,
        E::SourceChosen {
            row: 0,
            source: None,
            serves: true,
        },
        E::SourceChosen {
            row: 0,
            source: Some("other"),
            serves: false,
        },
        E::ValueChosen,
        E::RestoreAsked,
        E::RestoreCancelled,
        E::RestoreConfirmed,
        E::LineShown,
        E::PlacesChanged(Vec::new()),
        E::PlacesChanged(vec![denver]),
    ]
}

/// What `page` shows with the default settings.
fn shown(page: &SettingsPage) -> SettingsView {
    page::settings_view(
        page,
        page::Inputs {
            attribution: String::new(),
            settings: &Settings::default(),
            system: &System::default(),
        },
    )
}

/// The two typed texts of `page`, search field first, as the page shows
/// them.
fn fields(page: &SettingsPage) -> (String, String) {
    let view = shown(page);
    (view.search_field, view.coordinates_field)
}

/// The search in each of its states, with search 5 running and a list of
/// one result.
fn search_states() -> [Search; 4] {
    [
        Search::None,
        Search::Running(5),
        Search::Message(page::TOO_SHORT.to_owned()),
        Search::Results(vec![found("Leadville")]),
    ]
}

// From each state of the search, with 7 as the number of the last search
// sent: a text of 2 or more letters after its outer spaces are cut is sent
// as search 8 and runs; a shorter text, or one of spaces only, sends
// nothing and asks for 2 letters. The answer of the search that runs
// shows its message, its places, or that it found none; the answer of any
// other number changes nothing. A result used when its place can be added
// empties the search field and adds it; a result used with a full list
// keeps the results, and a press outside the results adds nothing. Every
// other event keeps each state.
#[test]
fn the_search_follows_its_events_from_each_state() {
    crate::i18n::testing::english();
    let k = 7;
    for state in search_states() {
        let label = format!("{state:?}");
        let sent = E::SearchSent { last: k };
        assert_eq!(
            state.clone().step(&sent, "  Denver "),
            (
                Search::Running(k + 1),
                SearchEffect::Send(k + 1, "Denver".to_owned())
            ),
            "{label}"
        );
        for short in ["D", " D ", "    ", ""] {
            assert_eq!(
                state.clone().step(&sent, short),
                (
                    Search::Message(page::TOO_SHORT.to_owned()),
                    SearchEffect::None
                ),
                "{label} {short:?}"
            );
        }
        let other = |state: &Search| match state {
            Search::Running(n) => n + 1,
            _ => 5,
        };
        let late = E::SearchAnswered(other(&state), "Paris".to_owned(), Ok(vec![found("Paris")]));
        assert_eq!(
            state.clone().step(&late, ""),
            (state.clone(), SearchEffect::None),
            "{label}"
        );

        let used = state
            .clone()
            .step(&E::ResultUsed(0, Adding::Added), "Leadville");
        let full = state
            .clone()
            .step(&E::ResultUsed(0, Adding::Full), "Leadville");
        if let Search::Results(_) = state {
            assert_eq!(used, (Search::None, SearchEffect::Used));
        } else {
            assert_eq!(used, (state.clone(), SearchEffect::None), "{label}");
        }
        assert_eq!(full, (state.clone(), SearchEffect::None), "{label}");

        for event in every_event() {
            if matches!(
                event,
                E::SearchSent { .. } | E::SearchAnswered(..) | E::ResultUsed(..)
            ) {
                continue;
            }
            assert_eq!(
                state.clone().step(&event, "Denver"),
                (state.clone(), SearchEffect::None),
                "{label} {event:?}"
            );
        }
    }

    let running = Search::Running(5);
    let answer = |outcome| E::SearchAnswered(5, "Nowhere".to_owned(), outcome);
    assert_eq!(
        running.clone().step(&answer(Ok(Vec::new())), ""),
        (
            Search::Message("No place found for \"Nowhere\"".to_owned()),
            SearchEffect::None
        )
    );
    for error in [
        SearchError::Network,
        SearchError::Service(503),
        SearchError::Data,
    ] {
        assert_eq!(
            running.clone().step(&answer(Err(error.clone())), ""),
            (
                Search::Message(geocoder::error_message(&error)),
                SearchEffect::None
            )
        );
    }
    let places = vec![found("Leadville"), found("Denver")];
    assert_eq!(
        running.step(&answer(Ok(places.clone())), ""),
        (Search::Results(places), SearchEffect::None)
    );
}

// On the page, with a typed search and its results: a result used with a
// full list asks for nothing and keeps the results and the typed text; a
// result used that can be added asks to add it and empties the field.
#[test]
fn a_result_used_with_a_full_list_keeps_the_results_and_the_text() {
    let mut page = SettingsPage::default();
    page.step(E::Typed(Field::Search, "Leadville".to_owned()));
    let effects = page.step(E::SearchSent { last: 0 });
    assert_eq!(effects, [PageEffect::Send(1, "Leadville".to_owned())]);
    page.step(E::SearchAnswered(
        1,
        "Leadville".to_owned(),
        Ok(vec![found("Leadville")]),
    ));
    assert_eq!(
        page.step(E::ResultUsed(0, Adding::Full)),
        [PageEffect::Add; 0]
    );
    assert!(page.result(0).is_some());
    assert_eq!(fields(&page).0, "Leadville");
    assert_eq!(
        page.step(E::ResultUsed(0, Adding::Added)),
        [PageEffect::Add]
    );
    assert_eq!(page.result(0), None);
    assert_eq!(fields(&page).0, "");
}

// Through the applet, which keeps the number of the last search for the
// whole run: two searches sent in turn get the numbers 1 and 2; a text too
// short sends nothing and leaves the number at 2, so the next search gets
// 3; after a close and a new opening the next search gets 4. While the
// second of two searches runs, the answer of the first keeps
// `Searching…`; after a close and a new opening, the answer of the search
// of the first opening keeps `Searching…` for the new one.
#[test]
fn each_search_gets_a_new_number_for_the_whole_run() {
    let mut applet = applet_with(Settings::default());
    let send = |applet: &mut Sundog, text: &str| {
        applet.send(Message::SearchInput(text.to_owned()));
        applet.search().map(|job| (job.id, job.text))
    };
    let first = send(&mut applet, "Denver").unwrap();
    let second = send(&mut applet, "Paris").unwrap();
    assert_eq!((first.0, second.0), (1, 2));
    applet.send(Message::Found(
        first.0,
        first.1.clone(),
        Ok(vec![found("Denver")]),
    ));
    assert_eq!(
        applet.settings_view().search_message.as_deref(),
        Some(geocoder::SEARCHING)
    );
    assert_eq!(send(&mut applet, "P"), None);
    assert_eq!(applet.last_search, 2);
    let third = send(&mut applet, "Paris").unwrap();
    assert_eq!(third.0, 3);

    let id = applet.popup.surface().unwrap().id;
    close_surface(&mut applet, id);
    applet.open_page(Page::Settings);
    let fourth = send(&mut applet, "Leadville").unwrap();
    assert_eq!(fourth.0, 4);
    applet.send(Message::Found(third.0, third.1, Ok(vec![found("Paris")])));
    let shown = applet.settings_view();
    assert_eq!(shown.search_message.as_deref(), Some(geocoder::SEARCHING));
    assert_eq!(shown.results, []);
}

/// The message under the coordinates field in each of its states: none,
/// each message of a refused text, and that of a full list.
fn message_states() -> Vec<FieldMessage> {
    let mut states = vec![FieldMessage::None, FieldMessage::Full];
    for refused in [
        page::COORDINATES_FORM,
        page::HEMISPHERE_ORDER,
        page::LATITUDE_RANGE,
        page::LONGITUDE_RANGE,
    ] {
        states.push(FieldMessage::Refused(refused));
    }
    states
}

// From each state of the message: a refused text shows its message and
// asks for nothing, and a text whose place cannot be added shows the
// message of a full list and asks for nothing, so the field keeps the
// text. A text added empties the field and adds its place. A result used,
// a search sent, a choice of a place, a removal or a value, an entry of a
// source list that can serve, a restore and the page shown each clear the
// message, with what each asks for. The page left, typing, a source list
// opened or closed, Escape, a greyed entry, the question of the row of
// `Defaults` and its line, the answer of a search and a change of My
// places keep the message.
#[test]
fn the_message_under_the_coordinates_field_follows_its_events() {
    use MessageEffect as Fx;
    let clears = [
        (E::CoordinatesAdded(Ok(Adding::Added)), Fx::Added),
        (E::ResultUsed(0, Adding::Added), Fx::None),
        (E::SearchSent { last: 7 }, Fx::None),
        (E::PlaceChosen(1), Fx::Choice),
        (E::PlaceRemoved(1), Fx::Choice),
        (E::ValueChosen, Fx::Choice),
        (
            E::SourceChosen {
                row: 0,
                source: None,
                serves: true,
            },
            Fx::None,
        ),
        (E::RestoreConfirmed, Fx::None),
        (E::Shown, Fx::Emptied),
    ];
    for state in message_states() {
        for refused in [page::COORDINATES_FORM, page::LATITUDE_RANGE] {
            assert_eq!(
                state.step(&E::CoordinatesAdded(Err(refused))),
                (FieldMessage::Refused(refused), Fx::None)
            );
        }
        for full in [
            E::CoordinatesAdded(Ok(Adding::Full)),
            E::ResultUsed(2, Adding::Full),
        ] {
            assert_eq!(
                state.step(&full),
                (FieldMessage::Full, Fx::None),
                "{state:?}"
            );
        }
        for (event, effect) in &clears {
            assert_eq!(
                state.step(event),
                (FieldMessage::None, *effect),
                "{state:?} {event:?}"
            );
        }
        for event in every_event() {
            let kept = matches!(
                event,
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
                    | E::PlacesChanged(_)
            );
            if kept {
                assert_eq!(state.step(&event), (state, Fx::None), "{state:?} {event:?}");
            }
        }
    }
}

// From no message, only a refused text, an add that found the list full
// and a result used with a full list bring a message. On the page, a
// refused text and a text that cannot be added each keep the text in the
// field and ask for nothing; a restore clears the message of a full list.
#[test]
fn only_an_add_brings_a_message_and_it_keeps_the_text() {
    for event in every_event() {
        let (next, _) = FieldMessage::None.step(&event);
        let brings = matches!(
            event,
            E::CoordinatesAdded(Err(_) | Ok(Adding::Full)) | E::ResultUsed(_, Adding::Full)
        );
        assert_eq!(next != FieldMessage::None, brings, "{event:?}");
    }

    let mut page = SettingsPage::default();
    page.step(E::Typed(Field::Coordinates, "91, 0".to_owned()));
    for added in [
        E::CoordinatesAdded(Err(page::LATITUDE_RANGE)),
        E::CoordinatesAdded(Ok(Adding::Full)),
    ] {
        assert_eq!(page.step(added), []);
        assert_eq!(fields(&page).1, "91, 0");
    }
    page.step(E::RestoreAsked);
    page.step(E::RestoreConfirmed);
    assert_eq!(shown(&page).coordinates_message, None);
}

/// Ten places at the default source, the first one current, so that My
/// places is full.
fn ten_places() -> Settings {
    let places = (0..10)
        .map(|i| entry(&format!("Place {i}"), 30.0 + f64::from(i), Area::Inside))
        .collect();
    settings_listing(places)
}

// Through the applet, with the message of a refused text shown: a press
// on `Restore…`, then `Cancel`, a text typed in either field and a source
// list opened each keep the message, and a press on a row of My places
// clears it. With the message of a full list shown, another writer that
// changes the unit alone keeps it after its quiet time.
#[test]
fn the_message_stays_until_an_action_on_the_page() {
    let mut applet = applet_with(ten_places());
    let message = |applet: &Sundog| applet.settings_view().coordinates_message;
    applet.send(Message::CoordinatesInput("north".to_owned()));
    applet.send(Message::AddCoordinates);
    assert_eq!(message(&applet), Some(page::COORDINATES_FORM));
    for kept in [
        Message::RestoreAsked,
        Message::RestoreCancelled,
        Message::SearchInput("Den".to_owned()),
        Message::CoordinatesInput("nort".to_owned()),
        Message::SourcePressed(1),
    ] {
        let label = format!("{kept:?}");
        applet.send(kept);
        assert_eq!(message(&applet), Some(page::COORDINATES_FORM), "{label}");
    }
    applet.send(Message::ChoosePlace(3));
    assert_eq!(message(&applet), None);

    applet.send(Message::CoordinatesInput("45, 7".to_owned()));
    applet.send(Message::AddCoordinates);
    assert_eq!(message(&applet), Some(places::FULL));
    let celsius = Settings {
        unit: UnitSetting::Celsius,
        ..applet.held_settings()
    };
    watched(&mut applet, celsius);
    assert_eq!(applet.settings_view().unit.shown, 2);
    assert_eq!(message(&applet), Some(places::FULL));
    assert_eq!(applet.settings_view().coordinates_field, "45, 7");
}

// The row of `Defaults` from each of its states. `Restore…` asks only
// from the row, `Cancel` brings the row back only from the question, and
// `Restore` resets the defaults only from the question, the one step that
// asks for it. The first tick of the line's timer brings the row back
// only from the line. Leaving the page, or showing it, brings the row back
// from each state. Any other event keeps each state and asks for nothing.
#[test]
fn the_defaults_row_follows_its_events_from_each_state() {
    use Restore::{Done, Question, Row};
    let none = RestoreEffect::None;
    let rows = [
        (Row, E::RestoreAsked, Question, none),
        (Question, E::RestoreCancelled, Row, none),
        (Question, E::RestoreConfirmed, Done, RestoreEffect::Defaults),
        (Done, E::LineShown, Row, none),
        (Question, E::Left, Row, none),
        (Done, E::Left, Row, none),
        (Question, E::Shown, Row, none),
        (Done, E::Shown, Row, none),
        (Row, E::Left, Row, none),
        (Row, E::Shown, Row, none),
        // A press that reaches a state that does not draw its button.
        (Question, E::RestoreAsked, Question, none),
        (Done, E::RestoreAsked, Done, none),
        (Row, E::RestoreCancelled, Row, none),
        (Done, E::RestoreCancelled, Done, none),
        (Row, E::RestoreConfirmed, Row, none),
        (Done, E::RestoreConfirmed, Done, none),
        // A late tick of the timer.
        (Row, E::LineShown, Row, none),
        (Question, E::LineShown, Question, none),
    ];
    for (state, event, next, effect) in rows {
        assert_eq!(state.step(&event), (next, effect), "{state:?} {event:?}");
    }
    for state in [Row, Question, Done] {
        for event in every_event() {
            if matches!(
                event,
                E::Shown
                    | E::Left
                    | E::RestoreAsked
                    | E::RestoreCancelled
                    | E::RestoreConfirmed
                    | E::LineShown
            ) {
                continue;
            }
            assert_eq!(state.step(&event), (state, none), "{state:?} {event:?}");
        }
    }
}

// Through the applet: the timer of the line is a subscription of the
// applet in the line's state alone, not with the row or the question
// shown. While the line is shown, `Restore…` and `Cancel` each leave it
// shown, and the timer's first tick on a paused clock comes after 4
// seconds and brings back the row.
#[test]
fn the_line_after_a_restore_keeps_its_timer_and_its_time() {
    let mut applet = applet_with(denver_settings());
    let state = |applet: &Sundog| applet.settings_view().restore.state;
    let at_rest = subscription_hashes(&applet);
    applet.send(Message::RestoreAsked);
    assert_eq!(state(&applet), Restore::Question);
    assert_eq!(subscription_hashes(&applet), at_rest);
    applet.send(Message::Restore);
    assert_eq!(state(&applet), Restore::Done);
    assert_eq!(subscription_hashes(&applet).len(), at_rest.len() + 1);

    for press in [Message::RestoreAsked, Message::RestoreCancelled] {
        let label = format!("{press:?}");
        applet.send(press);
        assert_eq!(state(&applet), Restore::Done, "{label}");
    }
    let (shown_for, message) = first_message_of_new_subscription(&applet, &at_rest);
    assert_eq!(shown_for, page::RESTORED_FOR);
    assert_eq!(shown_for, Duration::from_secs(4));
    applet.send(message);
    assert_eq!(state(&applet), Restore::Row);
    assert_eq!(subscription_hashes(&applet), at_rest);
}

/// Denver, current, and Leadville, whose area is not known yet.
fn denver_settings() -> Settings {
    settings_listing(vec![
        entry("Denver", 39.74, Area::Inside),
        entry("Leadville", 39.25, Area::Unknown),
    ])
}

// Through the applet, with the row of `Defaults` at rest, the message of a
// refused text shown and the source list of the second row open: a
// `Restore` that arrives with no question shown keeps the settings as they
// are, the row at rest, the message and the open list.
#[test]
fn a_restore_with_no_question_shown_changes_nothing() {
    let settings = denver_settings();
    let mut applet = applet_with(settings.clone());
    applet.send(Message::CoordinatesInput("north".to_owned()));
    applet.send(Message::AddCoordinates);
    applet.send(Message::SourcePressed(1));
    let before = applet.settings_view();
    assert_eq!(before.coordinates_message, Some(page::COORDINATES_FORM));

    applet.send(Message::Restore);
    assert_eq!(applet.refresh.settings(), Some(&settings));
    let after = applet.settings_view();
    assert_eq!(after.restore.state, Restore::Row);
    assert_eq!(after.coordinates_message, Some(page::COORDINATES_FORM));
    assert_eq!(applet.popup.opening().unwrap().settings.open_row(), Some(1));
}

/// The open source list in each state it can have over `list`: closed,
/// and open on each of its rows.
fn list_states(list: &[PlaceEntry]) -> Vec<OpenList> {
    let mut states = vec![OpenList::Closed];
    states.extend(
        list.iter()
            .enumerate()
            .map(|(row, entry)| OpenList::Open(row, entry.clone())),
    );
    states
}

// The open source list from each state, over lists of no row, one row and
// three rows. A press on a row's list opens it for the place the row
// holds, closes it when it is the open one, and opens it in place of
// another; a press on a row that does not exist keeps the state. A press
// outside the list and Escape close it. An entry that can serve, in the
// open list of its own row, closes the list and sets the source of that
// row; the same choice with no list open, or with another row's list
// open, keeps the state and sets nothing. A greyed entry keeps the state
// and sets nothing. A change of My places keeps an open list only while
// its row holds the same place, with the same source and area. A change of
// page and a restore close it. Any other event keeps each state.
#[test]
fn the_open_source_list_follows_its_events_from_each_state() {
    let none = ListEffect::None;
    for list in lists() {
        let len = list.len();
        let press = |row: usize| E::ListPressed(row, list.get(row).cloned());
        for state in list_states(&list) {
            let label = format!("{len} {state:?}");
            for (row, held) in list.iter().enumerate() {
                let next = match &state {
                    OpenList::Open(open, _) if *open == row => OpenList::Closed,
                    _ => OpenList::Open(row, held.clone()),
                };
                assert_eq!(state.clone().step(&press(row)), (next, none), "{label}");
            }
            assert_eq!(
                state.clone().step(&press(len)),
                (state.clone(), none),
                "{label}"
            );
            for close in [
                E::ListDismissed,
                E::Escape,
                E::Shown,
                E::Left,
                E::RestoreConfirmed,
            ] {
                assert_eq!(
                    state.clone().step(&close),
                    (OpenList::Closed, none),
                    "{label} {close:?}"
                );
            }
            for source in [None, Some("other")] {
                let chosen = |serves| E::SourceChosen {
                    row: 0,
                    source,
                    serves,
                };
                let taken = match &state {
                    OpenList::Open(0, _) => (OpenList::Closed, ListEffect::SetSource(0, source)),
                    _ => (state.clone(), none),
                };
                assert_eq!(state.clone().step(&chosen(true)), taken, "{label}");
                assert_eq!(
                    state.clone().step(&chosen(false)),
                    (state.clone(), none),
                    "{label}"
                );
            }
            assert_eq!(
                state.clone().step(&E::PlacesChanged(list.clone())),
                (state.clone(), none),
                "{label}"
            );
            for event in every_event() {
                if matches!(
                    event,
                    E::ListPressed(..)
                        | E::ListDismissed
                        | E::Escape
                        | E::SourceChosen { .. }
                        | E::PlacesChanged(_)
                        | E::Shown
                        | E::Left
                        | E::RestoreConfirmed
                ) {
                    continue;
                }
                assert_eq!(
                    state.clone().step(&event),
                    (state.clone(), none),
                    "{label} {event:?}"
                );
            }
        }
    }
}

// The list of Leadville, the second of three rows, is open. My places
// changes: Leadville's row goes, another place comes to its row, or
// Leadville comes back with another source or with its area known. Each
// closes the list. With Denver's area changed alone, the list stays open.
// On the page, a press on the third row's list while the first row's is
// open leaves one list open, the third row's.
#[test]
fn a_change_of_its_row_closes_the_open_list() {
    let [_, _, list] = lists();
    let open = OpenList::Open(1, list[1].clone());
    let mut gone = list.clone();
    gone.truncate(1);
    let mut moved = list.clone();
    moved.remove(0);
    let with = |change: fn(&mut PlaceEntry)| {
        let mut list = list.clone();
        change(&mut list[1]);
        list
    };
    let changes = [
        gone,
        moved,
        with(|entry| entry.source = Some("other".to_owned())),
        with(|entry| entry.area = Area::Inside),
    ];
    for changed in changes {
        assert_eq!(
            open.clone().step(&E::PlacesChanged(changed.clone())),
            (OpenList::Closed, ListEffect::None),
            "{changed:?}"
        );
    }
    let mut denver = list.clone();
    denver[0].area = Area::Outside;
    assert_eq!(
        open.clone().step(&E::PlacesChanged(denver)),
        (open, ListEffect::None)
    );

    let mut page = SettingsPage::default();
    page.step(E::ListPressed(0, Some(list[0].clone())));
    page.step(E::ListPressed(2, Some(list[2].clone())));
    assert_eq!(page.open_row(), Some(2));
}

/// The rows whose source list the settings page draws open.
fn drawn_open(applet: &Sundog) -> Vec<usize> {
    let shown = applet.settings_view();
    (0..shown.sources.len())
        .filter(|&row| shown.sources[row].open)
        .collect()
}

// Through the applet, with Denver and Leadville listed and the list closed,
// open on the first row and open on the second: the page draws an open
// list exactly at the open row, and Escape closes that list and leaves the
// popup open on the settings page, or, with no list open, closes the
// popup.
#[test]
fn the_view_and_escape_read_the_same_open_list() {
    for open in [None, Some(0), Some(1)] {
        let mut applet = applet_with(denver_settings());
        if let Some(row) = open {
            applet.send(Message::SourcePressed(row));
        }
        assert_eq!(drawn_open(&applet), Vec::from_iter(open), "{open:?}");
        let id = applet.popup.surface().unwrap().id;
        applet.send(Message::Escape(id));
        if open.is_some() {
            assert_eq!(drawn_open(&applet), [0; 0]);
            assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
        } else {
            assert_eq!(applet.popup, Popup::Closed);
        }
    }
}

// Through the applet, with the list of Leadville open: a change by another
// writer that gives Leadville its area, applied after its quiet time,
// closes the list; so does a removal of Denver, which moves Leadville to
// the first row. A press on Leadville's row, which changes no row, keeps
// the list open. A greyed entry, which cannot serve Leadville once it is
// outside the US area, keeps the list open and writes nothing.
#[test]
fn every_change_of_my_places_reaches_the_open_list() {
    let open_row = |applet: &Sundog| applet.popup.opening().unwrap().settings.open_row();

    let mut applet = applet_with(denver_settings());
    applet.send(Message::SourcePressed(1));
    applet.send(Message::ChoosePlace(1));
    assert_eq!(open_row(&applet), Some(1));
    let mut known = applet.held_settings();
    known.places[1].area = Area::Inside;
    watched(&mut applet, known);
    assert_eq!(open_row(&applet), None);
    assert_eq!(drawn_open(&applet), [0; 0]);

    let mut applet = applet_with(denver_settings());
    applet.send(Message::SourcePressed(1));
    applet.send(Message::RemovePlace(0));
    assert_eq!(applet.held_settings().places.len(), 1);
    assert_eq!(open_row(&applet), None);

    let mut outside = denver_settings();
    outside.places[1].area = Area::Outside;
    let mut applet = applet_with(outside.clone());
    applet.send(Message::SourcePressed(1));
    let greyed = applet.settings_view().sources[1]
        .entries
        .iter()
        .find(|entry| !entry.enabled)
        .expect("a place outside the US area has a greyed entry")
        .source;
    applet.send(Message::SetSource(1, greyed));
    assert_eq!(open_row(&applet), Some(1));
    assert_eq!(applet.held_settings(), outside);
}

// Through the applet, with Denver, Leadville and Paris listed and the list
// of Leadville, the second row, open: another writer removes Denver and
// makes Leadville current, so Paris moves into the second row and the
// list closes. A choice of the
// second source, pressed in Leadville's list before the page was drawn
// again, then arrives for the second row. It is dropped: the list stays
// closed, and every place keeps the source that the change left it, so
// Paris does not get a source the user never chose for it.
#[test]
fn a_choice_pressed_before_a_change_of_my_places_sets_no_source() {
    let mut settings = denver_settings();
    settings.places.push(entry("Paris", 48.85, Area::Outside));
    let mut applet = applet_with(settings);
    applet.send(Message::SourcePressed(1));
    assert_eq!(applet.popup.opening().unwrap().settings.open_row(), Some(1));

    let mut changed = applet.held_settings();
    changed.places.remove(0);
    changed.latitude = Some(changed.places[0].latitude);
    changed.longitude = Some(changed.places[0].longitude);
    changed.place_name = changed.places[0].name.clone();
    watched(&mut applet, changed.clone());
    assert_eq!(applet.held_settings(), changed);
    assert_eq!(applet.popup.opening().unwrap().settings.open_row(), None);

    let other = Some(crate::provider::SOURCES[1]);
    applet.send(Message::SetSource(1, other));
    assert_eq!(applet.popup.opening().unwrap().settings.open_row(), None);
    assert_eq!(drawn_open(&applet), [0; 0]);
    assert_eq!(applet.held_settings(), changed);
    assert_eq!(applet.held_settings().places[1].source, None);
}

// Through the applet, with the list of Leadville open: another writer sets
// Leadville's area, which closes the list after its quiet time; Escape
// then closes the popup, since no list is open.
#[test]
fn escape_after_another_writer_changed_the_row_closes_the_popup() {
    let mut applet = applet_with(denver_settings());
    applet.send(Message::SourcePressed(1));
    let mut known = applet.held_settings();
    known.places[1].area = Area::Outside;
    watched(&mut applet, known);
    let id = applet.popup.surface().unwrap().id;
    applet.send(Message::Escape(id));
    assert_eq!(applet.popup, Popup::Closed);
}
