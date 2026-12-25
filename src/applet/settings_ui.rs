//! The settings page as it is drawn: the top row with the way back and the
//! divider under it, then the groups of the page, each a title over a card
//! of rows. The page draws no alert card.

use cosmic::iced::font::Weight;
use cosmic::iced::widget::{container, radio, text};
use cosmic::iced::{Alignment, Background, Border, Color, Length, Padding};
use cosmic::widget;
use cosmic::widget::text_input;
use cosmic::{Element, theme};

use super::buttons;
use super::forecast::{
    SCROLLBAR_GAP, TOP_ROW, bare_text, card_divider_style, divider_style, glyph, line_for, text_at,
    text_in, text_width,
};
use super::spacing::{SPACE_M, SPACE_S, SPACE_XS, SPACE_XXS, SPACE_XXXS};
use super::{Message, POPUP_PADDING, Page, card_muted, card_muted_text, on_background, on_card};
use crate::i18n::fl;
use crate::icons::glyphs;
use crate::places::Row;
use crate::provider::choice_name_shown;
use crate::settings::{self as page, SettingsView};
use crate::window::POPUP_WIDTH;

/// The room between `Back` and the title in the top row.
pub(super) const TOP_ROW_GAP: f32 = SPACE_XXS;
/// The room between the top row and its divider, and between the divider
/// and the body.
pub(super) const TOP_GAP: f32 = SPACE_XS;
/// The size of the title `Settings`.
const TITLE_SIZE: u16 = 15;
/// The size of the glyph of `Back`, and the room between it and the word.
const BACK_GLYPH: u16 = 16;
pub(super) const BACK_GLYPH_GAP: f32 = SPACE_XXXS;
/// The size of a group's title, and its padding: room above it to set the
/// group apart from the one before, less room under it so that it reads
/// with its own card, and a small inset at both sides. The first title of
/// the body has no room above, since the divider of the top row already
/// leaves room.
const GROUP_TITLE_SIZE: u16 = 13;
pub(super) const GROUP_TITLE_PADDING: [f32; 4] = [SPACE_M, SPACE_XXXS, SPACE_XXS, SPACE_XXXS];
pub(super) const FIRST_GROUP_TITLE_PADDING: [f32; 4] = [0.0, SPACE_XXXS, SPACE_XXS, SPACE_XXXS];
/// The corner radius of a group's card of rows.
const GROUP_RADIUS: f32 = 12.0;
/// The padding of a row in a group's card, top and bottom, then the sides.
pub(super) const ROW_PADDING: [f32; 2] = [SPACE_XS, SPACE_S];
/// The padding of the line under the items of `Units and formats`: less
/// room above than a row, so that the line reads as a note on the items,
/// and the sides of a row, so that its text starts where theirs does.
pub(super) const NOTE_PADDING: [f32; 4] = [SPACE_XXS, SPACE_S, SPACE_XS, SPACE_S];
/// The room between the parts of a row of My places.
pub(super) const PLACE_GAP: f32 = SPACE_XS;
/// The size of the round mark of a row of My places, and its ring.
const MARK: f32 = 18.0;
const MARK_RING: f32 = 2.0;
/// The size of the second line of a row of My places.
const PLACE_SUB_SIZE: u16 = 12;
/// The size of the round delete button and of its glyph.
const DELETE_BUTTON: f32 = 30.0;
const DELETE_GLYPH: u16 = 16;
/// The size of the small texts under the items: the attribution and the
/// line about following the system.
const SMALL_TEXT: u16 = 11;
/// The size and the weight of the texts of the buttons `Search` and `Add`.
const BUTTON_TEXT: u16 = 13;
pub(super) const BUTTON_WEIGHT: Weight = Weight::Semibold;
/// The size of the glyph at the start of the search field.
const FIELD_GLYPH: u16 = 16;
/// The width of the border of a field that has the keyboard.
pub(super) const FIELD_BORDER: f32 = 1.0;
/// The list of results: no room above, since the search row over it is
/// padded, a small inset at the sides that brings a result's glyph in line
/// with the text of every row, and room under the last result.
pub(super) const RESULTS_PADDING: [f32; 4] = [0.0, SPACE_XXXS, SPACE_XXS, SPACE_XXXS];
/// A result of the search: the room between its parts, its padding and
/// its corner radius.
pub(super) const RESULT_GAP: f32 = SPACE_XXS;
pub(super) const RESULT_PADDING: [f32; 2] = [SPACE_XXS, SPACE_XS];
const RESULT_RADIUS: f32 = 8.0;
/// The alpha of the accent colour under a result with the pointer on it:
/// stronger on a dark theme, where a soft accent is harder to see.
const RESULT_HOVER_DARK: f32 = 0.16;
const RESULT_HOVER_LIGHT: f32 = 0.10;
/// The closed source list under the two lines of a row of My places: the
/// room above it, the size of its text and of its chevron, the room
/// between the two, its corner radius and its padding. Like the inner
/// padding of any drop-down, the padding and the chevron's room set the
/// size of the control rather than room on the page, so they are not
/// steps of the spacing scale.
pub(super) const SOURCE_GAP: f32 = SPACE_XXXS;
const SOURCE_TEXT: u16 = 13;
const SOURCE_CHEVRON_GAP: f32 = 6.0;
const SOURCE_RADIUS: f32 = 8.0;
const SOURCE_PADDING: [f32; 2] = [4.0, 10.0];
/// The open source list: the size of a note under an entry's name, the
/// padding of an entry, the list's corner radius, and the opacity of an
/// entry that cannot be chosen.
const SOURCE_NOTE_TEXT: u16 = 12;
const SOURCE_ENTRY_PADDING: [f32; 2] = [8.0, 12.0];
const SOURCE_MENU_RADIUS: f32 = 10.0;
const GREYED_ALPHA: f32 = 0.45;
/// The least width of the open source list. The popover lays its list out
/// with no width of its own, so a list that only shrinks to its entries,
/// which fill their width so that the whole entry takes the press, would
/// be drawn one pixel wide. In the default font this width holds each
/// name, and each note but the longest, on one line.
pub(super) const SOURCE_MENU_WIDTH: f32 = 280.0;
/// The size of the line under the label of an item of `Alerts`.
const ITEM_LINE_TEXT: u16 = 12;
/// The rows of the group `Add a place` with a field: their padding, the
/// same as any row of a card, and the room between the field and its
/// button.
pub(super) const FIELD_ROW_PADDING: [f32; 2] = [SPACE_XS, SPACE_S];
pub(super) const FIELD_GAP: f32 = SPACE_XXS;
/// The attribution and the messages of `Add a place`: the sides of a row,
/// so that their text starts where the fields do, and no room above, since
/// the row over them is already padded.
pub(super) const MESSAGE_PADDING: [f32; 4] = [0.0, SPACE_S, SPACE_XS, SPACE_S];

