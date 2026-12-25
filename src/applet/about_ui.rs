//! The About page as it is drawn: the top row with the way back, the
//! title, version and summary, then the cards of facts, data sources and
//! links, and the button that copies the details. Everything it shows
//! comes from the About state; the page has no app icon and no alert
//! cards, which only the forecast page shows.

use cosmic::iced::widget::text::{LineHeight, Span};
use cosmic::iced::widget::{container, rich_text, span};
use cosmic::iced::{Alignment, Background, Border, Color, Length};
use cosmic::widget;
use cosmic::{Element, theme};

use super::buttons;
use super::forecast::{accent, accent_text, bare_line_for, bare_text, glyph, text_at, text_in};
use super::settings_ui::{GROUP_TITLE_PADDING, list_card, page_frame};
use super::spacing::{SPACE_S, SPACE_XS, SPACE_XXXS};
use super::{Message, card_muted_text, muted_text};
use crate::about::{AboutView, SourceRow};
use crate::i18n::fl;
use crate::icons::glyphs;

/// The size of libcosmic's body text, which the version line, the summary,
/// a fact's value, a source's name and the text of the copy button have,
/// each on the line that `text_at` measures for it.
const ABOUT_TEXT: u16 = 14;
/// The room around the title, the version line and the summary: 12 px
/// above the title, which adds to the room under the top row's divider,
/// and 16 px under the summary, where the card of facts starts. The parts
/// of the body have no room of their own between them, so each part
/// carries the room it needs above it.
pub(super) const HEADING_PADDING: [f32; 4] = [SPACE_XS, 0.0, SPACE_S, 0.0];
/// Between the title, the version line and the summary.
pub(super) const HEADING_GAP: f32 = SPACE_XXXS;
/// The padding of a row of a card, top and bottom, then the sides.
pub(super) const ROW_PADDING: [f32; 2] = [SPACE_XS, SPACE_S];
/// The least room between a label and its value, so that a long value
/// never runs into its label.
pub(super) const LABEL_GAP: f32 = SPACE_S;
/// The size of a label at the left of a row.
const LABEL_SIZE: u16 = 13;
/// The sizes of the state line and of the credit line of a data source.
const STATE_SIZE: u16 = 12;
const CREDIT_SIZE: u16 = 11;
/// Between the name, the state and the credit line of a data source.
pub(super) const SOURCE_LINE_GAP: f32 = SPACE_XXXS;
/// The dot before the state of a source that works, and the room after it.
const DOT: f32 = 8.0;
pub(super) const DOT_GAP: f32 = SPACE_XXXS;
/// The size of the glyphs at the end of a link and in the copy button.
const LINK_GLYPH: u16 = 14;
/// The size of a card's title. The title has the room of a group title of
/// the settings page, so that both pages set their cards apart alike.
const CARD_TITLE_SIZE: u16 = 13;
pub(super) const CARD_TITLE_PADDING: [f32; 4] = GROUP_TITLE_PADDING;
/// The room above the copy button, under the last card.
pub(super) const COPY_ABOVE: f32 = SPACE_S;
/// The room inside the copy button, top and bottom, then the sides: as
/// tall as the rows of the cards above it. Then the room between its
/// glyph and its text.
pub(super) const COPY_PADDING: [f32; 2] = [SPACE_XS, SPACE_XS];
pub(super) const COPY_GAP: f32 = SPACE_XXXS;

/// A part of the body of the About page, from top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AboutPart {
    /// The title, the version and the summary, centred.
    Heading,
    Facts,
    Sources,
    Links,
    Copy,
}

/// The parts of the body, from top to bottom.
pub(super) const ABOUT_PARTS: [AboutPart; 5] = [
    AboutPart::Heading,
    AboutPart::Facts,
    AboutPart::Sources,
    AboutPart::Links,
    AboutPart::Copy,
];

/// The About page of `shown`.
///
/// This page draws none of the alert cards of the forecast page: a user who
/// opens it has turned away from the weather, and a card here would push
/// the page's own content down. The popup keeps the state of the cards
/// meanwhile, so that `Back` shows them as the user left them.
pub(super) fn about_page(shown: AboutView) -> Element<'static, Message> {
    page_frame(fl!("about-title"), about_body(shown))
}

