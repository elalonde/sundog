//! Tests of the spacing of the popup: that each named spacing constant of
//! the views has the value the design gives it, that every value is a
//! step of the spacing scale, that no row or page is padded more at one
//! side than at the other, and that the views take their padding and
//! spacing from those constants and not from numbers written in place.
//!
//! The values here are written out as numbers on purpose. A test that
//! compared the constants with the steps of `spacing.rs` would still pass
//! if a constant were moved to the wrong step, or if the scale itself
//! went back to tighter values.

use super::spacing::{SPACE_M, SPACE_S, SPACE_XS, SPACE_XXS, SPACE_XXXS};
use super::{POPUP_PADDING, about_ui, alerts, forecast, settings_ui};

/// The steps of the spacing scale, from the smallest.
const SCALE: [f32; 5] = [4.0, 8.0, 12.0, 16.0, 24.0];

/// The lengths that a spacing constant holds: one length, a pair of
/// above-and-below and the sides, or the four sides from the top, in the
/// order that a padding takes them (top, right, bottom, left).
trait Lengths {
    fn lengths(&self) -> Vec<f32>;
}

impl Lengths for f32 {
    fn lengths(&self) -> Vec<f32> {
        vec![*self]
    }
}

impl<const N: usize> Lengths for [f32; N] {
    fn lengths(&self) -> Vec<f32> {
        self.to_vec()
    }
}

/// A spacing constant of a view, by its path from the applet module, with
/// its lengths and the lengths that the design gives for its place.
struct Spacing {
    name: String,
    lengths: Vec<f32>,
    expected: Vec<f32>,
}

/// Builds the table of spacing constants. Each line names a constant and
/// the lengths it must hold; the name is taken from the path itself, so
/// that the source test below can find each constant in its file.
macro_rules! spacings {
    ($($constant:path => $expected:expr),* $(,)?) => {
        vec![$(Spacing {
            name: stringify!($constant).replace(' ', ""),
            lengths: Lengths::lengths(&$constant),
            expected: Lengths::lengths(&$expected),
        }),*]
    };
}

