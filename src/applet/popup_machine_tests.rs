//! Tests of the two states of the popup, whether it is open with what one
//! opening holds, and its pressed day: each transition function through
//! its events, and the applet that keeps them.

use super::expansion_tests::open_applet;
use super::test_page::apply;
use super::tests::{button, page_of, set_wall};
use super::*;
use crate::config::PlaceEntry;
use crate::popup::{PressedDay, RowDay};
use crate::settings::{Adding, Field, PageEvent};
use crate::time::Date;

const NO_SCROLL: Scrolls = Scrolls {
    strip: None,
    body: None,
};

const TO_LEFT_END: Scrolls = Scrolls {
    strip: Some(StripScroll::ToLeftEnd),
    body: None,
};

const RETURN_TO_DAY: Scrolls = Scrolls {
    strip: Some(StripScroll::ToDay),
    body: Some(BodyScroll::ToKeptOffset),
};

const RETURN_WITH_NO_DAY: Scrolls = Scrolls {
    strip: None,
    body: Some(BodyScroll::ToKeptOffset),
};

/// The scrolls of a press that presses a day: the strip to that day, and
/// the body to its text when the day has words.
fn to_day(has_text: bool) -> Scrolls {
    Scrolls {
        strip: Some(StripScroll::ToDay),
        body: has_text.then_some(BodyScroll::TextIntoView),
    }
}

/// The pressed day of the open popup.
fn day_of(applet: &Sundog) -> PressedDay {
    applet
        .popup
        .opening()
        .expect("the popup is open")
        .selection
        .day
}

fn date(day: u32) -> Date {
    Date {
        year: 2026,
        month: 11,
        day,
    }
}

/// A row of five days from 24 November: the 24th, 26th and 28th have
/// words, the 25th and 27th none.
fn five_days() -> Vec<RowDay> {
    (24..29)
        .map(|day| RowDay {
            date: date(day),
            has_text: day % 2 == 0,
        })
        .collect()
}

/// Every state, with no day, a day of the row with and without words, and
/// a day that the row does not show.
fn every_state() -> [PressedDay; 4] {
    [
        PressedDay::NoDay,
        PressedDay::Day(date(24)),
        PressedDay::Day(date(25)),
        PressedDay::Day(date(30)),
    ]
}

// Each event, from each state that it can meet, with the row of five days
// and with the empty row of a page with no forecast, gives the next state
// and the scrolls that the table of the pressed day sets for it.
#[test]
fn each_event_gives_the_next_pressed_day_and_its_scrolls() {
    use PressedDay::{Day, NoDay};
    use SelectionEvent::{BackToNow, ColumnPressed as Press, PageReturned, RowComputed};
    let row = five_days();
    let empty: Vec<RowDay> = Vec::new();
    // Two days with words, two without, and one that the row lacks.
    let (words, plain, words2, plain2, gone) = (date(24), date(25), date(26), date(27), date(30));
    let cases: Vec<(PressedDay, SelectionEvent, &[RowDay], PressedDay, Scrolls)> = vec![
        (NoDay, Press(words), &row, Day(words), to_day(true)),
        (NoDay, Press(plain), &row, Day(plain), to_day(false)),
        (Day(words), Press(words), &row, NoDay, TO_LEFT_END),
        (Day(plain), Press(plain), &row, NoDay, TO_LEFT_END),
        (Day(plain), Press(words2), &row, Day(words2), to_day(true)),
        (Day(words), Press(plain2), &row, Day(plain2), to_day(false)),
        (NoDay, Press(gone), &row, NoDay, NO_SCROLL),
        (Day(words), Press(gone), &row, Day(words), NO_SCROLL),
        (Day(gone), Press(gone), &row, Day(gone), NO_SCROLL),
        (NoDay, Press(words), &empty, NoDay, NO_SCROLL),
        (Day(words), BackToNow, &row, NoDay, TO_LEFT_END),
        (Day(words), BackToNow, &empty, NoDay, TO_LEFT_END),
        (NoDay, BackToNow, &row, NoDay, NO_SCROLL),
        (Day(plain), RowComputed, &row, Day(plain), NO_SCROLL),
        (Day(words), RowComputed, &row, Day(words), NO_SCROLL),
        (Day(gone), RowComputed, &row, NoDay, TO_LEFT_END),
        (Day(words), RowComputed, &empty, NoDay, TO_LEFT_END),
        (NoDay, RowComputed, &row, NoDay, NO_SCROLL),
        (NoDay, RowComputed, &empty, NoDay, NO_SCROLL),
        (Day(words), PageReturned, &row, Day(words), RETURN_TO_DAY),
        (Day(plain), PageReturned, &row, Day(plain), RETURN_TO_DAY),
        (NoDay, PageReturned, &row, NoDay, RETURN_WITH_NO_DAY),
    ];
    for (state, event, row, next, scrolls) in cases {
        assert_eq!(
            state.step(event, row),
            (next, scrolls),
            "{state:?} at {event:?} with {} days",
            row.len()
        );
    }
}

// A computation whose row no longer shows the pressed day drops it, and a
// later row that shows the date again finds no day pressed: the day does
// not come back.
#[test]
fn a_day_dropped_by_a_computation_does_not_come_back() {
    let row = five_days();
    let without: Vec<RowDay> = row[1..].to_vec();
    let (dropped, _) = PressedDay::Day(date(24)).step(SelectionEvent::RowComputed, &without);
    assert_eq!(dropped, PressedDay::NoDay);
    let (again, scrolls) = dropped.step(SelectionEvent::RowComputed, &row);
    assert_eq!((again, scrolls), (PressedDay::NoDay, NO_SCROLL));
}

// A press on a date that the row does not show changes nothing and scrolls
// nothing, from no day, from a pressed day of the row, and from a pressed
// day that is that very date.
#[test]
fn a_press_on_a_date_outside_the_row_changes_nothing() {
    let row = five_days();
    for state in every_state() {
        assert_eq!(
            state.step(SelectionEvent::ColumnPressed(date(30)), &row),
            (state, NO_SCROLL),
            "{state:?}"
        );
    }
}

// A computation never presses a day: from no day it gives no day, and from
// a pressed day it gives that day or none, whatever the row.
#[test]
fn a_computation_never_presses_a_day() {
    let row = five_days();
    let rows: [&[RowDay]; 3] = [&row, &row[1..], &[]];
    for state in every_state() {
        for row in rows {
            let (next, _) = state.step(SelectionEvent::RowComputed, row);
            assert!(
                next == PressedDay::NoDay || next == state,
                "{state:?} gave {next:?} with {} days",
                row.len()
            );
        }
    }
}

