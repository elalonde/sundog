//! The forecast page of the popup as it is drawn, with the card styles and
//! the glyphs that the other pages share.
//!
//! The forecast page has a header with the place and at most one warning
//! line, a body of cards that scrolls, and a menu at the bottom with the
//! entries that show the other two pages. The header and the menu stay in
//! view however long the body is. The colours come from the COSMIC theme,
//! so the popup follows a dark or a light theme and the user's accent and
//! corners. The only fixed colours are those of the weather icons, the
//! blue of a chance of precipitation and the cold and warm ends of a day's
//! bar, which keep their meaning in every theme.

use std::rc::Rc;
use std::sync::LazyLock;

use cosmic::iced::widget::text::{LineHeight, Span, Wrapping};
use cosmic::iced::widget::{container, rich_text, scrollable, span, svg, text};
use cosmic::iced::{Alignment, Background, Border, Color, Length};
use cosmic::widget;
use cosmic::{Element, theme};

use cosmic::iced::gradient::Linear;
use cosmic::iced::{Degrees, Gradient};

use cosmic::cosmic_theme::Spacing;

use super::body_scroll;
use super::buttons;
use super::spacing::{SPACE_S, SPACE_XS, SPACE_XXS, SPACE_XXXS};
use super::{
    MarkNote, Message, POPUP_PADDING, alerts, card_muted, card_muted_text, card_text, coloured,
    file_icon,
};
use crate::hour_text::HourText;
use crate::icons::glyphs;
use crate::popup::{
    self, Bar, CurrentView, DailyText, DayView, ForecastView, Header, HourView, Page, Tile,
    Unsupported,
};
use crate::window::POPUP_WIDTH;

/// The padding of the header, above and below, and at the sides. The sides
/// match a card's padding, so that the header's text starts where the text
/// inside a card starts.
pub(super) const HEADER_PADDING: [f32; 2] = [SPACE_XXXS, SPACE_S];
pub(super) const PLACE_SIZE: u16 = 17;
pub(super) const WARNING_SIZE: u16 = 12;
/// The room between the place name and the mark of a place that gets no
/// alerts, at its right.
pub(super) const MARK_GAP: f32 = SPACE_XXS;
/// The gap between the content of a scrolling body and its bar. libcosmic
/// draws the bar over the content by default, and the cards, buttons and
/// values at the right edge of a page ran under it. With a gap the bar
/// stands in a strip of its own: while the body scrolls, its content is
/// narrower by the bar's width and the gap, and a body that fits keeps the
/// whole width.
pub(super) const SCROLLBAR_GAP: f32 = SPACE_XXXS;
/// The room between two cards of the body, and above the first card, under
/// the header.
pub(super) const CARD_SPACING: f32 = SPACE_XS;
/// The padding inside a card.
pub(super) const CARD_PADDING: f32 = SPACE_S;
/// The width of a card's border, which is seen only under the pointer on
/// a card that takes a press. Every card has it, so that a card keeps its
/// size when the border shows.
pub(super) const CARD_BORDER: f32 = 1.0;
pub(super) const HERO_ICON: u16 = 76;
/// The room between the large icon and the temperature.
pub(super) const HERO_GAP: f32 = SPACE_S;
pub(super) const TEMPERATURE_SIZE: u16 = 46;
/// The line of the temperature, as tall as its size. Digits, the degree
/// sign and the unit reach neither above the size nor under the baseline,
/// so the glyphs stay inside the line, and the condition under it starts
/// right below them.
pub(super) const TEMPERATURE_LINE: f32 = 1.0;
pub(super) const CONDITION_SIZE: u16 = 15;
/// The size of today's high and low at the right end of the hero row.
pub(super) const RANGE_SIZE: u16 = 13;
/// How far today's high and low sit below the top of the hero row.
pub(super) const RANGE_ABOVE: f32 = SPACE_XXXS;
/// The room between the hero row and the tiles.
pub(super) const GRID_ABOVE: f32 = SPACE_XS;
/// The tiles are in rows of three, the same room apart both ways.
pub(super) const TILE_COLUMNS: usize = 3;
pub(super) const TILE_GAP: f32 = SPACE_XXS;
/// The padding inside a tile, above and below, and at the sides.
pub(super) const TILE_PADDING: [f32; 2] = [SPACE_XXS, SPACE_XS];
pub(super) const TILE_LABEL_SIZE: u16 = 11;
pub(super) const TILE_GLYPH: u16 = 13;
/// The room between a tile's glyph and its label.
pub(super) const TILE_GLYPH_GAP: f32 = SPACE_XXXS;
pub(super) const TILE_VALUE_SIZE: u16 = 15;
pub(super) const TILE_SUB_SIZE: u16 = 11;
/// The room between the tiles and the line that says where the values
/// come from.
pub(super) const SOURCE_ABOVE: f32 = SPACE_XXS;
pub(super) const SOURCE_SIZE: u16 = 11;
/// The heading line of a card: its title, the room under it, and at its
/// right end the text of its button with a chevron after it.
pub(super) const HEADING_SIZE: u16 = 12;
pub(super) const HEADING_BELOW: f32 = SPACE_XXS;
pub(super) const HEADING_CHEVRON: u16 = 13;
/// The chevron sits 2 px after its text. This sets the glyph against the
/// word it belongs to, like a letter, so it is not a step of the spacing
/// scale.
pub(super) const HEADING_CHEVRON_GAP: f32 = 2.0;
/// The size of the note that stands in for the hours or the days when the
/// forecast has none left, the base size of the page's texts.
pub(super) const NOTE_SIZE: u16 = 14;
/// The width of the line along the left edge of the first hour of a day,
/// a mark like a border and not a room between items.
pub(super) const DAY_MARK_LINE: f32 = 1.0;
/// One column of the strip: its least width, the room between two columns,
/// and the sizes of its time, icon and temperature. The least width is a
/// size, not a step of the spacing scale: it holds the icon with 12 px at
/// each side. A column is wider when a text it can show, in the font that
/// draws it, needs more room than that with 8 px at each side.
pub(super) const HOUR_COLUMN: f32 = 52.0;
pub(super) const HOUR_GAP: f32 = SPACE_XXS;
pub(super) const HOUR_TIME_SIZE: u16 = 12;
pub(super) const HOUR_ICON: u16 = 28;
/// The room above and under the icon of an hour.
pub(super) const HOUR_ICON_MARGIN: f32 = SPACE_XXXS;
pub(super) const HOUR_TEMPERATURE_SIZE: u16 = 14;
/// The size of a chance of precipitation, in the strip and the row of the
/// days, and its colour, which is the same in a dark and a light theme.
pub(super) const CHANCE_SIZE: u16 = 11;
pub(super) const CHANCE_COLOUR: Color = Color::from_rgb8(0x3D, 0x8D, 0xF5);
/// The row of the days: the room between two columns, and the sizes of the
/// day's name, its icon, its high and its low, with the room between the
/// high and the low.
pub(super) const DAY_GAP: f32 = SPACE_XXS;
pub(super) const DAY_NAME_SIZE: u16 = 12;
pub(super) const DAY_ICON: u16 = 42;
pub(super) const HIGH_SIZE: u16 = 15;
pub(super) const LOW_SIZE: u16 = 13;
pub(super) const HIGH_LOW_GAP: f32 = SPACE_XXXS;
/// The room above and under the icon of a day, which keeps the icon clear
/// of the day's name and of the high and the low.
pub(super) const DAY_ICON_MARGIN: f32 = SPACE_XXXS;
/// The room between a day's icon and the tooltip with its condition under
/// it.
pub(super) const DAY_TOOLTIP_GAP: f32 = SPACE_XXXS;
/// The side of a day's icon where its tooltip shows: under the icon, as
/// far from it as `DAY_TOOLTIP_GAP` says.
pub(super) const DAY_TOOLTIP_POSITION: widget::tooltip::Position =
    widget::tooltip::Position::Bottom;
/// The side of an hour's column where its tooltip shows, and the room
/// between them: above the column, as far from it as a day's tooltip is
/// from its icon.
pub(super) const HOUR_TOOLTIP_POSITION: widget::tooltip::Position = widget::tooltip::Position::Top;
pub(super) const HOUR_TOOLTIP_GAP: f32 = DAY_TOOLTIP_GAP;
/// The size of a tooltip's words: the toolkit's own text size, which the
/// tooltips of a day, an hour and the mark have always been drawn at.
pub(super) const TOOLTIP_TEXT: u16 = 14;
/// The track of a day's bar: the room above it, its height and corner
/// radius, and how far it stays from each side of its column.
pub(super) const BAR_ABOVE: f32 = SPACE_XXS;
pub(super) const BAR_HEIGHT: f32 = 4.0;
pub(super) const BAR_RADIUS: f32 = 2.0;
pub(super) const BAR_INSET: f32 = SPACE_XXS;
/// The room between the track and the chance under it.
pub(super) const BAR_BELOW: f32 = SPACE_XXXS;
/// The two ends of the bar's gradient, from the cold end at the left to
/// the warm end at the right.
pub(super) const BAR_COLD: Color = Color::from_rgb8(0x6F, 0xB8, 0xFF);
pub(super) const BAR_WARM: Color = Color::from_rgb8(0xFF, 0xC2, 0x3A);
/// The parts a track is divided into to place a bar. A part is a little
/// under a tenth of a pixel of a column, finer than a screen can show.
const BAR_PARTS: f64 = 1000.0;
/// The text part under the row of the days, with a day pressed: the room
/// between the row and the divider, the room between the divider and the
/// first period, the room between two periods, and the size of their
/// names and texts.
pub(super) const TEXT_PART_ABOVE: f32 = SPACE_XS;
pub(super) const TEXT_PART_BELOW: f32 = SPACE_XS;
pub(super) const PERIOD_GAP: f32 = SPACE_XXS;
pub(super) const PERIOD_SIZE: u16 = 13;
/// The point that ties the text part to the pressed day: the side of its
/// square, which is turned by 45° so that a corner points up at the
/// column, and the width of the line along its two upper sides.
pub(super) const POINT_SIDE: f32 = 10.0;
pub(super) const POINT_LINE: f32 = 1.0;
/// The pressed day's column, and the selected hour's: the radius of its
/// corners, and the alpha of its fill of the accent colour on a dark and
/// on a light theme.
const PRESSED_RADIUS: f32 = 10.0;
const PRESSED_FILL_DARK: f32 = 0.16;
const PRESSED_FILL_LIGHT: f32 = 0.10;
/// The card of the selected hour under the hours card: the size of its
/// title, the room between the title and the text, and the size of the
/// text.
pub(super) const HOUR_TITLE_SIZE: u16 = 15;
pub(super) const HOUR_TITLE_BELOW: f32 = SPACE_XXXS;
pub(super) const HOUR_TEXT_SIZE: u16 = 13;
/// The point on the top edge of that card, under the selected column: the
/// side of its square, which is turned by 45°, and the room that the
/// column's middle must keep from each end of the strip's view for the
/// point to be drawn, so that it never points past the end of the card.
pub(super) const HOUR_POINT_SIDE: f32 = 12.0;
pub(super) const HOUR_POINT_ROOM: f32 = SPACE_XXS;
/// The room between the body and the divider over the menu, and between
/// the divider and the row of the menu's buttons.
pub(super) const MENU_ABOVE: f32 = SPACE_XS;
pub(super) const MENU_BELOW_DIVIDER: f32 = SPACE_XS;
/// The thickness of every divider of the popup.
pub(super) const DIVIDER: f32 = 1.0;
/// The room between the two buttons of the menu.
pub(super) const MENU_GAP: f32 = SPACE_XXS;
/// The text size and line height of a menu button's label: those of
/// libcosmic's text buttons, so that the menu matches the other buttons of
/// the desktop.
pub(super) const MENU_TEXT: u16 = 14;
pub(super) const MENU_LINE: f32 = 20.0;
pub(super) const MENU_GLYPH: u16 = 16;
/// The room between a menu button's glyph and its label.
pub(super) const MENU_GLYPH_GAP: f32 = SPACE_XXS;
/// The number of columns in the row of the days.
pub(super) const ROW_DAYS: usize = 5;

/// One part of the forecast page's body, in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BodyPart {
    /// The block of alert cards, which has no heading of its own.
    Alerts,
    /// The one card of a page with no forecast, which says why.
    Message,
    /// The card of the current conditions.
    Conditions,
    /// The card of the hours ahead, or of the pressed day's hours.
    Hours,
    /// The card of the days ahead.
    Days,
}

/// The parts of the body in the order they are drawn. The alert block
/// comes first, before the forecast or the card in its place, so that a
/// warning is the first thing read and never needs a scroll to be found.
pub(super) fn body_parts(shown: &ForecastView) -> Vec<BodyPart> {
    let mut parts = Vec::with_capacity(4);
    if shown.alerts.shown {
        parts.push(BodyPart::Alerts);
    }
    if shown.message.is_some() {
        parts.push(BodyPart::Message);
    }
    // The hours sit between the conditions at now and the days ahead, so
    // that the page reads from the nearest time to the farthest.
    if shown.current.is_some() {
        parts.push(BodyPart::Conditions);
        parts.push(BodyPart::Hours);
        parts.push(BodyPart::Days);
    }
    parts
}