/// The settings page: the frame of `page_frame` with the title
/// `Settings`, then its groups in order. Every change on the page applies
/// at once; there is nothing to save.
///
/// This page draws none of the alert cards of the forecast page, so that
/// `My places` always comes first: a card here would push the settings
/// down, and stay there while the user works through them. The popup keeps
/// the state of the cards meanwhile, so that `Back` shows them as the user
/// left them.
pub(super) fn settings_page(shown: SettingsView) -> Element<'static, Message> {
    page_frame(fl!("settings-title"), settings_body(shown))
}

/// The body of the settings page, as it scrolls under the top row: a title
/// and a card for each group, in the order of the page.
pub(super) fn settings_body(
    shown: SettingsView,
) -> widget::Column<'static, Message, cosmic::Theme> {
    let mut body = widget::column::with_capacity(2 * shown.groups.len());
    for (index, title) in shown.groups.iter().copied().enumerate() {
        body = body
            .push(
                widget::container(bare_text(
                    page::group_title(title),
                    GROUP_TITLE_SIZE,
                    cosmic::font::bold(),
                ))
                .padding(if index == 0 {
                    FIRST_GROUP_TITLE_PADDING
                } else {
                    GROUP_TITLE_PADDING
                }),
            )
            .push(padded_card(group_rows(title, &shown)));
    }
    body
}

/// The size of the word `Back`, libcosmic's size of a button's text.
const BACK_TEXT: u16 = 14;
/// The size of a text of the settings page that sets no size of its own:
/// libcosmic's body size, drawn on the measured line of `line_for` so that
/// a font with a taller line does not crowd it.
const BODY_TEXT: u16 = 14;
/// The room around the content of `Back`, libcosmic's own for a button,
/// set here so that the height of the top row can count it.
const BACK_PADDING: f32 = 5.0;

/// The height of the top row of the page titled `title`: 40 px, or the
/// `Back` button or the title on its measured line when one is taller, so
/// that a font with a taller line moves the divider down instead of
/// cutting the row's text.
pub(super) fn top_row_height(title: &str) -> f32 {
    let back =
        line_for(&fl!("popup-back"), BACK_TEXT, cosmic::font::default()) + 2.0 * BACK_PADDING;
    let title = line_for(title, TITLE_SIZE, cosmic::font::bold());
    top_row_for(back.max(title))
}

/// The height of a top row whose tallest part is `content` tall: 40 px,
/// or that part's height when it is taller.
pub(super) fn top_row_for(content: f32) -> f32 {
    TOP_ROW.max(content)
}

/// The frame of the settings and the About page: a top row with the way
/// back and the title over a divider, then `body`, which scrolls inside
/// the popup's most height, as on the forecast page.
///
/// That height is measured from the forecast page in the theme's font, and
/// the popup lays its page out within it. The body comes last, so it takes
/// the room that the top row and the divider leave of it and scrolls when
/// it needs more.
pub(super) fn page_frame(
    title: String,
    body: widget::Column<'static, Message, cosmic::Theme>,
) -> Element<'static, Message> {
    let back = widget::button::custom(
        widget::row::with_capacity(2)
            .push(glyph(glyphs::GO_PREVIOUS, BACK_GLYPH, on_background))
            .push(text_at(fl!("popup-back"), BACK_TEXT))
            .spacing(BACK_GLYPH_GAP)
            .align_y(Alignment::Center),
    )
    .padding(BACK_PADDING)
    .class(buttons::BACK.style())
    .on_press(Message::Show(Page::Forecast));
    let top_row = top_row_height(&title);
    let top = widget::row::with_capacity(2)
        .push(back)
        .push(text_in(title, TITLE_SIZE, cosmic::font::bold()))
        .spacing(TOP_ROW_GAP)
        .height(Length::Fixed(top_row))
        .align_y(Alignment::Center);
    let divider = widget::container(widget::space::vertical().height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .class(theme::Container::custom(divider_style));

    let body = widget::container(
        widget::scrollable(body.width(Length::Fill))
            .spacing(SCROLLBAR_GAP)
            .height(Length::Shrink)
            .width(Length::Fill),
    );

    widget::column::with_capacity(3)
        .push(top)
        .push(divider)
        .push(body)
        .spacing(TOP_GAP)
        .into()
}