// A computation that keeps the state, whether a pressed day or none, moves
// neither the strip nor the body; the body moves at no computation.
#[test]
fn a_computation_that_keeps_the_day_scrolls_nothing() {
    let row = five_days();
    for state in every_state() {
        let (next, scrolls) = state.step(SelectionEvent::RowComputed, &row);
        if next == state {
            assert_eq!(scrolls, NO_SCROLL, "{state:?}");
        }
        assert_eq!(scrolls.body, None, "{state:?}");
    }
}

// A press on a day with no words, a second press on the pressed day, and
// `Back to now` leave the body where the user has it.
#[test]
fn only_a_press_that_opens_words_moves_the_body() {
    let row = five_days();
    let cases = [
        (PressedDay::NoDay, SelectionEvent::ColumnPressed(date(25))),
        (
            PressedDay::Day(date(24)),
            SelectionEvent::ColumnPressed(date(24)),
        ),
        (
            PressedDay::Day(date(24)),
            SelectionEvent::ColumnPressed(date(27)),
        ),
        (PressedDay::Day(date(24)), SelectionEvent::BackToNow),
        (PressedDay::NoDay, SelectionEvent::BackToNow),
    ];
    for (state, event) in cases {
        let (_, scrolls) = state.step(event, &row);
        assert_eq!(scrolls.body, None, "{state:?} at {event:?}");
    }
}

// The return of the forecast page keeps the state, puts the strip of a
// pressed day back at that day, and puts the body back at its offset, with
// or without a pressed day; with the empty row too, since the return reads
// no row.
#[test]
fn the_return_of_the_page_keeps_the_day_and_puts_back_the_strip_and_the_body() {
    let row = five_days();
    for state in every_state() {
        for row in [&row[..], &[]] {
            let (next, scrolls) = state.step(SelectionEvent::PageReturned, row);
            assert_eq!(next, state);
            assert_eq!(scrolls.body, Some(BodyScroll::ToKeptOffset), "{state:?}");
            let strip = (state != PressedDay::NoDay).then_some(StripScroll::ToDay);
            assert_eq!(scrolls.strip, strip, "{state:?}");
        }
    }
}

// The popup opens with no day pressed, also after a close with a day
// pressed.
#[test]
fn each_opening_starts_with_no_day_pressed() {
    assert_eq!(PressedDay::default(), PressedDay::NoDay);
    let mut applet = open_applet();
    let third = page_of(&applet).daily[2].date;
    apply(&mut applet, &[Message::DayPressed(third)]);
    assert_eq!(day_of(&applet), PressedDay::Day(third));
    let press = Message::Pressed(button());
    apply(&mut applet, &[press.clone(), press]);
    assert_eq!(day_of(&applet), PressedDay::NoDay);
    assert_eq!(page_of(&applet).pressed, None);
}

// The page is drawn from the pressed day as given: a day of the row marks
// its column alone and shows its hours, and a date that the row does not
// show is taken as it is, marks no column and opens no words.
#[test]
fn the_page_draws_the_pressed_day_as_given() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    let fourth = page_of(&applet).daily[3].date;
    applet.popup.opening_mut().unwrap().selection.day = PressedDay::Day(fourth);
    let page = applet.forecast_view();
    let marked: Vec<Date> = page
        .daily
        .iter()
        .filter(|day| day.marked)
        .map(|day| day.date)
        .collect();
    assert_eq!(marked, vec![fourth]);
    assert!(page.hours_back);
    assert_eq!(page.hours_open_at, 6);
    assert_eq!(page.hourly[6].time, "6 AM");

    let outside = Date {
        year: 2030,
        month: 1,
        day: 1,
    };
    applet.popup.opening_mut().unwrap().selection.day = PressedDay::Day(outside);
    let page = applet.forecast_view();
    assert_eq!(page.pressed, Some(outside));
    assert!(page.daily.iter().all(|day| !day.marked));
    assert_eq!(page.daily_text, None);
}

// With the fourth day pressed, the clock moves on until that day is today
// and leaves the row, then back until the row shows it again: no day is
// pressed then, since a day that the row dropped does not come back.
#[test]
fn a_day_that_left_the_row_is_not_pressed_when_the_row_shows_it_again() {
    let mut applet = open_applet();
    let fourth = page_of(&applet).daily[3].date;
    apply(&mut applet, &[Message::DayPressed(fourth)]);
    assert_eq!(page_of(&applet).pressed, Some(fourth));

    let now = crate::provider::sample_model().now;
    set_wall(now.plus(4 * 86_400));
    apply(&mut applet, &[Message::Tick]);
    let later = page_of(&applet);
    assert!(
        later.daily.iter().all(|day| day.date != fourth),
        "the row still shows the day"
    );
    assert_eq!(later.pressed, None);
    assert_eq!(day_of(&applet), PressedDay::NoDay);

    set_wall(now);
    apply(&mut applet, &[Message::Tick]);
    let again = page_of(&applet);
    assert!(
        again.daily.iter().any(|day| day.date == fourth),
        "the row lacks the day"
    );
    assert_eq!(again.pressed, None);
    assert_eq!(day_of(&applet), PressedDay::NoDay);
}

// With no day pressed and a page computed whose row lacks the fourth day,
// a press on that day's column, sent from the page drawn before, presses
// nothing and asks for no scroll of the strip or the body.
#[test]
fn a_press_on_a_column_that_the_last_page_lacks_presses_nothing() {
    let mut applet = open_applet();
    let fourth = page_of(&applet).daily[3].date;
    let now = crate::provider::sample_model().now;
    set_wall(now.plus(4 * 86_400));
    apply(&mut applet, &[Message::Tick]);
    assert!(page_of(&applet).daily.iter().all(|day| day.date != fourth));

    let _ = applet.handle(Message::DayPressed(fourth));
    assert_eq!(day_of(&applet), PressedDay::NoDay);
    assert_eq!(applet.day_scrolls, vec![NO_SCROLL]);
    apply(&mut applet, &[Message::DayPressed(fourth)]);
    assert_eq!(page_of(&applet).pressed, None);
}

/// What each way of opening asks for.
const OPENED: [PopupEffect; 3] = [
    PopupEffect::TooltipGone,
    PopupEffect::OpenSurface,
    PopupEffect::PopupOpened,
];

fn surface_of(popup: &Popup) -> Surface {
    popup.surface().expect("the popup is open")
}

