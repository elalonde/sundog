//! Tests of the presses on the forecast page of the open popup: that the
//! card of the current conditions and the card of the days take no press
//! and never expand, that a column of the row of the days presses its day
//! and `Back to now` lets it go, how long a pressed day lasts, and where a
//! press leaves the strip of the hours.

use super::*;

use super::test_page::{
    TestPage, apply, card_room, middle_of, page_room, press_events, send, texts_at,
    widget_operations, words,
};
use super::tests::{button, denver_applet, page_of, set_wall};
use crate::popup::PressedDay;
use cosmic::Application;
use cosmic::iced::core::widget::operation;
use cosmic::iced::core::{Point, Vector};

/// `message` as `send` writes it, alone.
fn sent(message: Message) -> Vec<String> {
    vec![format!("{message:?}")]
}

/// The card of the current conditions of `shown`, as drawn.
fn conditions(shown: &ForecastView) -> Element<'static, Message> {
    forecast::conditions_card(shown.current.as_ref().unwrap())
}

/// An applet with the Denver forecast and its popup open.
pub(super) fn open_applet() -> Sundog {
    let (mut applet, _) = denver_applet();
    applet.send(Message::Pressed(button()));
    assert!(applet.popup.opening().is_some());
    applet
}

/// The messages that a click in the middle of the name of the day at
/// `index` sends from the card of the days of `shown`.
fn press_on_day(shown: &ForecastView, index: usize) -> Vec<String> {
    let days = texts_at(forecast::days_card(shown), card_room());
    let at = middle_of(&days, &shown.daily[index].day);
    send(forecast::days_card(shown), card_room(), &press_events(at))
}

// Neither forecast card expands or has a heading button. A press on the
// condition text or the padding of the conditions card sends nothing. The
// card of the days has the heading `5 DAYS` alone, with no `Full
// forecast` or `Less`, and a press on its heading, on its padding or in
// the gap between two columns sends nothing, with no day pressed and with
// one pressed; a press on a column sends only the press of its own day.
#[test]
fn no_card_expands_and_only_a_column_of_the_days_takes_a_press() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    let shown = page_of(&applet);
    let condition = &shown.current.as_ref().unwrap().condition;
    let texts = texts_at(conditions(&shown), card_room());
    for at in [middle_of(&texts, condition), Point::new(3.0, 3.0)] {
        assert_eq!(
            send(conditions(&shown), card_room(), &press_events(at)),
            Vec::<String>::new()
        );
    }

    let first = shown.daily[1].date;
    apply(&mut applet, &[Message::DayPressed(first)]);
    let pressed = page_of(&applet);
    assert_eq!(pressed.pressed, Some(first));
    for page in [&shown, &pressed] {
        let days = texts_at(forecast::days_card(page), card_room());
        let shown_words = words(&days);
        assert_eq!(shown_words.first(), Some(&"5 DAYS"), "{shown_words:?}");
        for label in [popup::FULL_FORECAST, popup::LESS, popup::BACK_TO_NOW] {
            assert!(!shown_words.contains(&label), "{shown_words:?}");
        }
        let left = middle_of(&days, &page.daily[0].day);
        let right = middle_of(&days, &page.daily[1].day);
        let gap = Point::new((left.x + right.x) / 2.0, left.y);
        for at in [middle_of(&days, "5 DAYS"), Point::new(3.0, 3.0), gap] {
            assert_eq!(
                send(forecast::days_card(page), card_room(), &press_events(at)),
                Vec::<String>::new(),
                "{at:?}"
            );
        }
        for (index, day) in page.daily.iter().enumerate() {
            assert_eq!(
                press_on_day(page, index),
                sent(Message::DayPressed(day.date))
            );
        }
    }
}