/// The rows of the group `title`, each with its padding in the group's
/// card: the padding of a row for every item, and less room above the
/// note under the items of `Units and formats`.
pub(super) fn group_rows(
    title: &str,
    shown: &SettingsView,
) -> Vec<(Element<'static, Message>, Padding)> {
    let rows = |items: Vec<Element<'static, Message>>| {
        items
            .into_iter()
            .map(|item| (item, Padding::from(ROW_PADDING)))
            .collect::<Vec<_>>()
    };
    match title {
        "My places" => rows(place_rows(shown)),
        // Each part of the group carries its own padding.
        "Add a place" => vec![(add_place(shown), Padding::ZERO)],
        "Units and formats" => {
            let mut items = rows(vec![
                choice_item(
                    fl!("settings-units"),
                    &shown.unit,
                    &page::UNIT_SETTINGS,
                    Message::Unit,
                ),
                choice_item(
                    fl!("settings-clock"),
                    &shown.clock,
                    &page::CLOCK_SETTINGS,
                    Message::Clock,
                ),
                choice_item(
                    fl!("settings-decimal-mark"),
                    &shown.decimal_mark,
                    &page::DECIMAL_MARK_SETTINGS,
                    Message::DecimalMark,
                ),
            ]);
            items.push((small_text(fl!("settings-system-line")), NOTE_PADDING.into()));
            items
        }
        "Refresh" => rows(vec![refresh_item(shown)]),
        "Alerts" => rows(vec![
            alerts_switch(&shown.alerts_switch),
            alert_mark_item(shown),
            alert_icon_item(&shown.alert_icon),
        ]),
        page::DEFAULTS => rows(vec![restore_row(&shown.restore)]),
        _ => Vec::new(),
    }
}

/// The room between the texts of the row of `Defaults` and its button,
/// and between `Cancel` and `Restore`; then between the title of the row
/// and the line under it, and between the question and its buttons.
pub(super) const RESTORE_GAP: f32 = SPACE_XXS;
pub(super) const RESTORE_LINE_GAP: f32 = SPACE_XXXS;
pub(super) const RESTORE_QUESTION_GAP: f32 = SPACE_XS;
/// The size of the texts of the row of `Defaults`, and of the line under
/// its title.
const RESTORE_TEXT: u16 = 14;
const RESTORE_SUB_SIZE: u16 = 12;

/// The one row of `Defaults` in its state: the title and its line beside
/// `Restore…`; the question over `Cancel` and `Restore` at the right; or
/// the line that says the defaults are back.
fn restore_row(shown: &page::RestoreRow) -> Element<'static, Message> {
    let card_text = |text: String| {
        bare_text(text, RESTORE_TEXT, cosmic::font::default()).class(theme::Text::Custom(|theme| {
            text::Style {
                color: Some(on_card(theme)),
                ..Default::default()
            }
        }))
    };
    match shown.state {
        page::Restore::Row => {
            let lines = widget::column::with_capacity(2)
                .push(card_text(fl!("settings-restore-title")))
                .push(
                    bare_text(
                        fl!("settings-restore-subtitle"),
                        RESTORE_SUB_SIZE,
                        cosmic::font::default(),
                    )
                    .class(theme::Text::Custom(card_muted_text)),
                )
                .spacing(RESTORE_LINE_GAP)
                .width(Length::Fill);
            widget::row::with_capacity(2)
                .push(lines)
                .push(
                    buttons::RESTORE_ASK
                        .text_button(fl!("settings-restore-button"))
                        .on_press(Message::RestoreAsked),
                )
                .spacing(RESTORE_GAP)
                .align_y(Alignment::Center)
                .into()
        }
        page::Restore::Question => {
            let answers = widget::row::with_capacity(3)
                .push(widget::space::horizontal().width(Length::Fill))
                .push(
                    buttons::CANCEL
                        .text_button(fl!("settings-restore-cancel"))
                        .on_press(Message::RestoreCancelled),
                )
                .push(
                    buttons::RESTORE
                        .text_button(fl!("settings-restore-confirm"))
                        .on_press(Message::Restore),
                )
                .spacing(RESTORE_GAP);
            widget::column::with_capacity(2)
                .push(card_text(fl!("settings-restore-question")).width(Length::Fill))
                .push(answers)
                .spacing(RESTORE_QUESTION_GAP)
                .into()
        }
        page::Restore::Done => card_text(fl!("settings-restore-done")).into(),
    }
}

/// A card of rows, each padded by `padding` (top and bottom, then the
/// sides), with a divider between two rows.
pub(super) fn list_card(
    rows: Vec<Element<'static, Message>>,
    padding: [f32; 2],
) -> Element<'static, Message> {
    padded_card(
        rows.into_iter()
            .map(|row| (row, Padding::from(padding)))
            .collect(),
    )
}

/// A card of rows, each with its own padding, with a divider between two
/// rows.
pub(super) fn padded_card(
    rows: Vec<(Element<'static, Message>, Padding)>,
) -> Element<'static, Message> {
    let mut column = widget::column::with_capacity(2 * rows.len());
    for (index, (row, padding)) in rows.into_iter().enumerate() {
        if index > 0 {
            column = column.push(
                widget::container(widget::space::vertical().height(Length::Fixed(1.0)))
                    .width(Length::Fill)
                    .height(Length::Fixed(1.0))
                    .class(theme::Container::custom(card_divider_style)),
            );
        }
        column = column.push(widget::container(row).padding(padding).width(Length::Fill));
    }
    widget::container(column)
        .width(Length::Fill)
        .class(theme::Container::custom(group_style))
        .into()
}

/// The style of a group's card: libcosmic's primary container of the
/// theme, as the cards of the forecast page, with a larger radius.
fn group_style(theme: &cosmic::Theme) -> container::Style {
    let mut style = theme::Container::primary(theme.cosmic(), theme.transparent);
    style.border = Border {
        radius: GROUP_RADIUS.into(),
        ..Default::default()
    };
    style
}

/// A small text in the muted style.
fn small_text(text: impl Into<String>) -> Element<'static, Message> {
    bare_text(text, SMALL_TEXT, cosmic::font::default())
        .class(theme::Text::Custom(card_muted_text))
        .into()
}