/// The body of the About page, under its top row, as it scrolls.
pub(super) fn about_body(shown: AboutView) -> widget::Column<'static, Message, cosmic::Theme> {
    let mut body = widget::column::with_capacity(8);
    for part in ABOUT_PARTS {
        body = match part {
            AboutPart::Heading => body.push(heading(&shown)),
            AboutPart::Facts => body.push(list_card(
                shown
                    .facts
                    .iter()
                    .map(|(label, value)| fact_row(label, value))
                    .collect(),
                ROW_PADDING,
            )),
            AboutPart::Sources => body
                .push(card_title(fl!("about-data-sources")))
                .push(list_card(
                    shown.sources.iter().map(source_row).collect(),
                    ROW_PADDING,
                )),
            AboutPart::Links => body.push(card_title(fl!("about-links"))).push(list_card(
                shown
                    .links
                    .iter()
                    .map(|(label, address)| link_row(label, address))
                    .collect(),
                ROW_PADDING,
            )),
            AboutPart::Copy => {
                body.push(widget::container(copy_button()).padding([COPY_ABOVE, 0.0, 0.0, 0.0]))
            }
        };
    }
    body
}

/// The title, then the version line and the summary under it, all centred.
fn heading(shown: &AboutView) -> Element<'static, Message> {
    widget::container(
        widget::column::with_capacity(3)
            .push(widget::text::title2(shown.title))
            .push(text_at(shown.version.clone(), ABOUT_TEXT))
            .push(text_at(shown.summary.clone(), ABOUT_TEXT).class(theme::Text::Custom(muted_text)))
            .spacing(HEADING_GAP)
            .width(Length::Fill)
            .align_x(Alignment::Center),
    )
    .padding(HEADING_PADDING)
    .width(Length::Fill)
    .into()
}

/// The title over a card, as the groups of the settings page have.
fn card_title(title: String) -> Element<'static, Message> {
    widget::container(bare_text(title, CARD_TITLE_SIZE, cosmic::font::bold()))
        .padding(CARD_TITLE_PADDING)
        .into()
}

/// A label at the left of a row, in the muted style of a card.
fn label(text: impl Into<String>) -> widget::Text<'static, cosmic::Theme> {
    bare_text(text, LABEL_SIZE, cosmic::font::default()).class(theme::Text::Custom(card_muted_text))
}

/// A row of facts: the label at the left, the value at the right. The
/// value takes the rest of the row and keeps to its right end, so the gap
/// between the two is the least room between them.
fn fact_row(name: &str, value: &str) -> Element<'static, Message> {
    widget::row::with_capacity(2)
        .push(label(name.to_owned()))
        .push(
            widget::container(text_at(value, ABOUT_TEXT))
                .width(Length::Fill)
                .align_x(Alignment::End),
        )
        .spacing(LABEL_GAP)
        .align_y(Alignment::Center)
        .into()
}

/// A row of a data source: its title at the left, and at the right its
/// name, what it is doing, and its credit line.
fn source_row(source: &SourceRow) -> Element<'static, Message> {
    let state = bare_text(source.state.clone(), STATE_SIZE, cosmic::font::default());
    let state: Element<'static, Message> = if source.ok {
        widget::row::with_capacity(2)
            .push(
                widget::container(widget::space::horizontal().width(Length::Fixed(DOT)))
                    .width(Length::Fixed(DOT))
                    .height(Length::Fixed(DOT))
                    .class(theme::Container::custom(dot_style)),
            )
            .push(state)
            .spacing(DOT_GAP)
            .align_y(Alignment::Center)
            .into()
    } else {
        state.into()
    };
    let right = widget::column::with_capacity(3)
        .push(text_in(
            source.name.clone(),
            ABOUT_TEXT,
            cosmic::font::semibold(),
        ))
        .push(state)
        .push(credit(source))
        .spacing(SOURCE_LINE_GAP)
        .width(Length::Fill)
        .align_x(Alignment::End);
    widget::row::with_capacity(2)
        .push(label(source.title.clone()))
        .push(right)
        .spacing(LABEL_GAP)
        .align_y(Alignment::Start)
        .into()
}

