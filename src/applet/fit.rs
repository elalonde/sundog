//! Which texts of a page a translation makes too long for the popup.
//!
//! A translation is often longer than the English text it replaces. The
//! popup is at least 480 px wide, and most of its texts wrap within that
//! width, so a longer text takes more lines and the page grows; that is
//! allowed, but a text that takes more lines than its English text in the
//! same box crowds the page that was judged in English, so it counts as
//! cut. Two rows cannot wrap: the five days side by side, and the two menu
//! buttons. A translation that makes one of them wider than the popup's
//! least width would widen the popup, so the widest translated text of
//! such a row counts as cut too.
//!
//! The measure lays the page out at 480 px in the font that draws it, once
//! in the language in use and once in English, and reads the lines of
//! every text that is drawn. Which message a drawn text is, and which
//! catalog gave it, comes from the texts that the page formatted while it
//! was built.

use std::collections::HashMap;

use cosmic::iced::Color;
use cosmic::iced::advanced::graphics::text::Text;
use cosmic::iced::core::layout::{Layout, Limits};
use cosmic::iced::core::widget::Tree;
use cosmic::iced::core::{Length, Pixels, Rectangle, Size, mouse, renderer};
use cosmic::widget;
use cosmic::{Element, Theme};

use super::forecast::{
    MENU_TEXT, day_column_width, day_texts, menu_button_width, menu_labels, popup_width_for,
    text_width,
};
use super::{Message, POPUP_PADDING};
use crate::i18n::{self, Said};
use crate::popup::ForecastView;

/// The popup's least width, at which every text is measured.
const LEAST_WIDTH: f32 = crate::window::POPUP_WIDTH;

/// The most height that the measure gives the forecast page: more than
/// any page needs, so that its body never scrolls and every text of it is
/// drawn.
pub(super) const NO_CAP: f32 = 100_000.0;

/// A page as the measure lays it out: its element, and the forecast it
/// shows when it is the forecast page, whose row of days and menu cannot
/// wrap.
pub(super) struct Shown<'a> {
    pub(super) element: Element<'a, Message>,
    pub(super) forecast: Option<ForecastView>,
}

/// A text that a translation cuts: its message ID and the tag of the
/// catalog that gave the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub(super) id: String,
    pub(super) tag: String,
}

/// The texts that the language in use cuts on the page that `page`
/// builds, in the order of the page, each once. `page` is called once in
/// the language in use and once in English, and has to build every text
/// of the page anew each time, its forecast among them.
pub(super) fn cut_texts<'a>(page: impl Fn() -> Shown<'a>) -> Vec<Cut> {
    let ((drawn, rows), said) = i18n::recorded(|| {
        let shown = page();
        let rows = full_rows(shown.forecast.as_ref());
        (drawn_texts(shown.element), rows)
    });
    let (english, english_said) =
        i18n::recorded(|| i18n::in_english(|| drawn_texts(page().element)));
    let english: Vec<(&Said, usize)> = english
        .iter()
        .filter_map(|(text, lines)| Some((message_of(text, &english_said)?, *lines)))
        .collect();

    let mut cuts = Vec::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (text, lines) in &drawn {
        let Some(said) = message_of(text, &said) else {
            continue;
        };
        // The same message may be drawn more than once, as the name of a
        // weekday is; the n-th drawing of it in one language stands in the
        // same box as the n-th in the other.
        let count = seen.entry(said.id.as_str()).or_default();
        let index = *count;
        *count += 1;
        let english_lines = english
            .iter()
            .filter(|(english, _)| english.id == said.id)
            .nth(index)
            .map(|(_, lines)| *lines);
        if said.tag != i18n::ENGLISH && english_lines.is_some_and(|english| *lines > english) {
            cuts.push(cut_of(said));
        }
    }
    for row in rows {
        let widest = row.iter().find_map(|text| {
            said.iter()
                .find(|said| &said.text == text && said.tag != i18n::ENGLISH)
        });
        if let Some(said) = widest {
            cuts.push(cut_of(said));
        }
    }
    let mut once = Vec::new();
    for cut in cuts {
        if !once.contains(&cut) {
            once.push(cut);
        }
    }
    once
}

fn cut_of(said: &Said) -> Cut {
    Cut {
        id: said.id.clone(),
        tag: said.tag.clone(),
    }
}

/// The message that a drawn text shows: the longest of the formatted
/// texts that it holds, since a drawn text may join a message to a number
/// or to a text of the weather service. `None` for a text that holds no
/// message at all, such as a temperature.
fn message_of<'s>(text: &str, said: &'s [Said]) -> Option<&'s Said> {
    said.iter()
        .filter(|said| !said.text.is_empty() && text.contains(said.text.as_str()))
        .max_by_key(|said| said.text.len())
}

/// The texts of each row of the forecast page that cannot wrap and that is
/// wider than the popup's least width, widest first.
fn full_rows(forecast: Option<&ForecastView>) -> Vec<Vec<String>> {
    let Some(forecast) = forecast else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if popup_width_for(day_column_width(forecast), 0.0) > LEAST_WIDTH {
        let texts = forecast
            .daily
            .iter()
            .flat_map(day_texts)
            .map(|day_text| (day_text.text, day_text.size, day_text.font));
        rows.push(widest_first(texts.collect()));
    }
    if popup_width_for(0.0, menu_button_width()) > LEAST_WIDTH {
        let labels = menu_labels()
            .into_iter()
            .map(|label| (label, MENU_TEXT, cosmic::font::default()));
        rows.push(widest_first(labels.collect()));
    }
    rows
}

/// The texts, each at its size in its font, from the widest to the
/// narrowest.
fn widest_first(texts: Vec<(String, u16, cosmic::font::Font)>) -> Vec<String> {
    let mut measured: Vec<(f32, String)> = texts
        .into_iter()
        .map(|(text, size, font)| (text_width(&text, size, font), text))
        .collect();
    measured.sort_by(|a, b| b.0.total_cmp(&a.0));
    measured.into_iter().map(|(_, text)| text).collect()
}

/// Each text of `page`, laid out inside the popup's padding at its least
/// width and drawn, with the number of lines it takes, in the order of
/// drawing.
fn drawn_texts(page: Element<'_, Message>) -> Vec<(String, usize)> {
    let mut frame: Element<'_, Message> = widget::container(page)
        .padding(POPUP_PADDING)
        .width(Length::Fixed(LEAST_WIDTH))
        .into();
    let mut tree = Tree::new(frame.as_widget());
    let mut renderer = cosmic::Renderer::new(cosmic::font::default(), Pixels(14.0));
    let limits = Limits::new(Size::ZERO, Size::new(LEAST_WIDTH, f32::INFINITY));
    let node = frame.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let style = renderer::Style {
        icon_color: Color::BLACK,
        text_color: Color::BLACK,
        scale_factor: 1.0,
    };
    frame.as_widget().draw(
        &tree,
        &mut renderer,
        &Theme::dark(),
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(node.size()),
    );
    let mut texts = Vec::new();
    for layer in renderer.layers() {
        for item in layer.text.iter().flat_map(|item| item.as_slice()) {
            let Text::Paragraph { paragraph, .. } = item else {
                continue;
            };
            let Some(paragraph) = paragraph.upgrade() else {
                continue;
            };
            let buffer = paragraph.buffer();
            let text: Vec<&str> = buffer.lines.iter().map(|line| line.text()).collect();
            texts.push((text.join("\n"), buffer.layout_runs().count()));
        }
    }
    texts
}