/// Every named spacing constant of the popup, its pages and the alert
/// cards, with the values the design gives for its place.
fn spacings() -> Vec<Spacing> {
    spacings![
        // The page, the header and the cards of the forecast page.
        POPUP_PADDING => 16.0_f32,
        forecast::HEADER_PADDING => [4.0_f32, 16.0],
        forecast::MARK_GAP => 8.0_f32,
        forecast::SCROLLBAR_GAP => 4.0_f32,
        forecast::CARD_SPACING => 12.0_f32,
        forecast::CARD_PADDING => 16.0_f32,
        forecast::HEADING_BELOW => 8.0_f32,
        // The current conditions: the hero row and the tiles.
        forecast::HERO_GAP => 16.0_f32,
        forecast::RANGE_ABOVE => 4.0_f32,
        forecast::GRID_ABOVE => 12.0_f32,
        forecast::TILE_GAP => 8.0_f32,
        forecast::TILE_PADDING => [8.0_f32, 12.0],
        forecast::TILE_GLYPH_GAP => 4.0_f32,
        forecast::SOURCE_ABOVE => 8.0_f32,
        // The card of the hours.
        forecast::HOUR_GAP => 8.0_f32,
        forecast::HOUR_ICON_MARGIN => 4.0_f32,
        // The row of the days, its bars and the text part under it.
        forecast::DAY_GAP => 8.0_f32,
        forecast::HIGH_LOW_GAP => 4.0_f32,
        forecast::DAY_ICON_MARGIN => 4.0_f32,
        forecast::DAY_TOOLTIP_GAP => 4.0_f32,
        forecast::HOUR_TOOLTIP_GAP => 4.0_f32,
        forecast::BAR_ABOVE => 8.0_f32,
        forecast::BAR_INSET => 8.0_f32,
        forecast::BAR_BELOW => 4.0_f32,
        forecast::TEXT_PART_ABOVE => 12.0_f32,
        forecast::TEXT_PART_BELOW => 12.0_f32,
        forecast::PERIOD_GAP => 8.0_f32,
        forecast::HOUR_TITLE_BELOW => 4.0_f32,
        forecast::HOUR_POINT_ROOM => 8.0_f32,
        // The menu under the body.
        forecast::MENU_ABOVE => 12.0_f32,
        forecast::MENU_BELOW_DIVIDER => 12.0_f32,
        forecast::MENU_GAP => 8.0_f32,
        forecast::MENU_GLYPH_GAP => 8.0_f32,
        // The alert cards.
        alerts::CARD_PADDING_Y => 12.0_f32,
        alerts::CARD_PADDING_X => 16.0_f32,
        alerts::TOP_GAP => 8.0_f32,
        alerts::WHAT_ABOVE => 4.0_f32,
        alerts::WHAT_BELOW => 4.0_f32,
        alerts::PROMPT_ABOVE => 8.0_f32,
        alerts::FULL_ABOVE => 12.0_f32,
        alerts::PARAGRAPH_GAP => 8.0_f32,
        alerts::LABEL_ABOVE => 12.0_f32,
        alerts::LABEL_BELOW => 4.0_f32,
        alerts::TIMES_GAP => 12.0_f32,
        // The settings page, My places and Add a place.
        settings_ui::TOP_ROW_GAP => 8.0_f32,
        settings_ui::TOP_GAP => 12.0_f32,
        settings_ui::BACK_GLYPH_GAP => 4.0_f32,
        settings_ui::GROUP_TITLE_PADDING => [24.0_f32, 4.0, 8.0, 4.0],
        settings_ui::FIRST_GROUP_TITLE_PADDING => [0.0_f32, 4.0, 8.0, 4.0],
        settings_ui::ROW_PADDING => [12.0_f32, 16.0],
        settings_ui::NOTE_PADDING => [8.0_f32, 16.0, 12.0, 16.0],
        settings_ui::PLACE_GAP => 12.0_f32,
        settings_ui::SOURCE_GAP => 4.0_f32,
        settings_ui::RESTORE_GAP => 8.0_f32,
        settings_ui::RESTORE_LINE_GAP => 4.0_f32,
        settings_ui::RESTORE_QUESTION_GAP => 12.0_f32,
        settings_ui::RESULTS_PADDING => [0.0_f32, 4.0, 8.0, 4.0],
        settings_ui::RESULT_GAP => 8.0_f32,
        settings_ui::RESULT_PADDING => [8.0_f32, 12.0],
        settings_ui::FIELD_ROW_PADDING => [12.0_f32, 16.0],
        settings_ui::SOURCE_ENTRY_PADDING => [8.0_f32, 12.0],
        settings_ui::FIELD_GAP => 8.0_f32,
        settings_ui::ALERT_ICON_GAP => 8.0_f32,
        settings_ui::MESSAGE_PADDING => [0.0_f32, 16.0, 12.0, 16.0],
        // The About page.
        about_ui::HEADING_PADDING => [12.0_f32, 0.0, 16.0, 0.0],
        about_ui::HEADING_GAP => 4.0_f32,
        about_ui::ROW_PADDING => [12.0_f32, 16.0],
        about_ui::LABEL_GAP => 16.0_f32,
        about_ui::SOURCE_LINE_GAP => 4.0_f32,
        about_ui::DOT_GAP => 4.0_f32,
        about_ui::CARD_TITLE_PADDING => [24.0_f32, 4.0, 8.0, 4.0],
        about_ui::COPY_ABOVE => 16.0_f32,
        about_ui::COPY_PADDING => [12.0_f32, 12.0],
        about_ui::COPY_GAP => 4.0_f32,
    ]
}