/// Every event that changes nothing with no popup open.
fn events_with_no_opening(other: window::Id) -> Vec<PopupEvent> {
    vec![
        PopupEvent::SurfaceShown(other),
        PopupEvent::Escape(other),
        PopupEvent::SurfaceClosed(other),
        PopupEvent::PageChosen(Page::Settings),
        PopupEvent::LinkPressed("https://example.org".to_owned()),
        settings_act(PageEvent::Typed(Field::Search, "Lead".to_owned())),
        PopupEvent::Act(PageAct::DayPressed(date(3))),
        settings_part(PageEvent::SearchAnswered(
            1,
            "Lead".to_owned(),
            Ok(Vec::new()),
        )),
        settings_part(PageEvent::PlacesChanged(Vec::new())),
    ]
}

/// A user act on the settings page.
fn settings_act(event: PageEvent) -> PopupEvent {
    PopupEvent::Act(PageAct::Settings(event))
}

/// An event of the settings page that no user act makes.
fn settings_part(event: PageEvent) -> PopupEvent {
    PopupEvent::Part(PartEvent::Settings(event))
}

/// The settings page moved from its start state by `events`, in order.
fn page_after(events: Vec<PageEvent>) -> SettingsPage {
    let mut page = SettingsPage::default();
    for event in events {
        page.step(event);
    }
    page
}

/// The text typed in `field`.
fn typed(field: Field, text: &str) -> PageEvent {
    PageEvent::Typed(field, text.to_owned())
}

// The start option opens its page with no grab once the panel window is
// shown, and no page leaves the popup closed. A press before the window is
// shown opens the forecast page with the grab, drops the start page, and
// the window shown then opens nothing. A press with the popup closed opens
// the forecast page with the grab. Each opening reads the alerts. Every
// other event, before the start or with the popup closed, changes nothing;
// with the popup closed, so does the panel window shown again.
#[test]
fn the_popup_opens_once_from_the_start_and_from_a_press() {
    let mut popup = Popup::Starting(Some(Page::Settings));
    assert_eq!(popup.step(PopupEvent::MainWindowShown), OPENED);
    let shown = surface_of(&popup);
    assert_eq!((shown.page, shown.grab), (Page::Settings, false));

    let mut popup = Popup::Starting(None);
    assert!(popup.step(PopupEvent::MainWindowShown).is_empty());
    assert_eq!(popup, Popup::Closed);

    let mut popup = Popup::Starting(Some(Page::About));
    assert_eq!(popup.step(PopupEvent::ButtonPressed), OPENED);
    let pressed = surface_of(&popup);
    assert_eq!((pressed.page, pressed.grab), (Page::Forecast, true));
    assert!(popup.step(PopupEvent::MainWindowShown).is_empty());
    assert_eq!(surface_of(&popup), pressed);

    let mut popup = Popup::Closed;
    assert_eq!(popup.step(PopupEvent::ButtonPressed), OPENED);
    let pressed = surface_of(&popup);
    assert_eq!((pressed.page, pressed.grab), (Page::Forecast, true));

    for state in [Popup::Starting(Some(Page::About)), Popup::Closed] {
        let mut events = events_with_no_opening(pressed.id);
        // The panel window shown opens the start page before the start, so
        // only the closed popup takes it as an event that changes nothing.
        if state == Popup::Closed {
            events.push(PopupEvent::MainWindowShown);
        }
        for event in events {
            let mut popup = state.clone();
            assert!(popup.step(event.clone()).is_empty(), "{event:?}");
            assert_eq!(popup, state, "{event:?}");
        }
    }
}

// In an open popup: Escape closes an open source list on the settings
// page, then the note on the forecast page, and only then the popup. A
// press, a link and the compositor's close close it; a close, an Escape or
// a first showing of another surface, and the panel window shown, change
// nothing. Its own first showing logs its page.
#[test]
fn escape_closes_the_innermost_part_and_another_surface_changes_nothing() {
    let mut popup = Popup::Closed;
    popup.step(PopupEvent::ButtonPressed);
    let id = surface_of(&popup).id;
    let other = window::Id::unique();
    let kept = popup.clone();
    for event in [
        PopupEvent::Escape(other),
        PopupEvent::SurfaceClosed(other),
        PopupEvent::SurfaceShown(other),
        PopupEvent::MainWindowShown,
    ] {
        assert!(popup.step(event.clone()).is_empty(), "{event:?}");
        assert_eq!(popup, kept, "{event:?}");
    }
    assert_eq!(
        popup.step(PopupEvent::SurfaceShown(id)),
        [PopupEffect::LogShown(Page::Forecast)]
    );

    popup.step(PopupEvent::Act(PageAct::MarkPressed));
    assert!(popup.step(PopupEvent::Escape(id)).is_empty());
    assert!(!popup.opening().unwrap().note.is_open());

    popup.step(PopupEvent::PageChosen(Page::Settings));
    let entry = Some(PlaceEntry::default());
    popup.step(settings_act(PageEvent::ListPressed(0, entry)));
    assert_eq!(popup.opening().unwrap().settings.open_row(), Some(0));
    assert!(popup.step(PopupEvent::Escape(id)).is_empty());
    assert_eq!(popup.opening().unwrap().settings.open_row(), None);
    assert_eq!(
        popup.step(PopupEvent::Escape(id)),
        [PopupEffect::DestroySurface(id)]
    );
    assert_eq!(popup, Popup::Closed);

    popup.step(PopupEvent::ButtonPressed);
    let id = surface_of(&popup).id;
    let link = "https://example.org".to_owned();
    assert_eq!(
        popup.step(PopupEvent::LinkPressed(link.clone())),
        [PopupEffect::DestroySurface(id), PopupEffect::OpenLink(link)]
    );
    popup.step(PopupEvent::ButtonPressed);
    let id = surface_of(&popup).id;
    assert!(popup.step(PopupEvent::SurfaceClosed(id)).is_empty());
    assert_eq!(popup, Popup::Closed);
    popup.step(PopupEvent::ButtonPressed);
    let id = surface_of(&popup).id;
    assert_eq!(
        popup.step(PopupEvent::ButtonPressed),
        [PopupEffect::DestroySurface(id)]
    );
    assert_eq!(popup, Popup::Closed);
}

