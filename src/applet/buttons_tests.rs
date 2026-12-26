//! Tests of the buttons of the popup: the row of two buttons in the menu
//! of the forecast page, with their size from the theme's spacing, their
//! centred content, their corners and colours from libcosmic's class, and
//! the class of every other button of the popup. The wrappers that the
//! buttons need around a page also hand on the drop targets of its text
//! fields.

use std::sync::Arc;

use cosmic::cosmic_theme::{Density, Roundness, Spacing};
use cosmic::iced::core::clipboard::DndDestinationRectangles;
use cosmic::iced::core::layout::{Limits, Node};
use cosmic::iced::core::widget::{Id, Operation, Tree, operation};
use cosmic::iced::core::{Layout, Rectangle};
use cosmic::iced::{Point, Size};
use cosmic::widget::button::Catalog;

use super::buttons::{self, Class};
use super::test_page::{press_events, send};
use super::tests::{CONTENT_WIDTH, colours_in, denver_page, layout_in, popup_layout};
use super::{Message, Page, forecast};
use crate::popup;

/// Spacings of the theme to lay the menu out with: libcosmic's three
/// densities, and one with values that no density has, so that a size
/// that matched one density by chance would still be caught.
fn spacings() -> Vec<Spacing> {
    vec![
        Spacing::default(),
        Density::Compact.into(),
        Density::Spacious.into(),
        Spacing {
            space_s: 20,
            space_l: 40,
            ..Spacing::default()
        },
    ]
}

/// libcosmic's dark and light themes, and the dark theme with square
/// corners.
fn themes() -> Vec<(&'static str, cosmic::Theme)> {
    let mut square = cosmic::Theme::dark().cosmic().clone();
    square.corner_radii = Roundness::Square.into();
    vec![
        ("dark", cosmic::Theme::dark()),
        ("light", cosmic::Theme::light()),
        ("square", cosmic::Theme::custom(Arc::new(square))),
    ]
}

/// The menu laid out at the width of a card with `spacing`, with the
/// node of each of its buttons and the position of each button's top left
/// corner in the menu.
fn menu_buttons(spacing: &Spacing) -> Vec<(Node, Point)> {
    let menu = layout_in(forecast::menu(spacing), CONTENT_WIDTH);
    let column = &menu.children()[0];
    let row = &column.children()[2];
    let offset = column.bounds().position() + (row.bounds().position() - Point::ORIGIN);
    row.children()
        .iter()
        .map(|button| {
            let corner = offset + (button.bounds().position() - Point::ORIGIN);
            (button.clone(), corner)
        })
        .collect()
}

// The menu laid out at the card width of 448 px, with the default spacing
// and with three others: it is one row of two buttons side by side, 8 px
// apart and 220 px wide each at the default spacing, each as high as the
// theme's large space and padded at each side by its small space. The
// glyph and the label of each are centred together in the button, to
// 1 px across and down, with the glyph 8 px before the label. At the
// default spacing the menu is 57 px tall from the end of the body.
#[test]
fn the_menu_is_one_row_of_two_buttons_sized_by_the_theme_and_centred() {
    assert_eq!(forecast::menu_height(&Spacing::default()), 57.0);
    for spacing in spacings() {
        let (height, side) = (f32::from(spacing.space_l), f32::from(spacing.space_s));
        let found = menu_buttons(&spacing);
        assert_eq!(found.len(), 2, "{spacing:?}");
        let width = (CONTENT_WIDTH - forecast::MENU_GAP) / 2.0;
        for (at, (button, corner)) in found.iter().enumerate() {
            let size = button.size();
            assert_eq!(size.width, width, "{spacing:?}");
            assert_eq!(size.height, height, "{spacing:?}");
            assert_eq!(corner.x, at as f32 * (width + forecast::MENU_GAP));
            assert_eq!(corner.y, found[0].1.y);

            // The content sits inside the side padding, and the glyph and
            // the label inside it are centred as one group.
            let inside = &button.children()[0];
            assert_eq!(inside.bounds().x, side, "{spacing:?}");
            assert_eq!(
                inside.bounds().width,
                size.width - 2.0 * side,
                "{spacing:?}"
            );
            let group = &inside.children()[0];
            let middle = inside.bounds().position() + (group.bounds().center() - Point::ORIGIN);
            assert!(
                (middle.x - size.width / 2.0).abs() <= 1.0,
                "{spacing:?}: {middle:?}"
            );
            assert!(
                (middle.y - size.height / 2.0).abs() <= 1.0,
                "{spacing:?}: {middle:?}"
            );

            let glyph = group.children()[0].bounds();
            let label = group.children()[1].bounds();
            assert_eq!(label.x - (glyph.x + glyph.width), forecast::MENU_GLYPH_GAP);
        }
    }
}

