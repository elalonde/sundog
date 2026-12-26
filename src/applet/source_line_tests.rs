//! Tests of the line under the tiles of the card of the current
//! conditions, which says where the values come from: its words and its
//! link for a place of each forecast provider, the link drawn inside the
//! line, and what a press on the link does.

use super::*;

use super::alert_source_tests;
use super::test_page::{TestPage, card_room};
use super::tests::{
    CONTENT_WIDTH, OPENED, SCROLLING_WIDTH, accepting_opener, button, layout_in, leaves,
    refusing_opener, run_task, set_wall, test_wall,
};
use crate::config::{ClockSetting, PlaceEntry, UnitSetting};
use crate::popup::{CurrentView, PressedDay};
use crate::provider::recorded::{DENVER, DENVER_ALERTS, LONDON_POINTS, OUTSIDE_404, denver_now};
use crate::provider::{Area, SOURCES};
use crate::refresh::tests::{at, drive};
use crate::test_places::{denver, entry, settings_listing};
use crate::test_values::{Fields, date_of};
use crate::testing::{recorded, to_json, v02};
use cosmic::Application;
use cosmic::iced::Vector;
use serde_json::Value;

/// The applet over the recorded answers of `pairs`, through both
/// providers, with the test wall clock.
fn applet_over(pairs: &[(&str, &str)]) -> Sundog {
    let (mut applet, _) = alert_source_tests::applet_over(pairs, None);
    applet.wall = test_wall;
    applet
}

/// The expected forecast page of London in `unit`, the place outside the
/// US area whose forecast comes from the provider for such places.
fn london_expected(unit: &str) -> Value {
    v02::expected(&format!("expected/forecast/london-{unit}.json"))
}

/// The applet after a round over the recorded London forecast, with
/// London current at `source` (none for the default) and outside the US
/// area, in the unit and on the clock of the expected page `expected`, and
/// the wall clock at its moment. A place held outside asks its area once
/// after the start, so the point request of London gets the recorded
/// answer of a place outside.
fn london_applet(expected: &Value, source: Option<&str>) -> Sundog {
    let input = &expected["input"];
    let answer = "om/london/forecast";
    let url = recorded(answer).meta["url"].clone();
    let mut applet = applet_over(&[(url.as_str(), answer), (LONDON_POINTS, OUTSIDE_404)]);
    let london = entry(
        input.text("place_name"),
        input.number("latitude"),
        input.number("longitude"),
    );
    let settings = Settings {
        unit: match input.text("unit") {
            "celsius" => UnitSetting::Celsius,
            _ => UnitSetting::Fahrenheit,
        },
        clock: match input.text("clock") {
            "24" => ClockSetting::TwentyFourHour,
            _ => ClockSetting::TwelveHour,
        },
        ..settings_listing(vec![PlaceEntry {
            source: source.map(str::to_owned),
            area: Area::Outside,
            ..london
        }])
    };
    let now = input.time("now");
    let load = applet.refresh.settings_changed(settings, at(0));
    drive(&mut applet.refresh, load, 0, now.unix());
    assert!(applet.refresh.model().is_some(), "the round made a model");
    set_wall(now);
    applet
}

/// The link of the source line of the expected page `expected`, as its
/// text and its address.
fn expected_link(expected: &Value) -> (String, String) {
    let link = &expected["view"]["current"]["source_link"];
    (
        link[0].as_str().unwrap().to_owned(),
        link[1].as_str().unwrap().to_owned(),
    )
}

/// The card of the current conditions of the applet's forecast page now.
fn current_of(applet: &Sundog) -> CurrentView {
    applet
        .forecast_view()
        .current
        .expect("the page has a card of the current conditions")
}