/// The order of the body as one log line, such as `Alerts (1 active),
/// message`. The sway check reads it, since it cannot look into the popup.
pub(super) fn body_line(shown: &ForecastView) -> String {
    body_parts(shown)
        .into_iter()
        .map(|part| match part {
            BodyPart::Alerts => format!("Alerts ({} active)", shown.alerts.cards.len()),
            BodyPart::Message => "message".to_owned(),
            BodyPart::Conditions => "conditions".to_owned(),
            BodyPart::Hours => "hours".to_owned(),
            BodyPart::Days => "days".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The forecast page: the header, the body of cards and the menu. `note`
/// is the note under the mark of a place that gets no alerts,
/// `hours_offset` how far the strip of the hours stands scrolled, which
/// places the point of the selected hour's card, and `cap` the most height
/// of the popup, from [`popup_cap`], past which the body scrolls.
pub(super) fn forecast_page_with(
    shown: ForecastView,
    note: MarkNote,
    hours_offset: f32,
    cap: f32,
) -> Element<'static, Message> {
    forecast_page_in(shown, note, hours_offset, cap, Wrapping::Word)
}

/// The forecast page of [`forecast_page_with`], with the place name laid
/// out by `place`: wrapped within the width, or on one line.
fn forecast_page_in(
    shown: ForecastView,
    note: MarkNote,
    hours_offset: f32,
    cap: f32,
    place: Wrapping,
) -> Element<'static, Message> {
    let parts = body_parts(&shown);
    let mut body = widget::column::with_capacity(parts.len()).spacing(CARD_SPACING);
    // `body_parts` names the message and the conditions only when the view
    // has them, so neither is ever left out here.
    for part in parts {
        body = body.push_maybe(match part {
            BodyPart::Alerts => Some(alerts::alert_block(&shown.alerts)),
            BodyPart::Message => shown.message.clone().map(message_card),
            BodyPart::Conditions => shown.current.as_ref().map(conditions_card),
            BodyPart::Hours => Some(hours_with_text(&shown, hours_offset)),
            BodyPart::Days => Some(days_card(&shown)),
        });
    }
    // The menu's buttons take their height from the theme in use, as every
    // libcosmic button does, so the room left for the body is worked out
    // from the same spacing.
    let spacing = cosmic::theme::spacing();
    let menu = if shown.menu {
        menu(&spacing)
    } else {
        widget::space::vertical().height(0).into()
    };
    // The first card keeps the same room under the header as every card
    // has under the one before it.
    let body = widget::container(body).padding([CARD_SPACING, 0.0, 0.0, 0.0]);
    // The popup takes the width of this page, so the mark's note may grow
    // up to the content of that width.
    let room = popup_width(&shown) - 2.0 * POPUP_PADDING;
    forecast_layout(
        header_with(
            &shown.header,
            shown.alerts.unsupported.as_ref(),
            note,
            place,
            room,
        ),
        body.into(),
        menu,
        menu_height(&spacing),
        cap,
    )
}

/// The words that stand in for the warning line under the place when the
/// page shows none, so that the popup's most height leaves room for one.
/// Any short sentence does: the line takes the height of one line of the
/// warning's size in the theme's font.
const WARNING_STAND_IN: &str = "Out of date, updated 3 hours ago";

/// The most height of the popup in the theme's font, for the forecast page
/// `plain` laid out `width` wide with the popup's padding.
///
/// `plain` is the page in view with no day pressed and no hour selected.
/// The most height is 816 px, or the height of that page when it is
/// taller, as a font with taller lines draws it. The page is laid out with
/// no alert card, since a page with alerts is meant to stop at the most
/// height and scroll; with the warning line under the place, shown or not,
/// so that a failed round does not make the page scroll; and with the
/// place name on one line, so that a long name scrolls the body as it does
/// in the default font instead of growing the popup. With no forecast the
/// most height is 816 px.
pub(super) fn popup_cap(plain: &ForecastView, width: f32) -> f32 {
    use cosmic::iced::advanced::graphics::text::{Version, font_system};
    use std::cell::RefCell;

    type Key = (ForecastView, u32, cosmic::font::Font, u32, Version);
    thread_local! {
        static LAST: RefCell<Option<(Key, f32)>> = const { RefCell::new(None) };
    }

    if plain.current.is_none() {
        return crate::window::popup_cap(None);
    }
    // Each view of the popup asks for the most height, and laying the page
    // out each time would make every redraw slow; the page changes with
    // the forecast, the width, the font, the theme's spacing and the fonts
    // installed only. The font system's version stands for the fonts
    // installed, so that a font loaded later lays the page out again.
    let menu = menu_height(&cosmic::theme::spacing());
    let fonts = font_system()
        .read()
        .expect("the font system is usable")
        .version();
    let key = (
        plain.clone(),
        width.to_bits(),
        cosmic::font::default(),
        menu.to_bits(),
        fonts,
    );
    if let Some(found) = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(kept, _)| *kept == key)
            .map(|(_, cap)| *cap)
    }) {
        return found;
    }
    let cap = crate::window::popup_cap(Some(plain_page_height(plain, width)));
    LAST.with_borrow_mut(|last| *last = Some((key, cap)));
    cap
}

/// The height of the forecast page `plain` with the popup's padding, laid
/// out `width` wide with no limit to its height, as [`popup_cap`] counts
/// it.
fn plain_page_height(plain: &ForecastView, width: f32) -> f32 {
    let mut page = plain.clone();
    page.alerts.shown = false;
    page.header
        .warning
        .get_or_insert_with(|| WARNING_STAND_IN.to_owned());
    let page = forecast_page_in(page, MarkNote::START, 0.0, f32::INFINITY, Wrapping::None);
    framed_page(page, width).node.size().height
}

/// The default text size of the renderer that measures the popup, the one
/// that libcosmic gives the renderer that draws it. Every text of the
/// popup sets its own size.
const RENDERER_TEXT: cosmic::iced::Pixels = cosmic::iced::Pixels(14.0);

/// The renderer that measures the popup, built with the theme's font as
/// libcosmic builds the one that draws it.
pub(super) fn measuring_renderer() -> cosmic::Renderer {
    cosmic::Renderer::new(cosmic::font::default(), RENDERER_TEXT)
}

/// A page laid out as the popup's window lays it out: inside the popup's
/// padding, at a fixed width and with no limit to its height. It keeps the
/// widget tree and the renderer of that layout, so that the page can also
/// be drawn.
pub(super) struct FramedPage<'a> {
    pub(super) frame: Element<'a, Message>,
    pub(super) tree: cosmic::iced::core::widget::Tree,
    pub(super) renderer: cosmic::Renderer,
    pub(super) node: cosmic::iced::core::layout::Node,
}

/// `page` laid out as a [`FramedPage`] `width` wide.
pub(super) fn framed_page(page: Element<'_, Message>, width: f32) -> FramedPage<'_> {
    use cosmic::iced::core::widget::Tree;
    use cosmic::iced::core::{Size, layout::Limits};

    let mut frame: Element<'_, Message> = widget::container(page)
        .padding(POPUP_PADDING)
        .width(Length::Fixed(width))
        .into();
    let mut tree = Tree::new(frame.as_widget());
    let renderer = measuring_renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let node = frame.as_widget_mut().layout(&mut tree, &renderer, &limits);
    FramedPage {
        frame,
        tree,
        renderer,
        node,
    }
}

/// Puts the header, the body and the menu of the forecast page one above
/// the other, so that the menu stays in view however long the body is and
/// however many lines the header's texts wrap to.
///
/// The header and the body share the popup's most height, `cap`, less its
/// padding and the menu, which is `menu_height` tall. Within that, the
/// header is laid out
/// first at its full height, and the body scrolls in the room that is
/// left. A room worked out beforehand from the count of header lines would
/// be too large when a long place name or warning wraps, and the body
/// would then push the menu out of the popup. A short body leaves the
/// popup as tall as its content.
pub(super) fn forecast_layout<'a>(
    header: Element<'a, Message>,
    body: Element<'a, Message>,
    menu: Element<'a, Message>,
    menu_height: f32,
    cap: f32,
) -> Element<'a, Message> {
    // The body reports where the user leaves it, so that it can be put back
    // there when the page is built anew on its return from another page.
    let body = widget::scrollable(body)
        .id(body_scroll::BODY.clone())
        .on_scroll(|viewport| Message::BodyScrolled(viewport.absolute_offset().y))
        .spacing(SCROLLBAR_GAP)
        .height(Length::Shrink)
        .width(Length::Fill);
    let above_menu = widget::container(widget::column::with_capacity(2).push(header).push(body))
        .max_height(cap - 2.0 * POPUP_PADDING - menu_height);
    widget::column::with_capacity(2)
        .push(above_menu)
        .push(menu)
        .into()
}

/// The header: the place line, and the warning line when there is one.
///
/// For a place that gets alerts from no provider, `unsupported` holds the
/// mark that says so, which stands at the right end of the place line,
/// centred on it; the place name keeps the rest of the width and wraps in
/// it. Without the mark such a place would look like one whose provider
/// has no active alert, and the user would read that as all clear. The
/// warning line stays under both, across the whole width. `note` is the
/// mark's note, `wrapping` how the place name is laid out: wrapped as the
/// page draws it, or on one line as the popup's most height counts it, and
/// `room` the width of the popup's content, which the note never passes.
fn header_with(
    shown: &Header,
    unsupported: Option<&Unsupported>,
    note: MarkNote,
    wrapping: Wrapping,
    room: f32,
) -> Element<'static, Message> {
    let place = text_in(shown.place.clone(), PLACE_SIZE, cosmic::font::bold())
        .wrapping(wrapping)
        .width(Length::Fill);
    let place_line: Element<'static, Message> = match unsupported {
        Some(mark) => widget::row::with_capacity(2)
            .push(place)
            .push(alerts::no_alerts_mark(mark, note, room))
            .spacing(MARK_GAP)
            .align_y(Alignment::Center)
            .into(),
        None => place.into(),
    };
    let mut column = widget::column::with_capacity(2).push(place_line);
    if let Some(warning) = &shown.warning {
        column = column.push(
            text_at(warning.clone(), WARNING_SIZE)
                .class(theme::Text::Custom(warning_text))
                .width(Length::Fill),
        );
    }
    widget::container(column)
        .padding(HEADER_PADDING)
        .width(Length::Fill)
        .into()
}

/// A card of the body around `content`. A card that the view finds again
/// by its box, to scroll to it or to place something over it, carries
/// `id`.
fn card(content: Element<'static, Message>, id: Option<widget::Id>) -> Element<'static, Message> {
    let card = widget::container(content)
        .padding(CARD_PADDING)
        .width(Length::Fill)
        .class(theme::Container::custom(|theme| card_style(theme, false)));
    match id {
        Some(id) => card.id(id).into(),
        None => card.into(),
    }
}

/// The style of a card: libcosmic's primary container of the theme, with
/// its background, its text colour and its small corner radius, which
/// follows the user's choice of round or square corners. A card that takes
/// a press shows a border in the container's divider colour while the
/// pointer is over it (`hovered`).
pub(super) fn card_style(theme: &cosmic::Theme, hovered: bool) -> container::Style {
    let colours = theme.cosmic();
    let mut style = theme::Container::primary(colours, theme.transparent);
    let primary = colours.primary(theme.transparent);
    style.border = Border {
        color: if hovered {
            primary.divider.into()
        } else {
            Color::TRANSPARENT
        },
        width: CARD_BORDER,
        radius: colours.corner_radii.radius_s.into(),
    };
    style
}

/// The style of a tile, and of the track of a day's bar: the component
/// colour of the card it is on, with the card's corner radius.
pub(super) fn tile_style(theme: &cosmic::Theme) -> container::Style {
    let colours = theme.cosmic();
    container::Style {
        background: Some(Background::Color(
            colours.primary(theme.transparent).component.base.into(),
        )),
        border: Border {
            radius: colours.corner_radii.radius_s.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The warning line in the theme's warning colour.
pub(super) fn warning_text(theme: &cosmic::Theme) -> text::Style {
    coloured(theme.cosmic().warning_color().into())
}

/// The text of a heading button in the theme's accent colour.
pub(super) fn accent_text(theme: &cosmic::Theme) -> text::Style {
    coloured(accent(theme))
}

pub(super) fn accent(theme: &cosmic::Theme) -> Color {
    theme.cosmic().accent_color().into()
}

/// The icon of a glyph's bytes, drawn as a symbolic icon: its strokes take
/// the colour of the style it is given, never the colour in the file.
pub(super) fn glyph_handle(bytes: &'static [u8]) -> widget::icon::Handle {
    widget::icon::from_svg_bytes(bytes).symbolic(true)
}

/// The glyph `bytes` at `size` in the colour that `colour` gives in the
/// theme. Every page draws its glyphs through this function, or through
/// `buttons::glyph` inside a button, and both make the icon from
/// `glyph_handle`, so that none of them can be drawn other than as a
/// symbolic icon.
pub(super) fn glyph(
    bytes: &'static [u8],
    size: u16,
    colour: impl Fn(&cosmic::Theme) -> Color + 'static,
) -> Element<'static, Message> {
    widget::icon(glyph_handle(bytes))
        .size(size)
        .class(theme::Svg::Custom(Rc::new(move |theme| svg::Style {
            color: Some(colour(theme)),
        })))
        .into()
}

/// The glyph of the view state's name `name`.
fn named_glyph(
    name: &str,
    size: u16,
    colour: fn(&cosmic::Theme) -> Color,
) -> Element<'static, Message> {
    glyph(glyph_bytes(name), size, colour)
}

/// The bytes of the built-in glyph `name`. Every name that the views give
/// is a constant of the code, so an unknown one is a mistake there: a
/// debug build stops at it, which fails every test that draws it, and a
/// release build draws an empty image rather than panic in the panel.
pub(super) fn glyph_bytes(name: &str) -> &'static [u8] {
    let bytes = glyphs::bytes(name);
    debug_assert!(bytes.is_some(), "no built-in glyph is named {name}");
    bytes.unwrap_or_default()
}

/// The heading line of a card: its title in capitals in the muted style,
/// and at its right end `end` when the card has something there, such as
/// `Back to now` over the hours of a pressed day.
pub(super) fn heading_line(
    title: &str,
    end: Option<Element<'static, Message>>,
) -> Element<'static, Message> {
    let mut row = widget::row::with_capacity(3)
        .push(
            text_in(title.to_uppercase(), HEADING_SIZE, cosmic::font::bold())
                .class(theme::Text::Custom(card_muted_text)),
        )
        .push(widget::space::horizontal())
        .align_y(Alignment::Center);
    if let Some(end) = end {
        row = row.push(end);
    }
    widget::container(row)
        .padding([0.0, 0.0, HEADING_BELOW, 0.0])
        .width(Length::Fill)
        .into()
}