// The forecast page of the recorded Denver forecast ends with the menu,
// as tall as the room it leaves for the menu at the spacing of the theme
// in use, so the body and the menu share the popup's height without a
// gap or an overlap.
#[test]
fn the_forecast_page_leaves_the_menu_its_height_at_the_theme_spacing() {
    let (_, menu) = popup_layout(forecast::tests::forecast_page(denver_page()));
    assert_eq!(
        menu.height,
        forecast::menu_height(&cosmic::theme::spacing())
    );
}

// A press in the middle of each button of the menu shows its page: the
// first button is `Settings` with the glyph `gear` and shows the settings
// page, the second `About Sundog` with the glyph `info` and shows the
// About page.
#[test]
fn each_menu_button_shows_its_page() {
    crate::i18n::testing::english();
    let labels: Vec<_> = popup::MENU
        .iter()
        .map(|(glyph, page)| (popup::menu_label(*page), *glyph))
        .collect();
    assert_eq!(
        labels,
        [
            ("Settings".to_owned(), "gear"),
            ("About Sundog".to_owned(), "info")
        ]
    );
    let spacing = Spacing::default();
    let found = menu_buttons(&spacing);
    for ((_, page), (button, corner)) in popup::MENU.iter().zip(&found) {
        let middle = Point::new(
            corner.x + button.size().width / 2.0,
            corner.y + button.size().height / 2.0,
        );
        let room = Size::new(CONTENT_WIDTH, 200.0);
        let sent = send(forecast::menu(&spacing), room, &press_events(middle));
        assert_eq!(sent, [format!("{:?}", Message::Show(*page))]);
    }
}

// With libcosmic's dark and light themes, and with square corners: the
// class of the menu's buttons is `Standard`, whose style gives the button
// the theme's largest corner radius at rest, under the pointer and when
// pressed, and the button's filled colour. The menu drawn in each theme
// draws each glyph in the colour of the label after it, as the class
// hands both the same colour.
#[test]
fn the_menu_buttons_take_their_corners_and_colours_from_the_class() {
    crate::i18n::testing::english();
    assert_eq!(buttons::MENU, Class::Standard);
    let class = buttons::MENU.style();
    for (name, theme) in themes() {
        let colours = theme.cosmic();
        let round: cosmic::iced::border::Radius = colours.corner_radii.radius_xl.into();
        let fill = cosmic::iced::Background::Color(colours.button.base.into());
        for style in [
            theme.active(false, false, &class),
            theme.hovered(false, false, &class),
            theme.pressed(false, false, &class),
        ] {
            assert_eq!(style.border_radius, round, "{name}");
            assert_eq!(style.icon_color, style.text_color, "{name}");
        }
        assert_eq!(
            theme.active(false, false, &class).background,
            Some(fill),
            "{name}"
        );

        let (texts, glyphs) =
            colours_in(forecast::menu(&Spacing::default()), CONTENT_WIDTH, &theme);
        let words: Vec<&str> = texts.iter().map(|(words, _)| words.as_str()).collect();
        assert_eq!(words, ["Settings", "About Sundog"], "{name}");
        let labels: Vec<_> = texts.iter().map(|(_, colour)| *colour).collect();
        assert_eq!(glyphs, labels, "{name}");
    }
    let square = &themes()[2].1;
    assert_eq!(square.cosmic().corner_radii.radius_xl, [2.0; 4]);
}

