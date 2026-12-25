//! Tests of the layout of the selected hour's card, measured in the laid
//! out popup: where the card opens and how tall it is, the point that ties
//! it to its column, the look of the selected column, the tooltip of a
//! column, the growth of the popup and the scrolls of the body and of the
//! strip of the hours. Every expected size is computed from the measures of
//! the layout, so that the tests hold in any font that draws the texts.

use super::BODY;
use super::tests::{MEASURED, Popup, Task, room_in_font};
use crate::applet::Message;
use crate::applet::expansion_tests::open_applet;
use crate::applet::font_tests::{FAMILIES, in_family, own_line};
use crate::applet::forecast::{
    self, BODY_LINE, CARD_PADDING, CARD_SPACING, HOUR_TEXT_SIZE, HOUR_TITLE_BELOW, HOUR_TITLE_SIZE,
};
use crate::applet::test_page::{Drawn, Focusable, key_event};
use crate::applet::tests::page_of;
use crate::popup::ForecastView;
use cosmic::iced::core::widget::Operation;
use cosmic::iced::core::{Color, Rectangle, Vector, mouse};
use cosmic::iced::widget::scrollable::{self, AbsoluteOffset};

/// What a walk of the forecast page finds, every box as laid out, before
/// any scroll moves it on the screen.
#[derive(Debug)]
struct Boxes {
    /// The body's view, its content and its offset.
    view: Rectangle,
    content: Rectangle,
    offset: f32,
    /// The strip's view, its content and its offset from its left end.
    strip_view: Rectangle,
    strip_content: Rectangle,
    strip_offset: f32,
    hours_card: Option<Rectangle>,
    hour_card: Option<Rectangle>,
    /// The band that the point is drawn in.
    band: Option<Rectangle>,
    focusables: Vec<Focusable>,
    texts: Vec<(String, Rectangle)>,
}

impl Boxes {
    /// The boxes of the strip's columns, in time order.
    fn columns(&self) -> Vec<Rectangle> {
        let strip = self.strip_content;
        self.focusables
            .iter()
            .map(|widget| widget.bounds)
            .filter(|bounds| {
                bounds.y >= strip.y && bounds.y + bounds.height <= strip.y + strip.height + MEASURED
            })
            .collect()
    }

    /// The box of `text`, which must be drawn once.
    fn text(&self, text: &str) -> Rectangle {
        let found: Vec<_> = self
            .texts
            .iter()
            .filter(|(words, _)| words == text)
            .collect();
        assert_eq!(found.len(), 1, "{text:?} is drawn {} times", found.len());
        found[0].1
    }

    /// Where `bounds`, a box of the strip's content, stands on the screen.
    fn in_strip(&self, bounds: Rectangle) -> Rectangle {
        bounds - Vector::new(self.strip_offset, self.offset)
    }

    /// Where `bounds`, a box of the body's content outside the strip,
    /// stands on the screen.
    fn in_body(&self, bounds: Rectangle) -> Rectangle {
        bounds - Vector::new(0.0, self.offset)
    }
}

impl Drawn {
    /// The paths drawn in `band`, a box on the screen.
    fn paths_in(&self, band: Rectangle) -> Vec<&(Rectangle, String)> {
        self.paths
            .iter()
            .filter(|(bounds, _)| band.contains(bounds.center()))
            .collect()
    }

    /// The colours of the texts drawn inside `bounds`, a box on the screen.
    fn colours_in(&self, bounds: Rectangle) -> Vec<Color> {
        self.texts
            .iter()
            .filter(|text| !text.words.is_empty() && bounds.contains(text.position))
            .map(|text| text.colour)
            .collect()
    }
}

fn walk(popup: &mut Popup) -> Boxes {
    let walk = popup.with_page(|page| page.walk());
    let body = walk.scrollable(&BODY).unwrap_or_default();
    let strip = walk.scrollable(&forecast::HOURS_STRIP).unwrap_or_default();
    Boxes {
        view: body.view,
        content: body.content,
        offset: body.offset.y,
        strip_view: strip.view,
        strip_content: strip.content,
        strip_offset: strip.offset.x,
        hours_card: walk.container(&forecast::HOURS_CARD),
        hour_card: walk.container(&forecast::HOUR_CARD),
        band: walk.container(&forecast::HOUR_POINT),
        focusables: walk.focusables,
        texts: walk.texts,
    }
}