/// The messages that the card of `current` sends for a press anywhere on
/// its parts, each once, laid out in the width of the popup's content. A
/// link inside a line of text is found too, since every part is pressed
/// all over.
fn card_presses(current: &CurrentView) -> Vec<String> {
    let parts = leaves(&layout_in(
        forecast::conditions_card(current),
        CONTENT_WIDTH,
    ));
    let mut card = TestPage::new(forecast::conditions_card(current), card_room());
    let mut sent: Vec<String> = Vec::new();
    for part in parts {
        for message in card.sweep(part) {
            let message = format!("{message:?}");
            if !sent.contains(&message) {
                sent.push(message);
            }
        }
    }
    sent
}

/// The message of a press on a link to `address`.
fn open(address: &str) -> String {
    format!("{:?}", Message::OpenLink(address.to_owned()))
}

// London at the default and outside the US area, after a round over its
// recorded forecast, in both units: the source line and its link equal the
// expected page, with the words of a forecast model and the provider's
// credit after the time, and they stay the same with each day of the row
// pressed, since a pressed day changes only the hours and the day's text.
#[test]
fn the_source_line_of_the_other_provider_has_its_credit_and_link() {
    crate::i18n::testing::english();
    for unit in ["fahrenheit", "celsius"] {
        let expected = london_expected(unit);
        let mut applet = london_applet(&expected, None);
        let mut views = vec![("now".to_owned(), None, expected["view"].clone())];
        for press in expected.list("presses") {
            let date = press.text("pressed");
            views.push((date.to_owned(), Some(date_of(date)), press["view"].clone()));
        }
        assert_eq!(views.len(), 6, "{unit}");
        applet.popup = Popup::Open(Box::new(Opening::new(Page::Forecast, false)));
        for (label, pressed, view) in views {
            applet.popup.opening_mut().unwrap().selection.day =
                pressed.map_or(PressedDay::NoDay, PressedDay::Day);
            let current = current_of(&applet);
            assert_eq!(
                to_json(&current.source),
                view["current"]["source"],
                "{unit} {label}"
            );
            assert_eq!(
                to_json(&current.source_link),
                view["current"]["source_link"],
                "{unit} {label}"
            );
        }
    }
}

// Denver at the default and inside the US area, after a round over the
// recorded answers of the US service: the source line has its words with
// no credit and no link, the written view state has no field of a link,
// and nothing in the drawn card opens an address.
#[test]
fn a_place_of_the_us_provider_has_a_source_line_with_no_link() {
    crate::i18n::testing::english();
    let applet = denver_applet();
    let current = current_of(&applet);
    let source = current
        .source
        .clone()
        .expect("a line for the current conditions");
    let (credit, _) = expected_link(&london_expected("celsius"));
    assert!(!source.contains(&credit), "{source}");
    assert!(!source.contains('·'), "{source}");
    assert_eq!(current.source_link, None);
    assert!(to_json(&current).get("source_link").is_none());
    let presses = card_presses(&current);
    assert!(
        presses.iter().all(|m| !m.contains("OpenLink")),
        "{presses:?}"
    );
}

/// The applet after a round over the recorded Denver answers, with Denver
/// current at the default and inside the US area, and the wall clock at
/// the moment of those answers.
fn denver_applet() -> Sundog {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    let mut applet = applet_over(&pairs);
    let settings = settings_listing(vec![PlaceEntry {
        source: None,
        area: Area::Inside,
        ..denver()
    }]);
    let now = denver_now();
    let load = applet.refresh.settings_changed(settings, at(0));
    drive(&mut applet.refresh, load, 0, now.unix());
    set_wall(now);
    applet
}