// A new opening after a close keeps nothing of the last one: not the
// pressed day, an expanded card, the line of the others, the body offset,
// a typed text, a message, an open list, an open note, the page computed
// or logged, nor the page it was closed on.
#[test]
fn a_new_opening_keeps_nothing_of_the_last() {
    let mut popup = Popup::Closed;
    popup.step(PopupEvent::ButtonPressed);
    let open = popup.opening_mut().unwrap();
    open.selection.day = PressedDay::Day(date(3));
    open.cards = popup::AlertCards {
        block: popup::CardBlock::AllShown,
        cards: vec![("alert".to_owned(), popup::CardState::Expanded)],
    };
    open.body_offset = 120.0;
    open.note = MarkNote::ByBoth;
    open.settings = page_after(vec![
        typed(Field::Search, "Lead"),
        typed(Field::Coordinates, "39.7"),
        PageEvent::CoordinatesAdded(Ok(Adding::Full)),
        PageEvent::ListPressed(0, Some(PlaceEntry::default())),
    ]);
    open.forecast = Some(super::tests::page_with_alerts(None));
    open.logged_body = Some("alerts".to_owned());
    open.page = Page::About;
    let last = open.id;
    popup.step(PopupEvent::ButtonPressed);
    popup.step(PopupEvent::ButtonPressed);
    let open = popup.opening().unwrap();
    assert_ne!(open.id, last);
    assert_eq!((open.page, open.grab), (Page::Forecast, true));
    assert!(!open.note.is_open());
    assert_eq!(open.settings, SettingsPage::default());
    assert_eq!(open.cards, popup::AlertCards::START);
    assert_eq!(open.selection.day, PressedDay::NoDay);
    assert_eq!(open.body_offset, 0.0);
    assert_eq!(open.forecast, None);
    assert_eq!(open.logged_body, None);
}

// Through the applet: with the start option waiting, a press before the
// panel window is shown opens one popup on the forecast page with the
// grab, and the window shown then opens none. A search typed with the
// popup closed is not in the field of the next opening.
#[test]
fn a_press_before_the_start_opens_one_popup_and_a_closed_popup_takes_no_text() {
    let mut applet = open_applet();
    applet.send(Message::Pressed(button()));
    applet.popup = Popup::Starting(Some(Page::Settings));
    applet.send(Message::Pressed(button()));
    let pressed = surface_of(&applet.popup);
    assert_eq!((pressed.page, pressed.grab), (Page::Forecast, true));
    let main = applet.core.main_window_id().unwrap();
    applet.send(Message::Opened(main, cosmic::iced::Size::new(40.0, 30.0)));
    assert_eq!(surface_of(&applet.popup), pressed);

    applet.send(Message::Pressed(button()));
    applet.send(Message::SearchInput("Leadville".to_owned()));
    applet.send(Message::Pressed(button()));
    assert_eq!(applet.settings_view().search_field, "");
}

/// An open popup on the forecast page.
fn open_popup() -> Popup {
    let mut popup = Popup::Closed;
    popup.step(PopupEvent::ButtonPressed);
    popup
}

fn opening(popup: &mut Popup) -> &mut Opening {
    popup.opening_mut().expect("the popup is open")
}

// In an open popup, a change of page closes the note. Coming to the
// settings page empties the coordinates field and its message, puts the
// row of the defaults back and closes a list, and keeps the search text.
// Leaving it drops an open question and closes a list, and keeps the typed
// texts. Coming back to the forecast page keeps the pressed day and puts
// the strip and the body back. A choice of the page already shown changes
// nothing.
#[test]
fn a_change_of_page_shows_and_leaves_the_settings_page_and_returns_the_day() {
    let mut popup = open_popup();
    let open = opening(&mut popup);
    open.note = MarkNote::ByBoth;
    open.selection.day = PressedDay::Day(date(3));
    open.body_offset = 80.0;
    open.settings = page_after(vec![
        PageEvent::RestoreAsked,
        PageEvent::RestoreConfirmed,
        typed(Field::Search, "Lead"),
        typed(Field::Coordinates, "39.7"),
        PageEvent::CoordinatesAdded(Ok(Adding::Full)),
        PageEvent::ListPressed(0, Some(PlaceEntry::default())),
    ]);
    assert_eq!(open.settings.restore(), page::Restore::Done);
    assert!(
        popup
            .step(PopupEvent::PageChosen(Page::Settings))
            .is_empty()
    );
    let shown = page_after(vec![typed(Field::Search, "Lead")]);
    let open = opening(&mut popup);
    assert_eq!((open.page, open.note), (Page::Settings, MarkNote::START));
    assert_eq!(open.settings, shown);

    open.settings.step(typed(Field::Coordinates, "39.7"));
    open.settings
        .step(PageEvent::CoordinatesAdded(Ok(Adding::Full)));
    let kept = popup.clone();
    assert!(
        popup
            .step(PopupEvent::PageChosen(Page::Settings))
            .is_empty()
    );
    assert_eq!(popup, kept);

    let open = opening(&mut popup);
    open.settings.step(PageEvent::RestoreAsked);
    open.settings
        .step(PageEvent::ListPressed(1, Some(PlaceEntry::default())));
    assert_eq!(open.settings.restore(), page::Restore::Question);
    assert_eq!(open.settings.open_row(), Some(1));
    let left = page_after(vec![
        typed(Field::Search, "Lead"),
        typed(Field::Coordinates, "39.7"),
        PageEvent::CoordinatesAdded(Ok(Adding::Full)),
    ]);
    assert!(popup.step(PopupEvent::PageChosen(Page::About)).is_empty());
    let open = opening(&mut popup);
    assert_eq!(open.page, Page::About);
    assert_eq!(open.settings, left);

    assert_eq!(
        popup.step(PopupEvent::PageChosen(Page::Forecast)),
        [PopupEffect::Scrolls(RETURN_TO_DAY)]
    );
    let open = opening(&mut popup);
    assert_eq!(open.page, Page::Forecast);
    assert_eq!(open.selection.day, PressedDay::Day(date(3)));
    assert_eq!(open.body_offset, 80.0);
    assert_eq!(open.settings, left);

    open.note = MarkNote::ByBoth;
    assert!(popup.step(PopupEvent::PageChosen(Page::About)).is_empty());
    assert_eq!(opening(&mut popup).note, MarkNote::START);
}