/// The rows of My places, or the one line of an empty list.
fn place_rows(shown: &SettingsView) -> Vec<Element<'static, Message>> {
    if let Some(note) = shown.places_note {
        return vec![
            text_at(page::in_language(note), BODY_TEXT)
                .class(theme::Text::Custom(card_muted_text))
                .into(),
        ];
    }
    shown
        .places
        .iter()
        .zip(&shown.sources)
        .enumerate()
        .map(|(index, (row, source))| place_row(index, row, source))
        .collect()
}

/// One row of My places: the round mark, the title over its second line
/// and its source list, and the delete button. A press on the row makes
/// its place current; a press on the source list opens it instead.
///
/// The title sets the card's text colour itself: the row is a button of
/// libcosmic's transparent style, which hands the texts inside it a colour
/// with no opacity, so a title that took the button's colour would not
/// show at all.
fn place_row(index: usize, row: &Row, source: &page::SourceList) -> Element<'static, Message> {
    let lines = widget::column::with_capacity(3)
        .push(
            text_in(row.title.clone(), BODY_TEXT, cosmic::font::semibold()).class(
                theme::Text::Custom(|theme| text::Style {
                    color: Some(on_card(theme)),
                    ..Default::default()
                }),
            ),
        )
        .push(
            bare_text(
                row.subtitle.clone(),
                PLACE_SUB_SIZE,
                cosmic::font::default(),
            )
            .class(theme::Text::Custom(card_muted_text)),
        )
        .push(widget::container(source_list(index, source)).padding(Padding::ZERO.top(SOURCE_GAP)))
        .width(Length::Fill);
    let delete = widget::button::custom(
        widget::container(glyph(glyphs::DELETE, DELETE_GLYPH, card_muted))
            .center_x(Length::Fixed(DELETE_BUTTON))
            .center_y(Length::Fixed(DELETE_BUTTON)),
    )
    .padding(0)
    .class(buttons::DELETE_PLACE.style())
    .on_press(Message::RemovePlace(index));
    let content = widget::row::with_capacity(3)
        .push(mark(row.current))
        .push(lines)
        .push(delete)
        .spacing(PLACE_GAP)
        .align_y(Alignment::Center);
    widget::button::custom(content)
        .padding(0)
        .width(Length::Fill)
        .class(theme::Button::Transparent)
        .on_press(Message::ChoosePlace(index))
        .into()
}

/// The round mark of a row: a ring in the muted style, or for the current
/// place a ring in the accent colour with a dot of the same colour inside
/// it, apart from the ring by a gap of 2 px in the card's colour.
fn mark(current: bool) -> Element<'static, Message> {
    let inner = MARK - 2.0 * (MARK_RING + 2.0);
    let dot = widget::container(widget::space::vertical().height(Length::Fixed(inner)))
        .width(Length::Fixed(inner))
        .height(Length::Fixed(inner))
        .class(theme::Container::custom(move |theme| container::Style {
            background: current.then(|| Background::Color(theme.cosmic().accent_color().into())),
            border: Border {
                radius: (inner / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        }));
    widget::container(dot)
        .center_x(Length::Fixed(MARK))
        .center_y(Length::Fixed(MARK))
        .class(theme::Container::custom(move |theme| container::Style {
            border: Border {
                color: if current {
                    theme.cosmic().accent_color().into()
                } else {
                    card_muted(theme)
                },
                width: MARK_RING,
                radius: (MARK / 2.0).into(),
            },
            ..Default::default()
        }))
        .into()
}

/// The source list of the row at `index`: a small button that shows the
/// source, with its muted part and a chevron, and, while this row's list is
/// the one open, the list of choices under it.
///
/// The toolkit's own drop-down shows one line for each entry and cannot
/// show an entry that is listed but cannot be pressed, so the open list is
/// a popover that holds one button for each choice.
pub(super) fn source_list(index: usize, list: &page::SourceList) -> Element<'static, Message> {
    let mut label = widget::row::with_capacity(3).push(
        bare_text(list.closed.clone(), SOURCE_TEXT, cosmic::font::default()).class(
            theme::Text::Custom(|theme| text::Style {
                color: Some(on_card(theme)),
                ..Default::default()
            }),
        ),
    );
    if !list.closed_muted.is_empty() {
        label = label.push(
            bare_text(
                list.closed_muted.clone(),
                SOURCE_TEXT,
                cosmic::font::default(),
            )
            .class(theme::Text::Custom(card_muted_text)),
        );
    }
    let closed = widget::button::custom(
        widget::row::with_capacity(2)
            .push(label)
            .push(glyph(glyphs::CHEVRON_DOWN, SOURCE_TEXT, on_card))
            .spacing(SOURCE_CHEVRON_GAP)
            .align_y(Alignment::Center),
    )
    .padding(SOURCE_PADDING)
    .class(theme::Button::Custom {
        active: Box::new(|_, theme| source_button_style(theme)),
        disabled: Box::new(source_button_style),
        hovered: Box::new(|_, theme| source_button_style(theme)),
        pressed: Box::new(|_, theme| source_button_style(theme)),
    })
    .on_press(Message::SourcePressed(index));
    let mut popover = widget::popover(closed).position(widget::popover::Position::Bottom);
    if list.open {
        popover = popover
            .popup(source_menu(index, &list.entries))
            .on_close(Message::SourceClosed);
    }
    popover.into()
}

/// The style of the closed source list: the component colour of the card
/// under the text, with rounded corners.
fn source_button_style(theme: &cosmic::Theme) -> widget::button::Style {
    let primary = theme.cosmic().primary(theme.transparent);
    let text: Color = primary.on.into();
    widget::button::Style {
        background: Some(Background::Color(primary.component.base.into())),
        border_radius: SOURCE_RADIUS.into(),
        text_color: Some(text),
        icon_color: Some(text),
        ..widget::button::Style::new()
    }
}