/// The source line of the card of the current conditions of `current`,
/// laid out as the forecast page lays it out, in the width of the page's
/// body while it scrolls: its box, and the distance of its top under the
/// grid of tiles.
fn source_line_box(current: &CurrentView) -> (Rectangle, f32) {
    let card = layout_in(forecast::conditions_card(current), SCROLLING_WIDTH);
    // The card wraps one column of three parts: the hero row, the grid of
    // tiles and the source line in its padding.
    let mut node = &card;
    let mut offset = Vector::new(0.0, 0.0);
    while node.children().len() == 1 {
        offset += Vector::new(node.bounds().x, node.bounds().y);
        node = &node.children()[0];
    }
    offset += Vector::new(node.bounds().x, node.bounds().y);
    let parts = node.children();
    assert_eq!(parts.len(), 3, "hero row, grid and source line");
    let grid = parts[1].bounds();
    let padded = parts[2].bounds();
    let line = parts[2].children()[0].bounds();
    let top = padded.y + line.y;
    let shown = Rectangle {
        x: offset.x + padded.x + line.x,
        y: offset.y + top,
        ..line
    };
    (shown, top - (grid.y + grid.height))
}

// The plain source line of Denver and the source line of London with its
// link each stand on the body line that the view computes for its words in
// the theme's font: in the width of the card, each is one line of that
// height, and both start at the same distance under the grid of tiles. A
// paragraph with a link left at the toolkit's own line height would be
// about 14 px tall.
#[test]
fn both_forms_of_the_source_line_stand_on_the_body_line() {
    crate::i18n::testing::english();
    let denver = current_of(&denver_applet());
    assert!(denver.source_link.is_none());
    let expected = london_expected("celsius");
    let london = current_of(&london_applet(&expected, None));
    assert!(london.source_link.is_some());
    let (plain, plain_gap) = source_line_box(&denver);
    let (linked, linked_gap) = source_line_box(&london);
    for (label, current, line) in [("plain", &denver, plain), ("with a link", &london, linked)] {
        let source = current
            .source
            .as_deref()
            .expect("the card has a source line");
        let body_line = measure::line_for(source, forecast::SOURCE_SIZE, cosmic::font::default());
        assert!(
            (line.height - body_line).abs() <= 0.5,
            "{label}: {} px tall, not {body_line} px",
            line.height
        );
    }
    assert!(
        (plain_gap - linked_gap).abs() <= 0.5,
        "{plain_gap} and {linked_gap} px under the grid"
    );
}

// Both builders of the source line, the plain one and the one with a link,
// take their line from the view's one function of the body line and set
// no line of their own. At the line's 11 px that function gives 21 px in
// every font the tests have, so a fixed 21 px would draw the same today
// and only fail a user whose font has a taller line; the source of the
// two builders is what shows it. The test expects each builder to call the
// function and to name neither the body line's least height nor 21 px.
#[test]
fn the_source_line_takes_its_line_from_the_body_line_function() {
    let source = include_str!("forecast.rs");
    for name in ["fn source_text(", "fn source_line("] {
        let start = source.find(name).unwrap_or_else(|| panic!("no {name}"));
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").expect("the function ends")];
        assert!(body.contains("line_for("), "{name} does not call line_for");
        for fixed in ["BODY_LINE", "21.0", "21_f32"] {
            assert!(!body.contains(fixed), "{name} sets its own line: {fixed}");
        }
    }
}

// The source line of London is drawn as one paragraph of two parts: the
// words up to the dot plain, so that they keep the muted colour of the
// line, and the credit with the address of the expected page, in the
// accent colour and underlined. A line that does not end with the link's
// text is drawn whole as one plain part, never with a word twice.
#[test]
fn the_credit_is_drawn_as_a_link_in_the_accent_colour_and_underlined() {
    crate::i18n::testing::english();
    let accent = Color::from_rgb(0.1, 0.5, 0.9);
    let expected = london_expected("fahrenheit");
    let current = current_of(&london_applet(&expected, None));
    let source = current.source.clone().unwrap();
    let (text, address) = current.source_link.expect("the line has a link");
    let link = (text.as_str(), address);
    let spans = forecast::source_spans(&source, link, accent);
    let text: String = spans.iter().map(|span| span.text.as_ref()).collect();
    assert_eq!(text, source);
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].link, None);
    assert_eq!(spans[0].color, None);
    assert!(!spans[0].underline);
    let (credit, address) = expected_link(&expected);
    assert_eq!(spans[1].text.as_ref(), credit);
    assert_eq!(spans[1].link, Some(address.as_str()));
    assert_eq!(spans[1].color, Some(accent));
    assert!(spans[1].underline);

    let plain = forecast::source_spans("From the forecast for 1:45 AM", link, accent);
    assert_eq!(plain.len(), 1);
    assert_eq!(plain[0].text.as_ref(), "From the forecast for 1:45 AM");
    assert_eq!(plain[0].link, None);
}