fn draw(popup: &mut Popup, theme: &cosmic::Theme) -> Drawn {
    popup.with_page(|page| page.draw(theme))
}

/// The popup of the recorded Denver forecast at its width and largest
/// height in the theme's font, with its body at the top.
fn denver_at_cap() -> Popup {
    let applet = open_applet();
    let room = room_in_font(&applet);
    Popup::new(applet, room)
}

/// Runs `check`, a test of this module named `test`, in each font family.
fn in_each_family(test: &str, check: fn()) {
    for family in &FAMILIES {
        in_family(
            family,
            &format!("applet::body_scroll::hour_layout_tests::{test}"),
            check,
        );
    }
}

fn shown(popup: &Popup) -> ForecastView {
    page_of(&popup.applet)
}

/// The task that scrolls the strip of the hours to `x` from its left end,
/// as a drag of its bar would.
fn scroll_strip_to(x: f32) -> Task<Message> {
    scrollable::scroll_to(
        forecast::HOURS_STRIP.clone(),
        AbsoluteOffset {
            x: Some(x),
            y: None,
        },
    )
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= MEASURED
}

/// Checks that the point is drawn once in the band, as a filled square
/// turned by 45° with no line, its centre on the card's top edge and under
/// the middle of `column`, a box of the strip's content.
fn assert_point_under(popup: &mut Popup, column: Rectangle) {
    let boxes = walk(popup);
    let card = boxes.in_body(boxes.hour_card.expect("the hour's card is open"));
    let band = boxes.in_body(boxes.band.expect("the point's band is drawn"));
    let middle = boxes.in_strip(column).center_x();
    let drawn = draw(popup, &cosmic::Theme::dark());
    let paths = drawn.paths_in(band);
    assert_eq!(paths.len(), 1, "{paths:?}");
    let (point, path) = paths[0];
    assert!(path.starts_with("Fill"), "{path}");
    let diagonal = forecast::HOUR_POINT_SIDE * std::f32::consts::SQRT_2;
    assert!(
        near(point.width, diagonal) && near(point.height, diagonal),
        "{point:?}"
    );
    assert!(near(point.center_x(), middle), "{point:?} under {middle}");
    assert!(near(point.center_y(), card.y), "{point:?} on {card:?}");
}

/// Checks that no point is drawn in the band.
fn assert_no_point(popup: &mut Popup) {
    let boxes = walk(popup);
    let band = boxes.in_body(boxes.band.expect("the point's band is laid out"));
    let drawn = draw(popup, &cosmic::Theme::dark());
    assert_eq!(drawn.paths_in(band), Vec::<&(Rectangle, String)>::new());
}

// The Denver forecast in each font family, at the popup's largest height
// in that family, at its width and at a width 128 px less. A press on the
// fourth column opens the hour's card under the hours card, with the room
// that is between any two cards, as wide as the hours card, and as tall
// as its padding, the title's line, the room under the title and the
// lines of the text. Each line is the larger of 21 px and the own line of
// the faces that draw its text, so that lines of a fixed height fail in a
// family whose own line is taller. The title and the text are those of
// the hour, the text wraps onto more lines than the title takes and onto
// more lines in the narrower popup, no text of the card covers another,
// and the point stands on the card's top edge under the column's middle.
#[test]
fn a_press_on_a_column_opens_its_card_under_the_hours_card() {
    in_each_family(
        "a_press_on_a_column_opens_its_card_under_the_hours_card",
        press_on_a_column_opens_its_card,
    );
}

fn press_on_a_column_opens_its_card() {
    let wide = room_in_font(&open_applet());
    let narrow = cosmic::iced::Size::new(wide.width - 128.0, wide.height);
    let lines =
        [wide, narrow].map(|room| card_under_the_hours_card(Popup::new(open_applet(), room)));
    assert!(
        lines[1] > lines[0],
        "the text did not wrap again: {lines:?}"
    );
}

