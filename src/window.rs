//! How the applet's window becomes a panel applet.
//!
//! The panel embeds the applet's one window. To fit there, the window has no
//! frame and no header bar, a transparent background, and a size that
//! follows its content, the panel button. Popups of the window, such as the
//! tooltip, open beside the button on the side away from the panel edge.
//! The functions here compute those settings from what the panel told the
//! applet at start (the `panel` module), so that the tests can check them
//! without a display.

use cosmic::Core;
use cosmic::cctk::sctk::reexports::protocols::xdg::shell::client::xdg_positioner::{
    Anchor as EdgeAnchor, ConstraintAdjustment, Gravity,
};
use cosmic::iced::runtime::platform_specific::wayland::popup::{SctkPopupSettings, SctkPositioner};
use cosmic::iced::{Limits, Rectangle, Size, window};

use crate::panel::{Anchor, Background, Metrics, PanelInputs};

/// The space between the icon and the text in the panel button, and the gap
/// between the button and a popup that opens from it, in logical pixels.
pub const SPACING: u16 = 4;

/// The positioner may slide the popup along both axes and flip it to the
/// other side of the button when it would leave the screen. It never
/// resizes the popup to fit.
pub const CONSTRAINT_ADJUSTMENT: u32 = ConstraintAdjustment::SlideX.bits()
    | ConstraintAdjustment::SlideY.bits()
    | ConstraintAdjustment::FlipX.bits()
    | ConstraintAdjustment::FlipY.bits();

/// The least width and height of the window and of its popups, in logical
/// pixels, whose sizes otherwise follow their content. It keeps a side from
/// reaching zero before the content is measured: the Wayland positioner of
/// a popup refuses a size of zero.
const LEAST_SIDE: f32 = 1.0;

/// The size limits of a surface whose size follows its content.
fn content_limits() -> Limits {
    Limits::NONE.min_width(LEAST_SIDE).min_height(LEAST_SIDE)
}

/// The settings of the main window that libcosmic applies when it opens it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSettings {
    /// The first size, before the content asks for its own.
    pub size: Size,
    pub transparent: bool,
    /// When on, libcosmic asks the compositor for no frame around the window.
    pub client_decorations: bool,
    /// Whether the compositor may let the user resize the window. The
    /// start settings cannot carry it, so the applet sends it to the
    /// window once the window exists.
    pub resizable: bool,
    /// The width in pixels of the band along each edge where the pointer
    /// takes a resize shape and a press starts a resize. It must be
    /// `Some(0.0)`, not `None`: libcosmic leaves iced's band of 8 pixels in
    /// place when it is given no width, and the panel button then loses
    /// every press near its edges to a resize request that the panel
    /// ignores. Marking the window not resizable does not remove the band.
    pub resize_border: Option<f64>,
    pub exit_on_close: bool,
}

/// The settings of the applet's window for these panel inputs.
pub fn window_settings(inputs: &PanelInputs) -> WindowSettings {
    let metrics = inputs.size.metrics();
    let (horizontal, vertical) = button_padding(inputs.anchor, metrics);
    let icon = f32::from(metrics.icon);
    WindowSettings {
        size: Size::new(
            icon + 2.0 * f32::from(horizontal),
            icon + 2.0 * f32::from(vertical),
        ),
        transparent: true,
        client_decorations: true,
        resizable: false,
        resize_border: Some(0.0),
        exit_on_close: true,
    }
}

/// The libcosmic settings that start the application with this window.
/// libcosmic's fields cannot be read back, so every value of the window
/// comes from `window_settings`, which the tests check. `resizable` is the
/// one value of the window that these settings leave out.
pub fn app_settings(inputs: &PanelInputs) -> cosmic::app::Settings {
    let window = window_settings(inputs);
    cosmic::app::Settings::default()
        .size(window.size)
        .size_limits(content_limits())
        .resizable(window.resize_border)
        .client_decorations(window.client_decorations)
        .transparent(window.transparent)
        .exit_on_close(window.exit_on_close)
        .theme(theme(inputs.background))
}

