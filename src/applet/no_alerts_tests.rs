//! Tests of the mark in the header of the forecast page of a place that
//! gets alerts from no provider: where it shows and where it does not, its
//! place beside the place name, its tooltip, the keyboard focus, and the
//! note that a press or the focus opens under it, with what closes it.

use super::*;

use super::alert_steps_tests::middle;
use super::forecast::tests::{forecast_page, tooltip_after_rest};
use super::test_applet::new_applet;
use super::test_page::{TestPage, Walk, apply, card_room, click, key_event, renderer};
use super::tests::CONTENT_WIDTH;
use crate::config::PlaceEntry;
use crate::popup::{Header, Inputs, Unsupported};
use crate::provider::{Area, SOURCES};
use crate::test_inputs::{alert_source_cases, alert_source_of, alerts_of, new_cards, page_inputs};
use crate::test_places::{entry, settings_listing};
use crate::test_provider::silent_providers;
use crate::test_values::{Fields, error_of};
use crate::testing::expected;

/// The note as a press that brought no focus leaves it: open.
const PRESSED_OPEN: MarkNote = MarkNote::ByPress { focused: false };
use cosmic::iced::core::widget::{Id as WidgetId, Operation, operation};
use cosmic::iced::core::{Background, Font, Point, mouse};
use cosmic::iced::runtime::user_interface::Cache;
use std::time::Duration;

/// The provider that has a forecast everywhere and no alerts.
const OTHER: &str = SOURCES[1];

/// The padding of the header at each side.
const SIDE: f32 = forecast::HEADER_PADDING[1];

/// The forecast page of the expected case `name` of where the alerts of a
/// place come from, from its inputs, and the case itself.
pub(super) fn case_page(name: &str) -> (ForecastView, serde_json::Value) {
    let case = expected(&format!("expected/alerts/sources/{name}"));
    let input = &case["input"];
    let place = input["place"].as_str();
    let alerts = alerts_of(input);
    let error = error_of(&input["last_error"]);
    let zone = texts::place_zone(input["time_zone"].as_str(), None);
    let now = input.time("now");
    let page = popup::forecast_view(&Inputs {
        place,
        zone: &zone,
        alerts: alerts.as_ref(),
        alert_error: error.as_ref(),
        cards: &new_cards(alerts.as_ref(), place, now),
        alert_source: &alert_source_of(input),
        ..page_inputs(now)
    });
    (page, case)
}

/// Gives the keyboard focus to every widget that can take it, or takes it
/// from each.
struct SetFocus(bool);