/// The one card of a page with no forecast: the text that says why. It
/// takes no press.
fn message_card(message: String) -> Element<'static, Message> {
    card(text_at(message, NOTE_SIZE).width(Length::Fill).into(), None)
}

/// A divider of [`DIVIDER`] px across the width it is given, in `style`.
/// Every divider of the popup is this one line: those inside a card take
/// [`card_divider_style`], the ones under the top row of a page and over
/// the menu take [`divider_style`], and the one over the full statement of
/// an alert takes the colour of the alert's border.
pub(super) fn divider(
    style: impl Fn(&cosmic::Theme) -> container::Style + 'static,
) -> Element<'static, Message> {
    widget::container(widget::space::vertical().height(Length::Fixed(DIVIDER)))
        .width(Length::Fill)
        .height(Length::Fixed(DIVIDER))
        .class(theme::Container::custom(style))
        .into()
}

/// The style of a divider across a card.
pub(super) fn card_divider_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(
            theme.cosmic().primary(theme.transparent).divider.into(),
        )),
        ..Default::default()
    }
}

/// The least line of a text on the body line: the line that libcosmic's
/// body preset sets for its 14 px text.
pub(super) const BODY_LINE: f32 = 21.0;
/// The largest text size that is drawn on the body line.
pub(super) const BODY_TEXT_LARGEST: u16 = 15;
/// The line of a larger text as a multiple of its size, libcosmic's own.
pub(super) const LARGE_LINE: f32 = 1.3;
/// The tallest own line of a font, as a multiple of the size, that the
/// line of a larger text holds without crowding: the ratio of the body
/// line to the largest body text.
pub(super) const LARGE_LINE_ROOM: f32 = 1.4;

/// The height of the line that `text` at `size` in `font` is drawn on.
///
/// The user chooses the font in COSMIC, and a font with a taller line than
/// the default one would have its lines crowded, or its glyphs cut, on a
/// line sized for the default. So a text up to 15 px gets the body line of
/// 21 px or the own line of its font when that is taller, and a larger
/// text gets libcosmic's 1.3 times its size, or the own line of its font
/// when that is taller than 1.4 times the size. The own line is taken from
/// the faces that actually draw the glyphs, since a font that lacks a
/// character or a weight has it drawn by another face, which may be
/// taller. The one height holds for every line of the text, so that a
/// wrapped text keeps even lines.
pub(super) fn line_for(text: &str, size: u16, font: cosmic::font::Font) -> f32 {
    let pixels = f32::from(size);
    let own = tallest_own_line(text, pixels, font);
    if size <= BODY_TEXT_LARGEST {
        own.max(BODY_LINE)
    } else {
        large_line(own, pixels)
    }
}

/// The height of the line of a text that the toolkit draws on its own line
/// of 1.3 times the size, whatever the size: `text` at `size` in `font`.
///
/// Such texts, mostly small titles, notes and tooltips, were laid out with
/// that line in the default font, and the body line of 21 px under them
/// would make them and their pages taller. So they keep it, as a text above
/// 15 px does, unless a face that draws them has an own line taller than
/// 1.4 times the size; then they take that own line, so that a taller font
/// is not crowded.
pub(super) fn bare_line_for(text: &str, size: u16, font: cosmic::font::Font) -> f32 {
    let pixels = f32::from(size);
    large_line(tallest_own_line(text, pixels, font), pixels)
}

/// libcosmic's line of 1.3 times `size`, or `own` when that own line of the
/// faces is taller than 1.4 times the size.
fn large_line(own: f32, size: f32) -> f32 {
    if own > size * LARGE_LINE_ROOM {
        own
    } else {
        size * LARGE_LINE
    }
}

/// The tallest own line at `size`, the ascent, the descent and the line
/// gap of the face scaled to the size, of the faces that the font system
/// picks to draw `text` in `font`. An empty text draws no glyph, so a
/// space stands in for it, which gives the line of the font's own face, as
/// a text of plain words has.
pub(super) fn tallest_own_line(text: &str, size: f32, font: cosmic::font::Font) -> f32 {
    let text = if text.is_empty() { " " } else { text };
    remembered(Measure::OwnLine, text, size, font, || {
        own_line_measured(text, size, font)
    })
}

/// The tallest own line of the faces that draw `text`, measured anew.
fn own_line_measured(text: &str, size: f32, font: cosmic::font::Font) -> f32 {
    laid_out(text, size, font, |buffer, fonts| {
        let mut faces = Vec::new();
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                if !faces.contains(&(glyph.font_id, glyph.font_weight)) {
                    faces.push((glyph.font_id, glyph.font_weight));
                }
            }
        }
        faces
            .into_iter()
            .filter_map(|(id, weight)| fonts.get_font(id, weight))
            .map(|face| {
                let metrics = face.metrics();
                let height = metrics.ascent - metrics.descent + metrics.leading;
                height / f32::from(metrics.units_per_em) * size
            })
            .fold(0.0, f32::max)
    })
}

/// The width of `text` at `size` in `font`, a weight of the theme's font,
/// with no wrap: the widest of its lines as the font system lays them out
/// with the faces that draw its glyphs, as the toolkit measures a text.
pub(super) fn text_width(text: &str, size: u16, font: cosmic::font::Font) -> f32 {
    let size = f32::from(size);
    remembered(Measure::Width, text, size, font, || {
        laid_out(text, size, font, |buffer, _| {
            buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0.0, f32::max)
        })
    })
}

/// What a remembered measure of a text is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Measure {
    OwnLine,
    Width,
}

/// The most measures that one thread keeps before it forgets them all, so
/// that texts that change with the time, such as the hours of the strip,
/// do not grow the store without end.
const MEASURES_KEPT: usize = 4096;

/// The measure `what` of `text` at `size` in `font`, from the measures
/// taken before when there is one, else from `measure`, which is kept.
///
/// Every view of the popup measures its texts to size its lines and boxes,
/// and a layout through the shared font system for each of them made
/// opening the popup or its settings slow enough to be felt. A measure
/// depends only on the text, the size, the font and the fonts installed,
/// so it is kept under those, with the font system's version standing for
/// the fonts installed: a font loaded later starts new measures.
fn remembered(
    what: Measure,
    text: &str,
    size: f32,
    font: cosmic::font::Font,
    measure: impl FnOnce() -> f32,
) -> f32 {
    use cosmic::iced::advanced::graphics::text::{Version, font_system};
    use std::cell::RefCell;
    use std::collections::HashMap;

    type Key = (Measure, String, u32, cosmic::font::Font, Version);
    thread_local! {
        static MEASURES: RefCell<HashMap<Key, f32>> = RefCell::new(HashMap::new());
    }

    let version = font_system()
        .read()
        .expect("the font system is usable")
        .version();
    let key = (what, text.to_owned(), size.to_bits(), font, version);
    if let Some(found) = MEASURES.with_borrow(|measures| measures.get(&key).copied()) {
        return found;
    }
    let found = measure();
    MEASURES.with_borrow_mut(|measures| {
        if measures.len() >= MEASURES_KEPT {
            measures.clear();
        }
        measures.insert(key, found);
    });
    found
}

/// Lays out `text` at `size` in `font` on lines of no width limit, with the
/// shaping that the toolkit gives a text, and gives the laid-out buffer and
/// the font system to `read`.
fn laid_out<T>(
    text: &str,
    size: f32,
    font: cosmic::font::Font,
    read: impl FnOnce(
        &cosmic::iced::advanced::graphics::text::cosmic_text::Buffer,
        &mut cosmic::iced::advanced::graphics::text::cosmic_text::FontSystem,
    ) -> T,
) -> T {
    use cosmic::iced::advanced::graphics::text::{
        cosmic_text, font_system, to_attributes, to_shaping,
    };

    let mut system = font_system().write().expect("the font system is usable");
    let fonts = system.raw();
    let mut buffer = cosmic_text::Buffer::new(fonts, cosmic_text::Metrics::new(size, size));
    buffer.set_size(None, None);
    buffer.set_text(
        text,
        &to_attributes(font),
        to_shaping(cosmic::iced::core::text::Shaping::default(), text),
        None,
    );
    buffer.shape_until_scroll(fonts, false);
    read(&buffer, fonts)
}

/// The widest of `texts`, each at its size in its weight of the theme's
/// font; 0 for no text.
fn widest<'a>(texts: impl IntoIterator<Item = (&'a str, u16, cosmic::font::Font)>) -> f32 {
    texts
        .into_iter()
        .map(|(text, size, font)| text_width(text, size, font))
        .fold(0.0, f32::max)
}

/// The width of the popup for a column of the row of the days that needs
/// `day_column` and a menu button that needs `menu_button`: 480 px, or
/// more when either row would not fit in it.
///
/// Neither row can wrap: the five days stand side by side in columns of
/// one width inside the card and the page, and the two menu buttons, of
/// one width too, inside the page. A font that draws these texts wider
/// than the default font therefore widens the popup instead of making the
/// texts of two days touch or cutting a label.
pub(super) fn popup_width_for(day_column: f32, menu_button: f32) -> f32 {
    let columns = ROW_DAYS as f32;
    let days =
        columns * day_column + (columns - 1.0) * DAY_GAP + 2.0 * CARD_PADDING + 2.0 * POPUP_PADDING;
    let menu = 2.0 * menu_button + MENU_GAP + 2.0 * POPUP_PADDING;
    POPUP_WIDTH.max(days).max(menu)
}

/// The width of an hour column whose widest text is `widest` wide: that
/// text with 8 px at each side, and never less than `HOUR_COLUMN`.
pub(super) fn hour_column_for(widest: f32) -> f32 {
    (widest + 2.0 * SPACE_XXS).max(HOUR_COLUMN)
}

/// The width of the popup for the forecast page `shown`, measured in the
/// theme's font: the widest text of a day's column, and the widest menu
/// button with its glyph and its padding from the theme in use. The other
/// pages take the same width, so that the popup keeps its width from page
/// to page.
pub(super) fn popup_width(shown: &ForecastView) -> f32 {
    popup_width_for(day_column_width(shown), menu_button_width())
}

/// The width of a column of the row of days of `shown`: the widest text
/// of a day's column, measured in the theme's font.
pub(super) fn day_column_width(shown: &ForecastView) -> f32 {
    shown
        .daily
        .iter()
        .map(|day| {
            let [name, high, low, chance] = day_texts(day);
            let high_low = high.width() + HIGH_LOW_GAP + low.width();
            name.width().max(chance.width()).max(high_low)
        })
        .fold(0.0, f32::max)
}

/// A text of a day's column with the size and the font it is drawn in.
pub(super) struct DayText {
    pub(super) text: String,
    pub(super) size: u16,
    pub(super) font: cosmic::font::Font,
}

impl DayText {
    /// The width of the text on one line, measured in the theme's font.
    fn width(&self) -> f32 {
        text_width(&self.text, self.size, self.font)
    }

    /// The text as the column draws it, on the line of [`line_for`].
    fn drawn(self) -> cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer> {
        text_in(self.text, self.size, self.font)
    }
}

/// The four texts of a day's column: the day's name, the high, the low and
/// the chance, which is empty on a day with none. The column draws them,
/// and the width of the column and the check of the translations measure
/// them, from this one list, so that a size or a font changed here reaches
/// all three.
pub(super) fn day_texts(day: &DayView) -> [DayText; 4] {
    let bold = cosmic::font::bold();
    [
        DayText {
            text: day.day.clone(),
            size: DAY_NAME_SIZE,
            font: bold,
        },
        DayText {
            text: day.high.clone(),
            size: HIGH_SIZE,
            font: bold,
        },
        DayText {
            text: day.low.clone(),
            size: LOW_SIZE,
            font: cosmic::font::default(),
        },
        DayText {
            text: day.precipitation.clone().unwrap_or_default(),
            size: CHANCE_SIZE,
            font: cosmic::font::semibold(),
        },
    ]
}

/// The labels of the menu's buttons, in the language in use, each drawn
/// at `MENU_TEXT` in the theme's regular font.
pub(super) fn menu_labels() -> Vec<String> {
    popup::MENU
        .iter()
        .map(|(_, _, page)| popup::menu_label(*page))
        .collect()
}

/// The width of a menu button: the glyph, its gap and the widest label,
/// with the side padding of the theme in use.
pub(super) fn menu_button_width() -> f32 {
    let side = f32::from(cosmic::theme::spacing().space_s);
    let labels = menu_labels();
    let label = widest(
        labels
            .iter()
            .map(|label| (label.as_str(), MENU_TEXT, cosmic::font::default())),
    );
    f32::from(MENU_GLYPH) + MENU_GLYPH_GAP + label + 2.0 * side
}

/// The width of every hour column of the strip of `shown`, measured in
/// the theme's font: the widest of each time, `Now` and weekday that a
/// column can show on the page's clock, in the regular weight and in the
/// bold of a marked column, and of the temperatures and chances of every
/// column of the strip, scrolled into view or not. So the width changes
/// with the forecast or the clock, and never with a scroll of the strip.
pub(super) fn hour_column_width(shown: &ForecastView) -> f32 {
    let times = popup::strip_times(shown.clock);
    let time_texts = times.iter().flat_map(|time| {
        [cosmic::font::default(), cosmic::font::bold()]
            .map(|font| (time.as_str(), HOUR_TIME_SIZE, font))
    });
    let column_texts = shown.hourly.iter().flat_map(|hour| {
        [
            (
                hour.temperature.as_str(),
                HOUR_TEMPERATURE_SIZE,
                cosmic::font::bold(),
            ),
            (
                hour.precipitation.as_deref().unwrap_or_default(),
                CHANCE_SIZE,
                cosmic::font::semibold(),
            ),
        ]
    });
    hour_column_for(widest(time_texts.chain(column_texts)))
}