/// Presses the fourth column in `popup`, checks the card that opens, and
/// gives the height of the lines of its text.
fn card_under_the_hours_card(mut popup: Popup) -> f32 {
    assert_eq!(walk(&mut popup).hour_card, None);
    let fourth = shown(&popup).hourly[3].start;
    popup.send(Message::HourPressed(fourth));

    let hour_text = shown(&popup).hour_text.expect("the hour is selected");
    assert_eq!((hour_text.start, hour_text.under), (fourth, 3));
    let boxes = walk(&mut popup);
    let hours = boxes.hours_card.expect("the hours card is drawn");
    let card = boxes.hour_card.expect("the hour's card is open");
    assert!(
        near(card.y, hours.y + hours.height + CARD_SPACING),
        "{card:?} under {hours:?}"
    );
    assert!(
        near(card.x, hours.x) && near(card.width, hours.width),
        "{card:?} {hours:?}"
    );

    let title = boxes.text(&hour_text.title);
    let text = boxes.text(&hour_text.text);
    assert!(
        text.height > title.height,
        "the text did not wrap: {text:?}"
    );
    assert!(near(title.y, card.y + CARD_PADDING), "{title:?}");
    assert!(
        near(text.y, title.y + title.height + HOUR_TITLE_BELOW),
        "{text:?}"
    );
    let drawn = draw(&mut popup, &cosmic::Theme::dark());
    let lines_of = |words: &str, size: u16| {
        let found = drawn.texts.iter().find(|text| text.words == words);
        let text = found.expect("the text is drawn");
        text.lines as f32 * own_line(&text.faces, size).max(BODY_LINE)
    };
    let title_lines = lines_of(&hour_text.title, HOUR_TITLE_SIZE);
    let text_lines = lines_of(&hour_text.text, HOUR_TEXT_SIZE);
    assert!(
        text_lines > title_lines,
        "the text did not wrap: {text_lines}"
    );
    let tall = 2.0 * CARD_PADDING + title_lines + HOUR_TITLE_BELOW + text_lines;
    assert!(near(card.height, tall), "{card:?}, {tall}");
    assert!(
        near(text.width, card.width - 2.0 * CARD_PADDING),
        "{text:?}"
    );
    let column = forecast::hour_column_width(&shown(&popup));
    crate::applet::tests::assert_no_text_over_another(
        forecast::hour_text_part(&hour_text, 0.0, column),
        card.width,
    );

    // The body moved by the least amount that shows the card from the tip
    // of its point to its last line, from where it stood at the top.
    let (top, bottom) = shown_part(&boxes);
    let wanted = super::offset_into_view(0.0, boxes.view.height, top, bottom);
    assert!(near(boxes.offset, wanted), "{boxes:?}, {wanted}");

    let column = boxes.columns()[3];
    assert_point_under(&mut popup, column);
    text_lines
}

/// The edges, within the body's content, of the part of the hour's card
/// that a press brings into view: the tip of its point, above the card's
/// top edge, and the bottom of its last line, the padding above the card's
/// bottom edge.
fn shown_part(boxes: &Boxes) -> (f32, f32) {
    let card = boxes.hour_card.expect("the hour's card is open");
    let top = card.y - forecast::hour_point_reach() - boxes.content.y;
    let bottom = card.y + card.height - CARD_PADDING - boxes.content.y;
    (top, bottom)
}

/// The popup of the recorded Denver forecast at its width and largest
/// height in the theme's font, with the alerts of the recorded Ocean
/// Shores answer above its hours, so that its body is taller than the view
/// and scrolls.
fn denver_with_alerts_at_cap() -> Popup {
    let (mut applet, _) = crate::applet::tests::denver_applet();
    let now = crate::provider::sample_model().now;
    let alerts = crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", now);
    applet.refresh.hold_alerts(Some(alerts), None);
    applet.send(Message::Tick);
    applet.send(Message::Pressed(crate::applet::tests::button()));
    let room = room_in_font(&applet);
    let popup = Popup::new(applet, room);
    assert!(!shown(&popup).alerts.cards.is_empty(), "no alert card");
    popup
}

