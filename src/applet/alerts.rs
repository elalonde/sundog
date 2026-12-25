//! The alert block of the popup as it is drawn: one card for each active
//! alert, the line that stands for the cards after the second, and the
//! line of a failed alert request.
//!
//! A card is tinted by the level of its alert, so that its colour alone
//! tells how urgent it is: the theme's destructive colour for an extreme or
//! severe alert, its warning colour for a moderate one, and the look of the
//! popup's other cards below that. A collapsed card is one press target as
//! a whole and opens the alert's full statement in place; an expanded card
//! closes again only from its top line or from its `Hide full statement`
//! button, so that a press while reading or scrolling the statement leaves
//! it open.
//!
//! The file also draws the mark beside the name of a place that gets no
//! alerts, with the note that opens under it to say why, and holds the
//! widget that tells the mark when a button inside it has the keyboard
//! focus, which opens and closes the note.

use cosmic::iced::widget::{container, text};
use cosmic::iced::{Alignment, Background, Border, Color, Length};
use cosmic::widget;
use cosmic::{Element, theme};

use super::forecast::{CARD_SPACING, TOOLTIP_TEXT, bare_text, text_at, text_in, text_width};
use super::spacing::{SPACE_S, SPACE_XS, SPACE_XXS, SPACE_XXXS};
use super::{Message, card_muted, card_muted_text, muted_text, on_background};
use crate::i18n::fl;
use crate::icons::glyphs;
use crate::popup::{self, AlertCard, AlertsView, Statement, Tint};

/// The padding inside a card's border, top and bottom.
pub(super) const CARD_PADDING_Y: f32 = SPACE_XS;
/// The padding inside a card's border, at the sides.
pub(super) const CARD_PADDING_X: f32 = SPACE_S;
/// The width of a card's border. A plain card has a border of the same
/// width in a transparent colour, so that every card has the same size.
pub(super) const CARD_BORDER: f32 = 1.0;
/// The size of the warning triangle at the start of the top line.
pub(super) const GLYPH: u16 = 18;
/// The room between the parts of the top line.
pub(super) const TOP_GAP: f32 = SPACE_XXS;
/// How far the lines under the top line are indented: the width of the
/// triangle and its gap, so that they line up with the title.
pub(super) const INDENT: f32 = GLYPH as f32 + TOP_GAP;
pub(super) const TITLE_SIZE: u16 = 15;
pub(super) const CHIP_SIZE: u16 = 11;
/// The padding of the level's chip, above and below, and at the sides.
pub(super) const CHIP_PADDING: [f32; 2] = [1.0, 8.0];
/// A corner radius larger than half of any chip's height, which rounds
/// its ends fully.
const CHIP_RADIUS: f32 = 99.0;
pub(super) const WHAT_SIZE: u16 = 14;
/// The room above and below the line that says what the alert is.
pub(super) const WHAT_ABOVE: f32 = SPACE_XXXS;
pub(super) const WHAT_BELOW: f32 = SPACE_XXXS;
pub(super) const WHEN_SIZE: u16 = 12;
/// The size of the line that says why the alerts could not be read:
/// libcosmic's body size, which it has always had.
const ERROR_SIZE: u16 = 14;
/// The size of the texts that a press acts on: the button text of a card
/// and the line of the others.
pub(super) const PROMPT_SIZE: u16 = 13;
/// The size of the chevron after a button text.
pub(super) const CHEVRON: u16 = 14;
/// The room between a button text and its chevron. This sets the glyph
/// against the word it belongs to, like a letter, so it is not a step of
/// the spacing scale.
pub(super) const CHEVRON_GAP: f32 = 2.0;
/// The room between the time line and the button text under it.
pub(super) const PROMPT_ABOVE: f32 = SPACE_XXS;
/// The room between the time line and the divider over the full
/// statement, and again between the divider and the statement's first
/// text.
pub(super) const FULL_ABOVE: f32 = SPACE_XS;
/// The thickness of that divider.
pub(super) const DIVIDER: f32 = 1.0;
pub(super) const FULL_SIZE: u16 = 13;
/// The room after each paragraph of the statement.
pub(super) const PARAGRAPH_GAP: f32 = SPACE_XXS;
pub(super) const LABEL_SIZE: u16 = 11;
pub(super) const LABEL_ABOVE: f32 = SPACE_XS;
pub(super) const LABEL_BELOW: f32 = SPACE_XXXS;
pub(super) const TIMES_SIZE: u16 = 12;
/// The room between the column of the time labels and that of the times.
pub(super) const TIMES_GAP: f32 = SPACE_XS;
pub(super) const ISSUED_SIZE: u16 = 12;

/// The opacity of a tinted card's background and border in a dark and in a
/// light theme, or none for a plain card. A light background shows a tint
/// more strongly, so the red one is fainter there.
pub(super) fn tint_alphas(tint: Tint, dark: bool) -> Option<(f32, f32)> {
    match (tint, dark) {
        (Tint::Destructive, true) => Some((0.15, 0.45)),
        (Tint::Destructive, false) => Some((0.09, 0.35)),
        (Tint::Warning, true) => Some((0.13, 0.45)),
        (Tint::Warning, false) => Some((0.13, 0.35)),
        (Tint::Plain, _) => None,
    }
}

/// The colour of a card's triangle, chevrons and button texts: the theme's
/// colour for its level, or the text colour of the popup's cards for a
/// plain card, which has no level colour.
pub(super) fn level_colour(theme: &cosmic::Theme, tint: Tint) -> Color {
    let colours = theme.cosmic();
    match tint {
        Tint::Destructive => colours.destructive_color().into(),
        Tint::Warning => colours.warning_color().into(),
        Tint::Plain => colours.primary(theme.transparent).on.into(),
    }
}

