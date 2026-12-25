//! Tests of the vertical scroll of the forecast page's body: the offset
//! that brings a pressed day's text part into view, the presses that move
//! the body and the ones that leave it, and the page that comes back from
//! the settings page or the About page with its strip of hours and its
//! body as the user left them.

use super::*;

use crate::applet::expansion_tests::open_applet;
use crate::applet::font_tests::{FAMILIES, in_family};
use crate::applet::test_page::{TestPage, widget_operations};
use crate::applet::tests::{applet_with_model, button, page_of, set_wall};
use crate::applet::{Message, POPUP_PADDING, Sundog, forecast};
use crate::popup::Page;
use crate::time::Time;
use cosmic::Application;
use cosmic::iced::core::{Event, Size, mouse, window};
use cosmic::iced::runtime::user_interface::Cache;

/// The most that a measured offset may differ from the computed one: the
/// layout places boxes on fractions of a pixel.
pub(super) const MEASURED: f32 = 0.5;

/// The room of the popup's content for the forecast page that `applet`
/// shows, at the width and the most height that the popup takes for it in
/// the theme's font. A test that runs in each font family takes its room
/// from here, so that the view of the body is the one that the popup has
/// in that family and not the one of the font the fixed sizes came from.
pub(super) fn room_in_font(applet: &Sundog) -> Size {
    let shown = applet.shown_forecast();
    Size::new(
        forecast::popup_width(&shown) - 2.0 * POPUP_PADDING,
        applet.popup_cap(&shown) - 2.0 * POPUP_PADDING,
    )
}

/// What a walk of the forecast page finds: the box of the body's view, the
/// box of its content, its offset, the box of the text part when one is
/// open, and the offset of the strip of the hours.
#[derive(Debug)]
struct Found {
    view: Rectangle,
    content: Rectangle,
    offset: f32,
    text_part: Option<Rectangle>,
    strip: Option<f32>,
}

impl Found {
    /// The edges of the text part within the body's content.
    fn text_edges(&self) -> (f32, f32) {
        let part = self.text_part.expect("a text part is open");
        let top = part.y - self.content.y;
        (top, top + part.height)
    }

    /// The largest offset that the body's content allows.
    fn largest_offset(&self) -> f32 {
        (self.content.height - self.view.height).max(0.0)
    }
}

/// Walks `page`. A page without a body that scrolls, such as the settings
/// page, gives empty boxes and the offset 0.
fn found_in(page: &mut TestPage<'_>) -> Found {
    let walk = page.walk();
    let body = walk.scrollable(&BODY).unwrap_or_default();
    Found {
        view: body.view,
        content: body.content,
        offset: body.offset.y,
        text_part: walk.container(&TEXT_PART),
        strip: walk
            .scrollable(&forecast::HOURS_STRIP)
            .map(|strip| strip.offset.x),
    }
}

/// The open popup of an applet, laid out in a fixed room the way the
/// window lays it out: each message goes to `update`, the page shown
/// after it is laid out with the widget states of the page before, the
/// widget operations that the message asked for run on it, and then a
/// frame is drawn, at which the body and the strip of the hours report
/// where they stand.
pub(super) struct Popup {
    pub(super) applet: Sundog,
    pub(super) room: Size,
    pub(super) cache: Option<Cache>,
}

impl Popup {
    pub(super) fn new(applet: Sundog, room: Size) -> Self {
        let mut popup = Popup {
            applet,
            room,
            cache: Some(Cache::default()),
        };
        popup.frame(Task::none());
        popup
    }

    pub(super) fn page(&self) -> Page {
        self.applet.popup.surface().expect("the popup is open").page
    }

    /// Lays out the shown page, runs the widget operations of `task` on it,
    /// draws a frame, and hands the messages of the frame to the applet. It
    /// gives the body's offset after each of those operations.
    pub(super) fn frame(&mut self, task: Task<Message>) -> Vec<f32> {
        let cache = self.cache.take().unwrap_or_default();
        let content = self.applet.popup_content(self.page());
        let mut page = TestPage::on_cache(content, self.room, cache);
        let offsets = run(task, &mut page);
        let redraw = Event::Window(window::Event::RedrawRequested(
            cosmic::iced::core::time::Instant::now(),
        ));
        let answer = page.update(&[redraw], mouse::Cursor::Unavailable);
        self.cache = Some(page.into_cache());
        for message in answer.messages {
            if matches!(
                message,
                Message::BodyScrolled(_) | Message::HoursScrolled(_)
            ) {
                let _ = self.applet.update(message);
            }
        }
        offsets
    }