/// The line of the menu button label `label`: libcosmic's 20 px line of a
/// button's text, or the own line of the faces that draw the label when
/// that is taller.
pub(super) fn menu_line(label: &str) -> f32 {
    tallest_own_line(label, f32::from(MENU_TEXT), cosmic::font::default()).max(MENU_LINE)
}

/// A text at `size` in the theme's regular font, on the line of
/// [`line_for`].
pub(super) fn text_at(
    text: impl Into<String>,
    size: u16,
) -> cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer> {
    text_in(text, size, cosmic::font::default())
}

/// A text at `size` in `font`, a weight of the theme's font, on the line
/// of [`line_for`] measured in that weight.
pub(super) fn text_in(
    text: impl Into<String>,
    size: u16,
    font: cosmic::font::Font,
) -> cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer> {
    let text = text.into();
    let line = line_for(&text, size, font);
    widget::text::body(text)
        .size(size)
        .font(font)
        .line_height(LineHeight::Absolute(line.into()))
}

/// The toolkit's own text at `size` in `font`, a weight of the theme's
/// font, on the line of [`bare_line_for`].
pub(super) fn bare_text(
    text: impl Into<String>,
    size: u16,
    font: cosmic::font::Font,
) -> cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer> {
    let text = text.into();
    let line = bare_line_for(&text, size, font);
    widget::text(text)
        .size(size)
        .font(font)
        .line_height(LineHeight::Absolute(line.into()))
}

/// A text in the muted style at `size`.
fn muted_line(text: impl Into<String>, size: u16) -> Element<'static, Message> {
    text_at(text, size)
        .class(theme::Text::Custom(card_muted_text))
        .into()
}

/// A chance of precipitation in its fixed colour. With no chance it is an
/// empty line of the same height, so that the columns of a row stay
/// aligned whether a day has a chance or not.
fn chance_line(chance: Option<&str>) -> Element<'static, Message> {
    chance_in_colour(text_in(
        chance.unwrap_or_default(),
        CHANCE_SIZE,
        cosmic::font::semibold(),
    ))
}

/// The text of a chance of precipitation in its fixed colour.
fn chance_in_colour(
    text: cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer>,
) -> Element<'static, Message> {
    text.class(theme::Text::Custom(|_| coloured(CHANCE_COLOUR)))
        .into()
}

/// The card of the current conditions: the hero row, the tiles and the
/// source line. It has no heading line and takes no press: the hours ahead
/// have a card of their own under it, so there is nothing left for it to
/// open.
pub(super) fn conditions_card(current: &CurrentView) -> Element<'static, Message> {
    let mut column = widget::column::with_capacity(3)
        .push(hero_row(current))
        .push(tile_grid(&current.tiles));
    if let Some(source) = &current.source {
        // Both forms of the line stand on the body line of `line_for`, set
        // on each, so that a line with a link sits at the same place under
        // the tiles and takes the same height as a plain one. Without it the
        // paragraph with a link would take the toolkit's default line of
        // 1.3 times its size, about 14 px. The plain form starts from the
        // toolkit's bare text, not the body preset, so that its line, too,
        // comes from the height set here and not from the preset's own.
        let link = current
            .source_link
            .as_ref()
            .map(|(text, address)| (text.as_str(), *address));
        let line = source_text(source, link);
        column = column.push(widget::container(line).padding([SOURCE_ABOVE, 0.0, 0.0, 0.0]));
    }
    card(column.width(Length::Fill).into(), None)
}

/// The source line `source` in its form with the link `link`, or plain
/// when there is none.
pub(super) fn source_text(
    source: &str,
    link: Option<(&str, &'static str)>,
) -> Element<'static, Message> {
    match link {
        Some(link) => source_line(source, link),
        None => widget::text(source.to_owned())
            .size(SOURCE_SIZE)
            .line_height(LineHeight::Absolute(
                line_for(source, SOURCE_SIZE, cosmic::font::default()).into(),
            ))
            .class(theme::Text::Custom(card_muted_text))
            .into(),
    }
}

/// A part of a paragraph with links, whose link is the address it opens.
pub(super) type LinkSpan = Span<'static, &'static str, cosmic::font::Font>;

/// The words `text` as a link to `address` inside a paragraph: in
/// `accent` and underlined. The source line of the forecast and the
/// credit lines of the About page draw their links with it, so that a
/// link looks the same on both pages.
pub(super) fn link_span(text: &str, address: &'static str, accent: Color) -> LinkSpan {
    span(text.to_owned())
        .link(address)
        .color(accent)
        .underline(true)
}

/// The paragraph of `spans` at `size` on a line `line` px high, which
/// wraps in the width it is given. The plain parts take the muted style
/// of a card, and a press on a link opens its address.
pub(super) fn link_paragraph(
    spans: Vec<LinkSpan>,
    size: u16,
    line: f32,
) -> Element<'static, Message> {
    rich_text(spans)
        .size(size)
        .line_height(LineHeight::Absolute(line.into()))
        .class(theme::Text::Custom(card_muted_text))
        .on_link_click(|address: &'static str| Message::OpenLink(address.to_owned()))
        .into()
}

/// The source line that ends with the provider's credit, as one paragraph
/// that wraps in the card's width. The credit is a link inside the line,
/// as the links of the About page are; the rest keeps the muted style of
/// the line.
fn source_line(source: &str, link: (&str, &'static str)) -> Element<'static, Message> {
    link_paragraph(
        source_spans(source, link, accent(&cosmic::theme::active())),
        SOURCE_SIZE,
        line_for(source, SOURCE_SIZE, cosmic::font::default()),
    )
}

/// The parts of the source line `source` as the paragraph draws them: the
/// words before the link plain, so that they take the muted colour of the
/// paragraph, then the link's text in `accent` and underlined, with its
/// address. A line that does not end with the link's text is drawn whole
/// as one plain part, so that no word is lost or drawn twice.
pub(super) fn source_spans(
    source: &str,
    (text, address): (&str, &'static str),
    accent: Color,
) -> Vec<LinkSpan> {
    match source.strip_suffix(text) {
        Some(before) if !text.is_empty() => {
            vec![span(before.to_owned()), link_span(text, address, accent)]
        }
        _ => vec![span(source.to_owned())],
    }
}

/// The card of the hours: its heading line with the title that the view
/// state gives, `Next 24 hours` or the pressed day's date, then the strip
/// of one column for each hour in a row that scrolls sideways, or the note
/// that there is no hour left. The card takes no press, so a press or a
/// drag to scroll the hours reaches only the strip.
///
/// Each column is an [`hour_button`], the button with its tooltip.
/// `hours_offset` is the applet's copy of how far the strip stands
/// scrolled.
pub(super) fn hours_card_of(shown: &ForecastView, hours_offset: f32) -> Element<'static, Message> {
    let hours: Element<'static, Message> = match &shown.hourly_note {
        Some(note) => muted_line(note.clone(), NOTE_SIZE),
        None => {
            let width = hour_column_width(shown);
            let mut row = widget::row::with_capacity(shown.hourly.len()).spacing(HOUR_GAP);
            for hour in &shown.hourly {
                row = row.push(hour_button(hour, width));
            }
            // The bar gets a row of its own under the columns, as the body's
            // bar gets a strip of its own at its side. libcosmic draws the
            // bar over the content by default, and it then covered the
            // bottom of the columns, where each hour's chance stands. A
            // strip that fits the card, which only the last hours of a
            // forecast give, has no bar and takes no room for it.
            // The strip reports where it stands, since the point of the
            // selected hour's card follows its column when it scrolls.
            follow_focus(
                widget::scrollable::horizontal(row)
                    .id(HOURS_STRIP.clone())
                    .on_scroll(|viewport| Message::HoursScrolled(viewport.absolute_offset().x))
                    .spacing(SCROLLBAR_GAP)
                    .width(Length::Fill)
                    .into(),
                hours_offset,
            )
        }
    };
    let back = shown.hours_back.then(back_to_now);
    let content = widget::column::with_capacity(2)
        .push(heading_line(&shown.hours_title, back))
        .push(hours)
        .width(Length::Fill);
    card(content.into(), Some(HOURS_CARD.clone()))
}

/// The id of the hours card, under which the card of the selected hour
/// stands.
pub(super) static HOURS_CARD: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("sundog-hours-card"));

/// The hours card, and under it the card of the selected hour when there
/// is one. Both stand in one column whose shape does not change when the
/// hour's card opens or closes, so that the strip of the hours keeps its
/// scroll: the toolkit keeps a widget's state only while the widget stays
/// at its place in the tree.
fn hours_with_text(shown: &ForecastView, hours_offset: f32) -> Element<'static, Message> {
    let text: Element<'static, Message> = match &shown.hour_text {
        Some(hour_text) => hour_text_part(hour_text, hours_offset, hour_column_width(shown)),
        None => widget::space::vertical().height(0).into(),
    };
    widget::column::with_capacity(2)
        .push(hours_card_of(shown, hours_offset))
        .push(text)
        .width(Length::Fill)
        .into()
}

/// The id of the card of the selected hour, whose box a press on a column
/// brings into view.
pub(super) static HOUR_CARD: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("sundog-hour-card"));

/// The id of the band that the point of that card is drawn in, which runs
/// across the strip's view, from the top of the point to its bottom.
pub(super) static HOUR_POINT: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("sundog-hour-point"));

/// How far the tip of the point stands above the card's top edge: half
/// the diagonal of its square, since its centre lies on that edge.
pub(super) fn hour_point_reach() -> f32 {
    half_diagonal(HOUR_POINT_SIDE)
}

/// Half the diagonal of a square whose side is `side`: how far each corner
/// of the square, turned by 45°, stands from its centre.
fn half_diagonal(side: f32) -> f32 {
    side * std::f32::consts::FRAC_1_SQRT_2
}

/// The corners of a square turned by 45° with its centre at `centre` and
/// each corner `half` from it, from the left one clockwise.
fn turned_square(centre: cosmic::iced::Point, half: f32) -> [cosmic::iced::Point; 4] {
    use cosmic::iced::Point;

    let cosmic::iced::Point { x, y } = centre;
    [
        Point::new(x - half, y),
        Point::new(x, y - half),
        Point::new(x + half, y),
        Point::new(x, y + half),
    ]
}

/// The closed outline through the four `corners` of a square, in order.
fn square_path(corners: [cosmic::iced::Point; 4]) -> cosmic::iced::widget::canvas::Path {
    let [left, top, right, bottom] = corners;
    cosmic::iced::widget::canvas::Path::new(|path| {
        path.move_to(left);
        path.line_to(top);
        path.line_to(right);
        path.line_to(bottom);
        path.close();
    })
}

/// The card of the selected hour: its title in bold on a line of its own
/// and under it the text, which wraps at the card's width, so that the
/// card grows with the text in whatever font the theme draws it. It stands
/// under the hours card with the room that every card has under the one
/// before, and a point on its top edge ties it to the selected column.
///
/// The point is drawn in a band over the card's top edge, as wide as the
/// strip's view and right above it, so that the band's left edge is the
/// strip's and the column's middle within the view is the point's place in
/// the band. `hours_offset` is how far the strip stands scrolled, and
/// `column` is the width of a column of the strip.
pub(super) fn hour_text_part(
    hour_text: &HourText,
    hours_offset: f32,
    column: f32,
) -> Element<'static, Message> {
    let lines = widget::column::with_capacity(3)
        .push(text_in(
            hour_text.title.clone(),
            HOUR_TITLE_SIZE,
            cosmic::font::bold(),
        ))
        .push(widget::space::vertical().height(Length::Fixed(HOUR_TITLE_BELOW)))
        .push(text_at(hour_text.text.clone(), HOUR_TEXT_SIZE).width(Length::Fill))
        .width(Length::Fill);
    let card = card(lines.into(), Some(HOUR_CARD.clone()));
    let reach = hour_point_reach();
    let point = HourPoint {
        under: hour_text.under,
        offset: hours_offset,
        column,
    };
    let band = widget::container(
        cosmic::iced::widget::canvas(point)
            .width(Length::Fill)
            .height(Length::Fixed(2.0 * reach)),
    )
    .id(HOUR_POINT.clone())
    .padding([0.0, CARD_PADDING])
    .width(Length::Fill);
    cosmic::iced::widget::stack![
        widget::column::with_capacity(2)
            .push(widget::space::vertical().height(Length::Fixed(CARD_SPACING)))
            .push(card)
            .width(Length::Fill),
        widget::column::with_capacity(2)
            .push(widget::space::vertical().height(Length::Fixed(CARD_SPACING - reach)))
            .push(band)
            .width(Length::Fill),
    ]
    .width(Length::Fill)
    .into()
}

/// The point of the selected hour's card: a square turned by 45° in the
/// card's colour, with no line, its centre on the card's top edge under
/// the middle of the column `under` as the strip stands scrolled by
/// `offset`, each column `column` wide. It is drawn on a canvas because a
/// container cannot be turned.
#[derive(Clone, Copy, Debug)]
pub(super) struct HourPoint {
    pub(super) under: usize,
    pub(super) offset: f32,
    pub(super) column: f32,
}

impl<M> cosmic::iced::widget::canvas::Program<M, cosmic::Theme, cosmic::Renderer> for HourPoint {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &cosmic::Renderer,
        theme: &cosmic::Theme,
        bounds: cosmic::iced::Rectangle,
        _cursor: cosmic::iced::mouse::Cursor,
    ) -> Vec<cosmic::iced::widget::canvas::Geometry<cosmic::Renderer>> {
        use cosmic::iced::Point;
        use cosmic::iced::widget::canvas::Frame;

        let Some(x) = hour_point_x(self.under, self.offset, self.column, bounds.width) else {
            return Vec::new();
        };
        let mut frame = Frame::new(renderer, bounds.size());
        let centre = Point::new(x, bounds.height / 2.0);
        let square = square_path(turned_square(centre, hour_point_reach()));
        frame.fill(&square, point_fill(theme));
        vec![frame.into_geometry()]
    }
}