// A press on the third column presses its day: its column alone is
// marked, the hours card shows the day under its date with `Back to now`.
// A second press on that column lets it go, and so does a press on `Back
// to now`, each back to `Next 24 hours` with no mark. A press on the first
// column and then on the second leaves the second pressed, not none.
#[test]
fn a_press_on_a_day_presses_it_and_a_second_press_or_back_to_now_lets_it_go() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    let shown = page_of(&applet);
    let third = shown.daily[2].date;
    let marks = |page: &ForecastView| page.daily.iter().map(|d| d.marked).collect::<Vec<_>>();
    let hours_words = |page: &ForecastView| {
        let texts = texts_at(forecast::hours_card(page), card_room());
        words(&texts)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let none = |page: &ForecastView| {
        assert_eq!(page.pressed, None);
        assert_eq!(marks(page), [false; 5]);
        let words = hours_words(page);
        assert_eq!(words[0], popup::HOURS_TITLE.to_uppercase());
        assert!(!words.contains(&popup::BACK_TO_NOW.to_owned()), "{words:?}");
    };
    none(&shown);

    for message in press_on_day(&shown, 2) {
        assert_eq!(message, format!("{:?}", Message::DayPressed(third)));
    }
    apply(&mut applet, &[Message::DayPressed(third)]);
    let pressed = page_of(&applet);
    assert_eq!(pressed.pressed, Some(third));
    assert_eq!(marks(&pressed), [false, false, true, false, false]);
    let words = hours_words(&pressed);
    assert_eq!(words[0], pressed.hours_title.to_uppercase());
    assert_eq!(words[1], popup::BACK_TO_NOW);

    assert_eq!(press_on_day(&pressed, 2), sent(Message::DayPressed(third)));
    apply(&mut applet, &[Message::DayPressed(third)]);
    none(&page_of(&applet));

    apply(&mut applet, &[Message::DayPressed(third)]);
    let pressed = page_of(&applet);
    let texts = texts_at(forecast::hours_card(&pressed), card_room());
    let on_back = press_events(middle_of(&texts, popup::BACK_TO_NOW));
    assert_eq!(
        send(forecast::hours_card(&pressed), card_room(), &on_back),
        sent(Message::BackToNow)
    );
    apply(&mut applet, &[Message::BackToNow]);
    none(&page_of(&applet));

    let (first, second) = (shown.daily[0].date, shown.daily[1].date);
    apply(
        &mut applet,
        &[Message::DayPressed(first), Message::DayPressed(second)],
    );
    let moved = page_of(&applet);
    assert_eq!(moved.pressed, Some(second));
    assert_eq!(marks(&moved), [false, true, false, false, false]);
}

// The card of the days, drawn with libcosmic's dark and light themes:
// with no day pressed, nothing in it has the accent border of a pressed
// day. With the third day pressed, exactly one quad has it, with the
// style of a pressed day, and that quad lies under the third day's name
// and under no other day's name.
#[test]
fn only_the_column_of_the_pressed_day_is_drawn_marked() {
    let mut applet = open_applet();
    let shown = page_of(&applet);
    apply(&mut applet, &[Message::DayPressed(shown.daily[2].date)]);
    let pressed = page_of(&applet);
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let accent = forecast::accent(&theme);
        let marked = |page: &ForecastView| {
            let mut card = TestPage::new(forecast::days_card(page), card_room());
            card.draw(&theme)
                .quads
                .into_iter()
                .filter(|(_, _, border)| border.color == accent)
                .collect::<Vec<_>>()
        };
        assert_eq!(marked(&shown), []);

        let marks = marked(&pressed);
        assert_eq!(marks.len(), 1, "{marks:?}");
        let (bounds, colour, border) = marks[0];
        let style = forecast::pressed_day_style(&theme, true);
        assert_eq!(
            style.background,
            Some(cosmic::iced::Background::Color(colour))
        );
        assert_eq!(border, style.border);
        let texts = texts_at(forecast::days_card(&pressed), card_room());
        for (index, day) in pressed.daily.iter().enumerate() {
            let under = bounds.contains(middle_of(&texts, &day.day));
            assert_eq!(under, index == 2, "{}: {bounds:?}", day.day);
        }
    }
}