    pub(super) fn send(&mut self, message: Message) {
        let task = self.applet.update(message);
        self.frame(task);
    }

    /// Sends `message` as `send` does and gives the body's offset after
    /// each widget operation that it asked for. A step whose offset a
    /// later step puts back shows here, though not in the page after it.
    fn send_watching(&mut self, message: Message) -> Vec<f32> {
        let task = self.applet.update(message);
        self.frame(task)
    }

    /// The forecast page as it stands now.
    fn look(&mut self) -> Found {
        self.with_page(found_in)
    }

    /// Lays out the forecast page as it stands now, with the widget states
    /// of the last frame, and hands it to `use_page`, which may walk it or
    /// draw it.
    #[track_caller]
    pub(super) fn with_page<R>(&mut self, use_page: impl FnOnce(&mut TestPage<'_>) -> R) -> R {
        assert_eq!(self.page(), Page::Forecast);
        let cache = self.cache.take().unwrap_or_default();
        let content = self.applet.popup_content(Page::Forecast);
        let mut page = TestPage::on_cache(content, self.room, cache);
        let result = use_page(&mut page);
        self.cache = Some(page.into_cache());
        result
    }

    /// Scrolls the body to `y` as the user would, by hand.
    pub(super) fn scroll_by_hand(&mut self, y: f32) {
        self.frame(scroll_body_to(y));
    }

    fn day(&self, index: usize) -> crate::time::Date {
        page_of(&self.applet).daily[index].date
    }
}

/// Runs the widget operations that `task` asks for on `page`, in the order
/// the task hands them out, and gives the body's offset after each one.
fn run(task: Task<Message>, page: &mut TestPage<'_>) -> Vec<f32> {
    let mut offsets = Vec::new();
    for mut operation in widget_operations(task) {
        page.operate(operation.as_mut());
        offsets.push(found_in(page).offset);
    }
    offsets
}

pub(super) type Task<T> = cosmic::Task<cosmic::Action<T>>;

// Each case of the table of the body's scroll: the offset that the
// function gives from the offset, the view, and the text part's top and
// bottom equals the table's within 0.01 px.
#[test]
fn the_offset_for_a_text_part_matches_every_case_of_the_table() {
    crate::i18n::testing::english();
    let rows = crate::testing::read_tsv("expected/forecast/body-scroll.tsv");
    assert!(rows.len() >= 12, "{} cases", rows.len());
    for row in rows {
        let number = |name: &str| row[name].parse::<f32>().unwrap();
        let new = offset_into_view(
            number("offset"),
            number("view"),
            number("top"),
            number("bottom"),
        );
        assert!(
            (new - number("new")).abs() <= 0.01,
            "{}: {new}",
            row["case"]
        );
    }
}

// The Denver forecast in a popup at its largest height, its body at the
// top, in each font family, whose lines differ in height and so give
// another view and other edges of the text part. A press on Friday, the
// fourth day, opens a text part that ends below the view: the body moves
// at once by the least amount, so that the text part's bottom is at the
// view's bottom and its top still in view. A press on Saturday then,
// whose text part is in view already, leaves the offset; so does the 30 s
// tick. A second press on Saturday, and `Back to now` after a new press
// on it, close the text part and leave the offset, held within the
// shorter content.
#[test]
fn a_press_brings_the_text_part_into_view_by_the_least_move() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::a_press_brings_the_text_part_into_view_by_the_least_move",
            press_brings_the_text_part_into_view,
        );
    }
}