/// The message that a press on `entry` of the source list of the row at
/// `index` sends: none for an entry that cannot serve the place, which is
/// drawn disabled, takes no hover and leaves the list open when pressed.
pub(super) fn entry_press(index: usize, entry: &page::SourceEntry) -> Option<Message> {
    entry
        .enabled
        .then_some(Message::SetSource(index, entry.source))
}

/// The open source list of the row at `index`: one button for each choice,
/// its name over its note, with a divider between two, on a card with a
/// border. The place's own source has the soft accent fill and its name in
/// semibold.
///
/// The list takes every press inside it, so that a press on a greyed entry
/// is not seen as a press outside the list, which would close it.
pub(super) fn source_menu(
    index: usize,
    entries: &[page::SourceEntry],
) -> Element<'static, Message> {
    let mut column = widget::column::with_capacity(2 * entries.len());
    for (position, entry) in entries.iter().enumerate() {
        if position > 0 {
            column = column.push(
                widget::container(widget::space::vertical().height(Length::Fixed(1.0)))
                    .width(Length::Fill)
                    .height(Length::Fixed(1.0))
                    .class(theme::Container::custom(card_divider_style)),
            );
        }
        let (name_style, note_style): (TextStyle, TextStyle) = if entry.enabled {
            (card_text, card_muted_text)
        } else {
            (greyed_text, greyed_muted_text)
        };
        let name_font = if entry.chosen {
            cosmic::font::semibold()
        } else {
            cosmic::font::default()
        };
        let name = bare_text(choice_name_shown(entry.source), SOURCE_TEXT, name_font)
            .class(theme::Text::Custom(name_style));
        let note = bare_text(
            entry.note.clone(),
            SOURCE_NOTE_TEXT,
            cosmic::font::default(),
        )
        .class(theme::Text::Custom(note_style));
        let chosen = entry.chosen;
        column = column.push(
            widget::button::custom(widget::column::with_capacity(2).push(name).push(note))
                .padding(SOURCE_ENTRY_PADDING)
                .width(Length::Fill)
                .class(theme::Button::Custom {
                    active: Box::new(move |_, theme| entry_style(theme, chosen, false)),
                    disabled: Box::new(move |theme| entry_style(theme, chosen, false)),
                    hovered: Box::new(move |_, theme| entry_style(theme, chosen, true)),
                    pressed: Box::new(move |_, theme| entry_style(theme, chosen, true)),
                })
                .on_press_maybe(entry_press(index, entry)),
        );
    }
    let menu = widget::container(column)
        .width(Length::Fixed(source_menu_width(entries)))
        .class(theme::Container::custom(source_menu_style));
    cosmic::iced::widget::mouse_area(menu).into()
}

/// The width of the open source list of `entries`, measured in the theme's
/// font: the widest name, in semibold for the place's own source, with the
/// side padding of an entry. A font that draws the names wider than the
/// default one widens the list, so that no name has to wrap.
pub(super) fn source_menu_width(entries: &[page::SourceEntry]) -> f32 {
    let widest = entries
        .iter()
        .map(|entry| {
            let font = if entry.chosen {
                cosmic::font::semibold()
            } else {
                cosmic::font::default()
            };
            text_width(&choice_name_shown(entry.source), SOURCE_TEXT, font)
        })
        .fold(0.0, f32::max);
    // The content of a settings card in the popup at its least width, so
    // that the list never reaches past the card it opens from, whatever
    // width the popup takes.
    let room = POPUP_WIDTH - 2.0 * POPUP_PADDING - 2.0 * ROW_PADDING[1];
    source_menu_width_for(widest, room)
}

/// The width of an open source list whose widest name is `widest_name`
/// wide, in a card whose content is `room` wide: that name with the side
/// padding of an entry, never less than `SOURCE_MENU_WIDTH` and never more
/// than `room`, where a longer name wraps instead.
pub(super) fn source_menu_width_for(widest_name: f32, room: f32) -> f32 {
    (widest_name + 2.0 * SOURCE_ENTRY_PADDING[1])
        .max(SOURCE_MENU_WIDTH)
        .min(room)
}

/// A function that gives the style of a text from the theme.
type TextStyle = fn(&cosmic::Theme) -> text::Style;

/// The card's own text colour.
fn card_text(theme: &cosmic::Theme) -> text::Style {
    text::Style {
        color: Some(on_card(theme)),
        ..Default::default()
    }
}

/// The name and the note of an entry that cannot be chosen: their usual
/// colours at a lower opacity, which reads as unavailable in both themes.
fn greyed_text(theme: &cosmic::Theme) -> text::Style {
    let colour = on_card(theme);
    text::Style {
        color: Some(Color {
            a: colour.a * GREYED_ALPHA,
            ..colour
        }),
        ..Default::default()
    }
}

fn greyed_muted_text(theme: &cosmic::Theme) -> text::Style {
    let colour = card_muted(theme);
    text::Style {
        color: Some(Color {
            a: colour.a * GREYED_ALPHA,
            ..colour
        }),
        ..Default::default()
    }
}

/// The style of an entry of the open source list: the soft accent fill for
/// the place's own source and under the pointer, else none.
fn entry_style(theme: &cosmic::Theme, chosen: bool, hovered: bool) -> widget::button::Style {
    let mut style = result_style(theme, chosen || hovered);
    style.border_radius = 0.0.into();
    style
}