/// The credit line of a data source, as one paragraph that wraps in the
/// width of the row. The parts of it that are links are drawn in the
/// accent colour and underlined, inside the line, and a press on one opens
/// its address as the links of the card `Links` do. The rest of the line
/// is in the muted style of a card.
pub(super) fn credit(source: &SourceRow) -> Element<'static, Message> {
    // The line is the one of the whole credit, as a bare text of its words
    // would have it, so that a font with a taller line is not crowded.
    let line = bare_line_for(&source.attribution, CREDIT_SIZE, cosmic::font::default());
    rich_text(credit_spans(source, accent(&cosmic::theme::active())))
        .size(CREDIT_SIZE)
        .line_height(LineHeight::Absolute(line.into()))
        .class(theme::Text::Custom(card_muted_text))
        .on_link_click(|address: &'static str| Message::OpenLink(address.to_owned()))
        .into()
}

/// The parts of a source's credit line as the paragraph draws them: a
/// link in `accent` and underlined, with its address, and the rest plain,
/// so that it takes the muted colour of the paragraph.
pub(super) fn credit_spans(source: &SourceRow, accent: Color) -> Vec<CreditSpan> {
    let links: Vec<(&str, &'static str)> = source
        .links
        .iter()
        .map(|(text, address)| (text.as_str(), *address))
        .collect();
    credit_parts(&source.attribution, &links)
        .into_iter()
        .map(|(text, address)| match address {
            Some(address) => span(text.to_owned())
                .link(address)
                .color(accent)
                .underline(true),
            None => span(text.to_owned()),
        })
        .collect()
}

/// A part of a credit line, whose link is the address it opens.
pub(super) type CreditSpan = Span<'static, &'static str, cosmic::font::Font>;

/// The credit line `attribution` cut into its parts, in order, each with
/// the address it opens when it is one of `links`. Each link is looked for
/// after the one before it, so the parts never overlap; a link whose text
/// is not in the line is left out rather than drawn twice.
pub(super) fn credit_parts<'a>(
    attribution: &'a str,
    links: &[(&str, &'static str)],
) -> Vec<(&'a str, Option<&'static str>)> {
    let mut parts = Vec::with_capacity(2 * links.len() + 1);
    let mut rest = attribution;
    for (text, address) in links {
        let Some(start) = rest.find(text) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let (before, from_link) = rest.split_at(start);
        if !before.is_empty() {
            parts.push((before, None));
        }
        parts.push((&from_link[..text.len()], Some(*address)));
        rest = &from_link[text.len()..];
    }
    if !rest.is_empty() {
        parts.push((rest, None));
    }
    parts
}

/// The dot before a working source's state: a disc in the theme's
/// success colour.
fn dot_style(theme: &cosmic::Theme) -> container::Style {
    let colour: Color = theme.cosmic().success_color().into();
    container::Style {
        background: Some(Background::Color(colour)),
        border: Border {
            radius: (DOT / 2.0).into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// A row of links: the label in the accent colour and the glyph of a link
/// that leaves the applet at its right end. A press anywhere on the row
/// opens `address`.
pub(super) fn link_row(name: &str, address: &str) -> Element<'static, Message> {
    widget::button::custom(
        widget::row::with_capacity(3)
            .push(
                bare_text(name.to_owned(), LABEL_SIZE, cosmic::font::default())
                    .class(theme::Text::Custom(accent_text)),
            )
            .push(widget::space::horizontal().width(Length::Fill))
            .push(glyph(glyphs::EXTERNAL_LINK, LINK_GLYPH, accent))
            .align_y(Alignment::Center),
    )
    .class(buttons::LINK_ROW.style())
    .padding(0)
    .width(Length::Fill)
    .on_press(Message::OpenLink(address.to_owned()))
    .into()
}

/// The button of the whole width that copies the details, in the accent
/// colour with its text and glyph in the colour on the accent.
pub(super) fn copy_button() -> Element<'static, Message> {
    widget::button::custom(
        widget::row::with_capacity(2)
            .push(glyph(glyphs::COPY, LINK_GLYPH, on_accent))
            .push(text_at(fl!("about-copy-details"), ABOUT_TEXT))
            .spacing(COPY_GAP)
            .align_y(Alignment::Center),
    )
    .class(buttons::COPY_DETAILS.style())
    .padding(COPY_PADDING)
    .width(Length::Fill)
    .on_press(Message::CopyDetails)
    .into()
}

/// The colour of content on the accent colour.
fn on_accent(theme: &cosmic::Theme) -> Color {
    theme.cosmic().on_accent_color().into()
}