// In an open popup, each act on a page changes its own part alone and
// gives that part's effects: a press on a day of the row scrolls to it and
// `Back to now` to the left end; a press on a drawn card opens its
// statement once and a second press closes it, while a press on a hidden
// card does nothing; the line of the others, the mark, the note, the body,
// the typed texts, the source lists and the question of the defaults each
// change their own part. The body, and every act of the settings page, are
// taken only on their own page.
#[test]
fn each_act_on_a_page_changes_its_part_alone() {
    let denver = open_applet()
        .popup
        .opening()
        .and_then(|open| open.forecast.clone())
        .expect("the Denver page is computed");
    let row = denver.row();
    let mut popup = open_popup();
    popup.step(PopupEvent::Part(PartEvent::PageComputed(Box::new(denver))));
    let before = popup.clone();
    assert_eq!(
        popup.step(PopupEvent::Act(PageAct::DayPressed(row[1].date))),
        [PopupEffect::Scrolls(to_day(row[1].has_text))]
    );
    assert_eq!(
        opening(&mut popup).selection.day,
        PressedDay::Day(row[1].date)
    );
    assert_eq!(
        popup.step(PopupEvent::Act(PageAct::BackToNow)),
        [PopupEffect::Scrolls(TO_LEFT_END)]
    );
    assert_eq!(popup, before);

    let cards = super::tests::page_with_alerts(None);
    let drawn = cards.alerts.cards.iter().find(|card| !card.hidden).unwrap();
    let hidden = cards.alerts.cards.iter().find(|card| card.hidden).unwrap();
    let (drawn, hidden) = (drawn.id.clone(), hidden.id.clone());
    let ids = cards
        .alerts
        .cards
        .iter()
        .map(|card| card.id.clone())
        .collect();
    popup.step(PopupEvent::Part(PartEvent::AlertsListed(ids)));
    popup.step(PopupEvent::Part(PartEvent::PageComputed(Box::new(cards))));
    let before = popup.clone();
    assert!(
        popup
            .step(PopupEvent::Act(PageAct::CardPressed(hidden)))
            .is_empty()
    );
    assert_eq!(popup, before);
    assert_eq!(
        popup.step(PopupEvent::Act(PageAct::CardPressed(drawn.clone()))),
        [PopupEffect::StatementOpened(drawn.clone())]
    );
    assert_eq!(
        opening(&mut popup).cards.state(&drawn),
        Some(popup::CardState::Expanded)
    );
    assert!(
        popup
            .step(PopupEvent::Act(PageAct::CardPressed(drawn.clone())))
            .is_empty()
    );
    assert_eq!(popup, before);
    popup.step(PopupEvent::Act(PageAct::CardPressed(drawn.clone())));
    popup.step(PopupEvent::Act(PageAct::HideStatement(drawn)));
    assert_eq!(popup, before);

    let mut want = before.clone();
    let wanted = opening(&mut want);
    wanted.cards = wanted.cards.step(popup::CardsEvent::LinePressed).0;
    wanted.body_offset = 42.0;
    // A press opens the note, a press outside closes it, and the focus
    // that then comes to the mark opens it again.
    wanted.note = MarkNote::ByFocus;
    for act in [
        PageAct::ShowAllAlerts,
        PageAct::BodyScrolled(42.0),
        PageAct::MarkPressed,
        PageAct::OutsideNote,
        PageAct::MarkFocused(true),
        PageAct::Settings(typed(Field::Search, "Lead")),
        PageAct::Settings(typed(Field::Coordinates, "39.7")),
        PageAct::Settings(PageEvent::RestoreAsked),
    ] {
        assert!(
            popup.step(PopupEvent::Act(act.clone())).is_empty(),
            "{act:?}"
        );
    }
    assert_eq!(popup, want);

    popup.step(PopupEvent::PageChosen(Page::Settings));
    let before = popup.clone();
    popup.step(PopupEvent::Act(PageAct::BodyScrolled(7.0)));
    assert_eq!(popup, before);
    popup.step(settings_act(PageEvent::RestoreAsked));
    assert_eq!(
        opening(&mut popup).settings.restore(),
        page::Restore::Question
    );
    popup.step(settings_act(PageEvent::RestoreCancelled));
    assert_eq!(popup, before);
    let entry = Some(PlaceEntry::default());
    popup.step(settings_act(PageEvent::ListPressed(1, entry)));
    assert_eq!(opening(&mut popup).settings.open_row(), Some(1));
    popup.step(settings_act(PageEvent::ListDismissed));
    assert_eq!(popup, before);
    popup.step(settings_act(typed(Field::Search, "Lead")));
    assert_eq!(
        opening(&mut popup).settings,
        page_after(vec![typed(Field::Search, "Lead")])
    );
}

// In an open popup, each event that no user act makes changes its own
// part alone. A computed page whose body order is new logs it once; one
// that no longer shows the pressed day drops it, scrolls the strip to its
// left end and asks for the page once more. A list without an expanded
// alert forgets it, and a page with no mark closes the note. A
// change of place closes the note. The answer of the last search shows,
// and that of an earlier one is dropped. A change of the list that alters
// the row of an open source list closes it, and one that keeps the row
// keeps it. The line after a restore goes back to the row of the
// defaults.
#[test]
fn each_part_event_changes_its_part_alone() {
    let cards = super::tests::page_with_alerts(None);
    let body = forecast::body_line(&cards);
    let drawn = cards.alerts.cards.iter().find(|card| !card.hidden).unwrap();
    let drawn = drawn.id.clone();
    let mut popup = open_popup();
    let computed = PopupEvent::Part(PartEvent::PageComputed(Box::new(cards.clone())));
    assert_eq!(popup.step(computed.clone()), [PopupEffect::LogBody(body)]);
    assert!(popup.step(computed.clone()).is_empty());

    opening(&mut popup).selection.day = PressedDay::Day(date(3));
    assert_eq!(
        popup.step(computed.clone()),
        [PopupEffect::Scrolls(TO_LEFT_END), PopupEffect::ComputeAgain]
    );
    assert_eq!(opening(&mut popup).selection.day, PressedDay::NoDay);

    let ids = cards
        .alerts
        .cards
        .iter()
        .map(|card| card.id.clone())
        .collect();
    popup.step(PopupEvent::Part(PartEvent::AlertsListed(ids)));
    popup.step(PopupEvent::Act(PageAct::CardPressed(drawn.clone())));
    opening(&mut popup).note = MarkNote::ByBoth;
    let mut bare = cards;
    bare.alerts.cards.clear();
    bare.alerts.unsupported = None;
    popup.step(PopupEvent::Part(PartEvent::AlertsListed(Vec::new())));
    popup.step(PopupEvent::Part(PartEvent::PageComputed(Box::new(bare))));
    let open = opening(&mut popup);
    assert_eq!(open.cards.state(&drawn), None);
    assert_eq!(open.note, MarkNote::START);

    open.note = MarkNote::ByBoth;
    assert!(
        popup
            .step(PopupEvent::Part(PartEvent::PlaceChanged))
            .is_empty()
    );
    assert_eq!(opening(&mut popup).note, MarkNote::Closed { focused: true });

    let running = vec![
        typed(Field::Search, "Leadville"),
        PageEvent::SearchSent { last: 1 },
    ];
    opening(&mut popup).settings = page_after(running.clone());
    let before = popup.clone();
    let early = PageEvent::SearchAnswered(1, "Leadville".to_owned(), Ok(Vec::new()));
    assert!(popup.step(settings_part(early)).is_empty());
    assert_eq!(popup, before);
    let last = PageEvent::SearchAnswered(2, "Leadville".to_owned(), Ok(Vec::new()));
    assert!(popup.step(settings_part(last.clone())).is_empty());
    let answered = page_after(running.into_iter().chain([last]).collect());
    assert_ne!(answered, before.opening().unwrap().settings);
    assert_eq!(opening(&mut popup).settings, answered);

    let place = PlaceEntry::default();
    let mut other = place.clone();
    other.latitude = 39.74;
    opening(&mut popup)
        .settings
        .step(PageEvent::ListPressed(0, Some(place.clone())));
    popup.step(settings_part(PageEvent::PlacesChanged(vec![place])));
    assert_eq!(opening(&mut popup).settings.open_row(), Some(0));
    popup.step(settings_part(PageEvent::PlacesChanged(vec![other])));
    assert_eq!(opening(&mut popup).settings.open_row(), None);

    for (from, to) in [
        (
            vec![PageEvent::RestoreAsked, PageEvent::RestoreConfirmed],
            page::Restore::Row,
        ),
        (vec![PageEvent::RestoreAsked], page::Restore::Question),
    ] {
        opening(&mut popup).settings = page_after(from);
        assert!(popup.step(settings_part(PageEvent::LineShown)).is_empty());
        assert_eq!(opening(&mut popup).settings.restore(), to);
    }
}