impl Operation for SetFocus {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&WidgetId>,
        _bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        if self.0 {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

/// What a walk finds in `element`, laid out at the width of the popup's
/// content.
fn seen(element: Element<'_, Message>) -> Walk {
    TestPage::new(element, card_room()).walk()
}

/// The box of the mark: the one round button of 28 px at the top of the
/// page, if there is one.
fn mark_in(seen: &Walk) -> Option<Rectangle> {
    let marks: Vec<Rectangle> = seen
        .focusables
        .iter()
        .map(|widget| widget.bounds)
        .filter(|b| b.width == 28.0 && b.height == 28.0 && b.y < 40.0)
        .collect();
    assert!(marks.len() <= 1, "{marks:?}");
    marks.first().copied()
}

/// The box of the text `words` that the walk found, if it found it once.
fn text_box(seen: &Walk, words: &str) -> Option<Rectangle> {
    let found: Vec<Rectangle> = seen
        .texts
        .iter()
        .filter(|(text, _)| text == words)
        .map(|(_, bounds)| *bounds)
        .collect();
    assert!(found.len() <= 1, "{words}: {found:?}");
    found.first().copied()
}

// For each expected case of where the alerts of a place come from, the
// forecast page is drawn. In the cases of a place that gets alerts from no
// provider, and in those alone, the header has the round mark of 28 px
// with a bell of 16 px; a pointer that rests on the bell brings up a
// tooltip under it with the expected statement of the case. The switch
// here is the setting `alerts_with_other_sources`, which lets a place in
// the United States whose forecast comes from another provider still get
// the US alerts; the statement of a US place with that switch off says
// so. In every other case, a place with alerts, with an alert error, with
// no forecast provider or with no place, the page has no such mark.
#[test]
fn only_a_place_without_alerts_has_the_mark_with_its_statement() {
    crate::i18n::testing::english();
    let names = alert_source_cases();
    assert_eq!(names.len(), 17, "{names:?}");
    let mut marked = Vec::new();
    for name in &names {
        let (page, case) = case_page(name);
        let statement = case["alerts"]["unsupported"]["tooltip"].as_str();
        let drawn = seen(forecast_page(page.clone()));
        assert_eq!(mark_in(&drawn).is_some(), statement.is_some(), "{name}");
        let Some(statement) = statement else {
            continue;
        };
        marked.push(name.trim_end_matches(".json").to_owned());
        assert_eq!(case["alerts"]["unsupported"]["glyph"], "bell-off", "{name}");
        let mark = page.alerts.unsupported.clone().unwrap();
        assert_eq!(mark.glyph, "bell-off", "{name}");
        let header = || forecast::tests::header(&page.header, Some(&mark), MarkNote::START);
        let parts = super::tests::leaves(&super::tests::layout_in(header(), CONTENT_WIDTH));
        let glyph = parts
            .iter()
            .position(|p| p.width == 16.0)
            .expect("the bell is drawn");
        let (tooltip, sent) =
            tooltip_after_rest(header, CONTENT_WIDTH, glyph, Duration::from_millis(120));
        let tooltip = tooltip.expect("the tooltip shows after the rest");
        assert_eq!(tooltip.words, [statement], "{name}");
        let bell = parts[glyph];
        assert!(
            tooltip.bounds.y >= bell.y + bell.height,
            "{name}: {tooltip:?}"
        );
        assert_eq!(sent, 0, "{name}");
    }
    // Five of the cases are places without alerts: a place outside the
    // United States and one in an area that is not known, each with the
    // switch on and off, and a place in the United States with the switch
    // off. The count keeps the checks above from passing on no marked case at
    // all.
    assert_eq!(marked.len(), 5, "{marked:?}");
}

/// A mark with the statement of a place outside the United States.
fn london_mark() -> Unsupported {
    Unsupported {
        glyph: popup::UNSUPPORTED_GLYPH,
        tooltip: crate::provider::unsupported_statement(OTHER, Area::Outside, true),
    }
}

// The header of a place without alerts, with a long name and a warning
// line, laid out at the popup's width. The mark is a 28 px square at the
// right end of the place line, inside the header's side padding, and is
// centred on the place line's first line when the name is short. The
// place name keeps the header's width less the mark and 8 px, and wraps
// in it onto two lines or more, as tall as those lines of the place's
// line height; the warning line under both keeps the whole width.
#[test]
fn the_mark_sits_at_the_right_end_of_the_place_line() {
    crate::i18n::testing::english();
    let mark = london_mark();
    let short = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let drawn = seen(forecast::tests::header(
        &short,
        Some(&mark),
        MarkNote::START,
    ));
    let bell = mark_in(&drawn).expect("the mark is drawn");
    assert_eq!(bell.x + bell.width, CONTENT_WIDTH - SIDE, "{bell:?}");
    let place = text_box(&drawn, "London").unwrap();
    assert_eq!(place.x, SIDE);
    assert_eq!(place.width, CONTENT_WIDTH - 2.0 * SIDE - 28.0 - 8.0);
    assert_eq!(place.y + place.height / 2.0, bell.y + bell.height / 2.0);

    let long = Header {
        place: "Llanfairpwllgwyngyll, Isle of Anglesey, Wales, United Kingdom".to_owned(),
        warning: Some("Out of date, updated 3 h ago".to_owned()),
    };
    let drawn = seen(forecast::tests::header(&long, Some(&mark), MarkNote::START));
    let place = text_box(&drawn, &long.place).unwrap();
    assert_eq!(place.width, CONTENT_WIDTH - 2.0 * SIDE - 28.0 - 8.0);
    let lines = line_count(
        forecast::tests::header(&long, Some(&mark), MarkNote::START),
        CONTENT_WIDTH,
        &long.place,
    );
    assert!(lines >= 2, "the name does not wrap: {place:?}");
    let line = measure::line_for(&long.place, forecast::PLACE_SIZE, cosmic::font::bold());
    assert!(
        (place.height - line * lines as f32).abs() <= 0.5,
        "{place:?}"
    );
    let warning = text_box(&drawn, long.warning.as_deref().unwrap()).unwrap();
    assert_eq!(
        (warning.x, warning.width),
        (SIDE, CONTENT_WIDTH - 2.0 * SIDE)
    );
    assert!(warning.y >= place.y + place.height, "{warning:?}");

    // Without a mark the place name has the whole width.
    let drawn = seen(forecast::tests::header(&short, None, MarkNote::START));
    assert!(mark_in(&drawn).is_none());
    assert!(drawn.focusables.is_empty());
    assert_eq!(
        text_box(&drawn, "London").unwrap().width,
        CONTENT_WIDTH - 2.0 * SIDE
    );
}

/// The number of lines into which the layout broke the text `content` of
/// `element`, laid out at most `width` wide.
fn line_count(element: Element<'_, Message>, width: f32, content: &str) -> usize {
    line_widths(element, width, content).len()
}

/// The width of each line into which the layout broke the text `content`
/// of `element`, laid out at most `width` wide.
fn line_widths(element: Element<'_, Message>, width: f32, content: &str) -> Vec<f32> {
    use cosmic::iced::core::widget::{Tree, text::State, tree};
    type Paragraph = <cosmic::Renderer as cosmic::iced::core::text::Renderer>::Paragraph;

    fn find(tree: &Tree, content: &str) -> Option<Vec<f32>> {
        if tree.tag == tree::Tag::of::<State<Paragraph>>() {
            let paragraph = &tree.state.downcast_ref::<State<Paragraph>>().paragraph;
            if paragraph.as_text().content == content {
                let runs = paragraph.raw().buffer().layout_runs();
                return Some(runs.map(|run| run.line_w).collect());
            }
        }
        tree.children.iter().find_map(|child| find(child, content))
    }

    let mut element = element;
    let mut tree = cosmic::iced::core::widget::Tree::new(element.as_widget());
    let renderer = renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let _ = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    find(&tree, content).unwrap_or_else(|| panic!("{content} is not drawn"))
}

/// The width of `content` at `size` in `font` laid out on one line.
fn one_line_width(content: &str, size: u16, font: Font) -> f32 {
    let text = widget::text(content.to_owned()).size(size).font(font);
    super::tests::layout_in(text.into(), f32::INFINITY)
        .size()
        .width
}

/// An alert title of 71 characters, which wraps beside the chip of its
/// card in both families of the tests.
const LONG_TITLE: &str = "Coastal Flood Warning and High Surf Advisory for the Northwest Beaches.";

// In each family of the tests, three long texts are first checked to be
// wider on one line than the room they are drawn in: a place name of 62
// characters at 17 px bold in the header, an alert title of 71 characters
// at 15 px bold beside the chip of its card, and the statement of a place
// outside the alert service's area at 12 px in the note under the mark.
// Each then wraps onto two lines or more, and its box is as tall as the
// lines that the layout made, each of the line that the text is drawn on.
#[test]
fn a_long_place_name_title_and_statement_wrap_in_each_family() {
    crate::i18n::testing::english();
    use super::font_tests::{FAMILIES, assert_close, in_family};

    for family in &FAMILIES {
        in_family(
            family,
            "applet::no_alerts_tests::a_long_place_name_title_and_statement_wrap_in_each_family",
            || {
                let bold = cosmic::font::bold();
                let regular = cosmic::font::default();
                let place = super::hours_tests::LONG_PLACE;
                let header = || {
                    let shown = Header {
                        place: place.to_owned(),
                        warning: None,
                    };
                    forecast::tests::header(&shown, None, MarkNote::START)
                };
                assert_eq!(LONG_TITLE.chars().count(), 71);
                let card = crate::popup::AlertCard {
                    title: LONG_TITLE.to_owned(),
                    ..crate::applet::tests::page_with_alerts(None).alerts.cards[0].clone()
                };
                let others = crate::provider::SOURCES[1];
                let statement = crate::provider::unsupported_statement(others, Area::Outside, true);
                let title = || alerts::alert_card(&card);
                let note = || alerts::no_alerts_note(statement.clone(), CONTENT_WIDTH);
                type Build<'a> = &'a dyn Fn() -> Element<'static, Message>;
                let texts: [(&str, u16, Font, Build<'_>, f32); 3] = [
                    (
                        place,
                        forecast::PLACE_SIZE,
                        bold,
                        &header,
                        measure::line_for(place, forecast::PLACE_SIZE, bold),
                    ),
                    (
                        LONG_TITLE,
                        alerts::TITLE_SIZE,
                        bold,
                        &title,
                        measure::line_for(LONG_TITLE, alerts::TITLE_SIZE, bold),
                    ),
                    (
                        &statement,
                        alerts::NOTE_SIZE,
                        regular,
                        &note,
                        measure::bare_line_for(&statement, alerts::NOTE_SIZE, regular),
                    ),
                ];
                for (words, size, font, build, line) in texts {
                    let laid = text_box(&seen(build()), words)
                        .unwrap_or_else(|| panic!("{words} is not drawn"));
                    let wide = one_line_width(words, size, font);
                    assert!(wide > laid.width + 0.5, "{words}: {wide} px in {laid:?}");
                    let lines = line_count(build(), CONTENT_WIDTH, words);
                    assert!(lines >= 2, "{words}: {lines} line");
                    assert_close(laid.height, line * lines as f32);
                }
            },
        );
    }
}

// The mark is drawn in the muted colour on the theme's hover colour,
// fully round, a little darker while pressed, and with the theme's focus
// ring while it has the keyboard focus. The note is on the card colour,
// with a 1 px border in the card's divider colour and a radius of 8 px.
#[test]
fn the_mark_and_its_note_have_the_look_of_the_header() {
    crate::i18n::testing::english();
    let theme = cosmic::Theme::dark();
    let colours = theme.cosmic();
    let rest = alerts::mark_style(&theme, false, false);
    let hover = Color::from(colours.icon_button.hover);
    assert_eq!(rest.background, Some(Background::Color(hover)));
    assert_eq!(rest.icon_color, Some(muted(&theme)));
    assert_eq!(rest.border_radius, 14.0.into());
    assert_eq!(rest.outline_width, 0.0);
    let pressed = alerts::mark_style(&theme, false, true);
    let darker = Color::from(colours.icon_button.pressed);
    assert_eq!(pressed.background, Some(Background::Color(darker)));
    let focused = alerts::mark_style(&theme, true, false);
    assert_eq!(focused.outline_width, 1.0);
    assert_eq!(focused.outline_color, Color::from(colours.accent.base));

    let note = alerts::note_style(&theme);
    let card = colours.primary(theme.transparent);
    assert_eq!(note.background, Some(Background::Color(card.base.into())));
    assert_eq!(note.border.color, Color::from(card.divider));
    assert_eq!(note.border.width, 1.0);
    assert_eq!(note.border.radius, 8.0.into());
}

// The note is drawn on its own as the popup draws it, on the page's text
// colour, in a dark and in a light theme. Its words take the card's text
// colour, which the note stands on, and not the page's, which differs
// from it in these themes.
#[test]
fn the_words_of_the_note_take_the_text_colour_of_the_card() {
    crate::i18n::testing::english();
    use super::tests::colours_in;

    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        assert_ne!(on_card(&theme), on_background(&theme));
        let note = alerts::no_alerts_note("Alerts are not supported.".to_owned(), CONTENT_WIDTH);
        let (texts, _) = colours_in(note, 250.0, &theme);
        assert_eq!(
            texts,
            [("Alerts are not supported.".to_owned(), on_card(&theme))]
        );
    }
}

/// A place of the pointer far from the header and its mark.
const AWAY: Point = Point::new(1.0, 5_000.0);

/// Hands one pointer move far from the header to the page, which
/// lets the mark see whether its focus changed, and gives back the
/// messages that it sent.
fn nudge(page: &mut TestPage<'_>) -> Vec<Message> {
    let moved = Event::Mouse(mouse::Event::CursorMoved { position: AWAY });
    let answer = page.update(&[moved], mouse::Cursor::Available(AWAY));
    answer.messages
}

fn focus_messages(messages: &[Message]) -> Vec<bool> {
    messages
        .iter()
        .filter_map(|message| match message {
            Message::NoAlertsMarkFocused(focused) => Some(*focused),
            _ => None,
        })
        .collect()
}

// The mark is the one widget of the header that takes the keyboard focus.
// When it takes the focus it says so once, which opens its note, and when
// it loses the focus it says so once, which closes it; an event with no
// change of the focus says nothing. With its note open, the note is a box
// 250 px wide, under the mark with a 6 px gap and right-aligned with it,
// and holds the same words as the tooltip in 12 px text, 6 px from its top
// and bottom and 10 px from its sides. The open note holds nothing that
// takes the focus: the mark is still the one widget that can, and it keeps
// the focus while the note shows.
#[test]
fn the_mark_takes_the_focus_and_its_note_shows_the_same_words() {
    crate::i18n::testing::english();
    let mark = london_mark();
    let header = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), MarkNote::START),
        card_room(),
    );
    let found = laid.walk();
    assert_eq!(found.focusables.len(), 1);
    assert!(!found.focusables[0].focused);
    assert!(focus_messages(&nudge(&mut laid)).is_empty());

    laid.operate(&mut SetFocus(true));
    assert!(laid.walk().focusables[0].focused);
    assert_eq!(focus_messages(&nudge(&mut laid)), [true]);
    assert!(focus_messages(&nudge(&mut laid)).is_empty());
    laid.operate(&mut SetFocus(false));
    assert_eq!(focus_messages(&nudge(&mut laid)), [false]);

    let closed = seen(forecast::tests::header(
        &header,
        Some(&mark),
        MarkNote::START,
    ));
    assert!(text_box(&closed, &mark.tooltip).is_none());
    let (bell, words, note) = open_note(
        forecast::tests::header(&header, Some(&mark), PRESSED_OPEN),
        &mark.tooltip,
    );
    assert_eq!(note.width, 250.0, "{note:?}");
    assert_eq!(
        note.x + note.width,
        bell.x + bell.width,
        "{note:?} {bell:?}"
    );
    assert_eq!(note.y, bell.y + bell.height + 6.0, "{note:?} {bell:?}");
    assert_eq!(
        (words.x - note.x, words.y - note.y),
        (10.0, 6.0),
        "{words:?}"
    );
    assert!(
        words.x + words.width <= note.x + note.width - 10.0,
        "{words:?}"
    );
    assert_eq!(
        note.y + note.height,
        words.y + words.height + 6.0,
        "{note:?} {words:?}"
    );

    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), PRESSED_OPEN),
        card_room(),
    );
    let open = laid.walk();
    assert!(text_box(&open, &mark.tooltip).is_some());
    assert_eq!(open.focusables.len(), 1);
    laid.operate(&mut SetFocus(true));
    let focused = laid.walk();
    assert_eq!(focused.focusables.len(), 1);
    assert_eq!(mark_in(&focused), mark_in(&open));
    assert!(focused.focusables[0].focused, "the mark keeps the focus");

    let sizes = super::tests::sizes_in(
        alerts::no_alerts_note(mark.tooltip.clone(), CONTENT_WIDTH),
        250.0,
    );
    assert_eq!(sizes, [(mark.tooltip.clone(), 12.0)]);
}