// The Denver forecast with alert cards above its hours, the body scrolled
// by hand so that the hours card ends at the bottom of the view. A press
// on the fourth column opens the hour's card below the view; the body
// moves at once by the least amount that brings the card's last line to
// the bottom of the view, and the tip of its point stays in view. It runs
// in each font family, whose lines give other edges to the cards.
#[test]
fn a_press_brings_the_hours_card_into_view_by_the_least_move() {
    in_each_family(
        "a_press_brings_the_hours_card_into_view_by_the_least_move",
        press_brings_the_hours_card_into_view,
    );
}

fn press_brings_the_hours_card_into_view() {
    let mut popup = denver_with_alerts_at_cap();
    let boxes = walk(&mut popup);
    let hours = boxes.hours_card.expect("the hours card is drawn");
    let end = hours.y + hours.height - boxes.content.y - boxes.view.height;
    assert!(end > 0.0, "the hours card ends in view: {boxes:?}");
    popup.scroll_by_hand(end);
    assert!(near(walk(&mut popup).offset, end));

    let fourth = shown(&popup).hourly[3].start;
    popup.send(Message::HourPressed(fourth));
    let boxes = walk(&mut popup);
    let (top, bottom) = shown_part(&boxes);
    assert!(bottom > end + boxes.view.height, "the card opened in view");
    assert!(
        near(boxes.offset, bottom - boxes.view.height),
        "{boxes:?}, {bottom}"
    );
    let wanted = super::offset_into_view(end, boxes.view.height, top, bottom);
    assert!(near(boxes.offset, wanted), "{boxes:?}, {wanted}");
    assert!(top >= boxes.offset, "the point's tip left the view");
}

// The same page with the hour's card opened and brought into view. Each
// way to close the card, a second press on its column, `Back to now` and
// Escape, leaves the body's offset where it was, held within the shorter
// content. A press on a day closes the card too and opens the day's text,
// which moves the body only as far as that text needs. It runs in each
// font family.
#[test]
fn a_close_of_the_hours_card_keeps_the_bodys_offset() {
    in_each_family(
        "a_close_of_the_hours_card_keeps_the_bodys_offset",
        close_of_the_hours_card_keeps_the_offset,
    );
}

fn close_of_the_hours_card_keeps_the_offset() {
    let largest = |boxes: &Boxes| (boxes.content.height - boxes.view.height).max(0.0);
    type Close = fn(&Popup) -> Message;
    let closes: [(&str, Close); 3] = [
        ("second press", |popup| {
            Message::HourPressed(shown(popup).hourly[3].start)
        }),
        ("back to now", |_| Message::BackToNow),
        ("escape", |popup| {
            Message::Escape(popup.applet.popup.surface().expect("open").id)
        }),
    ];
    for (way, close) in closes {
        let mut popup = denver_with_alerts_at_cap();
        let fourth = shown(&popup).hourly[3].start;
        popup.send(Message::HourPressed(fourth));
        let before = walk(&mut popup).offset;
        assert!(before > 0.0, "{way}: the body did not scroll");
        popup.send(close(&popup));
        assert_eq!(shown(&popup).hour_text, None, "{way}");
        let boxes = walk(&mut popup);
        let held = before.min(largest(&boxes));
        assert!(near(boxes.offset, held), "{way}: {boxes:?}, {held}");
    }

    let mut popup = denver_with_alerts_at_cap();
    popup.send(Message::HourPressed(shown(&popup).hourly[3].start));
    let before = walk(&mut popup).offset;
    let day = shown(&popup).daily[0].date;
    popup.send(Message::DayPressed(day));
    assert_eq!(shown(&popup).hour_text, None);
    let boxes = walk(&mut popup);
    let held = before.min(largest(&boxes));
    let days_text = popup
        .with_page(|page| page.walk())
        .container(&super::TEXT_PART)
        .expect("the day's text is open");
    let (top, bottom) = (
        days_text.y - boxes.content.y,
        days_text.y + days_text.height - boxes.content.y,
    );
    let wanted = super::offset_into_view(held, boxes.view.height, top, bottom);
    assert!(near(boxes.offset, wanted), "{boxes:?}, {wanted}");
}

