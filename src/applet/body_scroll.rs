//! The vertical scroll of the forecast page's body.
//!
//! A press on a day opens the day's text part under the row of the days,
//! and a press on an hour opens the hour's card under the hours card. Both
//! open low in the body, where they can open out of view. The body then
//! scrolls by the least amount that brings the new part into view, at
//! once and never upward. When the forecast page comes back from another
//! page of the popup, it is built anew, so its body is put back at the
//! offset it had when the user left it.

use std::sync::LazyLock;

use cosmic::iced::core::widget::{Id, Operation, operation};
use cosmic::iced::core::{Rectangle, Vector};
use cosmic::iced::runtime::{Action, task};
use cosmic::iced::widget::scrollable::{self, AbsoluteOffset};

/// The id of the scrollable that holds the forecast page's body.
pub(super) static BODY: LazyLock<Id> = LazyLock::new(|| Id::new("sundog-forecast-body"));

/// The id of the container that holds a pressed day's text part, from the
/// bottom edge of the row of the days to the bottom of its last line.
pub(super) static TEXT_PART: LazyLock<Id> = LazyLock::new(|| Id::new("sundog-day-text"));

/// The body's offset that brings a newly opened part, the day's text part
/// or the hour's card, into view, in logical pixels.
///
/// `offset` is the body's offset now, `view` the height of the part of the
/// popup that the body scrolls in, and `top` and `bottom` the edges of the
/// part within the body's content. A part that fits in the view gets its
/// bottom at the bottom of the view; a taller one gets its top at the top
/// of the view, so that its first lines are read first. A part already in
/// view moves nothing, and the body never scrolls up, so that what the
/// user scrolled to stays above the part.
pub(super) fn offset_into_view(offset: f32, view: f32, top: f32, bottom: f32) -> f32 {
    offset.max(top.min(bottom - view))
}

/// The task that scrolls the body so that the pressed day's text part is
/// in view, by `offset_into_view`. It runs on the page as laid out after
/// the press, when the text part has its place and the popup its height.
pub(super) fn bring_text_into_view<T>() -> cosmic::iced::Task<T> {
    task::effect(Action::widget(BringIntoView::new(&TEXT_PART, 0.0, 0.0)))
}

/// The task that scrolls the body so that the selected hour's card is in
/// view, by `offset_into_view`, after a press on a column. The part to show
/// runs from the tip of the card's point, which stands above the card's top
/// edge, to the bottom of the card's last line of text, which is the
/// card's padding above its bottom edge.
pub(super) fn bring_hour_into_view<T>() -> cosmic::iced::Task<T> {
    task::effect(Action::widget(BringIntoView::new(
        &super::forecast::HOUR_CARD,
        super::forecast::hour_point_reach(),
        super::forecast::CARD_PADDING,
    )))
}

/// The task that sets the body's offset to `y`, at once. The scrollable
/// keeps the offset within its content, so a body that has become shorter
/// stands at its end.
pub(super) fn scroll_body_to<T>(y: f32) -> cosmic::iced::Task<T> {
    scrollable::scroll_to(
        BODY.clone(),
        AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}

/// The walk that finds the container `target` and then the body around
/// it. A scrollable is met after the widgets inside it, so the target is
/// known when the body is reached. The part to show reaches `above` past
/// the target's top edge and stops `inside` short of its bottom edge.
struct BringIntoView {
    target: &'static Id,
    above: f32,
    inside: f32,
    /// The part to show, once the walk has found the target.
    part: Option<Rectangle>,
}

impl BringIntoView {
    fn new(target: &'static Id, above: f32, inside: f32) -> Self {
        Self {
            target,
            above,
            inside,
            part: None,
        }
    }
}

impl<T> Operation<T> for BringIntoView {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(self.target) {
            self.part = Some(Rectangle {
                y: bounds.y - self.above,
                height: bounds.height + self.above - self.inside,
                ..bounds
            });
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        let Some(part) = self.part.filter(|_| id == Some(&*BODY)) else {
            return;
        };
        // The layout places the content at the top of the body however far
        // it is scrolled, so the part's edges within the content are its
        // distance from the content's top.
        let top = part.y - content_bounds.y;
        let bottom = top + part.height;
        let new = offset_into_view(translation.y, bounds.height, top, bottom);
        if new > translation.y {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(new),
            });
        }
    }
}

#[cfg(test)]
#[path = "body_scroll_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hour_layout_tests.rs"]
mod hour_layout_tests;