/// Where the point's centre stands across the strip's view, `view` wide,
/// for the column `under` with the strip scrolled by `offset` and each
/// column `column` wide: the column's middle, or none while that middle is
/// not inside the view with room to spare at each end. A point at a column
/// scrolled out of view would point past the end of the card at nothing.
pub(super) fn hour_point_x(under: usize, offset: f32, column: f32, view: f32) -> Option<f32> {
    let middle = column_left(under, column) + column / 2.0 - offset;
    (middle > HOUR_POINT_ROOM && middle < view - HOUR_POINT_ROOM).then_some(middle)
}

/// The id of the strip of the hours, which a press on a day scrolls.
pub(super) static HOURS_STRIP: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("sundog-hours-strip"));

/// The task that scrolls the strip of the hours so that the column at
/// `index` is at its left end, the strip's left end for 0, when each
/// column is `column` wide. Only the strip moves: the body of the page
/// keeps its own scroll position.
pub(super) fn scroll_hours_to<T>(index: usize, column: f32) -> cosmic::iced::Task<T> {
    // The scrollable stops at its right end when the day has fewer columns
    // after it than the strip shows.
    let x = column_left(index, column);
    scrollable::scroll_to(
        HOURS_STRIP.clone(),
        scrollable::AbsoluteOffset {
            x: Some(x),
            y: None,
        },
    )
}

/// The left edge of the column at `index` in the strip of the hours, from
/// the strip's left end, when each column is `column` wide. Every column
/// has the same width and the same gap after it, so the edge is a multiple
/// of the two.
fn column_left(index: usize, column: f32) -> f32 {
    index as f32 * (column + HOUR_GAP)
}

/// Wraps the strip of the hours so that it follows the keyboard focus.
///
/// The toolkit's scrollable does not scroll to a widget that takes the
/// focus, so a column reached with Tab could stand outside the strip's view
/// with its focus ring, and after Enter the point of its card, unseen. The
/// wrapper looks after each event whether the focus has moved to another
/// column; when that column is not wholly in view, it scrolls the strip by
/// the least amount that shows it and reports the new offset, which the
/// point of the selected hour's card follows. It keeps the column it last
/// saw in its tree state, so a scroll by the user while the focus stays
/// does not snap back, and a press with the pointer, after which the
/// column holds no focus, moves nothing.
///
/// `kept` is the applet's copy of the strip's offset. The toolkit reports
/// no offset while the strip fits its view, so after a wider strip the
/// copy would keep that strip's offset, and the point of the selected
/// hour's card would stand under the wrong column or be left out. The
/// wrapper reports offset 0 for a strip that fits while the copy is not 0.
fn follow_focus(strip: Element<'static, Message>, kept: f32) -> Element<'static, Message> {
    Element::new(FollowFocus { strip, kept })
}

struct FollowFocus {
    strip: Element<'static, Message>,
    kept: f32,
}

/// The left edge, within the strip's content, of the column that last had
/// the focus, if any had.
#[derive(Default)]
struct FocusSeen(Option<f32>);

/// Finds the focused widget inside the strip and the strip's box, its
/// content's box and how far it stands scrolled.
#[derive(Default)]
struct FindFocusedColumn {
    focused: Option<cosmic::iced::Rectangle>,
    strip: Option<(cosmic::iced::Rectangle, cosmic::iced::Rectangle, f32)>,
}

impl cosmic::iced::core::widget::Operation for FindFocusedColumn {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn cosmic::iced::core::widget::Operation),
    ) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&cosmic::iced::core::widget::Id>,
        bounds: cosmic::iced::Rectangle,
        state: &mut dyn cosmic::iced::core::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            self.focused = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&cosmic::iced::core::widget::Id>,
        bounds: cosmic::iced::Rectangle,
        content_bounds: cosmic::iced::Rectangle,
        translation: cosmic::iced::Vector,
        _state: &mut dyn cosmic::iced::core::widget::operation::Scrollable,
    ) {
        if id == Some(&*HOURS_STRIP) {
            self.strip = Some((bounds, content_bounds, translation.x));
        }
    }
}

/// Sets the strip's sideways offset to `.0`.
struct ScrollStrip(f32);

impl cosmic::iced::core::widget::Operation for ScrollStrip {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn cosmic::iced::core::widget::Operation),
    ) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&cosmic::iced::core::widget::Id>,
        _bounds: cosmic::iced::Rectangle,
        _content_bounds: cosmic::iced::Rectangle,
        _translation: cosmic::iced::Vector,
        state: &mut dyn cosmic::iced::core::widget::operation::Scrollable,
    ) {
        if id == Some(&*HOURS_STRIP) {
            state.scroll_to(scrollable::AbsoluteOffset {
                x: Some(self.0),
                y: None,
            });
        }
    }
}

/// The strip's offset that shows a column whose edges within the strip's
/// content are `left` and `right`, with the strip `view` wide and scrolled
/// by `offset` now: unchanged when the column is wholly in view, else the
/// least move that brings its far edge to the near edge of the view.
pub(super) fn strip_offset_for_column(offset: f32, view: f32, left: f32, right: f32) -> f32 {
    if left < offset {
        left
    } else if right > offset + view {
        right - view
    } else {
        offset
    }
}

mod follow_focus {
    use super::{FindFocusedColumn, FocusSeen, FollowFocus, Message, ScrollStrip};
    use cosmic::iced::core::widget::{Operation, Tree, tree};
    use cosmic::iced::core::{
        Clipboard, Event, Layout, Length, Rectangle, Shell, Size, Vector, Widget, layout, mouse,
        overlay, renderer,
    };

    impl Widget<Message, cosmic::Theme, cosmic::Renderer> for FollowFocus {
        fn size(&self) -> Size<Length> {
            self.strip.as_widget().size()
        }

        fn size_hint(&self) -> Size<Length> {
            self.strip.as_widget().size_hint()
        }

        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<FocusSeen>()
        }

        fn state(&self) -> tree::State {
            tree::State::new(FocusSeen::default())
        }

        fn layout(
            &mut self,
            tree: &mut Tree,
            renderer: &cosmic::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            self.strip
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
            self.strip.as_widget().draw(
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
            vec![Tree::new(&self.strip)]
        }

        fn diff(&mut self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_mut(&mut self.strip));
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &cosmic::Renderer,
            operation: &mut dyn Operation,
        ) {
            self.strip
                .as_widget_mut()
                .operate(&mut tree.children[0], layout, renderer, operation);
        }

        // The strip's accessibility tree goes on as it is; without this the
        // toolkit's default gives an empty tree, and a screen reader would
        // find no column.
        fn a11y_nodes(
            &self,
            layout: Layout<'_>,
            state: &Tree,
            cursor: mouse::Cursor,
        ) -> iced_accessibility::A11yTree {
            self.strip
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
            self.strip.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            let mut found = FindFocusedColumn::default();
            self.strip
                .as_widget_mut()
                .operate(&mut tree.children[0], layout, renderer, &mut found);
            if let Some((view, content, _)) = found.strip
                && content.width <= view.width
                && self.kept != 0.0
            {
                self.kept = 0.0;
                shell.publish(Message::HoursScrolled(0.0));
            }
            let (Some(column), Some((view, content, offset))) = (found.focused, found.strip) else {
                tree.state.downcast_mut::<FocusSeen>().0 = None;
                return;
            };
            let left = column.x - content.x;
            let seen = tree.state.downcast_mut::<FocusSeen>();
            if seen.0 == Some(left) {
                return;
            }
            seen.0 = Some(left);
            let new = super::strip_offset_for_column(offset, view.width, left, left + column.width);
            if new != offset {
                self.strip.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    &mut ScrollStrip(new),
                );
                shell.publish(Message::HoursScrolled(new));
                shell.request_redraw();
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
            self.strip.as_widget().mouse_interaction(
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
            self.strip.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    }
}

/// `Back to now` at the right end of the hours card's heading line: a
/// button of the class that `buttons` names for it, the glyph
/// `go-previous` before its label, both in the colour that the class
/// gives. It has no padding of its own, so the heading line keeps the
/// height it has with no button.
fn back_to_now() -> Element<'static, Message> {
    let content = widget::row::with_capacity(2)
        .push(buttons::glyph(glyphs::GO_PREVIOUS, HEADING_CHEVRON))
        .push(text_in(
            popup::back_to_now(),
            HEADING_SIZE,
            cosmic::font::semibold(),
        ))
        .spacing(HEADING_CHEVRON_GAP)
        .align_y(Alignment::Center);
    widget::button::custom(content)
        .padding(0)
        .class(buttons::BACK_TO_NOW.style())
        .on_press(Message::BackToNow)
        .into()
}

/// One column of the strip as a button of the class that `buttons` names
/// for it, which a press of the pointer, or Enter or Space while it has the
/// keyboard focus, sends for the column's hour. The button adds no padding,
/// so the whole column takes the press and the strip keeps its size. The
/// button is `width` wide, the width of every column of the strip.
///
/// The whole column also carries a tooltip with the hour's short forecast,
/// with the delay, gap and style of a day's tooltip. It stands above the
/// column rather than under it, because a press opens the hour's text
/// under the hours card while the pointer still rests on the column, and a
/// tooltip under the column would cover that text. The tooltip takes no
/// focus and lets the press through to the button.
///
/// The tooltip is built through [`buttons::through_tooltip`], which hands
/// a screen reader the button's own accessibility node with the hour's
/// name; the toolkit's tooltip alone would hand on nothing.
pub(super) fn hour_button(hour: &HourView, width: f32) -> Element<'static, Message> {
    let words = hour.tooltip.clone();
    buttons::through_tooltip(hour_target(hour, width), move |stand_in| {
        popup_tooltip(stand_in, words, HOUR_TOOLTIP_POSITION, HOUR_TOOLTIP_GAP)
    })
}

/// The button of one column, without its tooltip: the press target that
/// selects the hour, which also takes Space as Enter. It carries the
/// hour's accessible name, which reaches a screen reader through the
/// tooltip that [`hour_button`] puts around it.
pub(super) fn hour_target(hour: &HourView, width: f32) -> Element<'static, Message> {
    buttons::space_presses(
        widget::button::custom(hour_column(hour))
            .padding(0)
            .width(Length::Fixed(width))
            .class(buttons::HOUR.style())
            .name(hour.name.clone())
            .on_press(Message::HourPressed(hour.start)),
    )
}

/// One column of the strip: the time, the icon, the temperature, and the
/// chance, or an empty line of its height when the hour has none.
///
/// The first hour of a new day has the weekday in place of its time and is
/// marked, so that the user sees where the day changes with no label above
/// the columns: its texts are in the accent colour, the weekday bold, and a
/// line in the accent colour runs down its left edge inside the column's
/// width. The chance keeps its own colour, which stands for rain and snow
/// in every column alike.
///
/// The column of the selected hour is drawn as the pressed day is: a soft
/// fill and a border in the accent colour behind its whole area, its time
/// in bold and its time and temperature in the accent colour. Its icon,
/// width and spacing stay, so that nothing in the strip moves when an hour
/// is selected. On a first hour of a day the border takes the place of the
/// line at the left edge.
pub(super) fn hour_column(hour: &HourView) -> Element<'static, Message> {
    let mark = hour.day_start || hour.selected;
    // The column is the content of a button whose class paints its texts
    // in the accent colour, so a column that is not marked sets the card's
    // text colour itself, or every hour would look selected.
    let marked =
        move |text: cosmic::iced::widget::Text<'static, cosmic::Theme, cosmic::Renderer>| {
            if mark {
                text.class(theme::Text::Custom(accent_text))
            } else {
                text.class(theme::Text::Custom(card_text))
            }
        };
    let time = if mark {
        text_in(hour.time.clone(), HOUR_TIME_SIZE, cosmic::font::bold())
    } else {
        text_at(hour.time.clone(), HOUR_TIME_SIZE)
    };
    let column = widget::column::with_capacity(4)
        .push(marked(time))
        .push(widget::container(file_icon(hour.icon, HOUR_ICON)).padding([HOUR_ICON_MARGIN, 0.0]))
        .push(marked(text_in(
            hour.temperature.clone(),
            HOUR_TEMPERATURE_SIZE,
            cosmic::font::bold(),
        )))
        .align_x(Alignment::Center)
        .width(Length::Fill);
    // An hour with no chance still gets the line, empty, so that every
    // column has one height: a day whose hours have no chance then keeps
    // the hours card as tall as any other, and the row of the days under
    // it does not move up when that day is pressed.
    let column = column.push(chance_line(hour.precipitation.as_deref()));
    if hour.selected {
        return widget::container(column)
            .class(theme::Container::custom(|theme| {
                pressed_day_style(theme, true)
            }))
            .into();
    }
    if !hour.day_start {
        return column.into();
    }
    // The line is a layer over the column rather than a part of its row, so
    // that the marked column keeps the width and the centring of the others.
    let line = widget::container(widget::Space::new())
        .width(Length::Fixed(DAY_MARK_LINE))
        .height(Length::Fill)
        .class(theme::Container::custom(day_mark_style));
    cosmic::iced::widget::stack![column, line].into()
}

/// The style of the line along the left edge of the first hour of a day:
/// the theme's accent colour.
pub(super) fn day_mark_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(accent(theme))),
        ..Default::default()
    }
}