/// Moves the keyboard focus to the next widget that takes it, as Tab
/// does, and draws a frame after the move. The toolkit's move first counts
/// the widgets and then focuses one, so its steps run until it ends.
fn focus_next(popup: &mut Popup) {
    use cosmic::iced::core::widget::operation::{Outcome, focusable};
    popup.with_page(|page| {
        let mut step: Box<dyn Operation> = Box::new(focusable::focus_next());
        loop {
            page.operate(step.as_mut());
            match step.finish() {
                Outcome::Chain(next) => step = next,
                _ => break,
            }
        }
    });
    popup.frame(Task::none());
}

// In each font family, the recorded Denver page is shorter than the
// popup's cap, the most height that the popup takes for it as that
// family lays it out; with an hour selected the page grows by the hour's
// card and the popup stands at that cap, its body scrolling.
#[test]
fn the_popup_grows_to_its_cap_with_an_hour_selected() {
    in_each_family(
        "the_popup_grows_to_its_cap_with_an_hour_selected",
        popup_grows_to_its_cap,
    );
}

fn popup_grows_to_its_cap() {
    use crate::applet::forecast::tests::forecast_page;
    use crate::applet::tests::popup_layout_under;
    let mut popup = denver_at_cap();
    let plain = shown(&popup);
    let (width, cap) = (
        forecast::popup_width(&plain),
        popup.applet.popup_cap(&plain),
    );
    let (closed, _) = popup_layout_under(forecast_page(plain), width, cap);
    assert!(closed.height < cap, "{closed:?} under {cap}");
    popup.send(Message::HourPressed(shown(&popup).hourly[3].start));
    let (open, _) = popup_layout_under(forecast_page(shown(&popup)), width, cap);
    assert!(near(open.height, cap), "{open:?} at {cap}");
    let boxes = walk(&mut popup);
    assert!(boxes.content.height > boxes.view.height, "{boxes:?}");
}

// The Denver forecast with the strip at its left end. The keyboard focus
// moves forward, as Tab moves it, one widget at a time until the 20th
// column has it. Each move to a column out of the strip's view scrolls the
// strip by the least amount: at the end the 20th column's right edge is at
// the right edge of the view. Enter on it then selects its hour, and the
// point of the card stands under the column's middle where it now is.
#[test]
fn the_strip_follows_the_focus_to_a_column_out_of_its_view() {
    use cosmic::iced::keyboard::{Key, key::Named};
    let mut popup = denver_at_cap();
    let boxes = walk(&mut popup);
    assert_eq!(boxes.strip_offset, 0.0);
    let twentieth = boxes.columns()[19];
    assert!(
        twentieth.x + twentieth.width > boxes.strip_view.x + boxes.strip_view.width,
        "the 20th column is in view: {boxes:?}"
    );
    let mut moves = 0;
    while !walk(&mut popup)
        .focusables
        .iter()
        .any(|widget| widget.focused && widget.bounds == twentieth)
    {
        moves += 1;
        assert!(moves < 100, "the focus never reached the 20th column");
        focus_next(&mut popup);
    }
    let boxes = walk(&mut popup);
    let column = boxes.in_strip(twentieth);
    let view = boxes.strip_view;
    assert!(
        near(column.x + column.width, view.x + view.width),
        "{column:?} in {view:?}"
    );

    let enter = key_event(Key::Named(Named::Enter));
    let messages = popup
        .with_page(|page| page.update(&[enter], mouse::Cursor::Unavailable))
        .messages;
    let start = shown(&popup).hourly[19].start;
    assert!(
        matches!(messages.as_slice(), [Message::HourPressed(sent)] if *sent == start),
        "{messages:?}"
    );
    popup.send(Message::HourPressed(start));
    assert_point_under(&mut popup, twentieth);
}

// The Denver forecast with the fourth hour selected. While the strip is
// scrolled so that the column's middle stands 9 px from the left end of
// its view, the point stands under that middle; at 7 px, and with the
// column wholly out of the view, there is no point; and back at the left
// end it stands under the column again.
#[test]
fn the_point_follows_its_column_and_is_not_drawn_past_the_strips_ends() {
    let mut popup = denver_at_cap();
    let fourth = shown(&popup).hourly[3].start;
    popup.send(Message::HourPressed(fourth));
    let column = walk(&mut popup).columns()[3];
    let left = walk(&mut popup).strip_content.x;
    let middle = column.center_x() - left;

    for (x, drawn) in [
        (middle - 9.0, true),
        (middle - 7.0, false),
        (middle + 40.0, false),
        (0.0, true),
    ] {
        popup.frame(scroll_strip_to(x));
        popup.frame(cosmic::Task::none());
        let boxes = walk(&mut popup);
        assert!(near(boxes.strip_offset, x), "{x}: {}", boxes.strip_offset);
        if drawn {
            assert_point_under(&mut popup, column);
        } else {
            assert_no_point(&mut popup);
        }
    }
}