/// The card of the open source list: the card colour, a thin border in the
/// colour of the dividers, and rounded corners.
fn source_menu_style(theme: &cosmic::Theme) -> container::Style {
    let primary = theme.cosmic().primary(theme.transparent);
    container::Style {
        background: Some(Background::Color(primary.base.into())),
        border: Border {
            color: primary.divider.into(),
            width: 1.0,
            radius: SOURCE_MENU_RADIUS.into(),
        },
        ..Default::default()
    }
}

/// An item of `Alerts`: its label over a line in the muted style, and its
/// control at the right. A greyed item has its label muted too.
fn alerts_item(
    label: String,
    line: String,
    greyed: bool,
    control: Element<'static, Message>,
) -> Element<'static, Message> {
    let title = text_at(label, BODY_TEXT);
    let title = if greyed {
        title.class(theme::Text::Custom(card_muted_text))
    } else {
        title
    };
    let texts = widget::column::with_capacity(2)
        .push(title)
        .push(
            bare_text(line, ITEM_LINE_TEXT, cosmic::font::default())
                .class(theme::Text::Custom(card_muted_text)),
        )
        .width(Length::Fill);
    widget::settings::item_row(vec![texts.into(), control]).into()
}

/// The switch that lets US places keep the US alerts with another
/// forecast, with the line that says what its state does. It is always
/// there and always enabled, so that it can be set before the place it is
/// for is added.
fn alerts_switch(switch: &page::AlertsSwitch) -> Element<'static, Message> {
    alerts_item(
        fl!("settings-switch-label"),
        switch.line.clone(),
        false,
        widget::toggler(switch.on)
            .on_toggle(Message::AlertsWithOtherSources)
            .into(),
    )
}

/// The item `Alert mark on the panel` with the line that names the places
/// it serves. With no listed place that has alerts it is greyed: its value
/// is still shown, muted, but nothing opens the list.
fn alert_mark_item(shown: &SettingsView) -> Element<'static, Message> {
    let item = &shown.alert_mark_item;
    let choice = &shown.alert_mark;
    let control: Element<'static, Message> = if item.enabled {
        widget::dropdown(choice.entries.clone(), Some(choice.shown), |index| {
            Message::AlertMark(page::ALERT_MARKS[index])
        })
        .into()
    } else {
        let value = choice.entries[choice.shown].clone();
        widget::button::custom(
            widget::row::with_capacity(2)
                .push(text_at(value, BODY_TEXT).class(theme::Text::Custom(card_muted_text)))
                .push(glyph(glyphs::CHEVRON_DOWN, SOURCE_TEXT, card_muted))
                .spacing(SOURCE_CHEVRON_GAP)
                .align_y(Alignment::Center),
        )
        .class(theme::Button::Transparent)
        .into()
    };
    alerts_item(
        fl!("settings-alert-mark"),
        item.line.clone(),
        !item.enabled,
        control,
    )
}

/// The size of the picture of each choice of the alert icon, the room
/// between its radio, picture and text, between its two choices and under
/// its label, and the opacity of the item while it is not available.
pub(super) const ALERT_PICTURE: f32 = 32.0;
pub(super) const ALERT_ICON_GAP: f32 = SPACE_XXS;
const UNAVAILABLE_ALPHA: f32 = 0.5;

/// The bytes of the two pictures of the alert icon, in the order of the
/// choices: the large "!" and the badged weather icon, ringed in `ring`.
/// They are made as the panel makes its frames, so each choice shows what
/// the panel would blink with it.
pub(super) fn alert_icon_pictures(pictures: page::AlertPictures, ring: &str) -> [Vec<u8>; 2] {
    let level = pictures.colour();
    [
        crate::icons::large_mark(level).to_vec(),
        super::badged_bytes(pictures.file, level, ring),
    ]
}

/// The muted text colour at half its opacity, for an item that is shown
/// but cannot be used.
fn unavailable_text(theme: &cosmic::Theme) -> text::Style {
    let colour = card_muted(theme);
    text::Style {
        color: Some(Color {
            a: colour.a * UNAVAILABLE_ALPHA,
            ..colour
        }),
        ..Default::default()
    }
}

/// The side of the round mark of a choice, and of the dot that marks the
/// selected one: the sizes of libcosmic's radio button.
pub(super) const RADIO_SIZE: f32 = 16.0;
pub(super) const RADIO_DOT: f32 = 6.0;

/// `colour` at half its opacity while `greyed`, else as it is.
pub(super) fn faded(colour: Color, greyed: bool) -> Color {
    if greyed {
        Color {
            a: colour.a * UNAVAILABLE_ALPHA,
            ..colour
        }
    } else {
        colour
    }
}

/// The colours of libcosmic's radio button, selected or not, as `theme`
/// draws it at rest.
pub(super) fn radio_colours(theme: &cosmic::Theme, selected: bool) -> radio::Style {
    <cosmic::Theme as radio::Catalog>::style(
        theme,
        &(),
        radio::Status::Active {
            is_selected: selected,
        },
    )
}