/// The background of the level's chip: the level colour, or the muted
/// colour of the card on a plain card, so that a minor alert does not look
/// urgent.
fn chip_colour(theme: &cosmic::Theme, tint: Tint) -> Color {
    match tint {
        Tint::Plain => card_muted(theme),
        _ => level_colour(theme, tint),
    }
}

/// The muted style of the lines of a card of `tint`. A plain card is the
/// popup's card and takes its muted style. A tinted card lays its tint
/// over the page and draws its text in the background's colour, so its
/// muted lines take the muted style of the page.
fn muted_in(tint: Tint) -> theme::Text {
    match tint {
        Tint::Plain => theme::Text::Custom(card_muted_text),
        Tint::Destructive | Tint::Warning => theme::Text::Custom(muted_text),
    }
}

/// The style of a card of `tint` in `theme`. Every card has the corner
/// radius of the popup's other cards, so that a corner setting of the
/// desktop rounds them all alike.
pub(super) fn card_style(theme: &cosmic::Theme, tint: Tint) -> container::Style {
    let colours = theme.cosmic();
    let radius = colours.corner_radii.radius_s.into();
    match tint_alphas(tint, colours.is_dark) {
        Some((background, line)) => {
            let colour = level_colour(theme, tint);
            let text = on_background(theme);
            container::Style {
                background: Some(Background::Color(Color {
                    a: background,
                    ..colour
                })),
                border: Border {
                    color: Color { a: line, ..colour },
                    width: CARD_BORDER,
                    radius,
                },
                text_color: Some(text),
                icon_color: Some(text),
                ..Default::default()
            }
        }
        None => {
            let mut style = theme::Container::primary(colours, theme.transparent);
            style.border = Border {
                color: Color::TRANSPARENT,
                width: CARD_BORDER,
                radius,
            };
            style
        }
    }
}

/// The colour of a card's border, which the divider over its full
/// statement takes too.
fn border_colour(theme: &cosmic::Theme, tint: Tint) -> Color {
    card_style(theme, tint).border.color
}

/// A text in the level colour of `tint`. The text style takes a plain
/// function, so each tint has its own.
fn level_text(tint: Tint) -> theme::Text {
    match tint {
        Tint::Destructive => {
            theme::Text::Custom(|theme| coloured(level_colour(theme, Tint::Destructive)))
        }
        Tint::Warning => theme::Text::Custom(|theme| coloured(level_colour(theme, Tint::Warning))),
        Tint::Plain => theme::Text::Custom(|theme| coloured(level_colour(theme, Tint::Plain))),
    }
}

/// A text style of one colour.
fn coloured(colour: Color) -> text::Style {
    text::Style {
        color: Some(colour),
        ..Default::default()
    }
}

/// The chip's text, in the popup's background colour, which reads on the
/// level colour in a dark and in a light theme.
fn chip_text(theme: &cosmic::Theme) -> text::Style {
    coloured(theme.cosmic().bg_color().into())
}

/// The text of the line of the others, in the theme's text colour.
fn plain_text(theme: &cosmic::Theme) -> text::Style {
    coloured(on_background(theme))
}

/// One of the small glyphs at `size`, in the level colour of `tint`.
fn glyph(bytes: &'static [u8], size: u16, tint: Tint) -> Element<'static, Message> {
    super::forecast::glyph(bytes, size, move |theme| level_colour(theme, tint))
}

/// The alert block, with no heading: the cards that are not hidden, the
/// line that stands for the hidden ones, then the line of a failed alert
/// request in the muted style, outside every card.
pub(super) fn alert_block(alerts: &AlertsView) -> Element<'static, Message> {
    let mut column = widget::column::with_capacity(alerts.cards.len() + 2).spacing(CARD_SPACING);
    for card in alerts.cards.iter().filter(|card| !card.hidden) {
        column = column.push(alert_card(card));
    }
    if let Some(more) = &alerts.more {
        column = column.push(more_line(more.clone()));
    }
    if let Some(error) = &alerts.error {
        column = column.push(
            text_at(error.clone(), ERROR_SIZE)
                .class(theme::Text::Custom(muted_text))
                .width(Length::Fill),
        );
    }
    column.width(Length::Fill).into()
}

/// The line `and <n> more alerts`, a text button whose press shows the
/// hidden cards.
pub(super) fn more_line(more: String) -> Element<'static, Message> {
    widget::button::custom(
        text_in(more, PROMPT_SIZE, cosmic::font::semibold()).class(theme::Text::Custom(plain_text)),
    )
    .class(theme::Button::Transparent)
    .padding(0)
    .on_press(Message::ShowAllAlerts)
    .into()
}