// The third day pressed stays pressed through the 30 s tick, the next
// round's forecast, a change of the unit, and a visit to the settings and
// the About page and back. After the popup closes and opens again no day
// is pressed, also when a press reached the applet while it was closed.
// The first day pressed, a tick just past the place's midnight, when that
// day has become today and left the row, lets it go for good: the applet
// keeps no date that the row no longer shows. Restore of the settings
// leaves no place, and so no row, and the day pressed before it goes with
// the row.
#[test]
fn a_pressed_day_lasts_while_the_popup_is_open_and_the_row_shows_it() {
    let mut applet = open_applet();
    let third = page_of(&applet).daily[2].date;
    apply(&mut applet, &[Message::DayPressed(third)]);
    let kept = |applet: &Sundog| page_of(applet).pressed == Some(third);
    assert!(kept(&applet));

    let now = crate::provider::sample_model().now;
    set_wall(now.plus(30));
    apply(&mut applet, &[Message::Tick]);
    assert!(kept(&applet), "the tick let the day go");

    let read = Clocks::read();
    let hour = Duration::from_secs(3600);
    let due = Clocks {
        boot: read.boot + hour,
        monotonic: read.monotonic + hour,
    };
    let next = applet
        .refresh
        .poll(due)
        .expect("a round is due an hour later");
    apply(
        &mut applet,
        &[Message::Done(Box::new(next.run_at(now.plus(60))))],
    );
    assert!(kept(&applet), "the new forecast let the day go");

    let celsius = Settings {
        unit: crate::config::UnitSetting::Celsius,
        ..crate::refresh::tests::denver_settings()
    };
    apply(&mut applet, &[Message::StartFailed(celsius)]);
    assert!(kept(&applet), "the change of unit let the day go");
    assert!(page_of(&applet).hourly[0].temperature.ends_with('°'));

    apply(
        &mut applet,
        &[
            Message::Show(Page::Settings),
            Message::Show(Page::Forecast),
            Message::Show(Page::About),
            Message::Show(Page::Forecast),
        ],
    );
    assert!(kept(&applet), "a change of page let the day go");

    apply(&mut applet, &[Message::Pressed(button())]);
    assert_eq!(applet.popup, Popup::Closed);
    apply(&mut applet, &[Message::DayPressed(third)]);
    apply(&mut applet, &[Message::Pressed(button())]);
    assert_eq!(page_of(&applet).pressed, None);

    let first = page_of(&applet).daily[0].date;
    apply(&mut applet, &[Message::DayPressed(first)]);
    assert_eq!(page_of(&applet).pressed, Some(first));
    // The tick comes 30 s after midnight in the forecast's own zone, the
    // first moment at which the pressed day is today.
    let model = crate::provider::sample_model();
    let zone = popup::place_zone(model.time_zone.as_deref(), None);
    assert_ne!(zone, jiff::tz::TimeZone::UTC, "the model has no zone");
    let midnight = jiff::civil::date(
        i16::try_from(first.year).unwrap(),
        i8::try_from(first.month).unwrap(),
        i8::try_from(first.day).unwrap(),
    )
    .to_zoned_datetime(zone)
    .unwrap()
    .timestamp()
    .as_second();
    set_wall(crate::time::Time::from_unix(midnight).plus(30));
    apply(&mut applet, &[Message::Tick]);
    let today = page_of(&applet);
    assert_ne!(today.daily[0].date, first, "the day is still in the row");
    assert_eq!(today.pressed, None);
    assert_eq!(
        applet.popup.opening().unwrap().selection.day,
        PressedDay::NoDay
    );
    assert!(!today.hours_back);

    let second = today.daily[1].date;
    apply(&mut applet, &[Message::DayPressed(second)]);
    assert_eq!(page_of(&applet).pressed, Some(second));
    apply(
        &mut applet,
        &[
            Message::Show(Page::Settings),
            Message::RestoreAsked,
            Message::Restore,
            Message::Show(Page::Forecast),
        ],
    );
    let restored = page_of(&applet);
    assert!(restored.daily.is_empty(), "Restore kept a place");
    assert_eq!(restored.pressed, None);
    assert_eq!(
        applet.popup.opening().unwrap().selection.day,
        PressedDay::NoDay
    );
}