// A statement of one word wider than the note can be in a popup of its
// least width, where the note takes the whole content of 448 px and its
// words 428 px. The word breaks between its letters onto two lines or
// more, and no line is wider than the 428 px, so no part of the word runs
// past the note's edge.
#[test]
fn a_word_wider_than_the_note_breaks_inside_the_word() {
    let word = "MOUNTAINWOMBAT".repeat(8);
    let lines_room = CONTENT_WIDTH - 2.0 * alerts::NOTE_PADDING[1];
    let wide = measure::text_width(&word, alerts::NOTE_SIZE, cosmic::font::default());
    assert!(wide > lines_room, "{wide}");
    assert_eq!(alerts::note_width(&word, CONTENT_WIDTH), CONTENT_WIDTH);

    let note = alerts::no_alerts_note(word.clone(), CONTENT_WIDTH);
    let lines = line_widths(note, CONTENT_WIDTH, &word);
    assert!(lines.len() >= 2, "{lines:?}");
    for line in &lines {
        assert!(*line <= lines_room + 0.5, "{lines:?}");
    }
}

// The forecast page of a place without alerts, with a long name of a day
// that makes the popup wider than its least width, and the note open on a
// statement of one word that is wider than the 428 px of the note's words
// at the least width, but fits the content of this wider popup with
// 10 px at each side. The note is as wide as that word and its sides, and
// not cut back to the popup's least width.
#[test]
fn the_note_grows_with_a_popup_wider_than_its_least_width() {
    crate::i18n::testing::english();
    let mut shown = super::tests::denver_page();
    assert!(!shown.daily.is_empty());
    shown.daily[0].day = "WEDNESDAY".repeat(3);
    let content = forecast::popup_width(&shown) - 2.0 * POPUP_PADDING;
    let lines_room = CONTENT_WIDTH - 2.0 * alerts::NOTE_PADDING[1];
    assert!(content - 20.0 > lines_room + 40.0, "{content}");

    // One word halfway between the note's words at the least width and
    // the wider content less the note's sides.
    let middle = (lines_room + content - 20.0) / 2.0;
    let width_of =
        |word: &str| measure::text_width(word, alerts::NOTE_SIZE, cosmic::font::default());
    let mut word = String::new();
    while width_of(&word) < middle {
        word.push_str("MOUNTAIN");
    }
    let wide = width_of(&word);
    assert!(
        wide > lines_room && wide + 20.0 < content,
        "{wide} {content}"
    );

    shown.alerts.unsupported = Some(Unsupported {
        glyph: popup::UNSUPPORTED_GLYPH,
        tooltip: word.clone(),
    });
    let cap = forecast::tests::cap_of(&shown);
    let page = forecast::forecast_page_with(shown, PRESSED_OPEN, 0.0, cap);
    let (_, text, note) = open_note_in(page, &word, content);
    assert!((note.width - (wide + 20.0)).abs() < 0.5, "{note:?} {wide}");
    assert!(
        text.x + text.width <= note.x + note.width - 10.0 + 0.5,
        "{text:?}"
    );
}