// Every other button of the popup that shows a label or a glyph has the
// class it is drawn with in the one place for classes: `Search` is
// standard, `Add` and `Copy details` suggested, `Back` a text button and
// the delete button of a place an icon button, `Restore…` and `Cancel`
// standard, `Restore` destructive, `Back to now` a link, and a column of
// the hours strip and a link row of the About page text buttons, so they
// have no fill at rest. Each view takes the class of these buttons from
// that place and names none of those classes of its own. The source is
// read with its white space left out, so that a change of its layout
// alone does not fail the test.
#[test]
fn every_button_of_the_popup_has_its_class_from_one_place() {
    assert_eq!(buttons::SEARCH, Class::Standard);
    assert_eq!(buttons::ADD, Class::Suggested);
    assert_eq!(buttons::COPY_DETAILS, Class::Suggested);
    assert_eq!(buttons::LINK_ROW, Class::Text);
    assert_eq!(buttons::BACK, Class::Text);
    assert_eq!(buttons::DELETE_PLACE, Class::Icon);
    assert_eq!(buttons::RESTORE_ASK, Class::Standard);
    assert_eq!(buttons::CANCEL, Class::Standard);
    assert_eq!(buttons::RESTORE, Class::Destructive);
    assert_eq!(buttons::BACK_TO_NOW, Class::Link);
    assert_eq!(buttons::HOUR, Class::Text);
    assert!(matches!(Class::Link.style(), cosmic::theme::Button::Link));
    let views = [
        (
            "forecast",
            include_str!("forecast.rs"),
            vec!["buttons::MENU.style()"],
        ),
        (
            "hours",
            include_str!("hours.rs"),
            vec!["buttons::BACK_TO_NOW.style()", "buttons::HOUR.style()"],
        ),
        ("measure", include_str!("measure.rs"), vec![]),
        (
            "settings_ui",
            include_str!("settings_ui.rs"),
            vec![
                "buttons::BACK.style()",
                "buttons::DELETE_PLACE.style()",
                "buttons::SEARCH.text_button(",
                "buttons::ADD.text_button(",
                "buttons::RESTORE_ASK.text_button(",
                "buttons::CANCEL.text_button(",
                "buttons::RESTORE.text_button(",
            ],
        ),
        (
            "about_ui",
            include_str!("about_ui.rs"),
            vec!["buttons::COPY_DETAILS.style()", "buttons::LINK_ROW.style()"],
        ),
        ("alerts", include_str!("alerts.rs"), vec![]),
    ];
    let unspaced = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    for (module, source, uses) in views {
        // The code of the view ends at its module of tests; an item kept
        // for the tests alone before it is still read.
        let tests = "\n#[cfg(test)]\npub(super) mod tests {";
        let code = unspaced(source.split(tests).next().unwrap_or(source));
        for used in uses {
            assert_eq!(code.matches(&unspaced(used)).count(), 1, "{module}: {used}");
        }
        for own in [
            "button::standard(",
            "button::suggested(",
            "button::destructive(",
            "theme::Button::Standard",
            "theme::Button::Suggested",
            "theme::Button::Destructive",
            "theme::Button::Icon",
            "theme::Button::Text",
            "theme::Button::Link",
        ] {
            assert!(!code.contains(own), "{module} names {own}");
        }
    }

    // The function that draws a heading line makes no button of its own:
    // the only button at the end of one is `Back to now`, made apart from
    // it. A column of the row of the days is a press area with no button,
    // and `Back to now` has the glyph `go-previous` before its label.
    let heading = function_in(include_str!("forecast.rs"), "pub(super) fn heading_line(");
    assert!(!heading.contains("button::"), "{heading}");
    let row = function_in(include_str!("forecast.rs"), "pub(super) fn days_row(");
    assert!(!row.contains("button::"), "{row}");
    assert!(row.contains("widget::mouse_area("), "{row}");
    let back = function_in(include_str!("hours.rs"), "fn back_to_now(");
    let glyph = back.find("buttons::glyph(glyphs::GO_PREVIOUS").unwrap();
    assert!(glyph < back.find("popup::back_to_now()").unwrap(), "{back}");
}