/// A button text of a card with its chevron after it.
fn prompt(label: String, chevron: &'static [u8], tint: Tint) -> Element<'static, Message> {
    widget::row::with_capacity(2)
        .push(text_in(label, PROMPT_SIZE, cosmic::font::semibold()).class(level_text(tint)))
        .push(glyph(chevron, CHEVRON, tint))
        .spacing(CHEVRON_GAP)
        .align_y(Alignment::Center)
        .into()
}

/// One alert card: the top line with the triangle, the title and the
/// level's chip; under it, indented to the title, the line that says what
/// the alert is, the time line, and then either the button text that opens
/// the full statement or the statement itself. Every text takes the card's
/// width, so that a long title or paragraph wraps between its words
/// instead of running out of the popup.
pub(super) fn alert_card(card: &AlertCard) -> Element<'static, Message> {
    let tint = card.tint;
    let chip = widget::container(
        text_in(card.level.clone(), CHIP_SIZE, cosmic::font::bold())
            .class(theme::Text::Custom(chip_text)),
    )
    .padding(CHIP_PADDING)
    .class(theme::Container::custom(move |theme| container::Style {
        background: Some(Background::Color(chip_colour(theme, tint))),
        border: Border {
            radius: CHIP_RADIUS.into(),
            ..Default::default()
        },
        ..Default::default()
    }));
    // The chip keeps the width of its whole text and the title takes the
    // rest of the line, wrapping between its words, so that a long title
    // never squeezes the level onto two lines or cuts itself short. The
    // triangle and the chip stay centred on the title's lines.
    let top = widget::row::with_capacity(3)
        .push(glyph(glyphs::WARNING, GLYPH, tint))
        .push(text_in(card.title.clone(), TITLE_SIZE, cosmic::font::bold()).width(Length::Fill))
        .push(chip)
        .spacing(TOP_GAP)
        .align_y(Alignment::Center);

    let mut under = widget::column::with_capacity(3);
    if let Some(what) = &card.what {
        under = under.push(
            widget::container(text_at(what.clone(), WHAT_SIZE).width(Length::Fill))
                .padding([WHAT_ABOVE, 0.0, WHAT_BELOW, 0.0]),
        );
    }
    // Without the line of what the alert is, the time line keeps the room
    // under the top line that that line would have had.
    let when_above = if card.what.is_some() { 0.0 } else { WHAT_ABOVE };
    under = under.push(
        widget::container(
            text_at(card.when.clone(), WHEN_SIZE)
                .class(muted_in(card.tint))
                .width(Length::Fill),
        )
        .padding([when_above, 0.0, 0.0, 0.0]),
    );
    if card.expanded {
        under = under.push(full_statement(card));
    } else {
        under =
            under.push(
                widget::container(prompt(card.button.clone(), glyphs::CHEVRON_DOWN, tint))
                    .padding([PROMPT_ABOVE, 0.0, 0.0, 0.0]),
            );
    }
    let under = widget::container(under.width(Length::Fill))
        .padding([0.0, 0.0, 0.0, INDENT])
        .width(Length::Fill);

    let pressed = Message::CardPressed(card.id.clone());
    // On an expanded card only the top line takes the press that closes
    // it; on a collapsed one the whole card does.
    let top: Element<'static, Message> = if card.expanded {
        widget::mouse_area(top).on_press(pressed.clone()).into()
    } else {
        top.into()
    };
    let framed = widget::container(
        widget::column::with_capacity(2)
            .push(top)
            .push(under)
            .width(Length::Fill),
    )
    .padding([CARD_PADDING_Y + CARD_BORDER, CARD_PADDING_X + CARD_BORDER])
    .width(Length::Fill)
    .class(theme::Container::custom(move |theme| {
        card_style(theme, tint)
    }));
    if card.expanded {
        framed.into()
    } else {
        widget::mouse_area(framed).on_press(pressed).into()
    }
}

/// The room above and below one part of the full statement. The room
/// between two parts is the larger of the room below the first and above
/// the second, so that a label after a paragraph is as far from it as
/// from a label's own room.
#[derive(Clone, Copy)]
struct Room {
    above: f32,
    below: f32,
}

const PARAGRAPH: Room = Room {
    above: 0.0,
    below: PARAGRAPH_GAP,
};
const LABEL: Room = Room {
    above: LABEL_ABOVE,
    below: LABEL_BELOW,
};
const TABLE: Room = Room {
    above: 0.0,
    below: 0.0,
};
const HIDE: Room = Room {
    above: PROMPT_ABOVE,
    below: 0.0,
};

/// The full statement of an alert, after a divider in the colour of the
/// card's border, each part only when it has content: the headline, what
/// the service says, what to do, the table of times, the area, the sender,
/// and the button that hides the statement.
fn full_statement(card: &AlertCard) -> Element<'static, Message> {
    let statement: &Statement = &card.statement;
    let tint = card.tint;
    let paragraph = |text: String| -> Element<'static, Message> {
        text_at(text, FULL_SIZE).width(Length::Fill).into()
    };
    let label = |text: &str| -> Element<'static, Message> {
        text_in(text.to_uppercase(), LABEL_SIZE, cosmic::font::bold())
            .class(muted_in(tint))
            .into()
    };

    let mut parts: Vec<(Room, Element<'static, Message>)> = Vec::with_capacity(16);
    if let Some(headline) = &statement.headline {
        let bold = text_in(headline.clone(), FULL_SIZE, cosmic::font::bold()).width(Length::Fill);
        parts.push((PARAGRAPH, bold.into()));
    }
    for (name, paragraphs) in [
        (statement.description_label.clone(), &statement.description),
        (fl!("alert-label-what-to-do"), &statement.instruction),
    ] {
        if !paragraphs.is_empty() {
            parts.push((LABEL, label(&name)));
            for text in paragraphs {
                parts.push((PARAGRAPH, paragraph(text.clone())));
            }
        }
    }
    parts.push((LABEL, label(&fl!("alert-label-when"))));
    parts.push((TABLE, times_table(&statement.times, tint)));
    if let Some(area) = &statement.area {
        parts.push((LABEL, label(&fl!("alert-label-area"))));
        parts.push((PARAGRAPH, paragraph(area.clone())));
    }
    if let Some(issued_by) = &statement.issued_by {
        let line = text_at(issued_by.clone(), ISSUED_SIZE)
            .class(muted_in(tint))
            .width(Length::Fill);
        parts.push((PARAGRAPH, line.into()));
    }
    let hide = widget::button::custom(prompt(card.button.clone(), glyphs::CHEVRON_UP, tint))
        .class(theme::Button::Transparent)
        .padding(0)
        .on_press(Message::HideStatement(card.id.clone()));
    parts.push((HIDE, hide.into()));

    let mut column = widget::column::with_capacity(parts.len() + 1).width(Length::Fill);
    let mut below = 0.0_f32;
    for (index, (room, part)) in parts.into_iter().enumerate() {
        let above = if index == 0 {
            0.0
        } else {
            below.max(room.above)
        };
        column = column.push(widget::container(part).padding([above, 0.0, 0.0, 0.0]));
        below = room.below;
    }

    let divider = widget::container(
        widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fixed(DIVIDER)),
    )
    .width(Length::Fill)
    .class(theme::Container::custom(move |theme| container::Style {
        background: Some(Background::Color(border_colour(theme, tint))),
        ..Default::default()
    }));
    widget::container(
        widget::column::with_capacity(2)
            .push(divider)
            .push(widget::container(column).padding([FULL_ABOVE, 0.0, 0.0, 0.0]))
            .width(Length::Fill),
    )
    .padding([FULL_ABOVE, 0.0, 0.0, 0.0])
    .width(Length::Fill)
    .into()
}