/// Lays out `header` with its note open, in a window as wide as the
/// popup's, and gives back the box of the mark, the box of the note's
/// `words`, and the box of the note: the smallest container around the
/// words.
fn open_note(header: Element<'_, Message>, words: &str) -> (Rectangle, Rectangle, Rectangle) {
    open_note_in(header, words, CONTENT_WIDTH)
}

/// The boxes of [`open_note`], with `element` laid out in a popup whose
/// content is `content` wide.
fn open_note_in(
    element: Element<'_, Message>,
    words: &str,
    content: f32,
) -> (Rectangle, Rectangle, Rectangle) {
    // The popup's window is wider than its content by its padding, and the
    // note may reach into that padding, so the window here is wider too.
    let padded = widget::container(element)
        .padding(POPUP_PADDING)
        .width(Length::Fixed(content + 2.0 * POPUP_PADDING));
    let window = Size::new(content + 2.0 * POPUP_PADDING, 1_000.0);
    let open = TestPage::new(padded.into(), window).walk();
    let bell = mark_in(&open).expect("the mark is drawn");
    let text = text_box(&open, words).expect("the note shows the statement");
    let note = open
        .containers
        .iter()
        .map(|(_, bounds)| *bounds)
        .filter(|b| b.contains(text.position()) && b.width < content)
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the note has a box");
    (bell, text, note)
}

// For each expected case of a place without alerts, the header of its
// forecast page is drawn. The mark takes the keyboard focus and says so,
// and a press on it sends the one message that opens its note. With the
// note open, the note holds the expected statement of the case, the same
// as the tooltip. Among the cases is a place in the United States whose
// switch for US alerts with other providers is off, whose statement says
// where to turn it on.
#[test]
fn in_each_case_without_alerts_the_note_shows_the_statement_of_the_case() {
    crate::i18n::testing::english();
    let mut marked = Vec::new();
    for name in alert_source_cases() {
        let (page, case) = case_page(&name);
        let Some(statement) = case["alerts"]["unsupported"]["tooltip"].as_str() else {
            continue;
        };
        marked.push(name.trim_end_matches(".json").to_owned());
        let mark = page
            .alerts
            .unsupported
            .clone()
            .expect("the case has a mark");
        let header = |note| forecast::tests::header(&page.header, Some(&mark), note);

        let mut laid = TestPage::new(header(MarkNote::START), card_room());
        laid.operate(&mut SetFocus(true));
        let focused = nudge(&mut laid);
        assert_eq!(focus_messages(&focused), [true], "{name}");

        let bell = mark_in(&seen(header(MarkNote::START))).expect("the mark is drawn");
        let sent = click(header(MarkNote::START), middle(&bell));
        assert!(
            matches!(sent[..], [Message::NoAlertsMarkPressed]),
            "{name}: {sent:?}"
        );

        let (_, words, note) = open_note(header(PRESSED_OPEN), statement);
        assert!(note.contains(words.position()), "{name}: {note:?}");
    }
    // The same five cases as in the test of the tooltip; the count keeps
    // the loop from passing on none.
    assert_eq!(marked.len(), 5, "{marked:?}");
}