/// The constants of the view files that hold a length but are not
/// spacing: borders and dividers, radii, line heights, the sizes of marks
/// and buttons, the width of a column, the alpha of a hover, and the few
/// gaps that set a glyph against its word or a chip's height. They keep
/// their own values and are not steps of the scale.
const NOT_SPACING: &[&str] = &[
    "forecast::CARD_BORDER",
    "forecast::TEMPERATURE_LINE",
    "forecast::HEADING_CHEVRON_GAP",
    "forecast::HOUR_COLUMN",
    "forecast::DAY_MARK_LINE",
    "forecast::BAR_HEIGHT",
    "forecast::BAR_RADIUS",
    "forecast::POINT_SIDE",
    "forecast::POINT_LINE",
    "forecast::PRESSED_RADIUS",
    "forecast::PRESSED_FILL_DARK",
    "forecast::PRESSED_FILL_LIGHT",
    "forecast::HOUR_POINT_SIDE",
    "forecast::DIVIDER",
    "forecast::MENU_LINE",
    "measure::BODY_LINE",
    "measure::LARGE_LINE",
    "measure::LARGE_LINE_ROOM",
    "settings_ui::TOP_ROW",
    "settings_ui::BACK_PADDING",
    "alerts::CARD_BORDER",
    "alerts::INDENT",
    "alerts::CHIP_PADDING",
    "alerts::CHIP_RADIUS",
    "alerts::CHEVRON_GAP",
    "alerts::MARK_SIZE",
    "alerts::MARK_INSET",
    "alerts::MARK_RING",
    "alerts::MARK_RING_GAP",
    "alerts::NOTE_WIDTH",
    "alerts::NOTE_RADIUS",
    "alerts::NOTE_BORDER",
    // The note under the mark of a place that gets no alerts is a small
    // bubble with the design's own gap and padding, which the tests of the
    // mark check on the drawn note.
    "alerts::NOTE_PADDING",
    "alerts::NOTE_GAP",
    "settings_ui::GROUP_RADIUS",
    "settings_ui::PLACE_MARK",
    "settings_ui::PLACE_MARK_RING",
    "settings_ui::DELETE_BUTTON",
    "settings_ui::FIELD_BORDER",
    "settings_ui::RESULT_RADIUS",
    "settings_ui::RESULT_HOVER_DARK",
    "settings_ui::RESULT_HOVER_LIGHT",
    // The inner layout of the source list of a place, which is a
    // drop-down: its padding and the room before its chevron set the
    // control's size, and its corners and the opacity of an entry that
    // cannot be chosen are no room at all. The width of the open list is
    // the size of the control too.
    "settings_ui::SOURCE_MENU_WIDTH",
    "settings_ui::CHEVRON_GAP",
    "settings_ui::SOURCE_RADIUS",
    "settings_ui::SOURCE_PADDING",
    "settings_ui::SOURCE_MENU_RADIUS",
    "settings_ui::GREYED_ALPHA",
    // The pictures of the alert icon choices show the panel's own icon at
    // its size, and a picture that cannot be chosen is drawn at half
    // opacity: a size and an opacity, not room between items.
    "settings_ui::ALERT_PICTURE",
    "settings_ui::UNAVAILABLE_ALPHA",
    // The round mark of each of those choices and its dot keep the sizes
    // of the toolkit's radio button: the size of a control, not room.
    "settings_ui::RADIO_SIZE",
    "settings_ui::RADIO_DOT",
    "about_ui::DOT",
];

/// The view files whose spacing the tests check, by module name, each
/// with its source up to its own tests.
fn view_sources() -> Vec<(&'static str, &'static str)> {
    [
        ("forecast", include_str!("forecast.rs")),
        ("hours", include_str!("hours.rs")),
        ("measure", include_str!("measure.rs")),
        ("alerts", include_str!("alerts.rs")),
        ("settings_ui", include_str!("settings_ui.rs")),
        ("about_ui", include_str!("about_ui.rs")),
    ]
    .into_iter()
    .map(|(module, source)| {
        let code = source.split("\n#[cfg(test)]").next().unwrap_or(source);
        (module, code)
    })
    .collect()
}

// The five steps of the scale are 4, 8, 12, 16 and 24 px. A scale moved
// back to tighter steps fails here before any view is looked at.
#[test]
fn the_spacing_scale_has_its_five_steps() {
    assert_eq!([SPACE_XXXS, SPACE_XXS, SPACE_XS, SPACE_S, SPACE_M], SCALE);
}

