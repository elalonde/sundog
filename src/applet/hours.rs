//! The strip of the hours on the forecast page: the hours card, with one
//! column for each hour in a row that scrolls sideways, the card of the
//! selected hour with the point that ties it to its column, and the scroll
//! of the strip, which follows the keyboard focus and moves to the hours
//! of a pressed day or back to its left end.

use std::sync::LazyLock;

use cosmic::iced::widget::{container, scrollable};
use cosmic::iced::{Alignment, Background, Length};
use cosmic::widget;
use cosmic::{Element, theme};

use super::buttons;
use super::forecast::{
    CARD_PADDING, CARD_SPACING, DAY_MARK_LINE, HEADING_CHEVRON, HEADING_CHEVRON_GAP, HEADING_SIZE,
    HOUR_GAP, HOUR_ICON, HOUR_ICON_MARGIN, HOUR_POINT_ROOM, HOUR_POINT_SIDE, HOUR_TEMPERATURE_SIZE,
    HOUR_TEXT_SIZE, HOUR_TIME_SIZE, HOUR_TITLE_BELOW, HOUR_TITLE_SIZE, HOUR_TOOLTIP_GAP,
    HOUR_TOOLTIP_POSITION, NOTE_SIZE, SCROLLBAR_GAP, accent, accent_text, card, chance_line,
    heading_line, hour_column_width, muted_line, point_fill, popup_tooltip, pressed_day_style,
};
use super::measure::{text_at, text_in};
use super::{Message, card_text, file_icon};
use crate::hour_text::HourText;
use crate::icons::glyphs;
use crate::popup::{self, ForecastView, HourView};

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
pub(super) fn hours_with_text(
    shown: &ForecastView,
    hours_offset: f32,
) -> Element<'static, Message> {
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
pub(super) fn half_diagonal(side: f32) -> f32 {
    side * std::f32::consts::FRAC_1_SQRT_2
}

/// The corners of a square turned by 45° with its centre at `centre` and
/// each corner `half` from it, from the left one clockwise.
pub(super) fn turned_square(centre: cosmic::iced::Point, half: f32) -> [cosmic::iced::Point; 4] {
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
pub(super) fn square_path(corners: [cosmic::iced::Point; 4]) -> cosmic::iced::widget::canvas::Path {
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
    use crate::applet::buttons::forward_to_child;
    use cosmic::iced::core::widget::{Tree, tree};
    use cosmic::iced::core::{Clipboard, Event, Layout, Rectangle, Shell, Widget, mouse};

    impl Widget<Message, cosmic::Theme, cosmic::Renderer> for FollowFocus {
        // Everything but the scroll after the focus is the strip's own; its
        // accessibility tree, with every column, goes on as it is.
        forward_to_child!(strip, Message;
            size, size_hint, layout, draw, children, diff, operate, a11y_nodes,
            mouse_interaction, overlay);

        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<FocusSeen>()
        }

        fn state(&self) -> tree::State {
            tree::State::new(FocusSeen::default())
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
