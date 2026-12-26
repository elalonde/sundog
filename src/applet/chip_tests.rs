//! Tests of the chip that names the level of an alert card, and of the top
//! line of the card that holds it beside the title.

use super::tests::{laid_out_tree, one_line, right, texts_in};
use super::*;
use crate::applet::tests::{layout_in, leaves};
use crate::popup::Inputs;
use crate::test_inputs::{alerts_of, page_inputs};
use crate::test_values::Fields;
use cosmic::iced::Rectangle;
use serde_json::Value;
use std::collections::BTreeSet;

/// The chip texts of the five levels, from the most serious down. Each
/// names what the level measures, never the level's word alone.
const CHIP_TEXTS: [&str; 5] = [
    "Severity: Extreme",
    "Severity: Severe",
    "Severity: Moderate",
    "Severity: Minor",
    "Severity: Unknown",
];

/// The width of a card in the popup's body.
const CARD_WIDTH: f32 = 416.0;

/// The expected alert view `name` in its 0.2 form.
fn case(name: &str) -> Value {
    crate::testing::v02::expected(&format!("expected/alerts/view/{name}.json"))
}

/// The alert cards that the forecast page of a view case shows, built from
/// the alert answer of its input at the case's now, with every card shown.
/// The time of the last failed request and the clock do not change the
/// chip, so the cards are built without them.
pub(super) fn cards_of(input: &Value) -> Vec<AlertCard> {
    let alerts = alerts_of(input);
    let zone = crate::texts::place_zone(input["time_zone"].as_str(), None);
    let now = input.time("now");
    let listed = popup::listed_ids(alerts.as_ref(), input["place"].as_str(), now);
    let cards = popup::AlertCards::START
        .step(popup::CardsEvent::LinePressed)
        .0
        .step(popup::CardsEvent::ListComputed(listed))
        .0;
    popup::forecast_view(&Inputs {
        place: input["place"].as_str(),
        zone: &zone,
        alerts: alerts.as_ref(),
        cards: &cards,
        ..page_inputs(now)
    })
    .alerts
    .cards
}

// The case with one alert of each level, at its now: the chip text of
// every card is that of the expected case, each of the five levels has its
// own text that starts with `Severity: `, and the chip that the card draws
// shows that whole text at 11 px bold, right after the title.
#[test]
fn the_chip_names_the_severity_of_each_level() {
    crate::i18n::testing::english();
    let mixed = case("mixed");
    let cards = cards_of(&mixed["input"]);
    let expected = mixed["alerts"].list("cards");
    assert_eq!(cards.len(), expected.len());
    let mut seen = BTreeSet::new();
    for (card, want) in cards.iter().zip(expected) {
        assert_eq!(card.title, want.text("title"));
        assert_eq!(card.level, want.text("level"), "{}", card.title);
        assert!(CHIP_TEXTS.contains(&card.level.as_str()), "{}", card.level);
        seen.insert(card.level.as_str());

        let drawn = texts_in(alert_card(card), CARD_WIDTH);
        assert_eq!(drawn[0].content, card.title);
        let chip = &drawn[1];
        assert_eq!(chip.content, card.level, "{}", card.title);
        assert_eq!(chip.size, f32::from(CHIP_SIZE));
        assert_eq!(chip.font, cosmic::font::bold());
    }
    assert_eq!(seen, BTreeSet::from(CHIP_TEXTS));
}

/// A title of 60 letters in eleven words, too long for one line beside the
/// chip.
const LONG_TITLE: &str = "Coastal Flood Warning and High Surf Advisory for the Northwest Beaches";

/// How far two measures of the layout may differ and still count as the
/// same: the layout rounds some sizes to whole pixels.
const SAME: f32 = 0.5;

fn middle(leaf: &Rectangle) -> f32 {
    leaf.y + leaf.height / 2.0
}