/// The round mark of a choice: a ring, filled in the accent colour with a
/// dot in its middle when `selected`, in the colours of libcosmic's radio
/// button and at half opacity while `greyed`. The applet draws it itself
/// because the toolkit's radio has no look for a choice that cannot be
/// used: on a greyed item it would stay at full colour and still light up
/// under the pointer, and so look as if it worked.
fn radio_mark(selected: bool, greyed: bool) -> Element<'static, Message> {
    let dot = widget::container(widget::Space::new())
        .width(Length::Fixed(RADIO_DOT))
        .height(Length::Fixed(RADIO_DOT))
        .class(theme::Container::custom(move |theme| container::Style {
            background: selected
                .then(|| Background::Color(faded(radio_colours(theme, true).dot_color, greyed))),
            border: Border {
                radius: (RADIO_DOT / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        }));
    widget::container(dot)
        .width(Length::Fixed(RADIO_SIZE))
        .height(Length::Fixed(RADIO_SIZE))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .class(theme::Container::custom(move |theme| {
            let colours = radio_colours(theme, selected);
            let fill = match colours.background {
                Background::Color(colour) => Background::Color(faded(colour, greyed)),
                other => other,
            };
            container::Style {
                background: Some(fill),
                border: Border {
                    radius: (RADIO_SIZE / 2.0).into(),
                    width: colours.border_width,
                    color: faded(colours.border_color, greyed),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// The style of a choice of the alert icon: no fill and no border of its
/// own, so that only its round mark, picture and text show, and the text
/// in the colour of the card's texts.
fn choice_style(theme: &cosmic::Theme) -> widget::button::Style {
    let text = on_card(theme);
    widget::button::Style {
        text_color: Some(text),
        icon_color: Some(text),
        ..widget::button::Style::new()
    }
}

/// The item `Alert icon`: its label over the two choices, one on each
/// line so that no translated text shares a line with the other choice.
/// Each choice is one button that holds its round mark, its picture and
/// its text, so a press on the picture chooses as one on the mark does,
/// and Space chooses the focused one as Enter does. A screen reader gets
/// each choice under its text, and the line under the choices, which says
/// why the item cannot be used, as the description of both. While the
/// item is not available it is greyed, and its choices take no press.
pub(super) fn alert_icon_item(item: &page::AlertIconItem) -> Element<'static, Message> {
    let greyed = !item.available;
    let styled = |words: widget::Text<'static, cosmic::Theme>| {
        if greyed {
            words.class(theme::Text::Custom(unavailable_text))
        } else {
            words
        }
    };
    let ring = super::ring_colour(&cosmic::theme::active());
    let pictures = alert_icon_pictures(item.pictures, &ring);
    let mut choices = widget::column::with_capacity(2).spacing(ALERT_ICON_GAP);
    for (index, ((value, entry), bytes)) in page::ALERT_ICONS
        .iter()
        .zip(&item.entries)
        .zip(pictures)
        .enumerate()
    {
        let picture = widget::svg(widget::svg::Handle::from_memory(bytes))
            .width(Length::Fixed(ALERT_PICTURE))
            .height(Length::Fixed(ALERT_PICTURE))
            .opacity(if greyed { UNAVAILABLE_ALPHA } else { 1.0 });
        let label = widget::row::with_capacity(3)
            .push(radio_mark(index == item.shown, greyed))
            .push(picture)
            .push(styled(text_at(entry.clone(), BODY_TEXT)).width(Length::Fill))
            .spacing(ALERT_ICON_GAP)
            .align_y(Alignment::Center);
        let mut choice = widget::button::custom(label)
            .padding(0)
            .width(Length::Fill)
            .class(theme::Button::Custom {
                active: Box::new(|_, theme| choice_style(theme)),
                disabled: Box::new(choice_style),
                hovered: Box::new(|_, theme| choice_style(theme)),
                pressed: Box::new(|_, theme| choice_style(theme)),
            })
            .name(entry.clone())
            .on_press_maybe(item.available.then_some(Message::AlertIcon(*value)));
        if let Some(line) = &item.line {
            choice = choice.description(line.clone());
        }
        choices = choices.push(buttons::space_presses(choice));
    }
    let mut column = widget::column::with_capacity(3)
        .push(styled(text_at(fl!("settings-alert-icon"), BODY_TEXT)))
        .push(choices)
        .spacing(ALERT_ICON_GAP)
        .width(Length::Fill);
    if let Some(line) = &item.line {
        column = column.push(
            bare_text(line.clone(), ITEM_LINE_TEXT, cosmic::font::default())
                .class(theme::Text::Custom(card_muted_text)),
        );
    }
    column.into()
}

/// The group `Add a place`: the search with its message or its results
/// and the attribution, then the coordinates with their message, and last,
/// under a divider, the source that added places start at.
pub(super) fn add_place(shown: &SettingsView) -> Element<'static, Message> {
    let padded = |part: Element<'static, Message>, padding: Padding| {
        widget::container(part).padding(padding).width(Length::Fill)
    };
    let mut column = widget::column::with_capacity(6);
    let search = widget::row::with_capacity(2)
        .push(
            widget::text_input(
                fl!("settings-search-placeholder"),
                shown.search_field.clone(),
            )
            .leading_icon(glyph(glyphs::SEARCH, FIELD_GLYPH, card_muted))
            .style(field_style())
            .on_input(Message::SearchInput)
            .on_submit(|_| Message::Search)
            .width(Length::Fill),
        )
        .push(
            buttons::SEARCH
                .text_button(fl!("settings-search"))
                .font_size(BUTTON_TEXT)
                .font_weight(BUTTON_WEIGHT)
                .on_press(Message::Search),
        )
        .spacing(FIELD_GAP)
        .align_y(Alignment::Center);
    column = column.push(padded(search.into(), FIELD_ROW_PADDING.into()));
    if let Some(message) = &shown.search_message {
        column = column.push(padded(
            text_at(page::in_language(message), BODY_TEXT).into(),
            MESSAGE_PADDING.into(),
        ));
    }
    if !shown.results.is_empty() {
        let mut results = widget::column::with_capacity(shown.results.len());
        for (index, (label, place)) in shown.results.iter().enumerate() {
            results = results.push(result_button(index, label, place));
        }
        column = column.push(padded(results.into(), RESULTS_PADDING.into()));
    }
    column = column.push(padded(
        small_text(shown.attribution.clone()),
        MESSAGE_PADDING.into(),
    ));
    let coordinates = widget::row::with_capacity(2)
        .push(
            widget::text_input(
                fl!("settings-coords-placeholder"),
                shown.coordinates_field.clone(),
            )
            .style(field_style())
            .on_input(Message::CoordinatesInput)
            .on_submit(|_| Message::AddCoordinates)
            .width(Length::Fill),
        )
        .push(
            buttons::ADD
                .text_button(fl!("settings-add"))
                .font_size(BUTTON_TEXT)
                .font_weight(BUTTON_WEIGHT)
                .on_press(Message::AddCoordinates),
        )
        .spacing(FIELD_GAP)
        .align_y(Alignment::Center);
    column = column.push(padded(coordinates.into(), FIELD_ROW_PADDING.into()));
    if let Some(message) = shown.coordinates_message {
        column = column.push(padded(
            text_at(page::in_language(message), BODY_TEXT).into(),
            MESSAGE_PADDING.into(),
        ));
    }
    column = column.push(
        widget::container(widget::space::vertical().height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .class(theme::Container::custom(card_divider_style)),
    );
    let choices = crate::provider::SOURCE_CHOICES;
    let list = widget::dropdown(
        shown.new_place_source.entries.clone(),
        Some(shown.new_place_source.shown),
        move |index| Message::NewPlaceSource(choices[index]),
    );
    column = column.push(padded(
        widget::settings::item(fl!("settings-new-places-use"), list).into(),
        ROW_PADDING.into(),
    ));
    column.into()
}

/// The look of the search and the coordinates field: rounded fully, in
/// the component colour of the card they sit on, with no border until the
/// field has the keyboard and then a thin one in the accent colour. The
/// toolkit's own field has a small radius, a pale background and a border
/// that is always there, which reads as a different control from the
/// rest of the page.
fn field_style() -> theme::TextInput {
    theme::TextInput::Custom {
        active: Box::new(|theme| field_appearance(theme, false)),
        error: Box::new(|theme| field_appearance(theme, false)),
        hovered: Box::new(|theme| field_appearance(theme, false)),
        focused: Box::new(|theme| field_appearance(theme, true)),
        disabled: Box::new(|theme| field_appearance(theme, false)),
    }
}

/// The look of a field, with the keyboard or without. The colours of the
/// text, the placeholder and the selection stay the toolkit's.
pub(super) fn field_appearance(theme: &cosmic::Theme, focused: bool) -> text_input::Appearance {
    let plain = <cosmic::Theme as text_input::StyleSheet>::active(theme, &Default::default());
    let colours = theme.cosmic();
    text_input::Appearance {
        background: Background::Color(colours.primary(theme.transparent).component.base.into()),
        border_radius: colours.corner_radii.radius_xl.into(),
        border_offset: None,
        border_width: if focused { FIELD_BORDER } else { 0.0 },
        border_color: if focused {
            colours.accent_color().into()
        } else {
            Color::TRANSPARENT
        },
        ..plain
    }
}

/// A result of the search: a row of the whole width with the glyph
/// `list-add`, its label in bold and its coordinates, which adds the place
/// when pressed. The glyph takes the colour of the result's text, which is
/// the card's.
pub(super) fn result_button(index: usize, label: &str, place: &str) -> Element<'static, Message> {
    let content = widget::row::with_capacity(3)
        .push(glyph(glyphs::LIST_ADD, BACK_GLYPH, on_card))
        .push(text_in(label, BODY_TEXT, cosmic::font::bold()))
        .push(
            text_at(place.replacen(',', ", ", 1), BODY_TEXT)
                .class(theme::Text::Custom(card_muted_text)),
        )
        .spacing(RESULT_GAP)
        .align_y(Alignment::Center);
    widget::button::custom(content)
        .padding(RESULT_PADDING)
        .width(Length::Fill)
        .class(theme::Button::Custom {
            active: Box::new(|_, theme| result_style(theme, false)),
            disabled: Box::new(|theme| result_style(theme, false)),
            hovered: Box::new(|_, theme| result_style(theme, true)),
            pressed: Box::new(|_, theme| result_style(theme, true)),
        })
        .on_press(Message::Choose(index))
        .into()
}

/// The style of a result: the soft accent colour under the pointer, and
/// the text in the colour of the card's texts.
fn result_style(theme: &cosmic::Theme, hovered: bool) -> widget::button::Style {
    let colours = theme.cosmic();
    let text: Color = colours.primary(theme.transparent).on.into();
    let alpha = if colours.is_dark {
        RESULT_HOVER_DARK
    } else {
        RESULT_HOVER_LIGHT
    };
    widget::button::Style {
        background: hovered.then(|| {
            let accent: Color = colours.accent_color().into();
            Background::Color(Color { a: alpha, ..accent })
        }),
        border_radius: RESULT_RADIUS.into(),
        text_color: Some(text),
        icon_color: Some(text),
        ..widget::button::Style::new()
    }
}

/// One setting as a labelled drop-down list, whose entry at an index sends
/// the message of the value at the same index.
fn choice_item<T: Copy + Send + Sync + 'static>(
    label: String,
    choice: &page::Choice,
    values: &'static [T],
    message: fn(T) -> Message,
) -> Element<'static, Message> {
    let list = widget::dropdown(choice.entries.clone(), Some(choice.shown), move |index| {
        message(values[index])
    });
    widget::settings::item(label, list).into()
}

/// The item `Refresh every`: the list of refresh intervals, with the one
/// in use chosen.
fn refresh_item(shown: &SettingsView) -> Element<'static, Message> {
    let minutes = shown.refresh_choices.clone();
    let texts: Vec<String> = minutes.iter().map(|m| page::minutes_text(*m)).collect();
    let chosen = minutes.iter().position(|m| *m == shown.refresh_shown);
    let list = widget::dropdown(texts, chosen, move |index| {
        Message::RefreshMinutes(minutes[index])
    });
    widget::settings::item(fl!("settings-refresh-every"), list).into()
}