// Text typed in the search field is a user act. Sent to a popup open on
// the forecast page as an event that no user act makes, it would skip the
// check of the page; a debug build stops there with a message that says
// so, rather than change the settings page while it is not shown.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "a user act was sent as a part event")]
fn a_user_act_sent_as_a_part_event_stops_a_debug_build() {
    let mut popup = Popup::Closed;
    popup.step(PopupEvent::ButtonPressed);
    popup.step(settings_part(typed(Field::Search, "Lead")));
}

// Before the start and with the popup closed, a computed page changes
// nothing: there is no opening to hold it.
#[test]
fn a_computed_page_with_no_opening_changes_nothing() {
    let page = super::tests::page_with_alerts(None);
    for state in [Popup::Starting(Some(Page::About)), Popup::Closed] {
        let mut popup = state.clone();
        let computed = PartEvent::PageComputed(Box::new(page.clone()));
        assert!(popup.step(PopupEvent::Part(computed)).is_empty());
        assert_eq!(popup, state);
    }
}

/// The start of the hour `index` of the strip of `hours`.
fn hour(index: i64) -> Time {
    Time::from_unix(1_795_485_600 + index * 3600)
}

/// A strip of the four hours from 0 to 3.
fn hours() -> Vec<Time> {
    (0..4).map(hour).collect()
}

fn with(day: PressedDay, hour: Option<Time>) -> Selection {
    Selection { day, hour }
}

const HOUR_INTO_VIEW: Scrolls = Scrolls {
    strip: None,
    body: Some(BodyScroll::HourIntoView),
};

// Each event, from a state with and without a selected hour, with the row
// of five days and a strip of four hours, gives the next day, the next
// hour and the scrolls of the table of the pressed day. A press on a
// column selects, moves or closes the hour and keeps the day; a press on a
// day of the row, `Back to now` and a day dropped by a computation close
// the hour; a press outside the row, a computation that keeps the day and
// a return to the page keep it, the computation only while the strip
// still has its column. Only opening or moving the hour's text moves the
// body, down into view, and a close or a computation moves nothing.
#[test]
fn each_event_gives_the_next_day_and_hour_and_their_scrolls() {
    use PressedDay::{Day, NoDay};
    use SelectionEvent::{
        BackToNow, ColumnPressed as Press, HourClosed, HourPressed, PageReturned, RowComputed,
    };
    let row = five_days();
    let strip = hours();
    let short: Vec<Time> = strip[1..].to_vec();
    let (words, plain, gone) = (date(24), date(25), date(30));
    let (t, u, away) = (Some(hour(0)), Some(hour(1)), hour(9));
    let cases: Vec<(Selection, SelectionEvent, &[Time], Selection, Scrolls)> = vec![
        // Selecting, moving and closing the hour, with no day and a day.
        (
            with(NoDay, None),
            HourPressed(hour(0)),
            &strip,
            with(NoDay, t),
            HOUR_INTO_VIEW,
        ),
        (
            with(NoDay, t),
            HourPressed(hour(0)),
            &strip,
            with(NoDay, None),
            NO_SCROLL,
        ),
        (
            with(NoDay, t),
            HourPressed(hour(1)),
            &strip,
            with(NoDay, u),
            HOUR_INTO_VIEW,
        ),
        (
            with(Day(words), None),
            HourPressed(hour(0)),
            &strip,
            with(Day(words), t),
            HOUR_INTO_VIEW,
        ),
        (
            with(Day(words), t),
            HourPressed(hour(0)),
            &strip,
            with(Day(words), None),
            NO_SCROLL,
        ),
        (
            with(Day(words), t),
            HourPressed(hour(1)),
            &strip,
            with(Day(words), u),
            HOUR_INTO_VIEW,
        ),
        // A column that the strip no longer has changes nothing.
        (
            with(NoDay, None),
            HourPressed(away),
            &strip,
            with(NoDay, None),
            NO_SCROLL,
        ),
        (
            with(Day(words), t),
            HourPressed(away),
            &strip,
            with(Day(words), t),
            NO_SCROLL,
        ),
        // Escape closes the hour and keeps the day, and with no hour
        // changes nothing.
        (
            with(NoDay, t),
            HourClosed,
            &strip,
            with(NoDay, None),
            NO_SCROLL,
        ),
        (
            with(Day(words), t),
            HourClosed,
            &strip,
            with(Day(words), None),
            NO_SCROLL,
        ),
        (
            with(NoDay, None),
            HourClosed,
            &strip,
            with(NoDay, None),
            NO_SCROLL,
        ),
        (
            with(Day(plain), None),
            HourClosed,
            &strip,
            with(Day(plain), None),
            NO_SCROLL,
        ),
        // A press on a day of the row, the pressed day included, closes
        // the hour; a press outside the row keeps it.
        (
            with(NoDay, t),
            Press(words),
            &strip,
            with(Day(words), None),
            to_day(true),
        ),
        (
            with(NoDay, t),
            Press(plain),
            &strip,
            with(Day(plain), None),
            to_day(false),
        ),
        (
            with(Day(words), t),
            Press(words),
            &strip,
            with(NoDay, None),
            TO_LEFT_END,
        ),
        (
            with(Day(words), t),
            Press(plain),
            &strip,
            with(Day(plain), None),
            to_day(false),
        ),
        (
            with(Day(plain), t),
            Press(words),
            &strip,
            with(Day(words), None),
            to_day(true),
        ),
        (
            with(NoDay, t),
            Press(gone),
            &strip,
            with(NoDay, t),
            NO_SCROLL,
        ),
        (
            with(Day(words), t),
            Press(gone),
            &strip,
            with(Day(words), t),
            NO_SCROLL,
        ),
        // `Back to now` closes the hour, with a day and with none.
        (
            with(Day(words), t),
            BackToNow,
            &strip,
            with(NoDay, None),
            TO_LEFT_END,
        ),
        (
            with(NoDay, t),
            BackToNow,
            &strip,
            with(NoDay, None),
            TO_LEFT_END,
        ),
        // A computation keeps the hour while the strip has it.
        (
            with(Day(words), t),
            RowComputed,
            &strip,
            with(Day(words), t),
            NO_SCROLL,
        ),
        (
            with(NoDay, t),
            RowComputed,
            &strip,
            with(NoDay, t),
            NO_SCROLL,
        ),
        (
            with(Day(words), t),
            RowComputed,
            &short,
            with(Day(words), None),
            NO_SCROLL,
        ),
        (
            with(NoDay, t),
            RowComputed,
            &short,
            with(NoDay, None),
            NO_SCROLL,
        ),
        (
            with(Day(gone), t),
            RowComputed,
            &strip,
            with(NoDay, None),
            TO_LEFT_END,
        ),
        // The return to the page keeps the hour.
        (
            with(Day(words), t),
            PageReturned,
            &strip,
            with(Day(words), t),
            RETURN_TO_DAY,
        ),
        (
            with(NoDay, t),
            PageReturned,
            &strip,
            with(NoDay, t),
            RETURN_WITH_NO_DAY,
        ),
    ];
    for (state, event, strip, next, scrolls) in cases {
        assert_eq!(
            state.step(event, &row, strip),
            (next, scrolls),
            "{state:?} {event:?}"
        );
    }
}