fn press_brings_the_text_part_into_view() {
    let applet = open_applet();
    let room = room_in_font(&applet);
    let mut popup = Popup::new(applet, room);
    assert_eq!(popup.look().offset, 0.0);
    let (friday, saturday) = (popup.day(3), popup.day(4));

    popup.send(Message::DayPressed(friday));
    assert!(page_of(&popup.applet).hours_title.starts_with("Friday"));
    let found = popup.look();
    let (top, bottom) = found.text_edges();
    let view = found.view.height;
    assert!(bottom > view, "Friday's text ends in view: {found:?}");
    let wanted = offset_into_view(0.0, view, top, bottom);
    assert!((wanted - (bottom - view)).abs() < 0.01);
    assert!(wanted > 0.0);
    assert!((found.offset - wanted).abs() <= MEASURED, "{found:?}");
    assert!(top >= found.offset, "the text's top left the view");
    let at_friday = found.offset;

    popup.send(Message::DayPressed(saturday));
    let found = popup.look();
    let (top, bottom) = found.text_edges();
    // The offset that Friday's press gave stands within half a pixel of the
    // computed one, so Saturday's text counts as in view within as much.
    assert!(
        top >= at_friday - MEASURED && bottom <= at_friday + found.view.height + MEASURED,
        "Saturday's text from {top} to {bottom} px is not in view at {at_friday} px: {found:?}"
    );
    let wanted = offset_into_view(at_friday, found.view.height, top, bottom);
    assert!((found.offset - wanted).abs() <= MEASURED, "{found:?}");
    assert!((found.offset - at_friday).abs() <= MEASURED, "{found:?}");

    set_wall(crate::provider::sample_model().now.plus(30));
    popup.send(Message::Tick);
    assert_eq!(page_of(&popup.applet).pressed, Some(saturday));
    assert!((popup.look().offset - at_friday).abs() <= MEASURED);

    popup.send(Message::DayPressed(saturday));
    let found = popup.look();
    assert_eq!(found.text_part, None);
    let held = at_friday.min(found.largest_offset());
    assert!((found.offset - held).abs() <= MEASURED, "{found:?}");

    popup.send(Message::DayPressed(saturday));
    let before = popup.look().offset;
    popup.send(Message::BackToNow);
    let found = popup.look();
    assert_eq!(found.text_part, None);
    let held = before.min(found.largest_offset());
    assert!((found.offset - held).abs() <= MEASURED, "{found:?}");
}

// The recorded London forecast, whose days have no text, with the
// body's view held at 400 px and the body scrolled to 100 px by hand. A
// press on each day of the row in turn opens no text part and leaves the
// body at 100 px, and so do a second press on the pressed day and a press
// on another day followed by `Back to now`. It runs in each font family,
// in the width that the popup takes in that family.
#[test]
fn a_press_on_a_day_without_text_leaves_the_body_where_it_is() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::a_press_on_a_day_without_text_leaves_the_body_where_it_is",
            press_on_a_day_without_text_leaves_the_body,
        );
    }
}

fn press_on_a_day_without_text_leaves_the_body() {
    let london = crate::provider::sample_model_with_own_words("om/london/forecast");
    let open = || {
        let (mut applet, _) = applet_with_model(london.clone());
        applet.send(Message::Pressed(button()));
        applet
    };
    // While the body scrolls, its view takes what the room leaves under
    // the header and over the menu, so a room shorter by the view's excess
    // over 400 px gives a view of 400 px.
    let at_cap = room_in_font(&open());
    let half = Size::new(at_cap.width, at_cap.height / 2.0);
    let found = Popup::new(open(), half).look();
    assert!(found.largest_offset() > 0.0, "{found:?}");
    let room = Size::new(at_cap.width, half.height - (found.view.height - 400.0));
    let mut popup = Popup::new(open(), room);
    let found = popup.look();
    assert!((found.view.height - 400.0).abs() <= MEASURED, "{found:?}");
    assert!(found.largest_offset() > 100.0, "{found:?}");
    popup.scroll_by_hand(100.0);
    assert_eq!(popup.look().offset, 100.0);

    for index in 0..page_of(&popup.applet).daily.len() {
        let day = popup.day(index);
        popup.send(Message::DayPressed(day));
        assert_eq!(page_of(&popup.applet).pressed, Some(day));
        let found = popup.look();
        assert_eq!(found.text_part, None, "day {index} has text");
        assert!(
            (found.offset - 100.0).abs() <= MEASURED,
            "day {index}: {found:?}"
        );
    }

    // A second press on the last day, which is pressed, leaves no day
    // pressed. A press on the first day presses it, and `Back to now`
    // leaves none again. The content keeps its height through these three
    // steps, so the body is at 100 px after every widget operation of each
    // step and on the page after it.
    let last = popup.day(page_of(&popup.applet).daily.len() - 1);
    let first = popup.day(0);
    let steps = [
        ("second press", Message::DayPressed(last), None),
        ("other day", Message::DayPressed(first), Some(first)),
        ("back to now", Message::BackToNow, None),
    ];
    for (step, message, pressed) in steps {
        let offsets = popup.send_watching(message);
        assert!(
            offsets.iter().all(|y| (y - 100.0).abs() <= MEASURED),
            "{step}: {offsets:?}"
        );
        assert_eq!(page_of(&popup.applet).pressed, pressed, "{step}");
        let found = popup.look();
        assert_eq!(found.text_part, None, "{step}");
        assert!(
            (found.offset - 100.0).abs() <= MEASURED,
            "{step}: {found:?}"
        );
    }
}