/// The offsets of the strip of the hours and of the body of `page`; the
/// body is the outermost area that scrolls, which the walk gives last.
#[track_caller]
fn offsets(page: &mut TestPage<'_>) -> (Vector, Vector) {
    let found = page.walk();
    let strip = found
        .scrollable(&forecast::HOURS_STRIP)
        .expect("the page has the strip of the hours");
    let body = found
        .scrollables
        .last()
        .expect("the page has a body that scrolls");
    (strip.offset, body.offset)
}

// The body of the page scrolled down part of the way. A press on the
// third day scrolls the strip of the hours so that the day's column of
// 6 AM is at its left end. The strip moved
// by hand then stays where it was through the 30 s tick, which asks for
// no scroll. A press on the fourth day scrolls the strip to that day's
// 6 AM again; `Back to now` and a second press on the pressed day each
// put it back at its left end. Where a press leaves the body is tested
// with the body's own scroll.
#[test]
fn a_press_on_a_day_scrolls_the_strip_of_the_hours() {
    let mut applet = open_applet();
    let drawn = forecast::tests::forecast_page(page_of(&applet));
    let mut page = TestPage::new(drawn, page_room());
    page.turn_wheel(Point::new(tests::CONTENT_WIDTH / 2.0, 120.0), -120.0);
    let (strip, body) = offsets(&mut page);
    assert!(body.y > 0.0, "the body did not scroll: {body:?}");
    assert_eq!(strip, Vector::ZERO);

    let column = forecast::hour_column_width(&page_of(&applet)) + forecast::HOUR_GAP;
    let step = |applet: &mut Sundog, message: Message, page: TestPage<'_>| {
        let task = applet.update(message);
        let drawn = forecast::tests::forecast_page(page_of(applet));
        let mut page = TestPage::on_cache(drawn, page_room(), page.into_cache());
        let mut scrolls = widget_operations(task);
        for scroll in &mut scrolls {
            page.operate(scroll.as_mut());
        }
        let (strip, _) = offsets(&mut page);
        (page, strip, scrolls.len())
    };

    let shown = page_of(&applet);
    let (third, fourth) = (shown.daily[2].date, shown.daily[3].date);
    let (mut page, strip, _) = step(&mut applet, Message::DayPressed(third), page);
    let open_at = page_of(&applet).hours_open_at;
    assert!(open_at > 0);
    // The strip stands at a whole pixel, and a measured column need not.
    let expected = open_at as f32 * column;
    assert!((strip.x - expected).abs() <= 0.5, "{strip:?} {expected}");

    let mut by_hand = operation::scrollable::scroll_to(
        forecast::HOURS_STRIP.clone(),
        operation::scrollable::AbsoluteOffset {
            x: Some(100.0),
            y: None,
        },
    );
    page.operate(&mut by_hand);
    set_wall(crate::provider::sample_model().now.plus(30));
    let (page, strip, scrolls) = step(&mut applet, Message::Tick, page);
    assert_eq!(scrolls, 0);
    assert_eq!(strip.x, 100.0);
    assert_eq!(page_of(&applet).pressed, Some(third));

    let (page, strip, _) = step(&mut applet, Message::DayPressed(fourth), page);
    let expected = page_of(&applet).hours_open_at as f32 * column;
    assert!((strip.x - expected).abs() <= 0.5, "{strip:?} {expected}");
    assert_ne!(strip.x, 100.0);
    let (page, strip, _) = step(&mut applet, Message::BackToNow, page);
    assert_eq!(strip, Vector::ZERO);
    let (page, _, _) = step(&mut applet, Message::DayPressed(fourth), page);
    let (_, strip, _) = step(&mut applet, Message::DayPressed(fourth), page);
    assert_eq!(strip, Vector::ZERO);
    assert_eq!(page_of(&applet).pressed, None);
}