// Each spacing constant of the popup holds the value written beside it:
// 16 px for the page and a card, 12 px between cards and under the header,
// the menu's divider 12 px under the body with its buttons 12 px under it
// and 8 px apart, each glyph 8 px before its label, the hour and
// day columns 8 px apart, the settings and About rows padded 12 by 16, a
// group title 24 px under the group before it, 8 px over its card and
// 4 px in, the About heading 4 px apart, 12 px above and 16 px under, a
// label 16 px from its value, the alert card padded 12 by 16, and the
// mark of a place without alerts 8 px right of the place name. Every
// length is a step of the scale or 0 for no room, and a padding of four
// sides has the same room at the left and the right. The width of an hour
// column is a size, 52 px, and is checked on its own.
#[test]
fn each_spacing_constant_has_its_value_on_the_scale() {
    for spacing in spacings() {
        let name = &spacing.name;
        assert_eq!(spacing.lengths, spacing.expected, "{name}");
        for length in &spacing.lengths {
            assert!(
                *length == 0.0 || SCALE.contains(length),
                "{name} holds {length}, which is not a step of the scale"
            );
        }
        if let [_, right, _, left] = spacing.lengths[..] {
            assert_eq!(right, left, "{name} is padded more at one side");
        }
    }
    assert_eq!(forecast::HOUR_COLUMN, 52.0);
}

// The tooltip of a day's icon is set by named constants of the view, which
// hold the values of the design: it shows under the icon, 4 px from it,
// after the pointer has rested 100 ms. libcosmic's built tooltip gives none
// of these back, so a gap of 8 px or a tooltip with no delay is caught
// here and nowhere else.
#[test]
fn the_tooltip_of_a_day_has_its_place_gap_and_delay() {
    use cosmic::widget::tooltip::Position;
    assert_eq!(forecast::DAY_TOOLTIP_POSITION, Position::Bottom);
    assert_eq!(forecast::DAY_TOOLTIP_GAP, 4.0);
    assert_eq!(super::TOOLTIP_DELAY, std::time::Duration::from_millis(100));
    // The view builds the tooltip from these names, not from values of its
    // own beside them.
    let code = view_sources()
        .into_iter()
        .find(|(module, _)| *module == "forecast")
        .map(|(_, code)| code)
        .unwrap();
    let (gap, options) = tooltip_options(code, "DAY_TOOLTIP_POSITION");
    assert_eq!(gap, "DAY_TOOLTIP_GAP");
    assert!(options.contains(".gap(gap)"), "{options}");
    assert!(
        options.contains(".delay(super::TOOLTIP_DELAY)"),
        "{options}"
    );
}

// Every tooltip of the forecast page is built by `popup_tooltip`, which
// takes the gap as its last argument. This gives the gap that the call naming
// `position` passes, and the options that `popup_tooltip` sets on the
// toolkit's tooltip, up to `.into()`.
fn tooltip_options(code: &str, position: &str) -> (String, String) {
    let call = code
        .match_indices("popup_tooltip(")
        .map(|(start, call)| argument_of(&code[start + call.len()..]))
        .find(|arguments| arguments.contains(position))
        .unwrap_or_else(|| panic!("no tooltip names {position}"));
    let gap = call
        .split(',')
        .map(str::trim)
        .rfind(|argument| !argument.is_empty())
        .unwrap_or_default();
    let builder = &code[code.find("fn popup_tooltip(").expect("the tooltip builder")..];
    let tooltip = builder.find("widget::tooltip(").expect("its tooltip");
    let options = &builder[tooltip..];
    let options = &options[..options.find(".into()").expect("the tooltip ends")];
    (gap.to_owned(), options.to_owned())
}

// The tooltip of an hour's column stands above the column, 4 px from it,
// after the same rest as a day's tooltip, and the view builds it from
// these names.
#[test]
fn the_tooltip_of_an_hour_has_its_place_gap_and_delay() {
    use cosmic::widget::tooltip::Position;
    assert_eq!(forecast::HOUR_TOOLTIP_POSITION, Position::Top);
    assert_eq!(forecast::HOUR_TOOLTIP_GAP, 4.0);
    // The strip of the hours makes the call, and the forecast view holds
    // the builder, so the two files are read as one.
    let code: String = view_sources()
        .into_iter()
        .filter(|(module, _)| ["hours", "forecast"].contains(module))
        .map(|(_, code)| code)
        .collect();
    let (gap, options) = tooltip_options(&code, "HOUR_TOOLTIP_POSITION");
    assert_eq!(gap, "HOUR_TOOLTIP_GAP");
    assert!(options.contains(".gap(gap)"), "{options}");
    assert!(
        options.contains(".delay(super::TOOLTIP_DELAY)"),
        "{options}"
    );
}

