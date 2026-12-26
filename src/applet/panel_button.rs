//! The drawing of the panel button: its size, its icon and text, and the
//! icon files and the colour of content on the background that the button
//! is drawn with, which the popup's views use as well.

use std::rc::Rc;

use cosmic::iced::{Alignment, Color};
use cosmic::widget;
use cosmic::{Element, theme};

use super::{Message, button_class};
use crate::panel::{Anchor, Metrics, TextStyle};
use crate::view;
use crate::window::{self as applet_window, Layout, SPACING};

/// The panel button for the panel sizes `metrics`: its content, centred,
/// inside the paddings, pressed to open or close the popup.
pub(super) fn panel_button(
    anchor: Anchor,
    metrics: Metrics,
    shown: &view::Panel,
    marked: Option<widget::icon::Handle>,
) -> widget::Button<'static, Message> {
    let drawn = drawn_metrics(metrics, shown, marked.is_some());
    let content = button_content(applet_window::layout(anchor), drawn, shown, marked);
    let (horizontal, vertical) = applet_window::button_padding(anchor, drawn);
    widget::button::custom(
        widget::container(content)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .padding([vertical, horizontal])
    .class(button_class())
    // The popup toggles on the press, not on the release.
    .on_press_down_with_rectangle(|_, bounds| Message::Pressed(bounds))
}

/// The icon size and paddings that the button is drawn with. A weather
/// file, plain or in its frame with the alert badge, has an empty margin
/// round its drawing, so it is drawn past the icon box and takes that room
/// from the paddings; the large "!" is drawn the same way, so that it
/// stands as tall as it can. The theme's symbolic warning icon fills its
/// box as it is, so it keeps the box and the paddings. Either way the
/// button has the same size, and a mark that blinks on the warning icon
/// does not make the button jump.
pub(super) fn drawn_metrics(metrics: Metrics, shown: &view::Panel, marked: bool) -> Metrics {
    match (marked, shown.icon) {
        (true, _) | (false, view::Icon::File(_)) => metrics.for_weather_file(),
        (false, view::Icon::Theme(_)) => metrics,
    }
}

/// What the panel button holds: the weather icon and the text, `SPACING`
/// apart. On a panel along the top or bottom they stand in a row; on a
/// panel at the side, in a column, the text under the icon. An active alert
/// adds no part: with `marked`, the weather icon is drawn from that handle,
/// its frame with the alert badge or the large "!" of an alert, at the same
/// size, so the button keeps its size and its layout.
pub(super) fn button_content(
    layout: Layout,
    metrics: Metrics,
    shown: &view::Panel,
    marked: Option<widget::icon::Handle>,
) -> Element<'static, Message> {
    let weather_icon: Element<'static, Message> = match (marked, shown.icon) {
        (Some(handle), _) => widget::icon::icon(handle).size(metrics.icon).into(),
        (None, view::Icon::File(name)) => file_icon(name, metrics.icon),
        (None, view::Icon::Theme(name)) => widget::icon::from_name(name)
            .symbolic(true)
            .size(metrics.icon)
            .icon()
            .class(on_background_icon())
            .into(),
    };
    let items: Vec<Element<'static, Message>> = vec![
        weather_icon,
        styled_text(metrics.text, shown.text.clone()).into(),
    ];
    match layout {
        Layout::Row => widget::row::with_children(items)
            .spacing(SPACING)
            .align_y(Alignment::Center)
            .into(),
        Layout::Column => widget::column::with_children(items)
            .spacing(SPACING)
            .align_x(Alignment::Center)
            .into(),
    }
}

/// One of sundog's icon files at `size` pixels, from the bytes built into
/// the binary. It is drawn as a colour icon, with no colour of the theme
/// laid over it, so that its own colours stay on a light and a dark panel.
pub(super) fn file_icon(name: &'static str, size: u16) -> Element<'static, Message> {
    widget::icon::icon(widget::icon::from_svg_bytes(icon_bytes(name)))
        .size(size)
        .into()
}

/// The bytes of the built-in icon file `name`, or none for a name that is
/// not built in. Every name the view gives is one of the built-in files,
/// which a test checks; an empty image is still better than a panic in the
/// panel.
pub(super) fn icon_bytes(name: &str) -> &'static [u8] {
    crate::icons::bytes(name).unwrap_or_default()
}

/// The text of the button in the style that fits the panel's size.
pub(super) fn styled_text(style: TextStyle, text: String) -> widget::Text<'static, cosmic::Theme> {
    match style {
        TextStyle::Body => widget::text::body(text),
        TextStyle::Title4 => widget::text::title4(text),
        TextStyle::Title3 => widget::text::title3(text),
        TextStyle::Title2 => widget::text::title2(text),
    }
}

/// Symbolic icons take the theme's colour for content on the background, as
/// the text does, so that both stay readable on a dark or light panel.
pub(super) fn on_background_icon() -> theme::Svg {
    theme::Svg::Custom(Rc::new(|theme: &cosmic::Theme| {
        cosmic::iced::widget::svg::Style {
            color: Some(on_background(theme)),
        }
    }))
}

/// The theme's colour for content on the background, which the button's
/// text and icons are drawn in.
pub(super) fn on_background(theme: &cosmic::Theme) -> Color {
    theme.cosmic().background(theme.transparent).on.into()
}