/// Turn off what libcosmic draws around an application's content: the
/// header bar with its buttons, the rounded corners and the page template.
/// The app type makes libcosmic use the theme's settings for applets.
pub fn make_applet_core(core: &mut Core) {
    core.window.show_headerbar = false;
    core.window.show_maximize = false;
    core.window.show_minimize = false;
    core.window.use_template = false;
    core.window.sharp_corners = true;
    core.set_app_type(cosmic::core::AppType::Applet);
}

/// Which of libcosmic's themes the applet uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Dark,
    Light,
    /// The dark or light theme, as the system is set.
    System,
}

/// A panel with a forced dark or light background gets the matching theme,
/// so that the button's text stays readable on it. A panel that uses the
/// theme's background, or a colour of its own, follows the system.
pub fn theme_choice(background: Background) -> ThemeChoice {
    match background {
        Background::Dark => ThemeChoice::Dark,
        Background::Light => ThemeChoice::Light,
        Background::ThemeDefault | Background::Color(_) => ThemeChoice::System,
    }
}

fn theme(background: Background) -> cosmic::Theme {
    match theme_choice(background) {
        ThemeChoice::Dark => {
            let mut theme = cosmic::theme::system_dark();
            theme.theme_type.prefer_dark(Some(true));
            theme
        }
        ThemeChoice::Light => {
            let mut theme = cosmic::theme::system_light();
            theme.theme_type.prefer_dark(Some(false));
            theme
        }
        ThemeChoice::System => cosmic::theme::system_preference(),
    }
}

/// The window's style: a transparent background, so that the panel shows
/// through, and the theme's colour for content on the background.
pub fn style() -> cosmic::iced::theme::Style {
    let theme = cosmic::theme::active();
    let on_background = theme.cosmic().on_bg_color();
    cosmic::iced::theme::Style {
        background_color: cosmic::iced::Color::TRANSPARENT,
        text_color: on_background.into(),
        icon_color: on_background.into(),
    }
}

/// The padding of the panel button as (horizontal, vertical): the larger
/// padding runs along the panel, the smaller one across it.
pub fn button_padding(anchor: Anchor, metrics: Metrics) -> (u16, u16) {
    if anchor.is_horizontal() {
        (metrics.padding_along, metrics.padding_across)
    } else {
        (metrics.padding_across, metrics.padding_along)
    }
}

/// How the icon and the text of the button are placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Side by side, for a panel along the top or bottom edge.
    Row,
    /// The text under the icon, for a panel along the left or right edge,
    /// where the button may be no wider than the panel.
    Column,
}

pub fn layout(anchor: Anchor) -> Layout {
    if anchor.is_horizontal() {
        Layout::Row
    } else {
        Layout::Column
    }
}

/// The limits that the window's `autosize` widget lays the button out in,
/// from the bound that the panel suggests. Each axis is capped on its own:
/// across the panel the bound is the panel's thickness, and along it the
/// panel may hand the applet less room than its content would take, which
/// it is allowed to do because the `.desktop` file marks the applet as
/// shrinkable. A bound of 0 on an axis, or no bound, leaves that axis to
/// the content.
pub fn window_limits(bound: Option<Size>) -> Limits {
    let mut limits = Limits::NONE;
    let Some(bound) = bound else {
        return limits;
    };
    if bound.width > 0.0 {
        limits = limits.max_width(bound.width);
    }
    if bound.height > 0.0 {
        limits = limits.max_height(bound.height);
    }
    limits
}

/// Where a popup sits against the button: the edge of the button it is
/// attached to, the direction it grows in, and its offset from that edge.
pub fn popup_placement(anchor: Anchor) -> (EdgeAnchor, Gravity, (i32, i32)) {
    let gap = i32::from(SPACING);
    match anchor {
        Anchor::Top => (EdgeAnchor::Bottom, Gravity::Bottom, (0, gap)),
        Anchor::Bottom => (EdgeAnchor::Top, Gravity::Top, (0, -gap)),
        Anchor::Left => (EdgeAnchor::Right, Gravity::Right, (gap, 0)),
        Anchor::Right => (EdgeAnchor::Left, Gravity::Left, (-gap, 0)),
    }
}