/// The table of times of a card of `tint`: the labels in the muted style
/// in one column and the times in the next.
fn times_table(times: &[(String, String)], tint: Tint) -> Element<'static, Message> {
    let mut labels = widget::column::with_capacity(times.len());
    let mut values = widget::column::with_capacity(times.len());
    for (name, time) in times {
        labels = labels.push(text_at(name.clone(), TIMES_SIZE).class(muted_in(tint)));
        values = values.push(text_at(time.clone(), TIMES_SIZE).width(Length::Fill));
    }
    widget::row::with_capacity(2)
        .push(labels)
        .push(values.width(Length::Fill))
        .spacing(TIMES_GAP)
        .width(Length::Fill)
        .into()
}

/// The width and height of the round mark of a place that gets no alerts.
pub(super) const MARK_SIZE: f32 = 28.0;
/// The size of the crossed-out bell in the mark.
pub(super) const MARK_GLYPH: u16 = 16;
/// The room around the bell at each side, which makes the round button
/// of the mark its full size.
pub(super) const MARK_INSET: f32 = (MARK_SIZE - MARK_GLYPH as f32) / 2.0;
/// The least width of the note that opens under the mark.
pub(super) const NOTE_WIDTH: f32 = 250.0;
pub(super) const NOTE_SIZE: u16 = 12;
/// The padding inside the note, above and below, and at the sides. The
/// note is a small bubble of one or two lines that belongs to the mark,
/// and it takes the design's own values: a step of the spacing scale
/// would make it either cramped or as loose as a card.
pub(super) const NOTE_PADDING: [f32; 2] = [6.0, 10.0];
pub(super) const NOTE_RADIUS: f32 = 8.0;
pub(super) const NOTE_BORDER: f32 = 1.0;
/// The room between the mark and the note under it, the design's own
/// value for this bubble and not a step of the spacing scale, like its
/// padding.
pub(super) const NOTE_GAP: f32 = 6.0;

/// The mark beside the name of a place that gets alerts from no provider: a
/// round button with a crossed-out bell, whose tooltip says that the
/// place's alerts are not supported and where to find warnings instead.
///
/// A tooltip needs a pointer that can hover, so the same words also open
/// in a note under the mark, right-aligned with it: after a press on the
/// mark, and while the mark has the keyboard focus. `note` says whether the
/// note is open and whether the mark had the focus at the last look. A
/// press on a mark whose note the focus opened keeps it open. A second
/// press closes it, as do Escape, a press outside it, and the loss of the
/// focus. The mark does nothing else. A press is one of the pointer, or
/// Enter or Space while the mark has the focus; the toolkit's button takes
/// Enter alone, so Space reaches it as Enter. `room` is the width of the
/// popup's content, which the note never passes.
///
/// The button's accessible name is the tooltip's own words, so the two
/// cannot differ, and [`super::buttons::through_tooltip`] passes the
/// button through the tooltip, so a screen reader says those words for the
/// mark.
pub(super) fn no_alerts_mark(
    mark: &popup::Unsupported,
    note: super::MarkNote,
    room: f32,
) -> Element<'static, Message> {
    let bell = glyphs::bytes(mark.glyph).unwrap_or_default();
    let button = widget::button::icon(super::forecast::glyph_handle(bell))
        .icon_size(MARK_GLYPH)
        .padding(MARK_INSET)
        .class(theme::Button::Custom {
            active: Box::new(|focused, theme| mark_style(theme, focused, false)),
            disabled: Box::new(|theme| mark_style(theme, false, false)),
            hovered: Box::new(|focused, theme| mark_style(theme, focused, false)),
            pressed: Box::new(|focused, theme| mark_style(theme, focused, true)),
        })
        .name(mark.tooltip.clone())
        .on_press(Message::NoAlertsMarkPressed);
    let words = mark.tooltip.clone();
    let pressable = super::buttons::space_presses(button);
    let tooltip = super::buttons::through_tooltip(pressable, move |stand_in| {
        widget::tooltip(
            stand_in,
            bare_text(words, TOOLTIP_TEXT, cosmic::font::default()),
            widget::tooltip::Position::Bottom,
        )
        .gap(NOTE_GAP)
        .delay(super::TOOLTIP_DELAY)
        .into()
    });
    let watched = Element::new(FocusWatch {
        content: tooltip,
        focused: note.focused(),
        on_change: Message::NoAlertsMarkFocused,
    });
    // The note's left edge is placed so that its right edge meets the
    // mark's; the toolkit keeps it inside the popup.
    let under = cosmic::iced::Point::new(
        MARK_SIZE - note_width(&mark.tooltip, room),
        MARK_SIZE + NOTE_GAP,
    );
    // The note stays a plain popover, not a modal one: it covers nothing
    // but its own box, so a press outside it closes it and also reaches
    // what it lands on, and the user never spends a press on closing it.
    // It holds no control either, so the keyboard focus stays on the mark.
    let mut popover = widget::popover(watched)
        .modal(false)
        .position(widget::popover::Position::Point(under));
    if note.is_open() {
        popover = popover
            .popup(no_alerts_note(mark.tooltip.clone(), room))
            .on_close(Message::NoAlertsNoteClosed);
    }
    popover.into()
}