// In each case of a place without alerts, the header is laid out as the
// popup builds it, and its tree is read as the screen reader gets it. The
// mark gives exactly one node, a button named with the case's statement,
// the same words that its tooltip shows. The node is the mark's button
// itself, with the id that the button gives when the focus walks the
// header. Nodes of what the button holds, such as its glyph, may follow.
#[test]
fn in_each_case_without_alerts_the_mark_hands_the_screen_reader_its_statement() {
    use iced_accessibility::A11yId;
    use iced_accessibility::accesskit::Role;
    crate::i18n::testing::english();
    let mut marked = Vec::new();
    for name in alert_source_cases() {
        let (page, case) = case_page(&name);
        let Some(statement) = case["alerts"]["unsupported"]["tooltip"].as_str() else {
            continue;
        };
        marked.push(name.trim_end_matches(".json").to_owned());
        let mark = page
            .alerts
            .unsupported
            .clone()
            .expect("the case has a mark");
        assert_eq!(mark.tooltip, statement, "{name}");
        let header = forecast::tests::header(&page.header, Some(&mark), MarkNote::START);
        let mut laid = TestPage::new(header, card_room());
        let tree = laid.ui.a11y_nodes(mouse::Cursor::Unavailable);
        let nodes: Vec<_> = tree.root().iter().chain(tree.children()).collect();
        let named: Vec<(A11yId, Role, Option<String>)> = nodes
            .iter()
            .filter(|node| node.node().role() == Role::Button)
            .map(|node| {
                let label = node.node().label().map(str::to_owned);
                (node.id().clone(), node.node().role(), label)
            })
            .collect();
        let focusables = laid.walk().focusables.into_iter();
        let ids: Vec<WidgetId> = focusables.filter_map(|widget| widget.id).collect();
        let [id] = &ids[..] else {
            panic!("{name}: the mark alone takes the focus: {ids:?}");
        };
        assert_eq!(
            named,
            [(
                A11yId::from(id.clone()),
                Role::Button,
                Some(statement.to_owned())
            )],
            "{name}"
        );
    }
    // The same five cases as in the test of the tooltip; the count keeps
    // the loop from passing on none.
    assert_eq!(marked.len(), 5, "{marked:?}");
}

/// An applet whose current place, London, has the forecast of the
/// provider without alerts, with the popup open on the forecast page.
fn london_applet() -> Sundog {
    let mut applet = new_applet(Refresh::with_providers(silent_providers(), None));
    let settings = settings_listing(vec![PlaceEntry {
        source: Some(OTHER.to_owned()),
        area: Area::Outside,
        ..entry("London", 51.51, -0.13)
    }]);
    let _ = applet
        .refresh
        .settings_changed(settings, crate::refresh::tests::at(0));
    applet.open_page(Page::Forecast);
    applet
}

/// The box of the mark on the open forecast page, and whether its note
/// shows.
fn mark_and_note(applet: &Sundog) -> (Rectangle, bool) {
    let drawn = seen(applet.popup_content(Page::Forecast));
    let statement = applet
        .popup
        .opening()
        .and_then(|open| open.forecast.as_ref())
        .unwrap()
        .alerts
        .unsupported
        .clone();
    let statement = statement.expect("the place has no alerts").tooltip;
    let mark = mark_in(&drawn).expect("the mark is drawn");
    (mark, text_box(&drawn, &statement).is_some())
}

/// A press on the mark of the open forecast page, handed to the applet.
fn press_mark(applet: &mut Sundog) {
    let (mark, _) = mark_and_note(applet);
    let sent = click(applet.popup_content(Page::Forecast), middle(&mark));
    // The page is built anew here, so a mark that the state holds as
    // focused has no focus in it, and the watch reports that first.
    let after_look = matches!(
        sent[..],
        [
            Message::NoAlertsMarkFocused(false),
            Message::NoAlertsMarkPressed
        ]
    );
    assert!(pressed_mark(&sent) || after_look, "{sent:?}");
    for message in sent {
        applet.send(message);
    }
}

// On the open popup of a place without alerts, the note is closed at
// first. A press on the mark opens it and a second press closes it.
// Escape closes an open note and leaves the popup open; a second Escape
// closes the popup. A press outside the note closes it, and so does the
// loss of the focus. A move to another page closes it, and it stays
// closed on the way back.
#[test]
fn a_press_opens_the_note_and_each_way_out_closes_it() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    assert!(!mark_and_note(&applet).1);
    press_mark(&mut applet);
    assert!(mark_and_note(&applet).1);
    press_mark(&mut applet);
    assert!(!mark_and_note(&applet).1);

    press_mark(&mut applet);
    let id = applet.popup.surface().unwrap().id;
    applet.send(Message::Escape(id));
    assert!(applet.popup.opening().is_some());
    assert!(!mark_and_note(&applet).1);
    applet.send(Message::Escape(id));
    assert!(applet.popup.opening().is_none());

    applet.send(Message::Pressed(super::tests::button()));
    press_mark(&mut applet);
    let sent = click(
        applet.popup_content(Page::Forecast),
        Point::new(SIDE + 4.0, 10.0),
    );
    assert!(
        matches!(sent[..], [Message::NoAlertsNoteClosed]),
        "{sent:?}"
    );
    applet.send(Message::NoAlertsNoteClosed);
    assert!(!mark_and_note(&applet).1);

    applet.send(Message::NoAlertsMarkFocused(true));
    assert!(mark_and_note(&applet).1);
    applet.send(Message::NoAlertsMarkFocused(false));
    assert!(!mark_and_note(&applet).1);

    press_mark(&mut applet);
    applet.send(Message::Show(Page::Settings));
    applet.send(Message::Show(Page::Forecast));
    assert!(!mark_and_note(&applet).1);
}

/// Whether `sent` is what a press of the pointer on the mark sends: the
/// press alone, also when the mark has the focus, which it keeps.
fn pressed_mark(sent: &[Message]) -> bool {
    matches!(sent, [Message::NoAlertsMarkPressed])
}

/// Enter, pressed once on `page`, and the messages it sent.
fn enter(page: &mut TestPage<'_>) -> Vec<Message> {
    use cosmic::iced::keyboard::{Key, key::Named};
    key_once(page, Key::Named(Named::Enter))
}