// A computation, from every state with and without an hour, against
// strips that hold the hour, another hour or none, never selects an hour,
// never moves the selection to another hour, and moves neither the strip
// nor the body unless it drops the day.
#[test]
fn a_computation_never_selects_or_moves_an_hour() {
    let row = five_days();
    let strips = [hours(), vec![hour(1)], Vec::new()];
    for day in every_state() {
        for selected in [None, Some(hour(0))] {
            for strip in &strips {
                let state = with(day, selected);
                let (next, scrolls) = state.step(SelectionEvent::RowComputed, &row, strip);
                assert!(next.hour.is_none() || next.hour == selected, "{state:?}");
                assert_eq!(scrolls.body, None, "{state:?}");
                if next.day == day {
                    assert_eq!(scrolls, NO_SCROLL, "{state:?}");
                }
            }
        }
    }
}

// In an open popup on the forecast page with an hour selected and the
// note open, the first Escape closes the note alone; the second closes
// the hour and keeps the day and the popup; the third closes the popup.
// On the settings page with an hour kept, Escape closes the popup at once.
// A popup opened after that has no hour.
#[test]
fn escape_closes_the_note_then_the_hour_then_the_popup() {
    let mut popup = open_popup();
    let id = surface_of(&popup).id;
    opening(&mut popup).selection.day = PressedDay::Day(date(24));
    opening(&mut popup).selection.hour = Some(hour(2));
    popup.step(PopupEvent::Act(PageAct::MarkPressed));
    assert!(opening(&mut popup).note.is_open());

    popup.step(PopupEvent::Escape(id));
    let open = opening(&mut popup);
    assert!(!open.note.is_open());
    assert_eq!(open.selection.hour, Some(hour(2)));

    popup.step(PopupEvent::Escape(id));
    let open = opening(&mut popup);
    assert_eq!(open.selection.hour, None);
    assert_eq!(open.selection.day, PressedDay::Day(date(24)));

    popup.step(PopupEvent::Escape(id));
    assert!(popup.opening().is_none());

    let mut popup = open_popup();
    let id = surface_of(&popup).id;
    assert_eq!(opening(&mut popup).selection.hour, None);
    opening(&mut popup).selection.hour = Some(hour(2));
    popup.step(PopupEvent::PageChosen(Page::Settings));
    assert_eq!(opening(&mut popup).selection.hour, Some(hour(2)));
    popup.step(PopupEvent::Escape(id));
    assert!(popup.opening().is_none());
    popup.step(PopupEvent::ButtonPressed);
    assert_eq!(opening(&mut popup).selection.hour, None);
}

// A press on a column of the strip that reaches the popup while the
// settings page is shown selects no hour, closes none, and leaves the
// body's offset; back on the forecast page the same press selects it.
#[test]
fn a_press_on_a_column_while_the_settings_page_is_shown_changes_nothing() {
    let page = super::tests::denver_page();
    let start = page.hourly[3].start;
    for selected in [None, Some(start)] {
        let mut popup = open_popup();
        let open = opening(&mut popup);
        open.forecast = Some(page.clone());
        open.selection.hour = selected;
        open.body_offset = 120.0;
        popup.step(PopupEvent::PageChosen(Page::Settings));
        let before = popup.clone();
        popup.step(PopupEvent::Act(PageAct::HourPressed(start)));
        assert_eq!(popup, before, "{selected:?}");
        assert_eq!(opening(&mut popup).body_offset, 120.0);
        popup.step(PopupEvent::PageChosen(Page::Forecast));
        popup.step(PopupEvent::Act(PageAct::HourPressed(start)));
        let expected = if selected.is_some() {
            None
        } else {
            Some(start)
        };
        assert_eq!(opening(&mut popup).selection.hour, expected, "{selected:?}");
    }
}

/// The body's offset of the forecast page in the open popup.
fn body_offset_of(applet: &Sundog) -> f32 {
    applet
        .popup
        .opening()
        .expect("the popup is open")
        .body_offset
}