/// The look of the mark: the muted crossed-out bell on the theme's hover
/// colour, a little darker while pressed, fully round, with the theme's
/// focus ring while it has the keyboard focus.
pub(super) fn mark_style(
    theme: &cosmic::Theme,
    focused: bool,
    pressed: bool,
) -> widget::button::Style {
    let colours = theme.cosmic();
    let fill = if pressed {
        colours.icon_button.pressed
    } else {
        colours.icon_button.hover
    };
    let mut style = widget::button::Style::new();
    style.background = Some(Background::Color(fill.into()));
    style.icon_color = Some(super::muted(theme));
    style.border_radius = (MARK_SIZE / 2.0).into();
    if focused {
        style.outline_width = 1.0;
        style.outline_color = colours.accent.base.into();
        style.border_width = 2.0;
        style.border_color = Color::TRANSPARENT;
    }
    style
}

/// The note under the mark, with the same words as its tooltip, in a
/// popup whose content is `room` wide.
///
/// The words wrap by word, and a word too wide for the note's line breaks
/// between its letters, since the toolkit's default wrapping never breaks
/// a word and would run it past the note's edge.
pub(super) fn no_alerts_note(words: String, room: f32) -> Element<'static, Message> {
    let width = note_width(&words, room);
    widget::container(
        bare_text(words, NOTE_SIZE, cosmic::font::default())
            .wrapping(text::Wrapping::WordOrGlyph)
            .class(theme::Text::Custom(note_text)),
    )
    .padding(NOTE_PADDING)
    .width(Length::Fixed(width))
    .class(theme::Container::custom(note_style))
    .into()
}

/// The width of the note under the mark that says `words`, measured in
/// the theme's font, in a popup whose content is `room` wide: 250 px, in
/// which the words wrap, or more when one word with the side padding
/// needs it, so that a long word in a wide font stays whole on its line.
/// The note is never wider than `room`, the content of the popup in view,
/// which is wider than its least width when a wide font widens the popup;
/// a word that does not fit even then breaks inside the word.
pub(super) fn note_width(words: &str, room: f32) -> f32 {
    let widest = words
        .split_whitespace()
        .map(|word| text_width(word, NOTE_SIZE, cosmic::font::default()))
        .fold(0.0, f32::max);
    note_width_for(widest, room)
}

/// The width of a note whose widest word is `widest_word` wide, in a popup
/// whose content is `room` wide: that word with the side padding, never
/// less than `NOTE_WIDTH` and never more than `room`.
pub(super) fn note_width_for(widest_word: f32, room: f32) -> f32 {
    (widest_word + 2.0 * NOTE_PADDING[1]).clamp(NOTE_WIDTH, room)
}

/// The note's box: the card colour, with a thin border in the card's
/// divider colour.
pub(super) fn note_style(theme: &cosmic::Theme) -> container::Style {
    let card = theme.cosmic().primary(theme.transparent);
    container::Style {
        background: Some(Background::Color(card.base.into())),
        text_color: Some(card.on.into()),
        border: Border {
            color: card.divider.into(),
            width: NOTE_BORDER,
            radius: NOTE_RADIUS.into(),
        },
        ..Default::default()
    }
}

/// The note's words, in the text colour of its box. The note stands on
/// the card colour, not on the page, so the page's text colour could
/// lack contrast there.
fn note_text(theme: &cosmic::Theme) -> text::Style {
    coloured(super::on_card(theme))
}

/// Wraps `content` and sends `on_change(true)` when a button inside it
/// has the keyboard focus, and `on_change(false)` when none has, each time
/// that differs from `focused`.
///
/// libcosmic's buttons keep their focus to themselves and send no message
/// when it moves, so the wrapper asks the content after each event that
/// reaches it whether one of its buttons has the focus. It compares that
/// with `focused`, which the view hands it from the note's state, and keeps
/// no answer of its own in the widget tree: the state alone says what was
/// last seen, and a close of the note while the focus stays leaves the
/// two equal, so the next look reports nothing.
struct FocusWatch {
    content: Element<'static, Message>,
    focused: bool,
    on_change: fn(bool) -> Message,
}

/// Finds whether any widget that can take the focus has it.
struct FindFocus(bool);

impl cosmic::iced::core::widget::Operation for FindFocus {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn cosmic::iced::core::widget::Operation),
    ) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&cosmic::iced::core::widget::Id>,
        _bounds: cosmic::iced::Rectangle,
        state: &mut dyn cosmic::iced::core::widget::operation::Focusable,
    ) {
        self.0 |= state.is_focused();
    }
}

mod focus_watch {
    use super::{FindFocus, FocusWatch, Message};
    use cosmic::iced::core::widget::{Operation, Tree};
    use cosmic::iced::core::{
        Clipboard, Event, Layout, Length, Rectangle, Shell, Size, Vector, Widget, layout, mouse,
        overlay, renderer,
    };

    impl Widget<Message, cosmic::Theme, cosmic::Renderer> for FocusWatch {
        fn size(&self) -> Size<Length> {
            self.content.as_widget().size()
        }