/// Space, pressed once on `page`, and the messages it sent. Space comes as
/// the character of a space, not as a named key.
fn space(page: &mut TestPage<'_>) -> Vec<Message> {
    use cosmic::iced::keyboard::Key;
    key_once(page, Key::Character(" ".into()))
}

/// `pressed`, pressed once on `page` with the pointer away from the mark,
/// and the messages it sent.
fn key_once(page: &mut TestPage<'_>, pressed: cosmic::iced::keyboard::Key) -> Vec<Message> {
    let answer = page.update(&[key_event(pressed)], mouse::Cursor::Available(AWAY));
    answer.messages
}

/// Hands each of `messages` to `applet`, and says whether the note shows
/// then.
fn note_after(applet: &mut Sundog, messages: Vec<Message>) -> bool {
    for message in messages {
        applet.send(message);
    }
    mark_and_note(applet).1
}

// A keyboard user reaches the mark of a place without alerts, which opens
// its note, and presses Enter on it. The header that the messages come
// from is the real one, with the mark focused as Tab focuses it. Enter on
// the focused mark sends one press and nothing else, and after it the
// note still shows, as after a press with the pointer; the second Enter
// closes it, and a third opens it again. Moving the focus away closes it.
// When the focus comes back it opens the note, and the first Enter keeps
// it.
#[test]
fn enter_on_the_focused_mark_keeps_its_note_open_until_a_second_enter() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let mark = london_mark();
    let header = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), MarkNote::START),
        card_room(),
    );

    laid.operate(&mut SetFocus(true));
    let focused = nudge(&mut laid);
    assert_eq!(focus_messages(&focused), [true]);
    assert!(note_after(&mut applet, focused));

    let first = enter(&mut laid);
    assert!(
        matches!(first[..], [Message::NoAlertsMarkPressed]),
        "{first:?}"
    );
    assert!(note_after(&mut applet, first), "the first Enter keeps it");
    assert!(!note_after(&mut applet, enter(&mut laid)));
    assert!(note_after(&mut applet, enter(&mut laid)));

    laid.operate(&mut SetFocus(false));
    let left = nudge(&mut laid);
    assert_eq!(focus_messages(&left), [false]);
    assert!(!note_after(&mut applet, left));

    laid.operate(&mut SetFocus(true));
    let back = nudge(&mut laid);
    assert!(note_after(&mut applet, back), "the focus opens it again");
    let first = enter(&mut laid);
    assert!(note_after(&mut applet, first), "the first Enter keeps it");
}

// The same keyboard user presses Space in place of Enter, as on any
// other button. Space on the focused mark sends one press and nothing
// else, the first keeps the note open and the second closes it. Once
// the focus has left the mark, Space sends nothing.
#[test]
fn space_on_the_focused_mark_presses_it_as_enter_does() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let mark = london_mark();
    let header = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), MarkNote::START),
        card_room(),
    );

    laid.operate(&mut SetFocus(true));
    let focused = nudge(&mut laid);
    assert!(note_after(&mut applet, focused));

    let first = space(&mut laid);
    assert!(
        matches!(first[..], [Message::NoAlertsMarkPressed]),
        "{first:?}"
    );
    assert!(note_after(&mut applet, first), "the first Space keeps it");
    let second = space(&mut laid);
    assert!(
        matches!(second[..], [Message::NoAlertsMarkPressed]),
        "{second:?}"
    );
    assert!(!note_after(&mut applet, second), "the second closes it");

    laid.operate(&mut SetFocus(false));
    let left = nudge(&mut laid);
    assert_eq!(focus_messages(&left), [false]);
    let unfocused = space(&mut laid);
    assert!(unfocused.is_empty(), "{unfocused:?}");
}

// The same keyboard user holds Enter down on the focused mark, then
// Space. The first press of each sends one press of the mark; the presses
// that the held key repeats send nothing, so the note stays as the first
// press left it and does not open and close at the repeat rate.
#[test]
fn a_held_enter_or_space_on_the_focused_mark_presses_it_once() {
    use super::hours_tests::held_key_event;
    use cosmic::iced::keyboard::{Key, key::Named};
    crate::i18n::testing::english();
    let mark = london_mark();
    let header = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), MarkNote::START),
        card_room(),
    );
    laid.operate(&mut SetFocus(true));
    assert_eq!(focus_messages(&nudge(&mut laid)), [true]);

    for key in [Key::Named(Named::Enter), Key::Character(" ".into())] {
        let first = key_once(&mut laid, key.clone());
        assert!(
            matches!(first[..], [Message::NoAlertsMarkPressed]),
            "{key:?}: {first:?}"
        );
        let repeats = [held_key_event(key.clone()), held_key_event(key.clone())];
        let cursor = mouse::Cursor::Available(AWAY);
        let held = laid.update(&repeats, cursor).messages;
        assert!(held.is_empty(), "{key:?}: {held:?}");
    }
}

// A keyboard user reaches the mark of a place without alerts, which opens
// its note, and presses Enter on it, which keeps the note open. With no
// hour selected, Escape then closes the note alone and the popup stays
// open; only the next Escape closes the popup.
#[test]
fn escape_closes_the_note_of_the_focused_mark_before_the_popup() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let mark = london_mark();
    let header = Header {
        place: "London".to_owned(),
        warning: None,
    };
    let mut laid = TestPage::new(
        forecast::tests::header(&header, Some(&mark), MarkNote::START),
        card_room(),
    );

    laid.operate(&mut SetFocus(true));
    let focused = nudge(&mut laid);
    assert!(note_after(&mut applet, focused), "the focus opens it");
    let first = enter(&mut laid);
    assert!(note_after(&mut applet, first), "the first Enter keeps it");
    assert_eq!(applet.popup.opening().unwrap().selection.hour, None);

    let id = applet.popup.surface().unwrap().id;
    applet.send(Message::Escape(id));
    assert!(applet.popup.opening().is_some(), "Escape closed the popup");
    assert!(!mark_and_note(&applet).1, "Escape left the note open");
    applet.send(Message::Escape(id));
    assert!(applet.popup.opening().is_none());
}