/// The settings of a popup of the panel window, placed against `button`, the
/// button's rectangle in the window. A popup that takes a grab gets the
/// keyboard and closes when the user clicks elsewhere.
pub fn popup_settings(
    anchor: Anchor,
    parent: window::Id,
    id: window::Id,
    button: Rectangle,
    grab: bool,
) -> SctkPopupSettings {
    let (edge, gravity, offset) = popup_placement(anchor);
    SctkPopupSettings {
        parent,
        id,
        positioner: SctkPositioner {
            size: None,
            size_limits: content_limits(),
            anchor_rect: Rectangle {
                x: button.x.round() as i32,
                y: button.y.round() as i32,
                width: button.width.round() as i32,
                height: button.height.round() as i32,
            },
            anchor: edge,
            gravity,
            constraint_adjustment: CONSTRAINT_ADJUSTMENT,
            offset,
            reactive: true,
        },
        parent_size: None,
        grab,
        close_with_children: !grab,
        input_zone: None,
    }
}

/// The least width of the forecast popup, in logical pixels. The row of
/// the five days is its narrowest part: at this width each day's column
/// has room for a 3-digit high and low with space to spare in the default
/// font, where a narrower popup let the values of two days touch. A font
/// that draws that row or the menu wider widens the popup past it.
pub const POPUP_WIDTH: f32 = 480.0;

/// The most height the forecast popup takes; past it, its body scrolls.
/// The forecast page with its card of the hours and no alert is about
/// 792 px tall, and about 813 px with a warning line under the place, so
/// either fits with no scroll. Both heights count the row under the hours
/// that the strip's scroll bar takes while the hours are wider than the
/// card. A page with an alert card, which adds at
/// least 57 px, or a long settings or About page, still stops here and
/// scrolls its body, with the header and the menu in view, so that the
/// popup never grows down off the screen.
pub const POPUP_MAX_HEIGHT: f32 = 816.0;

/// The most height the forecast popup takes when its forecast page,
/// measured in the theme's font, is `forecast_page` tall:
/// `POPUP_MAX_HEIGHT`, or the page's height when a font with taller lines
/// makes it taller, so that the forecast page never scrolls in a font that
/// only draws it taller. With no measured page it is `POPUP_MAX_HEIGHT`.
pub fn popup_cap(forecast_page: Option<f32>) -> f32 {
    forecast_page.map_or(POPUP_MAX_HEIGHT, |page| page.max(POPUP_MAX_HEIGHT))
}

/// The size limits of the forecast popup before any page is measured: at
/// least its least width, which the view widens when its texts need it,
/// and a height that follows its content up to the most height of no
/// measured page. The popup is placed with these when it opens.
pub fn forecast_popup_limits() -> Limits {
    forecast_popup_limits_under(popup_cap(None))
}

/// The size limits of the forecast popup whose most height is `cap`, from
/// [`popup_cap`]: at least its least width, and a height that follows its
/// content up to `cap`.
pub fn forecast_popup_limits_under(cap: f32) -> Limits {
    content_limits().min_width(POPUP_WIDTH).max_height(cap)
}

/// The settings of the forecast popup, placed against `button` like every
/// popup of the window. A popup that a press opens takes the grab, so that
/// it has the keyboard and closes on a click elsewhere; one that the start
/// option, the `SUNDOG_OPEN` variable (`popup::OPEN_VARIABLE`), opens has
/// no input event to take a grab from, and takes none.
pub fn forecast_popup_settings(
    anchor: Anchor,
    parent: window::Id,
    id: window::Id,
    button: Rectangle,
    grab: bool,
) -> SctkPopupSettings {
    let mut settings = popup_settings(anchor, parent, id, button, grab);
    settings.positioner.size_limits = forecast_popup_limits();
    settings
}