// The Denver forecast at the popup's largest height, Friday pressed, in
// each font family at the popup's width and largest height in that
// family: the strip of the hours stands at Friday's first hour from 6 AM
// and the body at the offset that brings Friday's text part into view,
// measured in that family's layout. Settings and `Back`, then About and
// `Back`, each bring the forecast page back with Friday pressed, the
// strip at the same place and the body at the same offset, so that an
// offset kept from another font's layout fails.
#[test]
fn the_page_comes_back_with_the_pressed_days_strip_and_the_body_as_left() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::the_page_comes_back_with_the_pressed_days_strip_and_the_body_as_left",
            page_comes_back_with_the_pressed_days_strip_and_the_body,
        );
    }
}

fn page_comes_back_with_the_pressed_days_strip_and_the_body() {
    let applet = open_applet();
    let room = room_in_font(&applet);
    let mut popup = Popup::new(applet, room);
    let friday = popup.day(3);
    popup.send(Message::DayPressed(friday));
    let page = page_of(&popup.applet);
    let open_at = page.hours_open_at;
    assert!(open_at > 0);
    let pressed = popup.look();
    let strip = pressed.strip.unwrap();
    // The strip stands at a whole pixel, and a measured column need not.
    let expected = open_at as f32 * (forecast::hour_column_width(&page) + forecast::HOUR_GAP);
    assert!((strip - expected).abs() <= 0.5, "{strip} {expected}");
    let (top, bottom) = pressed.text_edges();
    let wanted = offset_into_view(0.0, pressed.view.height, top, bottom);
    assert!(wanted > 0.0, "Friday's text ends in view: {pressed:?}");
    assert!(
        (pressed.offset - wanted).abs() <= MEASURED,
        "{pressed:?}, {wanted}"
    );

    for other in [Page::Settings, Page::About] {
        popup.send(Message::Show(other));
        assert_eq!(popup.page(), other);
        popup.send(Message::Show(Page::Forecast));
        assert_eq!(page_of(&popup.applet).pressed, Some(friday));
        let back = popup.look();
        assert_eq!(back.strip, Some(strip), "after {other:?}");
        assert!(
            (back.offset - pressed.offset).abs() <= MEASURED,
            "after {other:?}: {back:?}"
        );
    }
}

// The Denver forecast at the popup's largest height, Friday pressed, and
// then the body scrolled back to the top by hand, so that Friday's text
// part ends below the view. Settings and `Back`, then About and `Back`,
// each bring the page back with the body at the top as the user left it,
// and no step of the return moves it from there: the return puts back
// the kept offset and does not bring the text part into view again, which
// here would move the body down, even if a later step put it back. It
// runs in each font family, at the popup's width and largest height in
// that family.
#[test]
fn the_page_comes_back_with_the_text_part_out_of_view_as_left() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::the_page_comes_back_with_the_text_part_out_of_view_as_left",
            page_comes_back_with_the_text_part_out_of_view,
        );
    }
}