        fn size_hint(&self) -> Size<Length> {
            self.content.as_widget().size_hint()
        }

        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &cosmic::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        }

        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut cosmic::Renderer,
            theme: &cosmic::Theme,
            style: &renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        }

        fn children(&self) -> Vec<Tree> {
            vec![Tree::new(&self.content)]
        }

        fn diff(&mut self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_mut(&mut self.content));
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &cosmic::Renderer,
            operation: &mut dyn Operation,
        ) {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        }

        // The mark's accessibility node, with its name, goes on as it is;
        // the toolkit's default would give an empty tree and hide the mark
        // from a screen reader.
        fn a11y_nodes(
            &self,
            layout: Layout<'_>,
            state: &Tree,
            cursor: mouse::Cursor,
        ) -> iced_accessibility::A11yTree {
            self.content
                .as_widget()
                .a11y_nodes(layout, &state.children[0], cursor)
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &cosmic::Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            let mut found = FindFocus(false);
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut found,
            );
            // The look just reported holds until the view is built again
            // from the state that it changed, so that a later event of the
            // same batch reports nothing twice and still reports a move back.
            if found.0 != self.focused {
                self.focused = found.0;
                shell.publish((self.on_change)(found.0));
            }
        }

        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &cosmic::Renderer,
        ) -> mouse::Interaction {
            self.content.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            )
        }

        fn overlay<'a>(
            &'a mut self,
            tree: &'a mut Tree,
            layout: Layout<'a>,
            renderer: &cosmic::Renderer,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'a, Message, cosmic::Theme, cosmic::Renderer>> {
            self.content.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }
}