/// The look of the forecast popup's frame: the theme's background, a thin
/// border in its divider colour, its medium corner radius, and its colour
/// for text and icons on that background.
pub fn popup_frame(theme: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let colours = theme.cosmic();
    let on_background = colours.on_bg_color().into();
    cosmic::iced::widget::container::Style {
        background: Some(cosmic::iced::Background::Color(colours.bg_color().into())),
        border: cosmic::iced::Border {
            color: colours.bg_divider().into(),
            width: 1.0,
            radius: colours.corner_radii.radius_m.into(),
        },
        text_color: Some(on_background),
        icon_color: Some(on_background),
        ..Default::default()
    }
}

/// The settings of the tooltip popup. It takes no grab and has an empty
/// input region, so that the pointer passes through it to the panel and the
/// tooltip never keeps itself open.
pub fn tooltip_settings(
    anchor: Anchor,
    parent: window::Id,
    id: window::Id,
    button: Rectangle,
) -> SctkPopupSettings {
    SctkPopupSettings {
        input_zone: Some(Vec::new()),
        ..popup_settings(anchor, parent, id, button, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::PanelSize;

    // The window of a small top panel is transparent, has no frame, cannot
    // be resized, ends the applet when it closes, and starts at the icon
    // size plus twice the paddings.
    #[test]
    fn window_is_a_transparent_frameless_fixed_window() {
        let settings = window_settings(&PanelInputs::default());
        assert!(settings.transparent);
        assert!(settings.client_decorations);
        assert!(!settings.resizable);
        assert!(settings.exit_on_close);
        assert_eq!(settings.size, Size::new(20.0 + 20.0, 20.0 + 16.0));

        let left = PanelInputs {
            size: PanelSize::XL,
            anchor: Anchor::Left,
            ..PanelInputs::default()
        };
        assert_eq!(
            window_settings(&left).size,
            Size::new(48.0 + 24.0, 48.0 + 32.0)
        );
    }

    // On every panel edge and size, the window that the applet starts with
    // asks for a resize band of zero width and is not resizable. A missing
    // width would leave libcosmic's band of 8 pixels, and any width above
    // zero would turn presses near the button's edges into resize requests.
    #[test]
    fn window_has_no_resize_band_on_any_edge() {
        for anchor in [Anchor::Top, Anchor::Bottom, Anchor::Left, Anchor::Right] {
            for size in [PanelSize::XS, PanelSize::M, PanelSize::XL] {
                let settings = window_settings(&PanelInputs {
                    size,
                    anchor,
                    ..PanelInputs::default()
                });
                assert_eq!(settings.resize_border, Some(0.0), "{anchor:?} {size:?}");
                assert!(!settings.resizable, "{anchor:?} {size:?}");
            }
        }
    }

    // After the applet's setup, libcosmic draws no header bar, no window
    // buttons and no page template around the content, and treats the
    // application as an applet.
    #[test]
    fn core_has_no_header_bar_and_is_an_applet() {
        let mut core = Core::default();
        make_applet_core(&mut core);
        assert!(!core.window.show_headerbar);
        assert!(!core.window.show_maximize);
        assert!(!core.window.show_minimize);
        assert!(!core.window.use_template);
        assert!(core.window.sharp_corners);
        assert_eq!(core.app_type(), cosmic::core::AppType::Applet);
    }

    // Each background gives its theme: dark and light are forced, the
    // theme's default and a colour follow the system.
    #[test]
    fn each_background_gives_its_theme() {
        assert_eq!(theme_choice(Background::Dark), ThemeChoice::Dark);
        assert_eq!(theme_choice(Background::Light), ThemeChoice::Light);
        assert_eq!(theme_choice(Background::ThemeDefault), ThemeChoice::System);
        assert_eq!(
            theme_choice(Background::Color((0.1, 0.2, 0.3))),
            ThemeChoice::System
        );
    }

    // A top or bottom panel lays the button out in a row with the larger
    // padding left and right; a left or right panel in a column with the
    // larger padding above and below.
    #[test]
    fn layout_and_padding_follow_the_panel_edge() {
        let metrics = PanelSize::S.metrics();
        assert_eq!(layout(Anchor::Top), Layout::Row);
        assert_eq!(layout(Anchor::Bottom), Layout::Row);
        assert_eq!(layout(Anchor::Left), Layout::Column);
        assert_eq!(layout(Anchor::Right), Layout::Column);
        assert_eq!(button_padding(Anchor::Top, metrics), (10, 8));
        assert_eq!(button_padding(Anchor::Left, metrics), (8, 10));
    }

    // On a top panel 30 px thick, a bound of (0, 30) caps only the height,
    // and (40, 30) also caps the width along the panel at 40. On a left
    // panel, (30, 0) caps only the width and (30, 40) also the height at
    // 40. A bound of (0, 0), or no bound, caps nothing.
    #[test]
    fn suggested_bound_caps_each_axis_that_it_names() {
        let max = |bound| window_limits(bound).max();
        let free = f32::INFINITY;
        assert_eq!(max(Some(Size::new(0.0, 30.0))), Size::new(free, 30.0));
        assert_eq!(max(Some(Size::new(40.0, 30.0))), Size::new(40.0, 30.0));
        assert_eq!(max(Some(Size::new(30.0, 0.0))), Size::new(30.0, free));
        assert_eq!(max(Some(Size::new(30.0, 40.0))), Size::new(30.0, 40.0));
        assert_eq!(max(Some(Size::new(0.0, 0.0))), Size::new(free, free));
        assert_eq!(max(None), Size::new(free, free));
    }

    // A popup opens on the side of the button away from the panel edge, 4
    // pixels off it, and may slide and flip on both axes.
    #[test]
    fn popup_opens_away_from_the_panel_edge() {
        let button = Rectangle::new(cosmic::iced::Point::new(10.4, 2.0), Size::new(60.0, 36.0));
        let cases = [
            (Anchor::Top, EdgeAnchor::Bottom, Gravity::Bottom, (0, 4)),
            (Anchor::Bottom, EdgeAnchor::Top, Gravity::Top, (0, -4)),
            (Anchor::Left, EdgeAnchor::Right, Gravity::Right, (4, 0)),
            (Anchor::Right, EdgeAnchor::Left, Gravity::Left, (-4, 0)),
        ];
        for (anchor, edge, gravity, offset) in cases {
            let settings = popup_settings(
                anchor,
                window::Id::RESERVED,
                window::Id::unique(),
                button,
                true,
            );
            let positioner = &settings.positioner;
            assert_eq!(positioner.anchor, edge, "{anchor:?}");
            assert_eq!(positioner.gravity, gravity, "{anchor:?}");
            assert_eq!(positioner.offset, offset, "{anchor:?}");
            assert_eq!(positioner.constraint_adjustment, 15);
            assert_eq!(
                positioner.anchor_rect,
                Rectangle {
                    x: 10,
                    y: 2,
                    width: 60,
                    height: 36
                }
            );
            assert!(settings.grab);
        }
    }

    // The tooltip takes no grab and has an empty input region, and is placed
    // like every other popup of the window.
    #[test]
    fn tooltip_takes_no_grab_and_no_input() {
        let button = Rectangle::new(cosmic::iced::Point::ORIGIN, Size::new(40.0, 36.0));
        let settings = tooltip_settings(
            Anchor::Bottom,
            window::Id::RESERVED,
            window::Id::unique(),
            button,
        );
        assert!(!settings.grab);
        assert_eq!(settings.input_zone, Some(Vec::new()));
        assert_eq!(settings.positioner.anchor, EdgeAnchor::Top);
        assert_eq!(settings.positioner.offset, (0, -4));
    }
}