/// The hero row: the icon of the conditions at now, the temperature over
/// the condition, and today's high and low at the right end.
fn hero_row(current: &CurrentView) -> Element<'static, Message> {
    let summary = widget::column::with_capacity(2)
        .push(
            widget::text::body(current.temperature.clone())
                .size(TEMPERATURE_SIZE)
                .line_height(LineHeight::Relative(TEMPERATURE_LINE))
                .font(cosmic::font::light()),
        )
        .push(text_in(
            current.condition.clone(),
            CONDITION_SIZE,
            cosmic::font::semibold(),
        ));
    let mut range = widget::column::with_capacity(2).align_x(Alignment::End);
    for line in [&current.high, &current.low].into_iter().flatten() {
        range = range.push(range_line(line));
    }
    widget::row::with_capacity(4)
        .push(file_icon(current.icon, HERO_ICON))
        .push(summary)
        .push(widget::space::horizontal())
        .push(widget::container(range).padding([RANGE_ABOVE, 0.0, 0.0, 0.0]))
        .spacing(HERO_GAP)
        .align_y(Alignment::Start)
        .width(Length::Fill)
        .into()
}

/// `High 52°` as the hero row draws it: the word in the muted style, the
/// value semibold in the card's text colour.
fn range_line(line: &str) -> Element<'static, Message> {
    let (word, value) = line.split_once(' ').unwrap_or((line, ""));
    widget::row::with_capacity(2)
        .push(text_at(format!("{word} "), RANGE_SIZE).class(theme::Text::Custom(card_muted_text)))
        .push(text_in(
            value.to_owned(),
            RANGE_SIZE,
            cosmic::font::semibold(),
        ))
        .into()
}

/// The tiles in rows of three columns of equal width. A short last row
/// keeps the width of a column for each tile.
fn tile_grid(tiles: &[Tile]) -> Element<'static, Message> {
    let mut grid =
        widget::column::with_capacity(tiles.len().div_ceil(TILE_COLUMNS)).spacing(TILE_GAP);
    for chunk in tiles.chunks(TILE_COLUMNS) {
        let mut row = widget::row::with_capacity(TILE_COLUMNS).spacing(TILE_GAP);
        for tile in chunk {
            row = row.push(tile_view(tile));
        }
        for _ in chunk.len()..TILE_COLUMNS {
            row = row.push(widget::space::horizontal().width(Length::FillPortion(1)));
        }
        grid = grid.push(row);
    }
    widget::container(grid)
        .padding([GRID_ABOVE, 0.0, 0.0, 0.0])
        .width(Length::Fill)
        .into()
}

/// One tile: the glyph and the label, the value, and the second line.
fn tile_view(tile: &Tile) -> Element<'static, Message> {
    let label = widget::row::with_capacity(2)
        .push(named_glyph(tile.glyph, TILE_GLYPH, card_muted))
        .push(
            text_at(tile.label.clone(), TILE_LABEL_SIZE)
                .class(theme::Text::Custom(card_muted_text)),
        )
        .spacing(TILE_GLYPH_GAP)
        .align_y(Alignment::Center);
    let mut column = widget::column::with_capacity(3).push(label).push(text_in(
        tile.value.clone(),
        TILE_VALUE_SIZE,
        cosmic::font::semibold(),
    ));
    if let Some(sub) = &tile.sub {
        column = column
            .push(text_at(sub.clone(), TILE_SUB_SIZE).class(theme::Text::Custom(card_muted_text)));
    }
    widget::container(column)
        .padding(TILE_PADDING)
        .width(Length::FillPortion(1))
        .class(theme::Container::custom(tile_style))
        .into()
}

/// The card of the days ahead: its heading line with no button, then the
/// row of the days, or the note when no day is left, and under the row the
/// text part of the pressed day when the forecast has words for it. The
/// card itself takes no press and never expands: only a column of the row
/// does, for its own day, so a press between the columns or on the heading
/// does nothing. The text part comes last, so that it opens downward and
/// leaves the row and everything above it where they were.
pub(super) fn days_card(shown: &ForecastView) -> Element<'static, Message> {
    let mut column = widget::column::with_capacity(3)
        .push(heading_line(&popup::days_title(), None))
        .width(Length::Fill);
    match &shown.daily_note {
        Some(note) => column = column.push(muted_line(note.clone(), NOTE_SIZE)),
        None => {
            column = column.push(days_row(&shown.daily));
            if let Some(daily_text) = &shown.daily_text {
                column = column.push(text_part(daily_text, shown.daily.len()));
            }
        }
    }
    card(column.into(), None)
}

/// The row of the days: one column of equal width for each day. Each
/// column is the press target of its day, with no button around it, so
/// that the row looks the same whether or not a day is pressed; the
/// pressed day's column is marked behind its content, and nothing in it
/// moves.
pub(super) fn days_row(days: &[DayView]) -> Element<'static, Message> {
    let mut row = widget::row::with_capacity(days.len()).spacing(DAY_GAP);
    for day in days {
        let marked = day.marked;
        let column = widget::container(day_column(day))
            .width(Length::FillPortion(1))
            .class(theme::Container::custom(move |theme| {
                pressed_day_style(theme, marked)
            }));
        row = row.push(
            widget::mouse_area(column)
                .interaction(cosmic::iced::mouse::Interaction::Pointer)
                .on_press(Message::DayPressed(day.date)),
        );
    }
    row.width(Length::Fill).into()
}

/// The style behind a column of the row of the days, and behind the column
/// of the selected hour: nothing for a column that is not pressed, and for
/// the pressed day's column, or the selected hour's, a soft fill of
/// the theme's accent colour with a border of 1 px in that colour and
/// rounded corners of 10 px, as the design draws a chosen day. The fill is
/// lighter on a light theme, where the same alpha would stand out more.
pub(super) fn pressed_day_style(theme: &cosmic::Theme, marked: bool) -> container::Style {
    if !marked {
        return container::Style::default();
    }
    let line = accent(theme);
    let soft = Color {
        a: if theme.cosmic().is_dark {
            PRESSED_FILL_DARK
        } else {
            PRESSED_FILL_LIGHT
        },
        ..line
    };
    container::Style {
        background: Some(Background::Color(soft)),
        border: Border {
            color: line,
            width: CARD_BORDER,
            radius: PRESSED_RADIUS.into(),
        },
        ..Default::default()
    }
}

/// One column of the row of the days: the day's name, its icon, the high
/// and the low, the bar of its range, and the chance or an empty line, with
/// room around the icon and around the bar, so that the parts of a narrow
/// column do not crowd each other.
fn day_column(day: &DayView) -> Element<'static, Message> {
    let [name, high, low, chance] = day_texts(day);
    let high_low = widget::row::with_capacity(2)
        .push(high.drawn())
        .push(low.drawn().class(theme::Text::Custom(card_muted_text)))
        .spacing(HIGH_LOW_GAP)
        .align_y(Alignment::Center);
    let column = widget::column::with_capacity(5)
        .push(name.drawn())
        .push(widget::container(day_icon(day)).padding([DAY_ICON_MARGIN, 0.0]))
        .push(high_low)
        .push(widget::container(bar_track(day.bar)).padding([BAR_ABOVE, 0.0, BAR_BELOW, 0.0]))
        .push(chance_in_colour(chance.drawn()))
        .align_x(Alignment::Center)
        .width(Length::Fill);
    column.into()
}

/// A day's icon with a tooltip that names its condition, since the icons
/// alone are hard to tell apart at this size. Only the icon's own box is
/// the hover area. The tooltip waits as long as the panel's does, so that
/// a pointer that crosses the row does not flash every day's words, and
/// shows under the icon in libcosmic's tooltip style, kept inside the
/// popup by the toolkit.
fn day_icon(day: &DayView) -> Element<'static, Message> {
    popup_tooltip(
        file_icon(day.icon, DAY_ICON),
        day.tooltip.clone(),
        DAY_TOOLTIP_POSITION,
        DAY_TOOLTIP_GAP,
    )
}

/// A tooltip of the popup around `content`: `words` at the toolkit's text
/// size, on the `position` side of `content` and `gap` px from it, after
/// the pointer has rested as long as on the panel button. Every tooltip of
/// the popup is built here, so that none waits longer or draws its words
/// at another size than the others.
pub(super) fn popup_tooltip(
    content: impl Into<Element<'static, Message>>,
    words: String,
    position: widget::tooltip::Position,
    gap: f32,
) -> Element<'static, Message> {
    widget::tooltip(
        content,
        bare_text(words, TOOLTIP_TEXT, cosmic::font::default()),
        position,
    )
    .gap(gap)
    .delay(super::TOOLTIP_DELAY)
    .into()
}

/// The track under a day's high and low, and on it the bar of the day's
/// range, when the day has one: the bar leaves free the parts of the track
/// that `bar` gives at each end.
pub(super) fn bar_track(bar: Option<Bar>) -> Element<'static, Message> {
    let mut row = widget::row::with_capacity(3)
        .width(Length::Fill)
        .height(Length::Fixed(BAR_HEIGHT));
    if let Some(bar) = bar {
        let (left, middle, right) = bar_parts(bar);
        let free = |parts: u16| widget::space::horizontal().width(Length::FillPortion(parts));
        if left > 0 {
            row = row.push(free(left));
        }
        if middle > 0 {
            row = row.push(
                widget::container(widget::space::vertical().height(Length::Fixed(BAR_HEIGHT)))
                    .width(Length::FillPortion(middle))
                    .height(Length::Fixed(BAR_HEIGHT))
                    .class(theme::Container::custom(bar_style)),
            );
        }
        if right > 0 {
            row = row.push(free(right));
        }
    }
    widget::container(
        widget::container(row)
            .width(Length::Fill)
            .height(Length::Fixed(BAR_HEIGHT))
            .class(theme::Container::custom(track_style)),
    )
    .padding([0.0, BAR_INSET])
    .width(Length::Fill)
    .into()
}

/// The parts of the track left of the bar, under it and right of it, out
/// of `BAR_PARTS`. The part under the bar is what the two ends leave, so
/// that the three always fill the track exactly.
pub(super) fn bar_parts(bar: Bar) -> (u16, u16, u16) {
    let part = |share: f64| (share.clamp(0.0, 1.0) * BAR_PARTS).round() as u16;
    let (left, right) = (part(bar.left), part(bar.right));
    let middle = (BAR_PARTS as u16).saturating_sub(left + right);
    (left, middle, right)
}

/// The style of the track of a day's bar: the component colour of the card,
/// as a tile has, with the small radius of the bar.
pub(super) fn track_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        border: Border {
            radius: BAR_RADIUS.into(),
            ..Default::default()
        },
        ..tile_style(theme)
    }
}

/// The style of a day's bar: a gradient from the cold colour at its left
/// end to the warm colour at its right end, the same in every theme.
pub(super) fn bar_style(_theme: &cosmic::Theme) -> container::Style {
    let gradient = Linear::new(Degrees(90.0))
        .add_stop(0.0, BAR_COLD)
        .add_stop(1.0, BAR_WARM);
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        border: Border {
            radius: BAR_RADIUS.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The text part of the pressed day, under a row of `columns` days: a
/// divider across the card with the point on it under the pressed column,
/// then the periods, each its name in bold on a line of its own and then
/// the forecast's text, wrapping to the width of the card.
///
/// The point is placed by a row of cells laid out as the row of the days
/// is, with the same gap, so that its cell is exactly as wide as the
/// pressed column and the point lands under that column's middle at any
/// width of the popup. The row of cells lies over the divider, so that the
/// point covers the divider where it stands.
pub(super) fn text_part(daily_text: &DailyText, columns: usize) -> Element<'static, Message> {
    let rule = widget::column::with_capacity(3)
        .push(widget::space::vertical().height(Length::Fixed(TEXT_PART_ABOVE)))
        .push(divider(card_divider_style))
        .push(widget::space::vertical().height(Length::Fixed(TEXT_PART_BELOW)))
        .width(Length::Fill);
    let mut cells = widget::row::with_capacity(columns)
        .spacing(DAY_GAP)
        .width(Length::Fill)
        .height(Length::Fill);
    for index in 0..columns {
        let cell: Element<'static, Message> = if index == daily_text.under {
            cosmic::iced::widget::canvas(DayPoint)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            widget::space::horizontal().width(Length::Fill).into()
        };
        cells = cells.push(
            widget::container(cell)
                .width(Length::FillPortion(1))
                .height(Length::Fill),
        );
    }
    let mut periods = widget::column::with_capacity(daily_text.periods.len()).spacing(PERIOD_GAP);
    for period in &daily_text.periods {
        periods = periods.push(
            widget::column::with_capacity(2)
                .push(text_in(
                    period.name.clone(),
                    PERIOD_SIZE,
                    cosmic::font::bold(),
                ))
                .push(text_at(period.text.clone(), PERIOD_SIZE).width(Length::Fill))
                .width(Length::Fill),
        );
    }
    // The container's box is what a press brings into view: from the row's
    // bottom edge to the bottom of the last line, with no padding of the
    // card under it.
    let part = widget::column::with_capacity(2)
        .push(
            cosmic::iced::widget::stack![rule, cells]
                .width(Length::Fill)
                .height(Length::Shrink),
        )
        .push(periods.width(Length::Fill))
        .width(Length::Fill);
    widget::container(part)
        .id(body_scroll::TEXT_PART.clone())
        .width(Length::Fill)
        .into()
}

/// The point of the text part, drawn in the cell of the pressed column
/// over the divider: a square turned by 45° with its centre on the divider
/// and in the middle of the cell, filled with the card's colour so that it
/// breaks the divider, with a line in the accent colour along its two
/// upper sides. It is drawn on a canvas because a container cannot be
/// turned.
#[derive(Clone, Copy, Debug)]
pub(super) struct DayPoint;

impl<M> cosmic::iced::widget::canvas::Program<M, cosmic::Theme, cosmic::Renderer> for DayPoint {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &cosmic::Renderer,
        theme: &cosmic::Theme,
        bounds: cosmic::iced::Rectangle,
        _cursor: cosmic::iced::mouse::Cursor,
    ) -> Vec<cosmic::iced::widget::canvas::Geometry<cosmic::Renderer>> {
        use cosmic::iced::widget::canvas::{Frame, Path, Stroke};

        let mut frame = Frame::new(renderer, bounds.size());
        let corners = point_corners(bounds.width);
        let [left, top, right, _] = corners;
        frame.fill(&square_path(corners), point_fill(theme));
        let upper = Path::new(|path| {
            path.move_to(left);
            path.line_to(top);
            path.line_to(right);
        });
        frame.stroke(
            &upper,
            Stroke::default()
                .with_color(accent(theme))
                .with_width(POINT_LINE),
        );
        vec![frame.into_geometry()]
    }
}