fn page_comes_back_with_the_text_part_out_of_view() {
    let applet = open_applet();
    let room = room_in_font(&applet);
    let mut popup = Popup::new(applet, room);
    let friday = popup.day(3);
    popup.send(Message::DayPressed(friday));
    assert!(popup.look().offset > 0.0);
    popup.scroll_by_hand(0.0);
    let left = popup.look();
    assert_eq!(left.offset, 0.0);
    let (top, bottom) = left.text_edges();
    let view = left.view.height;
    assert!(bottom > view, "Friday's text ends in view: {left:?}");
    assert!(offset_into_view(0.0, view, top, bottom) > MEASURED);

    for other in [Page::Settings, Page::About] {
        popup.send(Message::Show(other));
        assert_eq!(popup.page(), other);
        let steps = popup.send_watching(Message::Show(Page::Forecast));
        assert!(!steps.is_empty(), "the return scrolls nothing");
        assert!(
            steps.iter().all(|offset| offset.abs() <= MEASURED),
            "after {other:?}, the body at each step: {steps:?}"
        );
        assert_eq!(page_of(&popup.applet).pressed, Some(friday));
        let back = popup.look();
        assert!(back.offset.abs() <= MEASURED, "after {other:?}: {back:?}");
    }
}

// The Denver forecast with no day pressed, in a popup half as tall as its
// largest so that the body scrolls, the body scrolled to 100 px by hand.
// Settings and `Back` bring the forecast page back with the strip of the
// next 24 hours at its left end and the body at 100 px. It runs in each
// font family, from the popup's width and largest height in that family.
#[test]
fn with_no_day_pressed_the_page_comes_back_with_the_body_where_it_was() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::with_no_day_pressed_the_page_comes_back_with_the_body_where_it_was",
            no_day_pressed_page_comes_back_with_the_body,
        );
    }
}

fn no_day_pressed_page_comes_back_with_the_body() {
    let applet = open_applet();
    let at_cap = room_in_font(&applet);
    let room = Size::new(at_cap.width, at_cap.height / 2.0);
    let mut popup = Popup::new(applet, room);
    assert!(popup.look().largest_offset() > 100.0);
    popup.scroll_by_hand(100.0);
    assert_eq!(popup.look().offset, 100.0);

    popup.send(Message::Show(Page::Settings));
    popup.send(Message::Show(Page::Forecast));
    assert_eq!(page_of(&popup.applet).pressed, None);
    let back = popup.look();
    assert_eq!(back.strip, Some(0.0));
    assert!((back.offset - 100.0).abs() <= MEASURED, "{back:?}");
}

// The Denver forecast at 2 AM, after midnight: Monday, the last day of
// the row, has no hour from 6 AM, so its strip opens at its left end, and
// comes back there after Settings and `Back`, in each font family at the
// popup's width and largest height in that family.
#[test]
fn a_day_with_no_hour_from_6_am_comes_back_with_its_strip_at_the_left_end() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "applet::body_scroll::tests::a_day_with_no_hour_from_6_am_comes_back_with_its_strip_at_the_left_end",
            day_with_no_hour_from_6_am_comes_back_at_the_left_end,
        );
    }
}

fn day_with_no_hour_from_6_am_comes_back_at_the_left_end() {
    let after_midnight: jiff::Timestamp = "2026-11-25T09:00:00Z".parse().unwrap();
    let mut applet = open_applet();
    set_wall(Time::from_unix(after_midnight.as_second()));
    applet.send(Message::Tick);
    let room = room_in_font(&applet);
    let mut popup = Popup::new(applet, room);
    let monday = popup.day(4);
    popup.send(Message::DayPressed(monday));
    let shown = page_of(&popup.applet);
    assert_eq!(shown.hours_title, "Monday, November 30");
    assert_eq!(shown.hours_open_at, 0);
    popup.send(Message::Show(Page::Settings));
    popup.send(Message::Show(Page::Forecast));
    assert_eq!(page_of(&popup.applet).pressed, Some(monday));
    assert_eq!(popup.look().strip, Some(0.0));
}