// Through the applet, on the Denver page with the second day pressed and
// the body scrolled to 80 px, the settings page is shown. A press on the
// fourth day and a scroll of the body, sent from the forecast page drawn
// before, change nothing there, and after `Back` the forecast page shows
// the second day pressed and the body at 80 px. On the forecast page a
// scroll of the body sets the offset of the opening, and `Copy details`
// asks for the copy and leaves the opening as it was.
#[test]
fn an_act_of_the_forecast_page_counts_only_while_it_is_shown() {
    let mut applet = open_applet();
    let daily = page_of(&applet).daily;
    let (second, fourth) = (daily[1].date, daily[3].date);
    apply(
        &mut applet,
        &[Message::DayPressed(second), Message::BodyScrolled(80.0)],
    );
    assert_eq!(day_of(&applet), PressedDay::Day(second));
    assert_eq!(body_offset_of(&applet), 80.0);

    apply(&mut applet, &[Message::Show(Page::Settings)]);
    let before = applet.popup.clone();
    apply(
        &mut applet,
        &[Message::DayPressed(fourth), Message::BodyScrolled(0.0)],
    );
    assert_eq!(applet.popup, before);
    apply(&mut applet, &[Message::Show(Page::Forecast)]);
    assert_eq!(page_of(&applet).pressed, Some(second));
    assert_eq!(day_of(&applet), PressedDay::Day(second));
    assert_eq!(body_offset_of(&applet), 80.0);

    apply(&mut applet, &[Message::BodyScrolled(140.0)]);
    assert_eq!(body_offset_of(&applet), 140.0);
    let before = applet.popup.clone();
    applet.send(Message::CopyDetails);
    assert_eq!(applet.popup, before);
    assert_eq!(
        applet.popup.step(PopupEvent::Act(PageAct::CopyDetails)),
        [PopupEffect::CopyDetails]
    );
    assert_eq!(applet.popup, before);
}

/// The selected hour of the open popup, after checking that the page
/// drawn now marks its column alone and shows its text, or marks none and
/// shows no text when there is none.
fn hour_of(applet: &Sundog) -> Option<Time> {
    let hour = applet
        .popup
        .opening()
        .expect("the popup is open")
        .selection
        .hour;
    let page = page_of(applet);
    let marked: Vec<Time> = page
        .hourly
        .iter()
        .filter(|column| column.selected)
        .map(|column| column.start)
        .collect();
    assert_eq!(marked, hour.into_iter().collect::<Vec<_>>());
    assert_eq!(page.hour_text.map(|text| text.start), hour);
    hour
}

// On the Denver page with no day pressed, a press on a column selects its
// hour and shows `Back to now`, and a press on another column moves the
// hour there. The hour is the last column, tomorrow afternoon, which the
// strip still shows after each close: a second press on it, `Back to
// now`, Escape and a press on tomorrow each leave no hour, and with no
// day pressed no `Back to now`.
#[test]
fn a_press_selects_an_hour_and_each_close_lets_it_go() {
    let mut applet = open_applet();
    let id = applet.popup.surface().expect("the popup is open").id;
    let page = page_of(&applet);
    assert!(!page.hours_back);
    let (second, last) = (page.hourly[1].start, page.hourly.last().unwrap().start);
    let tomorrow = page.daily[0].date;

    apply(&mut applet, &[Message::HourPressed(second)]);
    assert_eq!(hour_of(&applet), Some(second));
    assert!(page_of(&applet).hours_back, "no `Back to now` with an hour");
    apply(&mut applet, &[Message::HourPressed(last)]);
    assert_eq!(hour_of(&applet), Some(last));
    apply(&mut applet, &[Message::HourPressed(last)]);
    assert_eq!(hour_of(&applet), None, "a second press");
    assert!(!page_of(&applet).hours_back);

    let closes = [
        ("back to now", Message::BackToNow),
        ("escape", Message::Escape(id)),
        ("press on a day", Message::DayPressed(tomorrow)),
    ];
    for (name, close) in closes {
        apply(&mut applet, &[Message::HourPressed(last)]);
        assert_eq!(hour_of(&applet), Some(last), "{name}");
        apply(&mut applet, &[close]);
        assert!(applet.popup.opening().is_some(), "{name} closed the popup");
        let page = page_of(&applet);
        assert!(page.hourly.iter().any(|hour| hour.start == last), "{name}");
        assert_eq!(hour_of(&applet), None, "{name}");
        assert_eq!(page.hours_back, page.pressed.is_some(), "{name}");
    }
    assert_eq!(page_of(&applet).pressed, Some(tomorrow));
}

// With Friday pressed, a press on its 6 AM column shows the text of the
// hour and the text of the day at once.
#[test]
fn an_hour_of_the_pressed_day_shows_with_the_text_of_the_day() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    // Friday is the fourth day of the Denver row.
    let friday = page_of(&applet).daily[3].date;
    apply(&mut applet, &[Message::DayPressed(friday)]);
    let page = page_of(&applet);
    assert!(
        page.hours_title.starts_with("Friday"),
        "{}",
        page.hours_title
    );
    let six = &page.hourly[page.hours_open_at];
    assert_eq!(six.time, "6 AM");
    apply(&mut applet, &[Message::HourPressed(six.start)]);
    assert_eq!(hour_of(&applet), Some(six.start));
    let page = page_of(&applet);
    assert_eq!(page.pressed, Some(friday));
    assert!(page.daily_text.is_some(), "the text of the day is gone");
    assert!(page.hour_text.is_some(), "the text of the hour is missing");
}

// A selected hour stays through the 30 s tick, a change of the unit and a
// visit to the settings page and back. The popup opened again after a
// close has no hour. The first hour selected again goes at the first tick
// after it ends, when the strip no longer shows its column.
#[test]
fn a_selected_hour_lasts_while_the_popup_is_open_and_the_strip_shows_it() {
    let mut applet = open_applet();
    let second = page_of(&applet).hourly[1].start;
    apply(&mut applet, &[Message::HourPressed(second)]);

    let now = crate::provider::sample_model().now;
    set_wall(now.plus(30));
    apply(&mut applet, &[Message::Tick]);
    assert_eq!(hour_of(&applet), Some(second), "the tick let the hour go");

    let celsius = Settings {
        unit: crate::config::UnitSetting::Celsius,
        ..crate::refresh::tests::denver_settings()
    };
    apply(&mut applet, &[Message::StartFailed(celsius)]);
    assert!(page_of(&applet).hourly[0].temperature.ends_with('°'));
    assert_eq!(hour_of(&applet), Some(second), "the unit let the hour go");

    apply(
        &mut applet,
        &[Message::Show(Page::Settings), Message::Show(Page::Forecast)],
    );
    assert_eq!(hour_of(&applet), Some(second), "the settings let it go");

    let press = Message::Pressed(button());
    apply(&mut applet, &[press.clone(), press]);
    assert_eq!(hour_of(&applet), None, "a new opening kept the hour");

    let first = page_of(&applet).hourly[0].start;
    apply(&mut applet, &[Message::HourPressed(first)]);
    assert_eq!(hour_of(&applet), Some(first));
    set_wall(first.plus(3600 + 30));
    apply(&mut applet, &[Message::Tick]);
    assert!(
        page_of(&applet).hourly.iter().all(|h| h.start != first),
        "the strip still shows the hour"
    );
    assert_eq!(hour_of(&applet), None, "an ended hour stayed");
}