/// The four corners of the point, from the left one clockwise, in a cell
/// `width` wide whose top is the bottom of the row: the centre lies in the
/// middle of the cell and on the middle of the divider's line.
pub(super) fn point_corners(width: f32) -> [cosmic::iced::Point; 4] {
    let centre = cosmic::iced::Point::new(width / 2.0, TEXT_PART_ABOVE + DIVIDER / 2.0);
    turned_square(centre, half_diagonal(POINT_SIDE))
}

/// The fill of the point: the background of a card, so that the point
/// hides the divider under it and looks cut out of the card.
pub(super) fn point_fill(theme: &cosmic::Theme) -> Color {
    match card_style(theme, false).background {
        Some(Background::Color(colour)) => colour,
        _ => Color::TRANSPARENT,
    }
}

/// The menu: a divider, then one row with a button for each page it
/// shows, side by side and each half of the row. `spacing` is the spacing
/// of the theme in use, which sets the height and the side padding of the
/// buttons.
pub(super) fn menu(spacing: &Spacing) -> Element<'static, Message> {
    let mut row = widget::row::with_capacity(popup::MENU.len()).spacing(MENU_GAP);
    for (_, glyph_name, page) in popup::MENU {
        let label = popup::menu_label(page);
        row = row.push(menu_button(label, glyph_name, page, spacing));
    }
    let column = widget::column::with_capacity(3)
        .push(divider(divider_style))
        .push(widget::space::vertical().height(Length::Fixed(MENU_BELOW_DIVIDER)))
        .push(row);
    widget::container(column)
        .padding([MENU_ABOVE, 0.0, 0.0, 0.0])
        .width(Length::Fill)
        .into()
}

/// The height of the menu with the room and the divider above it, when
/// the theme in use has `spacing`.
pub(super) fn menu_height(spacing: &Spacing) -> f32 {
    MENU_ABOVE + DIVIDER + MENU_BELOW_DIVIDER + f32::from(spacing.space_l)
}

/// The style of the divider over the menu, in the theme's divider colour
/// of the popup's background.
pub(super) fn divider_style(theme: &cosmic::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.cosmic().bg_divider().into())),
        ..Default::default()
    }
}

/// One button of the menu, which shows `page` when pressed: a filled
/// button of the whole width it is given, with the glyph before the label
/// and the two centred together.
///
/// It is built from a custom button and not from libcosmic's text button
/// with a leading icon, because a text button that fills its width keeps
/// its content at the left. The height and the side padding are the ones
/// that libcosmic gives its text buttons, read from `spacing`, so a theme
/// with another density sizes these buttons as it sizes every other
/// button. The class gives the corners, the fill of each state and the
/// colour of the label; the glyph has no colour of its own, so it takes
/// the label's. A font with a taller line than the default gets a taller
/// label line, and the button grows with it rather than cut the label.
fn menu_button(
    label: String,
    glyph_name: &str,
    page: Page,
    spacing: &Spacing,
) -> Element<'static, Message> {
    let line = menu_line(&label);
    let content = widget::row::with_capacity(2)
        .push(buttons::glyph(glyph_bytes(glyph_name), MENU_GLYPH))
        .push(
            widget::text::body(label)
                .size(MENU_TEXT)
                .line_height(LineHeight::Absolute(line.into())),
        )
        .spacing(MENU_GLYPH_GAP)
        .align_y(Alignment::Center);
    widget::button::custom(
        widget::container(content)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .height(Length::Fixed(f32::from(spacing.space_l).max(line)))
    .padding([0, spacing.space_s])
    .width(Length::Fill)
    .class(buttons::MENU.style())
    .on_press(Message::Show(page))
    .into()
}