// A note left open while the place's alerts become supported, here by a
// change of the current place to one of the US weather service, closes:
// the page has no mark then, and when a place without alerts is current
// again its mark comes back with the note closed.
#[test]
fn the_note_closes_when_the_mark_goes() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    press_mark(&mut applet);
    let us = Settings {
        latitude: Some(39.74),
        longitude: Some(-104.99),
        ..Settings::default()
    };
    let back = applet.refresh.settings().cloned().unwrap();
    let _ = applet
        .refresh
        .settings_changed(us, crate::refresh::tests::at(10));
    applet.send(Message::Tick);
    assert!(
        applet
            .popup
            .opening()
            .and_then(|open| open.forecast.as_ref())
            .unwrap()
            .alerts
            .unsupported
            .is_none()
    );
    assert!(!applet.popup.opening().unwrap().note.is_open());
    let _ = applet
        .refresh
        .settings_changed(back, crate::refresh::tests::at(20));
    applet.send(Message::Tick);
    assert!(!mark_and_note(&applet).1);
}

// With the note open on the forecast page of a place without alerts, the
// pointer presses a button of the menu under the body. The note does not
// hold the press for itself: the one press both closes the note and works
// on the button, which shows the page it leads to. Back on the forecast
// page, the note is closed.
#[test]
fn a_press_on_another_button_closes_the_note_and_works_at_once() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let (mark, _) = mark_and_note(&applet);
    let drawn = seen(applet.popup_content(Page::Forecast));
    press_mark(&mut applet);
    assert!(applet.popup.opening().unwrap().note.is_open());

    let mut shown = None;
    let widgets = drawn.focusables.iter().map(|widget| widget.bounds);
    for bounds in widgets.filter(|bounds| *bounds != mark) {
        let sent = click(applet.popup_content(Page::Forecast), middle(&bounds));
        if let [Message::NoAlertsNoteClosed, Message::Show(page)] = sent[..] {
            shown = Some((page, sent));
            break;
        }
    }
    let (page, sent) = shown.expect("a button of the menu works through the note");
    assert_ne!(page, Page::Forecast);
    for message in sent {
        applet.send(message);
    }
    assert_eq!(applet.popup.surface().map(|open| open.page), Some(page));
    assert!(!applet.popup.opening().unwrap().note.is_open());
    applet.send(Message::Show(Page::Forecast));
    assert!(!mark_and_note(&applet).1);
}

/// Makes `place` the current place, with the US alerts for places of
/// other providers on or off, and lets the applet see it.
fn move_to(applet: &mut Sundog, place: PlaceEntry, us_alerts: bool, seconds: u64) {
    let settings = Settings {
        alerts_with_other_sources: us_alerts,
        ..settings_listing(vec![place])
    };
    let _ = applet
        .refresh
        .settings_changed(settings, crate::refresh::tests::at(seconds));
    applet.send(Message::Tick);
}

/// Whether the forecast page of the open popup has the mark of a place
/// without alerts.
fn has_mark(applet: &Sundog) -> bool {
    applet
        .popup
        .opening()
        .and_then(|open| open.forecast.as_ref())
        .is_some_and(|page| page.alerts.unsupported.is_some())
}

// The note is open on London, a place without alerts. The current place
// changes to Denver, whose forecast comes from the provider without
// alerts and whose switch for the US alerts is off, so that it has the
// mark as well: the note closes, as its words were about London, and it
// stays closed on Denver through the next tick and while the mark keeps
// the focus. A press opens Denver's note, and a change back to London
// closes it again. Last, with the note open, Denver with the US weather
// service becomes current, a place that gets alerts: the note closes and
// stays closed.
#[test]
fn the_note_closes_at_every_change_of_place() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let london = applet.settings_in_force().places[0].clone();
    let denver = PlaceEntry {
        source: Some(OTHER.to_owned()),
        area: Area::Inside,
        ..entry("Denver", 39.74, -104.99)
    };

    applet.send(Message::NoAlertsMarkFocused(true));
    assert!(mark_and_note(&applet).1);
    move_to(&mut applet, denver.clone(), false, 10);
    assert!(has_mark(&applet));
    assert!(!mark_and_note(&applet).1, "the note of London stays behind");
    applet.send(Message::Tick);
    assert!(!mark_and_note(&applet).1);

    press_mark(&mut applet);
    assert!(mark_and_note(&applet).1);
    move_to(&mut applet, london, true, 20);
    assert!(has_mark(&applet));
    assert!(!mark_and_note(&applet).1);

    press_mark(&mut applet);
    let us = PlaceEntry {
        source: None,
        ..denver
    };
    move_to(&mut applet, us, true, 30);
    assert!(!has_mark(&applet));
    assert!(!applet.popup.opening().unwrap().note.is_open());
    applet.send(Message::Tick);
    assert!(!applet.popup.opening().unwrap().note.is_open());
}

/// Gives the keyboard focus to the one widget with the bounds `on`, as
/// Tab would, and takes it from every other; with none, from all.
struct FocusOn(Option<Rectangle>);

impl Operation for FocusOn {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&WidgetId>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        if self.0 == Some(bounds) {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

/// Builds the open forecast page of `applet` on `cache`, so that its
/// widgets keep what they held in the last build, such as the keyboard
/// focus, as the toolkit does between two views. `act` works on the page,
/// and each message that the page sent then goes to the applet. Gives back
/// the cache for the next build, and the messages.
fn on_page(
    applet: &mut Sundog,
    cache: Cache,
    act: impl FnOnce(&mut TestPage<'_>) -> Vec<Message>,
) -> (Cache, Vec<Message>) {
    let content = applet.popup_content(Page::Forecast);
    let mut page = TestPage::on_cache(content, card_room(), cache);
    let sent = act(&mut page);
    let cache = page.into_cache();
    apply(applet, &sent);
    (cache, sent)
}

// A keyboard user on the open popup of London, a place without alerts,
// with the page built anew from the applet after each message as the
// toolkit builds it. The focus that comes to the mark opens its note, and
// Escape closes the note and leaves the popup open. While the focus stays
// on the mark, a pointer move over it and a tick of 30 s report nothing
// and leave the note closed; a press then opens it and leaves the focus on
// the mark, so the next look reports nothing and keeps it open. The focus
// that leaves the mark
// closes the note, and the focus that comes back opens it. With
// the note open, the current place becomes one that gets alerts, which
// has no mark, and then London again: the note is closed on the new mark
// and stays closed through a look, until the focus comes to the mark.
#[test]
fn a_note_closed_while_the_mark_keeps_the_focus_stays_closed() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let london = applet.settings_in_force().places[0].clone();
    let (mark, _) = mark_and_note(&applet);
    let nudged = |focus: Option<Rectangle>| {
        move |page: &mut TestPage<'_>| {
            page.operate(&mut FocusOn(focus));
            nudge(page)
        }
    };