/// The text of the function of `source` that starts with `start`, to the
/// first line that closes it.
fn function_in<'a>(source: &'a str, start: &str) -> &'a str {
    let code = &source[source.find(start).unwrap_or_else(|| panic!("{start}"))..];
    &code[..code.find("\n}\n").unwrap()]
}

// The glyph of each menu button, and the one of `Back to now`, come from
// the one place for a button's glyph, which makes a symbolic icon and gives
// it no colour and no style of its own, so that the button's class colours
// it. Drawn with libcosmic's dark and light themes, each glyph of the menu
// has the colour of its label, and not the muted colour of a card's
// secondary text.
#[test]
fn the_glyph_of_a_button_has_no_colour_of_its_own() {
    let maker = function_in(include_str!("buttons.rs"), "pub(super) fn glyph<");
    assert!(maker.contains("glyph_handle(bytes)"), "{maker}");
    for own in [".class(", "Svg::", "color", "colour("] {
        assert!(!maker.contains(own), "{maker}");
    }
    let menu = function_in(include_str!("forecast.rs"), "fn menu_button(");
    assert_eq!(menu.matches("buttons::glyph(").count(), 1, "{menu}");
    assert_eq!(menu.matches("glyph(").count(), 1, "{menu}");
    let handle = function_in(include_str!("forecast.rs"), "pub(super) fn glyph_handle(");
    assert!(handle.contains(".symbolic(true)"), "{handle}");

    for (name, theme) in &themes()[..2] {
        let (texts, glyphs) = colours_in(forecast::menu(&Spacing::default()), CONTENT_WIDTH, theme);
        let muted = super::card_muted(theme);
        for ((label, colour), glyph) in texts.iter().zip(&glyphs) {
            assert_eq!(glyph, colour, "{name}: {label}");
            assert_ne!(*glyph, muted, "{name}: {label}");
        }
        assert_eq!(glyphs.len(), 2, "{name}");
    }
}

/// The boxes of the text fields that an operation walks past.
#[derive(Default)]
struct Fields(Vec<Rectangle>);

impl Operation for Fields {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _state: &mut dyn operation::TextInput,
    ) {
        self.0.push(bounds);
    }
}

// The settings page, built as the popup builds it with the wrappers around
// it, has two text fields, the search field and the coordinates field. The
// page reports one drop target for text inside each field, so that text
// dragged from another window onto either field is taken into it. A
// wrapper that does not hand on its content's drop targets leaves the page
// with none.
#[test]
fn each_text_field_of_the_settings_page_takes_dropped_text() {
    let (mut applet, _) = super::tests::denver_applet();
    applet.open_page(Page::Settings);
    let mut page = applet.popup_content(Page::Settings);
    let mut tree = Tree::new(page.as_widget());
    let renderer = super::test_page::renderer();
    let limits = Limits::new(Size::ZERO, super::test_page::card_room());
    let node = page.as_widget_mut().layout(&mut tree, &renderer, &limits);

    let mut fields = Fields::default();
    page.as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut fields);
    let mut targets = DndDestinationRectangles::new();
    page.as_widget()
        .drag_destinations(&tree, Layout::new(&node), &renderer, &mut targets);
    let targets = targets.into_rectangles();

    assert_eq!(fields.0.len(), 2, "{:?}", fields.0);
    assert_eq!(targets.len(), 2, "{targets:?}");
    for (index, field) in fields.0.iter().enumerate() {
        let inside: Vec<_> = targets
            .iter()
            .filter(|target| {
                let drop = &target.rectangle;
                let (left, top) = (f64::from(field.x), f64::from(field.y));
                let right = left + f64::from(field.width);
                let bottom = top + f64::from(field.height);
                drop.width > 0.0
                    && drop.height > 0.0
                    && drop.x >= left
                    && drop.y >= top
                    && drop.x + drop.width <= right
                    && drop.y + drop.height <= bottom
            })
            .collect();
        assert_eq!(inside.len(), 1, "field {index} at {field:?}: {targets:?}");
        let kinds = &inside[0].mime_types;
        assert!(
            kinds.iter().any(|kind| kind.starts_with("text/")),
            "{kinds:?}"
        );
    }
}