// London at the provider chosen for it, six hours after its forecast:
// the header shows its warning line, and the source line still ends with
// the credit and its link, which the drawn card still sends, since the
// source of a place never changes because its data is old.
#[test]
fn the_link_stays_while_the_warning_line_shows() {
    crate::i18n::testing::english();
    let expected = london_expected("celsius");
    let applet = london_applet(&expected, Some(SOURCES[1]));
    set_wall(expected["input"].time("now").plus(6 * 3600));
    let page = applet.forecast_view();
    assert!(page.header.warning.is_some(), "{:?}", page.header);
    let current = page.current.expect("the card stays");
    let (credit, address) = expected_link(&expected);
    assert_eq!(
        current.source_link,
        Some((credit.clone(), address.as_str()))
    );
    assert!(current.source.as_deref().unwrap().ends_with(&credit));
    assert!(card_presses(&current).contains(&open(&address)));
}

/// Opens the popup on the forecast page of London, presses the drawn link
/// of the source line, and runs the task the press gave, with `opener` as
/// the applet's opener. Gives the applet, the address of the link, the
/// addresses the opener was asked for before the task ran and after it,
/// and the lines that the answer of the opener logged.
fn press_source_link(
    opener: links::Opener,
) -> (Sundog, String, Vec<String>, Vec<String>, Vec<String>) {
    let expected = london_expected("fahrenheit");
    let mut applet = london_applet(&expected, None);
    applet.opener = opener;
    applet.send(Message::Pressed(button()));
    assert!(applet.popup.opening().is_some(), "the popup is open");
    let (_, address) = expected_link(&expected);
    let current = current_of(&applet);
    assert_eq!(
        card_presses(&current)
            .into_iter()
            .filter(|press| press.starts_with("OpenLink"))
            .collect::<Vec<_>>(),
        [open(&address)],
        "the card draws the one link of the source line"
    );
    OPENED.with(|opened| opened.borrow_mut().clear());
    let task = applet.update(Message::OpenLink(address.clone()));
    let before = OPENED.with(|opened| opened.borrow().clone());
    let messages = run_task(task);
    let after = OPENED.with(|opened| opened.borrow().clone());
    let _ = crate::take_logged();
    for (_, message) in messages {
        applet.send(message);
    }
    (applet, address, before, after, crate::take_logged())
}

// A press on the link of the source line of London closes the popup at
// once and hands the address of the expected page to the opener in a task
// of its own, not before it runs; an opener that hands the address on
// logs nothing.
#[test]
fn a_press_on_the_source_link_closes_the_popup_and_opens_it_in_the_background() {
    let (applet, address, before, after, logged) = press_source_link(accepting_opener);
    assert!(applet.popup.opening().is_none(), "the popup is closed");
    assert!(before.is_empty(), "{before:?}");
    assert_eq!(after, [address]);
    assert!(logged.is_empty(), "{logged:?}");
}

// An opener that fails on the link of the source line, as with no portal,
// gives one line in the log with the address and what went wrong, and the
// popup stays closed.
#[test]
fn a_failed_opener_of_the_source_link_logs_one_line_and_the_popup_still_closes() {
    let (applet, address, _, after, logged) = press_source_link(refusing_opener);
    assert!(applet.popup.opening().is_none(), "the popup is closed");
    assert_eq!(after, std::slice::from_ref(&address));
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].contains(&address), "{logged:?}");
    assert!(logged[0].contains("no portal in the tests"), "{logged:?}");
}