    let (cache, sent) = on_page(&mut applet, Cache::default(), nudged(Some(mark)));
    assert_eq!(focus_messages(&sent), [true]);
    assert!(mark_and_note(&applet).1);
    let id = applet.popup.surface().unwrap().id;
    applet.send(Message::Escape(id));
    assert!(applet.popup.opening().is_some());
    assert!(!mark_and_note(&applet).1);

    let over = |page: &mut TestPage<'_>| {
        let position = middle(&mark);
        let moved = Event::Mouse(mouse::Event::CursorMoved { position });
        let answer = page.update(&[moved], mouse::Cursor::Available(position));
        let found = page.walk().focusables;
        assert!(found.iter().any(|w| w.bounds == mark && w.focused));
        answer.messages
    };
    let (cache, sent) = on_page(&mut applet, cache, over);
    assert!(focus_messages(&sent).is_empty(), "{sent:?}");
    assert!(!mark_and_note(&applet).1);
    applet.send(Message::Tick);
    let (cache, sent) = on_page(&mut applet, cache, nudge);
    assert!(focus_messages(&sent).is_empty(), "{sent:?}");
    assert!(!mark_and_note(&applet).1);

    let press = |page: &mut TestPage<'_>| page.press(middle(&mark)).messages;
    let (cache, sent) = on_page(&mut applet, cache, press);
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(mark_and_note(&applet).1);

    // The press left the focus on the mark, so the next look reports
    // nothing and the note stays open.
    let (cache, sent) = on_page(&mut applet, cache, nudged(Some(mark)));
    assert!(focus_messages(&sent).is_empty(), "{sent:?}");
    assert!(mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, nudged(None));
    assert_eq!(focus_messages(&sent), [false]);
    assert!(!mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, nudged(Some(mark)));
    assert_eq!(focus_messages(&sent), [true]);
    assert!(mark_and_note(&applet).1);

    let us = PlaceEntry {
        source: None,
        area: Area::Inside,
        ..entry("Denver", 39.74, -104.99)
    };
    move_to(&mut applet, us, true, 10);
    assert!(!has_mark(&applet));
    let (cache, _) = on_page(&mut applet, cache, nudge);
    move_to(&mut applet, london, true, 20);
    assert!(has_mark(&applet));
    assert!(!mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, nudge);
    assert!(focus_messages(&sent).is_empty(), "{sent:?}");
    assert!(!mark_and_note(&applet).1);
    let (_, sent) = on_page(&mut applet, cache, nudged(Some(mark)));
    assert_eq!(focus_messages(&sent), [true]);
    assert!(mark_and_note(&applet).1);
}

/// A press of the left button at `point`, without its release, and the
/// messages it sent.
fn press_alone(point: Point) -> impl FnOnce(&mut TestPage<'_>) -> Vec<Message> {
    move |page| {
        let events = [
            Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        ];
        page.update(&events, mouse::Cursor::Available(point))
            .messages
    }
}

/// The release of the left button at `point`, and the messages it sent.
fn release_alone(point: Point) -> impl FnOnce(&mut TestPage<'_>) -> Vec<Message> {
    move |page| {
        let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
        page.update(&[release], mouse::Cursor::Available(point))
            .messages
    }
}

// A user on the open popup of London, a place without alerts, with the
// page built anew from the applet after each event as the toolkit builds
// it. After Tab and Enter on the mark the note shows; one click on the
// mark, a press and a release over it, reports no change of the focus and
// closes the note at the release, and the mark keeps the focus, so a look
// reports nothing; a second click opens the note. After the focus left
// and came back, Tab alone, the note shows and stays through the press
// and the release of the first click, and the next click closes it. With
// the note open and the focus on the mark, a press outside the mark takes
// the focus, which is reported and closes the note.
#[test]
fn a_click_on_the_focused_mark_is_one_press_and_keeps_the_focus() {
    crate::i18n::testing::english();
    let mut applet = london_applet();
    let (mark, _) = mark_and_note(&applet);
    let on_mark = middle(&mark);
    let nudged = |focus: Option<Rectangle>| {
        move |page: &mut TestPage<'_>| {
            page.operate(&mut FocusOn(focus));
            nudge(page)
        }
    };
    let click = |page: &mut TestPage<'_>| page.press(on_mark).messages;

    let (cache, sent) = on_page(&mut applet, Cache::default(), nudged(Some(mark)));
    assert_eq!(focus_messages(&sent), [true]);
    let (cache, sent) = on_page(&mut applet, cache, enter);
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, press_alone(on_mark));
    assert!(sent.is_empty(), "{sent:?}");
    assert!(mark_and_note(&applet).1, "the press leaves the note");
    let (cache, sent) = on_page(&mut applet, cache, release_alone(on_mark));
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(!mark_and_note(&applet).1, "one click closes it");
    let (cache, sent) = on_page(&mut applet, cache, nudge);
    assert!(focus_messages(&sent).is_empty(), "{sent:?}");
    assert!(!mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, click);
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(mark_and_note(&applet).1, "the second click opens it");

    let (cache, sent) = on_page(&mut applet, cache, nudged(None));
    assert_eq!(focus_messages(&sent), [false]);
    let (cache, sent) = on_page(&mut applet, cache, nudged(Some(mark)));
    assert_eq!(focus_messages(&sent), [true]);
    assert!(mark_and_note(&applet).1);
    let (cache, sent) = on_page(&mut applet, cache, press_alone(on_mark));
    assert!(sent.is_empty(), "{sent:?}");
    assert!(mark_and_note(&applet).1, "the press leaves the note");
    let (cache, sent) = on_page(&mut applet, cache, release_alone(on_mark));
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(mark_and_note(&applet).1, "the first press after the focus");
    let (cache, sent) = on_page(&mut applet, cache, click);
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(!mark_and_note(&applet).1, "the next click closes it");

    let (cache, sent) = on_page(&mut applet, cache, click);
    assert!(pressed_mark(&sent), "{sent:?}");
    assert!(mark_and_note(&applet).1);
    let outside = Point::new(SIDE + 4.0, 10.0);
    let (_, sent) = on_page(&mut applet, cache, press_alone(outside));
    assert_eq!(focus_messages(&sent), [false], "{sent:?}");
    assert!(!mark_and_note(&applet).1);
}