// A forecast of five hours, whose strip fits its view, in a popup whose
// copy of the strip's offset is still 300 px, as a wider strip shown
// before left it. The toolkit reports no offset for a strip that fits, so
// the strip itself reports offset 0, and a press on the second column then
// opens the hour's card with the point under that column's middle.
#[test]
fn the_point_stands_under_its_column_in_a_strip_that_fits_after_a_wider_one() {
    use crate::applet::tests::{applet_with_model, button};
    let mut model = crate::provider::sample_model();
    model.hourly.entries.truncate(5);
    let (mut applet, _) = applet_with_model(model);
    applet.send(Message::Pressed(button()));
    let room = room_in_font(&applet);
    let mut popup = Popup::new(applet, room);
    let boxes = walk(&mut popup);
    assert!(
        boxes.strip_content.width <= boxes.strip_view.width,
        "{boxes:?}"
    );

    popup.send(Message::HoursScrolled(300.0));
    let second = shown(&popup).hourly[1].start;
    popup.send(Message::HourPressed(second));
    let column = walk(&mut popup).columns()[1];
    assert_point_under(&mut popup, column);
}

// The Denver forecast with the third hour selected, drawn with libcosmic's
// dark and light themes. Exactly one quad of the strip has the accent
// border: the selected column's whole box, filled with the accent colour at
// alpha 0.16 on the dark theme and 0.10 on the light one, with the border
// of 1 px and corners of 10 px. The column's time and temperature are in
// the accent colour and its chance keeps its own; the second column, which
// is neither selected nor the first of a day, has no text in the accent
// colour. With no hour selected no quad has the accent border.
#[test]
fn the_selected_column_is_drawn_in_the_accent_colour_of_the_theme() {
    let mut popup = denver_at_cap();
    let page = shown(&popup);
    assert!(!page.hourly[1].day_start && !page.hourly[2].day_start);
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let accent = forecast::accent(&theme);
        let drawn = draw(&mut popup, &theme);
        assert!(
            drawn
                .quads
                .iter()
                .all(|(_, _, border)| border.color != accent)
        );
    }
    popup.send(Message::HourPressed(page.hourly[2].start));
    let boxes = walk(&mut popup);
    let columns = boxes.columns();
    let (selected, other) = (boxes.in_strip(columns[2]), boxes.in_strip(columns[1]));
    for (theme, alpha) in [
        (cosmic::Theme::dark(), 0.16),
        (cosmic::Theme::light(), 0.10),
    ] {
        let accent = forecast::accent(&theme);
        let drawn = draw(&mut popup, &theme);
        let marked: Vec<_> = drawn
            .quads
            .iter()
            .filter(|(_, _, border)| border.color == accent)
            .collect();
        assert_eq!(marked.len(), 1, "{marked:?}");
        let (bounds, fill, border) = marked[0];
        assert!(
            near(bounds.x, selected.x)
                && near(bounds.y, selected.y)
                && near(bounds.width, selected.width)
                && near(bounds.height, selected.height),
            "{bounds:?} for {selected:?}"
        );
        assert_eq!(*fill, Color { a: alpha, ..accent });
        assert_eq!(border.width, 1.0);
        assert_eq!(border.radius, 10.0.into());

        let colours = drawn.colours_in(selected);
        assert!(
            colours.iter().filter(|colour| **colour == accent).count() >= 2,
            "{colours:?}"
        );
        assert!(
            colours
                .iter()
                .all(|colour| *colour == accent || *colour == forecast::CHANCE_COLOUR),
            "{colours:?}"
        );
        let colours = drawn.colours_in(other);
        assert!(
            !colours.is_empty() && !colours.contains(&accent),
            "{colours:?}"
        );
    }
}