/// The lines into which the layout broke the text `content` of `element`,
/// laid out at most `width` wide: the part of the text that each line
/// holds, as the layout placed it. A line that was cut short or ended with
/// an ellipsis holds less of the text than the words it should end with.
fn lines_of(element: Element<'_, Message>, width: f32, content: &str) -> Vec<String> {
    use cosmic::iced::core::widget::{Tree, text::State, tree};
    type Paragraph = <cosmic::Renderer as cosmic::iced::core::text::Renderer>::Paragraph;

    fn find(tree: &Tree, content: &str, out: &mut Option<Vec<String>>) {
        if tree.tag == tree::Tag::of::<State<Paragraph>>() {
            let paragraph = &tree.state.downcast_ref::<State<Paragraph>>().paragraph;
            if paragraph.as_text().content == content {
                let lines = paragraph
                    .raw()
                    .buffer()
                    .layout_runs()
                    .map(|run| {
                        let start = run.glyphs.iter().map(|glyph| glyph.start).min();
                        let end = run.glyphs.iter().map(|glyph| glyph.end).max();
                        match (start, end) {
                            (Some(start), Some(end)) => run.text[start..end].to_owned(),
                            _ => String::new(),
                        }
                    })
                    .collect();
                *out = Some(lines);
            }
        }
        for child in &tree.children {
            find(child, content, out);
        }
    }

    let mut out = None;
    find(&laid_out_tree(element, width), content, &mut out);
    out.unwrap_or_else(|| panic!("{content} is not drawn"))
}

/// The triangle, the title and the chip's text of the top line of `card`,
/// laid out at the width of a card's content.
fn top_line(card: &AlertCard) -> (Rectangle, Rectangle, Rectangle) {
    let parts = leaves(&layout_in(alert_card(card), CARD_WIDTH));
    (parts[0], parts[1], parts[2])
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= SAME, "{what}: {got} against {want}");
}

// A severe card of the case with one alert of each level, its title set to
// 60 letters in eleven words and laid out at the width of a card's content:
// the title wraps between its words onto two lines or more, and every
// word of it is drawn whole, with no ellipsis and nothing cut. Beside it the
// chip keeps its whole text `Severity: Severe` on one line, at the width
// and height it has beside the card's own short title, 8 px after the
// title, and the triangle, the title and the chip are centred on the
// height of the top line, which is the height of the title's lines.
#[test]
fn a_long_title_wraps_by_word_beside_the_whole_chip() {
    crate::i18n::testing::english();
    let severe = cards_of(&case("mixed")["input"])
        .into_iter()
        .find(|card| card.level == "Severity: Severe")
        .unwrap();
    assert_eq!(
        LONG_TITLE.chars().filter(char::is_ascii_alphabetic).count(),
        60
    );
    let long = AlertCard {
        title: LONG_TITLE.to_owned(),
        ..severe.clone()
    };
    let bold = cosmic::font::bold();

    let lines = lines_of(alert_card(&long), CARD_WIDTH, LONG_TITLE);
    assert!(lines.len() >= 2, "{lines:?}");
    let words: Vec<&str> = lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .collect();
    assert_eq!(
        words,
        LONG_TITLE.split_whitespace().collect::<Vec<_>>(),
        "{lines:?}"
    );

    let (glyph, title, chip) = top_line(&long);
    let line_height = one_line(LONG_TITLE, TITLE_SIZE, bold).height;
    near(
        title.height,
        line_height * lines.len() as f32,
        "the title's lines",
    );

    let (_, short_title, short_chip) = top_line(&severe);
    near(short_title.height, line_height, "the short title");
    let chip_line = one_line(&severe.level, CHIP_SIZE, bold);
    near(chip.width, short_chip.width, "the chip's width");
    near(chip.width, chip_line.width, "the chip's text on one line");
    near(chip.height, chip_line.height, "the chip's height");
    near(
        right(&chip) + CHIP_PADDING[1],
        CARD_WIDTH - CARD_PADDING_X - CARD_BORDER,
        "the chip's end",
    );
    let drawn = texts_in(alert_card(&long), CARD_WIDTH);
    assert_eq!(drawn[1].content, "Severity: Severe");

    near(
        chip.x - CHIP_PADDING[1] - right(&title),
        8.0,
        "the gap before the chip",
    );

    assert!(title.height > glyph.height && title.height > chip.height + 2.0 * CHIP_PADDING[0]);
    near(middle(&glyph), middle(&title), "the triangle");
    near(middle(&chip), middle(&title), "the chip");
}