// The views write no number into a padding or a spacing but 0: every
// other value comes from a named constant, so the test above sees it. A
// view that wrote `.padding(12)` in place would pass that test while it
// drew the old room.
#[test]
fn the_views_take_their_padding_and_spacing_from_named_constants() {
    let mut written = Vec::new();
    for (module, code) in view_sources() {
        for call in [".padding(", ".spacing("] {
            for (start, _) in code.match_indices(call) {
                let argument = argument_of(&code[start + call.len()..]);
                for number in numbers_in(argument) {
                    if number.parse::<f32>() != Ok(0.0) {
                        written.push(format!("{module}: {call}{argument})"));
                    }
                }
            }
        }
    }
    assert!(written.is_empty(), "numbers written in place: {written:#?}");
}

// The buttons of the menu take their height and their side padding from
// the spacing of the theme in use and their corners from their class: the
// function that builds one writes no number into its height or padding,
// names the theme's large and small spaces for them, and sets no radius.
// A view that wrote 36 px or a radius of its own would pass the table of
// constants above while it drew a button unlike the desktop's.
#[test]
fn the_menu_buttons_write_no_number_for_their_size_or_corners() {
    let (_, code) = view_sources()
        .into_iter()
        .find(|(module, _)| *module == "forecast")
        .unwrap();
    let start = code
        .find("fn menu_button(")
        .expect("the menu has its button");
    let body = &code[start..start + code[start..].find("\n}\n").unwrap()];
    for (call, space) in [
        (".height(", "spacing.space_l"),
        (".padding(", "spacing.space_s"),
    ] {
        let at = body.find(call).unwrap_or_else(|| panic!("no {call}"));
        let argument = argument_of(&body[at + call.len()..]);
        assert!(argument.contains(space), "{call}{argument})");
        for number in numbers_in(argument) {
            assert_eq!(number.parse::<f32>(), Ok(0.0), "{call}{argument})");
        }
    }
    assert!(!body.contains("radius"), "{body}");
    assert!(body.contains(".class(buttons::MENU.style())"), "{body}");
}

// Every length constant of the view files is either in the table of
// spacing constants or among the lengths that are not spacing, so that a
// new spacing constant cannot be left out of the check of the scale.
#[test]
fn every_length_constant_of_the_views_is_checked_or_known_not_to_be_spacing() {
    let checked: Vec<String> = spacings().into_iter().map(|spacing| spacing.name).collect();
    let mut unknown = Vec::new();
    let mut found = 0;
    for (module, code) in view_sources() {
        for line in code.lines() {
            let Some(name) = length_constant(line) else {
                continue;
            };
            found += 1;
            let path = format!("{module}::{name}");
            if !checked.contains(&path) && !NOT_SPACING.contains(&path.as_str()) {
                unknown.push(path);
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "length constants not classified: {unknown:?}"
    );
    // Every entry of both lists was found in its file, so neither list
    // names a constant that has since gone.
    assert_eq!(found, checked.len() - 1 + NOT_SPACING.len());
}

/// The text of a call's argument, up to the parenthesis that closes it.
fn argument_of(rest: &str) -> &str {
    let mut depth = 0;
    for (at, character) in rest.char_indices() {
        match character {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => depth -= 1,
            ')' => return &rest[..at],
            _ => {}
        }
    }
    rest
}

/// The number literals in a piece of code, leaving out digits that are
/// part of a name such as `SPACE_XS2`.
fn numbers_in(code: &str) -> Vec<&str> {
    let mut numbers = Vec::new();
    let bytes = code.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let in_name = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        if bytes[at].is_ascii_digit() && !in_name {
            let start = at;
            while at < bytes.len() && (bytes[at].is_ascii_digit() || bytes[at] == b'.') {
                at += 1;
            }
            numbers.push(&code[start..at]);
        } else {
            at += 1;
        }
    }
    numbers
}

/// The name of the constant that a line of a view file declares, when it
/// is a length or a set of lengths.
fn length_constant(line: &str) -> Option<&str> {
    let declaration = line
        .strip_prefix("pub(super) const ")
        .or_else(|| line.strip_prefix("const "))?;
    let (name, rest) = declaration.split_once(':')?;
    let kind = rest.trim_start();
    (kind.starts_with("f32") || kind.starts_with("[f32;")).then_some(name)
}