/// The card of the hours with the popup's columns, as a popup that keeps
/// no offset of the strip yet shows it, for the tests that read the card
/// alone. It stands after the code of the page, which some tests read up
/// to the first item kept for the tests.
#[cfg(test)]
pub(super) fn hours_card(shown: &ForecastView) -> Element<'static, Message> {
    hours_card_of(shown, 0.0)
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::applet::alerts::tests::texts_in;
    use crate::applet::tests::{
        CONTENT_WIDTH, denver_page, page_with_alerts, popup_layout, popup_layout_under,
    };
    use crate::applet::{muted, on_background};
    use crate::testing::names_in;
    use crate::window::POPUP_MAX_HEIGHT;

    /// The forecast page with the note of the mark of a place that gets no
    /// alerts closed, as the popup opens, under the most height that the
    /// page with no day pressed and no hour selected gives.
    pub(in crate::applet) fn forecast_page(shown: ForecastView) -> Element<'static, Message> {
        let cap = cap_of(&shown);
        forecast_page_with(shown, MarkNote::START, 0.0, cap)
    }

    /// The header as the page draws it, with the place name wrapped within
    /// the width, in a popup of its least width.
    pub(in crate::applet) fn header(
        shown: &Header,
        unsupported: Option<&Unsupported>,
        note: MarkNote,
    ) -> Element<'static, Message> {
        let room = POPUP_WIDTH - 2.0 * POPUP_PADDING;
        header_with(shown, unsupported, note, Wrapping::Word, room)
    }

    /// The most height of the popup for `shown`, measured from the same
    /// page with no day pressed and no hour selected, at its width. A page
    /// with a day pressed keeps the hours of that day here, where the
    /// applet measures the hours ahead; the tests that need the exact
    /// height take it through the applet.
    pub(in crate::applet) fn cap_of(shown: &ForecastView) -> f32 {
        let mut plain = shown.clone();
        plain.pressed = None;
        plain.daily_text = None;
        plain.hour_text = None;
        for hour in &mut plain.hourly {
            hour.selected = false;
        }
        popup_cap(&plain, popup_width(shown))
    }

    /// The texts of a drawn page, in the order of the widget tree.
    fn drawn(page: Element<'static, Message>) -> Vec<String> {
        texts_in(page, CONTENT_WIDTH)
            .into_iter()
            .map(|text| text.content)
            .collect()
    }

    // The forecast page, its card of the conditions, the card of the hours
    // and the card of the days are drawn with the fonts of the test system. The glyphs of every text stay inside the box of the
    // text's own lines, and no two texts cover the same pixels. The 46 px
    // temperature is the text that once ran down over the condition under
    // it, when its line was the fixed line of a 14 px body text.
    #[test]
    fn no_text_of_the_forecast_page_is_drawn_over_another() {
        use crate::applet::tests::assert_no_text_over_another;

        let mut shown = denver_page();
        shown.menu = true;
        assert_no_text_over_another(forecast_page(shown.clone()), CONTENT_WIDTH);
        let current = shown
            .current
            .clone()
            .expect("the Denver page has conditions");
        assert_no_text_over_another(conditions_card(&current), CONTENT_WIDTH);
        assert_no_text_over_another(hours_card(&shown), CONTENT_WIDTH);
        assert_no_text_over_another(days_card(&shown), CONTENT_WIDTH);
        assert_no_text_over_another(hero_row(&current), CONTENT_WIDTH);
    }

    // A column of the row of the days, for a day with no bar, at the width
    // that a fifth of a card's content leaves, is laid out as the mocks draw
    // it: the day's name at the top and the chance at the bottom with no
    // room of their own, 4 px above and under the icon, the track 8 px under
    // the high and the low, and the chance 4 px under the track.
    #[test]
    fn a_day_of_the_row_has_room_around_its_icon_and_its_bar() {
        use crate::applet::tests::{layout_in, leaves};

        let mut day = denver_page().daily[0].clone();
        day.bar = None;
        day.precipitation = Some("40%".to_owned());
        let node = layout_in(day_column(&day), 76.8);
        let parts = leaves(&node);
        let [name, icon, high, low, track, chance] = parts[..] else {
            panic!("{parts:?}");
        };
        let bottom = |part: cosmic::iced::Rectangle| part.y + part.height;
        assert_eq!(name.y, 0.0, "{parts:?}");
        assert_eq!(icon.y, bottom(name) + DAY_ICON_MARGIN, "{parts:?}");
        assert_eq!(icon.height, f32::from(DAY_ICON));
        let high_low = high.y.min(low.y);
        assert_eq!(high_low, bottom(icon) + DAY_ICON_MARGIN, "{parts:?}");
        let under = bottom(high).max(bottom(low));
        assert_eq!(track.y, under + BAR_ABOVE, "{parts:?}");
        assert_eq!(track.height, BAR_HEIGHT);
        assert_eq!(chance.y, bottom(track) + BAR_BELOW, "{parts:?}");
        assert_eq!(node.bounds().height, bottom(chance));
    }

    /// A tooltip as it is drawn: its box and its words.
    #[derive(Debug)]
    pub(in crate::applet) struct ShownTooltip {
        pub(in crate::applet) bounds: cosmic::iced::Rectangle,
        pub(in crate::applet) words: Vec<String>,
    }

    /// What a pointer brings up that comes to rest on the middle of the
    /// part `part` of `element`, laid out `width` wide, and stays there for
    /// `rest`: the tooltip, if one shows, as the toolkit asks the element
    /// again when the redraw that a tooltip asks for comes. Also the
    /// messages that the pointer sent, which should be none.
    pub(in crate::applet) fn tooltip_after_rest(
        element: impl Fn() -> Element<'static, Message>,
        width: f32,
        part: usize,
        rest: std::time::Duration,
    ) -> (Option<ShownTooltip>, usize) {
        use crate::applet::tests::{layout_in, leaves};
        use cosmic::iced::advanced::graphics::text::Text;
        use cosmic::iced::core::widget::Tree;
        use cosmic::iced::core::{Event, Point, Size, Vector, clipboard, layout, mouse, renderer};

        let parts = leaves(&layout_in(element(), width));
        let target = parts[part];
        let at = Point::new(
            target.x + target.width / 2.0,
            target.y + target.height / 2.0,
        );
        let mut element = element();
        let mut tree = Tree::new(element.as_widget());
        let mut renderer = crate::applet::test_page::renderer();
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let viewport = cosmic::iced::Rectangle::with_size(Size::new(1000.0, 1000.0));
        let mut messages = Vec::new();
        let mut moved = |tree: &mut Tree, element: &mut Element<'static, Message>| {
            let mut shell = cosmic::iced::core::Shell::new(&mut messages);
            element.as_widget_mut().update(
                tree,
                &Event::Mouse(mouse::Event::CursorMoved { position: at }),
                layout::Layout::new(&node),
                mouse::Cursor::Available(at),
                &renderer,
                &mut clipboard::Null,
                &mut shell,
                &viewport,
            );
        };
        moved(&mut tree, &mut element);
        std::thread::sleep(rest);
        moved(&mut tree, &mut element);

        let theme = cosmic::Theme::dark();
        let shown = element
            .as_widget_mut()
            .overlay(
                &mut tree,
                layout::Layout::new(&node),
                &renderer,
                &viewport,
                Vector::ZERO,
            )
            .map(|mut overlay| {
                let laid_out = overlay.as_overlay_mut().layout(&renderer, viewport.size());
                let style = renderer::Style {
                    icon_color: Color::WHITE,
                    text_color: Color::WHITE,
                    scale_factor: 1.0,
                };
                overlay.as_overlay().draw(
                    &mut renderer,
                    &theme,
                    &style,
                    layout::Layout::new(&laid_out),
                    mouse::Cursor::Available(at),
                );
                // The overlays of a widget tree come as groups that span
                // the whole window; the tooltip's box is the first node in
                // them that does not.
                let mut tooltip = &laid_out;
                while tooltip.bounds().size() == viewport.size()
                    && let Some(inner) = tooltip.children().first()
                {
                    tooltip = inner;
                }
                (tooltip.bounds(), ())
            });
        let shown = shown.map(|(bounds, ())| {
            let mut words = Vec::new();
            for layer in renderer.layers() {
                for drawn in layer.text.iter().flat_map(|item| item.as_slice()) {
                    if let Text::Paragraph { paragraph, .. } = drawn
                        && let Some(paragraph) = paragraph.upgrade()
                    {
                        let lines = paragraph.buffer().lines.iter().map(|line| line.text());
                        words.push(lines.collect::<Vec<_>>().join("\n"));
                    }
                }
            }
            ShownTooltip { bounds, words }
        });
        (shown, messages.len())
    }

    // A pointer that rests on a day's icon for the 100 ms of the panel's
    // tooltip brings up a tooltip with the name of the day's condition,
    // 4 px under the icon; checked again at once, with no rest, there is
    // none yet. The check of "none yet" waits no real time, so that a test
    // machine that stalls under load cannot carry it past the delay. A
    // pointer that rests as long as the delay on the day's name, its high,
    // its low, its bar or its chance brings up nothing, so only the icon is
    // wrapped. The pointer sends no message, since the tooltip is no press
    // target and changes nothing.
    #[test]
    fn only_a_day_icon_shows_its_condition_under_it_after_a_rest() {
        crate::i18n::testing::english();
        use crate::applet::tests::{layout_in, leaves};
        use std::time::Duration;

        let mut day = denver_page().daily[0].clone();
        day.bar = None;
        day.precipitation = Some("40%".to_owned());
        assert_eq!(day.icon, "mostly_clear-day.svg");
        assert_eq!(day.tooltip, "Mostly clear");
        let column = || day_column(&day);
        let parts = leaves(&layout_in(column(), 76.8));
        // The day's name, its icon, the high, the low, the empty track and
        // the chance.
        assert_eq!(parts.len(), 6, "{parts:?}");
        let icon = parts[1];
        assert_eq!((icon.width, icon.height), (42.0, 42.0));

        let (early, sent) = tooltip_after_rest(column, 76.8, 1, Duration::ZERO);
        assert!(early.is_none(), "{early:?}");
        assert_eq!(sent, 0);
        let (late, sent) = tooltip_after_rest(column, 76.8, 1, Duration::from_millis(120));
        let late = late.expect("the tooltip shows after the rest");
        assert_eq!(late.words, ["Mostly clear"]);
        assert_eq!(late.bounds.y, icon.y + icon.height + 4.0, "{late:?}");
        assert_eq!(sent, 0);

        for part in [0, 2, 3, 4, 5] {
            let (shown, sent) = tooltip_after_rest(column, 76.8, part, Duration::from_millis(120));
            assert!(shown.is_none(), "part {part}: {shown:?}");
            assert_eq!(sent, 0);
        }
    }

    // An hour's column stands 200 px down, so that the room above it can
    // hold a tooltip. A pointer that rests for the 100 ms of the panel's
    // tooltip on any part of the column, its time, icon, temperature or
    // chance, brings up one tooltip with the hour's short forecast, which
    // ends 4 px above the column's top; checked at once, with no rest,
    // there is none yet. The pointer sends no message, since the tooltip is
    // no press target and changes nothing. The column's own parts carry no
    // tooltip of their own: there is one, and the whole column is its
    // hover area.
    #[test]
    fn an_hour_shows_its_short_forecast_above_its_column_after_a_rest() {
        use crate::applet::tests::{layout_in, leaves};
        use std::time::Duration;

        let page = denver_page();
        let hour = page.hourly[3].clone();
        assert!(!hour.tooltip.trim().is_empty(), "{hour:?}");
        let above = 200.0;
        let column = || -> Element<'static, Message> {
            widget::column![
                widget::Space::new().height(Length::Fixed(above)),
                hour_button(&hour, HOUR_COLUMN),
            ]
            .into()
        };
        let width = 60.0;
        let parts = leaves(&layout_in(column(), width));
        let hour_parts: Vec<usize> = (0..parts.len()).filter(|&i| parts[i].y >= above).collect();
        assert!(hour_parts.len() > 2, "{parts:?}");

        let (early, sent) = tooltip_after_rest(column, width, hour_parts[0], Duration::ZERO);
        assert!(early.is_none(), "{early:?}");
        assert_eq!(sent, 0);
        for part in hour_parts {
            let (shown, sent) = tooltip_after_rest(column, width, part, Duration::from_millis(120));
            let shown = shown.unwrap_or_else(|| panic!("part {part}: no tooltip"));
            assert_eq!(
                shown.words,
                std::slice::from_ref(&hour.tooltip),
                "part {part}"
            );
            let bottom = shown.bounds.y + shown.bounds.height;
            assert!(
                (bottom - (above - 4.0)).abs() <= 0.5,
                "part {part}: {shown:?}"
            );
            assert_eq!(sent, 0);
        }
        let (alone, _) =
            tooltip_after_rest(|| hour_column(&hour), width, 0, Duration::from_millis(120));
        assert!(alone.is_none(), "{alone:?}");
    }

    // A header taller than one line, as when a long place name or warning
    // wraps, stands in a fixed space above a body far taller than the
    // popup: the popup is at its largest height, and the menu is laid out
    // whole and ends inside the padding. With a short body the popup is as
    // tall as its parts.
    #[test]
    fn a_wrapped_header_keeps_the_menu_in_view() {
        let space = |height: f32| -> Element<'static, Message> {
            widget::Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(height))
                .into()
        };
        let header = 120.0;
        let room = menu_height(&cosmic::theme::spacing());
        for body in [2000.0, 100.0] {
            let page = forecast_layout(
                space(header),
                space(body),
                space(room),
                room,
                POPUP_MAX_HEIGHT,
            );
            let (size, menu) = popup_layout(page);
            assert_eq!(menu.height, room, "{body}");
            assert_eq!(menu.y + menu.height, size.height - POPUP_PADDING, "{body}");
            let content = header + body + room + 2.0 * POPUP_PADDING;
            assert_eq!(size.height, content.min(POPUP_MAX_HEIGHT), "{body}");
        }
    }

    // The forecast page with a model, after a round whose answer could not
    // be read, for a place with a long name: the warning line and the
    // place line are long enough to wrap in the popup's width, and the
    // menu, as tall as its row of buttons under the divider, is laid out
    // whole within the popup's largest height. That height and the width are
    // measured from the page, as the applet measures them, and are not fixed
    // numbers: when the theme's font is not installed, the system draws the
    // texts in another font, and one with taller lines makes the popup
    // taller. A page built for that height but laid out in a lower popup
    // would have its menu squeezed, which the applet never does.
    #[test]
    fn the_menu_stays_in_view_with_a_long_warning() {
        crate::i18n::testing::english();
        let model = crate::provider::sample_model();
        let error = crate::provider::ProviderError::Data("unreadable".to_owned());
        let shown = popup::forecast_view(&popup::Inputs {
            model: Some(&model),
            place_name: Some("Llanfairpwllgwyngyll, Isle of Anglesey, Wales, United Kingdom"),
            place: Some("53.22,-4.20"),
            error: Some(&error),
            ..crate::test_inputs::page_inputs(model.now)
        });
        assert!(shown.menu);
        assert_eq!(
            shown.header.warning.as_deref(),
            Some("The weather service sent an answer that could not be read")
        );
        let (width, cap) = (popup_width(&shown), cap_of(&shown));
        let (size, menu) = popup_layout_under(forecast_page(shown), width, cap);
        assert_eq!(size.height, cap);
        assert_eq!(menu.height, menu_height(&cosmic::theme::spacing()));
        assert_eq!(menu.y + menu.height, cap - POPUP_PADDING);
    }

    // The drawn forecast page of the recorded Denver forecast, collapsed:
    // the headings `Next 24 hours` and `Next 7 days` of the earlier popup
    // are not drawn as they were, the cards of the hours and of the days
    // ahead have their heading lines in capitals, and the page ends with
    // the two menu entries in order. `Now` is drawn once, as the time of
    // the first hour, and no longer as a heading of its own. With no
    // forecast and the alerts of Ocean Shores, the alert block comes first
    // under the place line, then the one card with its text, then the menu.
    #[test]
    fn the_page_is_a_body_of_cards_with_the_menu_after_it() {
        crate::i18n::testing::english();
        let shown = denver_page();
        let texts = drawn(forecast_page(shown.clone()));
        for heading in ["Next 24 hours", "Next 7 days"] {
            assert!(!texts.iter().any(|t| t == heading), "{heading}: {texts:?}");
        }
        assert_eq!(shown.hourly[0].time, popup::NOW);
        assert_eq!(texts.iter().filter(|t| *t == popup::NOW).count(), 1);
        assert!(texts.iter().any(|t| t == "NEXT 24 HOURS"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "5 DAYS"), "{texts:?}");
        assert_eq!(texts[texts.len() - 2..], ["Settings", "About Sundog"]);

        let without = page_with_alerts(None);
        let message = without.message.clone().unwrap();
        let first_title = without.alerts.cards[0].title.clone();
        let texts = drawn(forecast_page(without));
        let at = |text: &str| texts.iter().position(|t| t == text);
        // The place line of the header comes before the body.
        assert_eq!(at("46.97,-124.16"), Some(0), "{texts:?}");
        assert_eq!(at(&first_title), Some(1), "{texts:?}");
        assert_eq!(at(&message), Some(texts.len() - 3), "{texts:?}");
        assert_eq!(texts[texts.len() - 2..], ["Settings", "About Sundog"]);
    }

    // The tiles of the conditions card name glyphs that are built in, and
    // each of the 18 glyph files under `data/icons/glyphs/` is built in
    // once, byte for byte equal to its file of the test data, with no
    // other file in the folder. Every glyph is drawn as a symbolic icon,
    // so that it takes the colour of its style: `glyph`, which every page
    // draws its glyphs with, makes the icon from `glyph_handle` alone.
    #[test]
    fn every_glyph_is_its_file_of_the_test_data_and_drawn_symbolic() {
        let names: BTreeSet<&str> = glyphs::ALL.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), 18);
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/data/icons/glyphs");
        let expected: BTreeSet<String> = names
            .iter()
            .map(|name| format!("{name}-symbolic.svg"))
            .collect();
        assert_eq!(BTreeSet::from_iter(names_in(folder)), expected);
        for (name, bytes) in glyphs::ALL {
            let path = crate::testing::overlay(&format!("icons/glyphs/{name}-symbolic.svg"));
            assert_eq!(std::fs::read(path).unwrap(), bytes, "{name}");
            assert!(glyph_handle(bytes).symbolic, "{name}");
        }
        for (_, glyph, _) in popup::MENU {
            assert!(glyphs::bytes(glyph).is_some(), "{glyph}");
        }
        for tile in denver_page().current.unwrap().tiles {
            assert!(glyphs::bytes(tile.glyph).is_some(), "{}", tile.glyph);
        }
    }

    // A glyph name that no built-in glyph has, looked up in a debug build:
    // the lookup stops with a message that names it, so a misspelt name
    // fails the tests that draw it rather than draw nothing.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "no built-in glyph is named no-such-glyph")]
    fn an_unknown_glyph_name_stops_a_debug_build() {
        glyph_bytes("no-such-glyph");
    }

    // With the dark and the light theme of libcosmic, a card has the
    // background, the text colour and the small corner radius of the
    // theme's primary container, a 1 px border that is seen only under the
    // pointer, in the container's divider colour; a tile has the
    // container's component colour and the small corner radius, and the
    // track of a bar the same colour with the bar's own 2 px radius; the
    // warning line takes the theme's warning colour, a heading button its
    // accent colour, and the divider over the menu the divider colour of
    // the background. The muted style is the text colour at alpha 0.7. The
    // two themes give different colours.
    #[test]
    fn the_cards_and_their_texts_take_the_colours_of_the_theme() {
        let mut cards = BTreeSet::new();
        for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
            let colours = theme.cosmic();
            let primary = colours.primary(theme.transparent);
            let radius: cosmic::iced::border::Radius = colours.corner_radii.radius_s.into();

            let plain = card_style(&theme, false);
            let background = Background::Color(primary.base.into());
            assert_eq!(plain.background, Some(background));
            assert_eq!(plain.text_color, Some(primary.on.into()));
            assert_eq!(plain.border.radius, radius);
            assert_eq!(plain.border.width, CARD_BORDER);
            assert_eq!(plain.border.color.a, 0.0);
            let hovered = card_style(&theme, true);
            assert_eq!(hovered.border.color, primary.divider.into());
            assert_eq!(hovered.border.width, CARD_BORDER);
            cards.insert(format!("{background:?}"));

            let tile = tile_style(&theme);
            let component = Background::Color(primary.component.base.into());
            assert_eq!(tile.background, Some(component));
            assert_eq!(tile.border.radius, radius);
            assert_ne!(tile.background, plain.background);
            let track = track_style(&theme);
            assert_eq!(track.background, Some(component));
            assert_eq!(track.border.radius, BAR_RADIUS.into());

            let warning: Color = colours.warning_color().into();
            assert_eq!(warning_text(&theme).color, Some(warning));
            let accent_colour: Color = colours.accent_color().into();
            assert_eq!(accent_text(&theme).color, Some(accent_colour));
            assert_eq!(
                divider_style(&theme).background,
                Some(Background::Color(colours.bg_divider().into()))
            );
            let text = on_background(&theme);
            let muted_colour = muted(&theme);
            assert_eq!(muted_colour, Color { a: 0.7, ..text });
        }
        assert_eq!(cards.len(), 2, "the dark and the light card are alike");
    }

    // A day whose range starts a fifth of the way along the track and ends
    // three tenths before its end, laid out 216 px wide: the track is the
    // 200 px between the insets of 8 px, and the bar covers it from 40 px to
    // 140 px, with the free part of 40 px before it and of 60 px after it.
    // A bar with its free parts the wrong way round starts at 60 px.
    #[test]
    fn the_bar_of_a_day_covers_its_range_of_the_track() {
        let bar = Bar {
            left: 0.2,
            right: 0.3,
        };
        let node = crate::applet::tests::layout_in(bar_track(Some(bar)), 216.0);
        let track = node.children()[0].bounds();
        assert_eq!((track.x, track.width), (BAR_INSET, 200.0));
        let row = &node.children()[0].children()[0];
        let parts: Vec<_> = row.children().iter().map(|part| part.bounds()).collect();
        let [before, under, after] = parts[..] else {
            panic!("{parts:?}");
        };
        assert_eq!((before.x, before.width), (0.0, 40.0));
        assert_eq!((under.x, under.width), (40.0, 100.0));
        assert_eq!((after.x, after.width), (140.0, 60.0));
    }

    // With libcosmic's dark and light themes, a column that is not pressed
    // has nothing behind it, and the pressed day's column has the theme's
    // accent colour at alpha 0.16 on the dark theme and 0.10 on the light
    // one, a border of 1 px in the accent colour itself, and corners of
    // 10 px.
    #[test]
    fn the_pressed_day_is_marked_in_the_accent_colour_of_the_theme() {
        for (theme, alpha) in [
            (cosmic::Theme::dark(), 0.16),
            (cosmic::Theme::light(), 0.10),
        ] {
            assert_eq!(
                pressed_day_style(&theme, false),
                container::Style::default()
            );
            let line = accent(&theme);
            let style = pressed_day_style(&theme, true);
            assert_eq!(
                style.background,
                Some(Background::Color(Color { a: alpha, ..line }))
            );
            assert_eq!(style.border.color, line);
            assert_eq!(style.border.width, 1.0);
            assert_eq!(style.border.radius, 10.0.into());
        }
        assert_ne!(
            accent(&cosmic::Theme::dark()),
            accent(&cosmic::Theme::light())
        );
    }
}