// The tests of the level's chip and of the top line that holds it sit in a
// file of their own beside the applet's other test files.
#[cfg(test)]
#[path = "chip_tests.rs"]
mod chip_tests;

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::applet::tests::{layout_in, leaves, page_with_alerts};
    use cosmic::iced::{Font, Rectangle, Size};

    /// The cards of the five Ocean Shores alerts at the time of their
    /// answer: a severe one first, three moderate ones and a minor one.
    fn ocean_shores_cards() -> Vec<AlertCard> {
        page_with_alerts(None).alerts.cards
    }

    /// The first card of `tint` among the Ocean Shores cards.
    fn card_of(tint: Tint) -> AlertCard {
        ocean_shores_cards()
            .into_iter()
            .find(|card| card.tint == tint)
            .unwrap()
    }

    // For a dark and a light theme of libcosmic, a destructive card has
    // the theme's destructive colour as its background at alpha 0.15 in the
    // dark theme and 0.09 in the light one, and as its 1 px border at 0.45
    // and 0.35; a warning card the warning colour at 0.13 in both and the
    // same border alphas; a plain card the background and text colour of
    // the popup's other cards with a 1 px border that cannot be seen. Every
    // card has the theme's small corner radius, and the triangle, chevrons
    // and button texts take the level colour, or the card's text colour on
    // a plain card.
    #[test]
    fn each_tint_takes_the_theme_colours_at_its_alphas_in_dark_and_light() {
        for (theme, dark) in [
            (cosmic::Theme::dark(), true),
            (cosmic::Theme::light(), false),
        ] {
            let colours = theme.cosmic();
            assert_eq!(colours.is_dark, dark);
            let radius: cosmic::iced::border::Radius = colours.corner_radii.radius_s.into();
            let cases = [
                (
                    Tint::Destructive,
                    colours.destructive_color(),
                    if dark { 0.15 } else { 0.09 },
                ),
                (Tint::Warning, colours.warning_color(), 0.13),
            ];
            for (tint, base, background) in cases {
                let base: Color = base.into();
                let line = if dark { 0.45 } else { 0.35 };
                let style = card_style(&theme, tint);
                assert_eq!(
                    style.background,
                    Some(Background::Color(Color {
                        a: background,
                        ..base
                    })),
                    "{tint:?} dark {dark}"
                );
                assert_eq!(style.border.color, Color { a: line, ..base }, "{tint:?}");
                assert_eq!(style.border.width, 1.0);
                assert_eq!(style.border.radius, radius, "{tint:?}");
                assert_eq!(level_colour(&theme, tint), base);
                assert_eq!(chip_colour(&theme, tint), base);
            }
            let plain = card_style(&theme, Tint::Plain);
            let primary = colours.primary(theme.transparent);
            assert_eq!(
                plain.background,
                Some(Background::Color(primary.base.into()))
            );
            assert_eq!(plain.text_color, Some(primary.on.into()));
            assert_eq!(plain.border.width, 1.0);
            assert_eq!(plain.border.color.a, 0.0);
            assert_eq!(plain.border.radius, radius);
            assert_eq!(level_colour(&theme, Tint::Plain), primary.on.into());
            let on: Color = primary.on.into();
            assert_eq!(chip_colour(&theme, Tint::Plain), Color { a: 0.7, ..on });
        }
        assert_eq!(tint_alphas(Tint::Plain, true), None);
        assert_eq!(tint_alphas(Tint::Plain, false), None);
    }

    /// The size of `text` alone on one line, at `size` in `font`.
    fn one_line(text: &str, size: u16, font: Font) -> Size {
        let element: Element<'static, Message> = widget::text::body(text.to_owned())
            .size(size)
            .font(font)
            .into();
        layout_in(element, f32::INFINITY).bounds().size()
    }

    fn bottom(leaf: &Rectangle) -> f32 {
        leaf.y + leaf.height
    }

    fn right(leaf: &Rectangle) -> f32 {
        leaf.x + leaf.width
    }

    /// A text as the layout left it: its content, its size, its font, and
    /// the room it needs on its own.
    pub(in crate::applet) struct Drawn {
        pub(in crate::applet) content: String,
        pub(in crate::applet) size: f32,
        pub(in crate::applet) font: Font,
        pub(in crate::applet) needs: Size,
    }

    /// The texts of `element` after a layout at most `width` wide, in the
    /// order of the widget tree.
    ///
    /// The bounds of a text that fills its width say nothing of its size,
    /// and libcosmic gives every body text the same line height, so the
    /// tests read the size and font from the text's own layout state.
    pub(in crate::applet) fn texts_in(element: Element<'_, Message>, width: f32) -> Vec<Drawn> {
        use cosmic::iced::core::widget::{Tree, text::State, tree};
        use cosmic::iced::core::{Pixels, layout::Limits};
        type Paragraph = <cosmic::Renderer as cosmic::iced::core::text::Renderer>::Paragraph;

        fn collect(tree: &Tree, out: &mut Vec<Drawn>) {
            if tree.tag == tree::Tag::of::<State<Paragraph>>() {
                let paragraph = &tree.state.downcast_ref::<State<Paragraph>>().paragraph;
                let text = paragraph.as_text();
                out.push(Drawn {
                    content: text.content.to_owned(),
                    size: text.size.0,
                    font: text.font,
                    needs: paragraph.min_bounds(),
                });
            }
            for child in &tree.children {
                collect(child, out);
            }
        }

        let mut element = element;
        let mut tree = Tree::new(element.as_widget());
        let renderer = cosmic::Renderer::new(Font::default(), Pixels(14.0));
        let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let _ = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let mut out = Vec::new();
        collect(&tree, &mut out);
        out
    }

    /// Says whether `leaf` holds `text` on one line at `size` in `font`.
    /// The leaf of a text that fills its width is wider than the text, so
    /// for such a text only its height is compared there; every text is
    /// also looked up in `drawn`, where its size, its font and the width it
    /// needs on its own must be those of `text` at `size` in `font`.
    fn assert_text(
        drawn: &[Drawn],
        leaf: &Rectangle,
        text: &str,
        size: u16,
        font: Font,
        fills: bool,
    ) {
        let want = one_line(text, size, font);
        assert_eq!(leaf.height, want.height, "{text}: {leaf:?}");
        if !fills {
            assert_eq!(leaf.width, want.width, "{text}: {leaf:?}");
        }
        let found: Vec<&Drawn> = drawn.iter().filter(|d| d.content == text).collect();
        assert!(!found.is_empty(), "{text} is not drawn");
        for d in found {
            assert_eq!(d.size, f32::from(size), "{text}");
            assert_eq!(d.font, font, "{text}");
            assert_eq!(d.needs.width, want.width, "{text}");
        }
    }

    // A collapsed and an expanded severe card, laid out so wide that no
    // text wraps: the triangle is 18 by 18 inside the padding and the
    // border, the title starts 8 px after it, and the chip ends at the
    // padding with its text at 11 px bold, 1 px and 8 px inside its edges.
    // Under the top line, 26 px in, the line of what the alert is at 14 px
    // comes 4 px down, the time line at 12 px 4 px under it, and the button
    // text at 13 px semibold 8 px under that, with a chevron of 14 px 2 px
    // after it. Expanded, the divider of 1 px comes 12 px under the time
    // line, the headline in bold at 13 px 12 px under it, each label at 11
    // px bold 12 px above its first line and 4 px over it, each paragraph
    // at 13 px with 8 px after it, the times at 12 px with 12 px between
    // the columns, the sender at 12 px, and `Hide full statement` with its
    // chevron 8 px under the sender.
    #[test]
    fn a_card_has_its_sizes_and_its_room() {
        crate::i18n::testing::english();
        let wide = 100_000.0;
        let card = card_of(Tint::Destructive);
        let what = card.what.clone().expect("the warning says what it is");
        let regular = cosmic::font::default();
        let (bold, semibold) = (cosmic::font::bold(), cosmic::font::semibold());

        let closed = leaves(&layout_in(alert_card(&card), wide));
        let drawn = texts_in(alert_card(&card), wide);
        assert_eq!(closed.len(), 7, "{closed:?}");
        let [glyph, title, chip, what_line, when, button, chevron] = closed[..] else {
            unreachable!()
        };
        let inset = CARD_PADDING_X + CARD_BORDER;
        assert_eq!((glyph.x, glyph.width, glyph.height), (inset, 18.0, 18.0));
        assert_eq!(title.x, right(&glyph) + 8.0);
        assert_text(&drawn, &title, &card.title, 15, bold, true);
        assert_text(&drawn, &chip, &card.level, 11, bold, false);
        assert_eq!(right(&chip) + CHIP_PADDING[1], wide - inset);
        let top_line = title.y.min(glyph.y).min(chip.y - CHIP_PADDING[0]);
        assert_eq!(top_line, CARD_PADDING_Y + CARD_BORDER);
        let top_bottom = bottom(&title)
            .max(bottom(&glyph))
            .max(bottom(&chip) + CHIP_PADDING[0]);
        assert_eq!(what_line.x, glyph.x + 26.0);
        assert_eq!(what_line.y, top_bottom + 4.0);
        assert_text(&drawn, &what_line, &what, 14, regular, true);
        assert_eq!((when.x, when.y), (what_line.x, bottom(&what_line) + 4.0));
        assert_text(&drawn, &when, &card.when, 12, regular, true);
        assert_eq!((button.x, button.y), (what_line.x, bottom(&when) + 8.0));
        assert_text(&drawn, &button, &card.button, 13, semibold, false);
        assert_eq!((chevron.width, chevron.height), (14.0, 14.0));
        assert_eq!(chevron.x, right(&button) + 2.0);

        let open = AlertCard {
            expanded: true,
            button: popup::HIDE_STATEMENT.to_owned(),
            ..card.clone()
        };
        let statement = &open.statement;
        let opened = leaves(&layout_in(alert_card(&open), wide));
        let drawn_open = texts_in(alert_card(&open), wide);
        assert_eq!(opened[..5], closed[..5]);
        let mut rest = opened[5..].iter();
        let mut next = || *rest.next().expect("a part of the statement");
        let rule = next();
        assert_eq!((rule.x, rule.height), (what_line.x, 1.0));
        assert_eq!(rule.y, bottom(&when) + 12.0);
        let headline = next();
        assert_eq!(headline.y, bottom(&rule) + 12.0);
        assert_text(
            &drawn_open,
            &headline,
            statement.headline.as_ref().unwrap(),
            13,
            bold,
            true,
        );
        let mut last = headline;
        for (name, paragraphs) in [
            (statement.description_label.as_str(), &statement.description),
            ("What to do", &statement.instruction),
        ] {
            let label = next();
            assert_eq!(label.y, bottom(&last) + 12.0, "{name}");
            assert_text(&drawn_open, &label, &name.to_uppercase(), 11, bold, false);
            last = label;
            for (index, text) in paragraphs.iter().enumerate() {
                let paragraph = next();
                let room = if index == 0 { 4.0 } else { 8.0 };
                assert_eq!(paragraph.y, bottom(&last) + room, "{text}");
                assert_text(&drawn_open, &paragraph, text, 13, regular, true);
                last = paragraph;
            }
        }
        let label = next();
        assert_eq!(label.y, bottom(&last) + 12.0);
        let names: Vec<Rectangle> = statement.times.iter().map(|_| next()).collect();
        let times: Vec<Rectangle> = statement.times.iter().map(|_| next()).collect();
        let widest = names.iter().map(|name| name.width).fold(0.0, f32::max);
        for ((name, time), (label, text)) in names.iter().zip(&times).zip(&statement.times) {
            assert_eq!(name.x, rule.x);
            assert_eq!(time.x, rule.x + widest + 12.0);
            assert_eq!(name.y, time.y);
            assert_text(&drawn_open, name, label, 12, regular, false);
            assert_text(&drawn_open, time, text, 12, regular, true);
        }
        let area_label = next();
        assert_eq!(area_label.y, bottom(times.last().unwrap()) + 12.0);
        let area = next();
        assert_eq!(area.y, bottom(&area_label) + 4.0);
        let issued = next();
        assert_eq!(issued.y, bottom(&area) + 8.0);
        assert_text(
            &drawn_open,
            &issued,
            statement.issued_by.as_ref().unwrap(),
            12,
            regular,
            true,
        );
        let hide = next();
        assert_eq!((hide.x, hide.y), (rule.x, bottom(&issued) + 8.0));
        assert_text(
            &drawn_open,
            &hide,
            popup::HIDE_STATEMENT,
            13,
            semibold,
            false,
        );
        let chevron = next();
        assert_eq!((chevron.width, chevron.height), (14.0, 14.0));
        assert!(rest.next().is_none());
    }

    // With the Esperanto test catalog chosen, the open card of a warning
    // that says what to do labels that part with the catalog's text, drawn
    // in capitals as every label of the statement is, and draws no English
    // label in its place.
    #[test]
    fn an_open_card_labels_what_to_do_in_the_language_in_use() {
        crate::i18n::testing::esperanto();
        let card = AlertCard {
            expanded: true,
            ..card_of(Tint::Destructive)
        };
        assert!(!card.statement.instruction.is_empty());
        let drawn: Vec<String> = texts_in(alert_card(&card), 100_000.0)
            .into_iter()
            .map(|text| text.content)
            .collect();
        assert!(drawn.iter().any(|text| text == "KION FARI"), "{drawn:?}");
        assert!(!drawn.iter().any(|text| text == "WHAT TO DO"), "{drawn:?}");
    }

    // Every card of every expected alert view, laid out at the width of
    // the popup's content, once collapsed and once expanded. The chevron
    // is the last part of the card, 14 px square, and it starts 2 px after
    // the end of the button text before it: after the text that the
    // expected view gives the collapsed card, and after `Hide full
    // statement` in the expanded one.
    #[test]
    fn the_chevron_stands_2_px_after_the_button_text() {
        crate::i18n::testing::english();
        use std::collections::BTreeSet;

        let width = crate::applet::tests::CONTENT_WIDTH;
        let mut wanted = BTreeSet::from([popup::HIDE_STATEMENT.to_owned()]);
        let mut checked = BTreeSet::new();
        for name in crate::testing::overlay_names("expected/alerts/view") {
            let case = crate::testing::v02::expected(&format!("expected/alerts/view/{name}"));
            for card in case["alerts"]["cards"].as_array().into_iter().flatten() {
                wanted.insert(card["button"].as_str().unwrap().to_owned());
            }
            for card in super::chip_tests::cards_of(&case["input"]) {
                let open = AlertCard {
                    expanded: true,
                    button: popup::HIDE_STATEMENT.to_owned(),
                    ..card.clone()
                };
                for shown in [card, open] {
                    let parts = leaves(&layout_in(alert_card(&shown), width));
                    let [.., text, chevron] = parts[..] else {
                        panic!("{name}: a card has its button");
                    };
                    let label = &shown.button;
                    let want = one_line(label, PROMPT_SIZE, cosmic::font::semibold());
                    assert_eq!(text.width, want.width, "{name}: {label}");
                    assert_eq!((chevron.width, chevron.height), (14.0, 14.0));
                    assert_eq!(chevron.x, right(&text) + 2.0, "{name}: {label}");
                    checked.insert(label.clone());
                }
            }
        }
        assert_eq!(checked, wanted);
    }

    // The line of the others is one text at 13 px semibold.
    #[test]
    fn the_line_of_the_others_is_a_semibold_text_of_13_px() {
        let line = leaves(&layout_in(
            more_line("and 3 more alerts".to_owned()),
            1000.0,
        ));
        assert_eq!(line.len(), 1);
        assert_text(
            &texts_in(more_line("and 3 more alerts".to_owned()), 1000.0),
            &line[0],
            "and 3 more alerts",
            13,
            cosmic::font::semibold(),
            false,
        );
    }

    // The three glyphs that the cards draw are byte for byte the glyph
    // files of the test data.
    #[test]
    fn the_card_glyphs_equal_the_files_of_the_test_data() {
        for (name, bytes) in [
            ("warning", glyphs::WARNING),
            ("chevron-down", glyphs::CHEVRON_DOWN),
            ("chevron-up", glyphs::CHEVRON_UP),
        ] {
            let path = crate::testing::overlay(&format!("icons/glyphs/{name}-symbolic.svg"));
            assert_eq!(std::fs::read(path).unwrap(), bytes, "{name}");
        }
    }
}
